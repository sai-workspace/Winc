//! 【Winc Agent】【Synara 折叠项目对话树侧栏】参考 Synara 左侧栏层次结构：
//! - 顶部静谧「对话」标题、「新建对话」动作行与紧凑搜索框；
//! - 按项目分组展示会话，支持来源筛选、跨项目搜索与折叠展开；
//! - 支持平滑滚轮滚动、滚动态顶部分隔线与极细原生滚动条。

mod relative_time;
mod row;

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::ThreadStatusKind;
use crate::app::agent::sidebar_selection::sidebar_row_selection_key;
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::view::{
    center, draw_bar_field, draw_button, field_box, truncate_end, ui_text, ui_text_small,
};
use winc_layout::scrollbar_thumb;
use winc_theme::{RADIUS_ROW, SCROLLBAR_THUMB};

use row::{COMPACT_ROW_H, draw_thread_row};

/// 折叠分组标题行高度（逻辑像素）。
const GROUP_ROW_H: f32 = 28.0;
/// 当前项目默认折叠展示的对话条数上限。
const DEFAULT_VISIBLE_THREADS: usize = 5;

/// 项目分组的可见行和展示状态，滚动范围和逐行绘制使用同一份数据。
struct ProjectGroup {
    indices: Vec<usize>,
    expanded: bool,
    show_all: bool,
}

impl ProjectGroup {
    /// 【Winc Agent】【可见会话】返回本组展开后实际展示的行号，保留筛选列表中的原始顺序。
    fn visible(&self) -> &[usize] {
        if !self.expanded {
            &[]
        } else if self.show_all {
            &self.indices
        } else {
            &self.indices[..self.indices.len().min(DEFAULT_VISIBLE_THREADS)]
        }
    }

    /// 【Winc Agent】【展开更多】按筛选状态 filtering 判断是否显示条数切换按钮。
    fn has_more(&self, filtering: bool) -> bool {
        !filtering && self.expanded && self.indices.len() > DEFAULT_VISIBLE_THREADS
    }
}

/// 左侧栏 `SidebarView::Agent` 入口绘制。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let s = app.layout.sidebar;
    let header = app.layout.sidebar_header;
    let area = Rect::new(s.x, header.y, s.w, (s.bottom() - header.y).max(0.0));
    draw_thread_rail(app, frame, area, true);
}

/// 在给定矩形 `area` 中绘制 Synara 风格折叠项目对话树侧栏。
pub(super) fn draw_thread_rail(app: &mut App, frame: &mut Frame<'_>, area: Rect, in_sidebar: bool) {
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

    let workspace = app.agent_workspace_mode();
    let filter_top = super::navigation::draw_top(app, frame, area, in_sidebar, hover);
    // 2. 精炼圆角搜索框
    let filter_box = Rect::new(area.x + 10.0, filter_top, (area.w - 20.0).max(20.0), 27.0);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::SidebarFilter);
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
    app.hits
        .agent
        .push(filter_box, AgentHit::SidebarFilterInput);
    if show_clear {
        let clr = Rect::new(filter_box.right() - 22.0, filter_box.y + 3.5, 20.0, 20.0);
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

    // 2.5 【Winc Agent】【来源筛选】两种模式均常驻筛选入口，搜索焦点变化不影响列表位置
    let list_top = super::navigation::draw_backend_filter_strip(
        app,
        frame,
        Rect::new(filter_box.x, filter_box.bottom() + 7.0, filter_box.w, 21.0),
        surface,
        hover,
    );

    let mut rows = app.agent_thread_rows();
    // 【Winc Agent】【会话多选】仅在已有选中项时核对过滤结果，移除当前不可选的历史记录
    if !app.agent.sidebar_selected_sessions.is_empty() {
        let valid: std::collections::HashSet<_> =
            rows.iter().filter_map(sidebar_row_selection_key).collect();
        app.agent
            .sidebar_selected_sessions
            .retain(|key| valid.contains(key));
    }
    let back = if workspace && app.agent.active_bot.is_some() {
        rows.iter()
            .position(|r| r.tab_key.as_ref() == Some(&app.agent.active_tab_key))
    } else {
        None
    };
    // 2.6 常驻 Personal Bots 独立分区（有 Bot 配置时展示于项目树上方，单击直达常驻会话）
    let mut list_top =
        super::sidebar_bots::draw_sidebar_bots_section(app, frame, area, list_top, surface, hover);
    if !app.agent.sidebar_selected_sessions.is_empty() {
        list_top = super::sidebar_selection::draw_selection_bar(
            app, frame, area, list_top, surface, hover,
        );
    }

    // 【Winc Agent】【子任务】主聊天与当前 Bot 的子任务跟随 Bot 分区，保留原有行索引
    let mut bot_rows = Vec::new();
    if workspace && app.agent.active_bot.is_some() {
        for (idx, row) in rows.iter_mut().enumerate() {
            if Some(idx) != back && !row.is_child() {
                continue;
            }
            if Some(idx) == back {
                if app.agent.child_view.is_none() {
                    bot_rows.push(idx);
                    continue;
                }
                row.title = "返回主聊天".to_owned();
            }
            if list_top + COMPACT_ROW_H > area.bottom() - 72.0 {
                continue;
            }
            let item = Rect::new(area.x + 16.0, list_top, area.w - 24.0, COMPACT_ROW_H);
            draw_thread_row(app, frame, idx, row, item, area, surface, hover);
            bot_rows.push(idx);
            list_top += COMPACT_ROW_H;
        }
    }

    // 3. 划分「当前项目 (Projects)」与「其他对话 (Chats)」两组，构建可折叠目录树
    let list_rect = Rect::new(
        area.x,
        list_top,
        area.w,
        (area.bottom() - list_top - 6.0).max(0.0),
    );
    app.hits.agent.thread_list_rect = list_rect;

    let filtering = app.sidebar_filtering();
    if rows.is_empty() && (!workspace || filtering) {
        app.agent.thread_list_scroll_target = None;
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
            if filtering {
                "试试其他关键词或来源"
            } else {
                "点击上方新建对话开始"
            },
            p.text_dim,
            list_rect,
        );
        return;
    }

    let workspaces = app.agent_workspace_items();
    let ws_keys: Vec<String> = workspaces
        .iter()
        .map(|w| crate::app::agent::workspaces::normalize_ws_key(&w.path.to_string_lossy()))
        .collect();
    let mut ws_index: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::with_capacity(ws_keys.len());
    for (wi, key) in ws_keys.iter().enumerate() {
        if !key.is_empty() {
            ws_index.entry(key.as_str()).or_insert(wi);
        }
    }
    let collapsed = if filtering {
        &app.agent.filtered_collapsed_workspaces
    } else {
        &app.agent.collapsed_workspaces
    };
    let mut groups: Vec<_> = ws_keys
        .iter()
        .map(|key| ProjectGroup {
            indices: Vec::new(),
            expanded: !collapsed.contains(key),
            show_all: filtering || app.agent.expanded_all_workspaces.contains(key),
        })
        .collect();
    let mut chat_indices = Vec::new();
    let active_ws_idx = workspaces.iter().position(|w| w.active).unwrap_or(0);

    for (idx, row) in rows.iter().enumerate() {
        if bot_rows.contains(&idx) {
            continue;
        }
        let matched = if row.cwd.trim().is_empty() && row.status != ThreadStatusKind::Inactive {
            (!workspaces.is_empty()).then_some(active_ws_idx)
        } else {
            let row_key = crate::app::agent::workspaces::normalize_ws_key(&row.cwd);
            (!row_key.is_empty())
                .then(|| ws_index.get(row_key.as_str()).copied())
                .flatten()
                .or_else(|| {
                    (row.status != ThreadStatusKind::Inactive && !workspaces.is_empty())
                        .then_some(active_ws_idx)
                })
        };
        if let Some(wi) = matched {
            groups[wi].indices.push(idx);
        } else {
            chat_indices.push(idx);
        }
    }

    // 4.1 【Winc Agent】【列表高度】当前筛选结果与普通列表分别记录折叠状态
    let thread_h = row::height(app, list_rect.w);
    let mut total_h = 22.0;
    for group in &groups {
        total_h += GROUP_ROW_H + group.visible().len() as f32 * thread_h + 4.0;
        if group.has_more(filtering) {
            total_h += 26.0;
        }
    }
    let chats_expanded = if filtering {
        !app.agent.filtered_chats_collapsed
    } else {
        app.agent.sidebar_chats_expanded
    };
    let chats_visible = if chats_expanded {
        chat_indices.len()
    } else {
        0
    };
    if !chat_indices.is_empty() {
        total_h += 8.0 + GROUP_ROW_H + chats_visible as f32 * thread_h;
    }
    total_h += 12.0;

    let max_scroll = (total_h - list_rect.h).max(0.0);
    app.agent.thread_list_max_scroll = max_scroll;
    app.agent.thread_list_scroll = app.agent.thread_list_scroll.clamp(0.0, max_scroll);
    let scroll = app.agent.thread_list_scroll;
    let right_gutter = if max_scroll > 1.0 { 8.0 } else { 0.0 };
    if scroll > 1.0 {
        frame.rect_clipped(
            Rect::new(
                area.x + 10.0,
                list_rect.y - 3.0,
                (area.w - 20.0).max(0.0),
                1.0,
            ),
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
            let add_r = Rect::new(list_rect.right() - 28.0 - right_gutter, y, 20.0, 20.0);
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

        // 4.3 逐工作区渲染可折叠项目目录、新建对话快捷入口与对话列表
        for (wi, (ws, group)) in workspaces.iter().zip(&groups).enumerate() {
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
                // 1. 先压入整行折叠命中区（含右侧折叠箭头），再压入内嵌新建按钮，避免箭头区域产生悬停死区
                app.hits
                    .agent
                    .push(folder_r.intersect(list_rect), toggle_hit);
                let fcy = folder_r.y + folder_r.h / 2.0;
                agent_icons::folder_outline(
                    frame,
                    (folder_r.x + 12.0, fcy),
                    if ws.active { p.accent } else { p.text_muted },
                    folder_r,
                );
                let mut right_edge = folder_r.right() - 18.0;
                if f_hov {
                    let plus_hov = hover == Some(new_ws_hit);
                    let plus_r = Rect::new(right_edge - 18.0, fcy - 9.0, 18.0, 18.0);
                    draw_button(frame, p, plus_r, folder_r, plus_hov, false);
                    icons::plus(
                        frame,
                        center(plus_r),
                        7.5,
                        if plus_hov { p.text } else { p.text_muted },
                        plus_r,
                    );
                    app.hits.agent.push(plus_r.intersect(list_rect), new_ws_hit);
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
                    if group.expanded {
                        Direction::Down
                    } else {
                        Direction::Right
                    },
                    if f_hov { p.text_muted } else { p.text_dim },
                    folder_r,
                );
            }
            y += GROUP_ROW_H;

            for &idx in group.visible() {
                let row = &rows[idx];
                draw_thread_row(
                    app,
                    frame,
                    idx,
                    row,
                    Rect::new(
                        list_rect.x + 18.0,
                        y,
                        (list_rect.w - 26.0 - right_gutter).max(20.0),
                        thread_h - 2.0,
                    ),
                    list_rect,
                    surface,
                    hover,
                );
                y += thread_h;
            }

            if group.has_more(filtering) {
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
                    let lbl = if group.show_all {
                        "收起部分对话".to_owned()
                    } else {
                        format!(
                            "展开更多（还有 {} 条）",
                            group.indices.len() - DEFAULT_VISIBLE_THREADS
                        )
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
                    app.hits.agent.push(more_r.intersect(list_rect), more_hit);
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
        if !chat_indices.is_empty()
            && chats_r.bottom() >= list_rect.y
            && chats_r.y <= list_rect.bottom()
        {
            let c_hov = hover == Some(AgentHit::SidebarChatsToggle);
            if c_hov {
                frame.rect_clipped(chats_r, RADIUS_ROW + 2.0, p.hover, list_rect);
            }
            let ccy = chats_r.y + chats_r.h / 2.0;
            let lbl = format!("其他对话 · {}", chat_indices.len());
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
            draw_thread_row(
                app,
                frame,
                idx,
                row,
                Rect::new(
                    list_rect.x + 16.0,
                    y,
                    (list_rect.w - 24.0 - right_gutter).max(20.0),
                    thread_h - 2.0,
                ),
                list_rect,
                surface,
                hover,
            );
            y += thread_h;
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
                    || app.pointer.hover == Hover::Scrollbar(winc_layout::Scrollbar::AgentSidebar);
                let col = if active {
                    p.scrollbar_active
                } else {
                    p.scrollbar
                };
                frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, col, list_rect);
                app.hits.agent.sidebar_scrollbar_thumb = thumb;
            }
        }
    });
}
