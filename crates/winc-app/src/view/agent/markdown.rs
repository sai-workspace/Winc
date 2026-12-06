//! Agent 助手消息 Markdown 排版绘制（`winc_typeset`）与多端字素折行辅助。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect, Stroke};
use unicode_segmentation::UnicodeSegmentation;
use winc_agent::transcript::Entry;
use winc_typeset::{Item, LaidBlock};

use super::ui;
use crate::app::agent::typeset_cache::CODE_BLOCK_HEADER_H;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{draw_button, truncate_end, ui_text, ui_text_small};

/// 绘制一条助手回复条目（复用预排版 Markdown 块并在代码块顶部提供带矢量图标的 语言 / 复制 / 插入 操作胶囊）。
pub(super) fn draw_assistant_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    done_line: Option<&str>,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let blocks_drawn = if let Some(cached) = app.agent.markdown_cache.entries.get(&entry.id) {
        // 1. 为每个独立代码块绘制统一的圆角描边外框与独立顶栏（语言标签在左，复制/插入在右，不遮挡长代码行）
        for (idx, meta) in cached.code_blocks.iter().enumerate() {
            let cid = (entry.id << 16) ^ (idx as u64);
            app.hits
                .agent
                .code_blocks
                .push((cid, Arc::from(meta.code.as_str())));
            let card_y = rect.y + meta.top_y;
            let card_h = CODE_BLOCK_HEADER_H + meta.body_h + 1.0;
            let card_r = Rect::new(rect.x, card_y, rect.w, card_h);
            if card_r.bottom() < clip.y || card_r.y > clip.bottom() {
                continue;
            }
            ui::draw_bordered_card(frame, card_r, RADIUS_ROW + 1.0, p.separator, p.group_bg, clip);

            let hdr = Rect::new(
                card_r.x + 1.0,
                card_r.y + 1.0,
                (card_r.w - 2.0).max(0.0),
                CODE_BLOCK_HEADER_H - 1.0,
            );
            let hdr_bg = ui::tinted_surface(p.group_bg, p.text, 0.025);
            frame.rect_corners(hdr, [RADIUS_ROW, RADIUS_ROW, 0.0, 0.0], hdr_bg, clip);
            frame.rect_clipped(
                Rect::new(hdr.x, hdr.bottom() - 1.0, hdr.w, 1.0),
                0.0,
                p.separator,
                clip,
            );

            let copy_hit = AgentHit::CodeCopy(cid);
            let insert_hit = AgentHit::CodeInsert(cid);
            let btn_y = hdr.y + (hdr.h - 20.0) / 2.0;
            let ins_r = Rect::new(hdr.right() - 56.0, btn_y, 50.0, 20.0);
            let copy_r = Rect::new(ins_r.x - 54.0, btn_y, 50.0, 20.0);

            let lang_lbl = if meta.lang.is_empty() {
                "code"
            } else {
                meta.lang.as_str()
            };
            let max_lang_w = (copy_r.x - hdr.x - 16.0).max(20.0);
            let lang_txt = truncate_end(frame, lang_lbl, app.fonts.ui_small, max_lang_w);
            ui_text_small(frame, app, hdr.x + 10.0, hdr, &lang_txt, p.text_dim, clip);

            ui::draw_bordered_card(
                frame,
                copy_r,
                5.0,
                p.separator,
                ui::elevated_surface(p),
                clip,
            );
            draw_button(frame, p, copy_r, clip, hover == Some(copy_hit), false);
            icons::copy(frame, (copy_r.x + 10.0, copy_r.y + 10.0), p.text_muted, clip);
            ui_text_small(frame, app, copy_r.x + 19.0, copy_r, "复制", p.text_muted, clip);
            app.hits.agent.push(copy_r.intersect(clip), copy_hit);

            ui::draw_bordered_card(
                frame,
                ins_r,
                5.0,
                p.accent.alpha(0.35),
                ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.08),
                clip,
            );
            draw_button(frame, p, ins_r, clip, hover == Some(insert_hit), false);
            icons::plus(frame, (ins_r.x + 10.0, ins_r.y + 10.0), 8.0, p.accent, clip);
            ui_text_small(frame, app, ins_r.x + 18.0, ins_r, "插入", p.accent, clip);
            app.hits.agent.push(ins_r.intersect(clip), insert_hit);
        }

        // 2. 按缓存精确纵横偏移绘制全部 Markdown 排版块
        for (top_y, left_x, block) in &cached.blocks {
            draw_laid_block(frame, block, rect.x + *left_x, rect.y + *top_y, clip);
        }
        rect.y + cached.total_height
    } else {
        let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, rect.w);
        let mut y = rect.y;
        for line in &lines {
            let row = Rect::new(rect.x, y, rect.w, 20.0);
            ui_text(frame, app, row.x, row, line, p.text, clip);
            y += 20.0;
        }
        y
    };

    if let Some(done) = done_line {
        let foot = Rect::new(rect.x, blocks_drawn + 4.0, rect.w, 18.0);
        let msg = truncate_end(frame, done, app.fonts.ui_small, foot.w - 16.0);
        icons::done(frame, (foot.x + 6.0, foot.y + 9.0), p.git_added, clip);
        ui_text_small(frame, app, foot.x + 16.0, foot, &msg, p.text_dim, clip);
    }
}

fn draw_laid_block(
    frame: &mut Frame<'_>,
    block: &Arc<LaidBlock>,
    left: f32,
    top: f32,
    clip: Rect,
) {
    if top + block.height < clip.y || top > clip.bottom() {
        return;
    }
    let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);
    for item in &block.items {
        match item {
            Item::Text {
                x,
                baseline,
                text,
                font,
                color,
                ..
            } => {
                text.draw(frame, *font, (left + x, top + baseline), *color, clip);
            }
            Item::Fill {
                rect,
                color,
                radius,
            } => {
                frame.rect_clipped(at(rect), *radius, *color, clip);
            }
            Item::Corners { rect, color, radii } => {
                frame.rect_corners(at(rect), *radii, *color, clip);
            }
            Item::Path {
                strokes,
                width,
                color,
                ..
            } => {
                let moved: Vec<Stroke> = strokes
                    .iter()
                    .map(|&s| winc_typeset::shift(s, left, top))
                    .collect();
                frame.stroke(&moved, *width, *color, clip);
            }
            Item::Polygon { points, color, .. } => {
                let moved: Vec<(f32, f32)> = points
                    .iter()
                    .map(|&(x, y)| (x + left, y + top))
                    .collect();
                frame.polygon(&moved, *color, clip);
            }
            Item::Table { .. }
            | Item::Spot { .. }
            | Item::Image { .. }
            | Item::Code { .. }
            | Item::Link { .. }
            | Item::Check { .. } => {}
        }
    }
}

/// 按给定最大逻辑像素宽度折行（支持中英混排字素不切断）。
pub(super) fn wrap_text_lines(
    frame: &mut Frame<'_>,
    text: &str,
    size: f32,
    max_w: f32,
) -> Vec<String> {
    let max_w = max_w.max(40.0);
    let mut out = Vec::new();
    for para in text.split('\n') {
        if para.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        let mut cur_w = 0.0;
        for g in para.graphemes(true) {
            let gw = frame.measure(Font::ui(size), g);
            if !cur.is_empty() && cur_w + gw > max_w {
                out.push(cur);
                cur = String::from(g);
                cur_w = gw;
            } else {
                cur.push_str(g);
                cur_w += gw;
            }
        }
        out.push(cur);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}
