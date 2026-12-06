//! 【Winc Agent】【历史用户消息就地编辑卡片】复用底部输入台圆角编辑壳体、图片缩略图条、
//! 多行 `draw_area_field` 与 `+` / `×` / `↑` 工具按钮，省略模型/权限切换器，支持原地编辑并分叉重发。

use cpui_render::{Frame, Rect};

use super::composer::{THUMB_CARD_SIZE, draw_image_thumbs_strip};
use super::icons as agent_icons;
use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::view::{
    AREA_LINE, center, draw_area_field, truncate_end, ui_text_small, wrap_area_field,
};

/// 测量当前历史用户消息就地编辑卡片的逻辑高度（与底部输入台排版参数一致）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `content_w`: 阅读列宽度
///
/// 返回:
/// - 就地编辑卡片所需逻辑高度
pub(super) fn measure_history_edit_height(
    app: &App,
    frame: &mut Frame<'_>,
    content_w: f32,
) -> f32 {
    let Some(edit) = app.agent.history_edit.as_ref() else {
        return 72.0;
    };
    let text_w = (content_w - 28.0).max(60.0);
    let raw = edit.field.text();
    let lines = if raw.is_empty() {
        1
    } else {
        let mut total = 0usize;
        for seg in raw.split('\n') {
            if seg.is_empty() {
                total += 1;
            } else {
                total += wrap_text_lines(frame, seg, app.fonts.ui, text_w).len().max(1);
            }
        }
        total.clamp(1, 6)
    };
    let img_h = if edit.images.is_empty() {
        0.0
    } else {
        THUMB_CARD_SIZE + 8.0
    };
    10.0 + img_h + lines as f32 * AREA_LINE + 44.0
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
    let border = if focused {
        p.accent.alpha(0.55)
    } else {
        ui::hairline(p)
    };

    // 1. 复用与底部输入台一致的 16px 圆角浮起编辑卡片壳体
    ui::draw_elevated_card(
        frame,
        rect,
        ui::RADIUS_COMPOSER,
        border,
        fill,
        p.shadow,
        clip,
    );

    let mut y = rect.y + 10.0;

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

    // 3. 复用多行 `draw_area_field` 文本编辑区（自动同步 IME 候选窗光标位置）
    let toolbar_h = 38.0;
    let area_h = (rect.bottom() - toolbar_h - 4.0 - y).max(AREA_LINE);
    let area = Rect::new(rect.x + 14.0, y, (rect.w - 28.0).max(40.0), area_h);
    let wrap = wrap_area_field(app, frame, area.w, &mut edit.field, focused);
    let ph = "修改历史消息，Enter 切换分支并重发，Esc 取消…";
    let caret = draw_area_field(app, frame, area, &mut edit.field, wrap, ph, focused);
    if focused {
        app.ime.cursor = caret;
    }
    app.hits
        .agent
        .push(area.intersect(clip), AgentHit::HistoryEditInput);

    // 4. 紧凑底部工具条：左（圆形 `+` 上传文件/图片 + 分叉说明）；右（圆形 `×` 取消 + 圆形 `↑` 发送新分支）
    let tb = Rect::new(
        rect.x + 10.0,
        rect.bottom() - toolbar_h + 2.0,
        (rect.w - 20.0).max(40.0),
        28.0,
    );
    let ready = !edit.field.text().trim().is_empty() || !edit.images.is_empty();

    let send_size = 28.0;
    let send_r = Rect::new(tb.right() - send_size, tb.y, send_size, send_size);
    let send_hov = hover == Some(AgentHit::HistoryEditSubmit);
    let (send_bg, send_fg) = if ready {
        (
            if send_hov { p.text.alpha(0.86) } else { p.text },
            p.editor_bg,
        )
    } else {
        (ui::neutral_selected(p, fill), p.text_dim)
    };
    frame.rect_clipped(send_r, send_size / 2.0, send_bg, clip);
    agent_icons::send_arrow(frame, center(send_r), send_fg, send_r.intersect(clip));
    if ready {
        app.hits
            .agent
            .push(send_r.intersect(clip), AgentHit::HistoryEditSubmit);
    }

    let cancel_r = Rect::new(send_r.x - send_size - 6.0, tb.y, send_size, send_size);
    let cancel_hov = hover == Some(AgentHit::HistoryEditCancel);
    frame.rect_clipped(
        cancel_r,
        send_size / 2.0,
        if cancel_hov { p.hover } else { ui::soft_surface(p) },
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

    let plus_size = 26.0;
    let plus_r = Rect::new(tb.x + 2.0, tb.y + 1.0, plus_size, plus_size);
    let plus_hov = hover == Some(AgentHit::HistoryEditAttach);
    frame.rect_clipped(
        plus_r,
        plus_size / 2.0,
        if plus_hov { p.hover } else { ui::soft_surface(p) },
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
