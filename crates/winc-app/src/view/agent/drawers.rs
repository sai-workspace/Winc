//! 【Winc Agent】【粘性交互抽屉】位于居中时间线与悬浮输入台之间，宽度与输入台严格对齐：
//! 1. 权限审批抽屉：14px 浮起卡片 + 细描边 + 警示标识与清晰语义动作按钮；
//! 2. `ask_user` 多题 Elicitation 交互表单：中性圆角选中态、题号步进器与补充输入框。

use cpui_render::{Frame, Rect};
use winc_agent::acp::ElicitationFieldKind;

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, field_box, truncate_end,
    ui_text, ui_text_small,
};

/// 估算当前激活抽屉需要占据的高度（无抽屉时返回 `0.0`）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel_w`: 主工作区宽度
///
/// 返回:
/// - 抽屉区域逻辑高度
pub(super) fn measure_drawer_height(app: &App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let (_, col_w) = ui::column_span(Rect::new(0.0, 0.0, panel_w, 100.0), 14.0);
    let inner_w = (col_w - 28.0).max(60.0);
    if let Some(perm) = &app.agent.permission {
        let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w)
            .len()
            .min(3);
        let inline_btns = perm.req.options.len() <= 3 && col_w >= 260.0;
        let btn_rows = if inline_btns {
            1
        } else {
            perm.req.options.len().clamp(1, 4)
        };
        return (68.0 + title_lines as f32 * 18.0 + btn_rows as f32 * 30.0).min(244.0);
    }
    if let Some(el) = &app.agent.elicitation {
        let opt_count = el.current_field().map_or(0, |f| match &f.kind {
            ElicitationFieldKind::SingleSelect(opts)
            | ElicitationFieldKind::MultiSelect { options: opts, .. } => opts.len().min(4),
            ElicitationFieldKind::Boolean { .. } => 2,
            _ => 0,
        });
        return (114.0 + opt_count as f32 * 28.0).min(304.0);
    }
    0.0
}

/// 在给定矩形 `rect` 中绘制当前激活的粘性抽屉。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 抽屉可用区域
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
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let card = Rect::new(col_x, rect.y + 4.0, col_w, rect.h - 8.0);
    ui::draw_elevated_card(
        frame,
        card,
        ui::RADIUS_PANEL,
        ui::hairline(p),
        ui::elevated_surface(p),
        p.shadow,
        rect,
    );

    let Some(perm) = app.agent.permission.as_ref() else {
        return;
    };
    let mut y = card.y + 11.0;
    let head = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(20.0), 20.0);
    let hcy = head.y + head.h / 2.0;
    icons::warning(frame, (head.x + 6.0, hcy), p.warning, card);
    let badge = perm
        .req
        .audit_escalation
        .as_ref()
        .map(|e| e.kind.drawer_badge())
        .unwrap_or("需要授权确认");
    let hx = ui_text(frame, app, head.x + 18.0, head, badge, p.text, card);
    if !perm.req.kind.is_empty() {
        ui::draw_pill_badge(
            app,
            frame,
            hx + 8.0,
            hcy,
            &perm.req.kind,
            ui::soft_surface(p),
            Some(ui::soft_divider(p)),
            p.text_muted,
            card,
        );
    }
    y += 24.0;

    let inner_w = (card.w - 28.0).max(40.0);
    let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w);
    for line in title_lines.iter().take(3) {
        ui_text_small(
            frame,
            app,
            card.x + 14.0,
            Rect::new(card.x + 14.0, y, inner_w, 18.0),
            line,
            p.text_muted,
            card,
        );
        y += 18.0;
    }
    y += 8.0;

    let opt_count = perm.req.options.len().min(4);
    let inline_btns = opt_count <= 3 && col_w >= 260.0 && opt_count > 0;
    if inline_btns {
        let gap = 8.0;
        let btn_w = ((inner_w - gap * (opt_count as f32 - 1.0)) / opt_count as f32).max(48.0);
        for (idx, opt) in perm.req.options.iter().take(opt_count).enumerate() {
            let btn = Rect::new(card.x + 14.0 + idx as f32 * (btn_w + gap), y, btn_w, 27.0);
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
            let btn = Rect::new(card.x + 14.0, y, inner_w, 26.0);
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
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let card = Rect::new(col_x, rect.y + 4.0, col_w, rect.h - 8.0);
    let fill = ui::elevated_surface(p);
    ui::draw_elevated_card(
        frame,
        card,
        ui::RADIUS_PANEL,
        ui::hairline(p),
        fill,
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

    let mut y = card.y + 11.0;
    let top_row = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(30.0), 20.0);
    let step_badge = format!("第 {} / {} 题", field_idx + 1, total_fields);
    ui::draw_pill_badge(
        app,
        frame,
        top_row.x,
        top_row.y + 10.0,
        &step_badge,
        ui::soft_surface(p),
        Some(ui::soft_divider(p)),
        p.text_muted,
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

    let q_row = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(30.0), 20.0);
    let q_str = truncate_end(frame, &title_txt, app.fonts.ui, q_row.w);
    ui_text(frame, app, q_row.x, q_row, &q_str, p.text, card);
    y += 24.0;

    for (idx, opt_label) in options_list.iter().enumerate() {
        let row = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(30.0), 25.0);
        let hit = AgentHit::ElicitationOption(idx);
        let chosen = selections.contains(&idx);
        if chosen {
            frame.rect_clipped(row, RADIUS_ROW + 2.0, ui::neutral_selected(p, fill), card);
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
        y += 28.0;
    }

    let footer_y = (card.bottom() - 35.0).max(y + 4.0);
    let submit_w = 56.0;
    let cancel_w = 52.0;
    let input_w = (card.w - 28.0 - submit_w - cancel_w - 14.0).max(60.0);
    let input_box = Rect::new(card.x + 14.0, footer_y, input_w, 26.0);
    let focused_input = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && editing_custom;
    field_box(app, frame, input_box, fill, focused_input, false);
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
