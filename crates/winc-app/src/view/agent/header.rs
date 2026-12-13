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
use crate::theme::{BAR_HEIGHT, BUTTON_SMALL, RADIUS_ROW, TAB_GAP, TAB_HEIGHT, TAB_INSET};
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

    // 2. 右侧工具按钮：仅保留停靠方向切换（并排态）、恢复欢迎页（空编辑区全宽态）与分支树入口；
    //    关闭按钮已按左侧编辑区标签规范迁入左侧标签胶囊内，移除放大按钮（单独存在时自动铺满）
    if !app.agent_fullscreen() {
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

    // 3. 剩余空间允许时展示分支树高阶入口（API 接入与系统提示词已迁入「设置 -> AI」；Goal 保留在右上角悬浮 HUD）
    if !workspace && cursor_right - left_x >= 196.0 {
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
        // Personal Bots / Needs You 顶栏轻量入口（若当前已绑定 Bot，展示紧凑 Bot 身份胶囊；有待办时显示计数）
        let pending = app.agent.personal_inbox_pending;
        let active_bot_name = app
            .agent
            .active_bot
            .as_ref()
            .map(|(_, name)| name.clone());
        let personal_label = match (active_bot_name.as_deref(), pending) {
            (Some(name), p_cnt) if p_cnt > 0 => Some(format!("Bot:{name} · {p_cnt}")),
            (Some(name), _) => Some(format!("Bot:{name}")),
            (None, p_cnt) if p_cnt > 0 => Some(format!("{p_cnt}")),
            (None, _) => None,
        };
        let personal_w = match personal_label.as_deref() {
            Some(lbl) => (frame.measure(Font::ui(app.fonts.ui_small), lbl) + 26.0)
                .clamp(52.0, 148.0)
                .round(),
            None => BUTTON_SMALL,
        };
        if cursor_right - personal_w >= left_x + 96.0 {
            let r = Rect::new(cursor_right - personal_w, btn_y, personal_w, BUTTON_SMALL);
            let hovered = hover == Some(AgentHit::HeaderPersonalHub);
            draw_button(frame, p, r, bar, hovered, false);
            let icon_col = if pending > 0 {
                p.warning
            } else if active_bot_name.is_some() {
                p.accent
            } else if hovered {
                p.text
            } else {
                p.text_dim
            };
            if let Some(lbl) = personal_label {
                icons::sparkle(frame, (r.x + 10.0, r.y + r.h / 2.0), icon_col, bar);
                let text_col = if pending > 0 { p.warning } else { p.accent };
                let clipped = truncate_end(frame, &lbl, app.fonts.ui_small, (r.w - 24.0).max(12.0));
                ui_text_small(frame, app, r.x + 20.0, r, &clipped, text_col, bar);
            } else {
                icons::sparkle(frame, center(r), icon_col, bar);
            }
            app.hits.agent.push(r, AgentHit::HeaderPersonalHub);
            cursor_right -= personal_w + 4.0;
        }
        cursor_right -= 4.0;
    }

    // 4. 左侧区：仅存在并行会话时构建多标签列表，单会话快路径零堆分配直绘胶囊标题切换器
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

    // 预留标签末尾的历史会话切换下拉键（v）与新建对话按钮（+），支持最多 6 枚跨内核并行标签
    let drop_w = 22.0;
    let new_gap = 2.0;
    let min_tab_w = if tabs.len() >= 3 { 54.0_f32 } else { 64.0_f32 };
    let show_backend_badges = tabs.iter().any(|t| t.backend != "builtin")
        || tabs
            .first()
            .is_some_and(|first| tabs.iter().any(|t| t.backend != first.backend));
    let tabs_right =
        (right_limit - drop_w - new_gap - BUTTON_SMALL - 4.0).max(left_x + min_tab_w);
    let avail_strip = (tabs_right - left_x).max(min_tab_w);
    let fit_cap = (((avail_strip + 4.0) / (min_tab_w + 4.0)).floor() as usize).clamp(1, 6);
    let visible_n = tabs.len().min(fit_cap);
    // 若当前激活标签超出首批可视槽位，滑动可视窗口确保激活标签始终呈现在顶栏中
    let active_idx = tabs.iter().position(|t| t.is_active).unwrap_or(0);
    let start_idx = if active_idx >= visible_n {
        active_idx + 1 - visible_n
    } else {
        0
    };
    let end_idx = (start_idx + visible_n).min(tabs.len());
    let max_tab_w = (avail_strip / visible_n as f32 - 4.0)
        .clamp(min_tab_w, if show_backend_badges { 196.0 } else { 156.0 });
    let mut cx = left_x;

    for (slot_pos, idx) in (start_idx..end_idx).enumerate() {
        let tab = &tabs[idx];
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
        let desired = frame.measure(font, &tab.title) + 42.0 + badge_extra;
        let tw = desired.clamp(min_tab_w, max_tab_w);
        if cx + min_tab_w > tabs_right && slot_pos > 0 {
            break;
        }
        let rem = (tabs_right - cx).max(0.0);
        let tab_w = tw.min(rem);
        if tab_w < 36.0 {
            break;
        }
        let r = Rect::new(cx, tab_y, tab_w, TAB_HEIGHT);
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
        if slot_pos > 0 && !tab.is_active && !hovered {
            let prev = &tabs[idx - 1];
            let prev_hov = hover == Some(AgentHit::AgentTab(idx - 1))
                || hover == Some(AgentHit::AgentTabClose(idx - 1));
            if !prev.is_active && !prev_hov {
                let div = Rect::new(cx - TAB_GAP / 2.0 - 0.5, tab_y + (TAB_HEIGHT - 14.0) / 2.0, 1.0, 14.0);
                frame.rect_clipped(div, 0.0, p.tab_divider, bar);
            }
        }
        draw_tab_fill(frame, p, r, tab.is_active, hovered, bar);

        // 先压入整枚标签命中区，再压入内嵌关闭按钮命中区，确保 `AgentHits::hit_at` 逆序优先命中关闭键
        app.hits.agent.push(r, tab_hit);

        let show_close = (tab.is_active || hovered) && r.w >= 44.0;
        let text_right = if show_close {
            let cr = tab_close(r);
            draw_tab_close(frame, p, cr, hover == Some(close_hit), r);
            app.hits.agent.push(cr, close_hit);
            cr.x - 4.0
        } else {
            r.right() - 6.0
        };

        let badge_w = if show_backend_badges && !badge_label.is_empty() {
            (frame.measure(font, &badge_label) + 9.0).max(24.0)
        } else {
            0.0
        };
        let has_live_dot = matches!(
            tab.status,
            ThreadStatusKind::WaitingInput | ThreadStatusKind::Running
        );
        let badge_x = if has_live_dot { r.x + 15.0 } else { r.x + 6.0 };
        let will_draw_badge = badge_w > 0.0 && badge_x + badge_w + 8.0 <= text_right;

        let tx = if will_draw_badge {
            if has_live_dot {
                let dot_col = if tab.status == ThreadStatusKind::WaitingInput {
                    p.warning
                } else {
                    p.accent
                };
                agent_icons::status_dot(frame, (r.x + 8.5, cy), 2.4, dot_col, r);
            }
            let bh = 15.0;
            let br = Rect::new(badge_x, (cy - bh / 2.0).round(), badge_w, bh);
            let (bg, fg) = ui::backend_badge_colors(p, tab_surface, &tab.backend);
            frame.rect_clipped(br, 4.0, bg, r);
            ui_text_small(frame, app, br.x + 4.5, br, &badge_label, fg, r);
            br.right() + 5.0
        } else {
            let lead = (r.x + 10.0, cy);
            match tab.status {
                ThreadStatusKind::WaitingInput => {
                    agent_icons::status_dot(frame, lead, 2.5, p.warning, r);
                }
                ThreadStatusKind::Running => {
                    agent_icons::status_dot(frame, lead, 2.5, p.accent, r);
                }
                _ => {
                    icons::sparkle(
                        frame,
                        lead,
                        if tab.is_active { p.text } else { p.text_dim },
                        r,
                    );
                }
            }
            r.x + 19.0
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
                ui::draw_shimmer_text(app, frame, tx, r, &lbl, base, p.text, r);
            } else {
                ui_text_small(
                    frame,
                    app,
                    tx,
                    r,
                    &lbl,
                    if tab.is_active { p.text } else { p.text_muted },
                    r,
                );
            }
        }
        cx += r.w + 4.0;
    }

    // 紧随标签条末尾的会话切换下拉按钮与新建对话 `+` 按钮
    let drop_r = Rect::new(cx, btn_y, drop_w, BUTTON_SMALL);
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
        cx = drop_r.right() + new_gap;
    }

    if cx + BUTTON_SMALL <= right_limit {
        draw_header_new_thread_btn(app, frame, bar, cx, btn_y, hover);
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
    let lead = 24.0;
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
        frame.rect_clipped(pill, crate::theme::RADIUS_TAB, pill_surface, bar);
    } else {
        draw_tab_fill(frame, p, pill, true, switcher_hov, bar);
    }
    if switcher_hov {
        frame.rect_clipped(pill, crate::theme::RADIUS_TAB, p.hover, bar);
    }

    // 2. 左侧前置图标（运行/等待状态圆点或星芒图标）
    let lead_pos = (pill.x + 13.0, cy);
    if let Some((id, name)) = app.agent.active_bot.as_ref().filter(|_| child.is_none()) {
        super::bot_overview::avatar(app,frame,Rect::new(lead_pos.0-9.0,cy-9.0,18.0,18.0),id,name);
    } else if waiting {
        agent_icons::status_dot(frame, lead_pos, 2.8, p.warning, pill);
    } else if app.agent.busy {
        agent_icons::status_dot(frame, lead_pos, 2.8, p.accent, pill);
    } else {
        icons::sparkle(
            frame,
            lead_pos,
            if session_open || switcher_hov {
                p.text_muted
            } else {
                p.text_dim
            },
            pill,
        );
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
