//! 【Winc Agent】【问答卡】在输入台上方组织题目、选项、答案核对和提交操作。

mod controls;
mod layout;

use super::{icons, markdown, ui};
use crate::app::agent::{AgentHit, ElicitationModalState};
use crate::app::{AgentFocus, App, Focus, Hover};
use crate::view::{ui_text, ui_text_small};
use cpui_render::{Font, Frame, Rect};
use layout::{FOOT, GAP, LINE, Layout, PAD, SMALL};

/// 【Winc Agent】【卡片高度】在 frame 中按列宽 width 测量 app 当前问题，返回含外边距的高度。
pub(super) fn measure(app: &App, frame: &mut Frame<'_>, width: f32) -> f32 {
    let Some(el) = &app.agent.elicitation else {
        return 0.0;
    };
    let body = layout::layout(app, frame, el, width);
    (body.content + body.input + FOOT + 12.0).min(388.0)
}

/// 【Winc Agent】【卡片绘制】在 frame 的 rect 内绘制 app 当前表单，固定自填和操作区，正文独立滚动。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.h < FOOT + 8.0 {
        return;
    }
    let Some(mut el) = app.agent.elicitation.take() else {
        return;
    };
    let palette = app.palette.clone();
    let p = &*palette;
    let (x, width) = ui::column_span(app, rect, 14.0);
    let card = Rect::new(x, rect.y + 4.0, width, rect.h - 8.0);
    let layout = layout::layout(app, frame, &el, width);
    ui::draw_elevated_card(
        frame,
        card,
        11.0,
        ui::hairline(p),
        ui::elevated_surface(p),
        p.shadow,
        rect,
    );
    // 1. 键盘导航时让当前项进入可见区域，滚轮浏览不改变选择
    let foot = Rect::new(x, card.bottom() - FOOT, width, FOOT);
    let view = Rect::new(
        x + 1.0,
        card.y + 2.0,
        width - 2.0,
        (card.h - FOOT - layout.input - 4.0).max(0.0),
    );
    let max = (layout.content - view.h).max(0.0);
    if std::mem::take(&mut el.reveal_cursor)
        && !el.summary
        && let Some(row) = layout.rows.get(el.cursors[el.field_index])
    {
        el.scroll = el
            .scroll
            .max(row.top + row.height + GAP - view.h)
            .min(row.top);
    }
    el.scroll = el.scroll.clamp(0.0, max);
    app.hits.agent.question_scroll = Some((card, max));
    let body = Rect::new(
        x + PAD,
        view.y - el.scroll,
        width - PAD * 2.0,
        layout.content,
    );
    draw_head(app, frame, &el, &layout, body, view);
    if el.req.fields.len() > 1 {
        controls::steps(
            app,
            frame,
            &el,
            Rect::new(body.x, body.y + layout.switch_y, body.w, 27.0),
            view,
        );
    }
    for (idx, row) in layout.rows.iter().enumerate() {
        let area = Rect::new(body.x, body.y + row.top, body.w, row.height);
        let visible = area.intersect(view);
        if visible.h > 0.0 {
            draw_row(app, frame, &el, row, idx, layout.multiple, area, visible);
        }
    }
    if max > 0.0 && view.h > 12.0 {
        let h = (view.h * view.h / layout.content).max(12.0);
        let thumb = Rect::new(
            card.right() - 7.0,
            view.y + (view.h - h) * el.scroll / max,
            3.0,
            h,
        );
        frame.rect_clipped(thumb, 1.5, p.text_dim.alpha(0.45), view);
    }
    // 2. 保留编辑框的输入法位置，绘制后将草稿交还当前会话
    if layout.input > 0.0 && card.h >= FOOT + layout.input {
        let area = Rect::new(body.x, foot.y - layout.input, body.w, layout.input - GAP);
        controls::input(app, frame, &mut el, area);
    }
    controls::footer(app, frame, &el, foot);
    app.agent.elicitation = Some(el);
}

/// 【Winc Agent】【问题标题】按 layout 在 body 顶部绘制 el 的问题、说明与进度，按 clip 裁切。
fn draw_head(
    app: &App,
    frame: &mut Frame<'_>,
    el: &ElicitationModalState,
    layout: &Layout,
    body: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let mut y = body.y + 10.0;
    let x = body.x + 26.0;
    let mark = Rect::new(body.x, y, 20.0, 20.0);
    frame.rect_clipped(mark, 6.0, ui::soft_surface(p), clip);
    icons::question_mark(frame, (body.x + 10.0, y + 10.0), p.text, clip);
    for line in layout.title.iter() {
        ui_text(
            frame,
            app,
            x,
            Rect::new(x, y, body.w - 26.0, LINE),
            line,
            p.text,
            clip,
        );
        y += LINE;
    }
    for line in layout.description.iter() {
        ui_text_small(
            frame,
            app,
            x,
            Rect::new(x, y, body.w - 26.0, SMALL),
            line,
            p.text_muted,
            clip,
        );
        y += SMALL;
    }
    let tag = if el.is_review() {
        "操作授权"
    } else if el.summary {
        "待提交"
    } else {
        "等待回答"
    };
    let right = ui::draw_pill_badge(
        app,
        frame,
        x,
        y + 13.0,
        tag,
        ui::tinted_surface(ui::elevated_surface(p), p.warning, 0.13),
        None,
        p.warning,
        clip,
    );
    let count = el.req.fields.len();
    let note = if el.summary {
        let answered = (0..count).filter(|i| el.is_field_answered(*i)).count();
        format!("已回答 {answered} / {count} 题")
    } else if count > 1 {
        format!("第 {} / {count} 题", el.field_index + 1)
    } else {
        String::new()
    };
    ui_text_small(
        frame,
        app,
        right + 8.0,
        Rect::new(x, y + 3.0, body.w - 26.0, 20.0),
        &note,
        p.text_muted,
        clip,
    );
}

/// 【Winc Agent】【答案行】按 el 的选中状态在 area 内绘制编号 idx、row 文案和多选标记，点击范围限制在 clip 内。
#[allow(clippy::too_many_arguments)]
fn draw_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    el: &ElicitationModalState,
    row: &layout::Row,
    idx: usize,
    multiple: bool,
    area: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let hit = if el.summary {
        AgentHit::QuestionStep(idx)
    } else {
        AgentHit::ElicitationOption(idx)
    };
    let selected = row.selected && !el.summary;
    let hover = app.pointer.hover == Hover::Agent(hit);
    let cursor = !el.summary
        && !el.editing_custom
        && app.focus == Focus::Agent(AgentFocus::Modal)
        && el.cursors[el.field_index] == idx;
    let base = ui::elevated_surface(p);
    let fill = if selected {
        ui::tinted_surface(base, p.accent, 0.09)
    } else if hover {
        ui::soft_surface(p)
    } else {
        base
    };
    let edge = if selected {
        ui::tinted_surface(base, p.accent, 0.5)
    } else if cursor || hover {
        p.text_dim.alpha(0.48)
    } else {
        ui::hairline(p)
    };
    ui::draw_bordered_card(frame, area, 8.0, edge, fill, clip);
    let badge = Rect::new(area.x + 10.0, area.y + 8.0, 20.0, 20.0);
    let radius = if multiple || el.summary { 5.0 } else { 10.0 };
    frame.rect_clipped(
        badge,
        radius,
        if selected {
            p.accent
        } else {
            ui::tinted_surface(base, p.accent, 0.09)
        },
        clip,
    );
    if selected {
        let center = (badge.x + 10.0, badge.y + 10.0);
        if multiple {
            crate::icons::check(frame, center, 10.0, p.text_on_accent, clip);
        } else {
            icons::status_dot(frame, center, 3.5, p.text_on_accent, clip);
        }
    } else {
        let label = (idx + 1).to_string();
        let w = frame.measure(Font::ui(app.fonts.ui_small), &label);
        ui_text_small(
            frame,
            app,
            badge.x + (20.0 - w) * 0.5,
            badge,
            &label,
            p.accent,
            clip,
        );
    }
    let x = area.x + 40.0;
    let mut y = area.y + 8.0;
    for line in row.label.iter() {
        ui_text(
            frame,
            app,
            x,
            Rect::new(x, y, area.w - 50.0, LINE),
            line,
            p.text,
            clip,
        );
        y += LINE;
    }
    for line in row.description.iter() {
        let ink = if el.summary && row.selected {
            p.accent
        } else {
            p.text_muted
        };
        ui_text_small(
            frame,
            app,
            x,
            Rect::new(x, y, area.w - 50.0, SMALL),
            line,
            ink,
            clip,
        );
        y += SMALL;
    }
    if el.summary {
        icons::pencil_edit(
            frame,
            (area.right() - 17.0, area.y + 18.0),
            p.text_dim,
            clip,
        );
    }
    app.hits.agent.push(clip, hit);
}
