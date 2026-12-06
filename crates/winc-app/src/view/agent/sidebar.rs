//! Agent 多会话并行线程栏绘制（左侧栏 `SidebarView::Agent` 与 Codex 宽屏双栏共用）：
//! - 顶部标题行与精炼筛选输入框（带内置放大镜与 7px 清晰关闭按钮）；
//! - 清晰分隔「运行与活跃线程」与「历史会话」，单行采用圆角描边卡片与状态徽标。

use cpui_render::{Color, Font, Frame, Rect};

use super::header::AGENT_HEADER_H;
use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::ThreadStatusKind;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::{BUTTON_SMALL, RADIUS_ROW};
use crate::view::{
    center, draw_bar_field, draw_button, field_box, truncate_end, ui_text, ui_text_small,
};

/// 线程单行条目步进高度（逻辑像素）。
const THREAD_CARD_H: f32 = 52.0;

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

    // 1. 顶部栏：线程标题与 +新建按钮
    let top_h = if in_sidebar {
        app.layout.sidebar_header.h.max(28.0)
    } else {
        AGENT_HEADER_H
    };
    let head = Rect::new(area.x, area.y, area.w, top_h);
    let mut head_left = head.x + 12.0;
    if !in_sidebar
        && app.layout.sidebar_button.w > 0.0
        && app.layout.sidebar_button.y < head.bottom()
        && app.layout.sidebar_button.right() > head.x
    {
        head_left = head_left.max(app.layout.sidebar_button.right() + 6.0);
    }
    ui_text(frame, app, head_left, head, "对话线程", p.text, head);
    let add_rect = Rect::new(
        head.right() - 10.0 - BUTTON_SMALL,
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
    icons::plus(frame, center(add_rect), 10.0, p.text_muted, head);
    app.hits.agent.push(add_rect, AgentHit::HeaderNewThread);

    // 2. 带放大镜的筛选框
    let filter_box = Rect::new(
        area.x + 10.0,
        head.bottom() + 4.0,
        (area.w - 20.0).max(20.0),
        28.0,
    );
    let focused = app.focus == Focus::AgentSidebarFilter;
    field_box(app, frame, filter_box, surface, focused, false);
    icons::search(
        frame,
        (filter_box.x + 13.0, filter_box.y + filter_box.h / 2.0),
        0.85,
        p.text_dim,
        filter_box,
    );
    let show_clear = !app.agent.sidebar_filter.text().is_empty();
    let inner_right = if show_clear {
        filter_box.right() - 24.0
    } else {
        filter_box.right() - 8.0
    };
    let field_rect = Rect::new(
        filter_box.x + 25.0,
        filter_box.y,
        (inner_right - (filter_box.x + 25.0)).max(8.0),
        filter_box.h,
    );
    let mut filter = std::mem::take(&mut app.agent.sidebar_filter);
    let caret = draw_bar_field(app, frame, field_rect, &mut filter, "搜索对话线程…", focused);
    app.agent.sidebar_filter = filter;
    if focused {
        app.ime.cursor = caret;
    }
    if show_clear {
        let clr = Rect::new(
            filter_box.right() - 22.0,
            filter_box.y + 4.0,
            20.0,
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
        icons::close(frame, center(clr), 6.5, p.text_dim, filter_box);
        app.hits.agent.push(clr, AgentHit::SidebarFilterClear);
    }

    // 3. 长程自治目标摘要胶囊
    let mut list_top = filter_box.bottom() + 8.0;
    if let Some(goal) = &app.agent.current_goal {
        let banner = Rect::new(area.x + 10.0, list_top, (area.w - 20.0).max(20.0), 34.0);
        let bg = ui::tinted_surface(p.group_bg, p.accent, 0.10);
        ui::draw_bordered_card(frame, banner, RADIUS_ROW + 2.0, p.accent.alpha(0.35), bg, area);
        agent_icons::goal_target(frame, (banner.x + 14.0, banner.y + 17.0), p.accent, banner);
        let title = truncate_end(
            frame,
            &goal.objective,
            app.fonts.ui_small,
            (banner.w - 34.0).max(16.0),
        );
        ui_text_small(frame, app, banner.x + 26.0, banner, &title, p.text, banner);
        app.hits.agent.push(banner, AgentHit::HeaderGoal);
        list_top = banner.bottom() + 8.0;
    }

    // 4. 线程列表（按 活跃线程 / 历史会话 分组展示）
    let list_rect = Rect::new(area.x, list_top, area.w, (area.bottom() - list_top - 6.0).max(0.0));
    app.hits.agent.thread_list_rect = list_rect;
    let rows = app.agent_thread_rows();
    if rows.is_empty() {
        let box_w = (list_rect.w - 24.0).max(80.0);
        let empty_r = Rect::new(list_rect.x + 12.0, list_rect.y + 18.0, box_w, 72.0);
        let fill = ui::elevated_surface(p);
        ui::draw_bordered_card(frame, empty_r, RADIUS_ROW + 2.0, p.separator, fill, list_rect);
        let cx = empty_r.x + empty_r.w / 2.0;
        icons::sparkle(frame, (cx, empty_r.y + 18.0), p.text_dim, list_rect);
        let empty_title = if app.agent.sidebar_filter.text().trim().is_empty() {
            "暂无历史会话"
        } else {
            "暂无匹配对话线程"
        };
        let tw = frame.measure(Font::ui(app.fonts.ui_small), empty_title);
        ui_text_small(
            frame,
            app,
            (cx - tw / 2.0).max(empty_r.x + 8.0),
            Rect::new(empty_r.x + 8.0, empty_r.y + 28.0, empty_r.w - 16.0, 18.0),
            empty_title,
            p.text_muted,
            list_rect,
        );
        let hint = "点击右上角 + 开启新线程";
        let hw = frame.measure(Font::ui(app.fonts.ui_small), hint);
        ui_text_small(
            frame,
            app,
            (cx - hw / 2.0).max(empty_r.x + 8.0),
            Rect::new(empty_r.x + 8.0, empty_r.y + 46.0, empty_r.w - 16.0, 18.0),
            hint,
            p.text_dim,
            list_rect,
        );
        return;
    }

    let ui_small = app.fonts.ui_small;
    frame.within(list_rect, |frame| {
        let mut y = list_rect.y;
        let mut drew_active_hdr = false;
        let mut drew_history_hdr = false;
        for (idx, row) in rows.iter().enumerate() {
            if y >= list_rect.bottom() {
                break;
            }
            if row.status != ThreadStatusKind::Inactive && !drew_active_hdr {
                drew_active_hdr = true;
                ui::draw_section_label(
                    app,
                    frame,
                    Rect::new(list_rect.x + 12.0, y, list_rect.w - 24.0, 18.0),
                    "活跃线程",
                    list_rect,
                );
                y += 20.0;
            } else if row.status == ThreadStatusKind::Inactive && !drew_history_hdr {
                drew_history_hdr = true;
                if drew_active_hdr {
                    y += 4.0;
                }
                ui::draw_section_label(
                    app,
                    frame,
                    Rect::new(list_rect.x + 12.0, y, list_rect.w - 24.0, 18.0),
                    "历史会话",
                    list_rect,
                );
                y += 20.0;
            }
            if y >= list_rect.bottom() {
                break;
            }

            let item = Rect::new(
                list_rect.x + 8.0,
                y,
                (list_rect.w - 16.0).max(16.0),
                THREAD_CARD_H - 4.0,
            );
            let select_hit = if row.status == ThreadStatusKind::Inactive {
                AgentHit::RecentResume(idx)
            } else {
                AgentHit::ThreadSelect(idx)
            };
            let hovered = hover == Some(select_hit) || hover == Some(AgentHit::ThreadClose(idx));
            if row.is_active {
                let border = if app.focus == Focus::Agent {
                    p.accent.alpha(0.65)
                } else {
                    p.border
                };
                ui::draw_bordered_card(frame, item, RADIUS_ROW + 2.0, border, p.selected, list_rect);
            } else if hovered {
                frame.rect_clipped(item, RADIUS_ROW + 2.0, p.hover, list_rect);
            }

            let dot_color = status_color(p, row.status);
            agent_icons::status_dot(frame, (item.x + 13.0, item.y + 15.0), 3.0, dot_color, item);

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
                icons::close(frame, center(close_r), 6.5, p.text_dim, item);
                app.hits.agent.push(close_r, AgentHit::ThreadClose(idx));
                title_right = close_r.x - 4.0;
            }
            if row.changed_count > 0 {
                let badge = format!("{} 文件", row.changed_count);
                let bw = frame.measure(Font::ui(ui_small), &badge) + 10.0;
                if title_right - bw > item.x + 56.0 {
                    ui::draw_pill_badge(
                        app,
                        frame,
                        title_right - bw,
                        item.y + 15.0,
                        &badge,
                        p.selected_inactive,
                        Some(p.separator),
                        p.text_muted,
                        item,
                    );
                    title_right = title_right - bw - 5.0;
                }
            }

            let title_row = Rect::new(
                item.x + 23.0,
                item.y + 5.0,
                (title_right - (item.x + 23.0)).max(12.0),
                20.0,
            );
            let title = truncate_end(frame, &row.title, app.fonts.ui, title_row.w);
            let title_color = if row.unread_activity { p.accent } else { p.text };
            ui_text(frame, app, title_row.x, title_row, &title, title_color, title_row);

            let sub_row = Rect::new(
                item.x + 23.0,
                item.y + 25.0,
                (item.w - 31.0).max(12.0),
                16.0,
            );
            let sub_text = if row.status == ThreadStatusKind::Running
                && !row.subtitle.contains("运行中")
            {
                format!("运行中 · {}", row.subtitle)
            } else if row.status == ThreadStatusKind::WaitingInput
                && !row.subtitle.contains("等待")
            {
                format!("等待操作 · {}", row.subtitle)
            } else {
                row.subtitle.clone()
            };
            let sub = truncate_end(frame, &sub_text, ui_small, sub_row.w);
            let sub_col = if matches!(
                row.status,
                ThreadStatusKind::Running | ThreadStatusKind::WaitingInput
            ) {
                dot_color
            } else {
                p.text_dim
            };
            ui_text_small(frame, app, sub_row.x, sub_row, &sub, sub_col, sub_row);

            app.hits.agent.push(item, select_hit);
            y += THREAD_CARD_H;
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
