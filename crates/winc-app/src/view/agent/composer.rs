//! Cursor 风格多行输入器、编辑器上下文胶囊、底部控制工具栏与 `/` `#` `@` 补全浮窗。

use cpui_render::{Color, Font, Frame, Rect};

use super::icons as agent_icons;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::{RADIUS_POPUP, RADIUS_ROW};
use crate::view::{
    AREA_LINE, center, draw_area_field, draw_button, draw_card, draw_toggle, truncate_end,
    ui_text_small, wrap_area_field,
};

/// 依据输入行数、已附加胶囊与截图数量计算输入区整体高度。
pub(super) fn measure_composer_height(app: &mut App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let box_w = (panel_w - 20.0).max(80.0);
    let text_w = (box_w - 20.0).max(60.0);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let focused = app.focus == Focus::AgentComposer;
    let wrap = wrap_area_field(app, frame, text_w, &mut composer, focused);
    let lines = wrap.lines().clamp(1, 5);
    app.agent.composer = composer;

    let has_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || app.active_editor_context_badge().is_some();
    let chips_h = if has_chips { 26.0 } else { 0.0 };
    16.0 + chips_h + lines as f32 * AREA_LINE + 34.0
}

/// 在面板底部 `rect` 绘制圆角多行输入区及工具栏。
pub(super) fn draw_composer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let card = Rect::new(rect.x + 10.0, rect.y + 4.0, (rect.w - 20.0).max(40.0), (rect.h - 10.0).max(44.0));
    let focused = app.focus == Focus::AgentComposer;
    let ring = if focused { p.accent } else { p.border };
    frame.rect_clipped(card, RADIUS_ROW + 4.0, ring, rect);
    frame.rect_clipped(card.inset(1.0, 1.0), RADIUS_ROW + 3.0, p.group_bg, rect);

    let mut y = card.y + 6.0;

    // 1. 上下文行：+上下文按钮、自动附加当前文件/选区/LSP诊断徽章、手动附加胶囊及截图标识
    let active_badge = app.active_editor_context_badge();
    let show_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || active_badge.is_some();
    if show_chips {
        let mut cx = card.x + 8.0;
        let chip_y = y;
        let add_ctx = Rect::new(cx, chip_y, 58.0, 20.0);
        draw_button(
            frame,
            p,
            add_ctx,
            card,
            hover == Some(AgentHit::ComposerAttachContext),
            false,
        );
        ui_text_small(frame, app, add_ctx.x + 5.0, add_ctx, "+ 上下文", p.text_muted, card);
        app.hits
            .agent
            .push(add_ctx.intersect(rect), AgentHit::ComposerAttachContext);
        cx = add_ctx.right() + 5.0;

        if let Some((badge, diag_count)) = active_badge {
            let text = if diag_count > 0 {
                format!("{badge} · {diag_count}问题")
            } else {
                badge
            };
            let max_w = (card.right() - cx - 8.0).min(180.0);
            if max_w > 48.0 {
                let txt = truncate_end(frame, &text, app.fonts.ui_small, max_w - 12.0);
                let bw = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 12.0;
                let auto_r = Rect::new(cx, chip_y, bw, 20.0);
                draw_toggle(
                    frame,
                    p,
                    auto_r,
                    card,
                    hover == Some(AgentHit::ComposerToggleAutoAttach),
                    app.agent.auto_attach_active,
                );
                let ink = if app.agent.auto_attach_active {
                    p.accent
                } else if diag_count > 0 {
                    p.warning
                } else {
                    p.text_dim
                };
                ui_text_small(frame, app, auto_r.x + 6.0, auto_r, &txt, ink, card);
                app.hits
                    .agent
                    .push(auto_r.intersect(rect), AgentHit::ComposerToggleAutoAttach);
                cx = auto_r.right() + 5.0;
            }
        }

        for (idx, ctx) in app.agent.attached_contexts.iter().enumerate() {
            let avail = card.right() - cx - 8.0;
            if avail < 52.0 {
                break;
            }
            let lbl = truncate_end(frame, &ctx.label, app.fonts.ui_small, (avail - 20.0).min(110.0));
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 22.0;
            let cr = Rect::new(cx, chip_y, w, 20.0);
            frame.rect_clipped(cr, 4.0, p.selected_inactive, card);
            ui_text_small(frame, app, cr.x + 5.0, cr, &lbl, p.text, card);
            icons::close(frame, (cr.right() - 8.0, cr.y + 10.0), 0.72, p.text_dim, card);
            app.hits
                .agent
                .push(cr.intersect(rect), AgentHit::ComposerRemoveContext(idx));
            cx = cr.right() + 4.0;
        }

        for (idx, img) in app.agent.attached_images.iter().enumerate() {
            let avail = card.right() - cx - 8.0;
            if avail < 52.0 {
                break;
            }
            let img_raw = match &img.thumb {
                Some(px) => format!("图:{} ({}x{})", img.label, px.width, px.height),
                None => format!("图:{}", img.label),
            };
            let lbl = truncate_end(frame, &img_raw, app.fonts.ui_small, 96.0);
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 20.0;
            let ir = Rect::new(cx, chip_y, w, 20.0);
            frame.rect_clipped(ir, 4.0, p.selected, card);
            ui_text_small(frame, app, ir.x + 5.0, ir, &lbl, p.accent, card);
            icons::close(frame, (ir.right() - 8.0, ir.y + 10.0), 0.72, p.text_dim, card);
            app.hits
                .agent
                .push(ir.intersect(rect), AgentHit::ComposerRemoveImage(idx));
            cx = ir.right() + 4.0;
        }

        y += 26.0;
    }

    // 2. 多行对话正文输入框
    let toolbar_h = 30.0;
    let area_h = (card.bottom() - toolbar_h - 4.0 - y).max(AREA_LINE);
    let area = Rect::new(card.x + 10.0, y, (card.w - 20.0).max(40.0), area_h);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let wrap = wrap_area_field(app, frame, area.w, &mut composer, focused);
    let ph = if app.agent.busy {
        "输入内容立即插话引导，或排队等待… (/、#、@)"
    } else {
        "问问 Agent，输入 / 命令、# 技能、@ 文件…"
    };
    let caret = draw_area_field(app, frame, area, &mut composer, wrap, ph, focused);
    app.agent.composer = composer;
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(area.intersect(rect), AgentHit::ComposerInput);

    // 3. 底部参数与操作工具栏：Mode · Model · Effort · 上下文进度条 · Submit/Stop
    let tb = Rect::new(card.x + 8.0, card.bottom() - toolbar_h, (card.w - 16.0).max(40.0), 26.0);
    let send_size = 24.0;
    let send_r = Rect::new(tb.right() - send_size, tb.y + 1.0, send_size, send_size);
    let mut right_limit = send_r.x - 6.0;

    if app.agent.busy {
        let can_steer = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty();
        if can_steer {
            draw_button(
                frame,
                p,
                send_r,
                card,
                hover == Some(AgentHit::ComposerSubmit),
                true,
            );
            frame.rect_clipped(send_r, 6.0, p.accent_fill, card);
            agent_icons::send_arrow(frame, center(send_r), p.text_on_accent, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);

            let stop_r = Rect::new(send_r.x - send_size - 4.0, send_r.y, send_size, send_size);
            frame.rect_clipped(stop_r, 6.0, p.error.alpha(0.18), card);
            agent_icons::stop_square(frame, center(stop_r), p.error, card);
            app.hits.agent.push(stop_r.intersect(rect), AgentHit::ComposerStop);
            right_limit = stop_r.x - 6.0;
        } else {
            frame.rect_clipped(send_r, 6.0, p.error.alpha(0.18), card);
            agent_icons::stop_square(frame, center(send_r), p.error, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerStop);
        }
    } else {
        let ready = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty()
            || !app.agent.attached_contexts.is_empty();
        let bg = if ready { p.accent_fill } else { p.hover };
        let fg = if ready { p.text_on_accent } else { p.text_dim };
        frame.rect_clipped(send_r, 6.0, bg, card);
        agent_icons::send_arrow(frame, center(send_r), fg, card);
        app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);
    }

    // 右侧上下文用量百分比小徽标
    if app.agent.transcript.context_window > 0 {
        let pct = ((app.agent.transcript.context_used as f64
            / app.agent.transcript.context_window as f64)
            * 100.0)
            .clamp(0.0, 100.0)
            .round() as u32;
        let pct_txt = format!("{pct}%");
        let pw = frame.measure(Font::ui(app.fonts.ui_small), &pct_txt) + 6.0;
        if right_limit - pw > tb.x + 80.0 {
            let pr = Rect::new(right_limit - pw, tb.y + 3.0, pw, 20.0);
            let col = if pct >= 85 { p.warning } else { p.text_dim };
            ui_text_small(frame, app, pr.x + 3.0, pr, &pct_txt, col, card);
            right_limit = pr.x - 4.0;
        }
    }

    // 左侧紧凑选择胶囊：Mode / Model / Effort
    let mut lx = tb.x;
    let mode_lbl = if app.agent.current_mode.is_empty() {
        "默认模式".to_string()
    } else {
        app.agent.current_mode.clone()
    };
    lx = draw_pill(
        app,
        frame,
        lx,
        tb.y + 2.0,
        right_limit - lx,
        &mode_lbl,
        p.accent,
        hover == Some(AgentHit::ComposerPickMode),
        AgentHit::ComposerPickMode,
        card,
    );

    let model_lbl = app.current_agent_model_label();
    lx = draw_pill(
        app,
        frame,
        lx,
        tb.y + 2.0,
        right_limit - lx,
        &model_lbl,
        p.text_muted,
        hover == Some(AgentHit::ComposerPickModel),
        AgentHit::ComposerPickModel,
        card,
    );

    if let Some(effort_lbl) = app.current_agent_effort_label() {
        let _ = draw_pill(
            app,
            frame,
            lx,
            tb.y + 2.0,
            right_limit - lx,
            &effort_lbl,
            p.text_dim,
            hover == Some(AgentHit::ComposerPickEffort),
            AgentHit::ComposerPickEffort,
            card,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pill(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    avail: f32,
    raw: &str,
    ink: Color,
    hovered: bool,
    hit: AgentHit,
    clip: Rect,
) -> f32 {
    if avail < 42.0 {
        return x;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let label = truncate_end(frame, raw, app.fonts.ui_small, (avail - 16.0).min(120.0));
    let w = frame.measure(Font::ui(app.fonts.ui_small), &label) + 12.0;
    if w > avail {
        return x;
    }
    let r = Rect::new(x, y, w, 22.0);
    draw_button(frame, p, r, clip, hovered, false);
    ui_text_small(frame, app, r.x + 6.0, r, &label, ink, clip);
    app.hits.agent.push(r.intersect(clip), hit);
    r.right() + 4.0
}

/// 若有打开的三触发补全弹窗（`/` `#` `@`），紧贴输入器上方绘制候选菜单。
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
    let row_h = 26.0;
    let card_h = visible as f32 * row_h + 12.0;
    let card_w = (panel.w - 20.0).clamp(180.0, 520.0);
    let card_x = panel.x + 10.0;
    let card_y = (composer_rect.y - card_h - 4.0).max(panel.y + 34.0);
    let card = Rect::new(card_x, card_y, card_w, card_h);

    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
    app.hits.agent.completion_card = Some(card);

    let scroll_start = app
        .agent
        .completion_selected
        .saturating_sub(visible.saturating_sub(1));
    let mut y = card.y + 6.0;
    for idx in scroll_start..(scroll_start + visible).min(menu.items.len()) {
        let item = &menu.items[idx];
        let row = Rect::new(card.x + 6.0, y, card.w - 12.0, row_h);
        let hit = AgentHit::CompletionItem(idx);
        let selected = idx == app.agent.completion_selected;
        if selected {
            frame.rect_clipped(row, RADIUS_ROW, p.selected, card);
        } else if hover == Some(hit) {
            frame.rect_clipped(row, RADIUS_ROW, p.hover, card);
        }

        let mut x = row.x + 8.0;
        let lbl_col = if item.accent_primary { p.accent } else { p.text };
        let lbl_max = (row.w * 0.45).max(60.0);
        let lbl = truncate_end(frame, &item.label, app.fonts.ui_small, lbl_max);
        x = ui_text_small(frame, app, x, row, &lbl, lbl_col, row) + 8.0;

        if let Some(badge) = item.badge {
            let bw = frame.measure(Font::ui(app.fonts.ui_small), badge) + 8.0;
            if x + bw < row.right() - 20.0 {
                let br = Rect::new(x, row.y + 4.0, bw, 18.0);
                frame.rect_clipped(br, 4.0, p.selected_inactive, row);
                ui_text_small(frame, app, br.x + 4.0, br, badge, p.text_dim, row);
                x = br.right() + 6.0;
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
