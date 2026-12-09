//! 【Winc Agent】【用户气泡布局缓存与折叠底栏渲染】
//! 1. 按 `(entry_id, 文本哈希, 宽度量化, 字号量化, 展开态)` 缓存 [`RichUserLayout`]，消除每帧测量与绘制重复逐字排版；
//! 2. 为超长消息的早停截断提供低开销剩余折行数估算；
//! 3. 绘制折叠态底部柔和底色渐隐与紧凑「展开全部（共 N 行） / 收起 / 复制全文」气泡内嵌操作行。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use cpui_render::{Color, Font, Frame, Rect};

use super::ui;
use super::user_rich::{RichUserLayout, layout_user_bubble_content};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::view::{truncate_end, ui_text_small};

/// 触发用户气泡默认折叠的视觉正文行数阈值（超出 8 行时默认折叠）。
pub(super) const USER_BUBBLE_COLLAPSE_THRESHOLD: usize = 8;
/// 用户气泡折叠态默认展示的正文行数。
pub(super) const USER_BUBBLE_COLLAPSED_ROWS: usize = 6;
/// 展开态单条用户气泡的安全渲染行数上限（防万行粘贴拖死排版）。
pub(super) const USER_BUBBLE_MAX_EXPANDED_ROWS: usize = 400;
/// 折叠态顶部上下文附件胶囊最大展示行数（超出时末尾追加 `+N 项` 胶囊）。
pub(super) const USER_ATTACH_COLLAPSED_ROWS: usize = 2;
/// 气泡底端折叠/展开操作栏高度（逻辑像素）。
pub(super) const USER_FOLD_BAR_H: f32 = 24.0;
/// 气泡正文与底端折叠栏之间的垂直间距（逻辑像素）。
pub(super) const USER_FOLD_BAR_GAP: f32 = 6.0;

/// 缓存容量上限（覆盖单次长会话可见区及最近滚动窗口，采用真 LRU 淘汰防止长会话抖动）。
const MAX_CACHE_ENTRIES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct UserRichCacheKey {
    entry_id: u64,
    text_hash: u64,
    text_len: usize,
    image_count: usize,
    inner_max_q: u32,
    font_ui_q: u16,
    font_small_q: u16,
    expanded: bool,
}

#[derive(Default)]
struct UserRichCache {
    tick: u64,
    map: HashMap<UserRichCacheKey, (u64, Arc<RichUserLayout>)>,
}

impl UserRichCache {
    fn get(&mut self, key: &UserRichCacheKey) -> Option<Arc<RichUserLayout>> {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        let entry = self.map.get_mut(key)?;
        entry.0 = now;
        Some(Arc::clone(&entry.1))
    }

    fn insert(&mut self, key: UserRichCacheKey, value: Arc<RichUserLayout>) {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        if let std::collections::hash_map::Entry::Occupied(mut e) = self.map.entry(key) {
            e.insert((now, value));
            return;
        }
        if self.map.len() >= MAX_CACHE_ENTRIES
            && let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(&k, _)| k)
        {
            self.map.remove(&oldest);
        }
        self.map.insert(key, (now, value));
    }
}

thread_local! {
    static USER_RICH_CACHE: RefCell<UserRichCache> = RefCell::new(UserRichCache::default());
}

/// 计算字节切片的 64 位 FNV-1a 指纹（超过 2KB 时 O(1) 采样首/中/尾各 512 字节 + 长度，消除超大粘贴每帧全扫）。
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut mix = |slice: &[u8]| {
        for &b in slice {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    if bytes.len() <= 2048 {
        mix(bytes);
    } else {
        let len = bytes.len();
        let mid = len / 2 - 256;
        mix(&bytes[..512]);
        mix(&bytes[mid..mid + 512]);
        mix(&bytes[len - 512..]);
        mix(&len.to_le_bytes());
    }
    hash
}

/// 【Winc Agent】【用户气泡布局缓存】按内容、宽度与展开态获取或计算 [`RichUserLayout`]，
/// 确保同帧 `measure_user_entry` 与 `draw_user_entry` 严格复用同一份结果且零重复排版。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry_id`: 用户消息条目 ID
/// - `raw_text`: `Entry.text` 原文
/// - `image_count`: 附图数量
/// - `inner_max`: 气泡内可用最大逻辑宽度
/// - `expanded`: 当前条目是否已展开全文
///
/// 返回:
/// - 共享只读 [`Arc<RichUserLayout>`]
pub(super) fn get_or_layout_user_bubble(
    app: &App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    raw_text: &str,
    image_count: usize,
    inner_max: f32,
    expanded: bool,
) -> Arc<RichUserLayout> {
    let key = UserRichCacheKey {
        entry_id,
        text_hash: fnv1a_64(raw_text.as_bytes()),
        text_len: raw_text.len(),
        image_count,
        inner_max_q: (inner_max.max(0.0) * 2.0).round() as u32,
        font_ui_q: (app.fonts.ui.max(1.0) * 4.0).round() as u16,
        font_small_q: (app.fonts.ui_small.max(1.0) * 4.0).round() as u16,
        expanded,
    };
    if let Some(hit) = USER_RICH_CACHE.with(|c| c.borrow_mut().get(&key)) {
        return hit;
    }
    let computed = Arc::new(layout_user_bubble_content(
        app,
        frame,
        raw_text,
        image_count,
        inner_max,
        expanded,
    ));
    USER_RICH_CACHE.with(|c| c.borrow_mut().insert(key, Arc::clone(&computed)));
    computed
}

/// 低开销估算早停截断后剩余段落大致占用的视觉折行数（无需逐字调用 `frame.measure`）。
///
/// 参数:
/// - `remaining_paras`: 尚未排版的剩余逻辑段落切片
/// - `inner_max`: 气泡内可用最大逻辑宽度
/// - `font_size`: 正文字号（逻辑像素）
///
/// 返回:
/// - 估算的剩余视觉行数
pub(super) fn estimate_remaining_visual_lines(
    remaining_paras: &[&str],
    inner_max: f32,
    font_size: f32,
) -> usize {
    if remaining_paras.is_empty() {
        return 0;
    }
    let approx_units_per_line = (inner_max / (font_size.max(10.0) * 0.56)).max(8.0) as usize;
    let mut total = 0usize;
    for para in remaining_paras {
        if para.is_empty() {
            total += 1;
            continue;
        }
        let mut units = 0usize;
        for ch in para.chars() {
            units += if ch.is_ascii() { 1 } else { 2 };
        }
        total += units.div_ceil(approx_units_per_line).max(1);
    }
    total
}

/// 绘制折叠态末行底部柔和底色渐隐与内嵌「展开全部 / 收起 / 复制全文」操作行，返回绘制后的底部 `y`。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry_id`: 用户消息条目 ID
/// - `layout`: 富文本排版结果
/// - `origin_x`: 气泡正文左边界
/// - `body_bottom_y`: 正文最后一行底边纵坐标
/// - `inner_w`: 气泡内区实际可用宽度
/// - `bubble_bg`: 用户气泡底色
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 操作行绘制完毕后的底部纵坐标
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_user_fold_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    layout: &RichUserLayout,
    origin_x: f32,
    body_bottom_y: f32,
    inner_w: f32,
    bubble_bg: Color,
    clip: Rect,
) -> f32 {
    if !layout.collapsible {
        return body_bottom_y;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 1. 折叠态且存在可见正文时，在末行底缘叠加柔和同色渐隐，消除硬截断感
    if layout.collapsed && !layout.rows.is_empty() {
        let bands = [(12.0_f32, 4.0_f32, 0.20_f32), (8.0, 4.0, 0.48), (4.0, 4.0, 0.78)];
        for (up, h, a) in bands {
            let r = Rect::new(origin_x, body_bottom_y - up, inner_w, h);
            frame.rect_clipped(r, 0.0, bubble_bg.alpha(a), clip);
        }
    }

    // 2. 顶部极细分割线 + 紧凑操作栏
    let sep_y = (body_bottom_y + 2.0).round();
    frame.rect_clipped(
        Rect::new(origin_x, sep_y, inner_w, 1.0),
        0.0,
        ui::soft_divider(p).alpha(0.55),
        clip,
    );

    let bar_y = body_bottom_y + USER_FOLD_BAR_GAP;
    let bar_h = USER_FOLD_BAR_H;
    let cy = bar_y + bar_h / 2.0;

    // 3. 右侧可选「复制全文」按钮（当超过 400 行安全上限或长文展开且宽度充足时展示）
    let mut left_limit = origin_x + inner_w;
    let show_copy = layout.capped_at_max || (!layout.collapsed && layout.total_rows_est >= 20);
    if show_copy {
        let copy_lbl = if layout.capped_at_max {
            "复制全文"
        } else {
            "复制"
        };
        let copy_hit = AgentHit::UserBubbleCopy(entry_id);
        let copy_hov = hover == Some(copy_hit);
        let cw = frame.measure(Font::ui(app.fonts.ui_small), copy_lbl) + 14.0;
        if inner_w >= cw + 110.0 {
            let copy_r = Rect::new((origin_x + inner_w - cw).round(), bar_y + 1.0, cw, bar_h - 2.0);
            if copy_hov {
                frame.rect_clipped(copy_r, 6.0, p.hover, clip);
            }
            ui_text_small(
                frame,
                app,
                copy_r.x + 7.0,
                copy_r,
                copy_lbl,
                if copy_hov { p.text } else { p.text_muted },
                copy_r.intersect(clip),
            );
            app.hits.agent.push(copy_r.intersect(clip), copy_hit);
            left_limit = copy_r.x - 6.0;
        }
    }

    // 4. 左侧主切换按钮（「展开全部（共 N 行） ⌄」 / 「收起 ⌃」）
    let raw_label = if layout.collapsed {
        if layout.total_rows_est > USER_BUBBLE_COLLAPSED_ROWS {
            format!("展开全部（共 {} 行）", layout.total_rows_est)
        } else if layout.hidden_attachments > 0 {
            format!("展开全部附件（+{} 项）", layout.hidden_attachments)
        } else {
            "展开全部".to_owned()
        }
    } else if layout.capped_at_max {
        format!(
            "收起（已展示前 {} / {} 行）",
            USER_BUBBLE_MAX_EXPANDED_ROWS, layout.total_rows_est
        )
    } else {
        "收起".to_owned()
    };
    let toggle_hit = AgentHit::UserBubbleToggle(entry_id);
    let toggle_hov = hover == Some(toggle_hit);
    let max_lbl_w = (left_limit - origin_x - 20.0).max(24.0);
    let shown = truncate_end(frame, &raw_label, app.fonts.ui_small, max_lbl_w);
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &shown);
    let btn_w = (tw + 19.0).min((left_limit - origin_x).max(28.0));
    let btn_r = Rect::new(origin_x.round(), bar_y + 1.0, btn_w, bar_h - 2.0);
    if toggle_hov {
        frame.rect_clipped(btn_r, 6.0, p.hover, clip);
    }
    let ink = if toggle_hov { p.text } else { p.accent };
    ui_text_small(
        frame,
        app,
        btn_r.x + 4.0,
        btn_r,
        &shown,
        ink,
        btn_r.intersect(clip),
    );
    icons::chevron(
        frame,
        (btn_r.right() - 7.0, cy + 0.5),
        4.6,
        if layout.collapsed {
            Direction::Down
        } else {
            Direction::Up
        },
        ink,
        btn_r.intersect(clip),
    );
    app.hits.agent.push(btn_r.intersect(clip), toggle_hit);

    bar_y + bar_h
}
