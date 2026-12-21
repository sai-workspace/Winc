//! 【Winc Agent】【上下文窗口状态模型与浮层交互】定义对齐 Magpie 七大语义分类的
//! 上下文窗口数据结构、健康度/余量计算以及浮层打开与点击筛选交互控制；
//! 具体文本估算、细项拆分与等比校准逻辑由同级 `context_collect` 模块承接。

use winc_agent::acp::AcpCommand;
use winc_agent::transcript::ContextHistoryPoint;

pub(crate) use super::context_collect::collect_context_window_snapshot;
pub(crate) use super::context_detail::{ContextDetailPiece, ContextDetailState};
pub(crate) use super::context_treemap::{
    build_treemap_tiles, build_waffle_cells, format_ctx_tokens,
};
#[cfg(test)]
pub(crate) use super::context_treemap::sample_context_snapshot_for_test;
use super::hits::AgentHit;
use super::modals::AgentModal;
use super::App;
use crate::app::Focus;

/// 上下文占用七大语义分类（顺序与 Magpie `PARTS`、图例及筛选条严格一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ContextCategory {
    SystemPrompt,
    Tools,
    Skills,
    Memory,
    Files,
    ToolResults,
    Conversation,
}

impl ContextCategory {
    /// 按展示顺序排列的全部七大分类。
    pub(crate) const ALL: [Self; 7] = [
        Self::SystemPrompt,
        Self::Tools,
        Self::Skills,
        Self::Memory,
        Self::Files,
        Self::ToolResults,
        Self::Conversation,
    ];

    /// 返回分类中文展示标签。
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::SystemPrompt => "系统提示词",
            Self::Tools => "工具",
            Self::Skills => "技能",
            Self::Memory => "记忆",
            Self::Files => "文件",
            Self::ToolResults => "工具结果",
            Self::Conversation => "会话内容",
        }
    }

    /// 转换为筛选按钮槽位下标（`1..=7`，`0` 保留给「全部」）。
    pub(crate) const fn filter_slot(self) -> u8 {
        match self {
            Self::SystemPrompt => 1,
            Self::Tools => 2,
            Self::Skills => 3,
            Self::Memory => 4,
            Self::Files => 5,
            Self::ToolResults => 6,
            Self::Conversation => 7,
        }
    }

    /// 从筛选按钮槽位下标反查分类（`0` 返回 `None` 表示「全部」）。
    pub(crate) const fn from_filter_slot(slot: u8) -> Option<Self> {
        match slot {
            1 => Some(Self::SystemPrompt),
            2 => Some(Self::Tools),
            3 => Some(Self::Skills),
            4 => Some(Self::Memory),
            5 => Some(Self::Files),
            6 => Some(Self::ToolResults),
            7 => Some(Self::Conversation),
            _ => None,
        }
    }
}

/// 上下文视图模式（Treemap 占比块 / 400 格单元网格）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextViewMode {
    Treemap,
    Grid,
}

/// 上下文窗口中的单条明细项（供 Treemap 区块与底部「内容」明细列表共用）。
#[derive(Debug, Clone)]
pub(crate) struct ContextBreakdownItem {
    /// 展示名称（如 `t3_code`、`第 3 轮`、`agent 提示词`、`src/view/header.rs`）
    pub(crate) name: String,
    /// 所属七大分类
    pub(crate) category: ContextCategory,
    /// 校准后占用 Token 数量
    pub(crate) tokens: u64,
    /// 聚合子项计数（`> 1` 时右侧展示 `×N`）
    pub(crate) count: usize,
    /// 可选轻灰标签胶囊（如 `MCP`、`skills`、`namespace`、`project`、`reminder`、`image`）
    pub(crate) tag: Option<String>,
    /// 该条目关联的详细内容片段（提示词全文、工具定义与 Schema、文件正文、工具结果与对话消息）
    pub(crate) pieces: Vec<ContextDetailPiece>,
}

/// 上下文窗口完整只读快照（严格满足 `sum(items) == used_tokens`）。
#[derive(Debug, Clone)]
pub(crate) struct ContextWindowSnapshot {
    pub(crate) backend_label: String,
    pub(crate) backend_id: String,
    pub(crate) model_label: String,
    pub(crate) session_title: String,
    pub(crate) session_short_id: String,
    /// 详情页顶部展示的内容来源说明（例如内置内核 KV 状态或外部 ACP 说明）
    pub(crate) prompt_provenance: String,
    /// 是否为真实模型/内核计数（`false` 时展示「估算」）
    pub(crate) counted: bool,
    /// 模型是否返回过可用的提示词缓存统计（`false` 时右侧缓存展示 `—`）
    pub(crate) cache_known: bool,
    pub(crate) used_tokens: u64,
    pub(crate) window_tokens: u64,
    pub(crate) cached_tokens: u64,
    pub(crate) fresh_tokens: u64,
    pub(crate) items: Vec<ContextBreakdownItem>,
    pub(crate) history_points: Vec<ContextHistoryPoint>,
    pub(crate) turn_count: usize,
    pub(crate) request_count: usize,
}

impl ContextWindowSnapshot {
    /// 返回剩余可用上下文 Token 数。
    pub(crate) fn free_tokens(&self) -> u64 {
        self.window_tokens.saturating_sub(self.used_tokens)
    }

    /// 返回上下文使用占比（`0.0..=1.0`）。
    pub(crate) fn used_ratio(&self) -> f32 {
        if self.window_tokens == 0 {
            return 0.0;
        }
        (self.used_tokens as f64 / self.window_tokens as f64).clamp(0.0, 1.0) as f32
    }

    /// 按 Magpie `health(fill)` 阈值返回健康状态标签与级别（`<75%` 健康、`<90%` 偏高、`>=90%` 紧张）。
    pub(crate) fn health_status(&self) -> (&'static str, u8) {
        let ratio = self.used_ratio();
        if ratio >= 0.90 {
            ("紧张", 2)
        } else if ratio >= 0.75 {
            ("偏高", 1)
        } else {
            ("健康", 0)
        }
    }

    /// 按 Magpie `headroom(series, free)` 中位数步长算法估算剩余可继续请求次数。
    pub(crate) fn headroom_requests(&self) -> Option<u64> {
        let free = self.free_tokens();
        if self.history_points.len() < 2 || free == 0 {
            return None;
        }
        let mut steps: Vec<u64> = Vec::new();
        for pair in self.history_points.windows(2) {
            let prev = pair[0].used_tokens;
            let cur = pair[1].used_tokens;
            if cur > prev && (cur as f64) >= (prev as f64) * 0.6 {
                steps.push(cur - prev);
            }
        }
        if steps.is_empty() {
            return None;
        }
        steps.sort_unstable();
        let median = steps[steps.len() / 2];
        (median > 0).then_some(free / median)
    }

    /// 返回已用上下文副标题（如 `已用 4% · 余量充足` 或 `已用 42% · 约可继续 18 次请求`）。
    pub(crate) fn used_subtitle(&self) -> String {
        if self.window_tokens == 0 {
            return "当前模型窗口容量未知".to_owned();
        }
        let used_pct = (self.used_ratio() * 100.0).round() as u32;
        let tail = match self.headroom_requests() {
            Some(n) if n >= 999 => "余量充足".to_owned(),
            Some(n) => format!("约可继续 {n} 次请求"),
            None => {
                if self.used_ratio() < 0.50 {
                    "余量充足".to_owned()
                } else {
                    format!("剩余 {}", format_ctx_tokens(self.free_tokens()))
                }
            }
        };
        format!("已用 {used_pct}% · {tail}")
    }

    /// 返回提示词缓存命中率百分比（`0.0..=100.0`）。
    pub(crate) fn cache_hit_percent(&self) -> f64 {
        let denom = self.cached_tokens.saturating_add(self.fresh_tokens);
        if denom == 0 {
            0.0
        } else {
            (self.cached_tokens as f64 / denom as f64) * 100.0
        }
    }

    /// 汇总指定分类下的总 Token 数。
    pub(crate) fn category_tokens(&self, cat: ContextCategory) -> u64 {
        self.items
            .iter()
            .filter(|i| i.category == cat)
            .map(|i| i.tokens)
            .sum()
    }
}


/// 【上下文窗口】【历史提示】接收请求序号、使用量与窗口上限，返回曲线悬停提示文案。
///
/// 参数:
/// - `index`: 从零开始的请求下标
/// - `used`: 该请求使用的上下文 Token 数
/// - `window`: 该请求对应的窗口上限（0 表示未知）
///
/// 返回:
/// - 形如 `第 45 个请求：376K / 1.05M（36%）` 的提示文本
pub(crate) fn history_point_label(index: usize, used: u64, window: u64) -> String {
    let n = index + 1;
    if window > 0 {
        let pct = ((used as f64 / window as f64) * 100.0).round() as u64;
        format!(
            "第 {n} 个请求：{} / {}（{pct}%）",
            format_ctx_tokens(used),
            format_ctx_tokens(window)
        )
    } else {
        format!("第 {n} 个请求：{} token", format_ctx_tokens(used))
    }
}

/// 上下文窗口交互浮层状态。
pub(crate) struct ContextWindowModalState {
    pub(crate) snapshot: ContextWindowSnapshot,
    pub(crate) view_mode: ContextViewMode,
    pub(crate) filter: Option<ContextCategory>,
    pub(crate) show_all: bool,
    pub(crate) scroll: f32,
    /// 非空时表示已从总览下钻至指定条目或分类的详细内容视图
    pub(crate) detail: Option<ContextDetailState>,
}

impl ContextWindowModalState {
    /// 基于给定上下文快照初始化浮层状态（默认 Treemap 视图、全部分类、前 8 项折叠）。
    pub(crate) fn new(snapshot: ContextWindowSnapshot) -> Self {
        Self {
            snapshot,
            view_mode: ContextViewMode::Treemap,
            filter: None,
            show_all: false,
            scroll: 0.0,
            detail: None,
        }
    }

    /// 异步收到最新系统提示词快照后替换底表，并无缝保留当前已打开的详情钻取视图。
    ///
    /// 参数:
    /// - `refreshed`: 新生成的完整上下文快照
    pub(crate) fn refresh_snapshot(&mut self, refreshed: ContextWindowSnapshot) {
        self.snapshot = refreshed;
        if let Some(detail) = &mut self.detail {
            detail.rebind_after_refresh(&self.snapshot);
        }
    }

    /// 返回当前筛选条件下的明细项下标列表。
    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        self.snapshot
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| self.filter.is_none_or(|want| item.category == want))
            .map(|(idx, _)| idx)
            .collect()
    }
}

impl App {
    /// 打开上下文窗口可视化浮层，并在内置内核存在活跃会话时静默拉取精确系统提示词快照以即时补全。
    pub(crate) fn open_agent_context_window(&mut self) {
        let snapshot = self.build_agent_context_window_snapshot();
        self.agent.modal = Some(AgentModal::Context(ContextWindowModalState::new(snapshot)));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        if self.active_agent_is_builtin()
            && let Some(sid) = self.agent.transcript.session_id.clone()
            && let Some(host) = &self.agent.host
        {
            self.agent.pending_context_refresh = true;
            let _ = host.send_to("builtin", AcpCommand::InspectSystemPrompt { session_id: sid });
        }
        self.request_redraw();
    }

    /// 使用指定快照直接打开上下文窗口浮层（供回归测试与离线快照验证使用）。
    #[cfg(test)]
    pub(crate) fn open_agent_context_window_with_snapshot(
        &mut self,
        snapshot: ContextWindowSnapshot,
    ) {
        self.agent.modal = Some(AgentModal::Context(ContextWindowModalState::new(snapshot)));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 处理上下文窗口浮层内部的全部点击交互（视图切换 / 分类筛选 / 区块点击 / 展开收起）。
    pub(crate) fn handle_agent_context_hit(&mut self, hit: AgentHit) -> bool {
        match hit {
            AgentHit::ContextViewMode(is_grid) => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal {
                    ctx.view_mode = if is_grid {
                        ContextViewMode::Grid
                    } else {
                        ContextViewMode::Treemap
                    };
                    self.request_redraw();
                }
                true
            }
            AgentHit::ContextFilter(slot) => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal {
                    let target = ContextCategory::from_filter_slot(slot);
                    ctx.filter = if target.is_some() && ctx.filter == target {
                        None
                    } else {
                        target
                    };
                    ctx.scroll = 0.0;
                    self.request_redraw();
                }
                true
            }
            AgentHit::ContextTile(idx) => {
                let target = self
                    .hits
                    .agent
                    .context_tile_tips
                    .get(idx)
                    .map(|(cat_slot, item_idx, _)| (*cat_slot, *item_idx));
                if let Some((cat_slot, item_idx)) = target
                    && let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                {
                    if let Some(i) = item_idx
                        && i < ctx.snapshot.items.len()
                    {
                        ctx.detail = Some(ContextDetailState::for_item(&ctx.snapshot, i));
                    } else if let Some(cat) = ContextCategory::from_filter_slot(cat_slot) {
                        ctx.detail = Some(ContextDetailState::for_category(&ctx.snapshot, cat));
                    }
                    self.request_redraw();
                }
                true
            }
            AgentHit::ContextHistoryPoint(_) => true,
            AgentHit::ContextRow(item_idx) => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                    && item_idx < ctx.snapshot.items.len()
                {
                    ctx.detail = Some(ContextDetailState::for_item(&ctx.snapshot, item_idx));
                    self.request_redraw();
                }
                true
            }
            AgentHit::ContextDetail(action) => {
                self.handle_agent_context_detail_hit(action);
                true
            }
            AgentHit::ContextExpandAll => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal {
                    ctx.show_all = !ctx.show_all;
                    if !ctx.show_all {
                        ctx.scroll = 0.0;
                    }
                    self.request_redraw();
                }
                true
            }
            _ => false,
        }
    }

    /// 聚合当前活跃 Agent 标签页的完整上下文窗口快照。
    pub(crate) fn build_agent_context_window_snapshot(&mut self) -> ContextWindowSnapshot {
        collect_context_window_snapshot(self)
    }
}
