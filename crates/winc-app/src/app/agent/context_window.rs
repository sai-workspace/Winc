//! 【Winc Agent】【上下文窗口状态与实时遥测聚合】汇总当前活跃会话在六大语义维度
//! （系统提示词 / 工具 / 技能 / 文件 / 工具结果 / 会话内容）的 Token 占比、提示词缓存命中率
//! 与每轮请求增长趋势，并提供上下文浮层打开、后台内核快照静默刷新与点击筛选处理。

use std::collections::HashMap;

use winc_agent::acp::{AcpCommand, SystemPromptSnapshot};
use winc_agent::transcript::{EntryKind, short_id};

pub(crate) use super::context_treemap::{build_treemap_tiles, format_ctx_tokens};
#[cfg(test)]
pub(crate) use super::context_treemap::sample_context_snapshot_for_test;
use super::hits::AgentHit;
use super::modals::AgentModal;
use super::App;
use crate::app::Focus;

/// 上下文占用六大语义分类（顺序与图例、筛选条保持一致）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ContextCategory {
    SystemPrompt,
    Tools,
    Skills,
    Files,
    ToolResults,
    Conversation,
}

impl ContextCategory {
    /// 按展示顺序排列的全部六大分类。
    pub(crate) const ALL: [Self; 6] = [
        Self::SystemPrompt,
        Self::Tools,
        Self::Skills,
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
            Self::Files => "文件",
            Self::ToolResults => "工具结果",
            Self::Conversation => "会话内容",
        }
    }

    /// 转换为筛选按钮槽位下标（`1..=6`，`0` 保留给「全部」）。
    pub(crate) const fn filter_slot(self) -> u8 {
        match self {
            Self::SystemPrompt => 1,
            Self::Tools => 2,
            Self::Skills => 3,
            Self::Files => 4,
            Self::ToolResults => 5,
            Self::Conversation => 6,
        }
    }

    /// 从筛选按钮槽位下标反查分类（`0` 返回 `None` 表示「全部」）。
    pub(crate) const fn from_filter_slot(slot: u8) -> Option<Self> {
        match slot {
            1 => Some(Self::SystemPrompt),
            2 => Some(Self::Tools),
            3 => Some(Self::Skills),
            4 => Some(Self::Files),
            5 => Some(Self::ToolResults),
            6 => Some(Self::Conversation),
            _ => None,
        }
    }
}

/// 上下文视图模式（Treemap 占比块 / 单元网格）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextViewMode {
    Treemap,
    Grid,
}

/// 上下文窗口中的单条明细项（供 Treemap 区块与底部「内容」明细列表共用）。
#[derive(Debug, Clone)]
pub(crate) struct ContextBreakdownItem {
    /// 展示名称（如 `t3_code`、`第 3 轮`、`agent 提示词`、`技能`）
    pub(crate) name: String,
    /// 所属六大分类
    pub(crate) category: ContextCategory,
    /// 占用 Token 数量
    pub(crate) tokens: u64,
    /// 聚合子项计数（`> 1` 时右侧展示 `×N`）
    pub(crate) count: usize,
    /// 可选轻灰标签胶囊（如 `MCP`、`skills`、`namespace`）
    pub(crate) tag: Option<String>,
}

/// 上下文窗口完整只读快照（支持实时会话汇总与离线测试注入）。
#[derive(Debug, Clone)]
pub(crate) struct ContextWindowSnapshot {
    /// 当前后端短名（如 `Codex` / `内置` / `AGY` / `Claude`）
    pub(crate) backend_label: String,
    /// 当前后端规范标识（用于图标配色）
    pub(crate) backend_id: String,
    /// 当前模型标识（如 `workbuddy/hy4std`）
    pub(crate) model_label: String,
    /// 当前会话标题与短 ID
    pub(crate) session_title: String,
    pub(crate) session_short_id: String,
    /// 是否为真实模型/内核计数（`false` 时展示「估算」）
    pub(crate) counted: bool,
    /// 当前已用上下文 Token 数
    pub(crate) used_tokens: u64,
    /// 模型有效上下文窗口总容量
    pub(crate) window_tokens: u64,
    /// 提示词缓存命中 Token 数与新增未命中 Token 数
    pub(crate) cached_tokens: u64,
    pub(crate) fresh_tokens: u64,
    /// 各项分类明细（按 `tokens` 降序排列）
    pub(crate) items: Vec<ContextBreakdownItem>,
    /// 本会话历史累计请求轮次趋势点（每个点为该次请求时的上下文 Token 数）
    pub(crate) history_points: Vec<u64>,
    /// 会话总轮数与累计模型请求次数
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

    /// 返回健康状态标签、副标题提示与级别（`0`=健康绿、`1`=偏高琥珀、`2`=紧张红）。
    pub(crate) fn health_status(&self) -> (&'static str, &'static str, u8) {
        let ratio = self.used_ratio();
        if ratio >= 0.88 {
            ("紧张", "建议压缩", 2)
        } else if ratio >= 0.65 {
            ("偏高", "余量适中", 1)
        } else {
            ("健康", "余量充足", 0)
        }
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

/// 上下文窗口交互浮层状态。
pub(crate) struct ContextWindowModalState {
    pub(crate) snapshot: ContextWindowSnapshot,
    pub(crate) view_mode: ContextViewMode,
    /// `None` 表示「全部」，`Some(cat)` 表示仅查看指定分类。
    pub(crate) filter: Option<ContextCategory>,
    /// 为 `true` 时展开全部明细项，默认折叠为前 8 项并显示「显示全部 N 项」。
    pub(crate) show_all: bool,
    /// 列表区域纵向滚动偏移（逻辑像素）。
    pub(crate) scroll: f32,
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

/// 粗略估算任意 UTF-8 文本占用的 Token 数（中文约 1.45 字/tok，ASCII 约 3.8 字符/tok）。
fn estimate_text_tokens(text: &str) -> u64 {
    if text.trim().is_empty() {
        return 0;
    }
    let mut ascii = 0usize;
    let mut non_ascii = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    ((ascii as f64 / 3.8) + (non_ascii as f64 / 1.45))
        .ceil()
        .max(1.0) as u64
}

impl App {
    /// 打开上下文窗口可视化浮层，并在内置内核存在活跃会话时静默拉取精确系统提示词快照以即时补全。
    pub(crate) fn open_agent_context_window(&mut self) {
        let snapshot = self.build_agent_context_window_snapshot();
        self.agent.modal = Some(AgentModal::Context(ContextWindowModalState::new(snapshot)));
        self.focus = Focus::AgentModal;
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
        self.focus = Focus::AgentModal;
        self.request_redraw();
    }

    /// 处理上下文窗口浮层内部的全部点击交互（视图切换 / 分类筛选 / 区块点击 / 展开收起）。
    ///
    /// 参数:
    /// - `hit`: 命中的上下文浮层控件枚举
    ///
    /// 返回:
    /// - 已消费该点击事件时返回 `true`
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
                let slot = self
                    .hits
                    .agent
                    .context_tile_tips
                    .get(idx)
                    .map(|(cat_slot, _)| *cat_slot);
                if let Some(cat_slot) = slot
                    && let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                {
                    let target = ContextCategory::from_filter_slot(cat_slot);
                    ctx.filter = if ctx.filter == target { None } else { target };
                    ctx.scroll = 0.0;
                    self.request_redraw();
                }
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

    /// 聚合当前活跃 Agent 标签页的完整上下文窗口快照（融合内核精确快照、缓存命中与逐轮对话占用）。
    ///
    /// 返回:
    /// - 可直接用于图表和列表渲染的只读 `ContextWindowSnapshot`
    pub(crate) fn build_agent_context_window_snapshot(&mut self) -> ContextWindowSnapshot {
        let backend_id = self.active_agent_backend_id();
        let backend_label = winc_agent::backend_display_badge(&backend_id);
        let model_label = self
            .agent
            .last_system_prompt
            .as_ref()
            .filter(|s| !s.model_label.trim().is_empty())
            .map(|s| s.model_label.clone())
            .unwrap_or_else(|| self.current_agent_model_label());
        let session_title = self
            .agent
            .transcript
            .title
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or("新对话")
            .to_owned();
        let session_short_id = self
            .agent
            .transcript
            .session_id
            .as_deref()
            .map(short_id)
            .unwrap_or_else(|| "pending".into());

        let mut items = Vec::new();

        // 1. 系统提示词、直连工具（按 MCP / namespace 聚合）与技能索引
        if let Some(sys) = self.agent.last_system_prompt.as_ref() {
            append_system_prompt_items(sys, &mut items);
        } else {
            let cwd = self.agent_cwd();
            let skill_count = self.agent.completion.skills_for(&cwd).len();
            if skill_count > 0 {
                items.push(ContextBreakdownItem {
                    name: "技能".into(),
                    category: ContextCategory::Skills,
                    tokens: (skill_count as u64 * 85).max(120),
                    count: skill_count,
                    tag: Some("skills".into()),
                });
            }
        }

        // 2. 附加文件上下文统计
        let mut file_tokens = 0u64;
        let mut file_count = 0usize;
        for ctx in &self.agent.attached_contexts {
            file_tokens = file_tokens.saturating_add(estimate_text_tokens(&ctx.body));
            file_count += 1;
        }

        // 3. 遍历当前对话流，按轮次聚合「会话内容」并按工具聚合「工具结果」与「文件」
        let mut turn_idx = 0usize;
        let mut cur_turn_tokens = 0u64;
        let mut tool_results_by_name: HashMap<String, (u64, usize)> = HashMap::new();
        let mut seen_tools: HashMap<String, usize> = HashMap::new();

        for entry in &self.agent.transcript.entries {
            match &entry.kind {
                EntryKind::User { .. } => {
                    if cur_turn_tokens > 0 && turn_idx > 0 {
                        items.push(ContextBreakdownItem {
                            name: format!("第 {turn_idx} 轮"),
                            category: ContextCategory::Conversation,
                            tokens: cur_turn_tokens,
                            count: 1,
                            tag: None,
                        });
                    }
                    turn_idx += 1;
                    cur_turn_tokens = estimate_text_tokens(&entry.text);
                }
                EntryKind::Assistant { .. } | EntryKind::Thought { .. } => {
                    if turn_idx == 0 {
                        turn_idx = 1;
                    }
                    cur_turn_tokens =
                        cur_turn_tokens.saturating_add(estimate_text_tokens(&entry.text));
                }
                EntryKind::Tool {
                    name,
                    output,
                    diffs,
                    kind,
                    ..
                } => {
                    *seen_tools.entry(name.clone()).or_default() += 1;
                    let out_tok = estimate_text_tokens(output)
                        + diffs
                            .iter()
                            .map(|d| {
                                estimate_text_tokens(&d.old_text) + estimate_text_tokens(&d.new_text)
                            })
                            .sum::<u64>();
                    if out_tok > 0 {
                        if matches!(kind.as_str(), "read") {
                            file_tokens = file_tokens.saturating_add(out_tok);
                            file_count += 1;
                        } else {
                            let e = tool_results_by_name.entry(name.clone()).or_default();
                            e.0 = e.0.saturating_add(out_tok);
                            e.1 += 1;
                        }
                    }
                }
                EntryKind::Plan { .. } | EntryKind::Notice { .. } => {}
            }
        }
        if cur_turn_tokens > 0 && turn_idx > 0 {
            items.push(ContextBreakdownItem {
                name: format!("第 {turn_idx} 轮"),
                category: ContextCategory::Conversation,
                tokens: cur_turn_tokens,
                count: 1,
                tag: None,
            });
        }
        if file_tokens > 0 {
            items.push(ContextBreakdownItem {
                name: if file_count > 1 {
                    format!("工作区文件 ({file_count})")
                } else {
                    "文件上下文".into()
                },
                category: ContextCategory::Files,
                tokens: file_tokens,
                count: file_count,
                tag: None,
            });
        }
        for (name, (tok, cnt)) in tool_results_by_name {
            items.push(ContextBreakdownItem {
                name,
                category: ContextCategory::ToolResults,
                tokens: tok,
                count: cnt,
                tag: None,
            });
        }
        if self.agent.last_system_prompt.is_none() && !seen_tools.is_empty() {
            let total_tools = seen_tools.len();
            items.push(ContextBreakdownItem {
                name: "已调用工具定义".into(),
                category: ContextCategory::Tools,
                tokens: (total_tools as u64 * 180).max(200),
                count: total_tools,
                tag: Some("tools".into()),
            });
        }

        // 4. 对齐真实模型上报的 `context_used` 与 `context_window`
        let measured_sum: u64 = items.iter().map(|i| i.tokens).sum();
        let reported_used = self.agent.transcript.context_used;
        let window_tokens = if self.agent.transcript.context_window > 0 {
            self.agent.transcript.context_window
        } else {
            200_000
        };
        if reported_used > measured_sum {
            let delta = reported_used - measured_sum;
            if self.agent.last_system_prompt.is_none() {
                items.push(ContextBreakdownItem {
                    name: "agent 提示词".into(),
                    category: ContextCategory::SystemPrompt,
                    tokens: delta,
                    count: 1,
                    tag: None,
                });
            } else if let Some(first_sys) = items
                .iter_mut()
                .find(|i| i.category == ContextCategory::SystemPrompt)
            {
                first_sys.tokens = first_sys.tokens.saturating_add(delta);
            }
        }
        let used_tokens = reported_used.max(measured_sum);
        items.sort_by_key(|i| std::cmp::Reverse(i.tokens));

        // 5. 提取提示词缓存命中数据与本会话增长趋势点
        let (cached_tokens, fresh_tokens, counted) =
            if let Some(u) = self.agent.last_turn_usage.as_ref() {
                (u.cached_read_tokens, u.input_tokens, true)
            } else if self.agent.transcript.total_cached_read > 0
                || self.agent.transcript.total_input > 0
            {
                (
                    self.agent.transcript.total_cached_read,
                    self.agent.transcript.total_input,
                    true,
                )
            } else {
                (
                    0,
                    used_tokens,
                    reported_used > 0 || self.agent.last_system_prompt.is_some(),
                )
            };

        let mut history_points = self.agent.context_history.clone();
        if history_points.is_empty() && used_tokens > 0 {
            history_points.push(used_tokens);
        }
        let request_count = (self.agent.context_requests as usize).max(history_points.len());

        ContextWindowSnapshot {
            backend_label,
            backend_id,
            model_label,
            session_title,
            session_short_id,
            counted,
            used_tokens,
            window_tokens,
            cached_tokens,
            fresh_tokens,
            items,
            history_points,
            turn_count: turn_idx,
            request_count,
        }
    }
}

/// 将内置内核上报的 `SystemPromptSnapshot` 拆分为系统提示词、工具分组与技能条目。
fn append_system_prompt_items(
    sys: &SystemPromptSnapshot,
    items: &mut Vec<ContextBreakdownItem>,
) {
    if sys.system_prompt_tokens > 0 {
        items.push(ContextBreakdownItem {
            name: "agent 提示词".into(),
            category: ContextCategory::SystemPrompt,
            tokens: sys.system_prompt_tokens,
            count: 1,
            tag: None,
        });
    }
    let runtime_tok: u64 = sys
        .runtime_contexts
        .iter()
        .map(|s| estimate_text_tokens(s))
        .sum();
    if runtime_tok > 0 {
        items.push(ContextBreakdownItem {
            name: "运行期上下文".into(),
            category: ContextCategory::SystemPrompt,
            tokens: runtime_tok,
            count: sys.runtime_contexts.len(),
            tag: None,
        });
    }

    let mut tool_groups: HashMap<(String, &'static str), (u64, usize)> = HashMap::new();
    for tool in sys
        .direct_tools
        .iter()
        .chain(sys.deferred_tools.iter().filter(|t| t.unlocked))
    {
        let (group_name, tag) = if let Some(rest) = tool.name.strip_prefix("mcp__")
            && let Some((server, _)) = rest.split_once("__")
        {
            (server.to_owned(), "MCP")
        } else if !tool.namespace.trim().is_empty() {
            let tag = if tool.namespace.contains("mcp") {
                "MCP"
            } else {
                "namespace"
            };
            (tool.namespace.clone(), tag)
        } else {
            (tool.name.clone(), "tool")
        };
        let entry = tool_groups.entry((group_name, tag)).or_default();
        entry.0 = entry.0.saturating_add(tool.estimated_tokens.max(1));
        entry.1 += 1;
    }
    for ((name, tag), (tok, cnt)) in tool_groups {
        items.push(ContextBreakdownItem {
            name,
            category: ContextCategory::Tools,
            tokens: tok,
            count: cnt,
            tag: Some(tag.to_owned()),
        });
    }

    if !sys.skills_summary.trim().is_empty() {
        let skill_tok = estimate_text_tokens(&sys.skills_summary).max(160);
        items.push(ContextBreakdownItem {
            name: "技能".into(),
            category: ContextCategory::Skills,
            tokens: skill_tok,
            count: 1,
            tag: Some("skills".into()),
        });
    }
}
