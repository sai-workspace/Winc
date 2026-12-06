//! 【Winc Agent】【Synara 折叠项目对话树侧栏】参考 Synara 左侧栏层次结构：
//! - 顶部静谧「对话」标题、「新建对话」动作行与紧凑搜索框；
//! - 主体采用 `项目 (Projects) -> 文件夹折叠组 -> 紧凑单行对话（默认前 5 条 + 展开更多）-> 其他对话 ›` 树状折叠结构；
//! - 支持平滑滚轮滚动、滚动态顶部分隔线与极细原生滚动条。

use cpui_render::{Font, Frame, Rect};

use super::header::AGENT_HEADER_H;
use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::{ThreadListRow, ThreadStatusKind};
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::layout::scrollbar_thumb;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::{
    center, draw_bar_field, draw_button, field_box, truncate_end, ui_text, ui_text_small,
};

/// 单行紧凑对话条目步进高度（逻辑像素，对齐 Synara 图 7 紧凑列表节奏）。
const COMPACT_ROW_H: f32 = 29.0;
/// 折叠分组标题行高度（逻辑像素）。
const GROUP_ROW_H: f32 = 28.0;
/// 当前项目默认折叠展示的对话条数上限。
const DEFAULT_VISIBLE_THREADS: usize = 5;

/// 左侧栏 `SidebarView::Agent` 入口绘制。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let s = app.layout.sidebar;
    let header = app.layout.sidebar_header;
    let area = Rect::new(s.x, header.y, s.w, (s.bottom() - header.y).max(0.0));
    draw_thread_rail(app, frame, area, true);
}

/// 在给定矩形 `area` 中绘制 Synara 风格折叠项目对话树侧栏。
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

    // 2. 精炼圆角搜索框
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

    // 2.5 多后端快捷筛选条（全部 / 内置 / AGY / Codex / Claude）
    let mut list_top = draw_backend_filter_strip(
        app,
        frame,
        Rect::new(
            area.x + 10.0,
            filter_box.bottom() + 6.0,
            (area.w - 20.0).max(20.0),
            21.0,
        ),
        surface,
        hover,
    );

    // 3. 长程目标提示胶囊（若有）
    if let Some(goal) = &app.agent.current_goal {
        let banner = Rect::new(area.x + 10.0, list_top, (area.w - 20.0).max(20.0), 30.0);
        let bg = ui::tinted_surface(surface, p.accent, 0.08);
        ui::draw_bordered_card(frame, banner, RADIUS_ROW + 2.0, p.accent.alpha(0.28), bg, area);
        agent_icons::goal_target(frame, (banner.x + 13.0, banner.y + 15.0), p.accent, banner);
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

    // 4. 划分「当前项目 (Projects)」与「其他对话 (Chats)」两组，构建可折叠目录树
    let list_rect = Rect::new(
        area.x,
        list_top,
        area.w,
        (area.bottom() - list_top - 6.0).max(0.0),
    );
    app.hits.agent.thread_list_rect = list_rect;

    let rows = app.agent_thread_rows();
    let filtering = !app.agent.sidebar_filter.text().trim().is_empty();
    if rows.is_empty() {
        app.agent.thread_list_scroll = 0.0;
        app.agent.thread_list_max_scroll = 0.0;
        let empty_y = list_rect.y + 18.0;
        let empty_title = if filtering {
            "未找到匹配对话"
        } else {
            "暂无历史对话"
        };
        ui_text_small(
            frame,
            app,
            list_rect.x + 14.0,
            Rect::new(list_rect.x + 14.0, empty_y, (list_rect.w - 28.0).max(20.0), 18.0),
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

    let workspaces = app.agent_workspace_items();
    let mut ws_buckets: Vec<Vec<usize>> = vec![Vec::new(); workspaces.len()];
    let mut chat_indices = Vec::new();
    let active_ws_idx = workspaces.iter().position(|w| w.active).unwrap_or(0);

    for (idx, row) in rows.iter().enumerate() {
        let matched = if row.cwd.trim().is_empty() && row.status != ThreadStatusKind::Inactive {
            (!workspaces.is_empty()).then_some(active_ws_idx)
        } else {
            workspaces
                .iter()
                .position(|w| paths_match(&row.cwd, &w.path.to_string_lossy()))
                .or_else(|| {
                    (row.status != ThreadStatusKind::Inactive && !workspaces.is_empty())
                        .then_some(active_ws_idx)
                })
        };
        if let Some(wi) = matched {
            ws_buckets[wi].push(idx);
        } else {
            chat_indices.push(idx);
        }
    }

    // 4.1 计算全部工作区分组与「其他对话」的总逻辑高度
    let mut total_h = 22.0;
    for (wi, ws) in workspaces.iter().enumerate() {
        let ws_key = crate::app::agent::workspaces::normalize_ws_key(&ws.path.to_string_lossy());
        let expanded = filtering || !app.agent.collapsed_workspaces.contains(&ws_key);
        let show_all = filtering
            || app.agent.expanded_all_workspaces.contains(&ws_key)
            || (wi == 0 && app.agent.sidebar_show_all_project);
        let bucket = &ws_buckets[wi];
        let visible = if expanded {
            if show_all {
                bucket.len()
            } else {
                bucket.len().min(DEFAULT_VISIBLE_THREADS)
            }
        } else {
            0
        };
        total_h += GROUP_ROW_H + visible as f32 * COMPACT_ROW_H;
        if !filtering && expanded && bucket.len() > DEFAULT_VISIBLE_THREADS {
            total_h += 26.0;
        }
        total_h += 4.0;
    }
    let chats_expanded = filtering || app.agent.sidebar_chats_expanded;
    let chats_visible = if chats_expanded { chat_indices.len() } else { 0 };
    total_h += 8.0 + GROUP_ROW_H + chats_visible as f32 * COMPACT_ROW_H + 12.0;

    let max_scroll = (total_h - list_rect.h).max(0.0);
    app.agent.thread_list_max_scroll = max_scroll;
    app.agent.thread_list_scroll = app.agent.thread_list_scroll.clamp(0.0, max_scroll);
    let scroll = app.agent.thread_list_scroll;
    let right_gutter = if max_scroll > 1.0 { 8.0 } else { 0.0 };
    if scroll > 1.0 {
        frame.rect_clipped(
            Rect::new(area.x + 10.0, list_rect.y - 3.0, (area.w - 20.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            area,
        );
    }

    frame.within(list_rect, |frame| {
        let mut y = list_rect.y - scroll;

        // 4.2 「项目」分节头 + 右侧 `+` 添加新工作区按钮
        if y + 20.0 >= list_rect.y && y <= list_rect.bottom() {
            ui::draw_section_label(
                app,
                frame,
                Rect::new(list_rect.x + 14.0, y, (list_rect.w - 50.0).max(40.0), 20.0),
                "项目",
                list_rect,
            );
            let add_r = Rect::new(
                list_rect.right() - 28.0 - right_gutter,
                y,
                20.0,
                20.0,
            );
            let add_hov = hover == Some(AgentHit::SidebarAddWorkspace);
            draw_button(frame, p, add_r, list_rect, add_hov, false);
            icons::plus(
                frame,
                center(add_r),
                8.2,
                if add_hov { p.text } else { p.text_dim },
                add_r,
            );
            app.hits
                .agent
                .push(add_r.intersect(list_rect), AgentHit::SidebarAddWorkspace);
        }
        y += 22.0;

        // 4.3 逐工作区渲染可折叠项目目录、新建对话快捷入口与单行对话列表
        for (wi, ws) in workspaces.iter().enumerate() {
            let ws_key =
                crate::app::agent::workspaces::normalize_ws_key(&ws.path.to_string_lossy());
            let expanded = filtering || !app.agent.collapsed_workspaces.contains(&ws_key);
            let show_all = filtering
                || app.agent.expanded_all_workspaces.contains(&ws_key)
                || (wi == 0 && app.agent.sidebar_show_all_project);
            let bucket = &ws_buckets[wi];
            let visible = if expanded {
                if show_all {
                    bucket.len()
                } else {
                    bucket.len().min(DEFAULT_VISIBLE_THREADS)
                }
            } else {
                0
            };
            let has_more = !filtering && expanded && bucket.len() > DEFAULT_VISIBLE_THREADS;

            let folder_r = Rect::new(
                list_rect.x + 8.0,
                y,
                (list_rect.w - 16.0 - right_gutter).max(20.0),
                GROUP_ROW_H - 2.0,
            );
            let toggle_hit = if wi == 0 {
                AgentHit::SidebarProjectToggle
            } else {
                AgentHit::SidebarWorkspaceToggle(wi)
            };
            let new_ws_hit = AgentHit::SidebarWorkspaceNewThread(wi);
            if folder_r.bottom() >= list_rect.y && folder_r.y <= list_rect.bottom() {
                let f_hov = hover == Some(toggle_hit) || hover == Some(new_ws_hit);
                if f_hov {
                    frame.rect_clipped(folder_r, RADIUS_ROW + 2.0, p.hover, list_rect);
                }
                let fcy = folder_r.y + folder_r.h / 2.0;
                agent_icons::folder_outline(
                    frame,
                    (folder_r.x + 12.0, fcy),
                    if ws.active { p.accent } else { p.text_muted },
                    folder_r,
                );
                let mut right_edge = folder_r.right() - 18.0;
                if f_hov {
                    let plus_r = Rect::new(right_edge - 18.0, fcy - 9.0, 18.0, 18.0);
                    draw_button(frame, p, plus_r, folder_r, hover == Some(new_ws_hit), false);
                    icons::plus(frame, center(plus_r), 7.5, p.text_muted, plus_r);
                    app.hits
                        .agent
                        .push(plus_r.intersect(list_rect), new_ws_hit);
                    right_edge = plus_r.x - 4.0;
                }
                let name_txt = truncate_end(
                    frame,
                    &ws.name,
                    app.fonts.ui,
                    (right_edge - (folder_r.x + 24.0)).max(20.0),
                );
                ui_text(
                    frame,
                    app,
                    folder_r.x + 24.0,
                    folder_r,
                    &name_txt,
                    if ws.active { p.text } else { p.text_muted },
                    folder_r,
                );
                icons::chevron(
                    frame,
                    (folder_r.right() - 10.0, fcy),
                    4.8,
                    if expanded {
                        Direction::Down
                    } else {
                        Direction::Right
                    },
                    p.text_dim,
                    folder_r,
                );
                let toggle_area = Rect::new(
                    folder_r.x,
                    folder_r.y,
                    (folder_r.w - if f_hov { 36.0 } else { 0.0 }).max(20.0),
                    folder_r.h,
                );
                app.hits
                    .agent
                    .push(toggle_area.intersect(list_rect), toggle_hit);
            }
            y += GROUP_ROW_H;

            for &idx in bucket.iter().take(visible) {
                let row = &rows[idx];
                draw_compact_thread_row(
                    app,
                    frame,
                    idx,
                    row,
                    Rect::new(
                        list_rect.x + 18.0,
                        y,
                        (list_rect.w - 26.0 - right_gutter).max(20.0),
                        COMPACT_ROW_H - 2.0,
                    ),
                    list_rect,
                    surface,
                    hover,
                );
                y += COMPACT_ROW_H;
            }

            if has_more {
                let more_hit = if wi == 0 {
                    AgentHit::SidebarShowMore
                } else {
                    AgentHit::SidebarWorkspaceShowMore(wi)
                };
                let more_r = Rect::new(
                    list_rect.x + 18.0,
                    y,
                    (list_rect.w - 26.0 - right_gutter).max(20.0),
                    24.0,
                );
                if more_r.bottom() >= list_rect.y && more_r.y <= list_rect.bottom() {
                    let m_hov = hover == Some(more_hit);
                    if m_hov {
                        frame.rect_clipped(more_r, RADIUS_ROW, p.hover, list_rect);
                    }
                    let lbl = if show_all {
                        "收起部分对话".to_owned()
                    } else {
                        format!("展开更多（还有 {} 条）", bucket.len() - DEFAULT_VISIBLE_THREADS)
                    };
                    ui_text_small(
                        frame,
                        app,
                        more_r.x + 10.0,
                        more_r,
                        &lbl,
                        if m_hov { p.text_muted } else { p.text_dim },
                        more_r,
                    );
                    app.hits
                        .agent
                        .push(more_r.intersect(list_rect), more_hit);
                }
                y += 26.0;
            }
            y += 4.0;
        }

        // 4.4 底部「其他对话 ›」可折叠分组
        y += 8.0;
        let chats_r = Rect::new(
            list_rect.x + 8.0,
            y,
            (list_rect.w - 16.0 - right_gutter).max(20.0),
            GROUP_ROW_H - 2.0,
        );
        if chats_r.bottom() >= list_rect.y && chats_r.y <= list_rect.bottom() {
            let c_hov = hover == Some(AgentHit::SidebarChatsToggle);
            if c_hov {
                frame.rect_clipped(chats_r, RADIUS_ROW + 2.0, p.hover, list_rect);
            }
            let ccy = chats_r.y + chats_r.h / 2.0;
            let lbl = if chat_indices.is_empty() {
                "其他对话".to_owned()
            } else {
                format!("其他对话 · {}", chat_indices.len())
            };
            let lw = frame.measure(Font::ui(app.fonts.ui_small), &lbl);
            let col = if c_hov { p.text_muted } else { p.text_dim };
            ui_text_small(frame, app, chats_r.x + 8.0, chats_r, &lbl, col, chats_r);
            icons::chevron(
                frame,
                (chats_r.x + 8.0 + lw + 9.0, ccy + 0.5),
                4.8,
                if chats_expanded {
                    Direction::Down
                } else {
                    Direction::Right
                },
                col,
                chats_r,
            );
            app.hits
                .agent
                .push(chats_r.intersect(list_rect), AgentHit::SidebarChatsToggle);
        }
        y += GROUP_ROW_H;

        for &idx in chat_indices.iter().take(chats_visible) {
            let row = &rows[idx];
            draw_compact_thread_row(
                app,
                frame,
                idx,
                row,
                Rect::new(
                    list_rect.x + 16.0,
                    y,
                    (list_rect.w - 24.0 - right_gutter).max(20.0),
                    COMPACT_ROW_H - 2.0,
                ),
                list_rect,
                surface,
                hover,
            );
            y += COMPACT_ROW_H;
        }

        // 4.5 可点击与拖拽的原生圆角滚动条
        if max_scroll > 1.0 && list_rect.h > 28.0 {
            let track = Rect::new(
                list_rect.right() - SCROLLBAR_THUMB - 2.0,
                list_rect.y + 4.0,
                SCROLLBAR_THUMB,
                (list_rect.h - 8.0).max(0.0),
            );
            app.hits.agent.sidebar_scrollbar_track = track;
            if let Some(thumb) = scrollbar_thumb(track, scroll, total_h) {
                let active = app.agent_sidebar_dragging()
                    || app.pointer.hover
                        == Hover::Scrollbar(crate::layout::Scrollbar::AgentSidebar);
                let col = if active { p.scrollbar_active } else { p.scrollbar };
                frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, col, list_rect);
                app.hits.agent.sidebar_scrollbar_thumb = thumb;
            }
        }
    });
}

/// 绘制单行紧凑对话条目（左置极简状态图标 + 单行标题 + 悬停关闭与改动计数）。
#[allow(clippy::too_many_arguments)]
fn draw_compact_thread_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    idx: usize,
    row: &ThreadListRow,
    item: Rect,
    clip: Rect,
    surface: cpui_render::Color,
    hover: Option<AgentHit>,
) {
    if item.bottom() < clip.y || item.y > clip.bottom() {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let select_hit = if row.status == ThreadStatusKind::Inactive {
        AgentHit::RecentResume(idx)
    } else {
        AgentHit::ThreadSelect(idx)
    };
    let hovered = hover == Some(select_hit) || hover == Some(AgentHit::ThreadClose(idx));
    if row.is_active {
        frame.rect_clipped(item, RADIUS_ROW + 2.0, ui::neutral_selected(p, surface), clip);
    } else if hovered {
        frame.rect_clipped(item, RADIUS_ROW + 2.0, p.hover, clip);
    }

    let cy = item.y + item.h / 2.0;
    let lead = (item.x + 11.0, cy);
    match row.status {
        ThreadStatusKind::Running => agent_icons::status_dot(frame, lead, 2.5, p.accent, item),
        ThreadStatusKind::WaitingInput => agent_icons::status_dot(frame, lead, 2.5, p.warning, item),
        ThreadStatusKind::ActiveIdle => {
            icons::sparkle(frame, lead, if row.is_active { p.text } else { p.text_dim }, item);
        }
        ThreadStatusKind::Inactive => icons::sparkle(frame, lead, p.text_dim.alpha(0.75), item),
    }

    let mut right_edge = item.right() - 6.0;
    if row.status != ThreadStatusKind::Inactive && (hovered || row.is_active) {
        let close_r = Rect::new(right_edge - 17.0, cy - 8.5, 17.0, 17.0);
        draw_button(
            frame,
            p,
            close_r,
            item,
            hover == Some(AgentHit::ThreadClose(idx)),
            false,
        );
        icons::close(frame, center(close_r), 5.4, p.text_dim, item);
        app.hits
            .agent
            .push(close_r.intersect(clip), AgentHit::ThreadClose(idx));
        right_edge = close_r.x - 3.0;
    }
    if row.changed_count > 0 {
        let badge = format!("+{}", row.changed_count);
        let bw = frame.measure(Font::ui(app.fonts.ui_small), &badge) + 10.0;
        if right_edge - bw > item.x + 64.0 {
            ui::draw_pill_badge(
                app,
                frame,
                right_edge - bw,
                cy,
                &badge,
                ui::tinted_surface(surface, p.git_added, 0.14),
                None,
                p.git_added,
                item,
            );
            right_edge = right_edge - bw - 4.0;
        }
    }
    if !row.backend.is_empty() {
        let b_label = winc_agent::backend_display_badge(&row.backend);
        let bw = frame.measure(Font::ui(app.fonts.ui_small), &b_label) + 10.0;
        if right_edge - bw > item.x + 76.0 {
            let (bg, fg) = backend_badge_colors(p, surface, &row.backend);
            ui::draw_pill_badge(app, frame, right_edge - bw, cy, &b_label, bg, None, fg, item);
            right_edge = right_edge - bw - 4.0;
        }
    }

    let tx = item.x + 22.0;
    let max_tw = (right_edge - tx).max(12.0);
    let title = truncate_end(frame, &row.title, app.fonts.ui_small, max_tw);
    if row.status == ThreadStatusKind::Running {
        ui::draw_shimmer_text(app, frame, tx, item, &title, p.text_dim, p.text, item);
    } else {
        let col = if row.unread_activity {
            p.accent
        } else if row.is_active || hovered {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, tx, item, &title, col, item);
    }
    app.hits.agent.push(item.intersect(clip), select_hit);
}

/// 绘制侧栏搜索框下方的紧凑多后端筛选条（全部 / 内置 / AGY / Codex / Claude），返回下方起始纵坐标。
fn draw_backend_filter_strip(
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

/// 按后端规范标识返回克制的微徽标底色与文字色。
fn backend_badge_colors(
    p: &crate::theme::Palette,
    surface: cpui_render::Color,
    backend: &str,
) -> (cpui_render::Color, cpui_render::Color) {
    match backend {
        "agy" => (ui::tinted_surface(surface, p.accent, 0.11), p.accent),
        "codex" => (ui::tinted_surface(surface, p.git_added, 0.12), p.git_added),
        "claude" => (ui::tinted_surface(surface, p.warning, 0.13), p.warning),
        _ => (p.group_bg, p.text_dim),
    }
}

/// 比较两个工作区目录路径是否指向同一目录（忽略尾斜杠差异）。
fn paths_match(a: &str, b: &str) -> bool {
    a.trim_end_matches(['/', '\\']) == b.trim_end_matches(['/', '\\'])
}
