//! 【Winc Agent】【导航】工作区顶栏、新建对话、审批和自动化入口。

use super::header::AGENT_HEADER_H;
use super::icons as agent_icons;
use super::ui;
use crate::app::App;
use crate::app::agent::{AgentHit, workspace_mode::WorkspaceAction as Action};
use crate::icons;
use crate::view::{center, ui_text, ui_text_small};
use cpui_render::{Font, Frame, Rect};
use winc_theme::RADIUS_ROW;

/// 【Winc Agent】【导航顶栏】按所在区域 area、IDE 侧栏标记 `in_sidebar` 和悬停项 hover 绘制 app 的顶栏到 frame，返回搜索框纵坐标。
pub(super) fn draw_top(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    in_sidebar: bool,
    hover: Option<AgentHit>,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    // 1. 顶部静谧标题与「新建对话」专属动作行
    let top_h = if in_sidebar {
        app.layout.sidebar_header.h.max(28.0)
    } else {
        AGENT_HEADER_H
    };
    let head = Rect::new(area.x, area.y, area.w, top_h);
    let mut head_left = head.x + 14.0;
    if !in_sidebar
        && app.layout.sidebar_button.w > 0.0
        && app.layout.sidebar_button.y < head.bottom()
        && app.layout.sidebar_button.right() > head.x
    {
        head_left = head_left.max(app.layout.sidebar_button.right() + 6.0);
    }
    if app.agent_workspace_mode() {
        let right = if app.layout.controls.w > 0.0 {
            head.right().min(app.layout.controls.x)
        } else {
            head.right()
        };
        let r = Rect::new(right - 34.0, app.layout.sidebar_button.y, 26.0, 26.0);
        if r.x > head_left + 24.0 {
            if hover == Some(AgentHit::HeaderNewThread) {
                frame.rect_clipped(r, RADIUS_ROW, p.hover, area);
            }
            agent_icons::compose_square(frame, center(r), p.text_muted, r);
            app.hits.agent.push(r, AgentHit::HeaderNewThread);
        }
        return app.layout.sidebar_button.bottom() + 9.0;
    }
    ui_text(frame, app, head_left, head, "对话", p.text, head);

    let new_row = Rect::new(
        area.x + 8.0,
        head.bottom() + 2.0,
        (area.w - 16.0).max(20.0),
        29.0,
    );
    let new_hov = hover == Some(AgentHit::HeaderNewThread);
    if new_hov {
        frame.rect_clipped(new_row, RADIUS_ROW + 2.0, p.hover, area);
    }
    let ncy = new_row.y + new_row.h / 2.0;
    agent_icons::compose_square(
        frame,
        (new_row.x + 12.0, ncy),
        if new_hov { p.text } else { p.text_muted },
        new_row,
    );
    ui_text(
        frame,
        app,
        new_row.x + 25.0,
        new_row,
        "新建对话",
        if new_hov { p.text } else { p.text_muted },
        new_row,
    );
    app.hits.agent.push(new_row, AgentHit::HeaderNewThread);

    new_row.bottom() + 6.0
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
            Action::Schedule => icons::stroke(frame, icons::Icon::Calendar, at, ink, r),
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

/// 【Winc Agent】【来源筛选】在 frame 的 strip 内按 app 的选择和悬停项 hover 绘制按钮，沿用侧栏底色 surface，返回列表起始纵坐标。
pub(super) fn draw_backend_filter_strip(
    app: &mut App,
    frame: &mut Frame<'_>,
    strip: Rect,
    surface: cpui_render::Color,
    hover: Option<AgentHit>,
) -> f32 {
    use crate::app::agent::sidebar_filter::FILTERS;
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small);
    let widths = FILTERS.map(|(_, _, label)| (frame.measure(font, label) + 10.0).max(28.0));
    let mut x = strip.x;
    let mut y = strip.y;
    // 1. 【Winc Agent】【来源筛选】单行放不下时优先将三种具体后端放在同一行
    let wrap = widths.iter().sum::<f32>() + (widths.len() - 1) as f32 * 3.0 > strip.w;
    for (index, ((slot, source, label), width)) in FILTERS.into_iter().zip(widths).enumerate() {
        if x > strip.x && (x + width > strip.right() || (wrap && index == 3)) {
            x = strip.x;
            y += strip.h + 2.0;
        }
        let r = Rect::new(x, y, width.min(strip.w), strip.h);
        let hit = AgentHit::SidebarBackendFilter(slot);
        let active = app.agent.sidebar_backend_filter == source;
        let hovered = hover == Some(hit);
        // 2. 【Winc Agent】【来源筛选】绘制区域和点击区域始终使用相同的换行结果
        if active || hovered {
            let bg = if active {
                ui::neutral_selected(p, surface)
            } else {
                p.hover
            };
            frame.rect_clipped(r, r.h / 2.0, bg, r);
        }
        let ink = if active || hovered {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, r.x + 5.0, r, label, ink, r);
        app.hits.agent.push(r, hit);
        x = r.right() + 3.0;
    }
    y + strip.h + 8.0
}
