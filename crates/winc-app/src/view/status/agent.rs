//! 【状态栏】【Agent 模式】使用当前会话的信息，避免显示隐藏的编辑器文件与光标坐标。

use super::*;

/// 【状态栏】【会话状态】将 app 的活动会话信息和通知绘制到 frame 的 bar 内，right 为工具区左边界，无返回值。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, bar: Rect, mut right: f32) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    use crate::app::agent::{AgentHit, workspace_mode::WorkspaceAction};
    let action = AgentHit::Workspace(WorkspaceAction::ToggleEditor);
    let label = if app.agent.workspace_ui.editor {
        "返回对话"
    } else {
        "编辑器"
    };
    let width = frame.measure(Font::ui(app.fonts.ui_small), label).ceil() + 14.0;
    let r = Rect::new(right - width, bar.y + 1.0, width, bar.h - 2.0);
    let hover = app.pointer.hover == Hover::Agent(action);
    draw_button(frame, p, r, bar, hover, false);
    ui_text_small(
        frame,
        app,
        r.x + 7.0,
        r,
        label,
        if hover { p.text } else { p.text_muted },
        bar,
    );
    app.hits.agent.push(r, action);
    right = r.x - 8.0;
    let left = Rect::new(bar.x + 13.0, bar.y, (right - bar.x - 20.0).max(0.0), bar.h);
    let label = if let Some(text) = app.status_text() {
        text.into_owned()
    } else if let Some((id, name)) = &app.agent.active_bot {
        let panel = &app.agent.workspace_ui.overview;
        if panel.owner.as_ref() == Some(id) && !panel.details.profile.is_empty() {
            format!("{name}   ·   {}", panel.details.profile)
        } else {
            name.clone()
        }
    } else {
        let mut values = vec![app.current_agent_composer_model_label()];
        if let Some(effort) = app.current_agent_effort_label() {
            values.push(effort);
        }
        if !app.agent.current_mode.is_empty() {
            values.push(app.agent_mode_label().to_owned());
        }
        values.retain(|s| !s.trim().is_empty());
        values.join("   ·   ")
    };
    let text = truncate_end(frame, &label, app.fonts.ui_small, left.w);
    ui_text_small(frame, app, left.x, left, &text, p.text_muted, left);
    app.hits.crumbs.clear();
    app.hits.plugin_status.clear();
    app.hits.status_message = None;
}

/// 【状态栏】【进入工作区】在 frame 的 bar 内从 right 向左放置 app 的 Agent 模式入口，返回点击区域及操作。
pub(super) fn entry(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    right: f32,
) -> (Rect, crate::app::agent::AgentHit) {
    use crate::app::agent::{AgentHit, workspace_mode::WorkspaceAction};
    let hit = AgentHit::Workspace(WorkspaceAction::SwitchMode);
    let p = &*app.palette;
    let text = "Agent 模式";
    let width = frame.measure(Font::ui(app.fonts.ui_small), text).ceil() + 14.0;
    let r = Rect::new(right - width, bar.y + 1.0, width, bar.h - 2.0);
    let hovered = app.pointer.hover == Hover::Agent(hit);
    draw_button(frame, p, r, bar, hovered, false);
    ui_text_small(
        frame,
        app,
        r.x + 7.0,
        r,
        text,
        if hovered { p.text } else { p.text_muted },
        bar,
    );
    (r, hit)
}
