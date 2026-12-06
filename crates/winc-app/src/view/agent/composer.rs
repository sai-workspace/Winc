//! Cursor 风格悬浮多行输入卡片、上下文/图片胶囊、底部模式模型栏与 `/` `#` `@` 补全浮窗。

use cpui_render::{Color, Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::theme::{RADIUS_CARD, RADIUS_POPUP, RADIUS_ROW};
use crate::view::{
    AREA_LINE, center, draw_area_field, draw_button, draw_card, draw_file_icon, truncate_end,
    ui_text_small, wrap_area_field,
};

/// 依据输入行数、已附加胶囊与截图数量计算输入区整体高度。
pub(super) fn measure_composer_height(app: &mut App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let box_w = (panel_w - 24.0).max(80.0);
    let text_w = (box_w - 28.0).max(60.0);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let focused = app.focus == Focus::AgentComposer;
    let wrap = wrap_area_field(app, frame, text_w, &mut composer, focused);
    let lines = wrap.lines().clamp(1, 5);
    app.agent.composer = composer;

    let has_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || app.active_editor_context_badge().is_some();
    let chips_h = if has_chips { 30.0 } else { 0.0 };
    22.0 + chips_h + lines as f32 * AREA_LINE + 38.0
}

/// 在面板底部 `rect` 绘制带柔和投影与 1px 描边的悬浮圆角输入卡片。
pub(super) fn draw_composer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let card = Rect::new(
        rect.x + 12.0,
        rect.y + 4.0,
        (rect.w - 24.0).max(40.0),
        (rect.h - 14.0).max(48.0),
    );
    let focused = app.focus == Focus::AgentComposer;
    let border = if focused { p.accent.alpha(0.85) } else { p.border };
    let fill = ui::elevated_surface(p);
    ui::draw_elevated_card(frame, card, RADIUS_CARD, border, fill, p.shadow, rect);

    let mut y = card.y + 8.0;

    // 1. 顶部上下文胶囊条（+ 上下文、活跃编辑器文件/LSP诊断、手动附加与截图胶囊）
    let active_badge = app.active_editor_context_badge();
    let show_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || active_badge.is_some();
    if show_chips {
        let mut cx = card.x + 10.0;
        let chip_y = y;
        let add_ctx = Rect::new(cx, chip_y, 68.0, 21.0);
        ui::draw_bordered_card(
            frame,
            add_ctx,
            RADIUS_ROW,
            p.separator,
            if hover == Some(AgentHit::ComposerAttachContext) {
                p.hover
            } else {
                p.group_bg
            },
            card,
        );
        icons::plus(frame, (add_ctx.x + 10.0, add_ctx.y + 10.5), 7.5, p.text_muted, add_ctx);
        ui_text_small(frame, app, add_ctx.x + 18.0, add_ctx, "上下文", p.text_muted, add_ctx);
        app.hits
            .agent
            .push(add_ctx.intersect(rect), AgentHit::ComposerAttachContext);
        cx = add_ctx.right() + 6.0;

        if let Some((badge, diag_count)) = active_badge {
            let text = if diag_count > 0 {
                format!("{badge} · {diag_count} 诊断")
            } else {
                badge.clone()
            };
            let max_w = (card.right() - cx - 10.0).min(196.0);
            if max_w > 54.0 {
                let txt = truncate_end(frame, &text, app.fonts.ui_small, max_w - 32.0);
                let bw = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 32.0;
                let auto_r = Rect::new(cx, chip_y, bw, 21.0);
                let on = app.agent.auto_attach_active;
                let chip_bg = if on {
                    ui::tinted_surface(p.group_bg, p.accent, 0.14)
                } else {
                    p.group_bg
                };
                let chip_border = if on {
                    p.accent.alpha(0.45)
                } else if diag_count > 0 {
                    p.warning.alpha(0.45)
                } else {
                    p.separator
                };
                ui::draw_bordered_card(frame, auto_r, RADIUS_ROW, chip_border, chip_bg, card);
                let icon_name = badge.split(':').next().unwrap_or(&badge);
                let f_end = draw_file_icon(frame, p, (auto_r.x + 7.0, auto_r.y + 10.5), icon_name, auto_r);
                let ink = if on {
                    p.accent
                } else if diag_count > 0 {
                    p.warning
                } else {
                    p.text_muted
                };
                ui_text_small(frame, app, f_end + 5.0, auto_r, &txt, ink, auto_r);
                app.hits
                    .agent
                    .push(auto_r.intersect(rect), AgentHit::ComposerToggleAutoAttach);
                cx = auto_r.right() + 5.0;
            }
        }

        for (idx, ctx) in app.agent.attached_contexts.iter().enumerate() {
            let avail = card.right() - cx - 10.0;
            if avail < 54.0 {
                break;
            }
            let lbl = truncate_end(frame, &ctx.label, app.fonts.ui_small, (avail - 24.0).min(110.0));
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 24.0;
            let cr = Rect::new(cx, chip_y, w, 21.0);
            ui::draw_bordered_card(frame, cr, RADIUS_ROW, p.separator, p.selected_inactive, card);
            ui_text_small(frame, app, cr.x + 7.0, cr, &lbl, p.text, card);
            icons::close(frame, (cr.right() - 9.0, cr.y + 10.5), 6.0, p.text_dim, card);
            app.hits
                .agent
                .push(cr.intersect(rect), AgentHit::ComposerRemoveContext(idx));
            cx = cr.right() + 5.0;
        }

        for (idx, img) in app.agent.attached_images.iter().enumerate() {
            let avail = card.right() - cx - 10.0;
            if avail < 56.0 {
                break;
            }
            let img_raw = match &img.thumb {
                Some(px) => format!("{} ({}x{})", img.label, px.width, px.height),
                None => img.label.clone(),
            };
            let lbl = truncate_end(frame, &img_raw, app.fonts.ui_small, (avail - 24.0).min(100.0));
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 24.0;
            let ir = Rect::new(cx, chip_y, w, 21.0);
            ui::draw_bordered_card(
                frame,
                ir,
                RADIUS_ROW,
                p.accent.alpha(0.35),
                ui::tinted_surface(p.group_bg, p.accent, 0.12),
                card,
            );
            ui_text_small(frame, app, ir.x + 7.0, ir, &lbl, p.accent, card);
            icons::close(frame, (ir.right() - 9.0, ir.y + 10.5), 6.0, p.text_dim, card);
            app.hits
                .agent
                .push(ir.intersect(rect), AgentHit::ComposerRemoveImage(idx));
            cx = ir.right() + 5.0;
        }

        y += 30.0;
    }

    // 2. 多行对话输入主体区
    let toolbar_h = 34.0;
    let area_h = (card.bottom() - toolbar_h - 4.0 - y).max(AREA_LINE);
    let area = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(40.0), area_h);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let wrap = wrap_area_field(app, frame, area.w, &mut composer, focused);
    let ph = if app.agent.busy {
        "输入内容立即插话引导，或排队等待… (/ 命令 · # 技能 · @ 文件)"
    } else {
        "问问 Agent，输入 / 命令、# 技能、@ 文件…"
    };
    let caret = draw_area_field(app, frame, area, &mut composer, wrap, ph, focused);
    app.agent.composer = composer;
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(area.intersect(rect), AgentHit::ComposerInput);

    // 3. 底部功能栏：Mode · Model · Effort · 上下文进度胶囊 · 圆形 Send/Stop 按钮
    let tb = Rect::new(
        card.x + 10.0,
        card.bottom() - toolbar_h,
        (card.w - 20.0).max(40.0),
        28.0,
    );
    let send_size = 26.0;
    let send_r = Rect::new(tb.right() - send_size, tb.y + 1.0, send_size, send_size);
    let mut right_limit = send_r.x - 8.0;

    if app.agent.busy {
        let can_steer = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty();
        if can_steer {
            frame.rect_clipped(send_r, send_size / 2.0, p.accent_fill, card);
            agent_icons::send_arrow(frame, center(send_r), p.text_on_accent, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);

            let stop_r = Rect::new(send_r.x - send_size - 6.0, send_r.y, send_size, send_size);
            let stop_bg = ui::tinted_surface(fill, p.error, 0.16);
            ui::draw_bordered_card(
                frame,
                stop_r,
                send_size / 2.0,
                p.error.alpha(0.45),
                stop_bg,
                card,
            );
            agent_icons::stop_square(frame, center(stop_r), p.error, card);
            app.hits.agent.push(stop_r.intersect(rect), AgentHit::ComposerStop);
            right_limit = stop_r.x - 8.0;
        } else {
            let stop_bg = ui::tinted_surface(fill, p.error, 0.16);
            ui::draw_bordered_card(
                frame,
                send_r,
                send_size / 2.0,
                p.error.alpha(0.45),
                stop_bg,
                card,
            );
            agent_icons::stop_square(frame, center(send_r), p.error, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerStop);
        }
    } else {
        let ready = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty()
            || !app.agent.attached_contexts.is_empty();
        let bg = if ready { p.accent_fill } else { p.group_bg };
        let fg = if ready { p.text_on_accent } else { p.text_dim };
        if ready {
            frame.rect_clipped(send_r, send_size / 2.0, bg, card);
        } else {
            ui::draw_bordered_card(frame, send_r, send_size / 2.0, p.separator, bg, card);
        }
        agent_icons::send_arrow(frame, center(send_r), fg, card);
        app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);
    }

    // 上下文容量微进度条 + 百分比数字
    if app.agent.transcript.context_window > 0 {
        let frac = (app.agent.transcript.context_used as f32
            / app.agent.transcript.context_window as f32)
            .clamp(0.0, 1.0);
        let pct = (frac * 100.0).round() as u32;
        let pct_txt = format!("{pct}%");
        let pw = frame.measure(Font::ui(app.fonts.ui_small), &pct_txt) + 32.0;
        if right_limit - pw > tb.x + 88.0 {
            let pr = Rect::new(right_limit - pw, tb.y + 4.0, pw, 20.0);
            let bar_col = if pct >= 85 { p.warning } else { p.accent };
            let bar = Rect::new(pr.x, pr.y + 7.5, 24.0, 5.0);
            ui::draw_progress_bar(frame, bar, frac, p.separator, bar_col, card);
            ui_text_small(frame, app, bar.right() + 5.0, pr, &pct_txt, p.text_dim, card);
            right_limit = pr.x - 6.0;
        }
    }

    // 左侧交互选择胶囊（Mode · Model · Effort，全部自带矢量小下拉箭头）
    let mut lx = tb.x;
    let mode_lbl = if app.agent.current_mode.is_empty() {
        "默认".to_string()
    } else {
        app.agent.current_mode.clone()
    };
    lx = draw_selector_pill(
        app,
        frame,
        lx,
        tb.y + 2.0,
        right_limit - lx,
        &mode_lbl,
        p.accent,
        true,
        hover == Some(AgentHit::ComposerPickMode),
        AgentHit::ComposerPickMode,
        card,
    );

    let model_lbl = app.current_agent_model_label();
    lx = draw_selector_pill(
        app,
        frame,
        lx,
        tb.y + 2.0,
        right_limit - lx,
        &model_lbl,
        p.text,
        false,
        hover == Some(AgentHit::ComposerPickModel),
        AgentHit::ComposerPickModel,
        card,
    );

    if let Some(effort_lbl) = app.current_agent_effort_label() {
        let _ = draw_selector_pill(
            app,
            frame,
            lx,
            tb.y + 2.0,
            right_limit - lx,
            &effort_lbl,
            p.text_muted,
            false,
            hover == Some(AgentHit::ComposerPickEffort),
            AgentHit::ComposerPickEffort,
            card,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_selector_pill(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    avail: f32,
    raw: &str,
    ink: Color,
    tinted: bool,
    hovered: bool,
    hit: AgentHit,
    clip: Rect,
) -> f32 {
    if avail < 46.0 {
        return x;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let label = truncate_end(frame, raw, app.fonts.ui_small, (avail - 24.0).min(126.0));
    let w = frame.measure(Font::ui(app.fonts.ui_small), &label) + 24.0;
    if w > avail {
        return x;
    }
    let r = Rect::new(x, y, w, 24.0);
    let bg = if hovered {
        p.hover
    } else if tinted {
        ui::tinted_surface(p.group_bg, p.accent, 0.10)
    } else {
        p.group_bg
    };
    let border = if tinted { p.accent.alpha(0.32) } else { p.separator };
    ui::draw_bordered_card(frame, r, 12.0, border, bg, clip);
    ui_text_small(frame, app, r.x + 8.0, r, &label, ink, clip);
    icons::chevron(
        frame,
        (r.right() - 8.5, r.y + r.h / 2.0 + 0.5),
        5.5,
        Direction::Down,
        p.text_dim,
        clip,
    );
    app.hits.agent.push(r.intersect(clip), hit);
    r.right() + 5.0
}

/// 若有打开的三触发补全弹窗（`/` `#` `@`），紧贴输入卡片上方绘制带标题栏的精美浮窗。
pub(super) fn draw_completion_popup(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel: Rect,
    composer_rect: Rect,
) {
    let Some(menu) = app.agent.completion_menu.as_ref() else {
        app.hits.agent.completion_card = None;
        return;
    };
    if menu.items.is_empty() {
        app.hits.agent.completion_card = None;
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let visible = menu.items.len().min(8);
    let row_h = 28.0;
    let head_h = 26.0;
    let card_h = head_h + visible as f32 * row_h + 10.0;
    let card_w = (panel.w - 24.0).clamp(180.0, 520.0);
    let card_x = panel.x + 12.0;
    let card_y = (composer_rect.y - card_h - 4.0).max(panel.y + 38.0);
    let card = Rect::new(card_x, card_y, card_w, card_h);

    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
    app.hits.agent.completion_card = Some(card);

    // 弹窗顶部类别标题与键帽导航提示
    let hdr = Rect::new(card.x + 10.0, card.y + 3.0, card.w - 20.0, 22.0);
    let cat_title = match menu.kind {
        winc_agent::completion::CompletionKind::Command => "斜杠命令 (/)",
        winc_agent::completion::CompletionKind::Skill => "工作流技能 (#)",
        winc_agent::completion::CompletionKind::File => "项目文件引用 (@)",
    };
    ui_text_small(frame, app, hdr.x, hdr, cat_title, p.text_dim, card);
    ui::draw_keycap_pill(app, frame, hdr.right(), hdr.y + 11.0, "Tab / Enter 采纳", card);
    frame.rect(Rect::new(card.x, hdr.bottom() + 1.0, card.w, 1.0), p.separator);

    let scroll_start = app
        .agent
        .completion_selected
        .saturating_sub(visible.saturating_sub(1));
    let mut y = hdr.bottom() + 4.0;
    for idx in scroll_start..(scroll_start + visible).min(menu.items.len()) {
        let item = &menu.items[idx];
        let row = Rect::new(card.x + 6.0, y, card.w - 12.0, row_h - 2.0);
        let hit = AgentHit::CompletionItem(idx);
        let selected = idx == app.agent.completion_selected;
        if selected {
            ui::draw_bordered_card(
                frame,
                row,
                RADIUS_ROW,
                p.accent.alpha(0.45),
                p.selected,
                card,
            );
        } else {
            draw_button(frame, p, row, card, hover == Some(hit), false);
        }

        let mut x = row.x + 8.0;
        let lbl_col = if item.accent_primary { p.accent } else { p.text };
        let lbl_max = (row.w * 0.44).max(60.0);
        let lbl = truncate_end(frame, &item.label, app.fonts.ui_small, lbl_max);
        x = ui_text_small(frame, app, x, row, &lbl, lbl_col, row) + 8.0;

        if let Some(badge) = item.badge {
            let bw = ui::measure_pill_w(app, frame, badge);
            if x + bw < row.right() - 24.0 {
                x = ui::draw_pill_badge(
                    app,
                    frame,
                    x,
                    row.y + row.h / 2.0,
                    badge,
                    p.selected_inactive,
                    None,
                    p.text_dim,
                    row,
                ) + 8.0;
            }
        }

        let desc_w = (row.right() - 8.0 - x).max(0.0);
        if desc_w > 24.0 && !item.description.is_empty() {
            let desc = truncate_end(frame, &item.description, app.fonts.ui_small, desc_w);
            ui_text_small(frame, app, x, row, &desc, p.text_dim, row);
        }

        app.hits.agent.push(row, hit);
        y += row_h;
    }
}
