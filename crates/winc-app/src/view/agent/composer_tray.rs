//! 【Winc Agent】【输入台一体化顶部环境栏】
//! 专职绘制输入卡顶部微区分区（左：工作区目录切换与 Git 分支；右：当前编辑器文件自动附带开关），
//! 严格对齐全卡 `12px` 光学左右基准线，消除不可交互噪音与杂乱权重。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::App;
use crate::app::agent::codemode_panel::composer_codemode_badge;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_file_icon, truncate_end, ui_text_small};

/// 顶部环境栏分区高度（逻辑像素，含底部 1px 细分割线）。
pub(super) const ENV_TRAY_TOP_H: f32 = 29.0;

/// 在一体化输入卡顶部分区绘制工作区目录、Git 分支与右侧自动附带当前文件开关。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 输入台单层卡片外框
/// - `hover`: 当前悬停控件标识
pub(super) fn draw_env_tray_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    ui::draw_composer_header_surface(frame, card, ENV_TRAY_TOP_H, p);

    // 统一 12px 左右光学边距，与下方输入文字与底栏控件共享同一对竖直基准线
    let bar = Rect::new(
        card.x + 8.0,
        card.y + 1.0,
        (card.w - 16.0).max(40.0),
        ENV_TRAY_TOP_H - 2.0,
    );
    let cy = bar.y + bar.h / 2.0;
    let font = Font::ui(app.fonts.ui_small);

    // 1. 右侧：当前编辑器文件自动附带开关（完整统一胶囊，与右基准线 `card.right() - 12.0` 对齐）
    let mut right_edge = bar.right();
    if let Some((badge, diag_count)) = app.active_editor_context_badge() {
        let text = if diag_count > 0 {
            format!("{badge} · {diag_count}")
        } else {
            badge.clone()
        };
        let max_w = (bar.w * 0.46).clamp(84.0, 210.0);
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
                ui::tinted_surface(ui::soft_surface(p), p.accent, if p.dark { 0.24 } else { 0.16 })
            } else if cm_hov {
                ui::tinted_surface(ui::soft_surface(p), p.accent, if p.dark { 0.20 } else { 0.14 })
            } else {
                ui::tinted_surface(ui::soft_surface(p), p.accent, if p.dark { 0.12 } else { 0.08 })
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

    // 2. 左侧：可点击工作区目录 + 克制 1px 竖分割线 + Git 分支（去除不可点击的「本机」噪音）
    let mut cx = bar.x;
    let mut drew_ws = false;
    if let Some(ws) = app.agent_active_workspace_name() {
        let avail = right_edge - cx;
        if avail >= 56.0 {
            let ws_open = matches!(
                app.agent.modal.as_ref(),
                Some(AgentModal::Picker(pk)) if pk.kind == AgentPickerKind::Workspace
            );
            let ws_hov = hover == Some(AgentHit::ComposerPickWorkspace);
            let shown = truncate_end(frame, &ws, app.fonts.ui_small, (avail - 32.0).min(168.0));
            let ws_w = (frame.measure(font, &shown) + 32.0).min(avail);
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
            icons::chevron(
                frame,
                (ws_r.right() - 7.5, cy + 0.5),
                4.2,
                Direction::Down,
                p.text_dim.alpha(0.85),
                ws_r,
            );
            app.hits.agent.push(ws_r, AgentHit::ComposerPickWorkspace);
            cx = ws_r.right() + 4.0;
            drew_ws = true;
        }
    }

    if let Some(br) = app.agent_active_git_branch() {
        let sep_space = if drew_ws { 9.0 } else { 0.0 };
        let avail = right_edge - cx - sep_space;
        if avail >= 42.0 {
            if drew_ws {
                frame.rect_clipped(
                    Rect::new((cx + 3.0).round(), (cy - 5.5).round(), 1.0, 11.0),
                    0.0,
                    ui::soft_divider(p),
                    bar,
                );
                cx += sep_space;
            }
            let br_hov = hover == Some(AgentHit::ComposerGitBranch);
            let shown =
                truncate_end(frame, &br.label, app.fonts.ui_small, (avail - 20.0).min(196.0));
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
