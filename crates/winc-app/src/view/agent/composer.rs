//! Cursor / Codex 桌面级悬浮输入台（柔色表面、无重边框幽灵选择器、纯色圆形发送键与 `/` `#` `@` 补全浮窗）。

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

/// 依据输入行数与上下文胶囊计算悬浮输入台整体高度。
pub(super) fn measure_composer_height(app: &mut App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let box_w = (panel_w - 28.0).max(80.0);
    let text_w = (box_w - 28.0).max(60.0);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let focused = app.focus == Focus::AgentComposer;
    let wrap = wrap_area_field(app, frame, text_w, &mut composer, focused);
    let lines = wrap.lines().clamp(1, 5);
    app.agent.composer = composer;

    let has_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || app.active_editor_context_badge().is_some();
    let chips_h = if has_chips { 26.0 } else { 0.0 };
    26.0 + chips_h + lines as f32 * AREA_LINE + 36.0
}

/// 在面板底部 `rect` 绘制克制、舒展的 Cursor / Codex 风格圆角输入台。
pub(super) fn draw_composer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let card = Rect::new(
        rect.x + 14.0,
        rect.y + 4.0,
        (rect.w - 28.0).max(40.0),
        (rect.h - 14.0).max(52.0),
    );
    let focused = app.focus == Focus::AgentComposer;
    let fill = ui::soft_surface(p);
    // 告别刺眼的亮蓝全框：未聚焦用极淡分隔线，聚焦时仅适度加深中性边线
    let border = if focused { p.border } else { ui::hairline(p) };
    ui::draw_elevated_card(frame, card, RADIUS_CARD, border, fill, p.shadow, rect);

    let mut y = card.y + 10.0;

    // 1. 顶部轻量化上下文条（仅当存在当前文件/手工附加/截图时显示，全无边框柔色芯片）
    let active_badge = app.active_editor_context_badge();
    let show_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || active_badge.is_some();
    if show_chips {
        let mut cx = card.x + 12.0;
        let chip_y = y;

        if let Some((badge, diag_count)) = active_badge {
            let text = if diag_count > 0 {
                format!("{badge} · {diag_count}")
            } else {
                badge.clone()
            };
            let max_w = (card.right() - cx - 12.0).min(196.0);
            if max_w > 54.0 {
                let txt = truncate_end(frame, &text, app.fonts.ui_small, max_w - 30.0);
                let bw = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 30.0;
                let auto_r = Rect::new(cx, chip_y, bw, 20.0);
                let on = app.agent.auto_attach_active;
                let chip_bg = if hover == Some(AgentHit::ComposerToggleAutoAttach) {
                    p.hover
                } else if on {
                    ui::elevated_surface(p)
                } else {
                    p.group_bg
                };
                frame.rect_clipped(auto_r, RADIUS_ROW, chip_bg, card);
                let icon_name = badge.split(':').next().unwrap_or(&badge);
                let f_end = draw_file_icon(
                    frame,
                    p,
                    (auto_r.x + 6.0, auto_r.y + 10.0),
                    icon_name,
                    auto_r,
                );
                let ink = if on {
                    p.text
                } else if diag_count > 0 {
                    p.warning
                } else {
                    p.text_dim
                };
                ui_text_small(frame, app, f_end + 5.0, auto_r, &txt, ink, auto_r);
                app.hits
                    .agent
                    .push(auto_r.intersect(rect), AgentHit::ComposerToggleAutoAttach);
                cx = auto_r.right() + 6.0;
            }
        }

        for (idx, ctx) in app.agent.attached_contexts.iter().enumerate() {
            let avail = card.right() - cx - 12.0;
            if avail < 52.0 {
                break;
            }
            let lbl = truncate_end(
                frame,
                &ctx.label,
                app.fonts.ui_small,
                (avail - 22.0).min(116.0),
            );
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 22.0;
            let cr = Rect::new(cx, chip_y, w, 20.0);
            frame.rect_clipped(cr, RADIUS_ROW, ui::elevated_surface(p), card);
            ui_text_small(frame, app, cr.x + 7.0, cr, &lbl, p.text_muted, card);
            icons::close(frame, (cr.right() - 8.5, cr.y + 10.0), 5.5, p.text_dim, card);
            app.hits
                .agent
                .push(cr.intersect(rect), AgentHit::ComposerRemoveContext(idx));
            cx = cr.right() + 5.0;
        }

        for (idx, img) in app.agent.attached_images.iter().enumerate() {
            let avail = card.right() - cx - 12.0;
            if avail < 56.0 {
                break;
            }
            let img_raw = match &img.thumb {
                Some(px) => format!("{} ({}×{})", img.label, px.width, px.height),
                None => img.label.clone(),
            };
            let lbl = truncate_end(
                frame,
                &img_raw,
                app.fonts.ui_small,
                (avail - 22.0).min(106.0),
            );
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 22.0;
            let ir = Rect::new(cx, chip_y, w, 20.0);
            frame.rect_clipped(ir, RADIUS_ROW, ui::tinted_surface(fill, p.accent, 0.10), card);
            ui_text_small(frame, app, ir.x + 7.0, ir, &lbl, p.accent, card);
            icons::close(frame, (ir.right() - 8.5, ir.y + 10.0), 5.5, p.text_dim, card);
            app.hits
                .agent
                .push(ir.intersect(rect), AgentHit::ComposerRemoveImage(idx));
            cx = ir.right() + 5.0;
        }

        y += 26.0;
    }

    // 2. 宽敞留白的多行对话输入区
    let toolbar_h = 34.0;
    let area_h = (card.bottom() - toolbar_h - 4.0 - y).max(AREA_LINE);
    let area = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(40.0), area_h);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let wrap = wrap_area_field(app, frame, area.w, &mut composer, focused);
    let ph = if app.agent.busy {
        "输入内容插话引导，或排队执行…"
    } else {
        "向 Agent 提问，输入 / 命令或 @ 引用文件…"
    };
    let caret = draw_area_field(app, frame, area, &mut composer, wrap, ph, focused);
    app.agent.composer = composer;
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(area.intersect(rect), AgentHit::ComposerInput);

    // 3. 底部静谧功能栏：无框 `+` 附加上下文 + 无框幽灵选择器（Model · Effort · Mode）+ 单色圆形发送键
    let tb = Rect::new(
        card.x + 10.0,
        card.bottom() - toolbar_h,
        (card.w - 20.0).max(40.0),
        26.0,
    );
    let send_size = 26.0;
    let send_r = Rect::new(tb.right() - send_size, tb.y, send_size, send_size);
    let mut right_limit = send_r.x - 8.0;

    if app.agent.busy {
        let can_steer = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty();
        if can_steer {
            frame.rect_clipped(send_r, send_size / 2.0, p.text, card);
            agent_icons::send_arrow(frame, center(send_r), p.editor_bg, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);

            let stop_r = Rect::new(send_r.x - send_size - 6.0, send_r.y, send_size, send_size);
            let stop_bg = ui::tinted_surface(fill, p.error, 0.14);
            frame.rect_clipped(stop_r, send_size / 2.0, stop_bg, card);
            agent_icons::stop_square(frame, center(stop_r), p.error, card);
            app.hits.agent.push(stop_r.intersect(rect), AgentHit::ComposerStop);
            right_limit = stop_r.x - 8.0;
        } else {
            let stop_bg = ui::tinted_surface(fill, p.error, 0.14);
            frame.rect_clipped(send_r, send_size / 2.0, stop_bg, card);
            agent_icons::stop_square(frame, center(send_r), p.error, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerStop);
        }
    } else {
        let ready = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty()
            || !app.agent.attached_contexts.is_empty();
        // 高对比纯色圆键（Codex / Linear 风格）：就绪时以墨色/亮白单色呈现，空态沉静融入底面
        let (bg, fg) = if ready {
            (p.text, p.editor_bg)
        } else {
            (p.group_bg, p.text_dim)
        };
        frame.rect_clipped(send_r, send_size / 2.0, bg, card);
        agent_icons::send_arrow(frame, center(send_r), fg, card);
        app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);
    }

    // 极简上下文容量提示（纤细 3px 进度条 + 百分比）
    if app.agent.transcript.context_window > 0 {
        let frac = (app.agent.transcript.context_used as f32
            / app.agent.transcript.context_window as f32)
            .clamp(0.0, 1.0);
        let pct = (frac * 100.0).round() as u32;
        let pct_txt = format!("{pct}%");
        let pw = frame.measure(Font::ui(app.fonts.ui_small), &pct_txt) + 28.0;
        if right_limit - pw > tb.x + 110.0 {
            let pr = Rect::new(right_limit - pw, tb.y + 3.0, pw, 20.0);
            let bar_col = if pct >= 85 { p.warning } else { p.text_dim };
            let bar = Rect::new(pr.x, pr.y + 8.5, 20.0, 3.0);
            ui::draw_progress_bar(frame, bar, frac, ui::hairline(p), bar_col, card);
            ui_text_small(frame, app, bar.right() + 5.0, pr, &pct_txt, p.text_dim, card);
            right_limit = pr.x - 8.0;
        }
    }

    // 左侧：无框 `+` 上下文入口 + 无框幽灵选择器（模型优先，其次思考深度与权限模式）
    let mut lx = tb.x;
    let add_r = Rect::new(lx, tb.y + 1.0, 24.0, 24.0);
    draw_button(
        frame,
        p,
        add_r,
        card,
        hover == Some(AgentHit::ComposerAttachContext),
        false,
    );
    icons::plus(frame, center(add_r), 9.0, p.text_muted, add_r);
    app.hits
        .agent
        .push(add_r.intersect(rect), AgentHit::ComposerAttachContext);
    lx = add_r.right() + 4.0;

    let model_lbl = app.current_agent_model_label();
    lx = draw_ghost_selector(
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

    if let Some(eff) = app.current_agent_effort_label() {
        lx = draw_ghost_selector(
            app,
            frame,
            lx,
            tb.y + 2.0,
            right_limit - lx,
            &eff,
            p.text_dim,
            hover == Some(AgentHit::ComposerPickEffort),
            AgentHit::ComposerPickEffort,
            card,
        );
    }

    let mode_lbl = if app.agent.current_mode.is_empty() {
        "默认".to_string()
    } else {
        app.agent.current_mode.clone()
    };
    let mode_col = if mode_lbl == "yolo" || mode_lbl == "plan" {
        p.accent
    } else {
        p.text_dim
    };
    let _ = draw_ghost_selector(
        app,
        frame,
        lx,
        tb.y + 2.0,
        right_limit - lx,
        &mode_lbl,
        mode_col,
        hover == Some(AgentHit::ComposerPickMode),
        AgentHit::ComposerPickMode,
        card,
    );
}

/// 绘制无边框幽灵选择器（常态纯文字 + 迷你下拉箭头，仅悬停浮现柔色圆角背景，彻底消除胶囊堆叠感）。
#[allow(clippy::too_many_arguments)]
fn draw_ghost_selector(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    avail: f32,
    label: &str,
    ink: Color,
    hovered: bool,
    hit: AgentHit,
    clip: Rect,
) -> f32 {
    if avail < 44.0 {
        return x;
    }
    let p = &*app.palette;
    let max_text = (avail - 22.0).clamp(24.0, 148.0);
    let txt = truncate_end(frame, label, app.fonts.ui_small, max_text);
    let w = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 22.0;
    let r = Rect::new(x, y, w.min(avail), 22.0);
    if hovered {
        frame.rect_clipped(r, RADIUS_ROW, p.hover, clip);
    }
    ui_text_small(frame, app, r.x + 6.0, r, &txt, ink, r);
    icons::chevron(
        frame,
        (r.right() - 7.5, r.y + r.h / 2.0 + 0.5),
        5.0,
        Direction::Down,
        p.text_dim,
        r,
    );
    app.hits.agent.push(r.intersect(clip), hit);
    r.right() + 2.0
}

/// 在输入台正上方绘制 `/` `#` `@` 补全候选浮窗。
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
    let header_h = 26.0;
    let card_h = header_h + visible as f32 * row_h + 10.0;
    let card_w = (panel.w - 28.0).clamp(180.0, 500.0);
    let card_x = (panel.x + 14.0).min((panel.right() - card_w - 14.0).max(panel.x + 8.0));
    let card_y = (composer_rect.y - card_h - 6.0).max(panel.y + 42.0);
    let card = Rect::new(card_x, card_y, card_w, card_h);

    draw_card(frame, p, card, RADIUS_POPUP + 2.0, p.popup_bg);
    app.hits.agent.completion_card = Some(card);

    let head = Rect::new(card.x + 12.0, card.y + 4.0, card.w - 24.0, 20.0);
    let kind_lbl = match menu.kind {
        winc_agent::completion::CompletionKind::Command => "命令",
        winc_agent::completion::CompletionKind::Skill => "技能",
        winc_agent::completion::CompletionKind::File => "工作区文件",
    };
    ui_text_small(frame, app, head.x, head, kind_lbl, p.text_dim, card);
    ui::draw_keycap_pill(app, frame, head.right(), head.y + 10.0, "Tab / Enter", card);

    let selected = app
        .agent
        .completion_selected
        .min(menu.items.len().saturating_sub(1));
    let scroll = selected.saturating_sub(visible.saturating_sub(1));
    let items: Vec<(String, String)> = menu
        .items
        .iter()
        .skip(scroll)
        .take(visible)
        .map(|it| (it.label.clone(), it.description.clone()))
        .collect();

    let mut y = card.y + header_h + 2.0;
    for (offset, (label, detail)) in items.iter().enumerate() {
        let idx = scroll + offset;
        let row = Rect::new(card.x + 6.0, y, card.w - 12.0, row_h - 2.0);
        let hit = AgentHit::CompletionItem(idx);
        let is_sel = idx == selected;
        if is_sel {
            frame.rect_clipped(row, RADIUS_ROW, p.selected, card);
        } else if hover == Some(hit) {
            frame.rect_clipped(row, RADIUS_ROW, p.hover, card);
        }

        let lw = frame.measure(Font::ui(app.fonts.ui_small), label);
        ui_text_small(
            frame,
            app,
            row.x + 8.0,
            row,
            label,
            if is_sel { p.text } else { p.accent },
            row,
        );
        if !detail.is_empty() {
            let dx = row.x + 16.0 + lw;
            let dw = (row.right() - dx - 8.0).max(0.0);
            if dw > 24.0 {
                let det = truncate_end(frame, detail, app.fonts.ui_small, dw);
                ui_text_small(frame, app, dx, row, &det, p.text_dim, row);
            }
        }
        app.hits.agent.push(row, hit);
        y += row_h;
    }
}
