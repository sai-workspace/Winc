//! 【Winc Agent】【工作区信息】在输入框下方显示当前主机、工作区、分支与运行指标（上下文、速率与转后台）。

use std::sync::LazyLock;

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::App;
use crate::app::agent::codemode_panel::composer_codemode_badge;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{center, truncate_end, ui_text_small};
use winc_agent::transcript::TokenSpeedState;

pub(super) const FOOTER_HEIGHT: f32 = 30.0;

/// 【Winc Agent】【主机名】从 app 的当前工作区解析远程目标，返回目标名或缓存的本机名。
fn workspace_host(app: &App) -> std::borrow::Cow<'static, str> {
    static LOCAL: LazyLock<String> = LazyLock::new(|| {
        let name = gethostname::gethostname().to_string_lossy().into_owned();
        if name.trim().is_empty() {
            "本机".into()
        } else {
            name
        }
    });
    if let Some(location) = winc_backend::locate(&app.agent_cwd_cow()) {
        return std::borrow::Cow::Owned(location.target.host().into_owned());
    }
    std::borrow::Cow::Borrowed(LOCAL.as_str())
}

/// 【Winc Agent】【工作区信息】根据 app 与悬停项 hover 在 frame 的 card 下方绘制信息栏并登记点击区域，无返回值。
pub(super) fn draw_workspace_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let bar = Rect::new(
        card.x + 8.0,
        card.bottom() + 1.0,
        card.w - 16.0,
        FOOTER_HEIGHT - 2.0,
    );
    let cy = bar.y + bar.h / 2.0;
    let font = Font::ui(app.fonts.ui_small);

    // 1. 右侧：转后台按钮、Token 速率（无背景）与上下文进度环
    let mut right_edge = bar.right();
    if app.can_background_agent_tools() {
        let label = "转后台";
        let width = frame.measure(font, label).ceil() + 16.0;
        if right_edge - width >= bar.x + 56.0 {
            let hit = AgentHit::ComposerBackground;
            let bg_r = Rect::new((right_edge - width).round(), bar.y + 3.0, width, bar.h - 6.0);
            let bg = if hover == Some(hit) {
                p.hover
            } else {
                ui::soft_surface(p)
            };
            frame.rect_clipped(bg_r, RADIUS_ROW, bg, bar);
            ui_text_small(frame, app, bg_r.x + 8.0, bg_r, label, p.text_muted, bg_r);
            app.hits.agent.push(bg_r, hit);
            right_edge = bg_r.x - 6.0;
        }
    }

    if let Some((label, color)) = app.agent.transcript.token_speed_state().map(|state| match state {
        TokenSpeedState::Current(speed) => (format!("≈{speed}"), p.accent),
        TokenSpeedState::Last(speed) => (speed, p.text_dim),
    }) {
        let speed_w = (frame.measure(font, &label) + 4.0).ceil();
        if right_edge - speed_w >= bar.x + 76.0 {
            let speed_r = Rect::new(
                (right_edge - speed_w).round(),
                bar.y + 3.0,
                speed_w,
                bar.h - 6.0,
            );
            ui_text_small(frame, app, speed_r.x + 2.0, speed_r, &label, color, bar);
            right_edge = speed_r.x - 6.0;
        }
    }

    if app.agent.transcript.context_window > 0 {
        let fraction = (app.agent.transcript.context_used as f32
            / app.agent.transcript.context_window as f32)
            .clamp(0.0, 1.0);
        let pct = (fraction * 100.0).round() as u32;
        let ink = match pct {
            95.. => p.error,
            85.. => p.warning,
            _ => p.text_muted,
        };
        let label = format!("{pct}%");
        let compact_w = 22.0;
        let full_w = (frame.measure(font, &label) + 24.0).ceil();
        let avail = right_edge - (bar.x + 56.0);
        let width = if avail >= full_w {
            full_w
        } else if avail >= compact_w {
            compact_w
        } else {
            0.0
        };
        if width > 0.0 {
            let meter_r = Rect::new((right_edge - width).round(), bar.y + 3.0, width, bar.h - 6.0);
            if hover == Some(AgentHit::ComposerContextMeter) {
                frame.rect_clipped(meter_r, RADIUS_ROW, p.hover, bar);
            }
            let ring_x = if width == compact_w {
                center(meter_r).0
            } else {
                meter_r.x + 10.0
            };
            icons::progress_ring(
                frame,
                (ring_x, cy),
                fraction.max(0.04),
                ink,
                p.text_dim.alpha(0.32),
                meter_r,
            );
            if width == full_w {
                ui_text_small(frame, app, meter_r.x + 19.0, meter_r, &label, p.text_muted, meter_r);
            }
            app.hits.agent.push(meter_r, AgentHit::ComposerContextMeter);
            right_edge = meter_r.x - 6.0;
        }
    }

    // 1.5 右侧紧邻上下文进度环：内置内核启用 Code Mode 时展示极简可点击状态徽标（Direct 模式隐藏保持零噪点）
    if let Some(badge) = composer_codemode_badge(app.current_agent_code_mode()) {
        let cm_w = (frame.measure(font, badge) + 26.0).round();
        if right_edge - cm_w >= bar.x + 76.0 {
            let cm_r = Rect::new((right_edge - cm_w).round(), bar.y + 3.0, cm_w, bar.h - 6.0);
            let cm_open = matches!(app.agent.modal.as_ref(), Some(AgentModal::CodeMode(_)));
            let cm_hov = hover == Some(AgentHit::ComposerCodeMode);
            let bg = if cm_open {
                ui::tinted_surface(
                    ui::soft_surface(p),
                    p.accent,
                    if p.dark { 0.24 } else { 0.16 },
                )
            } else if cm_hov {
                ui::tinted_surface(
                    ui::soft_surface(p),
                    p.accent,
                    if p.dark { 0.20 } else { 0.14 },
                )
            } else {
                ui::tinted_surface(
                    ui::soft_surface(p),
                    p.accent,
                    if p.dark { 0.12 } else { 0.08 },
                )
            };
            let bd = ui::tinted_surface(
                ui::soft_surface(p),
                p.accent,
                if cm_hov || cm_open {
                    if p.dark { 0.48 } else { 0.38 }
                } else if p.dark {
                    0.34
                } else {
                    0.26
                },
            );
            ui::draw_bordered_card(frame, cm_r, RADIUS_ROW, bd, bg, bar);
            agent_icons::code_sandbox(frame, (cm_r.x + 9.5, cy), p.accent, cm_r);
            ui_text_small(frame, app, cm_r.x + 18.0, cm_r, badge, p.accent, cm_r);
            app.hits.agent.push(cm_r, AgentHit::ComposerCodeMode);
            right_edge = cm_r.x - 6.0;
        }
    }

    // 2. 【Winc Agent】【工作区信息】窄窗口优先保留工作区切换入口
    let mut cx = bar.x;
    if right_edge - cx >= 152.0 {
        let host = workspace_host(app);
        let name = truncate_end(
            frame,
            &host,
            app.fonts.ui_small,
            (right_edge - cx - 108.0).min(156.0),
        );
        let host_rect = Rect::new(cx, bar.y, frame.measure(font, &name) + 20.0, bar.h);
        icons::server(frame, (cx + 9.0, cy), p.text_dim, host_rect);
        ui_text_small(
            frame,
            app,
            cx + 20.0,
            host_rect,
            &name,
            p.text_muted,
            host_rect,
        );
        cx = host_rect.right() + 8.0;
    }

    if let Some(ws) = app.agent_active_workspace_name() {
        let avail = right_edge - cx;
        if avail >= 56.0 {
            let ws_open = matches!(
                app.agent.modal.as_ref(),
                Some(AgentModal::Picker(pk)) if pk.kind == AgentPickerKind::Workspace
            );
            let ws_hov = hover == Some(AgentHit::ComposerPickWorkspace);
            let shown = truncate_end(frame, &ws, app.fonts.ui_small, (avail - 23.0).min(168.0));
            let ws_w = (frame.measure(font, &shown) + 23.0).min(avail);
            let ws_r = Rect::new(cx.round(), bar.y + 3.0, ws_w, bar.h - 6.0);
            if ws_open {
                frame.rect_clipped(
                    ws_r,
                    RADIUS_ROW,
                    ui::neutral_selected(p, ui::soft_surface(p)),
                    bar,
                );
            } else if ws_hov {
                frame.rect_clipped(ws_r, RADIUS_ROW, p.hover, bar);
            }
            let icon_col = if ws_open || ws_hov {
                p.text
            } else {
                p.text_dim
            };
            let text_col = if ws_open || ws_hov {
                p.text
            } else {
                p.text_muted
            };
            agent_icons::folder_outline(frame, (ws_r.x + 9.0, cy), icon_col, ws_r);
            ui_text_small(frame, app, ws_r.x + 18.0, ws_r, &shown, text_col, ws_r);
            app.hits.agent.push(ws_r, AgentHit::ComposerPickWorkspace);
            cx = ws_r.right() + 4.0;
        }
    }

    if let Some(br) = app.agent_active_git_branch() {
        let avail = right_edge - cx;
        if avail >= 42.0 {
            let br_hov = hover == Some(AgentHit::ComposerGitBranch);
            let shown = truncate_end(
                frame,
                &br.label,
                app.fonts.ui_small,
                (avail - 20.0).min(196.0),
            );
            let br_w = (frame.measure(font, &shown) + 20.0).min(avail);
            let br_r = Rect::new(cx.round(), bar.y + 3.0, br_w, bar.h - 6.0);
            if br_hov {
                frame.rect_clipped(br_r, RADIUS_ROW, p.hover, bar);
            }
            let icon_col = if br.detached {
                p.warning
            } else if br_hov {
                p.text
            } else {
                p.text_dim
            };
            let text_col = if br.detached {
                p.warning
            } else if br_hov {
                p.text
            } else {
                p.text_dim
            };
            icons::branch_small(frame, (br_r.x + 7.0, cy), icon_col, br_r);
            ui_text_small(frame, app, br_r.x + 15.5, br_r, &shown, text_col, br_r);
            app.hits.agent.push(br_r, AgentHit::ComposerGitBranch);
        }
    }
}
