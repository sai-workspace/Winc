//! Agent 多会话并行线程栏绘制：
//! - 共用一套列表组件渲染「左侧栏 `SidebarView::Agent`」与「Codex 最大化双栏模式左轨」；
//! - 包含筛选框 `sidebar_filter`、+新建对话按钮、线程运行态指示灯及一键唤醒/关闭操作。

use cpui_render::{Color, Frame, Rect};

use super::header::AGENT_HEADER_H;
use super::icons as agent_icons;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::ThreadStatusKind;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::{BUTTON_SMALL, RADIUS_ROW};
use crate::view::{
    center, draw_bar_field, draw_button, field_box, row_color, truncate_end, ui_text,
    ui_text_small,
};

/// 线程单行条目高度（逻辑像素）。
const THREAD_ROW_H: f32 = 46.0;

/// 左侧栏 `SidebarView::Agent` 入口绘制。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let s = app.layout.sidebar;
    let header = app.layout.sidebar_header;
    let area = Rect::new(s.x, header.y, s.w, (s.bottom() - header.y).max(0.0));
    draw_thread_rail(app, frame, area, true);
}

/// 在给定矩形 `area` 中绘制并行线程列表（左侧栏与 Codex 双栏模式共用）。
pub(super) fn draw_thread_rail(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    in_sidebar: bool,
) {
    if area.w <= 16.0 || area.h <= 32.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let surface = if in_sidebar { p.sidebar_bg } else { p.editor_bg };
    let hover = match app.pointer.hover {
        Hover::Agent(hit) => Some(hit),
        _ => None,
    };

    // 1. 顶部标题与 +新建会话按钮
    let top_h = if in_sidebar {
        app.layout.sidebar_header.h.max(28.0)
    } else {
        AGENT_HEADER_H
    };
    let head = Rect::new(area.x, area.y, area.w, top_h);
    let mut head_left = head.x + 10.0;
    if !in_sidebar
        && app.layout.sidebar_button.w > 0.0
        && app.layout.sidebar_button.y < head.bottom()
        && app.layout.sidebar_button.right() > head.x
    {
        head_left = head_left.max(app.layout.sidebar_button.right() + 6.0);
    }
    ui_text(frame, app, head_left, head, "对话线程", p.text, head);
    let add_rect = Rect::new(
        head.right() - 8.0 - BUTTON_SMALL,
        head.y + (head.h - BUTTON_SMALL) / 2.0,
        BUTTON_SMALL,
        BUTTON_SMALL,
    );
    draw_button(
        frame,
        p,
        add_rect,
        head,
        hover == Some(AgentHit::HeaderNewThread),
        false,
    );
    icons::plus(frame, center(add_rect), 11.0, p.text_muted, head);
    app.hits.agent.push(add_rect, AgentHit::HeaderNewThread);

    // 2. 搜索筛选框（必须绘制以刷新 `sidebar_filter.view.area` 供点击与 IME 定位）
    let filter_box = Rect::new(area.x + 10.0, head.bottom() + 4.0, (area.w - 20.0).max(20.0), 26.0);
    let focused = app.focus == Focus::AgentSidebarFilter;
    field_box(app, frame, filter_box, surface, focused, false);
    let show_clear = !app.agent.sidebar_filter.text().is_empty();
    let inner_right = if show_clear {
        filter_box.right() - 22.0
    } else {
        filter_box.right() - 8.0
    };
    let field_rect = Rect::new(
        filter_box.x + 8.0,
        filter_box.y,
        (inner_right - (filter_box.x + 8.0)).max(8.0),
        filter_box.h,
    );
    let mut filter = std::mem::take(&mut app.agent.sidebar_filter);
    let caret = draw_bar_field(app, frame, field_rect, &mut filter, "筛选会话…", focused);
    app.agent.sidebar_filter = filter;
    if focused {
        app.ime.cursor = caret;
    }
    if show_clear {
        let clr = Rect::new(
            filter_box.right() - 20.0,
            filter_box.y + 3.0,
            18.0,
            20.0,
        );
        draw_button(
            frame,
            p,
            clr,
            filter_box,
            hover == Some(AgentHit::SidebarFilterClear),
            false,
        );
        icons::close(frame, center(clr), 0.85, p.text_dim, filter_box);
        app.hits.agent.push(clr, AgentHit::SidebarFilterClear);
    }

    // 3. 长程自治目标摘要徽章（若活跃则固定展示于线程列表顶部）
    let mut list_top = filter_box.bottom() + 8.0;
    if let Some(goal) = &app.agent.current_goal {
        let banner = Rect::new(area.x + 10.0, list_top, (area.w - 20.0).max(20.0), 32.0);
        frame.rect_clipped(banner, RADIUS_ROW, p.selected_unfocused, area);
        agent_icons::goal_target(frame, (banner.x + 12.0, banner.y + 16.0), p.accent, banner);
        let title = truncate_end(
            frame,
            &goal.objective,
            app.fonts.ui_small,
            (banner.w - 30.0).max(16.0),
        );
        ui_text_small(frame, app, banner.x + 24.0, banner, &title, p.text, banner);
        app.hits.agent.push(banner, AgentHit::HeaderGoal);
        list_top = banner.bottom() + 6.0;
    }

    // 4. 线程列表主体区域
    let list_rect = Rect::new(area.x, list_top, area.w, (area.bottom() - list_top - 4.0).max(0.0));
    app.hits.agent.thread_list_rect = list_rect;
    let rows = app.agent_thread_rows();
    if rows.is_empty() {
        let hint_rect = Rect::new(list_rect.x + 14.0, list_rect.y + 12.0, (list_rect.w - 28.0).max(10.0), 22.0);
        ui_text_small(frame, app, hint_rect.x, hint_rect, "暂无匹配线程", p.text_dim, list_rect);
        return;
    }

    frame.within(list_rect, |frame| {
        let mut y = list_rect.y;
        for (idx, row) in rows.iter().enumerate() {
            if y >= list_rect.bottom() {
                break;
            }
            let item = Rect::new(list_rect.x + 6.0, y, (list_rect.w - 12.0).max(16.0), THREAD_ROW_H - 4.0);
            let select_hit = if row.status == ThreadStatusKind::Inactive {
                AgentHit::RecentResume(idx)
            } else {
                AgentHit::ThreadSelect(idx)
            };
            let hovered = hover == Some(select_hit) || hover == Some(AgentHit::ThreadClose(idx));
            if let Some(bg) = row_color(p, row.is_active, app.focus == Focus::Agent, hovered) {
                frame.rect_clipped(item, RADIUS_ROW, bg, list_rect);
            }

            // 状态小圆点（等待人工介入=警告色，运行中=强调色，活跃待命=新增绿，历史=弱灰）
            let dot_color = status_color(p, row.status);
            agent_icons::status_dot(frame, (item.x + 11.0, item.y + 15.0), 3.2, dot_color, item);

            // 右上角改动文件徽章或关闭按钮
            let mut title_right = item.right() - 8.0;
            if row.status != ThreadStatusKind::Inactive && (hovered || row.is_active) {
                let close_r = Rect::new(title_right - 18.0, item.y + 6.0, 18.0, 18.0);
                draw_button(
                    frame,
                    p,
                    close_r,
                    item,
                    hover == Some(AgentHit::ThreadClose(idx)),
                    false,
                );
                icons::close(frame, center(close_r), 0.78, p.text_dim, item);
                app.hits.agent.push(close_r, AgentHit::ThreadClose(idx));
                title_right = close_r.x - 4.0;
            }
            if row.changed_count > 0 {
                let badge = format!("{}文件", row.changed_count);
                let bw = frame.measure(Font_ui_small(app), &badge) + 8.0;
                if title_right - bw > item.x + 48.0 {
                    let br = Rect::new(title_right - bw, item.y + 7.0, bw, 16.0);
                    frame.rect_clipped(br, 4.0, p.selected_inactive, item);
                    ui_text_small(frame, app, br.x + 4.0, br, &badge, p.text_muted, br);
                    title_right = br.x - 4.0;
                }
            }

            let title_row = Rect::new(item.x + 20.0, item.y + 4.0, (title_right - (item.x + 20.0)).max(12.0), 20.0);
            let title = truncate_end(frame, &row.title, app.fonts.ui, title_row.w);
            let title_color = if row.unread_activity { p.accent } else { p.text };
            ui_text(frame, app, title_row.x, title_row, &title, title_color, title_row);

            let sub_row = Rect::new(item.x + 20.0, item.y + 23.0, (item.w - 28.0).max(12.0), 16.0);
            let sub = truncate_end(frame, &row.subtitle, app.fonts.ui_small, sub_row.w);
            ui_text_small(frame, app, sub_row.x, sub_row, &sub, p.text_dim, sub_row);

            app.hits.agent.push(item, select_hit);
            y += THREAD_ROW_H;
        }
    });
}

fn status_color(p: &crate::theme::Palette, status: ThreadStatusKind) -> Color {
    match status {
        ThreadStatusKind::WaitingInput => p.warning,
        ThreadStatusKind::Running => p.accent,
        ThreadStatusKind::ActiveIdle => p.git_added,
        ThreadStatusKind::Inactive => p.text_dim,
    }
}

#[allow(non_snake_case)]
fn Font_ui_small(app: &App) -> cpui_render::Font {
    cpui_render::Font::ui(app.fonts.ui_small)
}
