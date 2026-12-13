//! 【Winc Agent】【工作区布局】在原生窗口中按可用空间组合项目导航、聊天和 Bot 事项。

use cpui_render::{Font, Frame, Rect};

use super::{bot_overview, sidebar, ui};
use crate::app::agent::{
    AGENT_MAXIMIZED_RAIL_W, AgentHit, workspace_mode::WorkspaceAction as Action,
};
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::{BUTTON_SMALL, RADIUS_ROW};
use crate::view::{center, ui_text_small};

/// 【Winc Agent】【顶栏】在 frame 的 bar 内从 right 向 left 安排模式和辅助操作，登记到 app 并返回剩余右边界。
pub(super) fn draw_switch(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    left: f32,
    right: f32,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let active = app.agent_workspace_mode();
    let text = if active { "IDE 模式" } else { "Agent 模式" };
    let width = (frame.measure(Font::ui(app.fonts.ui_small), text) + 32.0).ceil();
    let w = if right - left >= width + 56.0 {
        width
    } else {
        BUTTON_SMALL
    };
    if right - left < w {
        return right;
    }
    let y = (bar.y + (bar.h - BUTTON_SMALL) * 0.5).round();
    let r = Rect::new(right - w, y, w, BUTTON_SMALL);
    let hit = AgentHit::Workspace(Action::SwitchMode);
    let hovered = app.pointer.hover == Hover::Agent(hit);
    let ink = if hovered { p.text } else { p.text_muted };
    frame.rect_clipped(
        r,
        RADIUS_ROW,
        if hovered {
            p.hover
        } else {
            ui::neutral_selected(p, p.editor_bg)
        },
        bar,
    );
    let pos = (r.x + 12.0, center(r).1);
    if active {
        super::icons::editor_pane(frame, pos, ink, r);
    } else {
        icons::sparkle(frame, pos, ink, r);
    }
    if w == width {
        ui_text_small(frame, app, r.x + 23.0, r, text, ink, r);
    }
    app.hits.agent.push(r, hit);
    let mut edge = r.x - 6.0;
    if active && edge - left >= BUTTON_SMALL + 64.0 {
        let bot = app.agent.active_bot.is_some() && app.agent.child_view.is_none();
        let action = if bot {
            AgentHit::Workspace(Action::ToggleOverview)
        } else {
            AgentHit::HeaderTree
        };
        let b = Rect::new(edge - BUTTON_SMALL, y, BUTTON_SMALL, BUTTON_SMALL);
        if app.pointer.hover == Hover::Agent(action) {
            frame.rect_clipped(b, RADIUS_ROW, p.hover, bar);
        }
        if bot {
            icons::panel(frame, center(b), true, p.text_muted, b);
        } else {
            super::icons::branch_tree(frame, center(b), p.text_muted, b);
        }
        app.hits.agent.push(b, action);
        edge = b.x - 4.0;
    }
    edge
}

/// 【Winc Agent】【分栏】按 app 的视图状态在 frame 的 panel 内绘制辅助栏，返回剩余聊天区域，单栏导航时返回空。
pub(super) fn draw_columns(app: &mut App, frame: &mut Frame<'_>, panel: Rect) -> Option<Rect> {
    app.hits.agent.overview_width = 0.0;
    if !app.agent_workspace_mode() {
        return Some(panel);
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let mut main = panel;
    let bot = app.agent.active_bot.is_some() && app.agent.child_view.is_none();
    let narrow_items =
        bot && app.agent.workspace_ui.overview.visible == Some(true) && panel.w < 620.0;
    if app.agent_navigation_shown(panel.w) && !narrow_items {
        let only_nav = panel.w < 620.0;
        let rail_w = if only_nav {
            panel.w
        } else {
            AGENT_MAXIMIZED_RAIL_W
                .min((panel.w * 0.24).max(214.0))
                .round()
        };
        let rail = Rect::new(panel.x, panel.y, rail_w, panel.h);
        frame.surface(rail, ui::sidebar_surface(p));
        frame.within(rail, |frame| {
            sidebar::draw_thread_rail(app, frame, rail, false)
        });
        if only_nav {
            app.hits.agent.main_area = panel;
            app.hits.agent.composer_card = None;
            return None;
        }
        frame.rect(Rect::new(rail.right(), panel.y, 1.0, panel.h), p.separator);
        main.x = rail.right() + 1.0;
        main.w = panel.right() - main.x;
    }

    if bot && app.agent.workspace_ui.overview.shown(main.w) {
        let width = if main.w < 600.0 {
            main.w
        } else {
            (main.w * 0.30).clamp(254.0, 332.0).round()
        };
        let side = Rect::new(main.right() - width, main.y, width, main.h);
        if width == main.w {
            app.hits.agent.main_area = main;
            app.hits.agent.composer_card = None;
            bot_overview::draw(app, frame, side, true);
            return None;
        }
        app.hits.agent.overview_width = width + 1.0;
        main.w -= width + 1.0;
        frame.rect(Rect::new(side.x - 1.0, side.y, 1.0, side.h), p.separator);
        bot_overview::draw(app, frame, side, false);
    }
    Some(main)
}
