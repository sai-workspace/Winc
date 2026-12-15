//! 【Winc Agent】【问答控件】分段切题、自填答案与固定操作栏。

use super::{
    AgentFocus, AgentHit, App, ElicitationModalState, Focus, Font, Frame, Hover, Rect, icons, ui,
    ui_text_small,
};
use crate::view::{ButtonRole, draw_action_button, draw_bar_field, truncate_end};
use winc_agent::acp::ElicitationFieldKind as Kind;

/// 【Winc Agent】【题号切换】在 area 内按 el 当前步骤分配题号与核对入口，按 clip 注册可见点击区。
pub(super) fn steps(
    app: &mut App,
    frame: &mut Frame<'_>,
    el: &ElicitationModalState,
    area: Rect,
    clip: Rect,
) {
    if area.intersect(clip).h <= 0.0 {
        return;
    }
    let p = &*app.palette;
    let count = el.req.fields.len();
    let current = if el.summary { count } else { el.field_index };
    // 1. 窄栏以当前题为中心展示连续题号，保留核对入口
    let slots = ((area.w - 54.0) / 42.0).floor().clamp(2.0, 8.0) as usize;
    let shown = count.min(slots);
    let start = current.saturating_sub(shown / 2).min(count - shown);
    let cell = ((area.w - 54.0) / shown as f32).max(1.0);
    frame.rect_clipped(area, 7.0, ui::soft_surface(p), clip);
    for (slot, index) in (start..start + shown)
        .chain(std::iter::once(count))
        .enumerate()
    {
        let step = Rect::new(
            area.x + cell * slot as f32,
            area.y,
            if index == count { 54.0 } else { cell },
            area.h,
        )
        .inset(2.0, 2.0);
        let hit = AgentHit::QuestionStep(index);
        let active = index == current;
        if active || app.pointer.hover == Hover::Agent(hit) {
            frame.rect_clipped(
                step,
                5.0,
                if active {
                    ui::tinted_surface(ui::elevated_surface(p), p.text, 0.045)
                } else {
                    p.hover
                },
                clip,
            );
        }
        let label = if index == count {
            "核对".to_owned()
        } else if cell >= 64.0 {
            format!("第 {} 题", index + 1)
        } else {
            (index + 1).to_string()
        };
        let w = frame.measure(Font::ui(app.fonts.ui_small), &label);
        let x = step.x + (step.w - w) * 0.5;
        ui_text_small(
            frame,
            app,
            x,
            step,
            &label,
            if active { p.text } else { p.text_muted },
            step.intersect(clip),
        );
        if index < count && el.is_field_answered(index) && x + w + 11.0 <= step.right() {
            crate::icons::check(
                frame,
                (x + w + 7.0, step.y + step.h / 2.0),
                7.0,
                p.git_added,
                step.intersect(clip),
            );
        }
        if step.intersect(clip).h > 0.0 {
            app.hits.agent.push(step.intersect(clip), hit);
        }
    }
}

/// 【Winc Agent】【自填答案】在 area 内绘制 el 当前题的可编辑答案，更新 app 的输入法光标。
pub(super) fn input(
    app: &mut App,
    frame: &mut Frame<'_>,
    el: &mut ElicitationModalState,
    area: Rect,
) {
    let p = &*app.palette;
    let index = el.field_index;
    let field = &el.req.fields[index];
    let placeholder = match &field.kind {
        Kind::Number { integer: true, .. } => "请输入整数",
        Kind::Number { .. } => "请输入数字",
        _ if el.custom_option_index(index) == 0 => "输入你的回答…",
        Kind::MultiSelect { .. } => "补充其他答案…",
        _ => "填写自己的答案…",
    };
    let focused = el.editing_custom && app.focus == Focus::Agent(AgentFocus::Modal);
    let cursor = !el.editing_custom
        && app.focus == Focus::Agent(AgentFocus::Modal)
        && el.cursors[index] == el.custom_option_index(index);
    let active = focused || !el.custom_inputs[index].text().is_empty();
    let base = ui::elevated_surface(p);
    let edge = if active {
        ui::tinted_surface(base, p.accent, 0.52)
    } else if cursor || app.pointer.hover == Hover::Agent(AgentHit::ElicitationCustomInput) {
        p.text_dim.alpha(0.55)
    } else {
        ui::hairline(p)
    };
    let fill = if active {
        ui::tinted_surface(base, p.accent, 0.06)
    } else {
        base
    };
    ui::draw_bordered_card(frame, area, 8.0, edge, fill, area);
    icons::pencil_edit(
        frame,
        (area.x + 20.0, area.y + area.h * 0.5),
        if active { p.accent } else { p.text_dim },
        area,
    );
    let inner = Rect::new(area.x + 40.0, area.y, (area.w - 50.0).max(1.0), area.h);
    let caret = draw_bar_field(
        app,
        frame,
        inner,
        &mut el.custom_inputs[index],
        placeholder,
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(area, AgentHit::ElicitationCustomInput);
}

/// 【Winc Agent】【操作提示】根据 el 当前题型和草稿返回简短的选择提示。
fn hint(el: &ElicitationModalState) -> String {
    if el.summary {
        return "点击答案可修改".into();
    }
    if el.is_review() {
        return "请选择一项".into();
    }
    let index = el.field_index;
    match el.current_field().map(|f| &f.kind) {
        Some(Kind::MultiSelect { .. }) => {
            let total = el.selections[index].len()
                + usize::from(!el.custom_inputs[index].text().trim().is_empty());
            if total == 0 {
                "可选择多项".into()
            } else {
                format!("已选 {total} 项")
            }
        }
        Some(Kind::SingleSelect(_)) if el.custom_option_index(index) > 0 => "选择一项或自填".into(),
        Some(Kind::Boolean { .. }) => "请选择一项".into(),
        _ => "按 Enter 继续".into(),
    }
}

/// 【Winc Agent】【作答操作】在 foot 中按 el 的步骤绘制提示与按钮，并向 app 登记可用操作。
pub(super) fn footer(app: &mut App, frame: &mut Frame<'_>, el: &ElicitationModalState, foot: Rect) {
    let p = &*app.palette;
    frame.rect_clipped(
        Rect::new(foot.x + 1.0, foot.y, foot.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(p),
        foot,
    );
    let count = el.req.fields.len();
    let primary = if el.summary || count <= 1 {
        "提交"
    } else if el.field_index + 1 == count {
        "核对答案"
    } else {
        "下一题"
    };
    let mut right = foot.right() - 10.0;
    // 1. 从右向左排布，收窄时优先保留提交和取消
    let mut buttons = vec![(primary, AgentHit::ElicitationSubmit, ButtonRole::Primary)];
    if el.summary {
        buttons.push((
            "返回",
            AgentHit::QuestionStep(el.field_index),
            ButtonRole::Normal,
        ));
    } else {
        if el.can_skip() {
            buttons.push(("跳过", AgentHit::QuestionSkip, ButtonRole::Normal));
        }
        buttons.push(("取消", AgentHit::ElicitationCancel, ButtonRole::Normal));
    }
    for (label, hit, role) in buttons {
        let w = ui::action_button_w(app, frame, label, 54.0);
        let button = Rect::new(right - w, foot.y + 8.0, w, 28.0);
        draw_action_button(
            app,
            frame,
            button,
            label,
            role,
            true,
            app.pointer.hover == Hover::Agent(hit),
        );
        app.hits.agent.push(button, hit);
        right = button.x - 6.0;
    }
    // 2. 提示只使用操作按钮之外的剩余宽度
    let width = right - foot.x - 16.0;
    if width > 32.0 {
        let caption = hint(el);
        let text = truncate_end(frame, &caption, app.fonts.ui_small, width);
        ui_text_small(frame, app, foot.x + 12.0, foot, &text, p.text_muted, foot);
    }
}
