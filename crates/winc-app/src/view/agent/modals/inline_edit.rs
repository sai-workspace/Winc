//! Cursor 风格 `Ctrl/Cmd+K` 编辑器内联快速编辑悬浮条绘制（紧邻当前活动行上方定位）。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::theme::RADIUS_POPUP;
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
    if ed.w < 160.0 || ed.h < 80.0 {
        app.hits.agent.inline_edit_card = None;
        return;
    }

    // 1. 按活跃文档当前滚轴行计算光标上下文附近的纵向位置，避免遮挡目标代码行
    let line_h = app.fonts.line_height.max(16.0);
    let top_line = app.editor.active().map_or(0.0, |d| d.scroll_line as f32);
    let target_y = app.layout.text.y
        + (inline.start_line.saturating_sub(1) as f32 - top_line) * line_h
        - 92.0;

    let card_w = (ed.w - 32.0).clamp(240.0, 560.0);
    let card_h = 84.0;
    let card_x = (app.layout.text.x + 8.0).min(ed.right() - card_w - 12.0).max(ed.x + 8.0);
    let card_y = target_y.clamp(ed.y + 8.0, (ed.bottom() - card_h - 12.0).max(ed.y + 8.0));
    let card = Rect::new(card_x.round(), card_y.round(), card_w.round(), card_h);

    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
    app.hits.agent.inline_edit_card = Some(card);

    let title = format!("{} · 第 {}-{} 行", inline.file_label, inline.start_line, inline.end_line);
    let head = Rect::new(card.x + 12.0, card.y + 7.0, card.w - 24.0, 18.0);
    let lbl = truncate_end(frame, &title, app.fonts.ui_small, head.w - 60.0);
    ui_text_small(frame, app, head.x, head, &lbl, p.accent, head);
    let key_hint = "Ctrl+Enter 生成";
    let kw = frame.measure(Font::ui(app.fonts.ui_small), key_hint);
    ui_text_small(frame, app, head.right() - kw, head, key_hint, p.text_dim, head);

    let row_y = card.y + 29.0;
    let apply_w = 56.0;
    let cancel_w = 52.0;
    let input_w = (card.w - 24.0 - apply_w - cancel_w - 12.0).max(80.0);
    let input_r = Rect::new(card.x + 12.0, row_y, input_w, 28.0);
    let focused = app.focus == Focus::AgentInlineEdit;
    field_box(app, frame, input_r, p.popup_bg, focused, false);

    let mut state = app.agent.inline_edit.take().expect("checked");
    let caret = draw_bar_field(
        app,
        frame,
        input_r.inset(8.0, 0.0),
        &mut state.input,
        "输入内联重构指令，例如：提取辅助函数并补充错误处理…",
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    let hint_txt = state.status_hint.clone();
    app.agent.inline_edit = Some(state);
    app.hits.agent.push(input_r, AgentHit::InlineEditInput);

    let apply_r = Rect::new(input_r.right() + 6.0, row_y, apply_w, 28.0);
    let cancel_r = Rect::new(apply_r.right() + 6.0, row_y, cancel_w, 28.0);
    draw_action_button(
        app,
        frame,
        apply_r,
        "执行",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::InlineEditApply),
    );
    app.hits.agent.push(apply_r, AgentHit::InlineEditApply);

    draw_action_button(
        app,
        frame,
        cancel_r,
        "关闭",
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::InlineEditCancel),
    );
    app.hits.agent.push(cancel_r, AgentHit::InlineEditCancel);

    let foot = Rect::new(card.x + 12.0, card.bottom() - 20.0, card.w - 24.0, 16.0);
    let h_str = truncate_end(frame, &hint_txt, app.fonts.ui_small, foot.w);
    ui_text_small(frame, app, foot.x, foot, &h_str, p.text_dim, foot);
}
