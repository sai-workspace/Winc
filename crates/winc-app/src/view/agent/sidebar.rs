//! 【Winc Agent】【会话侧栏】组合检索、常驻 Bot 和对话列表，统一项目分组与滚动范围。

mod filters;
mod groups;
mod relative_time;
mod row;
mod source_icon;
mod title;

use std::collections::{HashMap, HashSet};

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::{ThreadListRow, ThreadStatusKind};
use crate::app::agent::sidebar_selection::sidebar_row_selection_key;
use crate::app::agent::workspaces::{AgentWorkspaceItem, normalize_ws_key};
use crate::app::{App, Hover};
use crate::view::draw_empty_state;
use cpui_render::{Color, Frame, Rect};
use winc_i18n::t;
use winc_layout::scrollbar_thumb;
use winc_theme::SCROLLBAR_THUMB;

use groups::{HEADER_H, MORE_H, SECTION_H};
use row::{COMPACT_ROW_H, draw_thread_row};

const DEFAULT_VISIBLE_THREADS: usize = 5;
const GROUP_GAP: f32 = 6.0;

/// 项目保留工作区原始编号，其他对话没有对应的工作区。
struct Group {
    project: Option<(usize, AgentWorkspaceItem)>,
    indices: Vec<usize>,
    expanded: bool,
    show_all: bool,
}

impl Group {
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

    /// 【Winc Agent】【展开更多】按筛选状态 filtering 判断项目是否需要显示条数切换按钮。
    fn has_more(&self, filtering: bool) -> bool {
        self.project.is_some()
            && !filtering
            && self.expanded
            && self.indices.len() > DEFAULT_VISIBLE_THREADS
    }

    /// 【Winc Agent】【分组高度】按会话步长 step 与筛选状态 filtering 返回整组占用高度，包含组间距。
    fn height(&self, step: f32, filtering: bool) -> f32 {
        let more = if self.has_more(filtering) {
            MORE_H
        } else {
            0.0
        };
        HEADER_H + self.visible().len() as f32 * step + more + GROUP_GAP
    }
}

/// 【Winc Agent】【对话分组】按 app 中的工作区归集 rows，跳过已经显示的 `bot_rows`，返回保留原始行号的可见分组。
fn group_rows(app: &App, rows: &[ThreadListRow], bot_rows: &[usize]) -> Vec<Group> {
    let filtering = app.sidebar_filtering();
    let collapsed = if filtering {
        &app.agent.filtered_collapsed_workspaces
    } else {
        &app.agent.collapsed_workspaces
    };
    // 1. 【Winc Agent】【项目索引】先记录工作区编号，再筛掉空组，保证项目操作和右键菜单使用原编号
    let workspaces = app.agent_workspace_items();
    let active = workspaces.iter().position(|w| w.active).unwrap_or(0);
    let mut by_path = HashMap::with_capacity(workspaces.len());
    let mut groups = Vec::with_capacity(workspaces.len() + 1);
    for (index, ws) in workspaces.into_iter().enumerate() {
        let key = normalize_ws_key(&ws.path.to_string_lossy());
        groups.push(Group {
            project: Some((index, ws)),
            indices: Vec::new(),
            expanded: !collapsed.contains(&key),
            show_all: filtering || app.agent.expanded_all_workspaces.contains(&key),
        });
        if !key.is_empty() {
            by_path.entry(key).or_insert(index);
        }
    }
    // 2. 【Winc Agent】【会话归属】没有匹配目录的活动标签归入当前项目，历史记录归入其他对话
    let mut others = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if bot_rows.contains(&index) {
            continue;
        }
        let key = normalize_ws_key(&row.cwd);
        let fallback =
            (row.status != ThreadStatusKind::Inactive && !groups.is_empty()).then_some(active);
        if let Some(project) = by_path.get(&key).copied().or(fallback) {
            groups[project].indices.push(index);
        } else {
            others.push(index);
        }
    }
    if filtering {
        groups.retain(|group| !group.indices.is_empty());
    }
    if !others.is_empty() {
        groups.push(Group {
            project: None,
            indices: others,
            expanded: if filtering {
                !app.agent.filtered_chats_collapsed
            } else {
                app.agent.sidebar_chats_expanded
            },
            show_all: true,
        });
    }
    groups
}

/// 【Winc Agent】【编辑器侧栏】在 frame 中绘制 app 编辑器模式的对话视图，无返回值。
pub(in crate::view) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let s = app.layout.sidebar;
    let header = app.layout.sidebar_header;
    let area = Rect::new(s.x, header.y, s.w, (s.bottom() - header.y).max(0.0));
    draw_thread_rail(app, frame, area, true);
}

/// 【Winc Agent】【会话侧栏】将 app 左侧导航绘入 frame 的 area，`in_sidebar` 表示使用编辑器侧栏，无返回值。
pub(super) fn draw_thread_rail(app: &mut App, frame: &mut Frame<'_>, area: Rect, in_sidebar: bool) {
    if area.w <= 64.0 || area.h <= 32.0 {
        return;
    }
    let surface = if in_sidebar {
        app.palette.sidebar_bg
    } else {
        ui::sidebar_surface(&app.palette)
    };
    let hover = match app.pointer.hover {
        Hover::Agent(hit) => Some(hit),
        _ => None,
    };
    // 1. 【Winc Agent】【会话检索】搜索和来源分段固定在顶部，焦点变化不影响列表起点
    let top = super::navigation::draw_top(app, frame, area, in_sidebar, hover);
    let top = filters::draw(app, frame, area, top, surface, hover);
    let mut rows = app.agent_thread_rows();
    if !app.agent.sidebar_selected_sessions.is_empty() {
        let valid: HashSet<_> = rows.iter().filter_map(sidebar_row_selection_key).collect();
        app.agent
            .sidebar_selected_sessions
            .retain(|key| valid.contains(key));
    }
    // 2. 【Winc Agent】【会话多选】优先保留操作栏，避免小窗口内常驻 Bot 挤掉取消入口
    let top = super::sidebar_selection::draw_selection_bar(app, frame, area, top, surface, hover);
    let mut list_top =
        super::sidebar_bots::draw_sidebar_bots_section(app, frame, area, top, surface, hover);
    let mut bot_rows = Vec::new();
    if app.agent_workspace_mode() && app.agent.active_bot.is_some() {
        for (idx, row) in rows.iter_mut().enumerate() {
            let back = row.tab_key.as_ref() == Some(&app.agent.active_tab_key);
            if !back && !row.is_child() {
                continue;
            }
            if back {
                if app.agent.child_view.is_none() {
                    bot_rows.push(idx);
                    continue;
                }
                row.title = t!("agent-sidebar-back").to_owned();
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
    // 3. 【Winc Agent】【列表空态】清除过期滚动目标，使用与文件和搜索视图相同的空状态排版
    let list = Rect::new(
        area.x,
        list_top,
        area.w,
        (area.bottom() - list_top - 6.0).max(0.0),
    );
    app.hits.agent.thread_list_rect = list;
    let filtering = app.sidebar_filtering();
    if rows.is_empty() && (in_sidebar || filtering) {
        app.agent.thread_list_scroll_target = None;
        app.agent.thread_list_scroll = 0.0;
        app.agent.thread_list_max_scroll = 0.0;
        let (title, detail) = if filtering {
            (
                t!("agent-sidebar-no-matches"),
                t!("agent-sidebar-try-again"),
            )
        } else {
            (t!("agent-sidebar-empty"), t!("agent-sidebar-start"))
        };
        draw_empty_state(app, frame, (list, list), title, Some(detail));
        return;
    }
    let groups = group_rows(app, &rows, &bot_rows);
    draw_list(app, frame, list, &rows, &groups, surface, hover);
}

/// 【Winc Agent】【滚动列表】按 groups 中的原始行号将 rows 绘制到 frame 的 list，使用 surface 和 hover 更新 app 的热区，无返回值。
fn draw_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    rows: &[ThreadListRow],
    groups: &[Group],
    surface: Color,
    hover: Option<AgentHit>,
) {
    let filtering = app.sidebar_filtering();
    let step = row::height(app, list.w);
    let total = SECTION_H
        + groups
            .iter()
            .map(|group| group.height(step, filtering))
            .sum::<f32>()
        + 6.0;
    let max_scroll = (total - list.h).max(0.0);
    app.agent.thread_list_max_scroll = max_scroll;
    app.agent.thread_list_scroll = app.agent.thread_list_scroll.clamp(0.0, max_scroll);
    let scroll = app.agent.thread_list_scroll;
    let gutter = if max_scroll > 1.0 {
        SCROLLBAR_THUMB
    } else {
        0.0
    };
    if scroll > 1.0 {
        frame.rect(
            Rect::new(list.x + 10.0, list.y - 3.0, list.w - 20.0, 1.0),
            ui::soft_divider(&app.palette),
        );
    }
    frame.within(list, |frame| {
        let mut y = list.y - scroll;
        let line = |y, height| Rect::new(list.x + 8.0, y, list.w - 16.0 - gutter, height - 2.0);
        // 1. 【Winc Agent】【列表标题】筛选结果数包含收起分组内的会话，不计算单独显示的 Bot 行
        if y + SECTION_H > list.y {
            let count = filtering.then(|| groups.iter().map(|g| g.indices.len()).sum());
            groups::section(app, frame, line(y, SECTION_H), count, list, hover);
        }
        y += SECTION_H;
        // 2. 【Winc Agent】【列表绘制】跳过不可见的整组和行，标题与行内按钮只登记可见部分
        for group in groups {
            if y >= list.bottom() {
                break;
            }
            let next = y + group.height(step, filtering);
            if next <= list.y {
                y = next;
                continue;
            }
            if y + HEADER_H - 2.0 > list.y {
                groups::header(app, frame, group, line(y, HEADER_H), list, hover);
            }
            let first_y = y + HEADER_H;
            let first = ((list.y - first_y) / step).floor().max(0.0) as usize;
            for (i, &idx) in group.visible().iter().enumerate().skip(first) {
                let item = line(first_y + i as f32 * step, step);
                if item.y >= list.bottom() {
                    break;
                }
                draw_thread_row(app, frame, idx, &rows[idx], item, list, surface, hover);
            }
            if group.has_more(filtering) {
                let more = line(next - GROUP_GAP - MORE_H, MORE_H);
                if more.bottom() > list.y && more.y < list.bottom() {
                    groups::more(app, frame, group, more, list, hover);
                }
            }
            y = next;
        }
        // 3. 【Winc Agent】【滚动条】使用与列表排版一致的总高度，保留点击和拖动范围
        if max_scroll > 1.0 && list.h > 28.0 {
            let track = Rect::new(
                list.right() - SCROLLBAR_THUMB - 2.0,
                list.y + 4.0,
                SCROLLBAR_THUMB,
                list.h - 8.0,
            );
            app.hits.agent.sidebar_scrollbar_track = track;
            if let Some(thumb) = scrollbar_thumb(track, scroll, total) {
                let active = app.agent_sidebar_dragging()
                    || app.pointer.hover == Hover::Scrollbar(winc_layout::Scrollbar::AgentSidebar);
                let p = &*app.palette;
                let col = if active {
                    p.scrollbar_active
                } else {
                    p.scrollbar
                };
                frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, col, list);
                app.hits.agent.sidebar_scrollbar_thumb = thumb;
            }
        }
    });
}
