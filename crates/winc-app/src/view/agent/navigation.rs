//! 【Winc Agent】【导航】工作区顶栏、新建对话、审批和自动化入口。

use super::header::AGENT_HEADER_H;
use super::icons as agent_icons;
use super::ui;
use crate::app::App;
use crate::app::agent::{AgentHit, workspace_mode::WorkspaceAction as Action};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{center, ui_text, ui_text_small};
use cpui_render::{Font, Frame, Rect};

/// 【Winc Agent】【导航顶栏】按所在区域 area、IDE 侧栏标记 in_sidebar 和悬停项 hover 绘制 app 的顶栏到 frame，返回搜索框纵坐标。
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
    if !in_sidebar && app.agent_workspace_mode() {
        ui_text(frame, app, head_left, head, "Winc", p.text, head);
        let edge = if app.layout.controls.w > 0.0 && app.layout.controls.x > head_left {
            (app.layout.controls.x - 6.0).min(head.right() - 8.0)
        } else {
            head.right() - 8.0
        };
        let r = Rect::new(edge - 26.0, head.y + (head.h - 26.0) / 2.0, 26.0, 26.0);
        if r.x > head_left + 40.0 {
            if hover == Some(AgentHit::HeaderNewThread) {
                frame.rect_clipped(r, RADIUS_ROW, p.hover, head);
            }
            agent_icons::compose_square(frame, center(r), p.text_muted, r);
            app.hits.agent.push(r, AgentHit::HeaderNewThread);
        }
        return head.bottom() + 3.0;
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

/// 【Winc Agent】【导航操作】根据 app 在 frame 的 area 中从 y 开始绘制快捷入口，hover 为悬停项，返回下一区域起点。
pub(super) fn draw_shortcuts(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    mut y: f32,
    hover: Option<AgentHit>,
) -> f32 {
    let p = &*app.palette;
    if area.bottom() - y < 144.0 {
        return y;
    }
    for (action, label) in [(Action::Inbox, "待处理"), (Action::Schedule, "自动化")] {
        let r = Rect::new(area.x + 8.0, y, area.w - 16.0, 29.0);
        let hit = AgentHit::Workspace(action);
        if hover == Some(hit) {
            frame.rect_clipped(r, RADIUS_ROW, p.hover, area);
        }
        let pos = (r.x + 14.0, center(r).1);
        if action == Action::Inbox {
            icons::list_view(frame, pos, p.text_muted, r);
            if app.agent.personal_inbox_pending > 0 {
                ui_text_small(
                    frame,
                    app,
                    r.right() - 30.0,
                    r,
                    &app.agent.personal_inbox_pending.to_string(),
                    p.warning,
                    r,
                );
            }
        } else {
            icons::history(frame, pos, p.text_muted, r);
        }
        ui_text(frame, app, r.x + 29.0, r, label, p.text, r);
        app.hits.agent.push(r, hit);
        y = r.bottom();
    }
    y + 9.0
}

/// 【Winc Agent】【导航底栏】根据 app 在 frame 的 area 底部绘制设置与模式入口，hover 为悬停项，返回列表可用范围。
pub(super) fn draw_bottom(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    hover: Option<AgentHit>,
) -> Rect {
    if area.h < 208.0 {
        return area;
    }
    let p = &*app.palette;
    let footer = Rect::new(area.x + 8.0, area.bottom() - 36.0, area.w - 16.0, 30.0);
    frame.rect(Rect::new(area.x, footer.y - 4.0, area.w, 1.0), p.separator);
    let right = if app.layout.agent.w < 620.0 {
        (Action::SwitchMode, "IDE 模式", footer.right() - 88.0)
    } else {
        (Action::Filters, "筛选", footer.right() - 68.0)
    };
    for (action, label, x) in [(Action::Settings, "设置", footer.x), right] {
        let r = Rect::new(x, footer.y, (footer.right() - x).min(82.0), footer.h);
        let hit = AgentHit::Workspace(action);
        if hover == Some(hit) {
            frame.rect_clipped(r, RADIUS_ROW, p.hover, footer);
        }
        let pos = (r.x + 14.0, center(r).1);
        if action == Action::Settings {
            icons::gear(frame, pos, p.text_muted, r);
        } else if action == Action::Filters {
            icons::list_view(
                frame,
                pos,
                if app.agent.workspace_ui.filters || app.agent.sidebar_backend_filter.is_some() {
                    p.accent
                } else {
                    p.text_muted
                },
                r,
            );
        } else {
            agent_icons::editor_pane(frame, pos, p.text_muted, r);
        }
        ui_text_small(frame, app, r.x + 27.0, r, label, p.text_muted, r);
        app.hits.agent.push(r, hit);
    }
    Rect::new(area.x, area.y, area.w, area.h - 42.0)
}

/// 绘制侧栏搜索框下方的紧凑多后端筛选条（全部 / 内置 / AGY / Codex / Claude），返回下方起始纵坐标。
pub(super) fn draw_backend_filter_strip(
    app: &mut App,
    frame: &mut Frame<'_>,
    strip: Rect,
    surface: cpui_render::Color,
    hover: Option<AgentHit>,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let pills: [(u8, Option<&str>, &str); 5] = [
        (0, None, "全部"),
        (1, Some("builtin"), "内置"),
        (2, Some("agy"), "AGY"),
        (3, Some("codex"), "Codex"),
        (4, Some("claude"), "Claude"),
    ];
    let mut cx = strip.x;
    for (slot, id, label) in pills {
        let w = (frame.measure(Font::ui(app.fonts.ui_small), label) + 10.0).max(28.0);
        if cx + w > strip.right() + 1.0 {
            break;
        }
        let r = Rect::new(cx, strip.y, w, strip.h);
        let hit = AgentHit::SidebarBackendFilter(slot);
        let active = app.agent.sidebar_backend_filter.as_deref() == id;
        let hovered = hover == Some(hit);
        if active {
            frame.rect_clipped(r, r.h / 2.0, ui::neutral_selected(p, surface), strip);
        } else if hovered {
            frame.rect_clipped(r, r.h / 2.0, p.hover, strip);
        }
        let ink = if active {
            p.text
        } else if hovered {
            p.text_muted
        } else {
            p.text_dim
        };
        ui_text_small(frame, app, r.x + 5.0, r, label, ink, r);
        app.hits.agent.push(r, hit);
        cx = r.right() + 3.0;
    }
    strip.bottom() + 8.0
}
