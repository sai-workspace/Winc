//! 【Winc Agent】【内置图片查看器浮层渲染】
//! 绘制克制紧凑的原生看图浮卡：
//! - 顶栏：图片标题、当前尺寸（宽×高）、旋转角度徽标与关闭按钮；
//! - 中央画布：深浅自适应画布底色、透明图棋盘格底纹、高质量缩小缓存/无损放大图像绘制与拖拽热区；
//! - 底栏：逆时针/顺时针 90° 旋转、缩小/缩放比复位/放大、1:1 原始比例与外部打开按钮（纯矢量图标，零 Emoji）。

use cpui_render::{Color, Frame, Rect};

use crate::app::agent::image_viewer::ImageViewerHit;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{center, draw_button, truncate_end, ui_text, ui_text_small};

/// 透明底棋盘格单格逻辑像素尺寸。
const CHECKER_TILE: f32 = 8.0;
/// 缩小缓存允许生成的最大单边物理像素上限，防止高 DPI 大图占用过多内存。
const SCALED_CACHE_MAX_EDGE: u32 = 2400;

/// 绘制内置图片查看器模态卡片。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::ImageViewer(st) = &mut modal {
        // 1. 顶部紧凑信息栏（标题 + 尺寸与旋转角 + 关闭按钮）
        let head = Rect::new(card.x + 14.0, card.y + 8.0, (card.w - 28.0).max(120.0), 28.0);
        let close_r = Rect::new(head.right() - 26.0, head.y + 1.0, 26.0, 26.0);
        draw_button(
            frame,
            p,
            close_r,
            head,
            hover == Some(AgentHit::ModalClose),
            false,
        );
        icons::close(frame, center(close_r), 8.0, p.text_muted, head);
        app.hits.agent.push(close_r, AgentHit::ModalClose);

        let rot_deg = st.rotation_degrees();
        let meta = if rot_deg == 0 {
            format!("{} × {}", st.rotated.width, st.rotated.height)
        } else {
            format!("{} × {} · {}°", st.rotated.width, st.rotated.height, rot_deg)
        };
        let meta_w = (meta.len() as f32 * 7.2 + 12.0).min((head.w - 60.0).max(40.0));
        let title_w = (close_r.x - head.x - meta_w - 14.0).max(40.0);
        let shown_title = truncate_end(frame, &st.label, app.fonts.ui, title_w);
        ui_text(frame, app, head.x + 2.0, head, &shown_title, p.text, head);
        let meta_r = Rect::new(close_r.x - meta_w - 6.0, head.y, meta_w, head.h);
        let shown_meta = truncate_end(frame, &meta, app.fonts.ui_small, meta_r.w);
        ui_text_small(frame, app, meta_r.x, meta_r, &shown_meta, p.text_dim, head);

        let top_div = Rect::new(card.x, head.bottom() + 6.0, card.w, 1.0);
        frame.rect(top_div, ui::soft_divider(p));

        // 2. 底部工具栏外框定位，剩余中间全部归属可拖拽图片画布
        let bar_h = 38.0;
        let bot_div_y = (card.bottom() - bar_h - 1.0).max(top_div.bottom() + 64.0);
        let stage = Rect::new(
            card.x + 1.0,
            top_div.bottom(),
            (card.w - 2.0).max(60.0),
            (bot_div_y - top_div.bottom()).max(60.0),
        );
        st.stage_rect = stage;
        if st.fit_mode {
            st.zoom = st.fit_scale(stage);
        }
        st.clamp_pan();

        let stage_bg = if p.dark {
            ui::tinted_surface(p.popup_bg, Color::hex(0x000000), 0.34)
        } else {
            ui::tinted_surface(p.popup_bg, p.text_dim, 0.06)
        };
        frame.rect_clipped(stage, 0.0, stage_bg, stage);

        // 3. 计算目标绘制矩形并先绘 1px 细外框，再依次渲染透明棋盘格与图像像素
        let img_rect = st.image_rect(stage);
        let visible = img_rect.intersect(stage);
        if visible.w > 0.0 && visible.h > 0.0 {
            let outline = Rect::new(
                img_rect.x - 1.0,
                img_rect.y - 1.0,
                img_rect.w + 2.0,
                img_rect.h + 2.0,
            );
            ui::draw_bordered_card(frame, outline, 2.0, ui::hairline(p), stage_bg, stage);

            if st.has_transparency {
                let (base, over) = (p.selected_inactive, p.hover);
                let mix = |b: f32, o: f32| b + (o - b) * over.a;
                let tinted = Color {
                    r: mix(base.r, over.r),
                    g: mix(base.g, over.g),
                    b: mix(base.b, over.b),
                    a: base.a,
                };
                frame.checker(img_rect, CHECKER_TILE, (tinted, base), stage);
            }

            let dpr = frame.scale().max(1.0);
            let phys_w = (img_rect.w * dpr).round().max(1.0) as u32;
            let phys_h = (img_rect.h * dpr).round().max(1.0) as u32;
            let rot = &st.rotated;
            let use_downscaled = phys_w < rot.width
                && phys_h < rot.height
                && phys_w <= SCALED_CACHE_MAX_EDGE
                && phys_h <= SCALED_CACHE_MAX_EDGE;

            if use_downscaled {
                let key = (phys_w, phys_h, st.rotation_quarters);
                let cache_hit = st.scaled_cache.as_ref().is_some_and(|(k, _)| *k == key);
                if !cache_hit {
                    let resized = winc_preview::image::resize(rot, phys_w, phys_h);
                    st.scaled_cache = Some((key, resized));
                }
                if let Some((_, px)) = st.scaled_cache.as_ref() {
                    frame.pixels_scaled(img_rect, px.width, px.height, &px.rgba, stage);
                }
            } else {
                frame.pixels_scaled(img_rect, rot.width, rot.height, &rot.rgba, stage);
            }
        }

        // 画布整体注册拖拽与双击缩放热区
        app.hits
            .agent
            .push(stage, AgentHit::ImageViewer(ImageViewerHit::Stage));

        // 4. 底部紧凑工具栏（左旋转 / 右旋转 | 缩小 / 缩放比(适配) / 放大 / 1:1 | 系统打开）
        let bot_div = Rect::new(card.x, bot_div_y, card.w, 1.0);
        frame.rect(bot_div, ui::soft_divider(p));
        let bar = Rect::new(card.x + 12.0, bot_div.bottom() + 5.0, (card.w - 24.0).max(120.0), 28.0);
        let zoom_pct = (st.effective_zoom(stage) * 100.0).round() as i32;
        draw_toolbar(app, frame, bar, zoom_pct, hover);
    }

    app.agent.modal = Some(modal);
}

/// 绘制底部居中紧凑操作栏，并返回各控件命中热区。
fn draw_toolbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    bar: Rect,
    zoom_pct: i32,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let btn_h = 26.0;
    let btn_y = bar.y + (bar.h - btn_h) / 2.0;
    let icon_w = 28.0;
    let pct_w = 54.0;
    let one_w = 34.0;
    let gap = 4.0;
    let sep_w = 11.0;

    // 居中排布全部工具按钮组：旋转(2) | 缩放(4) | 外部打开(1)
    let group_w = icon_w * 2.0
        + gap
        + sep_w
        + icon_w
        + gap
        + pct_w
        + gap
        + icon_w
        + gap
        + one_w
        + sep_w
        + icon_w;
    let mut x = (bar.x + (bar.w - group_w) / 2.0).max(bar.x);

    // 1. 逆时针旋转 90°
    let rot_l_r = Rect::new(x, btn_y, icon_w, btn_h);
    let rot_l_hit = AgentHit::ImageViewer(ImageViewerHit::RotateLeft);
    draw_button(frame, &p, rot_l_r, bar, hover == Some(rot_l_hit), false);
    icons::rollback(frame, center(rot_l_r), p.text, bar);
    app.hits.agent.push(rot_l_r.intersect(bar), rot_l_hit);
    x += icon_w + gap;

    // 2. 顺时针旋转 90°
    let rot_r_r = Rect::new(x, btn_y, icon_w, btn_h);
    let rot_r_hit = AgentHit::ImageViewer(ImageViewerHit::RotateRight);
    draw_button(frame, &p, rot_r_r, bar, hover == Some(rot_r_hit), false);
    icons::refresh(frame, center(rot_r_r), p.text, bar);
    app.hits.agent.push(rot_r_r.intersect(bar), rot_r_hit);
    x += icon_w;

    // 分隔竖线
    frame.rect_clipped(
        Rect::new(x + 5.0, btn_y + 5.0, 1.0, btn_h - 10.0),
        0.0,
        ui::soft_divider(&p),
        bar,
    );
    x += sep_w;

    // 3. 缩小
    let out_r = Rect::new(x, btn_y, icon_w, btn_h);
    let out_hit = AgentHit::ImageViewer(ImageViewerHit::ZoomOut);
    draw_button(frame, &p, out_r, bar, hover == Some(out_hit), false);
    icons::minus(frame, center(out_r), 9.0, p.text, bar);
    app.hits.agent.push(out_r.intersect(bar), out_hit);
    x += icon_w + gap;

    // 4. 当前缩放百分比（点击恢复适配窗口）
    let pct_r = Rect::new(x, btn_y, pct_w, btn_h);
    let pct_hit = AgentHit::ImageViewer(ImageViewerHit::ResetFit);
    draw_button(frame, &p, pct_r, bar, hover == Some(pct_hit), false);
    let pct_txt = format!("{zoom_pct}%");
    let pct_w_txt = frame.measure(cpui_render::Font::ui(app.fonts.ui_small), &pct_txt);
    ui_text_small(
        frame,
        app,
        pct_r.x + (pct_r.w - pct_w_txt) / 2.0,
        pct_r,
        &pct_txt,
        p.text,
        pct_r.intersect(bar),
    );
    app.hits.agent.push(pct_r.intersect(bar), pct_hit);
    x += pct_w + gap;

    // 5. 放大
    let in_r = Rect::new(x, btn_y, icon_w, btn_h);
    let in_hit = AgentHit::ImageViewer(ImageViewerHit::ZoomIn);
    draw_button(frame, &p, in_r, bar, hover == Some(in_hit), false);
    icons::plus(frame, center(in_r), 9.0, p.text, bar);
    app.hits.agent.push(in_r.intersect(bar), in_hit);
    x += icon_w + gap;

    // 6. 1:1 原始像素倍率
    let one_r = Rect::new(x, btn_y, one_w, btn_h);
    let one_hit = AgentHit::ImageViewer(ImageViewerHit::ActualSize);
    draw_button(frame, &p, one_r, bar, hover == Some(one_hit), false);
    let one_txt = "1:1";
    let one_w_txt = frame.measure(cpui_render::Font::ui(app.fonts.ui_small), one_txt);
    ui_text_small(
        frame,
        app,
        one_r.x + (one_r.w - one_w_txt) / 2.0,
        one_r,
        one_txt,
        p.text_muted,
        one_r.intersect(bar),
    );
    app.hits.agent.push(one_r.intersect(bar), one_hit);
    x += one_w;

    // 分隔竖线
    frame.rect_clipped(
        Rect::new(x + 5.0, btn_y + 5.0, 1.0, btn_h - 10.0),
        0.0,
        ui::soft_divider(&p),
        bar,
    );
    x += sep_w;

    // 7. 使用系统默认看图器打开
    let ext_r = Rect::new(x, btn_y, icon_w, btn_h);
    let ext_hit = AgentHit::ImageViewer(ImageViewerHit::OpenExternal);
    draw_button(frame, &p, ext_r, bar, hover == Some(ext_hit), false);
    icons::external(frame, center(ext_r), p.text_muted, bar);
    app.hits.agent.push(ext_r.intersect(bar), ext_hit);
}
