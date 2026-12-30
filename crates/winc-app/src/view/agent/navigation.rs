//! 【Winc Agent】【导航】工作区顶栏、新建对话、审批和自动化入口。

use super::icons as agent_icons;
use super::ui;
use crate::app::App;
use crate::app::agent::{AgentHit, workspace_mode::WorkspaceAction as Action};
use crate::icons;
use crate::view::{center, draw_button, ui_text, ui_text_small};
use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;
use winc_theme::{BUTTON_SMALL, RADIUS_ROW};

/// 【Winc Agent】【导航顶栏】在 frame 的 area 内根据 `in_sidebar` 和 hover 绘制 app 的标题与新建入口，返回搜索框起点。
pub(super) fn draw_top(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    in_sidebar: bool,
    hover: Option<AgentHit>,
) -> f32 {
    let p = &*app.palette;
    let toggle = app.layout.sidebar_button;
    let mut left = area.x + 10.0;
    let mut right = area.right() - 8.0;
    // 1. 【Winc Agent】【导航顶栏】编辑器模式合并标题和新建行，工作区模式避开系统按钮
    let head = if in_sidebar {
        let row = app.layout.sidebar_header;
        left = ui_text(
            frame,
            app,
            left + 4.0,
            row,
            t!("agent-sidebar-title"),
            p.text,
            area,
        ) + 8.0;
        row
    } else {
        left = left.max(toggle.right() + 6.0);
        if app.layout.controls.w > 0.0 {
            right = right.min(app.layout.controls.x - 4.0);
        }
        toggle
    };
    // 2. 【Winc Agent】【新建对话】空间不足时保留图标按钮与原有提示
    if right - left >= BUTTON_SMALL {
        let text = t!("agent-menu-new-thread");
        let width = frame.measure(Font::ui(app.fonts.ui_small), text).ceil() + 30.0;
        let full = width <= right - left;
        let w = if full { width } else { BUTTON_SMALL };
        let cy = center(head).1;
        let button = Rect::new(right - w, cy - BUTTON_SMALL / 2.0, w, BUTTON_SMALL);
        let hit = AgentHit::HeaderNewThread;
        let hot = hover == Some(hit);
        let ink = if hot { p.accent } else { p.text_muted };
        draw_button(frame, p, button, area, hot, false);
        agent_icons::compose_square(frame, (button.x + 12.0, cy), ink, button);
        if full {
            ui_text_small(frame, app, button.x + 23.0, button, text, ink, button);
        }
        app.hits.agent.push(button, hit);
    }
    head.bottom() + if in_sidebar { 4.0 } else { 9.0 }
}

/// 【Winc Agent】【快捷入口】在 frame 的 rail 中绘制 app 的纵向工具栏，返回会话列表可用区域。
pub(super) fn draw_rail(app: &mut App, frame: &mut Frame<'_>, rail: Rect) -> Rect {
    let p = &*app.palette;
    let top = app.layout.sidebar_button.bottom() + 9.0;
    let w = 40.0;
    if app.layout.controls_left.w == 0.0 && app.layout.sidebar_button.x >= 56.0 {
        ui_text(
            frame,
            app,
            12.0,
            app.layout.sidebar_button,
            "Winc",
            p.text,
            rail,
        );
    }
    frame.rect(
        Rect::new(w, top, 1.0, (rail.h - top - 8.0).max(0.0)),
        p.separator,
    );
    let buttons = [
        (Action::Conversations, top),
        (Action::Inbox, top + 40.0),
        (Action::Schedule, top + 80.0),
        (Action::ManageBots, top + 120.0),
        (Action::Usage, top + 160.0),
        (Action::SwitchMode, rail.bottom() - 78.0),
        (Action::Settings, rail.bottom() - 38.0),
    ];
    for (action, y) in buttons {
        if y < top
            || (y + 30.0 > rail.bottom() - 78.0
                && !matches!(action, Action::Settings | Action::SwitchMode))
        {
            continue;
        }
        let hit = AgentHit::Workspace(action);
        let r = Rect::new(6.0, y, 28.0, 28.0);
        use crate::app::agent::personal_panel::PersonalHubTab as Tab;
        let active = match app.hub_page() {
            Some(Tab::Inbox) => action == Action::Inbox,
            Some(Tab::Bots) => action == Action::ManageBots,
            Some(Tab::Schedule) => action == Action::Schedule,
            Some(Tab::Settings) => action == Action::Settings,
            None if app.agent.workspace_ui.usage.is_some() => action == Action::Usage,
            None => action == Action::Conversations && !app.agent.workspace_ui.editor,
        };
        let hover = app.pointer.hover == crate::app::Hover::Agent(hit);
        if active || hover {
            frame.rect_clipped(
                r,
                RADIUS_ROW + 2.0,
                if active {
                    ui::neutral_selected(p, p.sidebar_bg)
                } else {
                    p.hover
                },
                rail,
            );
        }
        let at = center(r);
        let ink = if active || hover {
            p.text
        } else {
            p.text_muted
        };
        match action {
            Action::Conversations => icons::chat(frame, at, ink, r),
            Action::Inbox => {
                icons::bell(frame, at, ink, r);
                if app.agent.personal_inbox_pending > 0 {
                    agent_icons::status_dot(frame, (r.right() - 5.0, r.y + 5.0), 2.8, p.warning, r);
                }
            }
            Action::Schedule => {
                icons::stroke(frame, icons::Icon::Calendar, at, ink, r);
                if !app.agent.schedule_jobs.is_empty() {
                    agent_icons::status_dot(
                        frame,
                        (r.right() - 5.0, r.y + 5.0),
                        2.8,
                        p.git_added,
                        r,
                    );
                }
            }
            Action::ManageBots => agent_icons::bot(frame, at, ink, r),
            Action::Usage => agent_icons::usage_chart(frame, at, ink, r),
            Action::Settings => icons::gear(frame, at, ink, r),
            Action::SwitchMode => agent_icons::editor_pane(frame, at, ink, r),
            _ => continue,
        }
        app.hits.agent.push(r, hit);
    }
    Rect::new(w, rail.y, (rail.w - w).max(0.0), rail.h)
}
