//! 【Winc Agent】【并行线程侧栏】参考 Synara 左侧轨道美学（左侧栏 `SidebarView::Agent` 与宽屏双栏共用）：
//! - 顶部静谧标题与单一「新建对话」无边框动作行（杜绝双控件重复高亮）；
//! - 精炼搜索框与按「最近 / 历史」分组的双行线程条目；
//! - 支持平滑滚轮滚动与极细原生滚动条，采用柔和中性圆角选中态。

use cpui_render::{Color, Font, Frame, Rect};

use super::header::AGENT_HEADER_H;
use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::ThreadStatusKind;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::layout::scrollbar_thumb;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::{
    center, draw_bar_field, draw_button, field_box, truncate_end, ui_text, ui_text_small,
};

/// 线程双行条目步进高度（逻辑像素，兼顾标题与下方元信息留白）。
const THREAD_ROW_STEP: f32 = 46.0;

/// 左侧栏 `SidebarView::Agent` 入口绘制。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let s = app.layout.sidebar;
    let header = app.layout.sidebar_header;
    let area = Rect::new(s.x, header.y, s.w, (s.bottom() - header.y).max(0.0));
    draw_thread_rail(app, frame, area, true);
}

/// 在给定矩形 `area` 中绘制并行线程列表（左侧栏与宽屏双栏共用）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 侧栏绘制区域
/// - `in_sidebar`: 是否处于左侧主侧栏容器内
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
    let surface = if in_sidebar {
        p.sidebar_bg
    } else {
        ui::sidebar_surface(p)
    };
    let hover = match app.pointer.hover {
        Hover::Agent(hit) => Some(hit),
        _ => None,
    };

    // 1. 顶部静谧栏：纯净标题（新建入口由紧邻下方的「新建对话」专属行承担）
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
    ui_text(frame, app, head_left, head, "对话", p.text, head);

    // 2. Synara 风格顶部「新建对话」静谧动作行（无边框，悬停显现柔和圆角底）
    let new_row = Rect::new(
        area.x + 8.0,
        head.bottom() + 2.0,
        (area.w - 16.0).max(20.0),
        30.0,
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

    // 3. 精炼圆角搜索框
    let filter_box = Rect::new(
        area.x + 10.0,
        new_row.bottom() + 6.0,
        (area.w - 20.0).max(20.0),
        27.0,
    );
    let focused = app.focus == Focus::AgentSidebarFilter;
    field_box(app, frame, filter_box, surface, focused, false);
    icons::search(
        frame,
        (filter_box.x + 13.0, filter_box.y + filter_box.h / 2.0),
        0.82,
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
    let caret = draw_bar_field(app, frame, field_rect, &mut filter, "搜索对话…", focused);
    app.agent.sidebar_filter = filter;
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(filter_box, AgentHit::SidebarFilterInput);
    if show_clear {
        let clr = Rect::new(
            filter_box.right() - 22.0,
            filter_box.y + 3.5,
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
        icons::close(frame, center(clr), 6.2, p.text_dim, filter_box);
        app.hits.agent.push(clr, AgentHit::SidebarFilterClear);
    }

    // 4. 长程自治目标摘要胶囊（若有）
    let mut list_top = filter_box.bottom() + 10.0;
    if let Some(goal) = &app.agent.current_goal {
        let banner = Rect::new(area.x + 10.0, list_top, (area.w - 20.0).max(20.0), 32.0);
        let bg = ui::tinted_surface(surface, p.accent, 0.08);
        ui::draw_bordered_card(frame, banner, RADIUS_ROW + 2.0, p.accent.alpha(0.28), bg, area);
        agent_icons::goal_target(frame, (banner.x + 13.0, banner.y + 16.0), p.accent, banner);
        let title = truncate_end(
            frame,
            &goal.objective,
            app.fonts.ui_small,
            (banner.w - 32.0).max(16.0),
        );
        ui_text_small(frame, app, banner.x + 25.0, banner, &title, p.text, banner);
        app.hits.agent.push(banner, AgentHit::HeaderGoal);
        list_top = banner.bottom() + 10.0;
    }

    // 5. 线程列表（按 最近 / 历史 静谧分组并支持滚轮平滑滚动）
    let list_rect = Rect::new(
        area.x,
        list_top,
        area.w,
        (area.bottom() - list_top - 6.0).max(0.0),
    );
    app.hits.agent.thread_list_rect = list_rect;
    let rows = app.agent_thread_rows();
    if rows.is_empty() {
        app.agent.thread_list_scroll = 0.0;
        app.agent.thread_list_max_scroll = 0.0;
        let empty_y = list_rect.y + 20.0;
        let empty_title = if app.agent.sidebar_filter.text().trim().is_empty() {
            "暂无历史对话"
        } else {
            "未找到匹配对话"
        };
        ui_text_small(
            frame,
            app,
            list_rect.x + 14.0,
            Rect::new(
                list_rect.x + 14.0,
                empty_y,
                (list_rect.w - 28.0).max(20.0),
                18.0,
            ),
            empty_title,
            p.text_muted,
            list_rect,
        );
        ui_text_small(
            frame,
            app,
            list_rect.x + 14.0,
            Rect::new(
                list_rect.x + 14.0,
                empty_y + 19.0,
                (list_rect.w - 28.0).max(20.0),
                18.0,
            ),
            "点击上方新建对话开始",
            p.text_dim,
            list_rect,
        );
        return;
    }

    // 5.1 预先计算列表总高度并更新滚轮滚动上限
    let has_active = rows.iter().any(|r| r.status != ThreadStatusKind::Inactive);
    let has_history = rows.iter().any(|r| r.status == ThreadStatusKind::Inactive);
    let headers_h = (if has_active { 22.0 } else { 0.0 })
        + (if has_history {
            22.0 + if has_active { 10.0 } else { 0.0 }
        } else {
            0.0
        });
    let total_h = headers_h + rows.len() as f32 * THREAD_ROW_STEP + 8.0;
    let max_scroll = (total_h - list_rect.h).max(0.0);
    app.agent.thread_list_max_scroll = max_scroll;
    app.agent.thread_list_scroll = app.agent.thread_list_scroll.clamp(0.0, max_scroll);
    let scroll = app.agent.thread_list_scroll;
    let right_gutter = if max_scroll > 1.0 { 6.0 } else { 0.0 };
    if scroll > 1.0 {
        frame.rect_clipped(
            Rect::new(area.x + 10.0, list_rect.y - 3.0, (area.w - 20.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            area,
        );
    }

    let ui_small = app.fonts.ui_small;
    let turn = icons::spin_turn();
    frame.within(list_rect, |frame| {
        let mut y = list_rect.y - scroll;
        let mut drew_active_hdr = false;
        let mut drew_history_hdr = false;
        for (idx, row) in rows.iter().enumerate() {
            if row.status != ThreadStatusKind::Inactive && !drew_active_hdr {
                drew_active_hdr = true;
                if y + 18.0 >= list_rect.y && y <= list_rect.bottom() {
                    ui::draw_section_label(
                        app,
                        frame,
                        Rect::new(list_rect.x + 14.0, y, list_rect.w - 28.0, 18.0),
                        "最近",
                        list_rect,
                    );
                }
                y += 22.0;
            } else if row.status == ThreadStatusKind::Inactive && !drew_history_hdr {
                drew_history_hdr = true;
                if drew_active_hdr {
                    y += 10.0;
                }
                if y + 18.0 >= list_rect.y && y <= list_rect.bottom() {
                    ui::draw_section_label(
                        app,
                        frame,
                        Rect::new(list_rect.x + 14.0, y, list_rect.w - 28.0, 18.0),
                        "历史",
                        list_rect,
                    );
                }
                y += 22.0;
            }

            let item = Rect::new(
                list_rect.x + 8.0,
                y,
                (list_rect.w - 16.0 - right_gutter).max(16.0),
                THREAD_ROW_STEP - 2.0,
            );
            y += THREAD_ROW_STEP;
            if item.bottom() < list_rect.y || item.y > list_rect.bottom() {
                continue;
            }

            let select_hit = if row.status == ThreadStatusKind::Inactive {
                AgentHit::RecentResume(idx)
            } else {
                AgentHit::ThreadSelect(idx)
            };
            let hovered = hover == Some(select_hit) || hover == Some(AgentHit::ThreadClose(idx));
            if row.is_active {
                frame.rect_clipped(
                    item,
                    RADIUS_ROW + 2.0,
                    ui::neutral_selected(p, surface),
                    list_rect,
                );
            } else if hovered {
                frame.rect_clipped(item, RADIUS_ROW + 2.0, p.hover, list_rect);
            }

            let lead_pos = (item.x + 13.0, item.y + 13.5);
            match row.status {
                ThreadStatusKind::Running => {
                    icons::spinner(frame, lead_pos, 3.8, turn, p.accent, item);
                }
                ThreadStatusKind::WaitingInput => {
                    agent_icons::status_dot(frame, lead_pos, 2.8, p.warning, item);
                }
                ThreadStatusKind::ActiveIdle => {
                    let col = if row.is_active { p.text } else { p.text_dim };
                    icons::sparkle(frame, lead_pos, col, item);
                }
                ThreadStatusKind::Inactive => {
                    icons::history(frame, lead_pos, p.text_dim, item);
                }
            }
            let content_left = item.x + 24.0;

            let mut title_right = item.right() - 8.0;
            if row.status != ThreadStatusKind::Inactive && (hovered || row.is_active) {
                let close_r = Rect::new(title_right - 18.0, item.y + 4.5, 18.0, 18.0);
                draw_button(
                    frame,
                    p,
                    close_r,
                    item,
                    hover == Some(AgentHit::ThreadClose(idx)),
                    false,
                );
                icons::close(frame, center(close_r), 5.8, p.text_dim, item);
                app.hits
                    .agent
                    .push(close_r.intersect(list_rect), AgentHit::ThreadClose(idx));
                title_right = close_r.x - 4.0;
            }
            if row.changed_count > 0 {
                let badge = format!("+{}", row.changed_count);
                let bw = frame.measure(Font::ui(ui_small), &badge) + 10.0;
                if title_right - bw > content_left + 44.0 {
                    ui::draw_pill_badge(
                        app,
                        frame,
                        title_right - bw,
                        item.y + 13.5,
                        &badge,
                        ui::tinted_surface(surface, p.git_added, 0.14),
                        None,
                        p.git_added,
                        item,
                    );
                    title_right = title_right - bw - 5.0;
                }
            }

            let title_row = Rect::new(
                content_left,
                item.y + 4.5,
                (title_right - content_left).max(12.0),
                18.0,
            );
            let title = truncate_end(frame, &row.title, app.fonts.ui, title_row.w);
            let title_color = if row.unread_activity {
                p.accent
            } else if row.is_active || hovered {
                p.text
            } else {
                p.text_muted
            };
            ui_text(
                frame,
                app,
                title_row.x,
                title_row,
                &title,
                title_color,
                title_row,
            );

            let sub_row = Rect::new(
                content_left,
                item.y + 23.0,
                (item.right() - 8.0 - content_left).max(12.0),
                15.0,
            );
            let sub_text = if row.status == ThreadStatusKind::Inactive {
                ui::format_short_timestamp(&row.subtitle)
            } else if row.status == ThreadStatusKind::Running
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
                status_color(p, row.status)
            } else {
                p.text_dim
            };
            ui_text_small(frame, app, sub_row.x, sub_row, &sub, sub_col, sub_row);

            app.hits
                .agent
                .push(item.intersect(list_rect), select_hit);
        }

        // 5.2 超屏时于右侧绘制极细原生圆角滚动滑块
        if max_scroll > 1.0 && list_rect.h > 28.0 {
            let track = Rect::new(
                list_rect.right() - SCROLLBAR_THUMB - 2.0,
                list_rect.y + 4.0,
                SCROLLBAR_THUMB,
                (list_rect.h - 8.0).max(0.0),
            );
            if let Some(thumb) = scrollbar_thumb(track, scroll, total_h) {
                frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, p.scrollbar, list_rect);
            }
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
