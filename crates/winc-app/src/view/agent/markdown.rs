//! Agent 助手消息 Markdown 排版绘制（`winc_typeset`）与多端字素折行辅助。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect, Stroke};
use unicode_segmentation::UnicodeSegmentation;
use winc_agent::transcript::Entry;
use winc_typeset::{Item, LaidBlock};

use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::view::{draw_button, truncate_end, ui_text, ui_text_small};

/// 绘制一条助手回复条目（优先使用预排版 Markdown 块并在代码块顶部提供 语言/复制/插入 操作条）。
pub(super) fn draw_assistant_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    done_line: Option<&str>,
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let blocks_drawn = if let Some(cached) = app.agent.markdown_cache.entries.get(&entry.id) {
        let mut cy = rect.y;
        for block in &cached.blocks {
            draw_laid_block(frame, block, rect.x, cy, clip);
            cy += block.height;
        }
        // 1. 在各独立代码块顶部右侧放置语言标识与 复制 / 插入 按钮
        for (idx, meta) in cached.code_blocks.iter().enumerate() {
            let cid = (entry.id << 16) ^ (idx as u64);
            app.hits
                .agent
                .code_blocks
                .push((cid, Arc::from(meta.code.as_str())));
            let bar_y = rect.y + meta.top_y + 4.0;
            if bar_y + 20.0 < clip.y || bar_y > clip.bottom() {
                continue;
            }
            let copy_hit = AgentHit::CodeCopy(cid);
            let insert_hit = AgentHit::CodeInsert(cid);
            let ins_r = Rect::new(rect.right() - 44.0, bar_y, 38.0, 18.0);
            let copy_r = Rect::new(ins_r.x - 40.0, bar_y, 36.0, 18.0);
            if !meta.lang.is_empty() {
                let lw = frame.measure(Font::ui(app.fonts.ui_small), &meta.lang);
                let lx = copy_r.x - lw - 8.0;
                if lx > rect.x + 8.0 {
                    ui_text_small(
                        frame,
                        app,
                        lx,
                        Rect::new(lx, bar_y, lw, 18.0),
                        &meta.lang,
                        p.text_dim,
                        clip,
                    );
                }
            }
            draw_button(frame, p, copy_r, clip, hover == Some(copy_hit), false);
            ui_text_small(frame, app, copy_r.x + 6.0, copy_r, "复制", p.text_muted, clip);
            app.hits.agent.push(copy_r.intersect(clip), copy_hit);

            draw_button(frame, p, ins_r, clip, hover == Some(insert_hit), false);
            ui_text_small(frame, app, ins_r.x + 6.0, ins_r, "插入", p.accent, clip);
            app.hits.agent.push(ins_r.intersect(clip), insert_hit);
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
        let foot = Rect::new(rect.x, blocks_drawn + 2.0, rect.w, 18.0);
        let msg = truncate_end(frame, done, app.fonts.ui_small, foot.w);
        ui_text_small(frame, app, foot.x, foot, &msg, p.text_dim, clip);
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
