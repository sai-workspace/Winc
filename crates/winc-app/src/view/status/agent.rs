//! 【Winc Agent】【状态栏】两种模式共用的切换入口和 Agent 工作区的会话状态。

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
    if r.x >= bar.x + MIN_RIGHT_X {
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
    }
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

/// 【Winc Agent】【模式切换】在 frame 的状态栏 bar 内绘制 app 的布局入口。
/// `min_x` 为内置状态项预留空间的右边界，更新剩余宽度的右边界 right 和点击区域 hits，无返回值。
pub(super) fn draw_mode_switch(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    right: &mut f32,
    min_x: f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    if !app.agent.open && app.config.agent_enabled == Some(false) {
        return;
    }
    // 1. 【Winc Agent】【模式名称】显示点击后的目标模式，空间不足时只保留切换图标
    let label = if app.agent_workspace_mode() {
        t!("status-mode-ide")
    } else {
        t!("status-mode-agent")
    };
    let width =
        frame.measure(Font::ui(app.fonts.ui_small), label).ceil() + ICON_BUTTON_W + CRUMB_PAD;
    // 【Winc Agent】【状态栏】为文档信息或编辑区开关和最短一段状态文字留出空间
    let reserve = if app.agent_workspace_mode() {
        let editor = frame
            .measure(Font::ui(app.fonts.ui_small), "返回对话")
            .ceil()
            + 14.0;
        bar.x + 20.0 + MIN_TEXT + editor + 8.0
    } else {
        min_x + MIN_TEXT
    };
    let show_label = *right - width - ITEM_GAP >= reserve;
    let rect = if show_label {
        let rect = Rect::new(*right - width, bar.y + 4.0, width, bar.h - 8.0);
        *right = rect.x - ITEM_GAP;
        rect
    } else if let Some((rect, _)) = icon_slot(bar, right, 1.0) {
        rect
    } else {
        return;
    };
    // 2. 【Winc Agent】【状态栏】与对话面板开关分别登记，沿用状态栏按下后松开才执行的交互
    let item = StatusItem::WorkspaceMode;
    let hover = app.pointer.hover == Hover::Status(item);
    let p = &*app.palette;
    let ink = if hover { p.text } else { p.text_muted };
    draw_button(frame, p, rect, bar, hover, false);
    let at = (rect.x + ICON_BUTTON_W / 2.0, center(rect).1);
    icons::swap(frame, at, ink, rect);
    if show_label {
        ui_text_small(frame, app, rect.x + ICON_BUTTON_W, rect, label, ink, rect);
    }
    hits.push((rect, item));
}
