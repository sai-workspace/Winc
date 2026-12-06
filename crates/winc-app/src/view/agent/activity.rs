//! 【Winc Agent】【统一实时阶段流光状态行】借鉴 `agy-tui/src/ui/activity.rs` 的阶段推导与余弦扫光模型，
//! 在时间线底部提供唯一、连续的实时工作状态动效：
//! `连接 -> 思考中 -> 正在读取 / 正在搜索 / 正在编辑 / 正在执行 -> 正在生成 -> 工作中`，
//! 彻底消除思考条目与时间线尾行并存的双重思考动效。

use std::time::Duration;

use cpui_render::{Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind, WorkStatusKind};

use super::ui;
use crate::app::App;
use crate::icons;
use crate::view::ui_text_small;

/// 统一实时状态行的逻辑高度（逻辑像素）。
pub(super) const ACTIVITY_ROW_H: f32 = 24.0;

/// 当前活跃回合推导出的实时工作状态快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LiveActivity {
    /// 语义工作阶段分类
    pub(super) kind: WorkStatusKind,
    /// 按当前标签风格渲染的状态文案（如 `思考中`、`正在生成`、`工作中`）
    pub(super) label: &'static str,
    /// 可选整数秒耗时文案（如 `4s`、`1m 08s`）
    pub(super) elapsed: Option<String>,
}

/// 根据当前应用运行态与对话时间线最新条目，推导唯一活跃流光状态。
///
/// 参数:
/// - `app`: 应用状态
/// - `entries`: 当前会话时间线条目切片
///
/// 返回:
/// - 处于连接中或活跃执行回合且未被交互抽屉阻塞时返回 `Some(LiveActivity)`，否则返回 `None`
pub(super) fn resolve_live_activity(app: &App, entries: &[Entry]) -> Option<LiveActivity> {
    let elapsed = app
        .agent
        .turn_started_at
        .map(|start| format_elapsed(start.elapsed()));
    if app.agent.connecting {
        return Some(LiveActivity {
            kind: WorkStatusKind::Waiting,
            label: "正在连接…",
            elapsed,
        });
    }
    if !app.agent.busy || app.agent.permission.is_some() || app.agent.elicitation.is_some() {
        return None;
    }

    let style = app.agent.prefs.tool_labels;
    let kind = infer_work_status_kind(entries);
    Some(LiveActivity {
        kind,
        label: style.work_status_label(kind),
        elapsed,
    })
}

/// 根据时间线末尾状态推导工作阶段枚举（优先识别仍在运行中的最新工具调用）。
///
/// 参数:
/// - `entries`: 当前会话时间线条目切片
///
/// 返回:
/// - 归一化后的 `WorkStatusKind` 阶段分类
pub(super) fn infer_work_status_kind(entries: &[Entry]) -> WorkStatusKind {
    // 1. 若尾部最近条目或活跃调用中存在正在执行的工具，直接映射为对应工具动作阶段
    if let Some(last) = entries.last() {
        match &last.kind {
            EntryKind::Thought { elapsed: None, .. } => return WorkStatusKind::Thinking,
            EntryKind::Tool {
                status, kind, name, ..
            } if is_tool_active(status) => return status_kind_for_tool(kind, name),
            EntryKind::Assistant { done_line: None } if !last.text.trim().is_empty() => {
                return WorkStatusKind::Generating;
            }
            EntryKind::User { .. } => return WorkStatusKind::Thinking,
            EntryKind::Tool { .. }
            | EntryKind::Plan { .. }
            | EntryKind::Notice { .. }
            | EntryKind::Thought {
                elapsed: Some(_), ..
            }
            | EntryKind::Assistant { .. } => {}
        }
    }

    // 2. 回溯检查是否有尚未结束的并发工具仍在运行
    if let Some(active_tool) = entries.iter().rev().find_map(|entry| match &entry.kind {
        EntryKind::Tool {
            status, kind, name, ..
        } if is_tool_active(status) => Some(status_kind_for_tool(kind, name)),
        _ => None,
    }) {
        return active_tool;
    }

    // 3. 空时间线等待首包显示思考中，其余回合中间阶段统一呈现「工作中」
    if entries.is_empty() {
        WorkStatusKind::Thinking
    } else {
        WorkStatusKind::Working
    }
}

/// 绘制时间线底部唯一统一流光状态行（呼吸星标 + 余弦扫光阶段文案 + 克制整数秒耗时）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `activity`: 已推导出的实时工作状态
/// - `row`: 绘制行矩形
/// - `clip`: 裁剪区域
pub(super) fn draw_activity_row(
    app: &App,
    frame: &mut Frame<'_>,
    activity: &LiveActivity,
    row: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let cy = row.y + row.h / 2.0;

    // 1. 与扫光相位同步的静谧呼吸星标（单一动效节奏，不与旋转圈叠加）
    let pulse = 0.5 * (1.0 + (ui::shimmer_phase() * std::f32::consts::TAU).cos());
    let star_col = ui::blend_color(p.text_dim, p.accent, 0.32 + 0.52 * pulse);
    icons::sparkle(frame, (row.x + 8.0, cy), star_col, clip);

    // 2. 余弦流光扫光阶段文案（常态柔和暗底，波峰平滑提亮并轻融主题强调色）
    let base = ui::blend_color(p.text_dim, p.editor_bg, if p.dark { 0.14 } else { 0.10 });
    let crest = ui::blend_color(p.text, p.accent, if p.dark { 0.28 } else { 0.22 });
    let end_x = ui::draw_shimmer_text(app, frame, row.x + 22.0, row, activity.label, base, crest, clip);

    // 3. 右侧跟进弱化的整数秒耗时，避免高频小数跳动分散注意力
    if let Some(elapsed) = activity.elapsed.as_deref() {
        let detail = format!("· {elapsed}");
        ui_text_small(
            frame,
            app,
            end_x + 7.0,
            row,
            &detail,
            p.text_dim.alpha(0.75),
            clip,
        );
    }
}

/// 格式化实时耗时为整数秒（`0s` / `12s` / `1m 05s`），与 TUI 状态行保持一致。
///
/// 参数:
/// - `elapsed`: 已运行墙钟时长
///
/// 返回:
/// - 简洁整数秒耗时文本
pub(super) fn format_elapsed(elapsed: Duration) -> String {
    let total_secs = elapsed.as_secs();
    if total_secs < 60 {
        format!("{total_secs}s")
    } else {
        let mins = total_secs / 60;
        let secs = total_secs % 60;
        format!("{mins}m {secs:02}s")
    }
}

/// 判断工具状态字符串是否表示尚未结束的运行中或排队态。
fn is_tool_active(status: &str) -> bool {
    !matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "completed" | "failed" | "error" | "cancelled"
    )
}

/// 将运行中的工具类型与名称映射为对应的实时工作阶段。
fn status_kind_for_tool(kind: &str, name: &str) -> WorkStatusKind {
    let k = kind.trim().to_ascii_lowercase();
    let lower = name.trim().to_ascii_lowercase();
    if lower.contains("compact") || lower.contains("compress") {
        return WorkStatusKind::Compacting;
    }
    if k == "jev_route" || lower == "jev_route" || lower == "request_capability" {
        return WorkStatusKind::JevRouting;
    }
    if k == "jev_audit" || lower == "jev_audit" {
        return WorkStatusKind::JevAuditing;
    }
    match k.as_str() {
        "edit" | "delete" | "move" => WorkStatusKind::Editing,
        "read" => WorkStatusKind::Reading,
        "execute" | "command" | "bash" | "shell" | "mcp" | "skill" => WorkStatusKind::Running,
        "search" | "explore" => WorkStatusKind::Searching,
        "fetch" => WorkStatusKind::Fetching,
        "think" => WorkStatusKind::Thinking,
        "question" => WorkStatusKind::Waiting,
        _ => {
            if lower.contains("write")
                || lower.contains("edit")
                || lower.contains("replace")
                || lower.contains("patch")
            {
                WorkStatusKind::Editing
            } else if lower.contains("read") || lower.contains("view") {
                WorkStatusKind::Reading
            } else if lower.contains("grep")
                || lower.contains("search")
                || lower.contains("find")
                || lower.contains("glob")
            {
                WorkStatusKind::Searching
            } else {
                WorkStatusKind::Working
            }
        }
    }
}

/// 返回指定风格下各阶段示例文案（供单测核验中文/英文标签一致性）。
#[cfg(test)]
fn label_for(entries: &[Entry], style: winc_agent::transcript::ToolLabelStyle) -> &'static str {
    style.work_status_label(infer_work_status_kind(entries))
}

#[cfg(test)]
mod tests {
    use winc_agent::transcript::ToolLabelStyle;

    use super::*;
    use winc_agent::Transcript;

    #[test]
    fn phase_transitions_follow_thinking_reading_working_editing_and_generating() {
        let mut tr = Transcript::new();
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Zh), "思考中");

        tr.push_user("请重构时间线动效".into(), Vec::new());
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Zh), "思考中");

        tr.append_thought("先检查 timeline.rs");
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Zh), "思考中");

        tr.upsert_tool(
            "t1".into(),
            Some("read_file".into()),
            Some("timeline.rs".into()),
            Some("read".into()),
            Some("in_progress".into()),
            None,
            None,
            Vec::new(),
        );
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Zh), "正在读取");

        tr.upsert_tool(
            "t1".into(),
            None,
            None,
            None,
            Some("completed".into()),
            None,
            Some("ok".into()),
            Vec::new(),
        );
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Zh), "正在处理");

        tr.upsert_tool(
            "t2".into(),
            Some("edit_file".into()),
            Some("timeline.rs".into()),
            Some("edit".into()),
            Some("in_progress".into()),
            None,
            None,
            Vec::new(),
        );
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Zh), "正在编辑");

        tr.append_assistant("已完成统一流光状态行优化。");
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Zh), "正在生成");
        assert_eq!(label_for(&tr.entries, ToolLabelStyle::Semantic), "Generating");
    }

    #[test]
    fn elapsed_formats_calm_integer_seconds() {
        assert_eq!(format_elapsed(Duration::from_millis(800)), "0s");
        assert_eq!(format_elapsed(Duration::from_secs(9)), "9s");
        assert_eq!(format_elapsed(Duration::from_secs(65)), "1m 05s");
    }
}
