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
use crate::theme::{BAR_HEIGHT, BUTTON_SMALL, RADIUS_ROW};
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

    // 1. 避让左侧悬停侧栏开关与右侧系统窗口控制按钮
    let mut left_x = bar.x + 12.0;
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
    let btn_y = (cy - BUTTON_SMALL / 2.0).round();
    let step = BUTTON_SMALL + 4.0;
    let mut cursor_right = right_edge;

    // 2. 右侧核心窗口控制按钮：关闭 / 宽屏双栏切换 / 停靠方向切换 / 恢复欢迎页
    let close_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if close_rect.x > left_x + 48.0 {
        draw_button(
            frame,
            p,
            close_rect,
            bar,
            hover == Some(AgentHit::HeaderClose),
            false,
        );
        icons::close(frame, center(close_rect), 8.2, p.text_muted, bar);
        app.hits.agent.push(close_rect, AgentHit::HeaderClose);
        cursor_right = close_rect.x - 4.0;
    }

    let max_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if max_rect.x > left_x + 76.0 {
        let hovered = hover == Some(AgentHit::HeaderMaximize);
        if app.agent.maximized {
            let fill = if hovered {
                p.hover
            } else {
                ui::neutral_selected(p, p.editor_bg)
            };
            frame.rect_clipped(max_rect, RADIUS_ROW, fill, bar);
        } else {
            draw_button(frame, p, max_rect, bar, hovered, false);
        }
        let icon_color = if app.agent.maximized || hovered {
            p.text
        } else {
            p.text_muted
        };
        if app.agent.maximized {
            icons::shrink(frame, center(max_rect), icon_color, bar);
        } else {
            icons::expand(frame, center(max_rect), icon_color, bar);
        }
        app.hits.agent.push(max_rect, AgentHit::HeaderMaximize);
        cursor_right = max_rect.x - 4.0;
    }

    // 2.1 停靠方向切换按钮（左侧停靠 / 右侧停靠）；若空欢迎页已隐藏则同时展示恢复欢迎页入口
    if !app.agent.maximized {
        let dock_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
        if dock_rect.x > left_x + 104.0 {
            let hovered = hover == Some(AgentHit::HeaderDockSide);
            if app.agent.dock_left {
                let fill = if hovered {
                    p.hover
                } else {
                    ui::neutral_selected(p, p.editor_bg)
                };
                frame.rect_clipped(dock_rect, RADIUS_ROW, fill, bar);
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

    if app.agent_hiding_welcome() {
        let show_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
        if show_rect.x > left_x + 104.0 {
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

    // 3. 剩余空间允许时展示高阶工作流入口（分支树 Tree、提示词审查与供应商接入；Goal 仅保留在右上角悬浮 HUD）
    if cursor_right - left_x >= 240.0 {
        cursor_right -= 4.0;
        let sep = Rect::new(cursor_right, bar.y + 11.0, 1.0, h - 22.0);
        frame.rect(sep, ui::soft_divider(p));
        cursor_right -= 8.0;

        let wide_tools = [
            AgentHit::HeaderTree,
            AgentHit::HeaderInspector,
            AgentHit::HeaderConnect,
        ];
        for hit in wide_tools {
            if cursor_right - step < left_x + 110.0 {
                break;
            }
            let r = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
            let hovered = hover == Some(hit);
            draw_button(frame, p, r, bar, hovered, false);
            let color = if hovered { p.text } else { p.text_dim };
            match hit {
                AgentHit::HeaderInspector => {
                    agent_icons::inspector_eye(frame, center(r), color, bar);
                }
                AgentHit::HeaderTree => agent_icons::branch_tree(frame, center(r), color, bar),
                AgentHit::HeaderConnect => agent_icons::plug_connect(frame, center(r), color, bar),
                _ => {}
            }
            app.hits.agent.push(r, hit);
            cursor_right -= step;
        }
        cursor_right -= 4.0;
    }

    // 4. 左侧区：多并行会话时呈 Agent 原生多标签条，单会话时呈静谧标题切换器
    let avail_w = cursor_right - left_x;
    let tabs = app.agent_open_tabs();
    let session_open = matches!(
        app.agent.modal.as_ref(),
        Some(AgentModal::Picker(pk)) if pk.kind == AgentPickerKind::Session
    );

    if tabs.len() > 1 && avail_w >= 136.0 {
        draw_multi_tabs(app, frame, bar, left_x, cursor_right, cy, btn_y, &tabs, hover, session_open);
    } else if avail_w >= 44.0 {
        draw_single_title_switcher(app, frame, bar, left_x, avail_w, cy, btn_y, hover, session_open);
    }

    let line = Rect::new(panel.x, bar.bottom() - 1.0, panel.w, 1.0);
    frame.rect(line, ui::soft_divider(p));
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
        let badge_label = if show_backend_badges {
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
        let r = Rect::new(cx, btn_y, tab_w, BUTTON_SMALL);
        let tab_hit = AgentHit::AgentTab(idx);
        let close_hit = AgentHit::AgentTabClose(idx);
        let hovered = hover == Some(tab_hit) || hover == Some(close_hit);

        let tab_surface = if tab.is_active {
            ui::neutral_selected(p, p.editor_bg)
        } else if hovered {
            p.hover
        } else {
            p.editor_bg
        };
        if tab.is_active {
            ui::draw_bordered_card(
                frame,
                r,
                RADIUS_ROW + 1.0,
                ui::soft_divider(p),
                tab_surface,
                bar,
            );
        } else if hovered {
            frame.rect_clipped(r, RADIUS_ROW + 1.0, tab_surface, bar);
        }

        // 先压入整枚标签命中区，再压入内嵌关闭按钮命中区，确保 `AgentHits::hit_at` 逆序优先命中关闭键
        app.hits.agent.push(r, tab_hit);

        let show_close = (tab.is_active || hovered) && r.w >= 42.0;
        let text_right = if show_close {
            let cr = Rect::new(r.right() - 19.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0);
            let close_hov = hover == Some(close_hit);
            if close_hov {
                frame.rect_clipped(cr, 4.0, p.hover, r);
            }
            icons::close(
                frame,
                center(cr),
                5.4,
                if close_hov { p.text } else { p.text_dim },
                r,
            );
            app.hits.agent.push(cr, close_hit);
            cr.x - 2.0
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
                ui::draw_shimmer_text(app, frame, tx, r, &lbl, p.text_dim, p.text, r);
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

/// 绘制单会话模式下的静谧标题切换器。
#[allow(clippy::too_many_arguments)]
fn draw_single_title_switcher(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    left_x: f32,
    avail_w: f32,
    cy: f32,
    btn_y: f32,
    hover: Option<AgentHit>,
    session_open: bool,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let title_raw = app
        .agent
        .transcript
        .title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("新对话");
    let waiting = app.agent.permission.is_some() || app.agent.elicitation.is_some();
    let active_backend = app.active_agent_backend_id();
    let show_single_badge = active_backend != "builtin";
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
    let lead = 22.0;
    let measured = frame.measure(Font::ui(app.fonts.ui), title_raw) + lead + badge_extra + 22.0;
    let show_new_btn = avail_w >= 88.0;
    let safe_avail = if show_new_btn {
        (avail_w - BUTTON_SMALL - 4.0).max(44.0)
    } else {
        avail_w.max(0.0)
    };
    let min_w = 56.0_f32.min(safe_avail);
    let pill_w = measured.clamp(min_w, safe_avail);
    let pill = Rect::new(left_x - 4.0, btn_y, pill_w, BUTTON_SMALL);

    let pill_surface = if session_open {
        ui::neutral_selected(p, p.editor_bg)
    } else if hover == Some(AgentHit::HeaderThreadSwitcher) {
        p.hover
    } else {
        p.editor_bg
    };
    if session_open || hover == Some(AgentHit::HeaderThreadSwitcher) {
        frame.rect_clipped(pill, RADIUS_ROW, pill_surface, bar);
    }

    let lead_pos = (pill.x + 11.0, cy);
    if waiting {
        agent_icons::status_dot(frame, lead_pos, 2.8, p.warning, pill);
    } else if app.agent.busy {
        agent_icons::status_dot(frame, lead_pos, 2.8, p.accent, pill);
    } else {
        icons::sparkle(frame, lead_pos, p.text_dim, pill);
    }

    let mut text_x = pill.x + lead;
    if show_single_badge && text_x + badge_w + 32.0 <= pill.right() - 18.0 {
        let bh = 15.0;
        let br = Rect::new(text_x, (cy - bh / 2.0).round(), badge_w, bh);
        let (bg, fg) = ui::backend_badge_colors(p, pill_surface, &active_backend);
        frame.rect_clipped(br, 4.0, bg, pill);
        ui_text_small(frame, app, br.x + 4.5, br, &badge_label, fg, pill);
        text_x = br.right() + 6.0;
    }
    let max_title_w = (pill.right() - 18.0 - text_x).max(0.0);
    if max_title_w >= 8.0 {
        let title = ellipsize(frame, title_raw, app.fonts.ui, max_title_w);
        if app.agent.busy {
            ui::draw_shimmer_text(app, frame, text_x, pill, &title, p.text_dim, p.text, pill);
        } else {
            ui_text(frame, app, text_x, pill, &title, p.text, pill);
        }
    }
    icons::chevron(
        frame,
        (pill.right() - 9.0, cy + 0.5),
        5.5,
        Direction::Down,
        p.text_dim,
        pill,
    );
    app.hits.agent.push(pill, AgentHit::HeaderThreadSwitcher);

    if show_new_btn {
        let new_x = pill.right() + 4.0;
        if new_x + BUTTON_SMALL <= left_x + avail_w {
            draw_header_new_thread_btn(app, frame, bar, new_x, btn_y, hover);
        }
    }
}
