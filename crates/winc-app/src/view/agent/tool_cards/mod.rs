//! 【Winc Agent】【专属工具卡片路由中心】按 `winc-agent` 归一化工具类别分发测量与绘制：
//! - 改动文件卡 (`diff_card`)：Synara 12px 分组圆角卡 + `+N -M` 与逐文件跳转；
//! - 命令终端卡 (`command`)：单行等宽命令预览、展开态 `$ cmd` + 等宽输出槽与一键复制；
//! - 代理提问卡 (`question`)：结构化题干、回答状态胶囊与用户选中结果展示；
//! - 专属语义卡 (`specialty`)：子代理、MCP、网络检索/抓取、删除/移动、技能、模式切换与 Jev 路由审计。

mod code_mode;
mod command;
mod diff_card;
mod explore;
mod explore_bar;
mod jev;
mod jev_parse;
mod question;
mod read_cache;
mod read_group;
mod read_parse;
mod shell_fmt;
mod specialty;
pub(in crate::view::agent) mod turn_changes;
mod web_search;
mod web_search_parse;

pub(in crate::view::agent) use read_group::{
    collect_expanded_read_group_child_spans, draw_read_group, expanded_group_header_summary,
    measure_read_group_height,
};
pub(in crate::view::agent) use read_parse::{
    ExploreKind, classify_explore_kind, is_explore_or_read_tool,
};

use cpui_render::{Frame, Rect};
use serde_json::Value;
use winc_agent::acp::{ToolDiff, ToolImage};
use winc_agent::transcript::{Entry, EntryKind, is_code_mode_tool, is_question_tool};

use crate::app::App;
use crate::icons;
use crate::theme::Palette;

/// 渲染与测量单条工具记录所需的只读参数包。
pub(in crate::view::agent) struct ToolViewArgs<'a> {
    pub(in crate::view::agent) entry_id: u64,
    pub(in crate::view::agent) name: &'a str,
    pub(in crate::view::agent) title: &'a str,
    pub(in crate::view::agent) kind: &'a str,
    pub(in crate::view::agent) status: &'a str,
    pub(in crate::view::agent) raw_input: Option<&'a Value>,
    pub(in crate::view::agent) output: &'a str,
    pub(in crate::view::agent) diffs: &'a [ToolDiff],
    pub(in crate::view::agent) images: &'a [ToolImage],
    pub(in crate::view::agent) expanded: bool,
    pub(in crate::view::agent) image_collapsed: bool,
}

/// 工具卡片视觉分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::view::agent) enum ToolCardKind {
    EditedFiles,
    CodeMode,
    Command,
    Question,
    Delete,
    Move,
    Subagent,
    Mcp,
    WebSearch,
    Web,
    Skill,
    SwitchMode,
    Jev,
    ReadSearch,
    Generic,
}

/// 根据工具差异、语义类别与原始名称判定对应的专属卡片类型。
pub(in crate::view::agent) fn classify_tool(args: &ToolViewArgs<'_>) -> ToolCardKind {
    if !args.diffs.is_empty() {
        return ToolCardKind::EditedFiles;
    }
    if is_question_tool(args.name, args.kind) {
        return ToolCardKind::Question;
    }
    if is_code_mode_tool(args.name, args.kind) {
        return ToolCardKind::CodeMode;
    }
    let k = args.kind.trim().to_ascii_lowercase();
    let n = args.name.trim().to_ascii_lowercase();
    if matches!(k.as_str(), "execute" | "command" | "bash" | "shell" | "exec")
        || matches!(
            n.as_str(),
            "run_command" | "bash" | "shell" | "bash_output" | "kill_shell" | "terminal"
        )
    {
        return ToolCardKind::Command;
    }
    if k == "delete" || matches!(n.as_str(), "delete_file" | "remove_file" | "delete") {
        return ToolCardKind::Delete;
    }
    if k == "move" || matches!(n.as_str(), "move_file" | "rename_file" | "move") {
        return ToolCardKind::Move;
    }
    if matches!(k.as_str(), "subagent" | "worker")
        || n == "worker"
        || n.starts_with("worker ")
        || matches!(
            n.as_str(),
            "subagent" | "invoke_subagent" | "swarm" | "run_workflow" | "agent" | "task"
        )
    {
        return ToolCardKind::Subagent;
    }
    if k == "mcp" || n.starts_with("mcp__") || n == "call_mcp_tool" {
        return ToolCardKind::Mcp;
    }
    if matches!(n.as_str(), "web_search" | "search_web" | "websearch") {
        return ToolCardKind::WebSearch;
    }
    if k == "fetch"
        || matches!(n.as_str(), "web_fetch" | "webfetch" | "fetch_url" | "read_url_content")
    {
        return ToolCardKind::Web;
    }
    if k == "skill" || matches!(n.as_str(), "skill" | "use_skill") {
        return ToolCardKind::Skill;
    }
    if k == "switch_mode"
        || matches!(n.as_str(), "switch_mode" | "enter_plan_mode" | "exit_plan_mode")
    {
        return ToolCardKind::SwitchMode;
    }
    if matches!(k.as_str(), "jev_route" | "jev_audit")
        || matches!(n.as_str(), "jev_route" | "jev_audit" | "request_capability")
    {
        return ToolCardKind::Jev;
    }
    if read_parse::is_explore_or_read_tool(args.name, args.kind) {
        return ToolCardKind::ReadSearch;
    }
    ToolCardKind::Generic
}

/// 从时间线 `Entry` 构造只读 [`ToolViewArgs`]（供探索组与吸顶折叠栏共用）。
///
/// 参数:
/// - `entry`: 时间线记录条目
///
/// 返回:
/// - 当条目为 `EntryKind::Tool` 时返回 `Some(ToolViewArgs)`，否则返回 `None`
pub(in crate::view::agent) fn tool_args_from_entry(entry: &Entry) -> Option<ToolViewArgs<'_>> {
    let EntryKind::Tool {
        name,
        title,
        kind,
        status,
        raw_input,
        output,
        diffs,
        images,
        expanded,
        image_collapsed,
        ..
    } = &entry.kind
    else {
        return None;
    };
    Some(ToolViewArgs {
        entry_id: entry.id,
        name,
        title,
        kind,
        status,
        raw_input: raw_input.as_ref(),
        output,
        diffs,
        images,
        expanded: *expanded,
        image_collapsed: *image_collapsed,
    })
}

/// 判断工具条目当前是否处于展开态。
pub(in crate::view::agent) fn is_tool_open(app: &App, args: &ToolViewArgs<'_>) -> bool {
    let toggled = app.agent.expanded_tools.contains(&args.entry_id);
    if args.expanded { !toggled } else { toggled }
}

/// 为顶部吸顶折叠标题栏提取单条展开工具的卡片类别、精简标题与可选状态胶囊。
///
/// 参数:
/// - `app`: 应用状态
/// - `args`: 工具渲染参数
///
/// 返回:
/// - `(工具视觉分类, 单行标题, 可选短徽标)`
pub(in crate::view::agent) fn sticky_tool_summary(
    app: &App,
    args: &ToolViewArgs<'_>,
) -> (ToolCardKind, String, Option<String>) {
    let kind = classify_tool(args);
    let (title, badge) = match kind {
        ToolCardKind::EditedFiles => diff_card::sticky_summary(app, args),
        ToolCardKind::CodeMode => code_mode::sticky_summary(args),
        ToolCardKind::Command => command::sticky_summary(args),
        ToolCardKind::Question => question::sticky_summary(app, args),
        ToolCardKind::WebSearch => web_search::sticky_summary(app, args),
        ToolCardKind::ReadSearch => explore::sticky_summary(app, args),
        other => specialty::sticky_summary(app, args, other),
    };
    (kind, title, badge)
}

/// 统一估算单条工具卡片的逻辑高度（与绘制阶段严格一一对应）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `args`: 工具渲染参数
/// - `content_w`: 阅读列宽度
///
/// 返回:
/// - 卡片逻辑像素高度
pub(in crate::view::agent) fn measure_tool_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    match classify_tool(args) {
        ToolCardKind::EditedFiles => diff_card::measure_height(app, frame, args, content_w),
        ToolCardKind::CodeMode => code_mode::measure_height(app, frame, args, content_w),
        ToolCardKind::Command => command::measure_height(app, frame, args, content_w),
        ToolCardKind::Question => question::measure_height(app, frame, args, content_w),
        ToolCardKind::WebSearch => web_search::measure_height(app, frame, args, content_w),
        ToolCardKind::ReadSearch => explore::measure_height(app, frame, args, content_w),
        ToolCardKind::Jev if jev::is_route(args) => jev::measure_height(app, frame, args, content_w),
        other => specialty::measure_height(app, frame, args, other, content_w),
    }
}

/// 统一绘制单条工具卡片并写入交互命中区。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `args`: 工具渲染参数
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(in crate::view::agent) fn draw_tool(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
) {
    match classify_tool(args) {
        ToolCardKind::EditedFiles => diff_card::draw(app, frame, args, rect, clip),
        ToolCardKind::CodeMode => code_mode::draw(app, frame, args, rect, clip),
        ToolCardKind::Command => command::draw(app, frame, args, rect, clip),
        ToolCardKind::Question => question::draw(app, frame, args, rect, clip),
        ToolCardKind::WebSearch => web_search::draw(app, frame, args, rect, clip),
        ToolCardKind::ReadSearch => explore::draw(app, frame, args, rect, clip),
        ToolCardKind::Jev if jev::is_route(args) => jev::draw(app, frame, args, rect, clip),
        other => specialty::draw(app, frame, args, other, rect, clip),
    }
}

/// 在卡片顶栏右侧绘制运行中旋转标或失败告警标（已完成态静谧无噪点），返回新的右侧可用坐标。
pub(super) fn draw_status_mark(
    frame: &mut Frame<'_>,
    p: &Palette,
    status: &str,
    right_edge: f32,
    cy: f32,
    clip: Rect,
) -> f32 {
    let s = status.trim().to_ascii_lowercase();
    if matches!(s.as_str(), "failed" | "error") {
        icons::error(frame, (right_edge - 4.0, cy), p.error, clip);
        right_edge - 16.0
    } else if matches!(s.as_str(), "in_progress" | "running" | "pending") {
        icons::spinner(
            frame,
            (right_edge - 4.0, cy),
            3.8,
            icons::spin_turn(),
            p.accent,
            clip,
        );
        right_edge - 16.0
    } else {
        right_edge
    }
}

/// 返回状态指示图标需要的横向预留宽度。
pub(super) fn status_reserve(status: &str) -> f32 {
    let s = status.trim().to_ascii_lowercase();
    if matches!(
        s.as_str(),
        "failed" | "error" | "in_progress" | "running" | "pending"
    ) {
        18.0
    } else {
        0.0
    }
}
