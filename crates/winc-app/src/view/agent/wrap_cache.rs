//! 【Winc Agent】【多行折行有界 LRU 缓存】提供基于 `frame.advances` 单遍测量的快速折行算法
//! 与线程局部真 LRU 缓存，消除时间线卡片、思考块、通知条与弹窗在 `measure` + `draw` 阶段的
//! 重复逐字素排版开销。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use cpui_render::{Font, Frame};
use unicode_segmentation::UnicodeSegmentation;

/// 折行结果缓存最大槽位数（按最近使用序号真 LRU 淘汰）。
const MAX_WRAP_CACHE_ENTRIES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct WrapCacheKey {
    text_len: usize,
    hash_a: u64,
    hash_b: u64,
    font_kind: u8,
    font_weight: u16,
    font_italic: bool,
    font_size_q: u32,
    max_w_q: u32,
}

struct WrapCacheEntry {
    last_used: u64,
    lines: Arc<Vec<String>>,
}

#[derive(Default)]
struct WrapCacheStore {
    tick: u64,
    entries: HashMap<WrapCacheKey, WrapCacheEntry>,
}

thread_local! {
    static WRAP_CACHE: RefCell<WrapCacheStore> = RefCell::new(WrapCacheStore::default());
}

/// 计算文本的双路独立 64 位哈希指纹（FNV-1a + 旋转混合），避免在缓存键中每帧克隆正文字符串。
fn fingerprint_text(text: &str) -> (u64, u64) {
    let mut ha: u64 = 0xcbf2_9ce4_8422_2325;
    let mut hb: u64 = 0x9e37_79b9_7f4a_7c15;
    for &b in text.as_bytes() {
        ha ^= u64::from(b);
        ha = ha.wrapping_mul(0x0100_0000_01b3);
        hb = hb.rotate_left(7) ^ u64::from(b).wrapping_mul(0x517c_c1b7_2722_0a95);
        hb = hb.wrapping_mul(0x94d0_49bb_1331_11eb);
    }
    (ha, hb)
}

/// 将 `Font` 量化为稳定缓存键片段 `(字体族枚举值, 字重, 斜体, 字号 0.5px 量化值)`。
fn font_cache_tag(font: Font) -> (u8, u16, bool, u32) {
    let kind = match font.kind {
        cpui_render::FontKind::Ui => 0,
        cpui_render::FontKind::Mono => 1,
        _ => 2,
    };
    let size_q = (font.size * 2.0).round().max(1.0) as u32;
    (kind, font.weight.0, font.italic, size_q)
}

/// 【Winc Agent】【缓存折行】按指定字体与最大逻辑宽度返回缓存后的视觉折行数组（英文单词优先按空白回退）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `text`: 待折行原文
/// - `font`: 目标测量字体
/// - `max_w`: 最大逻辑像素宽度
///
/// 返回:
/// - 共享所有权的折行结果 `Arc<Vec<String>>`（同帧 `measure` 与 `draw` 零重复计算与零克隆）
pub(super) fn wrap_font_lines_cached(
    frame: &mut Frame<'_>,
    text: &str,
    font: Font,
    max_w: f32,
) -> Arc<Vec<String>> {
    let clamped_w = max_w.max(40.0);
    let (hash_a, hash_b) = fingerprint_text(text);
    let (font_kind, font_weight, font_italic, font_size_q) = font_cache_tag(font);
    let key = WrapCacheKey {
        text_len: text.len(),
        hash_a,
        hash_b,
        font_kind,
        font_weight,
        font_italic,
        font_size_q,
        max_w_q: (clamped_w * 2.0).round() as u32,
    };

    // 1. 优先命中线程局部真 LRU 缓存
    let hit = WRAP_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if let Some(entry) = store.entries.get_mut(&key) {
            entry.last_used = now;
            return Some(Arc::clone(&entry.lines));
        }
        None
    });
    if let Some(lines) = hit {
        return lines;
    }

    // 2. 未命中时执行单遍 `frame.advances` 快速折行并写入有界 LRU 缓存
    let computed = Arc::new(wrap_font_lines_fast(frame, text, font, clamped_w));
    WRAP_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if store.entries.len() >= MAX_WRAP_CACHE_ENTRIES
            && let Some(evict_key) = store
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| *k)
        {
            store.entries.remove(&evict_key);
        }
        store.entries.insert(
            key,
            WrapCacheEntry {
                last_used: now,
                lines: Arc::clone(&computed),
            },
        );
    });
    computed
}

/// 清空折行缓存（用于测试隔离或主题字号重置）。
#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn clear_wrap_cache() {
    WRAP_CACHE.with(|cell| {
        cell.borrow_mut().entries.clear();
    });
}

/// 【Winc Agent】【单遍快速折行】按段落批量调用 `frame.advances` 获取字符步进宽度并按字素折行，
/// 避免每字素反复触发字体整形测量。
fn wrap_font_lines_fast(
    frame: &mut Frame<'_>,
    text: &str,
    font: Font,
    max_w: f32,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars_buf: Vec<char> = Vec::new();

    for para in text.split('\n') {
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        // 1. 整段一次 `frame.advances` 批量计算所有字符步进，再汇总为字素宽度
        chars_buf.clear();
        chars_buf.extend(para.chars());
        let advances = frame.advances(font, &chars_buf);
        let total_w: f32 = advances.iter().copied().sum();
        if total_w <= max_w {
            out.push(para.to_owned());
            continue;
        }

        // 2. 仅超宽段落逐字素切行，英文词按空白边界回退保持阅读连贯
        let mut cur = String::new();
        let mut cur_w = 0.0_f32;
        let mut char_idx = 0usize;
        for g in para.graphemes(true) {
            let n = g.chars().count();
            let gw: f32 = advances
                .get(char_idx..char_idx + n)
                .map_or(0.0, |s| s.iter().copied().sum());
            char_idx += n;

            if !cur.is_empty() && cur_w + gw > max_w {
                if g == " " || g == "\t" {
                    out.push(cur.trim_end().to_owned());
                    cur.clear();
                    cur_w = 0.0;
                    continue;
                }
                if let Some(sp) = cur.rfind([' ', '\t']) {
                    let head = cur[..sp].trim_end();
                    let tail = cur[sp..].trim_start();
                    if !head.is_empty() && !tail.is_empty() {
                        let mut next = String::with_capacity(tail.len() + g.len());
                        next.push_str(tail);
                        next.push_str(g);
                        let next_w = frame.measure(font, &next);
                        if next_w <= max_w {
                            out.push(head.to_owned());
                            cur = next;
                            cur_w = next_w;
                            continue;
                        }
                    }
                }
                out.push(cur);
                cur = String::from(g);
                cur_w = gw;
            } else {
                cur.push_str(g);
                cur_w += gw;
            }
        }
        if !cur.is_empty() || out.is_empty() {
            out.push(cur);
        }
    }

    if out.is_empty() {
        out.push(String::new());
    }
    out
}
