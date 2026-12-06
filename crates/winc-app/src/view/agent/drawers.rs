//! Agent 粘性交互抽屉渲染（位于时间线与底部输入器之间）：
//! 1. 权限审批抽屉：柔和投影 + 警示描边 + 真实警示图标与分色审批按钮
//! 2. `ask_user` 多题 Elicitation 交互表单：真实复选框、题号步进器与辅助补充输入

use cpui_render::{Frame, Rect};
use winc_agent::acp::ElicitationFieldKind;

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::{RADIUS_BAR, RADIUS_ROW};
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, field_box, truncate_end,
    ui_text, ui_text_small,
};

/// 估算当前激活抽屉需要占据的高度（无抽屉时返回 `0.0`）。
pub(super) fn measure_drawer_height(app: &App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let inner_w = (panel_w - 48.0).max(60.0);
    if let Some(perm) = &app.agent.permission {
        let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w)
            .len()
            .min(3);
        let inline_btns = perm.req.options.len() <= 3 && panel_w >= 280.0;
        let btn_rows = if inline_btns {
            1
        } else {
            perm.req.options.len().clamp(1, 4)
        };
        return (66.0 + title_lines as f32 * 17.0 + btn_rows as f32 * 30.0).min(240.0);
    }
    if let Some(el) = &app.agent.elicitation {
        let opt_count = el
            .current_field()
            .map_or(0, |f| match &f.kind {
                ElicitationFieldKind::SingleSelect(opts)
                | ElicitationFieldKind::MultiSelect { options: opts, .. } => opts.len().min(4),
                ElicitationFieldKind::Boolean { .. } => 2,
                _ => 0,
            });
        return (112.0 + opt_count as f32 * 28.0).min(300.0);
    }
    0.0
}

/// 在给定矩形 `rect` 中绘制当前激活的粘性抽屉。
pub(super) fn draw_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.h <= 4.0 {
        return;
    }
    if app.agent.permission.is_some() {
        draw_permission_drawer(app, frame, rect);
    } else if app.agent.elicitation.is_some() {
        draw_elicitation_drawer(app, frame, rect);
    }
}

fn draw_permission_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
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
        rect.h - 8.0,
    );
    ui::draw_elevated_card(
        frame,
        card,
        RADIUS_BAR,
        ui::hairline(p),
        ui::elevated_surface(p),
        p.shadow,
        rect,
    );

    let Some(perm) = app.agent.permission.as_ref() else {
        return;
    };
    let mut y = card.y + 10.0;
    let head = Rect::new(card.x + 12.0, y, (card.w - 24.0).max(20.0), 20.0);
    let hcy = head.y + head.h / 2.0;
    icons::warning(frame, (head.x + 6.0, hcy), p.warning, card);
    let badge = perm
        .req
        .audit_escalation
        .as_ref()
        .map(|e| e.kind.drawer_badge())
        .unwrap_or("需要授权确认");
    let hx = ui_text(frame, app, head.x + 18.0, head, badge, p.warning, card);
    if !perm.req.kind.is_empty() {
        ui::draw_pill_badge(
            app,
            frame,
            hx + 8.0,
            hcy,
            &perm.req.kind,
            p.selected_inactive,
            Some(p.separator),
            p.text_muted,
            card,
        );
    }
    y += 24.0;

    let inner_w = (card.w - 24.0).max(40.0);
    let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w);
    for line in title_lines.iter().take(3) {
        ui_text_small(
            frame,
            app,
            card.x + 12.0,
            Rect::new(card.x + 12.0, y, inner_w, 17.0),
            line,
            p.text,
            card,
        );
        y += 17.0;
    }
    y += 8.0;

    let opt_count = perm.req.options.len().min(4);
    let inline_btns = opt_count <= 3 && rect.w >= 280.0 && opt_count > 0;
    if inline_btns {
        let gap = 8.0;
        let btn_w = ((inner_w - gap * (opt_count as f32 - 1.0)) / opt_count as f32).max(48.0);
        for (idx, opt) in perm.req.options.iter().take(opt_count).enumerate() {
            let btn = Rect::new(card.x + 12.0 + idx as f32 * (btn_w + gap), y, btn_w, 26.0);
            let hit = AgentHit::PermissionOption(idx);
            let selected = perm.selected_idx == idx;
            let kind_low = opt.kind.to_ascii_lowercase();
            let role = if kind_low.contains("allow") || idx == 0 {
                ButtonRole::Primary
            } else if kind_low.contains("reject") || kind_low.contains("deny") {
                ButtonRole::Destructive
            } else {
                ButtonRole::Normal
            };
            draw_action_button(
                app,
                frame,
                btn,
                &opt.name,
                role,
                true,
                hover == Some(hit) || selected,
            );
            app.hits.agent.push(btn.intersect(rect), hit);
        }
    } else {
        for (idx, opt) in perm.req.options.iter().take(4).enumerate() {
            if y + 26.0 > card.bottom() - 4.0 {
                break;
            }
            let btn = Rect::new(card.x + 12.0, y, inner_w, 26.0);
            let hit = AgentHit::PermissionOption(idx);
            let selected = perm.selected_idx == idx;
            let kind_low = opt.kind.to_ascii_lowercase();
            let role = if kind_low.contains("allow") || idx == 0 {
                ButtonRole::Primary
            } else if kind_low.contains("reject") || kind_low.contains("deny") {
                ButtonRole::Destructive
            } else {
                ButtonRole::Normal
            };
            let label = format!("{}. {}", idx + 1, opt.name);
            draw_action_button(
                app,
                frame,
                btn,
                &label,
                role,
                true,
                hover == Some(hit) || selected,
            );
            app.hits.agent.push(btn.intersect(rect), hit);
            y += 30.0;
        }
    }
}

fn draw_elicitation_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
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
        rect.h - 8.0,
    );
    ui::draw_elevated_card(
        frame,
        card,
        RADIUS_BAR,
        ui::hairline(p),
        ui::elevated_surface(p),
        p.shadow,
        rect,
    );

    let (field_idx, total_fields, title_txt, options_list, selections, editing_custom) = {
        let Some(el) = app.agent.elicitation.as_ref() else {
            return;
        };
        let total = el.req.fields.len().max(1);
        let Some(field) = el.current_field() else {
            return;
        };
        let opts: Vec<String> = match &field.kind {
            ElicitationFieldKind::SingleSelect(list)
            | ElicitationFieldKind::MultiSelect { options: list, .. } => {
                list.iter().take(4).map(|o| o.label.clone()).collect()
            }
            ElicitationFieldKind::Boolean { .. } => vec!["是 (True)".into(), "否 (False)".into()],
            _ => Vec::new(),
        };
        let selected = el
            .selections
            .get(el.field_index)
            .cloned()
            .unwrap_or_default();
        (
            el.field_index,
            total,
            field.title.clone(),
            opts,
            selected,
            el.editing_custom,
        )
    };

    let mut y = card.y + 10.0;
    let top_row = Rect::new(card.x + 12.0, y, (card.w - 24.0).max(30.0), 20.0);
    let step_badge = format!("第 {} / {} 题", field_idx + 1, total_fields);
    ui::draw_pill_badge(
        app,
        frame,
        top_row.x,
        top_row.y + 10.0,
        &step_badge,
        ui::tinted_surface(p.group_bg, p.accent, 0.14),
        None,
        p.accent,
        card,
    );
    if total_fields > 1 {
        let prev = Rect::new(top_row.right() - 82.0, top_row.y, 38.0, 20.0);
        let next = Rect::new(top_row.right() - 40.0, top_row.y, 40.0, 20.0);
        draw_button(
            frame,
            p,
            prev,
            card,
            hover == Some(AgentHit::ElicitationPrev),
            false,
        );
        ui_text_small(frame, app, prev.x + 6.0, prev, "上题", p.text_muted, card);
        app.hits
            .agent
            .push(prev.intersect(rect), AgentHit::ElicitationPrev);

        draw_button(
            frame,
            p,
            next,
            card,
            hover == Some(AgentHit::ElicitationNext),
            false,
        );
        ui_text_small(frame, app, next.x + 6.0, next, "下题", p.text_muted, card);
        app.hits
            .agent
            .push(next.intersect(rect), AgentHit::ElicitationNext);
    }
    y += 24.0;

    let q_row = Rect::new(card.x + 12.0, y, (card.w - 24.0).max(30.0), 20.0);
    let q_str = truncate_end(frame, &title_txt, app.fonts.ui, q_row.w);
    ui_text(frame, app, q_row.x, q_row, &q_str, p.text, card);
    y += 24.0;

    for (idx, opt_label) in options_list.iter().enumerate() {
        let row = Rect::new(card.x + 12.0, y, (card.w - 24.0).max(30.0), 24.0);
        let hit = AgentHit::ElicitationOption(idx);
        let chosen = selections.contains(&idx);
        if chosen {
            ui::draw_bordered_card(frame, row, RADIUS_ROW, p.accent.alpha(0.45), p.selected, card);
        } else {
            draw_button(frame, p, row, card, hover == Some(hit), false);
        }
        icons::checkbox(
            frame,
            (row.x + 12.0, row.y + row.h / 2.0),
            chosen.then_some(true),
            p.accent,
            p.text_dim.alpha(0.65),
            p.text_on_accent,
            card,
        );
        let line = truncate_end(frame, opt_label, app.fonts.ui_small, row.w - 30.0);
        ui_text_small(frame, app, row.x + 24.0, row, &line, p.text, card);
        app.hits.agent.push(row.intersect(rect), hit);
        y += 27.0;
    }

    let footer_y = (card.bottom() - 34.0).max(y + 4.0);
    let submit_w = 56.0;
    let cancel_w = 52.0;
    let input_w = (card.w - 24.0 - submit_w - cancel_w - 14.0).max(60.0);
    let input_box = Rect::new(card.x + 12.0, footer_y, input_w, 26.0);
    let focused_input = app.focus == Focus::AgentModal && editing_custom;
    field_box(app, frame, input_box, ui::elevated_surface(p), focused_input, false);
    if let Some(mut el) = app.agent.elicitation.take() {
        if let Some(tf) = el.custom_inputs.get_mut(el.field_index) {
            let caret = draw_bar_field(
                app,
                frame,
                input_box.inset(8.0, 0.0),
                tf,
                "其他补充说明…",
                focused_input,
            );
            if focused_input {
                app.ime.cursor = caret;
            }
        }
        app.agent.elicitation = Some(el);
    }
    app.hits
        .agent
        .push(input_box.intersect(rect), AgentHit::ElicitationCustomInput);

    let submit_r = Rect::new(input_box.right() + 7.0, footer_y, submit_w, 26.0);
    let cancel_r = Rect::new(submit_r.right() + 7.0, footer_y, cancel_w, 26.0);
    draw_action_button(
        app,
        frame,
        submit_r,
        "提交",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::ElicitationSubmit),
    );
    app.hits
        .agent
        .push(submit_r.intersect(rect), AgentHit::ElicitationSubmit);
    draw_action_button(
        app,
        frame,
        cancel_r,
        "取消",
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::ElicitationCancel),
    );
    app.hits
        .agent
        .push(cancel_r.intersect(rect), AgentHit::ElicitationCancel);
}
