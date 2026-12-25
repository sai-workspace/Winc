//! 【Winc Agent】【工作区布局】在原生窗口中按可用空间组合项目导航、聊天和 Bot 事项。

use cpui_render::{Font, Frame, Rect};

use super::{bot_overview, navigation, sidebar, ui};
use crate::app::agent::{AgentHit, workspace_mode::WorkspaceAction as Action};
use crate::app::{App, Hover};
use crate::icons;
use winc_theme::{BUTTON_SMALL, RADIUS_ROW};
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
        icons::chat(frame, pos, ink, r);
    }
    if w == width {
        ui_text_small(frame, app, r.x + 23.0, r, text, ink, r);
    }
    app.hits.agent.push(r, hit);
    let mut edge = r.x - 6.0;
    if active && app.layout.sidebar.right() <= 0.0 && edge - left >= BUTTON_SMALL + 18.0 {
        let toggle = Rect::new(edge - BUTTON_SMALL, y, BUTTON_SMALL, BUTTON_SMALL);
        draw_tools_toggle(app, frame, toggle);
        edge = toggle.x - 4.0;
    }
    if active && edge - left >= BUTTON_SMALL + 64.0 {
        let bot = app.agent.active_bot.is_some() && app.agent.child_view.is_none();
        if bot || app.active_agent_is_builtin() {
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
                icons::list_view(frame, center(b), p.text_muted, b);
            } else {
                super::icons::branch_tree(frame, center(b), p.text_muted, b);
            }
            app.hits.agent.push(b, action);
            edge = b.x - 4.0;
        }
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
    if bot && app.layout.sidebar.right() <= 0.0 && app.agent.workspace_ui.overview.shown(main.w) {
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

/// 【Winc Agent】【工具入口】在 frame 的 r 内绘制 app 的右侧工具开关，无返回值。
fn draw_tools_toggle(app: &mut App, frame: &mut Frame<'_>, r: Rect) {
    let p = &*app.palette;
    let hit = AgentHit::Workspace(Action::ToggleTools);
    if app.pointer.hover == Hover::Agent(hit) {
        frame.rect_clipped(r, RADIUS_ROW, p.hover, r);
    }
    icons::panel(frame, center(r), true, p.text_muted, r);
    app.hits.agent.push(r, hit);
}

/// 【Winc Agent】【独立侧栏】将 app 的导航和工具开关绘制到 frame，编辑器单独显示时仍可操作，无返回值。
pub(super) fn draw_sides(app: &mut App, frame: &mut Frame<'_>) {
    let rail = app.layout.agent_navigation;
    let tools = app.layout.sidebar;
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let button = app.layout.sidebar_button;
    if rail.w > 0.0 {
        frame.surface(rail, ui::sidebar_surface(p));
        frame.within(rail, |frame| {
            let area = navigation::draw_rail(app, frame, rail);
            sidebar::draw_thread_rail(app, frame, area, false);
        });
        frame.rect(
            Rect::new(rail.right() - 1.0, rail.y, 1.0, rail.h),
            p.separator,
        );
    }
    if tools.right() > 0.0 {
        let right = if app.layout.controls.w > 0.0 {
            app.layout.controls.x
        } else {
            tools.right()
        };
        let left = (right - button.w - 10.0).max(button.right() + 6.0);
        draw_tools_toggle(app, frame, Rect::new(left, button.y, button.w, button.h));
        draw_git_entry(app, frame, tools);
        frame.rect(Rect::new(tools.x, tools.y, 1.0, tools.h), p.separator);
        frame.rect(
            Rect::new(tools.x, app.layout.sidebar_header.y - 1.0, tools.w, 1.0),
            p.separator,
        );
    }
}

/// 【Winc Agent】【版本管理】当 app 的仓库尚未就绪时，在 frame 的 tools 标签行保留 Git 入口，无返回值。
fn draw_git_entry(app: &mut App, frame: &mut Frame<'_>, tools: Rect) {
    use winc_layout::SidebarView;
    let tabs: Vec<_> = app.sidebar_tabs().collect();
    let Some((last, _)) = tabs.last() else { return };
    if tabs.iter().any(|(_, tab)| *tab == SidebarView::Commit) {
        if app.commit_shown() {
            draw_git_scope(app, frame, tools, *last);
        }
        return;
    }
    let p = &*app.palette;
    let hit = AgentHit::Workspace(Action::GitTab);
    let label = if app.git_enabled() {
        "Git"
    } else {
        "启用 Git"
    };
    let width = frame.measure(Font::ui(app.fonts.ui_small), label).ceil() + 32.0;
    let r = Rect::new(last.right() + 6.0, last.y, width, last.h).intersect(tools);
    let hovered = app.pointer.hover == Hover::Agent(hit);
    if hovered || app.commit_shown() {
        frame.rect_clipped(r, RADIUS_ROW, p.hover, tools);
    }
    let ink = if hovered || app.commit_shown() {
        p.text
    } else {
        p.text_muted
    };
    icons::git(frame, (r.x + 12.0, center(r).1), 0.93, ink, r);
    ui_text_small(frame, app, r.x + 23.0, r, label, ink, r);
    app.hits.agent.push(r, hit);
}

/// 【Winc Agent】【仓库范围】在 tools 的最后一枚标签 last 右侧绘制 app 的真实范围，在 frame 登记点击区域，无返回值。
fn draw_git_scope(app: &mut App, frame: &mut Frame<'_>, tools: Rect, last: Rect) {
    let count = app.git.repositories.len();
    let multiple = count > 1;
    let label = if app.commit_shows_others() {
        format!("全部仓库  {count}")
    } else if multiple {
        "当前仓库".to_owned()
    } else if let Some(status) = app.git.status.as_ref() {
        format!("{} 项更改", status.entries.len())
    } else {
        return;
    };
    let width = frame.measure(Font::ui(app.fonts.ui_small), &label).ceil() + 18.0;
    let r = Rect::new(tools.right() - width - 9.0, last.y, width, last.h);
    if r.x < last.right() + 6.0 {
        return;
    }
    let hit = AgentHit::Workspace(Action::GitScope);
    let p = &*app.palette;
    let hover = multiple && app.pointer.hover == Hover::Agent(hit);
    if multiple {
        let bg = if hover {
            p.hover
        } else {
            ui::neutral_selected(p, p.sidebar_bg)
        };
        frame.rect_clipped(r, RADIUS_ROW, bg, tools);
        app.hits.agent.push(r, hit);
    }
    ui_text_small(
        frame,
        app,
        r.x + 9.0,
        r,
        &label,
        if hover { p.text } else { p.text_muted },
        r,
    );
}

/// 【Winc Agent】【对话空态】在 frame 的 area 中居中绘制 app 当前后端的引导，无返回值。
pub(super) fn draw_welcome(app: &mut App, frame: &mut Frame<'_>, area: Rect) {
    use cpui_render::Stroke;
    if area.h < 106.0 || area.w < 170.0 {
        return;
    }
    let p = &*app.palette;
    let (x, mid) = center(area);
    let y = mid - 30.0;
    frame.rect_clipped(
        Rect::new(x - 23.0, y - 23.0, 46.0, 46.0),
        23.0,
        ui::neutral_selected(p, p.editor_bg),
        area,
    );
    let border = Rect::new(x - 10.0, y - 8.0, 20.0, 16.0);
    frame.rect_clipped(border, 3.0, p.text, area);
    frame.rect_clipped(
        border.inset(1.5, 1.5),
        1.8,
        ui::neutral_selected(p, p.editor_bg),
        area,
    );
    frame.stroke(
        &[
            Stroke::Line(x - 9.0, y + 6.0, x - 9.0, y + 11.0),
            Stroke::Line(x - 9.0, y + 11.0, x - 4.0, y + 7.0),
        ],
        1.5,
        p.text,
        area,
    );
    let backend = if app.active_agent_is_builtin() {
        "Agent".to_string()
    } else {
        winc_agent::backend_display_badge(&app.active_agent_backend_id())
    };
    let heading = format!("开始与 {backend} 聊天");
    let connect = app.current_agent_model_label() == "未选择模型";
    let hint = if connect {
        "接入模型供应商 (/connect)"
    } else {
        "让它编写代码、解释输出或运行任务"
    };
    for (i, text) in [heading.as_str(), hint].into_iter().enumerate() {
        let font = Font::ui(if i == 0 {
            app.fonts.ui
        } else {
            app.fonts.ui_small
        });
        let text = crate::view::truncate_end(frame, text, font.size, area.w - 16.0);
        let w = frame.measure(font, &text);
        let r = Rect::new(x - w / 2.0, y + 32.0 + i as f32 * 26.0, w, 23.0);
        let color = if i == 0 {
            p.text
        } else if connect {
            app.hits.agent.push(r, AgentHit::EmptyConnectCta);
            p.accent
        } else {
            p.text_muted
        };
        frame.text(
            font,
            (r.x.round(), (center(r).1 + font.size * 0.36).round()),
            &text,
            color,
            area,
        );
    }
}
