//! 【Winc Agent】【时间线折叠与读取逐级展开状态】管理读取/搜索工具卡片的三档展开
//! （少量预览 / 增量展开 / 全部展开 / 查看本地完整文件）及回合末尾改动清单折叠态。

use std::collections::{HashMap, HashSet};

/// 展开态读取/检索卡片默认展示的少量预览行数。
pub(crate) const INITIAL_READ_PREVIEW_LINES: usize = 16;

/// 每次点击「展开更多」增量揭示的行数步长（对齐 TUI 交互节奏）。
pub(crate) const READ_REVEAL_STEP: usize = 40;

/// 单张卡片全量展开时的安全上限，防止极端大文件导致排版卡顿。
pub(crate) const MAX_READ_PREVIEW_LINES: usize = 400;

/// 时间线读取卡片逐级展开与回合改动汇总折叠状态集合。
#[derive(Default)]
pub(crate) struct TimelineFoldState {
    /// 各读取/检索条目当前已揭示的行数上限（缺省为 `INITIAL_READ_PREVIEW_LINES`，`usize::MAX` 表示全部展开）
    reveal_limits: HashMap<u64, usize>,
    /// 已切换为「查看本地完整文件」的读取工具条目集合
    full_files: HashSet<u64>,
    /// 用户主动收起的回合末尾改动汇总卡 ID 集合（默认展开）
    collapsed_turn_changes: HashSet<u64>,
    /// 用户主动展开的已完成回合工作过程 ID 集合（默认收起到 `worked 22s` 中）
    expanded_turn_works: HashSet<u64>,
    /// 用户主动展开查看全文的长用户消息气泡 ID 集合（默认超 8 行折叠展示前 6 行）
    expanded_user_bubbles: HashSet<u64>,
}

impl TimelineFoldState {
    /// 返回指定条目当前应展示的最大源码/结果行数。
    ///
    /// 参数:
    /// - `entry_id`: 工具条目唯一标识
    /// - `legacy_full`: 兼容既有 `expanded_full_outputs` 全量展开标志
    ///
    /// 返回:
    /// - 当前生效的最大展示行数
    pub(crate) fn effective_limit(&self, entry_id: u64, legacy_full: bool) -> usize {
        if legacy_full {
            return MAX_READ_PREVIEW_LINES;
        }
        match self.reveal_limits.get(&entry_id).copied() {
            Some(usize::MAX) => MAX_READ_PREVIEW_LINES,
            Some(n) => n.clamp(INITIAL_READ_PREVIEW_LINES, MAX_READ_PREVIEW_LINES),
            None => INITIAL_READ_PREVIEW_LINES,
        }
    }

    /// 判断指定条目当前是否处于全量展开态（展示全部行或超过少量预览上限）。
    #[cfg(test)]
    pub(crate) fn is_fully_revealed(&self, entry_id: u64, total_lines: usize, legacy_full: bool) -> bool {
        self.effective_limit(entry_id, legacy_full) >= total_lines.min(MAX_READ_PREVIEW_LINES)
    }

    /// 增量多展开一步（`+40` 行）。
    pub(crate) fn reveal_step(&mut self, entry_id: u64) {
        let cur = self.effective_limit(entry_id, false);
        let next = cur.saturating_add(READ_REVEAL_STEP).min(MAX_READ_PREVIEW_LINES);
        self.reveal_limits.insert(entry_id, next);
    }

    /// 一次性展开至全部剩余行。
    pub(crate) fn reveal_all(&mut self, entry_id: u64) {
        self.reveal_limits.insert(entry_id, usize::MAX);
    }

    /// 退回为少量预览（仅展示前 16 行，保持卡片展开状态）。
    pub(crate) fn reset_to_preview(&mut self, entry_id: u64) {
        self.reveal_limits.remove(&entry_id);
        self.full_files.remove(&entry_id);
    }

    /// 开启指定读取条目的「查看完整本地文件」模式并同步展开全文。
    pub(crate) fn enable_full_file(&mut self, entry_id: u64) {
        self.full_files.insert(entry_id);
        self.reveal_limits.insert(entry_id, usize::MAX);
    }

    /// 判断指定读取条目是否已处于查看完整本地文件模式。
    pub(crate) fn is_full_file(&self, entry_id: u64) -> bool {
        self.full_files.contains(&entry_id)
    }

    /// 判断指定回合末尾改动文件列表卡片当前是否展开（默认展开）。
    pub(crate) fn is_turn_changes_expanded(&self, turn_id: u64) -> bool {
        !self.collapsed_turn_changes.contains(&turn_id)
    }

    /// 切换指定回合末尾改动文件列表卡片的展开/收起状态。
    pub(crate) fn toggle_turn_changes(&mut self, turn_id: u64) {
        if !self.collapsed_turn_changes.remove(&turn_id) {
            self.collapsed_turn_changes.insert(turn_id);
        }
    }

    /// 判断指定已完成回合最终答复前的工作过程是否已展开（默认收起至 `worked Xs`）。
    ///
    /// 参数:
    /// - `turn_id`: 该回合最终助手正文的条目 ID
    ///
    /// 返回:
    /// - 已由用户点击展开时返回 `true`，默认收起时返回 `false`
    pub(crate) fn is_turn_work_expanded(&self, turn_id: u64) -> bool {
        self.expanded_turn_works.contains(&turn_id)
    }

    /// 切换指定已完成回合最终答复前工作过程的展开/收起状态。
    ///
    /// 参数:
    /// - `turn_id`: 该回合最终助手正文的条目 ID
    pub(crate) fn toggle_turn_work(&mut self, turn_id: u64) {
        if !self.expanded_turn_works.remove(&turn_id) {
            self.expanded_turn_works.insert(turn_id);
        }
    }

    /// 判断指定长用户消息气泡当前是否处于展开态（默认 `false` 即超过阈值时折叠）。
    ///
    /// 参数:
    /// - `entry_id`: 用户消息条目唯一标识
    ///
    /// 返回:
    /// - 已展开全文时返回 `true`
    pub(crate) fn is_user_bubble_expanded(&self, entry_id: u64) -> bool {
        self.expanded_user_bubbles.contains(&entry_id)
    }

    /// 切换指定长用户消息气泡的展开/收起状态。
    ///
    /// 参数:
    /// - `entry_id`: 用户消息条目唯一标识
    pub(crate) fn toggle_user_bubble(&mut self, entry_id: u64) {
        if !self.expanded_user_bubbles.remove(&entry_id) {
            self.expanded_user_bubbles.insert(entry_id);
        }
    }
}
