//! 【Winc Agent】【输入框】共享输入区、附件、操作栏和外部工作区信息的布局。

use cpui_render::{Frame, Rect};

use super::area_scrollbar::{COMPOSER_RAIL_W, composer_line_limits, draw_composer_overflow_rail};
use super::composer_rich::{
    build_composer_field_highlights, cached_scaled_thumb, draw_attached_context_chips,
    draw_pasted_block_chips,
};
use super::composer_toolbar::draw_toolbar;
use super::composer_tray::{FOOTER_HEIGHT, draw_workspace_footer};
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::view::{
    AREA_LINE, AreaWrap, center, draw_area_field_highlighted, truncate_end, ui_text_small,
    wrap_with_images,
};

/// 粘贴图片缩略图卡片边长（逻辑像素）。
pub(super) const THUMB_CARD_SIZE: f32 = 56.0;
const CARD_OUTER_V: f32 = 10.0;
const TEXT_INSET: f32 = 14.0;
const TEXT_TOP: f32 = 12.0;
const COMPOSER_TOOLBAR_H: f32 = 44.0;
/// 粘贴图片缩略图条垂直步进高度（与 [`draw_image_thumbs_strip`] 返回增量严格一致）。
const THUMB_STRIP_STEP_H: f32 = THUMB_CARD_SIZE + 8.0;
/// 手动附加上下文胶囊条与大段粘贴折叠条的垂直步进高度。
const CHIP_STRIP_STEP_H: f32 = 27.0;

/// 输入台测量结果（由 `measure_composer_layout` 计算并直接交给 `draw_composer` 复用，避免同帧二次折行）。
pub(super) struct ComposerMeasure {
    pub(super) height: f32,
    footer_h: f32,
    area_w: f32,
    default_cap: usize,
    wrap: AreaWrap,
}

/// 依据输入行数、粘贴图片缩略图与附加文件胶囊计算输入框及工作区信息整体高度，并缓存当帧折行供绘制直接复用。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel_w`: 主工作区宽度
/// - `panel_h`: 主工作区高度
///
/// 返回:
/// - 含高度与已折行 `AreaWrap` 的 [`ComposerMeasure`]
pub(super) fn measure_composer_layout(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel_w: f32,
    panel_h: f32,
) -> ComposerMeasure {
    let (_, col_w) = ui::column_span(app, Rect::new(0.0, 0.0, panel_w, 100.0), 14.0);
    let (default_cap, active_cap) = composer_line_limits(panel_h, app.agent.composer_expanded);
    let base_w = (col_w - 2.0 * TEXT_INSET).max(40.0);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Composer);
    let mut area_w = if app.agent.composer_expanded {
        (base_w - COMPOSER_RAIL_W).max(40.0)
    } else {
        base_w
    };
    let mut wrap = wrap_with_images(
        app,
        frame,
        area_w,
        &mut composer,
        focused,
        &app.agent.attached_images,
    );
    if !app.agent.composer_expanded && wrap.lines() > default_cap {
        area_w = (base_w - COMPOSER_RAIL_W).max(40.0);
        wrap = wrap_with_images(
            app,
            frame,
            area_w,
            &mut composer,
            focused,
            &app.agent.attached_images,
        );
    }
    let lines = wrap.lines().clamp(2, active_cap);
    app.agent.composer = composer;

    let footer_h = if app.agent.child_view.is_none() && col_w >= 180.0 {
        FOOTER_HEIGHT
    } else {
        0.0
    };
    let img_h = if app.agent.attached_images.is_empty() {
        0.0
    } else {
        THUMB_STRIP_STEP_H
    };
    let ctx_h = if app.agent.attached_contexts.is_empty() {
        0.0
    } else {
        CHIP_STRIP_STEP_H
    };
    let paste_h = if app.agent.pasted_blocks.is_empty() {
        0.0
    } else {
        CHIP_STRIP_STEP_H
    };
    let height = CARD_OUTER_V
        + footer_h
        + TEXT_TOP
        + img_h
        + ctx_h
        + paste_h
        + lines as f32 * AREA_LINE
        + COMPOSER_TOOLBAR_H;
    ComposerMeasure {
        height,
        footer_h,
        area_w,
        default_cap,
        wrap,
    }
}

/// 在面板底部 `rect` 绘制与 Winc 设计系统统一的单层圆角输入台。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 输入台可用矩形
/// - `measured`: 本帧 [`measure_composer_layout`] 产出的折行与宽度结果
pub(super) fn draw_composer(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    measured: ComposerMeasure,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 1. 【Winc Agent】【输入框】工作区独立排在卡片下方，弹层仍以输入框为锚点
    let (col_x, col_w) = ui::column_span(app, rect, 14.0);
    let height = rect.h - CARD_OUTER_V;
    let footer_h = if height >= measured.footer_h + TEXT_TOP + AREA_LINE + COMPOSER_TOOLBAR_H {
        measured.footer_h
    } else {
        0.0
    };
    let card = Rect::new(col_x, rect.y + 4.0, col_w, (height - footer_h).max(0.0));
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Composer);
    let fill = ui::composer_surface(p);
    ui::draw_composer_card(frame, card, p, rect);
    if footer_h > 0.0 {
        draw_workspace_footer(app, frame, card, hover);
    }
    app.hits.agent.composer_card = Some(card);
    let mut y = card.y + TEXT_TOP;

    // 2. 粘贴图片真实缩略图预览行（展示 `frame.pixels` 圆角图块 + 右上角删除 `×`）
    if !app.agent.attached_images.is_empty() {
        y = draw_attached_image_thumbs(app, frame, card, rect, y, hover);
    }

    // 3. 手动附加的编辑器上下文胶囊与大段粘贴折叠胶囊条
    if !app.agent.attached_contexts.is_empty() {
        y = draw_attached_context_chips(app, frame, card, rect, y);
    }
    if !app.agent.pasted_blocks.is_empty() {
        y = draw_pasted_block_chips(app, frame, card, rect, y);
    }

    // 4. 多行对话输入区（直接复用测量阶段折行结果，避免同帧二次折行）
    let toolbar_h = COMPOSER_TOOLBAR_H;
    let area_h = (card.bottom() - toolbar_h - y).max(AREA_LINE);
    let default_cap = measured.default_cap;
    let area_w = measured.area_w;
    let wrap = measured.wrap;
    let image_labels: Vec<String> = app
        .agent
        .attached_images
        .iter()
        .map(|img| img.label.clone())
        .collect();
    let pasted_labels: Vec<String> = app
        .agent
        .pasted_blocks
        .iter()
        .map(|blk| blk.label.clone())
        .collect();
    let highlights = build_composer_field_highlights(
        p,
        fill,
        app.agent.composer.text(),
        &image_labels,
        &pasted_labels,
        &app.agent.composer_committed_atoms,
    );
    let total_lines = wrap.lines();
    let area = Rect::new(card.x + TEXT_INSET, y, area_w, area_h);
    let ph_raw = if app.agent.child_view.is_some() {
        "输入发给当前 Worker 的消息…"
    } else if app.agent.busy {
        "输入内容插话引导，或排队执行…"
    } else if app.agent.active_bot.is_some() {
        "发送消息，或交给 Bot 一件事…"
    } else {
        "有问题尽管问，@ 或 /"
    };
    // 1. 【输入预测】【绘制预览】给按键提示预留宽度，仅裁剪显示内容，不改动输入框和光标
    let width = (area.w - 4.0).max(20.0);
    let ph = if let Some(text) = app.visible_agent_prediction() {
        let hint = if !focused || width < 72.0 {
            ""
        } else if width < 180.0 {
            "   Tab"
        } else {
            "   Tab 接受"
        };
        let room = width - frame.measure(cpui_render::Font::ui(app.fonts.ui), hint);
        let mut preview = truncate_end(frame, text, app.fonts.ui, room).into_owned();
        preview.push_str(hint);
        std::borrow::Cow::Owned(preview)
    } else {
        truncate_end(frame, ph_raw, app.fonts.ui, width)
    };
    let mut composer = std::mem::take(&mut app.agent.composer);
    let caret = draw_area_field_highlighted(
        app,
        frame,
        area,
        &mut composer,
        wrap,
        &ph,
        focused,
        &highlights,
    );
    app.agent.composer = composer;
    if focused {
        app.ime.cursor = caret;
    }
    app.hits
        .agent
        .push(area.intersect(rect), AgentHit::ComposerInput);
    draw_composer_overflow_rail(app, frame, card, rect, area, total_lines, default_cap, fill);

    // 5. 【Winc Agent】【输入框】工具栏保持固定高度，正文向上扩展
    draw_toolbar(app, frame, card, rect, total_lines, default_cap, hover);
}

/// 在输入台顶部绘制粘贴图片的真实圆角缩略图卡片（支持点击右上角 `×` 移除）。
fn draw_attached_image_thumbs(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    outer_clip: Rect,
    y: f32,
    hover: Option<AgentHit>,
) -> f32 {
    let images = std::mem::take(&mut app.agent.attached_images);
    let next_y = draw_image_thumbs_strip(
        app,
        frame,
        &images,
        card,
        outer_clip,
        y,
        hover,
        AgentHit::ComposerPreviewImage,
        AgentHit::ComposerRemoveImage,
    );
    app.agent.attached_images = images;
    next_y
}

/// 可复用的圆角图片缩略图条渲染器（供底部输入台与历史消息就地编辑卡片共享）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `images`: 待渲染的图片附件列表
/// - `card`: 所属编辑卡片矩形
/// - `outer_clip`: 外层可视区裁剪框
/// - `y`: 缩略图行顶边纵坐标
/// - `hover`: 当前悬停控件
/// - `preview_hit`: 点击缩略图查看原图对应的命中构造器
/// - `remove_hit`: 点击右上角 `×` 移除图片对应的命中构造器
///
/// 返回:
/// - 缩略图行下方的下一块内容起始纵坐标
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_image_thumbs_strip(
    app: &mut App,
    frame: &mut Frame<'_>,
    images: &[crate::app::agent::AttachedImage],
    card: Rect,
    outer_clip: Rect,
    y: f32,
    hover: Option<AgentHit>,
    preview_hit: impl Fn(usize) -> AgentHit,
    remove_hit: impl Fn(usize) -> AgentHit,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let scale = frame.scale().max(1.0);
    let mut cx = card.x + 12.0;
    let max_x = card.right() - 12.0;
    let count = images.len().max(1) as f32;
    let size = ((max_x - cx + 10.0) / count - 10.0)
        .floor()
        .clamp(20.0, THUMB_CARD_SIZE);

    for (idx, img) in images.iter().enumerate() {
        if cx + size > max_x {
            break;
        }
        let tile = Rect::new(cx, y, size, size);
        let p_hit = preview_hit(idx);
        let r_hit = remove_hit(idx);
        let preview_hov = hover == Some(p_hit);
        let remove_hov = hover == Some(r_hit);
        let border_col = if remove_hov {
            p.error.alpha(0.55)
        } else if preview_hov {
            p.accent.alpha(0.65)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(
            frame,
            tile,
            10.0,
            border_col,
            ui::soft_surface(p),
            card.intersect(outer_clip),
        );
        if let Some(px) = &img.thumb {
            let inner = tile.inset(3.0, 3.0);
            let target_side = (inner.w * scale).round().max(1.0) as u32;
            let factor = (target_side as f32 / px.width.max(1) as f32)
                .min(target_side as f32 / px.height.max(1) as f32)
                .min(1.0);
            let tw = ((px.width as f32 * factor).round().max(1.0)) as u32;
            let th = ((px.height as f32 * factor).round().max(1.0)) as u32;
            // 1. 原始尺寸直接零拷贝绘制；需要缩放时走有界 LRU 缩略图缓存避免每帧双线性重采样
            if tw == px.width && th == px.height {
                let draw_w = px.width as f32 / scale;
                let draw_h = px.height as f32 / scale;
                let ox = inner.x + (inner.w - draw_w) / 2.0;
                let oy = inner.y + (inner.h - draw_h) / 2.0;
                frame.pixels(
                    (ox, oy),
                    px.width,
                    px.height,
                    &px.rgba,
                    inner.intersect(outer_clip),
                );
            } else {
                let scaled = cached_scaled_thumb(px, tw, th);
                let draw_w = scaled.width as f32 / scale;
                let draw_h = scaled.height as f32 / scale;
                let ox = inner.x + (inner.w - draw_w) / 2.0;
                let oy = inner.y + (inner.h - draw_h) / 2.0;
                frame.pixels(
                    (ox, oy),
                    scaled.width,
                    scaled.height,
                    &scaled.rgba,
                    inner.intersect(outer_clip),
                );
            }
        }
        // 2. 【Winc Agent】【图片序号】采用稳定引用编号，删除前一张时保持对应关系
        let number = img
            .label
            .strip_prefix("[图片 ")
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or("#");
        let label_w = frame
            .measure(cpui_render::Font::ui(app.fonts.ui_small), number)
            .ceil()
            + 6.0;
        let badge = Rect::new(
            tile.x + 1.0,
            tile.bottom() - 16.0,
            label_w.min(tile.w - 2.0),
            15.0,
        );
        frame.rect_clipped(badge, 4.0, p.popup_bg.alpha(0.94), tile);
        ui_text_small(
            frame,
            app,
            badge.x + 3.0,
            badge,
            number,
            p.text,
            badge.intersect(outer_clip),
        );

        // 先登记缩略图本体热区（点击查看原图），再登记右上角关闭钮热区（后入栈优先命中）
        app.hits.agent.push(tile.intersect(outer_clip), p_hit);

        let close_r = Rect::new(tile.right() - 10.0, tile.y - 6.0, 16.0, 16.0);
        ui::draw_bordered_card(
            frame,
            close_r,
            8.0,
            ui::hairline(p),
            if remove_hov { p.error } else { p.popup_bg },
            card.intersect(outer_clip),
        );
        icons::close(
            frame,
            center(close_r),
            4.6,
            if remove_hov {
                p.text_on_accent
            } else {
                p.text_muted
            },
            card.intersect(outer_clip),
        );
        let close_hit_r = close_r.inset(-2.0, -2.0);
        app.hits
            .agent
            .push(close_hit_r.intersect(outer_clip), r_hit);
        cx += size + 10.0;
    }

    y + THUMB_CARD_SIZE + 8.0
}
