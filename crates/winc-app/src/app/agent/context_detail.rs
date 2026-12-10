//! 【Winc Agent】【上下文窗口详情钻取模型与交互引擎】参考 Magpie `ctxtext.js` 设计，
//! 承载上下文七大分类明细项的原始内容片段（系统提示词、工具描述与 JSON Schema、技能块、
//! 运行期提醒、读取文件、工具结果与对话轮次），以及详情页展开折叠、渐进揭示、一键复制与返回交互。

use std::collections::{HashMap, HashSet};

use winc_agent::acp::{ToolDefinitionSnapshot, ToolDiff};

use super::context_treemap::format_ctx_tokens;
use super::context_window::{ContextBreakdownItem, ContextCategory, ContextWindowSnapshot};
use super::modals::AgentModal;
use super::App;

/// 单段正文默认首次展示的字符上限（防止超大文件单帧排版卡顿，参考 Magpie `TEXT_STEP`）。
pub(crate) const DEFAULT_REVEAL_CHARS: usize = 12_000;
/// 每次点击「展开更多」增量揭示的字符步长。
pub(crate) const REVEAL_STEP_CHARS: usize = 20_000;

/// 详情视图中单个内容片段的语义角色（对齐 Magpie `ROLE_NAMES`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextPieceRole {
    System,
    ToolDef,
    Skill,
    Memory,
    File,
    User,
    Thinking,
    Assistant,
    ToolCall,
    ToolResult,
    Image,
    Note,
}

impl ContextPieceRole {
    /// 返回角色中文展示标签。
    ///
    /// 返回:
    /// - 简短稳定的角色标签文本
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::System => "系统提示词",
            Self::ToolDef => "工具定义",
            Self::Skill => "技能",
            Self::Memory => "运行期提醒",
            Self::File => "文件内容",
            Self::User => "用户",
            Self::Thinking => "思考",
            Self::Assistant => "助手",
            Self::ToolCall => "工具调用",
            Self::ToolResult => "工具结果",
            Self::Image => "图片",
            Self::Note => "说明",
        }
    }
}

/// 归属于某条上下文细项的一段可查看与可复制原始内容。
#[derive(Debug, Clone)]
pub(crate) struct ContextDetailPiece {
    /// 内容语义角色
    pub(crate) role: ContextPieceRole,
    /// 等宽标识符（如工具名、文件路径、技能名；无特定标识时为空）
    pub(crate) name: String,
    /// 轻量附加元信息（如命名空间、暴露方式、协议模式）
    pub(crate) meta: String,
    /// 该片段独立估算 Token 数（为 `0` 时界面省略显示）
    pub(crate) tokens: u64,
    /// 完整未截断的正文 / JSON Schema / 差异文本
    pub(crate) text: String,
}

/// 上下文详情视图的查看范围（单项详情 / 分类全部条目）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextDetailScope {
    /// 聚焦查看 `snapshot.items[idx]` 单条明细
    Item(usize),
    /// 汇总查看指定分类下的全部明细项
    Category(ContextCategory),
}

/// 上下文详情视图内部的轻量交互命中枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextDetailHit {
    /// 返回上下文窗口总览页
    Back,
    /// 直接打开指定分类的全部详情（由图例或 400 格网格触发）
    OpenCategory(ContextCategory),
    /// 在单项详情页中一键切换为查看所属分类全部条目
    ShowCategoryAll,
    /// 一键全部展开或全部收起当前详情页中的手风琴条目
    ToggleExpandAll,
    /// 复制当前详情页全部完整文本到剪贴板
    CopyAll,
    /// 展开或收起当前详情页第 `idx` 个手风琴条目
    ToggleEntry(usize),
    /// 点击详情页顶部吸顶粘滞标题栏收起第 `idx` 个长手风琴条目并回锚其原顶部位置
    CollapseStickyEntry(usize),
    /// 复制 `snapshot.items[item_idx].pieces[piece_idx]` 的完整文本
    CopyPiece(usize, usize),
    /// 为 `snapshot.items[item_idx].pieces[piece_idx]` 增量揭示更多正文字符
    RevealMore(usize, usize),
}

/// 上下文窗口钻取至详细内容查看时的交互状态。
#[derive(Debug, Clone)]
pub(crate) struct ContextDetailState {
    /// 当前查看范围（单项或整分类）
    pub(crate) scope: ContextDetailScope,
    /// 详情视口纵向滚动偏移（逻辑像素）
    pub(crate) scroll: f32,
    /// 当前处于展开状态的手风琴下标集合（单项模式为 piece 下标，分类模式为分类内条目序号）
    pub(crate) expanded: HashSet<usize>,
    /// 各 `(item_idx, piece_idx)` 已揭示字符上限表
    pub(crate) revealed_chars: HashMap<(usize, usize), usize>,
    /// 单项模式下的稳定业务定位键 `(分类, 名称, 标签)`，供异步刷新快照时无缝重绑定
    pub(crate) anchor_key: Option<(ContextCategory, String, Option<String>)>,
    /// 本帧顶部吸顶手风琴条对应卡片在内容坐标系中的顶部纵坐标（用于收起时回锚视口）
    pub(crate) sticky_anchor_scroll: Option<f32>,
}

impl ContextDetailState {
    /// 打开单条明细项的详情状态（`<= 4` 个子片段默认全展开，超出则展开前 2 项）。
    ///
    /// 参数:
    /// - `snapshot`: 当前上下文窗口快照
    /// - `item_idx`: 目标明细项在 `snapshot.items` 中的下标
    ///
    /// 返回:
    /// - 初始化完成的 `ContextDetailState`
    pub(crate) fn for_item(snapshot: &ContextWindowSnapshot, item_idx: usize) -> Self {
        let mut expanded = HashSet::new();
        let mut anchor_key = None;
        if let Some(item) = snapshot.items.get(item_idx) {
            anchor_key = Some((item.category, item.name.clone(), item.tag.clone()));
            let auto_open = if item.pieces.len() <= 4 {
                item.pieces.len()
            } else {
                2
            };
            for i in 0..auto_open {
                expanded.insert(i);
            }
        }
        Self {
            scope: ContextDetailScope::Item(item_idx),
            scroll: 0.0,
            expanded,
            revealed_chars: HashMap::new(),
            anchor_key,
            sticky_anchor_scroll: None,
        }
    }

    /// 打开指定分类全部明细项的详情状态（单条目分类直接切入该项详情，多条目分类默认展开首项小条目）。
    ///
    /// 参数:
    /// - `snapshot`: 当前上下文窗口快照
    /// - `category`: 目标上下文语义分类
    ///
    /// 返回:
    /// - 初始化完成的 `ContextDetailState`
    pub(crate) fn for_category(
        snapshot: &ContextWindowSnapshot,
        category: ContextCategory,
    ) -> Self {
        let cat_indices = category_item_indices(snapshot, category);
        if cat_indices.len() == 1 {
            return Self::for_item(snapshot, cat_indices[0]);
        }
        let mut expanded = HashSet::new();
        if let Some(&first_idx) = cat_indices.first()
            && snapshot
                .items
                .get(first_idx)
                .is_some_and(|it| it.pieces.len() <= 4)
        {
            expanded.insert(0);
        }
        Self {
            scope: ContextDetailScope::Category(category),
            scroll: 0.0,
            expanded,
            revealed_chars: HashMap::new(),
            anchor_key: None,
            sticky_anchor_scroll: None,
        }
    }

    /// 返回指定片段当前允许展示的最大字符数。
    ///
    /// 参数:
    /// - `item_idx`: 明细项下标
    /// - `piece_idx`: 片段下标
    ///
    /// 返回:
    /// - 当前揭示字符数上限
    pub(crate) fn reveal_limit(&self, item_idx: usize, piece_idx: usize) -> usize {
        self.revealed_chars
            .get(&(item_idx, piece_idx))
            .copied()
            .unwrap_or(DEFAULT_REVEAL_CHARS)
    }

    /// 返回当前详情页所属的上下文语义分类。
    ///
    /// 参数:
    /// - `snapshot`: 当前上下文窗口快照
    ///
    /// 返回:
    /// - 语义分类枚举值
    pub(crate) fn category(&self, snapshot: &ContextWindowSnapshot) -> ContextCategory {
        match self.scope {
            ContextDetailScope::Item(idx) => snapshot
                .items
                .get(idx)
                .map_or(ContextCategory::SystemPrompt, |it| it.category),
            ContextDetailScope::Category(cat) => cat,
        }
    }

    /// 当异步 `SystemPromptSnapshot` 到达并替换上下文快照后，无感重绑定当前详情定位。
    ///
    /// 参数:
    /// - `snapshot`: 刷新后的最新上下文窗口快照
    pub(crate) fn rebind_after_refresh(&mut self, snapshot: &ContextWindowSnapshot) {
        match self.scope {
            ContextDetailScope::Item(_) => {
                if let Some((cat, name, tag)) = self.anchor_key.clone() {
                    if let Some(new_idx) = snapshot
                        .items
                        .iter()
                        .position(|it| it.category == cat && it.name == name && it.tag == tag)
                    {
                        self.scope = ContextDetailScope::Item(new_idx);
                        if self.expanded.is_empty() {
                            let len = snapshot.items[new_idx].pieces.len();
                            for i in 0..if len <= 4 { len } else { 2 } {
                                self.expanded.insert(i);
                            }
                        }
                    } else {
                        *self = Self::for_category(snapshot, cat);
                    }
                }
            }
            ContextDetailScope::Category(cat) => {
                let cat_indices = category_item_indices(snapshot, cat);
                if cat_indices.len() == 1 {
                    *self = Self::for_item(snapshot, cat_indices[0]);
                } else {
                    self.expanded.retain(|&pos| pos < cat_indices.len());
                    if self.expanded.is_empty() && !cat_indices.is_empty() {
                        self.expanded.insert(0);
                    }
                }
            }
        }
    }
}

/// 返回快照中属于指定分类的全部明细项下标（保持降序排列）。
///
/// 参数:
/// - `snapshot`: 当前上下文窗口快照
/// - `cat`: 目标上下文分类
///
/// 返回:
/// - 匹配的 `snapshot.items` 下标列表
pub(crate) fn category_item_indices(
    snapshot: &ContextWindowSnapshot,
    cat: ContextCategory,
) -> Vec<usize> {
    snapshot
        .items
        .iter()
        .enumerate()
        .filter_map(|(i, it)| (it.category == cat).then_some(i))
        .collect()
}

/// 按字符边界安全截取文本前缀，返回 `(前缀切片, 剩余字符数)`。
///
/// 参数:
/// - `text`: 原始完整文本
/// - `max_chars`: 允许保留的最大字符数
///
/// 返回:
/// - `(截断前缀, 尚未展示的剩余字符数)`
pub(crate) fn slice_chars_prefix(text: &str, max_chars: usize) -> (&str, usize) {
    let mut chars = text.char_indices();
    if let Some((byte_idx, _)) = chars.nth(max_chars) {
        let remaining = 1 + chars.count();
        (&text[..byte_idx], remaining)
    } else {
        (text, 0)
    }
}

/// 将单条明细项下属所有片段的估算 Token 按比例校准至该条目校准后的 `item_tokens`。
///
/// 参数:
/// - `pieces`: 待校准的详情片段切片
/// - `item_tokens`: 该条目校准后的最终 Token 总数
pub(crate) fn calibrate_pieces_to_item(pieces: &mut [ContextDetailPiece], item_tokens: u64) {
    if pieces.is_empty() || item_tokens == 0 {
        return;
    }
    let raw_sum: u64 = pieces.iter().map(|p| p.tokens).sum();
    if raw_sum == 0 {
        return;
    }
    let scale = item_tokens as f64 / raw_sum as f64;
    let mut sum = 0u64;
    for pc in pieces.iter_mut() {
        if pc.tokens > 0 {
            let scaled = ((pc.tokens as f64) * scale + 0.5).floor() as u64;
            pc.tokens = scaled.max(1);
            sum = sum.saturating_add(pc.tokens);
        }
    }
    if sum != item_tokens
        && let Some(biggest) = pieces.iter_mut().max_by_key(|p| p.tokens)
    {
        if item_tokens > sum {
            biggest.tokens = biggest.tokens.saturating_add(item_tokens - sum);
        } else {
            biggest.tokens = biggest.tokens.saturating_sub(sum - item_tokens);
        }
    }
}

/// 将单条 `ToolDefinitionSnapshot` 格式化为可读的工具描述与缩进 JSON 参数 Schema。
///
/// 参数:
/// - `tool`: 工具定义快照
///
/// 返回:
/// - 带结构分节标题的可读纯文本
pub(crate) fn format_tool_definition_text(tool: &ToolDefinitionSnapshot) -> String {
    // 1. 组装工具描述段落
    let mut out = String::new();
    let desc = tool.description.trim();
    if !desc.is_empty() {
        out.push_str("=== 工具描述 ===\n");
        out.push_str(desc);
        out.push('\n');
    }

    // 2. 组装参数 Schema（若为单行 JSON 自动格式化缩进）
    let schema = tool.parameters_json.trim();
    if !schema.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("=== 参数 Schema (JSON) ===\n");
        if !schema.contains('\n')
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(schema)
            && let Ok(pretty) = serde_json::to_string_pretty(&val)
        {
            out.push_str(&pretty);
        } else {
            out.push_str(schema);
        }
    }

    if out.is_empty() {
        out.push_str("（该工具未提供描述与参数 Schema）");
    }
    out
}

/// 将工具定义快照转换为详情片段（按直连/已解锁标注元信息）。
///
/// 参数:
/// - `tool`: 工具定义快照
///
/// 返回:
/// - 对应的 `ContextDetailPiece`
pub(crate) fn tool_definition_to_piece(tool: &ToolDefinitionSnapshot) -> ContextDetailPiece {
    let mode = if tool.direct {
        "直连工具"
    } else if tool.unlocked {
        "延迟发现 · 已解锁"
    } else {
        "延迟发现"
    };
    let meta = if tool.namespace.trim().is_empty() {
        mode.to_owned()
    } else {
        format!("{mode} · {}", tool.namespace)
    };
    ContextDetailPiece {
        role: ContextPieceRole::ToolDef,
        name: tool.name.clone(),
        meta,
        tokens: tool.estimated_tokens,
        text: format_tool_definition_text(tool),
    }
}

/// 将单次工具调用的标题、输入 JSON、返回输出与文件变更整理为完整可读正文。
///
/// 参数:
/// - `title`: 工具调用展示标题
/// - `raw_input`: 可选调用入参 JSON
/// - `output`: 工具返回正文
/// - `diffs`: 可选文件变更差异切片
///
/// 返回:
/// - 分节清晰的工具调用结果文本
pub(crate) fn format_tool_result_text(
    title: &str,
    raw_input: Option<&serde_json::Value>,
    output: &str,
    diffs: &[ToolDiff],
) -> String {
    let mut out = String::new();
    // 1. 记录调用标题
    if !title.trim().is_empty() {
        out.push_str("=== 调用标题 ===\n");
        out.push_str(title.trim());
        out.push('\n');
    }
    // 2. 格式化调用入参 JSON
    if let Some(inp) = raw_input {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("=== 调用参数 ===\n");
        let pretty = serde_json::to_string_pretty(inp).unwrap_or_else(|_| inp.to_string());
        out.push_str(&pretty);
        out.push('\n');
    }
    // 3. 附带原始返回输出
    if !output.trim().is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str("=== 返回输出 ===\n");
        out.push_str(output.trim_end());
        out.push('\n');
    }
    // 4. 附带文件差异块
    for diff in diffs {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("=== 文件变更: {} ===\n", diff.path));
        if !diff.old_text.is_empty() {
            out.push_str("--- 修改前\n");
            out.push_str(diff.old_text.trim_end());
            out.push('\n');
        }
        if !diff.new_text.is_empty() {
            out.push_str("+++ 修改后\n");
            out.push_str(diff.new_text.trim_end());
            out.push('\n');
        }
    }
    if out.is_empty() {
        out.push_str("（该次调用无返回输出）");
    }
    out
}

/// 汇总当前详情视图中全部未截断内容为适合复制到剪贴板的完整文本。
///
/// 参数:
/// - `snapshot`: 当前上下文窗口快照
/// - `detail`: 当前详情视图状态
///
/// 返回:
/// - 带章节头的完整纯文本
pub(crate) fn build_detail_copy_payload(
    snapshot: &ContextWindowSnapshot,
    detail: &ContextDetailState,
) -> String {
    let mut out = String::new();
    match detail.scope {
        ContextDetailScope::Item(idx) => {
            if let Some(item) = snapshot.items.get(idx) {
                append_item_copy_text(&mut out, item);
            }
        }
        ContextDetailScope::Category(cat) => {
            for idx in category_item_indices(snapshot, cat) {
                if let Some(item) = snapshot.items.get(idx) {
                    if !out.is_empty() {
                        out.push_str("\n\n");
                    }
                    append_item_copy_text(&mut out, item);
                }
            }
        }
    }
    out
}

/// 追加单个上下文明细项的全部片段内容至复制缓冲区。
fn append_item_copy_text(out: &mut String, item: &ContextBreakdownItem) {
    out.push_str(&format!(
        "## {} · {} ({} tokens)\n",
        item.category.label(),
        item.name,
        format_ctx_tokens(item.tokens)
    ));
    if item.pieces.is_empty() {
        out.push_str("（暂无可展示的正文内容）\n");
        return;
    }
    for (idx, pc) in item.pieces.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let header = if pc.name.is_empty() {
            format!("[{}]", pc.role.label())
        } else {
            format!("[{}] {}", pc.role.label(), pc.name)
        };
        out.push_str(&header);
        if !pc.meta.is_empty() {
            out.push_str(&format!(" ({})", pc.meta));
        }
        out.push('\n');
        out.push_str(pc.text.trim_end());
        out.push('\n');
    }
}

impl App {
    /// 处理上下文窗口详情视图中的全部点击动作（返回、分类切换、手风琴展开、复制与渐进揭示）。
    ///
    /// 参数:
    /// - `action`: 触发的 `ContextDetailHit` 控件标识
    pub(crate) fn handle_agent_context_detail_hit(&mut self, action: ContextDetailHit) {
        match action {
            ContextDetailHit::Back => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal {
                    ctx.detail = None;
                    self.request_redraw();
                }
            }
            ContextDetailHit::OpenCategory(cat) => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal {
                    ctx.detail = Some(ContextDetailState::for_category(&ctx.snapshot, cat));
                    self.request_redraw();
                }
            }
            ContextDetailHit::ShowCategoryAll => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                    && let Some(detail) = &ctx.detail
                {
                    let cat = detail.category(&ctx.snapshot);
                    let mut next = ContextDetailState {
                        scope: ContextDetailScope::Category(cat),
                        scroll: 0.0,
                        expanded: HashSet::new(),
                        revealed_chars: HashMap::new(),
                        anchor_key: None,
                        sticky_anchor_scroll: None,
                    };
                    let cat_indices = category_item_indices(&ctx.snapshot, cat);
                    if let Some(&first) = cat_indices.first()
                        && ctx
                            .snapshot
                            .items
                            .get(first)
                            .is_some_and(|it| it.pieces.len() <= 4)
                    {
                        next.expanded.insert(0);
                    }
                    ctx.detail = Some(next);
                    self.request_redraw();
                }
            }
            ContextDetailHit::ToggleExpandAll => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                    && let Some(detail) = &mut ctx.detail
                {
                    let total = match detail.scope {
                        ContextDetailScope::Item(idx) => ctx
                            .snapshot
                            .items
                            .get(idx)
                            .map_or(0, |it| it.pieces.len()),
                        ContextDetailScope::Category(cat) => {
                            category_item_indices(&ctx.snapshot, cat).len()
                        }
                    };
                    if total > 0 && detail.expanded.len() >= total {
                        detail.expanded.clear();
                    } else {
                        detail.expanded.clear();
                        for i in 0..total {
                            detail.expanded.insert(i);
                        }
                    }
                    self.request_redraw();
                }
            }
            ContextDetailHit::CopyAll => {
                let payload = match &self.agent.modal {
                    Some(AgentModal::Context(ctx)) => ctx
                        .detail
                        .as_ref()
                        .map(|d| build_detail_copy_payload(&ctx.snapshot, d)),
                    _ => None,
                };
                if let Some(text) = payload
                    && !text.trim().is_empty()
                {
                    self.copy_agent_text(&text);
                }
            }
            ContextDetailHit::ToggleEntry(entry_idx) => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                    && let Some(detail) = &mut ctx.detail
                {
                    if !detail.expanded.remove(&entry_idx) {
                        detail.expanded.insert(entry_idx);
                    }
                    self.request_redraw();
                }
            }
            ContextDetailHit::CollapseStickyEntry(entry_idx) => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                    && let Some(detail) = &mut ctx.detail
                {
                    detail.expanded.remove(&entry_idx);
                    if let Some(anchor) = detail.sticky_anchor_scroll.take() {
                        detail.scroll = anchor.max(0.0);
                    }
                    self.request_redraw();
                }
            }
            ContextDetailHit::CopyPiece(item_idx, piece_idx) => {
                let text = match &self.agent.modal {
                    Some(AgentModal::Context(ctx)) => ctx
                        .snapshot
                        .items
                        .get(item_idx)
                        .and_then(|it| it.pieces.get(piece_idx))
                        .map(|pc| pc.text.clone()),
                    _ => None,
                };
                if let Some(content) = text
                    && !content.is_empty()
                {
                    self.copy_agent_text(&content);
                }
            }
            ContextDetailHit::RevealMore(item_idx, piece_idx) => {
                if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
                    && let Some(detail) = &mut ctx.detail
                {
                    let cur = detail.reveal_limit(item_idx, piece_idx);
                    detail
                        .revealed_chars
                        .insert((item_idx, piece_idx), cur.saturating_add(REVEAL_STEP_CHARS));
                    self.request_redraw();
                }
            }
        }
    }

    /// 处理上下文窗口中的 `Escape` 回退：若正处于详情页则先返回总览，顶层再交给外层关闭浮层。
    ///
    /// 返回:
    /// - `true` 表示已从详情页回退至总览；`false` 表示当前不在详情页
    pub(crate) fn handle_agent_context_escape(&mut self) -> bool {
        if let Some(AgentModal::Context(ctx)) = &mut self.agent.modal
            && ctx.detail.is_some()
        {
            ctx.detail = None;
            self.request_redraw();
            return true;
        }
        false
    }
}
