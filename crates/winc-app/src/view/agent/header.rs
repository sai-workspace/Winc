//! 【Winc Agent】【多标签顶栏】同时支持单会话静谧标题切换器与多并行 Agent 标签页条：
//! - 仅有一个活跃会话时呈极简标题切换器（点击在正下方弹出历史会话浮层）；
//! - 开启多个并行 Agent 会话时自动呈现原生圆角多标签条（支持一键切换、运行流光/等待红点与单独关闭 `×`）；
//! - 严格避让左上角收起侧栏按钮与右上角系统窗口控制键，窄停靠滑入零越界。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::sessions::ThreadStatusKind;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use winc_theme::{BAR_HEIGHT, BUTTON_SMALL, RADIUS_ROW, TAB_GAP, TAB_HEIGHT, TAB_INSET};
use crate::view::workspace::top_bar::{draw_tab_close, draw_tab_fill, tab_close};
use crate::view::{center, draw_button, ellipsize, truncate_end, ui_text, ui_text_small};

/// Agent 面板顶栏高度（逻辑像素，对齐 Winc 标准顶栏 `BAR_HEIGHT`）。
pub(super) const AGENT_HEADER_H: f32 = BAR_HEIGHT;

/// 绘制 Agent 面板顶栏（含多标签页条与右侧工具按钮）并返回底部纵坐标。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel`: 主工作区矩形
///
/// 返回:
/// - 顶栏底部纵坐标
pub(super) fn draw_header(app: &mut App, frame: &mut Frame<'_>, panel: Rect) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let h = AGENT_HEADER_H;
    let bar = Rect::new(panel.x, panel.y, panel.w, h);
    let hover = match app.pointer.hover {
        Hover::Agent(hit) => Some(hit),
        _ => None,
    };

    // 1. 避让左侧悬停侧栏开关与右侧系统窗口控制按钮（左内边距对齐编辑区 `TAB_INSET`）
    let mut left_x = bar.x + TAB_INSET;
    if app.layout.sidebar_button.w > 0.0
        && app.layout.sidebar_button.y < bar.bottom()
        && app.layout.sidebar_button.right() > bar.x
    {
        left_x = left_x.max(app.layout.sidebar_button.right() + 6.0);
    }

    let mut right_edge = bar.right() - 12.0;
    if app.layout.controls.w > 0.0
        && app.layout.controls.y < bar.bottom()
        && app.layout.controls.x < bar.right()
        && app.layout.controls.right() > bar.x
    {
        right_edge = right_edge.min(app.layout.controls.x - 8.0);
    }

    let cy = bar.y + h / 2.0;
    let tab_y = (bar.y + (h - TAB_HEIGHT) / 2.0).round();
    let btn_y = (cy - BUTTON_SMALL / 2.0).round();
    let step = BUTTON_SMALL + 4.0;
    let mut cursor_right = super::workspace::draw_switch(app, frame, bar, left_x, right_edge);
    let workspace = app.agent_workspace_mode();

    // 2. 右侧工具按钮包括停靠方向切换、恢复欢迎页、分支树和用量统计
    //    关闭按钮已按左侧编辑区标签规范迁入左侧标签胶囊内，移除放大按钮（单独存在时自动铺满）
    if !workspace && !app.agent_fullscreen() {
        let dock_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
        if dock_rect.x > left_x + 76.0 {
            let hovered = hover == Some(AgentHit::HeaderDockSide);
            if app.agent.dock_left {
                frame.rect_clipped(
                    dock_rect,
                    RADIUS_ROW,
                    ui::neutral_selected(p, p.editor_bg),
                    bar,
                );
                if hovered {
                    frame.rect_clipped(dock_rect, RADIUS_ROW, p.hover, bar);
                }
            } else {
                draw_button(frame, p, dock_rect, bar, hovered, false);
            }
            let icon_color = if app.agent.dock_left || hovered {
                p.text
            } else {
                p.text_muted
            };
            agent_icons::dock_side(frame, center(dock_rect), app.agent.dock_left, icon_color, bar);
            app.hits.agent.push(dock_rect, AgentHit::HeaderDockSide);
            cursor_right = dock_rect.x - 4.0;
        }
    }

    if !workspace && app.agent_hiding_welcome() {
        let show_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
        if show_rect.x > left_x + 76.0 {
            let hovered = hover == Some(AgentHit::HeaderShowWelcome);
            draw_button(frame, p, show_rect, bar, hovered, false);
            agent_icons::editor_pane(
                frame,
                center(show_rect),
                if hovered { p.text } else { p.text_muted },
                bar,
            );
            app.hits.agent.push(show_rect, AgentHit::HeaderShowWelcome);
            cursor_right = show_rect.x - 4.0;
        }
    }

    // 3. 分支树入口仅在内置内核下展示；Personal Bots 管理入口已迁移至侧栏 Bots 分区
    if !workspace && app.active_agent_is_builtin() && cursor_right - left_x >= 196.0 {
        let has_right_tool = cursor_right < right_edge;
        if has_right_tool {
            cursor_right -= 4.0;
            let sep = Rect::new(cursor_right, bar.y + 11.0, 1.0, h - 22.0);
            frame.rect(sep, ui::soft_divider(p));
            cursor_right -= 8.0;
        }

        if cursor_right - step >= left_x + 96.0 {
            let r = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
            let hovered = hover == Some(AgentHit::HeaderTree);
            draw_button(frame, p, r, bar, hovered, false);
            let color = if hovered { p.text } else { p.text_dim };
            agent_icons::branch_tree(frame, center(r), color, bar);
            app.hits.agent.push(r, AgentHit::HeaderTree);
            cursor_right -= step;
        }
        cursor_right -= 4.0;
    }

    // 4. 【Winc Agent】【用量统计】为会话标题保留最小宽度，停靠与工作区共用一个入口
    if cursor_right - step >= left_x + 146.0 {
        let r = Rect::new(
            cursor_right - BUTTON_SMALL,
            btn_y,
            BUTTON_SMALL,
            BUTTON_SMALL,
        );
        let hovered = hover == Some(AgentHit::HeaderUsage);
        draw_button(frame, p, r, bar, hovered, false);
        agent_icons::usage_chart(
            frame,
            center(r),
            if hovered { p.text } else { p.text_dim },
            bar,
        );
        app.hits.agent.push(r, AgentHit::HeaderUsage);
        cursor_right -= step;
    }

    // 5. 左侧区仅在并行会话时构建多标签列表，单会话直接绘制胶囊标题切换器
    let avail_w = cursor_right - left_x;
    let session_open = matches!(
        app.agent.modal.as_ref(),
        Some(AgentModal::Picker(pk)) if pk.kind == AgentPickerKind::Session
    );

    let tabs = if (!app.agent.parallel_sessions.is_empty() || !app.agent.child_tabs.is_empty())
        && avail_w >= 136.0
    {
        app.agent_open_tabs()
    } else {
        Vec::new()
    };

    if tabs.len() > 1 && avail_w >= 136.0 {
        draw_multi_tabs(
            app,
            frame,
            bar,
            left_x,
            cursor_right,
            cy,
            tab_y,
            btn_y,
            &tabs,
            hover,
            session_open,
        );
    } else if avail_w >= 44.0 {
        draw_single_title_switcher(
            app,
            frame,
            bar,
            left_x,
            avail_w,
            cy,
            tab_y,
            btn_y,
            hover,
            session_open,
        );
    }

    // 仅在对话内容已向上滚离顶部时绘制顶栏下细线，空态与页首状态与左侧编辑区无边线顶栏保持对称
    if workspace || (!app.agent.transcript.entries.is_empty() && app.agent.timeline_scroll > 1.0) {
        let line = Rect::new(panel.x, bar.bottom() - 1.0, panel.w, 1.0);
        frame.rect(line, ui::soft_divider(p));
    }
    bar.bottom()
}

/// 绘制多并行会话 Agent 原生标签条（含状态指示、标签关闭 `×` 与历史下拉按钮）。
#[allow(clippy::too_many_arguments)]
fn draw_multi_tabs(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    left_x: f32,
    right_limit: f32,
    cy: f32,
    tab_y: f32,
    btn_y: f32,
    tabs: &[crate::app::agent::sessions::ThreadListRow],
    hover: Option<AgentHit>,
    session_open: bool,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let font = Font::ui(app.fonts.ui_small);

    // 1. 右侧固定保留会话切换下拉键与新建对话按钮，左侧剩余宽度作为标签横向滚动视口
    let drop_w = 22.0;
    let new_gap = 2.0;
    let new_x = (right_limit - BUTTON_SMALL).max(left_x);
    let drop_x = (new_x - new_gap - drop_w).max(left_x);
    let strip_right = (drop_x - 4.0).max(left_x);
    let avail_strip = (strip_right - left_x).max(0.0);
    let strip = Rect::new(left_x, tab_y, avail_strip, TAB_HEIGHT);
    app.hits.agent.agent_tab_strip = strip;

    let min_tab_w = if tabs.len() >= 3 { 54.0_f32 } else { 64.0_f32 };
    let show_backend_badges = tabs.iter().any(|t| t.backend != "builtin")
        || tabs
            .first()
            .is_some_and(|first| tabs.iter().any(|t| t.backend != first.backend));
    let max_tab_w = if show_backend_badges { 196.0_f32 } else { 156.0_f32 };

    // 2. 计算每个标签的宽度与累计偏移，内容超出视口时通过横向滚动浏览
    let mut widths = Vec::with_capacity(tabs.len());
    let mut offsets = Vec::with_capacity(tabs.len());
    let mut total_w = 0.0_f32;
    for tab in tabs {
        let badge_label = if show_backend_badges && !tab.is_child() {
            winc_agent::backend_display_badge(&tab.backend)
        } else {
            String::new()
        };
        let badge_extra = if show_backend_badges && !badge_label.is_empty() {
            frame.measure(font, &badge_label) + 14.0
        } else {
            0.0
        };
        let live = matches!(tab.status, ThreadStatusKind::WaitingInput | ThreadStatusKind::Running);
        let leading = if live { 16.0 } else if tab.is_child() { 21.0 } else { 9.0 };
        let desired = frame.measure(font, &tab.title) + leading + 23.0 + badge_extra;
        let width = desired.clamp(min_tab_w, max_tab_w);
        offsets.push(total_w);
        widths.push(width);
        total_w += width + TAB_GAP;
    }
    let content_w = (total_w - TAB_GAP).max(0.0);
    let max_scroll = (content_w - avail_strip).max(0.0);
    app.agent.agent_tabs_max_scroll = max_scroll;

    // 3. 激活标签切换或视口宽度变化时自动滚入可见区域；用户滚轮滚动后保持当前位置
    let active_idx = tabs.iter().position(|t| t.is_active).unwrap_or(0);
    let reveal_sig = (
        app.agent.active_tab_key.clone(),
        avail_strip.round(),
        content_w.round(),
    );
    if app.agent.agent_tabs_reveal.as_ref() != Some(&reveal_sig) {
        if let (Some(&start), Some(&width)) = (offsets.get(active_idx), widths.get(active_idx)) {
            let end = start + width;
            if start < app.agent.agent_tabs_scroll {
                app.agent.agent_tabs_scroll = start;
            } else if end > app.agent.agent_tabs_scroll + avail_strip {
                app.agent.agent_tabs_scroll = end - avail_strip;
            }
        }
        app.agent.agent_tabs_reveal = Some(reveal_sig);
    }
    app.agent.agent_tabs_scroll = app.agent.agent_tabs_scroll.clamp(0.0, max_scroll);
    let scroll = (app.agent.agent_tabs_scroll * frame.scale()).round() / frame.scale();

    // 4. 仅绘制视口内的标签，命中区域裁剪到可视范围避免遮挡右侧按钮
    for idx in 0..tabs.len() {
        let tab = &tabs[idx];
        let r = Rect::new(
            left_x - scroll + offsets[idx],
            tab_y,
            widths[idx],
            TAB_HEIGHT,
        );
        let visible = r.intersect(strip);
        if visible.w <= 0.5 {
            continue;
        }
        let badge_label = if show_backend_badges && !tab.is_child() {
            winc_agent::backend_display_badge(&tab.backend)
        } else {
            String::new()
        };
        let live = matches!(tab.status, ThreadStatusKind::WaitingInput | ThreadStatusKind::Running);
        let leading = if live { 16.0 } else if tab.is_child() { 21.0 } else { 9.0 };
        let tab_hit = AgentHit::AgentTab(idx);
        let close_hit = AgentHit::AgentTabClose(idx);
        let hovered = hover == Some(tab_hit) || hover == Some(close_hit);
        let tab_surface = if tab.is_active {
            p.tab_fill
        } else if hovered {
            p.hover
        } else {
            p.editor_bg
        };
        // 相邻未选中标签之间绘制柔和竖线，视觉样式与左侧编辑区标签栏保持统一
        if idx > 0 && !tab.is_active && !hovered {
            let prev = &tabs[idx - 1];
            let prev_hov = hover == Some(AgentHit::AgentTab(idx - 1))
                || hover == Some(AgentHit::AgentTabClose(idx - 1));
            if !prev.is_active && !prev_hov {
                let div = Rect::new(
                    r.x - TAB_GAP / 2.0 - 0.5,
                    tab_y + (TAB_HEIGHT - 14.0) / 2.0,
                    1.0,
                    14.0,
                );
                frame.rect_clipped(div, 0.0, p.tab_divider, strip);
            }
        }
        draw_tab_fill(frame, p, r, tab.is_active, hovered, strip);

        // 先压入整枚标签命中区，再压入内嵌关闭按钮命中区，确保 AgentHits::hit_at 逆序优先命中关闭键
        app.hits.agent.push(visible, tab_hit);

        let show_close = (tab.is_active || hovered) && r.w >= 44.0;
        let text_right = if show_close {
            let cr = tab_close(r);
            draw_tab_close(frame, p, cr, hover == Some(close_hit), strip);
            let close_visible = cr.intersect(strip);
            if close_visible.w > 0.5 {
                app.hits.agent.push(close_visible, close_hit);
            }
            cr.x - 4.0
        } else {
            r.right() - 6.0
        };

        let badge_w = if show_backend_badges && !badge_label.is_empty() {
            (frame.measure(font, &badge_label) + 9.0).max(24.0)
        } else {
            0.0
        };
        // 1. 【Winc Agent】【会话标签】状态点和子代理标识共用一个位置，普通会话从文字开始
        if live {
            let ink = if tab.status == ThreadStatusKind::WaitingInput { p.warning } else { p.accent };
            agent_icons::status_dot(frame, (r.x + 8.0, cy), 2.5, ink, strip);
        } else if tab.is_child() {
            agent_icons::subagent_nodes(frame, (r.x + 10.0, cy), p.text_muted, strip);
        }
        let badge_x = r.x + leading;
        let tx = if badge_w > 0.0 && badge_x + badge_w + 12.0 <= text_right {
            let bh = 15.0;
            let br = Rect::new(badge_x, (cy - bh / 2.0).round(), badge_w, bh);
            let (bg, fg) = ui::backend_badge_colors(p, tab_surface, &tab.backend);
            frame.rect_clipped(br, 4.0, bg, strip);
            ui_text_small(frame, app, br.x + 4.5, br, &badge_label, fg, strip);
            br.right() + 5.0
        } else {
            badge_x
        };
        if text_right > tx + 6.0 {
            let max_tw = (text_right - tx).max(6.0);
            let lbl = truncate_end(frame, &tab.title, app.fonts.ui_small, max_tw);
            if tab.status == ThreadStatusKind::Running {
                let base = if tab.is_active {
                    p.text_muted
                } else {
                    p.text_dim
                };
                ui::draw_shimmer_text(app, frame, tx, r, &lbl, base, p.text, strip);
            } else {
                ui_text_small(
                    frame,
                    app,
                    tx,
                    r,
                    &lbl,
                    if tab.is_active { p.text } else { p.text_muted },
                    strip,
                );
            }
        }
    }

    // 5. 右侧固定绘制会话切换下拉按钮与新建对话 + 按钮
    let drop_r = Rect::new(drop_x, btn_y, drop_w, BUTTON_SMALL);
    if drop_r.right() <= right_limit {
        if session_open {
            frame.rect_clipped(drop_r, RADIUS_ROW, ui::neutral_selected(p, p.editor_bg), bar);
        } else {
            draw_button(
                frame,
                p,
                drop_r,
                bar,
                hover == Some(AgentHit::HeaderThreadSwitcher),
                false,
            );
        }
        icons::chevron(frame, center(drop_r), 5.2, Direction::Down, p.text_dim, bar);
        app.hits.agent.push(drop_r, AgentHit::HeaderThreadSwitcher);
    }

    if new_x + BUTTON_SMALL <= right_limit {
        draw_header_new_thread_btn(app, frame, bar, new_x, btn_y, hover);
    }
}

/// 在顶栏左侧标签条 / 标题切换器末尾绘制新建对话 `+` 按钮。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `bar`: 顶栏裁剪矩形
/// - `x`: 按钮左边缘横坐标
/// - `btn_y`: 按钮顶边缘纵坐标
/// - `hover`: 当前悬停的 Agent 控件
fn draw_header_new_thread_btn(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    x: f32,
    btn_y: f32,
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let new_rect = Rect::new(x, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    let hovered = hover == Some(AgentHit::HeaderNewThread);
    draw_button(frame, p, new_rect, bar, hovered, false);
    icons::plus(
        frame,
        center(new_rect),
        9.5,
        if hovered { p.text } else { p.text_muted },
        bar,
    );
    app.hits.agent.push(new_rect, AgentHit::HeaderNewThread);
}

/// 绘制单会话模式下的胶囊标签（参考左侧编辑区标签：含状态图标、会话标题、下拉箭头与内嵌关闭按钮 `×`）。
#[allow(clippy::too_many_arguments)]
fn draw_single_title_switcher(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    left_x: f32,
    avail_w: f32,
    cy: f32,
    tab_y: f32,
    btn_y: f32,
    hover: Option<AgentHit>,
    session_open: bool,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let child = app.agent.child_view.as_ref().and_then(|_| {
        app.agent_open_tabs()
            .into_iter()
            .enumerate()
            .find(|(_, t)| t.is_child() && t.is_active)
    });
    let close_hit = child
        .as_ref()
        .map_or(AgentHit::HeaderClose, |(idx, _)| AgentHit::AgentTabClose(*idx));
    let title_raw = app
        .agent
        .transcript
        .title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("新对话");
    let title_raw = app.agent.active_bot.as_ref().map_or(title_raw, |(_, name)| name.as_str());
    let title_raw = child.as_ref().map_or(title_raw, |(_, tab)| tab.title.as_str());
    let waiting = app.agent.permission.is_some() || app.agent.elicitation.is_some();
    let active_backend = app.active_agent_backend_id();
    let show_single_badge = active_backend != "builtin" && child.is_none() && app.agent.active_bot.is_none();
    let badge_label = if show_single_badge {
        winc_agent::backend_display_badge(&active_backend)
    } else {
        String::new()
    };
    let badge_w = if show_single_badge {
        (frame.measure(Font::ui(app.fonts.ui_small), &badge_label) + 9.0).max(24.0)
    } else {
        0.0
    };
    let badge_extra = if show_single_badge { badge_w + 6.0 } else { 0.0 };
    let bot = app.agent.active_bot.as_ref().filter(|_| child.is_none());
    let lead = if bot.is_some() {
        26.0
    } else if waiting || app.agent.busy {
        17.0
    } else if child.is_some() {
        22.0
    } else {
        9.0
    };
    let show_new_btn = avail_w >= 88.0;
    let safe_avail = if show_new_btn {
        (avail_w - BUTTON_SMALL - TAB_GAP).max(44.0)
    } else {
        avail_w.max(0.0)
    };
    let show_close = safe_avail >= 56.0;
    let trailing_chrome = if show_close { 44.0 } else { 20.0 };
    let measured = frame.measure(Font::ui(app.fonts.ui), title_raw) + lead + badge_extra + trailing_chrome;
    let min_w = (if show_close { 68.0_f32 } else { 44.0_f32 }).min(safe_avail);
    let pill_w = measured.clamp(min_w, safe_avail);
    let pill = Rect::new(left_x, tab_y, pill_w, TAB_HEIGHT);

    // 1. 复刻左侧编辑区激活标签胶囊底色（下拉展开或鼠标悬停时叠加轻微加深反馈）
    let switcher_hov = hover == Some(AgentHit::HeaderThreadSwitcher);
    let pill_surface = if session_open {
        ui::neutral_selected(p, p.editor_bg)
    } else {
        p.tab_fill
    };
    if session_open {
        frame.rect_clipped(pill, winc_theme::RADIUS_TAB, pill_surface, bar);
    } else {
        draw_tab_fill(frame, p, pill, true, switcher_hov, bar);
    }
    if switcher_hov {
        frame.rect_clipped(pill, winc_theme::RADIUS_TAB, p.hover, bar);
    }

    // 2. 【Winc Agent】【单会话】保留 Bot 身份与运行提醒，空闲时让出标题空间
    if let Some((id, name)) = bot {
        super::bot_overview::avatar(app, frame, Rect::new(pill.x + 4.0, cy - 9.0, 18.0, 18.0), id, name);
    } else if waiting || app.agent.busy {
        let ink = if waiting { p.warning } else { p.accent };
        agent_icons::status_dot(frame, (pill.x + 9.0, cy), 2.6, ink, pill);
    } else if child.is_some() {
        agent_icons::subagent_nodes(frame, (pill.x + 11.0, cy), p.text_muted, pill);
    }

    // 3. 右侧内嵌关闭按钮 `×`（对齐左侧编辑区 `tab_close` / `draw_tab_close`）与历史切换下拉箭头 `∨`
    let chev_color = if session_open || switcher_hov {
        p.text_muted
    } else {
        p.text_dim
    };
    let (title_right, close_rect) = if show_close {
        let cr = tab_close(pill);
        icons::chevron(
            frame,
            (cr.x - 8.0, cy + 0.5),
            5.2,
            Direction::Down,
            chev_color,
            pill,
        );
        draw_tab_close(frame, p, cr, hover == Some(close_hit), pill);
        (cr.x - 16.0, Some(cr))
    } else {
        icons::chevron(
            frame,
            (pill.right() - 9.0, cy + 0.5),
            5.2,
            Direction::Down,
            chev_color,
            pill,
        );
        (pill.right() - 18.0, None)
    };

    // 4. 可选外部后端徽标与对话标题
    let mut text_x = pill.x + lead;
    if show_single_badge && text_x + badge_w + 24.0 <= title_right {
        let bh = 15.0;
        let br = Rect::new(text_x, (cy - bh / 2.0).round(), badge_w, bh);
        let (bg, fg) = ui::backend_badge_colors(p, pill_surface, &active_backend);
        frame.rect_clipped(br, 4.0, bg, pill);
        ui_text_small(frame, app, br.x + 4.5, br, &badge_label, fg, pill);
        text_x = br.right() + 6.0;
    }
    let max_title_w = (title_right - text_x).max(0.0);
    if max_title_w >= 8.0 {
        let title = ellipsize(frame, title_raw, app.fonts.ui, max_title_w);
        if app.agent.busy {
            // 激活胶囊底色（尤其深色 `tab_fill`）上以 `p.text_muted` 为基色，避免忙碌标题发灰难读
            ui::draw_shimmer_text(app, frame, text_x, pill, &title, p.text_muted, p.text, pill);
        } else {
            ui_text(frame, app, text_x, pill, &title, p.text, pill);
        }
    }

    // 5. 先压入整枚胶囊切换器命中区，再压入内嵌关闭键命中区，确保逆序命中优先响应关闭
    app.hits.agent.push(pill, AgentHit::HeaderThreadSwitcher);
    if let Some(cr) = close_rect {
        app.hits.agent.push(cr, close_hit);
    }

    if show_new_btn {
        let new_x = pill.right() + TAB_GAP;
        if new_x + BUTTON_SMALL <= left_x + avail_w {
            draw_header_new_thread_btn(app, frame, bar, new_x, btn_y, hover);
        }
    }
}
