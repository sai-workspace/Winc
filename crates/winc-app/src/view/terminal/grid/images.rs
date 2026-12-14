//! 【终端】【图片绘制】按显示层次和可见区域绘制终端图像。

use super::*;

/// 绘制终端内联图片（Kitty 图形协议）。
///
/// `below_text` 为真时只画 `z < 0` 的图片（位于文字下方），为假时只画 `z >= 0` 的图片（位于文字上方）。
pub(in crate::view::terminal) fn draw_images(
    frame: &mut Frame<'_>,
    tab: &TermTab,
    grid: Rect,
    clip: Rect,
    (cell, lh): (f32, f32),
    (first, origin): (u64, f32),
    below_text: bool,
) {
    let alt = tab.modes.has(Modes::ALT_SCREEN);
    let scale = frame.scale().max(1.0);
    for (placement, img) in tab.images.iter_visible(alt, below_text) {
        let anchor = if placement.alt {
            tab.history.1 + placement.line
        } else {
            placement.line
        };
        let display_row = tab.display_of(anchor);
        if matches!(tab.row_at(display_row), Some(ViewRow::Fold(..))) {
            continue;
        }
        let x = grid.x + f32::from(placement.col) * cell + f32::from(placement.cell_x) / scale;
        let y = origin
            + (display_row as i64 - first as i64) as f32 * lh
            + f32::from(placement.cell_y) / scale;
        let box_w = f32::from(placement.cols.max(1)) * cell;
        let box_h = f32::from(placement.rows.max(1)) * lh;

        let (orig_w, orig_h) = img.original;
        let sx = placement.src_x.min(orig_w);
        let sy = placement.src_y.min(orig_h);
        let sw = if placement.src_w > 0 {
            placement.src_w.min(orig_w.saturating_sub(sx))
        } else {
            orig_w.saturating_sub(sx)
        };
        let sh = if placement.src_h > 0 {
            placement.src_h.min(orig_h.saturating_sub(sy))
        } else {
            orig_h.saturating_sub(sy)
        };
        if sw == 0 || sh == 0 {
            continue;
        }

        // 显式指定了 `c`/`r` 时在占格矩形内等比缩放；未指定时按 1:1 物理像素绘制（不放大模糊小图）。
        let (draw_w, draw_h) = if placement.fit_cells {
            let aspect = sw as f32 / sh as f32;
            if box_w / box_h > aspect {
                (box_h * aspect, box_h)
            } else {
                (box_w, box_w / aspect)
            }
        } else {
            let nat_w = sw as f32 / scale;
            let nat_h = sh as f32 / scale;
            if nat_w <= box_w && nat_h <= box_h {
                (nat_w, nat_h)
            } else {
                let s = (box_w / nat_w).min(box_h / nat_h);
                (nat_w * s, nat_h * s)
            }
        };
        let rect = Rect::new(x, y, draw_w, draw_h);
        let visible = rect.intersect(clip);
        if visible.w <= 0.0 || visible.h <= 0.0 {
            continue;
        }

        let px = &img.pixels;
        let full_source = sx == 0 && sy == 0 && sw == orig_w && sh == orig_h;
        if full_source {
            let phys_w = (rect.w * scale).round().max(1.0) as u32;
            let phys_h = (rect.h * scale).round().max(1.0) as u32;
            img.blit_scaled(phys_w, phys_h, |src| {
                if phys_w == src.width && phys_h == src.height {
                    frame.pixels((rect.x, rect.y), src.width, src.height, &src.rgba, clip);
                } else {
                    frame.pixels_scaled(rect, src.width, src.height, &src.rgba, clip);
                }
            });
        } else {
            let map = |v: u32, orig: u32, cur: u32| -> u32 {
                if orig == 0 {
                    0
                } else {
                    ((u64::from(v) * u64::from(cur)) / u64::from(orig)) as u32
                }
            };
            let cx = map(sx, orig_w, px.width).min(px.width.saturating_sub(1));
            let cy = map(sy, orig_h, px.height).min(px.height.saturating_sub(1));
            let cw = map(sw, orig_w, px.width)
                .max(1)
                .min(px.width.saturating_sub(cx));
            let ch = map(sh, orig_h, px.height)
                .max(1)
                .min(px.height.saturating_sub(cy));
            let stride = px.width as usize * 4;
            let mut crop = Vec::with_capacity(cw as usize * ch as usize * 4);
            for row_i in cy..cy + ch {
                let start = row_i as usize * stride + cx as usize * 4;
                crop.extend_from_slice(&px.rgba[start..start + cw as usize * 4]);
            }
            frame.pixels_scaled(rect, cw, ch, &crop, clip);
        }
    }
}
