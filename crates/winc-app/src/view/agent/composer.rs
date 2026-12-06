//! 【Winc Agent】【居中悬浮输入台】参考 Synara 悬浮输入卡片与补全浮窗设计：
//! - 卡片宽度与上方居中阅读列严格对齐，采用 16px 圆角、纯净浮起底色、1px 极细描边与轻柔外投影；
//! - 底部工具栏采用 Synara 左右均衡排布：左侧 `+` 与带盾牌/警示标的权限模式触发器；
//!   右侧依次排布环形上下文进度环、模型与思考深度选择器、高对比 28px 圆形发送/停止键；
//! - 补全浮窗支持前置语义图标、中性 10px 选中胶囊与右对齐命令提示。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{
    AREA_LINE, center, draw_area_field, draw_card, draw_file_icon, truncate_end, ui_text_small,
    wrap_area_field,
};

/// 依据输入行数与上下文胶囊计算居中悬浮输入台整体高度。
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
    let text_w = (col_w - 30.0).max(60.0);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let focused = app.focus == Focus::AgentComposer;
    let wrap = wrap_area_field(app, frame, text_w, &mut composer, focused);
    let lines = wrap.lines().clamp(1, 5);
    app.agent.composer = composer;

    let has_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || app.active_editor_context_badge().is_some();
    let chips_h = if has_chips { 28.0 } else { 0.0 };
    28.0 + chips_h + lines as f32 * AREA_LINE + 40.0
}

/// 在面板底部 `rect` 绘制居中悬浮圆角输入台。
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

    // 1. 与时间线共用居中阅读列宽，底部留出 12px 呼吸间距形成纯净悬浮感
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let card = Rect::new(col_x, rect.y + 4.0, col_w, (rect.h - 16.0).max(58.0));
    let focused = app.focus == Focus::AgentComposer;
    let fill = ui::composer_surface(p);
    let border = if focused { p.border } else { ui::hairline(p) };
    ui::draw_elevated_card(frame, card, ui::RADIUS_COMPOSER, border, fill, p.shadow, rect);
    app.hits.agent.composer_card = Some(card);
    let open_picker = match app.agent.modal.as_ref() {
        Some(AgentModal::Picker(pk)) => Some(pk.kind),
        _ => None,
    };

    let mut y = card.y + 11.0;

    // 2. 顶部轻量化上下文芯片条（仅当存在当前文件/手工附加/截图时显示）
    let active_badge = app.active_editor_context_badge();
    let show_chips = !app.agent.attached_contexts.is_empty()
        || !app.agent.attached_images.is_empty()
        || active_badge.is_some();
    if show_chips {
        let mut cx = card.x + 13.0;
        let chip_y = y;

        if let Some((badge, diag_count)) = active_badge {
            let text = if diag_count > 0 {
                format!("{badge} · {diag_count}")
            } else {
                badge.clone()
            };
            let max_w = (card.right() - cx - 13.0).min(196.0);
            if max_w > 54.0 {
                let txt = truncate_end(frame, &text, app.fonts.ui_small, max_w - 30.0);
                let bw = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 30.0;
                let auto_r = Rect::new(cx, chip_y, bw, 21.0);
                let on = app.agent.auto_attach_active;
                let chip_bg = if hover == Some(AgentHit::ComposerToggleAutoAttach) {
                    p.hover
                } else if on {
                    ui::soft_surface(p)
                } else {
                    fill
                };
                ui::draw_bordered_card(
                    frame,
                    auto_r,
                    auto_r.h / 2.0,
                    ui::soft_divider(p),
                    chip_bg,
                    card,
                );
                let icon_name = badge.split(':').next().unwrap_or(&badge);
                let f_end = draw_file_icon(
                    frame,
                    p,
                    (auto_r.x + 8.0, auto_r.y + 10.5),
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
            let avail = card.right() - cx - 13.0;
            if avail < 52.0 {
                break;
            }
            let lbl = truncate_end(
                frame,
                &ctx.label,
                app.fonts.ui_small,
                (avail - 24.0).min(118.0),
            );
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 24.0;
            let cr = Rect::new(cx, chip_y, w, 21.0);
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
                .push(cr.intersect(rect), AgentHit::ComposerRemoveContext(idx));
            cx = cr.right() + 5.0;
        }

        for (idx, img) in app.agent.attached_images.iter().enumerate() {
            let avail = card.right() - cx - 13.0;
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
                (avail - 24.0).min(108.0),
            );
            let w = frame.measure(Font::ui(app.fonts.ui_small), &lbl) + 24.0;
            let ir = Rect::new(cx, chip_y, w, 21.0);
            ui::draw_bordered_card(
                frame,
                ir,
                ir.h / 2.0,
                p.accent.alpha(0.28),
                ui::tinted_surface(fill, p.accent, 0.08),
                card,
            );
            ui_text_small(frame, app, ir.x + 8.0, ir, &lbl, p.accent, card);
            icons::close(frame, (ir.right() - 9.0, ir.y + 10.5), 5.2, p.text_dim, card);
            app.hits
                .agent
                .push(ir.intersect(rect), AgentHit::ComposerRemoveImage(idx));
            cx = ir.right() + 5.0;
        }

        y += 28.0;
    }

    // 3. 舒展留白的多行对话输入区
    let toolbar_h = 38.0;
    let area_h = (card.bottom() - toolbar_h - 4.0 - y).max(AREA_LINE);
    let area = Rect::new(card.x + 15.0, y, (card.w - 30.0).max(40.0), area_h);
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

    // 4. Synara 风格底部工具栏：左侧（+ 附件 + 权限模式）；右侧（上下文圆环 + 模型/深度 + 28px 圆形发送键）
    let tb = Rect::new(
        card.x + 11.0,
        card.bottom() - toolbar_h + 2.0,
        (card.w - 22.0).max(40.0),
        28.0,
    );
    let tb_cy = tb.y + tb.h / 2.0;
    let send_size = 28.0;
    let send_r = Rect::new(tb.right() - send_size, tb.y, send_size, send_size);
    let mut right_cursor = send_r.x - 8.0;

    // 4.1 最右侧高对比圆形发送 / 停止键（带细腻悬停明度反馈）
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

    // 4.2 左侧 `+` 圆形幽灵键与权限模式触发器（先定左侧安全边界，防止窄停靠挤压）
    let mut left_cursor = tb.x;
    let add_r = Rect::new(left_cursor, tb.y + 1.0, 26.0, 26.0);
    let add_hov = hover == Some(AgentHit::ComposerAttachContext);
    if add_hov {
        frame.rect_clipped(add_r, 13.0, p.hover, card);
    }
    icons::plus(
        frame,
        center(add_r),
        9.2,
        if add_hov { p.text } else { p.text_muted },
        add_r,
    );
    app.hits
        .agent
        .push(add_r.intersect(rect), AgentHit::ComposerAttachContext);
    left_cursor = add_r.right() + 4.0;

    let mode_raw = if app.agent.current_mode.is_empty() {
        "default".to_string()
    } else {
        app.agent.current_mode.clone()
    };
    let mode_elevated = mode_raw.eq_ignore_ascii_case("yolo")
        || mode_raw.eq_ignore_ascii_case("full")
        || mode_raw.eq_ignore_ascii_case("bypass");
    let mode_label = match mode_raw.as_str() {
        "default" => "默认审批",
        "yolo" => "完全放行",
        "plan" => "规划模式",
        "accept-edits" => "自动接受修改",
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

    // 4.3 右侧思考深度（仅在宽度充裕时展示，避免窄停靠过度截断模型名）+ 模型名称触发器
    let mut drew_effort = false;
    if let Some(eff) = app.current_agent_effort_label() {
        let avail = right_cursor - left_cursor;
        if avail >= 122.0 {
            let eff_hov = hover == Some(AgentHit::ComposerPickEffort)
                || open_picker == Some(AgentPickerKind::Effort);
            let txt = truncate_end(frame, &eff, app.fonts.ui_small, 56.0);
            let ew = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 20.0;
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
            icons::chevron(
                frame,
                (er.right() - 7.0, tb_cy + 0.5),
                4.8,
                Direction::Down,
                p.text_dim,
                er,
            );
            app.hits
                .agent
                .push(er.intersect(rect), AgentHit::ComposerPickEffort);
            right_cursor = er.x - 2.0;
            drew_effort = true;
        }
    }

    let model_lbl = app.current_agent_model_label();
    let model_avail = right_cursor - left_cursor;
    if model_avail >= 48.0 {
        let model_hov = hover == Some(AgentHit::ComposerPickModel)
            || open_picker == Some(AgentPickerKind::Model)
            || open_picker == Some(AgentPickerKind::Backend);
        let show_chevron = !drew_effort;
        let extra = if show_chevron { 34.0 } else { 24.0 };
        let max_text = (model_avail - extra).clamp(24.0, 172.0);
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

    // 4.4 Synara 标志性环形上下文进度环（带悬停胶囊、精确 Token 提示与点击弹窗反馈）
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

/// 在输入台正上方绘制 Synara 风格 `/` `#` `@` 补全候选浮窗。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel`: 主工作区矩形
/// - `composer_rect`: 底部输入台矩形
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

    let (col_x, col_w) = ui::column_span(panel, 14.0);
    let visible = menu.items.len().min(8);
    let row_h = 30.0;
    let header_h = 26.0;
    let card_h = header_h + visible as f32 * row_h + 10.0;
    let card_w = col_w.clamp(180.0, 560.0);
    let card_x = col_x;
    let card_y = (composer_rect.y - card_h - 4.0).max(panel.y + 42.0);
    let card = Rect::new(card_x, card_y, card_w, card_h);

    draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
    app.hits.agent.completion_card = Some(card);

    let head = Rect::new(card.x + 14.0, card.y + 5.0, card.w - 28.0, 20.0);
    let kind_lbl = match menu.kind {
        winc_agent::completion::CompletionKind::Command => "内置命令",
        winc_agent::completion::CompletionKind::Skill => "技能",
        winc_agent::completion::CompletionKind::File => "工作区文件",
    };
    let selected = app
        .agent
        .completion_selected
        .min(menu.items.len().saturating_sub(1));
    let head_lbl = if menu.items.len() > visible {
        format!("{kind_lbl} · {}/{}", selected + 1, menu.items.len())
    } else {
        kind_lbl.to_owned()
    };
    ui_text_small(frame, app, head.x, head, &head_lbl, p.text_dim, card);
    ui::draw_keycap_pill(app, frame, head.right(), head.y + 10.0, "Tab / Enter", card);

    let scroll = selected.saturating_sub(visible.saturating_sub(1));
    let items: Vec<(String, String)> = menu
        .items
        .iter()
        .skip(scroll)
        .take(visible)
        .map(|it| (it.label.clone(), it.description.clone()))
        .collect();
    let kind = menu.kind;

    let mut y = card.y + header_h + 2.0;
    for (offset, (label, detail)) in items.iter().enumerate() {
        let idx = scroll + offset;
        let row = Rect::new(card.x + 6.0, y, card.w - 12.0, row_h - 2.0);
        let hit = AgentHit::CompletionItem(idx);
        let is_sel = idx == selected;
        if is_sel {
            frame.rect_clipped(
                row,
                RADIUS_ROW + 4.0,
                ui::neutral_selected(p, p.popup_bg),
                card,
            );
        } else if hover == Some(hit) {
            frame.rect_clipped(row, RADIUS_ROW + 4.0, p.hover, card);
        }

        let rcy = row.y + row.h / 2.0;
        let icon_col = if is_sel { p.text } else { p.text_dim };
        let text_start = match kind {
            winc_agent::completion::CompletionKind::Command => {
                agent_icons::slash_mark(frame, (row.x + 13.0, rcy), icon_col, row);
                row.x + 24.0
            }
            winc_agent::completion::CompletionKind::Skill => {
                icons::sparkle(frame, (row.x + 13.0, rcy), icon_col, row);
                row.x + 24.0
            }
            winc_agent::completion::CompletionKind::File => {
                draw_file_icon(frame, p, (row.x + 10.0, rcy), label, row) + 6.0
            }
        };

        // 命令项右侧展示静谧 `/cmd` 提示（参考 Synara 暗色斜杠弹窗）
        let mut right_edge = row.right() - 10.0;
        if kind == winc_agent::completion::CompletionKind::Command && row.w >= 260.0 {
            let hint_w = frame.measure(Font::ui(app.fonts.ui_small), label);
            let hx = right_edge - hint_w;
            if hx > text_start + 90.0 {
                ui_text_small(frame, app, hx, row, label, p.text_dim, row);
                right_edge = hx - 12.0;
            }
        }

        let display_name = if kind == winc_agent::completion::CompletionKind::Command {
            label.trim_start_matches('/')
        } else {
            label.as_str()
        };
        let lw = frame.measure(Font::ui(app.fonts.ui_small), display_name);
        let title_col = p.text;
        ui_text_small(frame, app, text_start, row, display_name, title_col, row);

        if !detail.is_empty() {
            let dx = text_start + lw + 10.0;
            let dw = (right_edge - dx).max(0.0);
            if dw > 24.0 {
                let det = truncate_end(frame, detail, app.fonts.ui_small, dw);
                ui_text_small(frame, app, dx, row, &det, p.text_dim, row);
            }
        }
        app.hits.agent.push(row, hit);
        y += row_h;
    }
}
