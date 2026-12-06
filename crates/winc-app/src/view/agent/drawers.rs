//! Agent 粘性交互抽屉渲染（位于时间线与底部输入器之间）：
//! 1. 权限审批抽屉（支持 Jev 审计降级原因标识与快捷审批按钮）
//! 2. `ask_user` 多题 Elicitation 交互表单（单选 / 多选 / 自定义输入框与步进导航）

use cpui_render::{Frame, Rect};
use winc_agent::acp::ElicitationFieldKind;

use super::markdown::wrap_text_lines;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::theme::RADIUS_ROW;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, field_box, truncate_end,
    ui_text, ui_text_small,
};

/// 估算当前激活抽屉需要占据的高度（无抽屉时返回 `0.0`）。
pub(super) fn measure_drawer_height(app: &App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let inner_w = (panel_w - 40.0).max(60.0);
    if let Some(perm) = &app.agent.permission {
        let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w)
            .len()
            .min(3);
        let btn_rows = perm.req.options.len().clamp(1, 4);
        return (56.0 + title_lines as f32 * 16.0 + btn_rows as f32 * 28.0).min(240.0);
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
        return (104.0 + opt_count as f32 * 26.0).min(290.0);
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
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let card = Rect::new(rect.x + 10.0, rect.y + 4.0, (rect.w - 20.0).max(40.0), rect.h - 8.0);
    frame.rect_clipped(card, RADIUS_ROW + 3.0, p.warning.alpha(0.18), rect);
    frame.rect_clipped(card.inset(1.0, 1.0), RADIUS_ROW + 2.0, p.group_bg, rect);

    let Some(perm) = app.agent.permission.as_ref() else {
        return;
    };
    let mut y = card.y + 8.0;
    let head = Rect::new(card.x + 10.0, y, (card.w - 20.0).max(20.0), 20.0);
    let badge = perm
        .req
        .audit_escalation
        .as_ref()
        .map(|e| e.kind.drawer_badge())
        .unwrap_or("需要授权执行");
    let hx = ui_text(frame, app, head.x, head, badge, p.warning, card);
    if !perm.req.kind.is_empty() {
        let kind_lbl = format!("[{}]", perm.req.kind);
        ui_text_small(frame, app, hx + 8.0, head, &kind_lbl, p.text_dim, card);
    }
    y += 22.0;

    let inner_w = (card.w - 20.0).max(40.0);
    let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w);
    for line in title_lines.iter().take(3) {
        ui_text_small(
            frame,
            app,
            card.x + 10.0,
            Rect::new(card.x + 10.0, y, inner_w, 16.0),
            line,
            p.text,
            card,
        );
        y += 16.0;
    }
    y += 6.0;

    for (idx, opt) in perm.req.options.iter().take(4).enumerate() {
        if y + 24.0 > card.bottom() - 4.0 {
            break;
        }
        let btn = Rect::new(card.x + 10.0, y, inner_w, 24.0);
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
        y += 28.0;
    }
}

fn draw_elicitation_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let card = Rect::new(rect.x + 10.0, rect.y + 4.0, (rect.w - 20.0).max(40.0), rect.h - 8.0);
    frame.rect_clipped(card, RADIUS_ROW + 3.0, p.accent.alpha(0.25), rect);
    frame.rect_clipped(card.inset(1.0, 1.0), RADIUS_ROW + 2.0, p.group_bg, rect);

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

    let mut y = card.y + 8.0;
    let top_row = Rect::new(card.x + 10.0, y, (card.w - 20.0).max(30.0), 20.0);
    let hdr = format!("需要你协助补充 ({}/{})", field_idx + 1, total_fields);
    ui_text_small(frame, app, top_row.x, top_row, &hdr, p.accent, card);
    if total_fields > 1 {
        let prev = Rect::new(top_row.right() - 78.0, top_row.y, 36.0, 18.0);
        let next = Rect::new(top_row.right() - 38.0, top_row.y, 38.0, 18.0);
        draw_button(frame, p, prev, card, hover == Some(AgentHit::ElicitationPrev), false);
        ui_text_small(frame, app, prev.x + 4.0, prev, "上题", p.text_muted, card);
        app.hits.agent.push(prev.intersect(rect), AgentHit::ElicitationPrev);

        draw_button(frame, p, next, card, hover == Some(AgentHit::ElicitationNext), false);
        ui_text_small(frame, app, next.x + 4.0, next, "下题", p.text_muted, card);
        app.hits.agent.push(next.intersect(rect), AgentHit::ElicitationNext);
    }
    y += 22.0;

    let q_row = Rect::new(card.x + 10.0, y, (card.w - 20.0).max(30.0), 18.0);
    let q_str = truncate_end(frame, &title_txt, app.fonts.ui, q_row.w);
    ui_text(frame, app, q_row.x, q_row, &q_str, p.text, card);
    y += 22.0;

    for (idx, opt_label) in options_list.iter().enumerate() {
        let row = Rect::new(card.x + 10.0, y, (card.w - 20.0).max(30.0), 22.0);
        let hit = AgentHit::ElicitationOption(idx);
        let chosen = selections.contains(&idx);
        draw_button(frame, p, row, card, hover == Some(hit), chosen);
        let prefix = if chosen { "[x] " } else { "[ ] " };
        let raw_opt = format!("{prefix}{opt_label}");
        let line = truncate_end(frame, &raw_opt, app.fonts.ui_small, row.w - 12.0);
        ui_text_small(frame, app, row.x + 6.0, row, &line, p.text, card);
        app.hits.agent.push(row.intersect(rect), hit);
        y += 25.0;
    }

    // 自定义输入槽与提交/取消行
    let footer_y = (card.bottom() - 30.0).max(y + 4.0);
    let submit_w = 56.0;
    let cancel_w = 52.0;
    let input_w = (card.w - 24.0 - submit_w - cancel_w - 12.0).max(60.0);
    let input_box = Rect::new(card.x + 10.0, footer_y, input_w, 24.0);
    let focused_input = app.focus == Focus::AgentModal && editing_custom;
    field_box(app, frame, input_box, p.group_bg, focused_input, false);
    if let Some(mut el) = app.agent.elicitation.take() {
        if let Some(tf) = el.custom_inputs.get_mut(el.field_index) {
            let caret = draw_bar_field(
                app,
                frame,
                input_box.inset(6.0, 0.0),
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

    let submit_r = Rect::new(input_box.right() + 6.0, footer_y, submit_w, 24.0);
    let cancel_r = Rect::new(submit_r.right() + 6.0, footer_y, cancel_w, 24.0);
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
