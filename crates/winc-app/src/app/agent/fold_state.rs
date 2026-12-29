//! 【Winc Agent】【时间线折叠与读取逐级展开状态】管理读取/搜索工具卡片的三档展开
//! （少量预览 / 增量展开 / 全部展开 / 查看本地完整文件）及回合末尾改动清单折叠态。

use std::collections::{HashMap, HashSet};

use winc_agent::transcript::{EntryKind, ThoughtDisplay};

use super::subagent_view::ChildAgentViewSource;
use super::App;

/// 时间线顶部吸顶粘滞标题栏点击后需要执行的收起目标动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StickyFoldAction {
    /// 收起指定 ID 的超长思考过程块
    Thought(u64),
    /// 收起指定 ID 的展开工具卡片
    Tool(u64),
    /// 收起指定 ID 的展开探索/读取聚合组
    ReadGroup(u64),
    /// 收起指定回合 ID 的展开工作过程（`worked Xs`）
    TurnWork(u64),
    /// 收起指定 ID 的展开长用户消息气泡
    UserBubble(u64),
    /// 收起指定回合 ID 的改动文件列表卡片
    TurnChanges(u64),
    /// 收起指定 ID 的展开任务计划快照卡片
    Plan(u64),
}

/// 本帧顶部吸顶折叠标题栏对应的收起目标、内容锚点与悬停提示。
#[derive(Debug, Clone)]
pub(crate) struct StickyFoldTarget {
    /// 点击后需要收起的具体内容块动作
    pub(crate) action: StickyFoldAction,
    /// 目标内容块在时间线内容坐标系中的顶部纵坐标（用于收起后锚定回位）
    pub(crate) content_top: f32,
    /// 吸顶条在时间线视口内的顶部偏移量（逻辑像素），确保收起后原标题栏原位承接
    pub(crate) top_offset: f32,
    /// 供悬停提示使用的简洁说明文案
    pub(crate) tooltip: String,
}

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
    /// 【上下文压缩】【阅读位置】点击标题后，下一次排版按新高度决定是否继续跟随
    pub(crate) compaction_toggled: bool,
    /// Bot 和 Worker 默认展示过程，每个回合保留独立的手动选择
    pub(crate) show_work: bool,
    work_overrides: HashMap<u64, bool>,
    /// 用户主动展开查看全文的长用户消息气泡 ID 集合（默认超 8 行折叠展示前 6 行）
    expanded_user_bubbles: HashSet<u64>,
}

impl TimelineFoldState {
    /// 【Winc Agent】【子会话】返回默认展示执行过程的独立折叠状态
    pub(crate) fn for_worker() -> Self {
        Self { show_work: true, ..Self::default() }
    }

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

    /// 幂等收起指定回合末尾改动文件列表卡片。
    pub(crate) fn collapse_turn_changes(&mut self, turn_id: u64) {
        self.collapsed_turn_changes.insert(turn_id);
    }

    /// 【Winc Agent】【过程展示】按回合 `turn_id` 返回用户选择或当前会话默认值
    pub(crate) fn is_turn_work_expanded(&self, turn_id: u64) -> bool {
        self.work_overrides.get(&turn_id).copied().unwrap_or(self.show_work)
    }

    /// 切换指定已完成回合最终答复前工作过程的展开/收起状态。
    ///
    /// 参数:
    /// - `turn_id`: 该回合最终助手正文的条目 ID
    pub(crate) fn toggle_turn_work(&mut self, turn_id: u64) {
        let expanded = !self.is_turn_work_expanded(turn_id);
        self.work_overrides.insert(turn_id, expanded);
    }

    /// 幂等收起指定已完成回合的工作过程（`worked Xs`）。
    pub(crate) fn collapse_turn_work(&mut self, turn_id: u64) {
        self.work_overrides.insert(turn_id, false);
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

    /// 幂等收起指定长用户消息气泡。
    pub(crate) fn collapse_user_bubble(&mut self, entry_id: u64) {
        self.expanded_user_bubbles.remove(&entry_id);
    }
}

impl App {
    /// 点击时间线顶部吸顶粘滞标题栏：收起当前正在浏览的超长展开块，并将滚动位置平滑锚定至该块标题原位，
    /// 避免收起后视口跳失阅读位置。同时兼容主会话时间线与子 Agent 视图时间线。
    pub(in crate::app::agent) fn collapse_agent_sticky_fold(&mut self) {
        let Some(target) = self.hits.agent.sticky_fold.clone() else {
            return;
        };
        let anchor_scroll = (target.content_top - target.top_offset).max(0.0);

        // 1. 子 Agent 视图激活时：直接更新子视图独立折叠集合与滚动位置，避免污染主会话状态
        if let Some(cv) = &mut self.agent.child_view {
            match target.action {
                StickyFoldAction::Thought(entry_id) => {
                    cv.expanded_thoughts.remove(&entry_id);
                    if let ChildAgentViewSource::Subagent { transcript, .. } = &mut cv.source
                        && let Some(entry) =
                            transcript.entries.iter_mut().find(|e| e.id == entry_id)
                        && let EntryKind::Thought { display, .. } = &mut entry.kind
                        && *display == ThoughtDisplay::Expanded
                    {
                        *display = ThoughtDisplay::Collapsed;
                    }
                }
                StickyFoldAction::Tool(entry_id) => {
                    if !cv.expanded_tools.remove(&entry_id) {
                        cv.expanded_tools.insert(entry_id);
                    }
                }
                StickyFoldAction::ReadGroup(group_id) => {
                    cv.expanded_read_groups.remove(&group_id);
                }
                StickyFoldAction::TurnWork(turn_id) => {
                    cv.fold_state.collapse_turn_work(turn_id);
                }
                StickyFoldAction::UserBubble(entry_id) => {
                    cv.fold_state.collapse_user_bubble(entry_id);
                }
                StickyFoldAction::TurnChanges(turn_id) => {
                    cv.fold_state.collapse_turn_changes(turn_id);
                }
                StickyFoldAction::Plan(entry_id) => {
                    cv.expanded_plans.remove(&entry_id);
                }
            }
            cv.auto_follow = false;
            cv.scroll = anchor_scroll;
            self.request_redraw();
            return;
        }

        // 2. 主会话时间线：执行对应块的收起动作并锚定滚动位置至标题栏原位
        match target.action {
            StickyFoldAction::Thought(entry_id) => {
                self.agent.expanded_thoughts.remove(&entry_id);
                self.collapse_expanded_thought_display(entry_id);
            }
            StickyFoldAction::Tool(entry_id) => {
                if !self.agent.expanded_tools.remove(&entry_id) {
                    self.agent.expanded_tools.insert(entry_id);
                }
            }
            StickyFoldAction::ReadGroup(group_id) => {
                self.agent.expanded_read_groups.remove(&group_id);
            }
            StickyFoldAction::TurnWork(turn_id) => {
                self.agent.fold_state.collapse_turn_work(turn_id);
            }
            StickyFoldAction::UserBubble(entry_id) => {
                self.agent.fold_state.collapse_user_bubble(entry_id);
            }
            StickyFoldAction::TurnChanges(turn_id) => {
                self.agent.fold_state.collapse_turn_changes(turn_id);
            }
            StickyFoldAction::Plan(entry_id) => {
                self.agent.expanded_plans.remove(&entry_id);
            }
        }
        self.agent.auto_follow = false;
        self.agent.timeline_scroll_target = None;
        self.agent.timeline_scroll = anchor_scroll;
        self.request_redraw();
    }

    /// 若指定思考条目在转录模型中处于 `ThoughtDisplay::Expanded`，将其降回 `Collapsed` 并返回 `true`。
    ///
    /// 参数:
    /// - `entry_id`: 思考条目 ID
    ///
    /// 返回:
    /// - 原先模型态是否为强制展开态
    pub(in crate::app::agent) fn collapse_expanded_thought_display(&mut self, entry_id: u64) -> bool {
        use winc_agent::transcript::{EntryKind, ThoughtDisplay};
        if let Some(entry) = self
            .agent
            .transcript
            .entries
            .iter_mut()
            .find(|e| e.id == entry_id)
            && let EntryKind::Thought { display, .. } = &mut entry.kind
            && *display == ThoughtDisplay::Expanded
        {
            *display = ThoughtDisplay::Collapsed;
            return true;
        }
        false
    }
}
