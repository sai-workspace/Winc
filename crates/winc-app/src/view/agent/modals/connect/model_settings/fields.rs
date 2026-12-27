//! 【Winc Agent】【模型设置控件】绘制可编辑字段、只读接口 ID、单选分段和多选复选框。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::connect::model_settings::ModelSettingsState;
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{controls, draw_form_field, ellipsize, truncate_end, ui_text, ui_text_small};

const LABEL_H: f32 = 16.0;
const LABEL_GAP: f32 = 4.0;
pub(super) const FIELD_H: f32 = LABEL_H + LABEL_GAP + 32.0;

/// 【Winc Agent】【模型设置字段】在 rect 顶部绘制 label，返回下方的输入区域。
/// app 提供主题，frame 接收绘制指令。外层视口负责裁剪。
fn label_above(app: &App, frame: &mut Frame<'_>, rect: Rect, label: &str) -> Rect {
    let top = Rect::new(rect.x, rect.y, rect.w, LABEL_H);
    let shown = truncate_end(frame, label, app.fonts.ui_small, top.w);
    ui_text_small(frame, app, top.x, top, &shown, app.palette.text_muted, top);
    Rect::new(
        rect.x,
        top.bottom() + LABEL_GAP,
        rect.w,
        rect.h - LABEL_H - LABEL_GAP,
    )
}

/// 【Winc Agent】【模型设置字段】在 rect 内显示 settings 的 field 字段及其标签和占位词。
/// app 记录焦点与可见命中，frame 在 clip 内绘制表单。无返回值。
pub(super) fn draw_input(
    app: &mut App,
    frame: &mut Frame<'_>,
    settings: &mut ModelSettingsState,
    clip: Rect,
    rect: Rect,
    field: ConnectFormField,
    (label, placeholder): (&str, &str),
) {
    let p = &*app.palette;
    let input = label_above(app, frame, rect, label);
    let visible = input.intersect(clip);
    let focused =
        app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && settings.focused == field;
    let invalid = settings.error.as_ref().is_some_and(|(id, _)| *id == field);
    let text = settings.field_mut(field);
    // 1. 【Winc Agent】【表单滚动】清除已移出视口的输入命中和输入法候选框位置
    if visible.h < 1.0 || visible.w < 1.0 {
        text.view.area = Rect::default();
        if focused {
            app.ime.cursor = None;
        }
        return;
    }
    // 2. 【Winc Agent】【表单输入】按完整行高排版，裁剪区仅影响显示与命中
    let hit = AgentHit::Connect(ConnectHit::EditorField(field));
    let border = if invalid {
        p.error
    } else if focused {
        p.accent
    } else if app.pointer.hover == Hover::Agent(hit) {
        p.text_dim
    } else {
        ui::hairline(p)
    };
    ui::draw_bordered_card(frame, input, 7.0, border, ui::composer_surface(p), clip);
    let caret = draw_form_field(
        app,
        frame,
        input.inset(9.0, 0.0),
        text,
        placeholder,
        focused,
    );
    text.view.area = text.view.area.intersect(clip);
    if focused {
        app.ime.cursor = caret.filter(|rect| rect.intersect(clip).h > 0.0);
    }
    app.hits.agent.push(visible, hit);
}

/// 【Winc Agent】【模型标识】在 rect 中显示接口实际使用的 id，长标识保留两端，点击复制全文。
/// app 记录 clip 内的命中，frame 接收绘制指令。无返回值。
pub(super) fn draw_model_id(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    id: &str,
) {
    let input = label_above(app, frame, rect, "模型 ID");
    let visible = input.intersect(clip);
    if visible.h < 1.0 {
        return;
    }
    let p = &*app.palette;
    let hit = AgentHit::Connect(ConnectHit::CopyModelSettingsId);
    let hovered = app.pointer.hover == Hover::Agent(hit);
    frame.rect_clipped(input, 7.0, if hovered { p.hover } else { p.group_bg }, clip);
    let shown = ellipsize(frame, id, app.fonts.ui, (input.w - 42.0).max(0.0));
    ui_text(frame, app, input.x + 10.0, input, &shown, p.text, visible);
    icons::copy(
        frame,
        (input.right() - 16.0, input.y + input.h / 2.0),
        if hovered { p.accent } else { p.text_muted },
        visible,
    );
    app.hits.agent.push(visible, hit);
}

/// 【Winc Agent】【模型设置单选】按文字宽度和剩余空间分配同一条轨道中的选项。
/// app 记录命中，frame 在 clip 内绘制 track。items 关联标题和动作，selected 标识唯一选项。无返回值。
pub(super) fn draw_segments<const N: usize>(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    track: Rect,
    items: [(&str, ConnectHit); N],
    selected: ConnectHit,
) {
    if track.intersect(clip).h < 1.0 {
        return;
    }
    // 1. 【Winc Agent】【协议与缓存】优先给长协议名预留实际文字宽度
    let font = Font::ui(app.fonts.ui_small);
    let widths = items.map(|(label, _)| frame.measure(font, label));
    let sum = widths.iter().sum::<f32>();
    let inner = track.inset(2.0, 2.0);
    let extra = (inner.w - sum).max(0.0) / N as f32;
    let mut x = inner.x;
    let slots = widths.map(|w| {
        let width = if sum > inner.w {
            inner.w * w / sum
        } else {
            w + extra
        };
        let slot = Rect::new(x, inner.y, width, inner.h);
        x += width;
        slot
    });
    let active = items
        .iter()
        .position(|&(_, action)| action == selected)
        .map(|i| slots[i]);
    let p = &*app.palette;
    controls::segment_track(frame, p, track, p.popup_bg, active, clip);

    // 2. 【Winc Agent】【协议与缓存】选中项只使用统一控件的凸起底色，整行高度都可点击
    for ((label, action), slot) in items.into_iter().zip(slots) {
        let hit = AgentHit::Connect(action);
        let hovered = app.pointer.hover == Hover::Agent(hit);
        if hovered && action != selected {
            frame.rect_clipped(slot, 5.0, p.hover, clip);
        }
        let text = truncate_end(frame, label, app.fonts.ui_small, (slot.w - 2.0).max(0.0));
        let tx = slot.x + (slot.w - frame.measure(font, &text)) / 2.0;
        let color = if action == selected {
            p.accent
        } else if hovered {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, tx, slot, &text, color, slot);
        app.hits
            .agent
            .push(slot.inset(0.0, -2.0).intersect(clip), hit);
    }
}

/// 【Winc Agent】【模型设置多选】在 rect 绘制 label 和 checked 对应的复选框。
/// app 只为可用的 action 登记命中，frame 在 clip 内绘制，禁用项不接受点击。无返回值。
pub(super) fn draw_checkbox(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    label: &str,
    checked: bool,
    action: Option<ConnectHit>,
) {
    let visible = rect.intersect(clip);
    if visible.h < 1.0 {
        return;
    }
    let p = &*app.palette;
    let enabled = action.is_some();
    if let Some(action) = action {
        let hit = AgentHit::Connect(action);
        if app.pointer.hover == Hover::Agent(hit) {
            frame.rect_clipped(rect, 5.0, p.hover, clip);
        }
        app.hits.agent.push(visible, hit);
    }
    let border = if enabled {
        p.text_dim
    } else {
        p.text_dim.alpha(0.45)
    };
    icons::checkbox(
        frame,
        (rect.x + 10.0, rect.y + rect.h / 2.0),
        (enabled && checked).then_some(true),
        p.accent,
        border,
        p.text_on_accent,
        visible,
    );
    let color = if enabled { p.text } else { p.text_dim };
    ui_text_small(frame, app, rect.x + 22.0, rect, label, color, visible);
}
