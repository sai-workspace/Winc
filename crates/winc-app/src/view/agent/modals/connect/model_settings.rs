//! 【Winc Agent】【单模型高级配置面板】编辑模型名、协议、能力、Token 配额与定价。

mod fields;
mod sections;

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::AgentHit;
use crate::app::agent::connect::{ConnectHit, ProviderEditorState};
use crate::app::{App, Hover};
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text, ui_text_small};

use fields::SettingsMetrics;

/// 【Winc Agent】【单模型高级配置绘制】绘制独立覆盖字段并保留供应商草稿。
///
/// 参数:
/// - `app`: 当前应用状态。
/// - `frame`: 当前绘制帧。
/// - `area`: 可绘制区域。
/// - `editor`: 当前供应商编辑草稿。
///
/// 返回:
/// - 无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &mut ProviderEditorState,
) {
    let Some(settings) = editor.model_settings.as_mut() else {
        return;
    };
    let width = area.w.min(620.0).max(1.0);
    let height = area.h.min(500.0).max(1.0);
    let card = Rect::new(
        area.x + (area.w - width) / 2.0,
        area.y + (area.h - height) / 2.0,
        width,
        height,
    );
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let metrics = SettingsMetrics::for_size(width, height);
    let inset_x = (18.0 * metrics.scale).clamp(8.0, 18.0).min(card.w / 4.0);

    // 1. 【Winc Agent】【模型设置】铺满遮罩命中并绘制带投影与柔和顶栏的浮卡
    let backdrop_hit = AgentHit::Connect(ConnectHit::CancelModelSettings);
    app.hits.agent.push(area, backdrop_hit);
    ui::draw_elevated_card(
        frame,
        card,
        14.0,
        ui::hairline(p),
        p.popup_bg,
        p.shadow,
        area,
    );
    let header_h = metrics.header_h.min((card.h - 2.0).max(0.0));
    let header_band = Rect::new(
        card.x + 1.0,
        card.y + 1.0,
        (card.w - 2.0).max(0.0),
        (header_h + 16.0).min((card.h - 2.0).max(0.0)),
    );
    let header_clip = Rect::new(
        card.x + 1.0,
        card.y + 1.0,
        (card.w - 2.0).max(0.0),
        header_h,
    );
    frame.rect_clipped(
        header_band,
        13.0,
        ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.09 } else { 0.05 }),
        header_clip,
    );

    // 2. 【Winc Agent】【模型设置标题】标题、模型标识胶囊与校验错误状态同排展示
    let title_h = (header_h * 0.5).clamp(10.0, 22.0);
    let title_rect = Rect::new(
        card.x + inset_x,
        card.y + (header_h - title_h) / 2.0,
        (card.w - inset_x * 2.0).max(0.0),
        title_h,
    );
    let title_label = "模型高级设置";
    let title_text = truncate_end(frame, title_label, app.fonts.ui, title_rect.w);
    ui_text(
        frame,
        app,
        title_rect.x,
        title_rect,
        &title_text,
        p.text,
        area,
    );
    let title_w = frame.measure(Font::ui(app.fonts.ui), &title_text);
    let mut pill_right = title_rect.right();
    if settings.error.is_some() && title_rect.w > 120.0 {
        let err_label = "校验失败";
        let err_w = frame.measure(Font::ui(app.fonts.ui_small), err_label) + 16.0;
        let err_rect = Rect::new(
            (pill_right - err_w).max(title_rect.x),
            title_rect.y + (title_rect.h - 18.0) / 2.0,
            err_w,
            18.0,
        );
        frame.rect_clipped(
            err_rect,
            9.0,
            ui::tinted_surface(p.popup_bg, p.error, 0.16),
            area,
        );
        let err_text_rect = Rect::new(
            err_rect.x + 8.0,
            err_rect.y,
            (err_rect.w - 16.0).max(4.0),
            err_rect.h,
        );
        ui_text_small(
            frame,
            app,
            err_text_rect.x,
            err_text_rect,
            err_label,
            p.error,
            area,
        );
        pill_right = err_rect.x - 8.0;
    }
    let model_pill_x = title_rect.x + title_w + 10.0;
    let room = pill_right - model_pill_x;
    if room > 36.0 {
        let id_label = truncate_end(
            frame,
            &settings.model_id,
            app.fonts.ui_small,
            (room - 16.0).max(12.0),
        );
        let id_w = (frame.measure(Font::ui(app.fonts.ui_small), &id_label) + 16.0).min(room);
        let pill = Rect::new(
            model_pill_x,
            title_rect.y + (title_rect.h - 18.0) / 2.0,
            id_w,
            18.0,
        );
        frame.rect_clipped(
            pill,
            9.0,
            ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.15 } else { 0.09 }),
            area,
        );
        let id_rect = Rect::new(pill.x + 8.0, pill.y, (pill.w - 16.0).max(4.0), pill.h);
        ui_text_small(frame, app, id_rect.x, id_rect, &id_label, p.accent, area);
    }
    if card.w > 4.0 && header_h > 0.0 {
        frame.rect(
            Rect::new(card.x + 1.0, card.y + header_h, card.w - 2.0, 1.0),
            ui::soft_divider(p),
        );
    }

    // 3. 【Winc Agent】【模型设置布局】固定底栏和内容视口使用不相交的区域
    let footer_h = metrics.footer_h.min((card.h * 0.4).max(0.0));
    let footer_y = card.bottom() - footer_h;
    let content_top = card.y + header_h + (8.0 * metrics.scale).max(4.0);
    let content_bottom = footer_y - (8.0 * metrics.scale).max(4.0);
    let content_height = sections::content_height(&metrics);
    let base_content = Rect::new(
        card.x + inset_x,
        content_top,
        (card.w - inset_x * 2.0).max(0.0),
        (content_bottom - content_top).max(0.0),
    );
    let needs_scrollbar = content_height > base_content.h + 0.5;
    let content = Rect::new(
        base_content.x,
        base_content.y,
        (base_content.w - if needs_scrollbar { 10.0 } else { 0.0 }).max(0.0),
        base_content.h,
    );
    settings.scroll = settings
        .scroll
        .clamp(0.0, (content_height - content.h).max(0.0));
    sections::draw_body(app, frame, settings, content, &metrics);
    if needs_scrollbar && content.w > 0.0 && content.h > 0.0 {
        let track = Rect::new(
            base_content.right() - 3.0,
            base_content.y,
            3.0,
            base_content.h,
        );
        frame.rect_clipped(
            track,
            1.5,
            ui::tinted_surface(p.popup_bg, p.text_dim, 0.12),
            base_content,
        );
        let thumb_h = (base_content.h * base_content.h / content_height)
            .max(14.0)
            .min(base_content.h);
        let max_scroll = (content_height - content.h).max(0.0);
        let thumb_y =
            base_content.y + (base_content.h - thumb_h) * (settings.scroll / max_scroll.max(1.0));
        frame.rect_clipped(
            Rect::new(track.x, thumb_y, track.w, thumb_h),
            1.5,
            p.accent.alpha(if p.dark { 0.68 } else { 0.58 }),
            base_content,
        );
    }

    // 4. 【Winc Agent】【模型设置确认】底栏左侧展示校验错误或键盘提示，右侧排布按钮
    if card.w > 4.0 && footer_h > 0.0 {
        frame.rect(
            Rect::new(
                card.x + inset_x,
                footer_y,
                (card.w - inset_x * 2.0).max(0.0),
                1.0,
            ),
            ui::soft_divider(p),
        );
    }
    let btn_h = (footer_h - (12.0 * metrics.scale).max(6.0)).clamp(14.0, 30.0);
    let btn_y = footer_y + (footer_h - btn_h) / 2.0;
    let save_w = (74.0 * metrics.scale)
        .clamp(44.0, 74.0)
        .min((card.w * 0.3).max(0.0));
    let cancel_w = (70.0 * metrics.scale)
        .clamp(42.0, 70.0)
        .min((card.w * 0.28).max(0.0));
    let footer_gap = (8.0 * metrics.scale).clamp(4.0, 8.0);
    let save = Rect::new(card.right() - inset_x - save_w, btn_y, save_w, btn_h);
    let cancel = Rect::new(save.x - footer_gap - cancel_w, btn_y, cancel_w, btn_h);
    let note_right = cancel.x - 10.0;
    if note_right - (card.x + inset_x) > 24.0 {
        let note_h = (footer_h * 0.5).clamp(10.0, 16.0);
        let note = Rect::new(
            card.x + inset_x,
            footer_y + (footer_h - note_h) / 2.0,
            note_right - (card.x + inset_x),
            note_h,
        );
        if let Some(error) = settings.error.as_deref() {
            let shown = truncate_end(frame, error, app.fonts.ui_small, note.w);
            ui_text_small(frame, app, note.x, note, &shown, p.error, card);
        } else {
            let hint = "Tab 切换字段 · Enter 应用 · Esc 取消";
            let shown = truncate_end(frame, hint, app.fonts.ui_small, note.w);
            ui_text_small(frame, app, note.x, note, &shown, p.text_dim, card);
        }
    }
    let cancel_hit = AgentHit::Connect(ConnectHit::CancelModelSettings);
    let save_hit = AgentHit::Connect(ConnectHit::SaveModelSettings);
    let (mouse_x, mouse_y) = app.mouse_position();
    draw_action_button(
        app,
        frame,
        cancel,
        "取消",
        ButtonRole::Normal,
        true,
        app.pointer.hover == Hover::Agent(cancel_hit) && cancel.contains(mouse_x, mouse_y),
    );
    draw_action_button(
        app,
        frame,
        save,
        "应用",
        ButtonRole::Primary,
        true,
        app.pointer.hover == Hover::Agent(save_hit) && save.contains(mouse_x, mouse_y),
    );
    if let Some(visible) = fields::clipped_hit(cancel, card) {
        app.hits.agent.push(visible, cancel_hit);
    }
    if let Some(visible) = fields::clipped_hit(save, card) {
        app.hits.agent.push(visible, save_hit);
    }
}
