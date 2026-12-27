//! 【Winc Agent】【模型设置子页】复用接入与路由容器，在固定导航与操作栏之间展示可滚动表单。

mod fields;
mod sections;

use cpui_render::{Font, Frame, Rect};
use winc_theme::SCROLLBAR_THUMB;

use super::super::draw_modal_scrollbar;
use crate::app::agent::connect::model_settings::ModelSettingsState;
use crate::app::agent::{AgentHit, ConnectHit};
use crate::app::{App, Hover};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, center, draw_action_button, draw_button, ellipsize, truncate_end, ui_text,
    ui_text_small,
};

/// 【Winc Agent】【模型设置子页】在父页的 card 内绘制供应商 provider 下的模型草稿 settings。
/// app 提供主题和命中区域，frame 接收绘制指令。无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    provider: &str,
    settings: &mut ModelSettingsState,
) {
    // 1. 【Winc Agent】【模型设置导航】独立窗口沿用原关闭动作，嵌入设置时由外层标题栏负责关闭
    let embedded = app.is_agent_modal_embedded_in_settings();
    let margin = if card.w < 440.0 { 14.0 } else { 20.0 };
    let area = card.inset(margin, 0.0);
    let top = if embedded {
        area.y + 4.0
    } else {
        let head = Rect::new(area.x, area.y, area.w, 50.0);
        draw_header(app, frame, head, provider);
        head.bottom() + 12.0
    };
    let error = settings.error.as_ref().map(|(_, message)| message.as_str());
    let separate_error =
        error.is_some_and(|msg| frame.measure(Font::ui(app.fonts.ui_small), msg) > area.w - 166.0);
    let footer_h = if separate_error {
        78.0
    } else if embedded {
        48.0
    } else {
        54.0
    };
    let footer = Rect::new(area.x, area.bottom() - footer_h, area.w, footer_h);
    draw_footer(app, frame, footer, error, separate_error);

    // 2. 【Winc Agent】【模型设置滚动】正文与命中共用裁剪范围，边距内留出可拖动的原生滚动条
    let viewport = Rect::new(area.x, top, area.w, (footer.y - top - 8.0).max(0.0));
    if viewport.w < 1.0 || viewport.h < 1.0 {
        return;
    }
    let form = sections::FormLayout::new(viewport.w, settings.request.expanded);
    form.draw(app, frame, settings, viewport);
    let track = Rect::new(
        card.right() - SCROLLBAR_THUMB - 3.0,
        viewport.y,
        SCROLLBAR_THUMB,
        viewport.h,
    );
    draw_modal_scrollbar(
        app,
        frame,
        track,
        settings.scroll,
        form.height,
        viewport.h,
        32.0,
        card,
    );
}

/// 【Winc Agent】【模型设置导航】在 head 内绘制返回供应商 provider 的入口和当前页标题。
/// app 记录命中，frame 接收绘制指令。无返回值。
fn draw_header(app: &mut App, frame: &mut Frame<'_>, head: Rect, provider: &str) {
    let p = &*app.palette;
    let cy = center(head).1;
    let title = "模型高级设置";
    let title_w = frame.measure(Font::ui(app.fonts.ui), title);
    let close = Rect::new(head.right() - 26.0, cy - 13.0, 26.0, 26.0);
    let right = close.x - 8.0;
    let room = (right - head.x - title_w - 52.0).clamp(24.0, 220.0);
    let parent = ellipsize(frame, provider, app.fonts.ui, room);
    let back = Rect::new(
        head.x - 6.0,
        cy - 15.0,
        frame.measure(Font::ui(app.fonts.ui), &parent) + 30.0,
        30.0,
    );
    let hit = AgentHit::Connect(ConnectHit::CancelModelSettings);
    let (mx, my) = app.mouse_position();
    let hovered = app.pointer.hover == Hover::Agent(hit) && back.contains(mx, my);
    draw_button(frame, p, back, back, hovered, false);
    let color = if hovered { p.accent } else { p.text_muted };
    icons::chevron(
        frame,
        (back.x + 10.0, cy),
        7.0,
        icons::Direction::Left,
        color,
        back,
    );
    ui_text(frame, app, back.x + 21.0, back, &parent, color, back);
    app.hits.agent.push(back, hit);
    frame.rect(
        Rect::new(back.right() + 5.0, cy - 7.0, 1.0, 14.0),
        ui::hairline(p),
    );
    ui_text(frame, app, back.right() + 18.0, head, title, p.text, head);
    draw_button(
        frame,
        p,
        close,
        head,
        app.pointer.hover == Hover::Agent(AgentHit::ModalClose),
        false,
    );
    icons::close(frame, center(close), 8.0, p.text_muted, head);
    app.hits.agent.push(close, AgentHit::ModalClose);
    frame.rect(
        Rect::new(head.x, head.bottom() - 1.0, head.w, 1.0),
        ui::soft_divider(p),
    );
}

/// 【Winc Agent】【模型设置底栏】在 footer 中固定取消、应用操作和校验信息 error。
/// `separate_error` 为真时错误单独占一行。app 记录命中，frame 接收绘制指令。无返回值。
fn draw_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    footer: Rect,
    error: Option<&str>,
    separate_error: bool,
) {
    let p = &*app.palette;
    frame.rect(
        Rect::new(footer.x, footer.y, footer.w, 1.0),
        ui::soft_divider(p),
    );
    let button_w = 72.0_f32.min((footer.w - 8.0) / 2.0);
    let save = Rect::new(
        footer.right() - button_w,
        footer.bottom()
            - if separate_error {
                43.0
            } else {
                (footer.h + 32.0) / 2.0
            },
        button_w,
        32.0,
    );
    let cancel = Rect::new(save.x - button_w - 8.0, save.y, button_w, save.h);
    let note = if separate_error {
        Rect::new(footer.x, footer.y + 6.0, footer.w, 22.0)
    } else {
        Rect::new(
            footer.x,
            save.y,
            (cancel.x - footer.x - 12.0).max(0.0),
            save.h,
        )
    };
    let hint = if note.w >= 220.0 {
        "Tab 切换字段 · Enter 应用 · Esc 返回"
    } else {
        "Esc 返回"
    };
    let text = truncate_end(frame, error.unwrap_or(hint), app.fonts.ui_small, note.w);
    ui_text_small(
        frame,
        app,
        note.x,
        note,
        &text,
        if error.is_some() { p.error } else { p.text_dim },
        note,
    );
    let (mx, my) = app.mouse_position();
    for (rect, label, role, action) in [
        (
            cancel,
            "取消",
            ButtonRole::Normal,
            ConnectHit::CancelModelSettings,
        ),
        (
            save,
            "应用",
            ButtonRole::Primary,
            ConnectHit::SaveModelSettings,
        ),
    ] {
        let hit = AgentHit::Connect(action);
        let hovered = app.pointer.hover == Hover::Agent(hit) && rect.contains(mx, my);
        draw_action_button(app, frame, rect, label, role, true, hovered);
        app.hits.agent.push(rect, hit);
    }
}
