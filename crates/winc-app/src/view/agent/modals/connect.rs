//! `/connect` 供应商接入向导模态界面（预设选择 -> 参数与协议编辑 -> 异步模型拉取 -> 模型多选保存）。

use cpui_render::{Font, Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::connect::ConnectPreset;
use crate::app::agent::{AgentHit, AgentModal, ConnectFormField, ConnectStep};
use crate::app::{App, Focus, Hover};
use crate::theme::RADIUS_ROW;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, field_box, truncate_end,
    ui_text, ui_text_small,
};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "接入 AI 模型供应商 (/connect)");
    let body = Rect::new(
        card.x + 16.0,
        top_y,
        (card.w - 32.0).max(100.0),
        (card.bottom() - top_y - 14.0).max(80.0),
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Connect(wiz) = &mut modal {
        match &mut wiz.step {
            ConnectStep::ChoosePreset { presets, selected } => {
                draw_preset_step(app, frame, body, presets, *selected);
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
                    body,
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
                draw_fetching_step(app, frame, body, provider_label, base_url);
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
                    body,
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

fn draw_preset_step(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    presets: &[ConnectPreset],
    selected: usize,
) {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    ui_text_small(
        frame,
        app,
        body.x,
        Rect::new(body.x, body.y, body.w, 20.0),
        "1. 选择预设或已配置供应商（点击进入参数核对与模型拉取）",
        p.text_muted,
        body,
    );

    let mut y = body.y + 26.0;
    for (idx, preset) in presets.iter().enumerate() {
        if y + 46.0 > body.bottom() - 38.0 {
            break;
        }
        let row = Rect::new(body.x, y, body.w, 42.0);
        let hit = AgentHit::ConnectPreset(idx);
        let active = idx == selected;
        frame.rect_clipped(
            row,
            RADIUS_ROW,
            if active { p.selected } else { p.group_bg },
            body,
        );
        draw_button(frame, p, row, body, hover == Some(hit), false);

        let bw = frame.measure(Font::ui(app.fonts.ui_small), &preset.badge) + 12.0;
        let badge_r = Rect::new(row.right() - bw - 8.0, row.y + 11.0, bw, 20.0);
        let badge_col = if preset.is_existing { p.git_added } else { p.accent };
        frame.rect_clipped(badge_r, 4.0, p.selected_inactive, row);
        ui_text_small(frame, app, badge_r.x + 6.0, badge_r, &preset.badge, badge_col, badge_r);

        let label = truncate_end(frame, &preset.label, app.fonts.ui, (badge_r.x - row.x - 16.0).max(40.0));
        ui_text(frame, app, row.x + 10.0, Rect::new(row.x, row.y + 3.0, row.w, 20.0), &label, p.text, row);

        let detail = truncate_end(frame, &preset.detail, app.fonts.ui_small, (badge_r.x - row.x - 16.0).max(40.0));
        ui_text_small(frame, app, row.x + 10.0, Rect::new(row.x, row.y + 22.0, row.w, 16.0), &detail, p.text_dim, row);

        app.hits.agent.push(row, hit);
        y += 46.0;
    }

    let next_r = Rect::new(body.right() - 104.0, body.bottom() - 28.0, 104.0, 28.0);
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
    ui_text_small(frame, app, body.x, Rect::new(body.x, y, body.w, 18.0), lbl, p.text_muted, body);
    let r = Rect::new(body.x, y + 19.0, body.w, 28.0);
    let is_focus = app.focus == Focus::AgentModal && focused_field == kind;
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
    y = draw_connect_labeled_field(app, frame, body, y, "供应商标识 (provider_id)", "如 openai / deepseek / anthropic", provider_id, ConnectFormField::ProviderId, focused_field);
    y = draw_connect_labeled_field(app, frame, body, y, "接口地址 (base_url)", "如 https://api.openai.com/v1", base_url, ConnectFormField::BaseUrl, focused_field);
    y = draw_connect_labeled_field(app, frame, body, y, "API Key（可留空使用环境变量）", "sk-...", api_key, ConnectFormField::ApiKey, focused_field);

    // 协议模式切换按钮行
    ui_text_small(frame, app, body.x, Rect::new(body.x, y, body.w, 18.0), "接口协议家族", p.text_muted, body);
    let proto_r = Rect::new(body.x, y + 19.0, body.w, 28.0);
    let proto_lbl = format!("协议: {}  （点击切换自动/OpenAI/Anthropic/Gemini）", protocol.label());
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
        "手填备选模型 ID（当供应商未开放 /models 列表时可选填写）",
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

    let back_r = Rect::new(body.x, body.bottom() - 28.0, 92.0, 28.0);
    let next_r = Rect::new(body.right() - 126.0, body.bottom() - 28.0, 126.0, 28.0);
    draw_action_button(app, frame, back_r, "上一步", ButtonRole::Normal, true, hover == Some(AgentHit::ConnectBack));
    app.hits.agent.push(back_r, AgentHit::ConnectBack);
    draw_action_button(app, frame, next_r, "探测模型列表", ButtonRole::Primary, true, hover == Some(AgentHit::ConnectNext));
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
    ui_text(
        frame,
        app,
        body.x,
        Rect::new(body.x, body.y + 40.0, body.w, 24.0),
        &format!("正在探测供应商 {provider_label} 的可用模型列表…"),
        p.text,
        body,
    );
    ui_text_small(
        frame,
        app,
        body.x,
        Rect::new(body.x, body.y + 68.0, body.w, 20.0),
        base_url,
        p.text_dim,
        body,
    );
    let back_r = Rect::new(body.x, body.bottom() - 28.0, 92.0, 28.0);
    draw_action_button(app, frame, back_r, "返回修改", ButtonRole::Normal, true, hover == Some(AgentHit::ConnectBack));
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
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let head = format!(
        "供应商 {provider_id} · 共发现 {} 个模型（能力元信息 {} 个）",
        models.len(),
        enriched_count
    );
    ui_text_small(frame, app, body.x, Rect::new(body.x, body.y, body.w, 18.0), &head, p.text_muted, body);

    let filter_r = Rect::new(body.x, body.y + 22.0, body.w, 26.0);
    let focused = app.focus == Focus::AgentModal;
    field_box(app, frame, filter_r, p.popup_bg, focused, false);
    let caret = draw_bar_field(app, frame, filter_r.inset(8.0, 0.0), filter, "筛选模型名称…", focused);
    if focused {
        app.ime.cursor = caret;
    }

    let q = filter.text().trim().to_ascii_lowercase();
    let list_top = filter_r.bottom() + 8.0;
    let list_bottom = body.bottom() - 36.0;
    let mut y = list_top;
    for (idx, m) in models.iter().enumerate() {
        if !q.is_empty()
            && !m.id.to_ascii_lowercase().contains(&q)
            && !m.name.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        if y + 26.0 > list_bottom {
            break;
        }
        let row = Rect::new(body.x, y, body.w, 25.0);
        let hit = AgentHit::ConnectModel(idx);
        let is_cursor = idx == selected_idx;
        if is_cursor {
            frame.rect_clipped(row, RADIUS_ROW, p.selected, body);
        } else {
            draw_button(frame, p, row, body, hover == Some(hit), m.selected);
        }
        let mark = if m.selected { "[x] " } else { "[ ] " };
        let raw_line = format!("{mark}{}", m.id);
        let line = truncate_end(frame, &raw_line, app.fonts.ui_small, row.w - 16.0);
        ui_text_small(frame, app, row.x + 8.0, row, &line, p.text, row);
        app.hits.agent.push(row, hit);
        y += 27.0;
    }

    let back_r = Rect::new(body.x, body.bottom() - 28.0, 92.0, 28.0);
    let save_r = Rect::new(body.right() - 140.0, body.bottom() - 28.0, 140.0, 28.0);
    draw_action_button(app, frame, back_r, "上一步", ButtonRole::Normal, true, hover == Some(AgentHit::ConnectBack));
    app.hits.agent.push(back_r, AgentHit::ConnectBack);
    draw_action_button(app, frame, save_r, "保存并生效", ButtonRole::Primary, true, hover == Some(AgentHit::ConnectSave));
    app.hits.agent.push(save_r, AgentHit::ConnectSave);
}
