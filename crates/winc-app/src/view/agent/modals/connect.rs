//! `/connect` 供应商接入向导模态界面（预设选择 -> 参数与协议编辑 -> 异步模型拉取 -> 模型多选保存）。

use cpui_render::{Frame, Rect};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::connect::ConnectPreset;
use crate::app::agent::{AgentHit, AgentModal, ConnectFormField, ConnectStep};
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, field_box, truncate_end, ui_text,
    ui_text_small,
};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "接入 AI 模型供应商 (/connect)");
    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(100.0),
        (card.bottom() - top_y - 16.0).max(80.0),
    );

    let step_idx = match app.agent.modal.as_ref() {
        Some(AgentModal::Connect(wiz)) => match &wiz.step {
            ConnectStep::ChoosePreset { .. } => 0,
            ConnectStep::EditForm { .. } => 1,
            ConnectStep::Fetching { .. } | ConnectStep::SelectModels { .. } => 2,
        },
        _ => return,
    };
    let content_top = draw_step_bar(app, frame, body, step_idx);
    let inner = Rect::new(
        body.x,
        content_top,
        body.w,
        (body.bottom() - content_top).max(60.0),
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Connect(wiz) = &mut modal {
        match &mut wiz.step {
            ConnectStep::ChoosePreset { presets, selected } => {
                draw_preset_step(app, frame, inner, presets, *selected);
            }
            ConnectStep::EditForm {
                provider_id,
                base_url,
                api_key,
                protocol,
                manual_model,
                focused,
                error,
            } => {
                draw_edit_form_step(
                    app,
                    frame,
                    inner,
                    provider_id,
                    base_url,
                    api_key,
                    *protocol,
                    manual_model,
                    *focused,
                    error.as_deref(),
                );
            }
            ConnectStep::Fetching {
                provider_label,
                base_url,
                ..
            } => {
                draw_fetching_step(app, frame, inner, provider_label, base_url);
            }
            ConnectStep::SelectModels {
                provider_id,
                models,
                filter,
                selected_idx,
                set_default,
                enriched_count,
                ..
            } => {
                draw_select_models_step(
                    app,
                    frame,
                    inner,
                    provider_id,
                    models,
                    filter,
                    *selected_idx,
                    *set_default,
                    *enriched_count,
                );
            }
        }
    }
    app.agent.modal = Some(modal);
}

fn draw_step_bar(app: &App, frame: &mut Frame<'_>, body: Rect, active_step: usize) -> f32 {
    let p = &*app.palette;
    let steps = ["1. 选择供应商", "2. 接口与鉴权", "3. 选择模型"];
    let mut x = body.x;
    let cy = body.y + 10.0;
    for (i, title) in steps.iter().enumerate() {
        let active = i == active_step;
        let done = i < active_step;
        let (bg, border, ink) = if active {
            (
                ui::neutral_selected(p, p.popup_bg),
                Some(ui::hairline(p)),
                p.text,
            )
        } else if done {
            (ui::soft_surface(p), Some(ui::soft_divider(p)), p.git_added)
        } else {
            (ui::soft_surface(p), None, p.text_dim)
        };
        let right = ui::draw_pill_badge(app, frame, x, cy, title, bg, border, ink, body);
        x = right + 8.0;
        if i + 1 < steps.len() {
            icons::chevron(frame, (x, cy), 5.5, Direction::Right, p.text_dim, body);
            x += 10.0;
        }
    }
    body.y + 28.0
}

fn draw_preset_step(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    presets: &[ConnectPreset],
    selected: usize,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let mut y = body.y + 2.0;
    for (idx, preset) in presets.iter().enumerate() {
        if y + 48.0 > body.bottom() - 38.0 {
            break;
        }
        let row = Rect::new(body.x, y, body.w, 44.0);
        let hit = AgentHit::ConnectPreset(idx);
        let active = idx == selected;
        let fill = if active {
            ui::neutral_selected(p, p.popup_bg)
        } else if hover == Some(hit) {
            p.hover
        } else {
            ui::soft_surface(p)
        };
        let border = if active {
            ui::hairline(p)
        } else {
            ui::soft_divider(p)
        };
        ui::draw_bordered_card(frame, row, RADIUS_ROW + 4.0, border, fill, body);

        let badge_col = if preset.is_existing { p.git_added } else { p.text_muted };
        let bw = ui::measure_pill_w(app, frame, &preset.badge);
        let badge_x = row.right() - bw - 26.0;
        ui::draw_pill_badge(
            app,
            frame,
            badge_x,
            row.y + row.h / 2.0,
            &preset.badge,
            ui::elevated_surface(p),
            Some(ui::soft_divider(p)),
            badge_col,
            row,
        );
        icons::chevron(
            frame,
            (row.right() - 12.0, row.y + row.h / 2.0),
            6.0,
            Direction::Right,
            p.text_dim,
            row,
        );

        let max_tw = (badge_x - row.x - 18.0).max(40.0);
        let label = truncate_end(frame, &preset.label, app.fonts.ui, max_tw);
        ui_text(
            frame,
            app,
            row.x + 12.0,
            Rect::new(row.x, row.y + 4.0, row.w, 20.0),
            &label,
            p.text,
            row,
        );

        let detail = truncate_end(frame, &preset.detail, app.fonts.ui_small, max_tw);
        ui_text_small(
            frame,
            app,
            row.x + 12.0,
            Rect::new(row.x, row.y + 23.0, row.w, 16.0),
            &detail,
            p.text_dim,
            row,
        );

        app.hits.agent.push(row, hit);
        y += 48.0;
    }

    let next_r = Rect::new(body.right() - 108.0, body.bottom() - 30.0, 108.0, 30.0);
    draw_action_button(
        app,
        frame,
        next_r,
        "下一步",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::ConnectNext),
    );
    app.hits.agent.push(next_r, AgentHit::ConnectNext);
}

#[allow(clippy::too_many_arguments)]
fn draw_connect_labeled_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    y: f32,
    lbl: &str,
    ph: &str,
    tf: &mut crate::field::TextField,
    kind: ConnectFormField,
    focused_field: ConnectFormField,
) -> f32 {
    let p = std::sync::Arc::clone(&app.palette);
    ui_text_small(
        frame,
        app,
        body.x,
        Rect::new(body.x, y, body.w, 17.0),
        lbl,
        p.text_muted,
        body,
    );
    let r = Rect::new(body.x, y + 18.0, body.w, 28.0);
    let is_focus = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && focused_field == kind;
    field_box(app, frame, r, p.popup_bg, is_focus, false);
    let caret = draw_bar_field(app, frame, r.inset(8.0, 0.0), tf, ph, is_focus);
    if is_focus {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(r, AgentHit::ConnectField(kind));
    r.bottom() + 8.0
}

#[allow(clippy::too_many_arguments)]
fn draw_edit_form_step(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    provider_id: &mut crate::field::TextField,
    base_url: &mut crate::field::TextField,
    api_key: &mut crate::field::TextField,
    protocol: winc_agent::kernel::discovery::ProtocolChoice,
    manual_model: &mut crate::field::TextField,
    focused_field: ConnectFormField,
    error: Option<&str>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let mut y = body.y;
    y = draw_connect_labeled_field(
        app,
        frame,
        body,
        y,
        "供应商标识 (provider_id)",
        "如 openai / deepseek / anthropic",
        provider_id,
        ConnectFormField::ProviderId,
        focused_field,
    );
    y = draw_connect_labeled_field(
        app,
        frame,
        body,
        y,
        "接口地址 (base_url)",
        "如 https://api.openai.com/v1",
        base_url,
        ConnectFormField::BaseUrl,
        focused_field,
    );
    y = draw_connect_labeled_field(
        app,
        frame,
        body,
        y,
        "API Key（可留空并复用环境变量）",
        "sk-...",
        api_key,
        ConnectFormField::ApiKey,
        focused_field,
    );

    ui_text_small(
        frame,
        app,
        body.x,
        Rect::new(body.x, y, body.w, 17.0),
        "接口协议",
        p.text_muted,
        body,
    );
    let proto_r = Rect::new(body.x, y + 18.0, body.w, 28.0);
    let proto_lbl = format!("{}  · 点击轮换协议家族", protocol.label());
    draw_action_button(
        app,
        frame,
        proto_r,
        &proto_lbl,
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::ConnectProtocolToggle),
    );
    app.hits.agent.push(proto_r, AgentHit::ConnectProtocolToggle);
    y = proto_r.bottom() + 8.0;

    y = draw_connect_labeled_field(
        app,
        frame,
        body,
        y,
        "手填备选模型 ID（可选，未开放 /models 时直接补全）",
        "如 gpt-4o / claude-sonnet-4-5",
        manual_model,
        ConnectFormField::ManualModelId,
        focused_field,
    );

    if let Some(err) = error {
        let err_r = Rect::new(body.x, y, body.w, 22.0);
        let msg = truncate_end(frame, err, app.fonts.ui_small, err_r.w);
        ui_text_small(frame, app, err_r.x, err_r, &msg, p.error, err_r);
    }

    let back_r = Rect::new(body.x, body.bottom() - 30.0, 92.0, 30.0);
    let next_r = Rect::new(body.right() - 130.0, body.bottom() - 30.0, 130.0, 30.0);
    draw_action_button(
        app,
        frame,
        back_r,
        "上一步",
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::ConnectBack),
    );
    app.hits.agent.push(back_r, AgentHit::ConnectBack);
    draw_action_button(
        app,
        frame,
        next_r,
        "探测可用模型",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::ConnectNext),
    );
    app.hits.agent.push(next_r, AgentHit::ConnectNext);
}

fn draw_fetching_step(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    provider_label: &str,
    base_url: &str,
) {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let box_r = Rect::new(body.x, body.y + 36.0, body.w, 84.0);
    ui::draw_bordered_card(
        frame,
        box_r,
        ui::RADIUS_SURFACE,
        ui::hairline(p),
        ui::soft_surface(p),
        body,
    );
    icons::spinner(
        frame,
        (box_r.x + 22.0, box_r.y + 30.0),
        6.0,
        icons::spin_turn(),
        p.accent,
        box_r,
    );
    ui_text(
        frame,
        app,
        box_r.x + 38.0,
        Rect::new(box_r.x, box_r.y + 18.0, box_r.w, 24.0),
        &format!("正在探测供应商 {provider_label} 的可用模型…"),
        p.text,
        box_r,
    );
    let url = truncate_end(frame, base_url, app.fonts.ui_small, (box_r.w - 50.0).max(40.0));
    ui_text_small(
        frame,
        app,
        box_r.x + 38.0,
        Rect::new(box_r.x, box_r.y + 44.0, box_r.w, 20.0),
        &url,
        p.text_dim,
        box_r,
    );

    let back_r = Rect::new(body.x, body.bottom() - 30.0, 96.0, 30.0);
    draw_action_button(
        app,
        frame,
        back_r,
        "返回修改",
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::ConnectBack),
    );
    app.hits.agent.push(back_r, AgentHit::ConnectBack);
}

#[allow(clippy::too_many_arguments)]
fn draw_select_models_step(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    provider_id: &str,
    models: &[winc_agent::kernel::discovery::DiscoveredModel],
    filter: &mut crate::field::TextField,
    selected_idx: usize,
    _set_default: bool,
    enriched_count: usize,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let head = format!(
        "{provider_id} · 共发现 {} 个模型（能力解析 {enriched_count} 个）",
        models.len()
    );
    ui_text_small(
        frame,
        app,
        body.x,
        Rect::new(body.x, body.y, body.w, 18.0),
        &head,
        p.text_muted,
        body,
    );

    let filter_r = Rect::new(body.x, body.y + 22.0, body.w, 28.0);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
    field_box(app, frame, filter_r, p.popup_bg, focused, false);
    icons::search(
        frame,
        (filter_r.x + 14.0, filter_r.y + 14.0),
        0.85,
        p.text_dim,
        filter_r,
    );
    let caret = draw_bar_field(
        app,
        frame,
        Rect::new(filter_r.x + 26.0, filter_r.y, (filter_r.w - 34.0).max(20.0), filter_r.h),
        filter,
        "筛选模型名称…",
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }

    let q = filter.text().trim().to_ascii_lowercase();
    let list_top = filter_r.bottom() + 8.0;
    let list_bottom = body.bottom() - 38.0;
    let filtered: Vec<usize> = models
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            q.is_empty()
                || m.id.to_ascii_lowercase().contains(&q)
                || m.name.to_ascii_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect();
    let list_h = (list_bottom - list_top).max(28.0);
    let list_rect = Rect::new(body.x, list_top, body.w, list_h);
    if filtered.is_empty() {
        ui_text_small(
            frame,
            app,
            list_rect.x + 10.0,
            Rect::new(list_rect.x, list_rect.y + 8.0, list_rect.w, 20.0),
            "未找到匹配模型",
            p.text_dim,
            list_rect,
        );
    } else {
        let row_step = 28.0;
        let visible_cap = (list_h / row_step).floor().max(1.0) as usize;
        let cursor_pos = filtered
            .iter()
            .position(|&i| i == selected_idx)
            .unwrap_or(0);
        let start = cursor_pos.saturating_sub(visible_cap.saturating_sub(1));
        let has_bar = filtered.len() > visible_cap;
        let row_w = (body.w - if has_bar { 8.0 } else { 0.0 }).max(40.0);
        let mut y = list_top;
        for &idx in filtered.iter().skip(start).take(visible_cap) {
            let m = &models[idx];
            let row = Rect::new(body.x, y, row_w, 26.0);
            let hit = AgentHit::ConnectModel(idx);
            let is_cursor = idx == selected_idx;
            if is_cursor {
                frame.rect_clipped(
                    row,
                    RADIUS_ROW + 4.0,
                    ui::neutral_selected(p, p.popup_bg),
                    body,
                );
            } else if hover == Some(hit) {
                frame.rect_clipped(row, RADIUS_ROW + 4.0, p.hover, body);
            }
            icons::checkbox(
                frame,
                (row.x + 12.0, row.y + row.h / 2.0),
                m.selected.then_some(true),
                p.accent,
                p.text_dim.alpha(0.65),
                p.text_on_accent,
                row,
            );
            let line = truncate_end(frame, &m.id, app.fonts.ui_small, row.w - 34.0);
            ui_text_small(frame, app, row.x + 24.0, row, &line, p.text, row);
            app.hits.agent.push(row, hit);
            y += row_step;
        }
        if has_bar && list_rect.h > 28.0 {
            let track = Rect::new(
                list_rect.right() - SCROLLBAR_THUMB,
                list_rect.y + 2.0,
                SCROLLBAR_THUMB,
                (list_rect.h - 4.0).max(0.0),
            );
            draw_modal_scrollbar(
                app,
                frame,
                track,
                start as f32 * row_step,
                filtered.len() as f32 * row_step,
                list_rect.h,
                row_step,
                list_rect,
            );
        }
    }

    let back_r = Rect::new(body.x, body.bottom() - 30.0, 92.0, 30.0);
    let save_r = Rect::new(body.right() - 140.0, body.bottom() - 30.0, 140.0, 30.0);
    draw_action_button(
        app,
        frame,
        back_r,
        "上一步",
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::ConnectBack),
    );
    app.hits.agent.push(back_r, AgentHit::ConnectBack);
    draw_action_button(
        app,
        frame,
        save_r,
        "保存并生效",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::ConnectSave),
    );
    app.hits.agent.push(save_r, AgentHit::ConnectSave);
}
