//! 【Winc Agent】【工作区信息】在输入框下方显示当前主机、工作区和可用的编辑器上下文。

use std::sync::LazyLock;

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::App;
use crate::app::agent::codemode_panel::composer_codemode_badge;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{draw_file_icon, truncate_end, ui_text_small};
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

    // 1. 右侧：当前编辑器文件自动附带开关（完整统一胶囊，与右基准线 `card.right() - 12.0` 对齐）
    let mut right_edge = bar.right();
    if let Some((label, color)) = app.agent.transcript.token_speed_state().map(|state| match state {
        TokenSpeedState::Current(speed) => (format!("≈{speed}"), p.accent),
        TokenSpeedState::Last(speed) => (speed, p.text_dim),
    }) {
        let speed_w = frame.measure(font, &label) + 18.0;
        if right_edge - speed_w >= bar.x + 72.0 {
            let speed_r = Rect::new(
                (right_edge - speed_w).round(),
                bar.y + 3.0,
                speed_w,
                bar.h - 6.0,
            );
            ui_text_small(frame, app, speed_r.x + 9.0, speed_r, &label, color, speed_r);
            right_edge = speed_r.x - 8.0;
        }
    }
    if let Some((badge, diag_count)) = app.active_editor_context_badge() {
        let text = if diag_count > 0 {
            format!("{badge} · {diag_count}")
        } else {
            badge.clone()
        };
        let max_w = (bar.w * 0.46).clamp(76.0, 210.0);
        let shown = truncate_end(frame, &text, app.fonts.ui_small, max_w - 44.0);
        let bw = frame.measure(font, &shown) + 44.0;
        let auto_r = Rect::new((right_edge - bw).round(), bar.y + 3.0, bw, bar.h - 6.0);
        let on = app.agent.auto_attach_active;
        let hov = hover == Some(AgentHit::ComposerToggleAutoAttach);
        if hov {
            frame.rect_clipped(auto_r, RADIUS_ROW, p.hover, bar);
        }
        let icon_name = badge.split(':').next().unwrap_or(&badge);
        let fx = draw_file_icon(frame, p, (auto_r.x + 5.0, cy), icon_name, auto_r) + 4.0;
        let ink = if hov {
            p.text
        } else if on {
            p.text_muted
        } else if diag_count > 0 {
            p.warning
        } else {
            p.text_dim
        };
        ui_text_small(frame, app, fx, auto_r, &shown, ink, auto_r);
        icons::checkbox(
            frame,
            (auto_r.right() - 9.0, cy),
            on.then_some(true),
            p.accent_fill,
            p.text_dim.alpha(0.58),
            p.text_on_accent,
            auto_r,
        );
        app.hits
            .agent
            .push(auto_r, AgentHit::ComposerToggleAutoAttach);
        right_edge = auto_r.x - 8.0;
    }

    // 1.5 右侧紧邻文件开关：内置内核启用 Code Mode 时展示极简可点击状态徽标（Direct 模式隐藏保持零噪点）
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
