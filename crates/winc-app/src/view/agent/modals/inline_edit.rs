//! Cursor 风格 `Ctrl/Cmd+K` 编辑器内联快速编辑悬浮条（带投影、编辑图标与键帽提示）。

use cpui_render::{Frame, Rect};

use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::view::agent::icons;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_card, field_box, truncate_end,
    ui_text_small,
};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let Some(inline) = app.agent.inline_edit.as_ref() else {
        app.hits.agent.inline_edit_card = None;
        return;
    };
    let ed = app.layout.editor;
    if ed.w < 180.0 || ed.h < 90.0 {
        app.hits.agent.inline_edit_card = None;
        return;
    }

    let line_h = app.fonts.line_height.max(16.0);
    let top_line = app.editor.active().map_or(0.0, |d| d.scroll_line as f32);
    let target_y = app.layout.text.y
        + (inline.start_line.saturating_sub(1) as f32 - top_line) * line_h
        - 102.0;

    let card_w = (ed.w - 32.0).clamp(260.0, 580.0);
    let card_h = 92.0;
    let card_x = (app.layout.text.x + 8.0)
        .min(ed.right() - card_w - 14.0)
        .max(ed.x + 8.0);
    let card_y = target_y.clamp(ed.y + 10.0, (ed.bottom() - card_h - 14.0).max(ed.y + 10.0));
    let card = Rect::new(card_x.round(), card_y.round(), card_w.round(), card_h);

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
    app.hits.agent.inline_edit_card = Some(card);

    let head = Rect::new(card.x + 12.0, card.y + 8.0, card.w - 24.0, 20.0);
    let hcy = head.y + head.h / 2.0;
    icons::pencil_edit(frame, (head.x + 7.0, hcy), p.accent, head);
    let range_lbl = format!("{} · 第 {}-{} 行", inline.file_label, inline.start_line, inline.end_line);
    let right_limit = ui::draw_keycap_pill(app, frame, head.right(), hcy, "Enter 执行", head);
    let esc_x = ui::draw_keycap_pill(app, frame, right_limit - 5.0, hcy, "Esc 关闭", head);
    let title = truncate_end(
        frame,
        &range_lbl,
        app.fonts.ui_small,
        (esc_x - head.x - 24.0).max(40.0),
    );
    ui_text_small(frame, app, head.x + 19.0, head, &title, p.text, head);

    let row_y = card.y + 32.0;
    let apply_w = ui::action_button_w(app, frame, "生成", 58.0);
    let cancel_w = ui::action_button_w(app, frame, "取消", 52.0);
    let input_w = (card.w - 24.0 - apply_w - cancel_w - 14.0).max(80.0);
    let input_r = Rect::new(card.x + 12.0, row_y, input_w, 30.0);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::InlineEdit);
    field_box(app, frame, input_r, p.popup_bg, focused, false);

    let mut state = app.agent.inline_edit.take().expect("checked");
    let caret = draw_bar_field(
        app,
        frame,
        input_r.inset(10.0, 0.0),
        &mut state.input,
        "输入修改指令，例如：提取辅助函数并补充异常处理…",
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    let hint_txt = state.status_hint.clone();
    app.agent.inline_edit = Some(state);
    app.hits.agent.push(input_r, AgentHit::InlineEditInput);

    let apply_r = Rect::new(input_r.right() + 7.0, row_y + 1.0, apply_w, 28.0);
    let cancel_r = Rect::new(apply_r.right() + 7.0, row_y + 1.0, cancel_w, 28.0);
    draw_action_button(
        app,
        frame,
        apply_r,
        "生成",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::InlineEditApply),
    );
    app.hits.agent.push(apply_r, AgentHit::InlineEditApply);

    draw_action_button(
        app,
        frame,
        cancel_r,
        "取消",
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::InlineEditCancel),
    );
    app.hits.agent.push(cancel_r, AgentHit::InlineEditCancel);

    let foot = Rect::new(card.x + 12.0, card.bottom() - 22.0, card.w - 24.0, 16.0);
    let h_str = truncate_end(frame, &hint_txt, app.fonts.ui_small, foot.w);
    ui_text_small(frame, app, foot.x, foot, &h_str, p.text_dim, foot);
}
