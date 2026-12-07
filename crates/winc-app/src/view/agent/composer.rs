//! 【Winc Agent】【Synara 双层嵌套输入台】参考 Synara 输入区双层结构与美学：
//! - 外层柔和浅底托盘顶部呈现紧凑环境胶囊（本机 / 工作区目录 / Git 分支）与右侧「当前文件」自动附带开关；
//! - 内层 16px 浮起纯白/亮炭圆角卡片内支持粘贴图片真实缩略图预览（`frame.pixels` + 悬停删除角标）与附加文件胶囊；
//! - 底部工具栏左置圆形 `+` 与权限模式触发器，右置上下文进度环、模型/思考强度阶梯条与 28px 高对比发送/停止圆键。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::view::{
    AREA_LINE, center, draw_area_field, draw_file_icon, truncate_end, ui_text_small,
    wrap_area_field,
};

/// 粘贴图片缩略图卡片边长（逻辑像素）。
pub(super) const THUMB_CARD_SIZE: f32 = 52.0;
/// 外层环境顶条高度（逻辑像素）。
const ENV_TRAY_TOP_H: f32 = 28.0;

/// 依据输入行数、粘贴图片缩略图与附加文件胶囊计算双层悬浮输入台整体高度。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel_w`: 主工作区宽度
///
/// 返回:
/// - 输入台区域逻辑高度
pub(super) fn measure_composer_height(app: &mut App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let (_, col_w) = ui::column_span(Rect::new(0.0, 0.0, panel_w, 100.0), 14.0);
    let text_w = (col_w - 36.0).max(60.0);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Composer);
    let wrap = wrap_area_field(app, frame, text_w, &mut composer, focused);
    let lines = wrap.lines().clamp(1, 5);
    app.agent.composer = composer;

    let tray_h = if col_w >= 260.0 { ENV_TRAY_TOP_H } else { 0.0 };
    let img_h = if app.agent.attached_images.is_empty() {
        0.0
    } else {
        THUMB_CARD_SIZE + 10.0
    };
    let ctx_h = if app.agent.attached_contexts.is_empty() {
        0.0
    } else {
        26.0
    };
    tray_h + 26.0 + img_h + ctx_h + lines as f32 * AREA_LINE + 40.0
}

/// 在面板底部 `rect` 绘制 Synara 双层嵌套圆角输入台。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 输入台可用矩形
pub(super) fn draw_composer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 1. 外层 Synara 浅底托盘（含顶部环境上下文栏）与内层 16px 浮起编辑卡片
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let show_tray = col_w >= 260.0;
    let tray = Rect::new(col_x, rect.y + 4.0, col_w, (rect.h - 14.0).max(60.0));
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Composer);
    let fill = ui::composer_surface(p);

    let card = if show_tray {
        ui::draw_elevated_card(
            frame,
            tray,
            ui::RADIUS_COMPOSER + 2.0,
            ui::hairline(p),
            ui::soft_surface(p),
            p.shadow,
            rect,
        );
        draw_env_tray_bar(app, frame, tray, hover);
        let inner = Rect::new(
            tray.x + 3.0,
            tray.y + ENV_TRAY_TOP_H,
            (tray.w - 6.0).max(60.0),
            (tray.h - ENV_TRAY_TOP_H - 3.0).max(56.0),
        );
        let inner_border = if focused {
            p.accent.alpha(0.45)
        } else {
            ui::soft_divider(p)
        };
        ui::draw_bordered_card(frame, inner, ui::RADIUS_COMPOSER, inner_border, fill, tray);
        inner
    } else {
        let border = if focused { p.border } else { ui::hairline(p) };
        ui::draw_elevated_card(frame, tray, ui::RADIUS_COMPOSER, border, fill, p.shadow, rect);
        tray
    };
    // 记录完整外层输入台矩形（含顶部「本机 | 工作区」条），确保上方锚定浮层绝不遮挡输入台顶栏
    app.hits.agent.composer_card = Some(tray);

    let open_picker = match app.agent.modal.as_ref() {
        Some(AgentModal::Picker(pk)) => Some(pk.kind),
        _ => None,
    };

    let mut y = card.y + 10.0;

    // 2. 粘贴图片真实缩略图预览行（展示 `frame.pixels` 圆角图块 + 右上角删除 `×`）
    if !app.agent.attached_images.is_empty() {
        y = draw_attached_image_thumbs(app, frame, card, rect, y, hover);
    }

    // 3. 手动附加的编辑器上下文胶囊
    if !app.agent.attached_contexts.is_empty() {
        y = draw_attached_context_chips(app, frame, card, rect, y);
    }

    // 4. 舒展留白的多行对话输入区
    let toolbar_h = 38.0;
    let area_h = (card.bottom() - toolbar_h - 4.0 - y).max(AREA_LINE);
    let area = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(40.0), area_h);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let wrap = wrap_area_field(app, frame, area.w, &mut composer, focused);
    let ph = if app.agent.busy {
        "输入内容插话引导，或排队执行…"
    } else {
        "向 Agent 提问，输入 / 命令、@ 引用文件或粘贴图片…"
    };
    let caret = draw_area_field(app, frame, area, &mut composer, wrap, ph, focused);
    app.agent.composer = composer;
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(area.intersect(rect), AgentHit::ComposerInput);

    // 5. Synara 底部工具栏：左（圆形 `+` + 权限模式）；右（上下文环 + 模型 + 思考深度阶梯条 + 圆形发送/停止键）
    let tb = Rect::new(
        card.x + 10.0,
        card.bottom() - toolbar_h + 2.0,
        (card.w - 20.0).max(40.0),
        28.0,
    );
    let tb_cy = tb.y + tb.h / 2.0;
    let send_size = 28.0;
    let send_r = Rect::new(tb.right() - send_size, tb.y, send_size, send_size);
    let mut right_cursor = send_r.x - 8.0;

    // 5.1 最右侧高对比圆形发送 / 停止键
    if app.agent.busy {
        let can_steer = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty();
        if can_steer {
            let send_hov = hover == Some(AgentHit::ComposerSubmit);
            let send_bg = if send_hov { p.text.alpha(0.86) } else { p.text };
            frame.rect_clipped(send_r, send_size / 2.0, send_bg, card);
            agent_icons::send_arrow(frame, center(send_r), p.editor_bg, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);

            let stop_r = Rect::new(send_r.x - send_size - 6.0, send_r.y, send_size, send_size);
            let stop_hov = hover == Some(AgentHit::ComposerStop);
            let stop_bg = ui::tinted_surface(fill, p.error, if stop_hov { 0.22 } else { 0.14 });
            frame.rect_clipped(stop_r, send_size / 2.0, stop_bg, card);
            agent_icons::stop_square(frame, center(stop_r), p.error, card);
            app.hits.agent.push(stop_r.intersect(rect), AgentHit::ComposerStop);
            right_cursor = stop_r.x - 8.0;
        } else {
            let stop_hov = hover == Some(AgentHit::ComposerStop);
            let stop_bg = ui::tinted_surface(fill, p.error, if stop_hov { 0.22 } else { 0.14 });
            frame.rect_clipped(send_r, send_size / 2.0, stop_bg, card);
            agent_icons::stop_square(frame, center(send_r), p.error, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerStop);
        }
    } else {
        let ready = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty()
            || !app.agent.attached_contexts.is_empty();
        let send_hov = hover == Some(AgentHit::ComposerSubmit);
        let (bg, fg) = if ready {
            (
                if send_hov { p.text.alpha(0.86) } else { p.text },
                p.editor_bg,
            )
        } else {
            (
                if send_hov {
                    p.hover
                } else {
                    ui::neutral_selected(p, fill)
                },
                p.text_dim,
            )
        };
        frame.rect_clipped(send_r, send_size / 2.0, bg, card);
        agent_icons::send_arrow(frame, center(send_r), fg, card);
        app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);
    }

    // 5.2 左侧 Synara 风格柔和圆形 `+` 键与权限模式触发器
    let mut left_cursor = tb.x;
    let add_r = Rect::new(left_cursor, tb.y + 1.0, 26.0, 26.0);
    let add_hov = hover == Some(AgentHit::ComposerAttachContext);
    let add_bg = if add_hov { p.hover } else { ui::soft_surface(p) };
    frame.rect_clipped(add_r, 13.0, add_bg, card);
    icons::plus(
        frame,
        center(add_r),
        9.0,
        if add_hov { p.text } else { p.text_muted },
        add_r,
    );
    app.hits
        .agent
        .push(add_r.intersect(rect), AgentHit::ComposerAttachContext);
    left_cursor = add_r.right() + 6.0;

    let mode_raw = if app.agent.current_mode.is_empty() {
        "default".to_string()
    } else {
        app.agent.current_mode.clone()
    };
    let mode_elevated = mode_raw.eq_ignore_ascii_case("yolo")
        || mode_raw.eq_ignore_ascii_case("full")
        || mode_raw.eq_ignore_ascii_case("bypass")
        || mode_raw.eq_ignore_ascii_case("bypasspermissions")
        || mode_raw.eq_ignore_ascii_case("full-auto");
    let mode_label = match mode_raw.as_str() {
        "default" => "默认审批",
        "yolo" | "bypassPermissions" | "full-auto" => "完全放行",
        "plan" => "规划模式",
        "accept-edits" | "acceptEdits" => "自动接受修改",
        other => other,
    };
    let mode_col = if mode_elevated {
        p.warning
    } else if mode_raw == "plan" {
        p.accent
    } else {
        p.text_muted
    };
    let mode_max = (right_cursor - left_cursor - 96.0).clamp(0.0, 136.0);
    if mode_max >= 52.0 {
        let mode_hov =
            hover == Some(AgentHit::ComposerPickMode) || open_picker == Some(AgentPickerKind::Mode);
        let txt = truncate_end(frame, mode_label, app.fonts.ui_small, mode_max - 34.0);
        let mw = (frame.measure(Font::ui(app.fonts.ui_small), &txt) + 34.0).min(mode_max);
        let mr = Rect::new(left_cursor, tb.y + 2.0, mw, 24.0);
        if mode_hov {
            let bg = if open_picker == Some(AgentPickerKind::Mode) {
                ui::neutral_selected(p, fill)
            } else {
                p.hover
            };
            frame.rect_clipped(mr, 12.0, bg, card);
        }
        agent_icons::shield_mode(frame, (mr.x + 11.0, tb_cy), mode_elevated, mode_col, mr);
        ui_text_small(frame, app, mr.x + 21.0, mr, &txt, mode_col, mr);
        icons::chevron(
            frame,
            (mr.right() - 7.5, tb_cy + 0.5),
            4.8,
            Direction::Down,
            mode_col.alpha(0.75),
            mr,
        );
        app.hits
            .agent
            .push(mr.intersect(rect), AgentHit::ComposerPickMode);
        left_cursor = mr.right() + 6.0;
    }

    // 5.3 右侧思考深度（含 Synara 三档信号阶梯条）+ 模型选择器（含 ACP 集成）
    let mut drew_effort = false;
    if let Some(eff) = app.current_agent_effort_label() {
        let avail = right_cursor - left_cursor;
        if avail >= 122.0 {
            let eff_hov = hover == Some(AgentHit::ComposerPickEffort)
                || open_picker == Some(AgentPickerKind::Effort);
            let txt = truncate_end(frame, &eff, app.fonts.ui_small, 52.0);
            let ew = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 26.0;
            let er = Rect::new(right_cursor - ew, tb.y + 2.0, ew, 24.0);
            if eff_hov {
                let bg = if open_picker == Some(AgentPickerKind::Effort) {
                    ui::neutral_selected(p, fill)
                } else {
                    p.hover
                };
                frame.rect_clipped(er, 12.0, bg, card);
            }
            let ink = if eff_hov { p.text } else { p.text_dim };
            ui_text_small(frame, app, er.x + 6.0, er, &txt, ink, er);
            let lvl = effort_signal_level(&eff);
            agent_icons::effort_bars(
                frame,
                (er.right() - 10.0, tb_cy),
                lvl,
                if eff_hov { p.text } else { p.text_muted },
                ui::hairline(p),
                er,
            );
            app.hits
                .agent
                .push(er.intersect(rect), AgentHit::ComposerPickEffort);
            right_cursor = er.x - 4.0;
            drew_effort = true;
        }
    }

    let model_lbl = app.current_agent_composer_model_label();
    let model_avail = right_cursor - left_cursor;
    if model_avail >= 48.0 {
        let model_hov = hover == Some(AgentHit::ComposerPickModel)
            || open_picker == Some(AgentPickerKind::Model)
            || open_picker == Some(AgentPickerKind::Backend);
        let show_chevron = !drew_effort;
        let extra = if show_chevron { 34.0 } else { 24.0 };
        let max_text = (model_avail - extra).clamp(24.0, 178.0);
        let txt = truncate_end(frame, &model_lbl, app.fonts.ui_small, max_text);
        let mw = (frame.measure(Font::ui(app.fonts.ui_small), &txt) + extra).min(model_avail);
        let mr = Rect::new(right_cursor - mw, tb.y + 2.0, mw, 24.0);
        if model_hov {
            let bg = if matches!(
                open_picker,
                Some(AgentPickerKind::Model | AgentPickerKind::Backend)
            ) {
                ui::neutral_selected(p, fill)
            } else {
                p.hover
            };
            frame.rect_clipped(mr, 12.0, bg, card);
        }
        let ink = if model_hov { p.text } else { p.text_muted };
        icons::sparkle(frame, (mr.x + 11.0, tb_cy), ink, mr);
        ui_text_small(frame, app, mr.x + 21.0, mr, &txt, ink, mr);
        if show_chevron {
            icons::chevron(
                frame,
                (mr.right() - 7.5, tb_cy + 0.5),
                4.8,
                Direction::Down,
                p.text_dim,
                mr,
            );
        }
        app.hits
            .agent
            .push(mr.intersect(rect), AgentHit::ComposerPickModel);
        right_cursor = mr.x - 8.0;
    }

    // 5.4 环形上下文容量进度环
    if app.agent.transcript.context_window > 0 {
        let frac = (app.agent.transcript.context_used as f32
            / app.agent.transcript.context_window as f32)
            .clamp(0.0, 1.0);
        let pct = (frac * 100.0).round() as u32;
        let ring_col = if pct >= 95 {
            p.error
        } else if pct >= 85 {
            p.warning
        } else {
            p.text_muted
        };
        let pct_txt = format!("{pct}%");
        let pct_w = frame.measure(Font::ui(app.fonts.ui_small), &pct_txt);
        let avail = right_cursor - left_cursor;
        let meter_hov = hover == Some(AgentHit::ComposerContextMeter);
        if avail >= pct_w + 28.0 {
            let meter_w = pct_w + 26.0;
            let meter_r = Rect::new(right_cursor - meter_w, tb.y + 2.0, meter_w, 24.0);
            if meter_hov {
                frame.rect_clipped(meter_r, 12.0, p.hover, card);
            }
            icons::progress_ring(
                frame,
                (meter_r.x + 11.0, tb_cy),
                frac.max(0.04),
                ring_col,
                ui::hairline(p),
                card,
            );
            ui_text_small(
                frame,
                app,
                meter_r.x + 21.0,
                meter_r,
                &pct_txt,
                if meter_hov { p.text } else { p.text_dim },
                card,
            );
            app.hits
                .agent
                .push(meter_r.intersect(rect), AgentHit::ComposerContextMeter);
        } else if avail >= 24.0 {
            let meter_r = Rect::new(right_cursor - 22.0, tb.y + 2.0, 22.0, 24.0);
            if meter_hov {
                frame.rect_clipped(meter_r, 11.0, p.hover, card);
            }
            icons::progress_ring(
                frame,
                center(meter_r),
                frac.max(0.04),
                ring_col,
                ui::hairline(p),
                card,
            );
            app.hits
                .agent
                .push(meter_r.intersect(rect), AgentHit::ComposerContextMeter);
        }
    }
}

/// 绘制 Synara 风格外层环境顶条（左：本机 / 工作区目录 / Git 分支；右：自动附带当前文件开关）。
fn draw_env_tray_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    tray: Rect,
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let bar = Rect::new(tray.x + 10.0, tray.y + 2.0, (tray.w - 20.0).max(40.0), ENV_TRAY_TOP_H - 3.0);
    let cy = bar.y + bar.h / 2.0;
    let font = Font::ui(app.fonts.ui_small);

    // 右侧：当前编辑器文件自动附带开关（参考 Synara 右侧 Worktree 勾选区）
    let mut right_edge = bar.right();
    if let Some((badge, diag_count)) = app.active_editor_context_badge() {
        let text = if diag_count > 0 {
            format!("{badge} · {diag_count}")
        } else {
            badge.clone()
        };
        let max_w = (bar.w * 0.48).clamp(84.0, 200.0);
        let shown = truncate_end(frame, &text, app.fonts.ui_small, max_w - 46.0);
        let bw = frame.measure(font, &shown) + 46.0;
        let auto_r = Rect::new(right_edge - bw, bar.y + 2.0, bw, bar.h - 4.0);
        let on = app.agent.auto_attach_active;
        if hover == Some(AgentHit::ComposerToggleAutoAttach) {
            frame.rect_clipped(auto_r, 6.0, p.hover, bar);
        }
        let icon_name = badge.split(':').next().unwrap_or(&badge);
        let fx = draw_file_icon(frame, p, (auto_r.x + 6.0, cy), icon_name, auto_r) + 5.0;
        let ink = if on {
            p.text_muted
        } else if diag_count > 0 {
            p.warning
        } else {
            p.text_dim
        };
        ui_text_small(frame, app, fx, auto_r, &shown, ink, auto_r);
        icons::checkbox(
            frame,
            (auto_r.right() - 10.0, cy),
            on.then_some(true),
            p.accent,
            p.text_dim.alpha(0.65),
            p.text_on_accent,
            auto_r,
        );
        app.hits.agent.push(auto_r, AgentHit::ComposerToggleAutoAttach);
        right_edge = auto_r.x - 10.0;
    }

    // 左侧：本机 + 工作区文件夹 + Git 当前分支
    let mut cx = bar.x + 2.0;
    if right_edge - cx >= 220.0 {
        agent_icons::laptop(frame, (cx + 6.0, cy), p.text_dim, bar);
        let lbl = "本机";
        ui_text_small(frame, app, cx + 16.0, bar, lbl, p.text_muted, bar);
        cx += 16.0 + frame.measure(font, lbl) + 12.0;
    }

    if let Some(ws) = app.agent_active_workspace_name() {
        let avail = right_edge - cx;
        if avail >= 64.0 {
            let ws_open = matches!(
                app.agent.modal.as_ref(),
                Some(AgentModal::Picker(pk)) if pk.kind == AgentPickerKind::Workspace
            );
            let ws_hov = hover == Some(AgentHit::ComposerPickWorkspace);
            let shown = truncate_end(frame, &ws, app.fonts.ui_small, (avail - 34.0).min(132.0));
            let ws_w = (frame.measure(font, &shown) + 34.0).min(avail);
            let ws_r = Rect::new(cx, bar.y + 2.0, ws_w, bar.h - 4.0);
            if ws_open {
                frame.rect_clipped(
                    ws_r,
                    6.0,
                    ui::neutral_selected(p, ui::soft_surface(p)),
                    bar,
                );
            } else if ws_hov {
                frame.rect_clipped(ws_r, 6.0, p.hover, bar);
            }
            let ws_col = if ws_open || ws_hov {
                p.text
            } else {
                p.text_muted
            };
            agent_icons::folder_outline(frame, (ws_r.x + 9.0, cy), ws_col, ws_r);
            ui_text_small(frame, app, ws_r.x + 19.0, ws_r, &shown, ws_col, ws_r);
            icons::chevron(
                frame,
                (ws_r.right() - 8.0, cy + 0.5),
                4.5,
                Direction::Down,
                p.text_dim,
                ws_r,
            );
            app.hits.agent.push(ws_r, AgentHit::ComposerPickWorkspace);
            cx = ws_r.right() + 6.0;
        }
    }

    if let Some(br) = app.agent_active_git_branch() {
        let avail = right_edge - cx;
        if avail >= 44.0 {
            let br_hov = hover == Some(AgentHit::ComposerGitBranch);
            let shown =
                truncate_end(frame, &br.label, app.fonts.ui_small, (avail - 22.0).min(180.0));
            let br_w = (frame.measure(font, &shown) + 22.0).min(avail);
            let br_r = Rect::new(cx, bar.y + 2.0, br_w, bar.h - 4.0);
            if br_hov {
                frame.rect_clipped(br_r, 6.0, p.hover, bar);
            }
            let icon_col = if br.detached {
                p.warning
            } else if br_hov {
                p.text
            } else {
                p.text_dim
            };
            let text_col = if br_hov { p.text } else { p.text_muted };
            icons::branch_small(frame, (br_r.x + 8.0, cy), icon_col, br_r);
            ui_text_small(frame, app, br_r.x + 17.0, br_r, &shown, text_col, br_r);
            app.hits.agent.push(br_r, AgentHit::ComposerGitBranch);
        }
    }
}

/// 在输入台顶部绘制粘贴图片的真实圆角缩略图卡片（支持点击右上角 `×` 移除）。
fn draw_attached_image_thumbs(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    outer_clip: Rect,
    y: f32,
    hover: Option<AgentHit>,
) -> f32 {
    let images = std::mem::take(&mut app.agent.attached_images);
    let next_y = draw_image_thumbs_strip(
        app,
        frame,
        &images,
        card,
        outer_clip,
        y,
        hover,
        AgentHit::ComposerPreviewImage,
        AgentHit::ComposerRemoveImage,
    );
    app.agent.attached_images = images;
    next_y
}

/// 可复用的圆角图片缩略图条渲染器（供底部输入台与历史消息就地编辑卡片共享）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `images`: 待渲染的图片附件列表
/// - `card`: 所属编辑卡片矩形
/// - `outer_clip`: 外层可视区裁剪框
/// - `y`: 缩略图行顶边纵坐标
/// - `hover`: 当前悬停控件
/// - `preview_hit`: 点击缩略图查看原图对应的命中构造器
/// - `remove_hit`: 点击右上角 `×` 移除图片对应的命中构造器
///
/// 返回:
/// - 缩略图行下方的下一块内容起始纵坐标
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_image_thumbs_strip(
    app: &mut App,
    frame: &mut Frame<'_>,
    images: &[crate::app::agent::AttachedImage],
    card: Rect,
    outer_clip: Rect,
    y: f32,
    hover: Option<AgentHit>,
    preview_hit: impl Fn(usize) -> AgentHit,
    remove_hit: impl Fn(usize) -> AgentHit,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let scale = frame.scale().max(1.0);
    let mut cx = card.x + 12.0;
    let max_x = card.right() - 12.0;

    for (idx, img) in images.iter().enumerate() {
        if cx + THUMB_CARD_SIZE > max_x {
            break;
        }
        let tile = Rect::new(cx, y, THUMB_CARD_SIZE, THUMB_CARD_SIZE);
        let p_hit = preview_hit(idx);
        let r_hit = remove_hit(idx);
        let preview_hov = hover == Some(p_hit);
        let remove_hov = hover == Some(r_hit);
        let border_col = if remove_hov {
            p.error.alpha(0.55)
        } else if preview_hov {
            p.accent.alpha(0.65)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(
            frame,
            tile,
            10.0,
            border_col,
            ui::soft_surface(p),
            card.intersect(outer_clip),
        );
        if let Some(px) = &img.thumb {
            let inner = tile.inset(3.0, 3.0);
            let target_side = (inner.w * scale).round().max(1.0) as u32;
            let factor = (target_side as f32 / px.width.max(1) as f32)
                .min(target_side as f32 / px.height.max(1) as f32)
                .min(1.0);
            let tw = ((px.width as f32 * factor).round().max(1.0)) as u32;
            let th = ((px.height as f32 * factor).round().max(1.0)) as u32;
            let scaled = if tw != px.width || th != px.height {
                px.bilinear_region((tw, th), [0, 0, tw, th])
            } else {
                px.clone()
            };
            let draw_w = scaled.width as f32 / scale;
            let draw_h = scaled.height as f32 / scale;
            let ox = inner.x + (inner.w - draw_w) / 2.0;
            let oy = inner.y + (inner.h - draw_h) / 2.0;
            frame.pixels(
                (ox, oy),
                scaled.width,
                scaled.height,
                &scaled.rgba,
                inner.intersect(outer_clip),
            );
        } else {
            let lbl = truncate_end(frame, &img.label, app.fonts.ui_small, tile.w - 8.0);
            ui_text_small(
                frame,
                app,
                tile.x + 4.0,
                tile,
                &lbl,
                p.text_dim,
                tile.intersect(outer_clip),
            );
        }

        // 先登记缩略图本体热区（点击查看原图），再登记右上角关闭钮热区（后入栈优先命中）
        app.hits.agent.push(tile.intersect(outer_clip), p_hit);

        let close_r = Rect::new(tile.right() - 16.0, tile.y + 2.0, 14.0, 14.0);
        frame.rect_clipped(
            close_r,
            7.0,
            if remove_hov { p.error } else { p.popup_bg.alpha(0.92) },
            card.intersect(outer_clip),
        );
        icons::close(
            frame,
            center(close_r),
            4.6,
            if remove_hov { p.text_on_accent } else { p.text_muted },
            card.intersect(outer_clip),
        );
        let close_hit_r = Rect::new(tile.right() - 18.0, tile.y, 18.0, 18.0);
        app.hits
            .agent
            .push(close_hit_r.intersect(outer_clip), r_hit);
        cx += THUMB_CARD_SIZE + 8.0;
    }

    y + THUMB_CARD_SIZE + 8.0
}

/// 绘制手动附加的上下文文件/诊断胶囊条。
fn draw_attached_context_chips(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    outer_clip: Rect,
    y: f32,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let mut cx = card.x + 12.0;
    for (idx, ctx) in app.agent.attached_contexts.iter().enumerate() {
        let avail = card.right() - cx - 12.0;
        if avail < 52.0 {
            break;
        }
        let lbl = truncate_end(
            frame,
            &ctx.label,
            app.fonts.ui_small,
            (avail - 24.0).min(126.0),
        );
        let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 24.0;
        let cr = Rect::new(cx, y, w, 21.0);
        ui::draw_bordered_card(
            frame,
            cr,
            cr.h / 2.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            card,
        );
        ui_text_small(frame, app, cr.x + 8.0, cr, &lbl, p.text_muted, card);
        icons::close(frame, (cr.right() - 9.0, cr.y + 10.5), 5.2, p.text_dim, card);
        app.hits
            .agent
            .push(cr.intersect(outer_clip), AgentHit::ComposerRemoveContext(idx));
        cx = cr.right() + 5.0;
    }
    y + 26.0
}

/// 将思考深度名称映射至 0..=3 级信号柱数。
fn effort_signal_level(label: &str) -> u8 {
    let low = label.trim().to_ascii_lowercase();
    if matches!(low.as_str(), "off" | "none" | "关闭") {
        0
    } else if matches!(low.as_str(), "minimal" | "low" | "低") {
        1
    } else if matches!(low.as_str(), "medium" | "中") {
        2
    } else {
        3
    }
}
