//! 【Winc Agent】【Read 工具预览有界 LRU 缓存】缓存展开态 `Read` 卡片的解析结果、
//! 本地 256KB 文件完整预览以及顶栏行号范围徽标，彻底消除单帧内 `measure` + `draw` 重复
//! 同步读盘（`fs::metadata`/`fs::read_to_string`）与行数组全量拷贝。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use super::read_parse::{ReadPreview, build_read_preview_with_full_file, read_header_range_badge};

/// Read 预览缓存最大槽位数（按最近使用时间戳真 LRU 淘汰）。
const MAX_READ_PREVIEW_CACHE: usize = 96;
/// 顶栏折叠行号范围徽标缓存最大槽位数。
const MAX_BADGE_CACHE: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ReadPreviewKey {
    entry_id: u64,
    output_len: usize,
    full_file: bool,
    probe_epoch: u64,
    path_hash: u64,
}

#[derive(Clone)]
struct ReadPreviewCacheEntry {
    last_used: u64,
    value: Option<(Arc<ReadPreview>, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BadgeKey {
    entry_id: u64,
    output_len: usize,
}

struct BadgeCacheEntry {
    last_used: u64,
    badge: Option<String>,
}

#[derive(Default)]
struct ReadCardCacheStore {
    tick: u64,
    previews: HashMap<ReadPreviewKey, ReadPreviewCacheEntry>,
    badges: HashMap<BadgeKey, BadgeCacheEntry>,
}

thread_local! {
    static READ_CARD_CACHE: RefCell<ReadCardCacheStore> = RefCell::new(ReadCardCacheStore::default());
}

/// 计算可选路径字符串的轻量 FNV-1a 哈希，避免在缓存键中每帧克隆路径 `String`。
fn hash_opt_str(s: Option<&str>) -> u64 {
    let Some(raw) = s else {
        return 0;
    };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in raw.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// 【Winc Agent】【读取缓存预览】按 `(entry_id, output_len, full_file, probe_epoch, path)` 获取
/// 或计算 `ReadPreview` 与 `can_view_full`，使同帧 `measure` 与 `draw` 零重复解析和零重复读盘。
///
/// 参数:
/// - `entry_id`: 时间线条目 ID
/// - `output`: 工具输出文本
/// - `raw_path`: 可选本地文件路径
/// - `raw_input`: 可选结构化入参
/// - `full_file`: 是否已切换为查看本地完整文件
/// - `probe_epoch`: 工作区文件系统变更纪元（文件变更后自动刷新本地预览）
///
/// 返回:
/// - `Some((Arc<ReadPreview>, 是否可展开查看完整本地文件))`
pub(super) fn cached_read_preview_with_full_file(
    entry_id: u64,
    output: &str,
    raw_path: Option<&str>,
    raw_input: Option<&Value>,
    full_file: bool,
    probe_epoch: u64,
) -> Option<(Arc<ReadPreview>, bool)> {
    let key = ReadPreviewKey {
        entry_id,
        output_len: output.len(),
        full_file,
        probe_epoch,
        path_hash: hash_opt_str(raw_path),
    };

    // 1. 命中真 LRU 缓存时仅 O(1) 克隆 Arc 指针并刷新使用序号
    let hit = READ_CARD_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if let Some(entry) = store.previews.get_mut(&key) {
            entry.last_used = now;
            return Some(entry.value.clone());
        }
        None
    });
    if let Some(cached) = hit {
        return cached;
    }

    // 2. 未命中时执行一次解析/探测并写入有界 LRU 缓存
    let computed = build_read_preview_with_full_file(output, raw_path, raw_input, full_file)
        .map(|(preview, can_full)| (Arc::new(preview), can_full));

    READ_CARD_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if store.previews.len() >= MAX_READ_PREVIEW_CACHE
            && !store.previews.contains_key(&key)
            && let Some(oldest) = store
                .previews
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
        {
            store.previews.remove(&oldest);
        }
        store.previews.insert(
            key,
            ReadPreviewCacheEntry {
                last_used: now,
                value: computed.clone(),
            },
        );
    });
    computed
}

/// 【Winc Agent】【读取折叠顶栏行号微标】按 `(entry_id, output_len)` 缓存行号范围字符串，
/// 避免折叠态 Read 卡片每帧重复规范化与解析全部输出文本。
///
/// 参数:
/// - `entry_id`: 时间线条目 ID
/// - `output`: 工具输出文本
/// - `raw_input`: 可选结构化入参
///
/// 返回:
/// - 格式化后的行号微标（如 `1–120`、`L42`）
pub(super) fn cached_read_header_range_badge(
    entry_id: u64,
    output: &str,
    raw_input: Option<&Value>,
) -> Option<String> {
    let key = BadgeKey {
        entry_id,
        output_len: output.len(),
    };
    let hit = READ_CARD_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if let Some(entry) = store.badges.get_mut(&key) {
            entry.last_used = now;
            return Some(entry.badge.clone());
        }
        None
    });
    if let Some(badge) = hit {
        return badge;
    }

    let badge = read_header_range_badge(output, raw_input);
    READ_CARD_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if store.badges.len() >= MAX_BADGE_CACHE
            && !store.badges.contains_key(&key)
            && let Some(oldest) = store
                .badges
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
        {
            store.badges.remove(&oldest);
        }
        store.badges.insert(
            key,
            BadgeCacheEntry {
                last_used: now,
                badge: badge.clone(),
            },
        );
    });
    badge
}

/// 清空 Read 工具卡片的本地预览与行号微标缓存（用于会话重置或显式测试隔离）。
#[allow(dead_code)]
pub(in crate::view::agent) fn clear_read_card_cache() {
    READ_CARD_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.previews.clear();
        store.badges.clear();
    });
}
