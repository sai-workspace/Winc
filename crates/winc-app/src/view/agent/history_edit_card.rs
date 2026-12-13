//! 【Winc Agent】【历史用户消息就地编辑卡片】复用底部输入台圆角编辑壳体、图片缩略图条、
//! 多行 `draw_area_field` 与 `+` / `×` / `↑` 工具按钮，省略模型/权限切换器，支持原地编辑并分叉重发。

use cpui_render::{Frame, Rect};

use super::area_scrollbar::{HISTORY_SB_RESERVE, draw_area_edge_fades, draw_area_scrollbar};
use super::composer::{THUMB_CARD_SIZE, draw_image_thumbs_strip};
use super::composer_rich::build_composer_field_highlights;
use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::layout::Scrollbar;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::{
    AREA_LINE, center, draw_area_field_highlighted, truncate_end, ui_text_small, wrap_with_images,
};

/// 历史消息就地编辑卡片内各垂直区域的共用尺寸常数（测量与绘制严格一致，消除折行首行滚动截断）。
const HISTORY_TOP_PAD: f32 = 10.0;
const HISTORY_TOOLBAR_H: f32 = 38.0;
const HISTORY_AREA_BOTTOM_GAP: f32 = 4.0;
const HISTORY_MAX_LINES: usize = 6;

/// 测量当前历史用户消息就地编辑卡片的逻辑高度（与绘制共用 `wrap_with_images` 与排版边距）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `content_w`: 阅读列宽度
///
/// 返回:
/// - 就地编辑卡片所需逻辑高度
pub(super) fn measure_history_edit_height(
    app: &mut App,
    frame: &mut Frame<'_>,
    content_w: f32,
) -> f32 {
    let Some(mut edit) = app.agent.history_edit.take() else {
        return 72.0;
    };
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::HistoryEdit);
    let full_text_w = (content_w - 28.0).max(40.0);
    let mut wrap = wrap_with_images(app, frame, full_text_w, &mut edit.field, focused, &edit.images);
    if wrap.lines() > HISTORY_MAX_LINES {
        let sb_w = (full_text_w - HISTORY_SB_RESERVE).max(40.0);
        wrap = wrap_with_images(app, frame, sb_w, &mut edit.field, focused, &edit.images);
    }
    let lines = wrap.lines().clamp(1, HISTORY_MAX_LINES);
    let img_h = if edit.images.is_empty() {
        0.0
    } else {
        THUMB_CARD_SIZE + 8.0
    };
    app.agent.history_edit = Some(edit);
    HISTORY_TOP_PAD + img_h + lines as f32 * AREA_LINE + HISTORY_AREA_BOTTOM_GAP + HISTORY_TOOLBAR_H
}

/// 在历史用户气泡原位置绘制复用底部输入台风格的就地编辑卡片。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 本条用户消息分配到的阅读列矩形
/// - `clip`: 时间线可视裁剪区域
pub(super) fn draw_history_edit_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
) {
    let Some(mut edit) = app.agent.history_edit.take() else {
        return;
    };
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::HistoryEdit);
    let fill = ui::composer_surface(p);
    // 1. 复用与底部输入台一致的 12px 单层圆角编辑卡片壳体，并登记可见外框供点击外部自动收起判定
    ui::draw_composer_card(frame, rect, p, clip);
    let visible_card = rect.intersect(clip);
    if visible_card.w > 0.0 && visible_card.h > 0.0 {
        app.hits.agent.history_edit_card = Some(visible_card);
    }

    let mut y = rect.y + HISTORY_TOP_PAD;

    // 2. 复用底部输入台的真实图片缩略图条（支持点击看原图与右上角 `×` 同步移除占位文本）
    if !edit.images.is_empty() {
        y = draw_image_thumbs_strip(
            app,
            frame,
            &edit.images,
            rect,
            clip,
            y,
            hover,
            AgentHit::HistoryEditPreviewImage,
            AgentHit::HistoryEditRemoveImage,
        );
    }

    // 3. 复用多行 `draw_area_field_highlighted` 文本编辑区（高亮 `@file` / `#skill` + 溢出滚动条与渐隐）
    let toolbar_h = HISTORY_TOOLBAR_H;
    let area_h = (rect.bottom() - toolbar_h - HISTORY_AREA_BOTTOM_GAP - y).max(AREA_LINE);
    let full_text_w = (rect.w - 28.0).max(40.0);
    let image_labels: Vec<String> = edit.images.iter().map(|img| img.label.clone()).collect();
    let highlights = build_composer_field_highlights(
        p,
        fill,
        edit.field.text(),
        &image_labels,
        &[],
        &edit.committed_atoms,
    );
    let visible_lines = ((area_h + 0.01) / AREA_LINE).floor().max(1.0) as usize;
    let mut area_w = full_text_w;
    let mut wrap = wrap_with_images(app, frame, area_w, &mut edit.field, focused, &edit.images);
    if wrap.lines() > visible_lines {
        area_w = (full_text_w - HISTORY_SB_RESERVE).max(40.0);
        wrap = wrap_with_images(app, frame, area_w, &mut edit.field, focused, &edit.images);
    }
    let total_lines = wrap.lines();
    let area = Rect::new(rect.x + 14.0, y, area_w, area_h);
    let ph = "修改历史消息，Enter 切换分支并重发，Esc 取消…";
    let caret = draw_area_field_highlighted(
        app,
        frame,
        area,
        &mut edit.field,
        wrap,
        ph,
        focused,
        &highlights,
    );
    if focused {
        app.ime.cursor = caret;
    }
    app.hits
        .agent
        .push(area.intersect(clip), AgentHit::HistoryEditInput);
    let track = Rect::new(
        (rect.right() - SCROLLBAR_THUMB - 5.0).round(),
        area.y + 1.0,
        SCROLLBAR_THUMB,
        (area.h - 2.0).max(0.0),
    );
    let (sb_track, sb_thumb, sb_max) = draw_area_scrollbar(
        app,
        frame,
        track,
        total_lines,
        area.h,
        edit.field.view.scroll,
        Scrollbar::AgentHistoryEdit,
        clip,
    );
    draw_area_edge_fades(frame, area, fill, edit.field.view.scroll, sb_max, clip);
    app.hits.agent.history_edit_scrollbar_track = sb_track;
    app.hits.agent.history_edit_scrollbar_thumb = sb_thumb;
    app.hits.agent.history_edit_scroll_max = sb_max;

    // 4. 紧凑底部工具条：与主输入台共享 `12px` 边距及圆形 `+` / `×` / `↑` 按钮
    let tb = Rect::new(
        rect.x + 12.0,
        rect.bottom() - toolbar_h + 2.0,
        (rect.w - 24.0).max(40.0),
        26.0,
    );
    let ready = !edit.field.text().trim().is_empty() || !edit.images.is_empty();

    let send_size = 26.0;
    let send_radius = send_size / 2.0;
    let send_r = Rect::new((tb.right() - send_size).round(), tb.y, send_size, send_size);
    let send_hov = hover == Some(AgentHit::HistoryEditSubmit);
    if ready {
        let send_bg = if send_hov {
            p.accent_fill.alpha(0.85)
        } else {
            p.accent_fill
        };
        frame.rect_clipped(send_r, send_radius, send_bg, clip);
        agent_icons::send_arrow(frame, center(send_r), p.text_on_accent, send_r.intersect(clip));
        app.hits
            .agent
            .push(send_r.intersect(clip), AgentHit::HistoryEditSubmit);
    } else {
        ui::draw_bordered_card(frame, send_r, send_radius, ui::hairline(p), ui::soft_surface(p), clip);
        agent_icons::send_arrow(frame, center(send_r), p.text_dim, send_r.intersect(clip));
    }

    let cancel_r = Rect::new((send_r.x - send_size - 6.0).round(), tb.y, send_size, send_size);
    let cancel_hov = hover == Some(AgentHit::HistoryEditCancel);
    ui::draw_bordered_card(
        frame,
        cancel_r,
        send_radius,
        ui::hairline(p),
        if cancel_hov {
            ui::hover_over(ui::soft_surface(p), p)
        } else {
            ui::soft_surface(p)
        },
        clip,
    );
    icons::close(
        frame,
        center(cancel_r),
        5.5,
        if cancel_hov { p.text } else { p.text_muted },
        cancel_r.intersect(clip),
    );
    app.hits
        .agent
        .push(cancel_r.intersect(clip), AgentHit::HistoryEditCancel);

    let plus_size = 24.0;
    let plus_r = Rect::new(tb.x.round(), tb.y + 1.0, plus_size, plus_size);
    let plus_hov = hover == Some(AgentHit::HistoryEditAttach);
    ui::draw_bordered_card(
        frame,
        plus_r,
        plus_size / 2.0,
        ui::hairline(p),
        if plus_hov {
            ui::hover_over(ui::soft_surface(p), p)
        } else {
            ui::soft_surface(p)
        },
        clip,
    );
    icons::plus(
        frame,
        center(plus_r),
        8.5,
        if plus_hov { p.text } else { p.text_muted },
        plus_r.intersect(clip),
    );
    app.hits
        .agent
        .push(plus_r.intersect(clip), AgentHit::HistoryEditAttach);

    let hint_x = plus_r.right() + 10.0;
    let hint_w = (cancel_r.x - hint_x - 10.0).max(0.0);
    if hint_w >= 88.0 {
        let hint = truncate_end(
            frame,
            "发送后将从此处切换分支节点并重发",
            app.fonts.ui_small,
            hint_w,
        );
        ui_text_small(
            frame,
            app,
            hint_x,
            Rect::new(hint_x, tb.y, hint_w, tb.h),
            &hint,
            p.text_dim,
            clip,
        );
    }

    app.agent.history_edit = Some(edit);
}
