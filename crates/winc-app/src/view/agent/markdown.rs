//! 【Winc Agent】【助手 Markdown 排版与静谧尾栏】复用 `winc_typeset` 渲染正文与代码块卡片，
//! 参考 Synara 排版审美提供简洁 12px 代码块外框与无噪点轮次元信息尾栏。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect, Stroke};
use unicode_segmentation::UnicodeSegmentation;
use winc_agent::transcript::Entry;
use winc_typeset::{Item, LaidBlock};

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::agent::typeset_cache::CODE_BLOCK_HEADER_H;
use crate::app::{App, Hover};
use crate::icons;
use crate::view::{draw_button, truncate_end, ui_text, ui_text_small};

/// 绘制一条助手回复条目（含独立顶栏圆角代码块与静谧元信息尾栏）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry`: 助手消息条目
/// - `done_line`: 可选轮次完成元信息文本
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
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
        // 1. 为每个代码块绘制统一 12px 圆角描边外框与轻柔顶栏（语言在左，复制/插入在右）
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
            ui::draw_bordered_card(
                frame,
                card_r,
                ui::RADIUS_SURFACE,
                ui::hairline(p),
                ui::soft_surface(p),
                clip,
            );

            let hdr = Rect::new(
                card_r.x + 1.0,
                card_r.y + 1.0,
                (card_r.w - 2.0).max(0.0),
                CODE_BLOCK_HEADER_H - 1.0,
            );
            frame.rect_clipped(
                Rect::new(hdr.x, hdr.bottom() - 1.0, hdr.w, 1.0),
                0.0,
                ui::soft_divider(p),
                clip,
            );

            let copy_hit = AgentHit::CodeCopy(cid);
            let insert_hit = AgentHit::CodeInsert(cid);
            let btn_y = hdr.y + (hdr.h - 20.0) / 2.0;
            let ins_r = Rect::new(hdr.right() - 54.0, btn_y, 48.0, 20.0);
            let copy_r = Rect::new(ins_r.x - 52.0, btn_y, 48.0, 20.0);

            let lang_lbl = if meta.lang.is_empty() {
                "code"
            } else {
                meta.lang.as_str()
            };
            let max_lang_w = (copy_r.x - hdr.x - 16.0).max(20.0);
            let lang_txt = truncate_end(frame, lang_lbl, app.fonts.ui_small, max_lang_w);
            ui_text_small(frame, app, hdr.x + 12.0, hdr, &lang_txt, p.text_dim, clip);

            let copy_hov = hover == Some(copy_hit);
            draw_button(frame, p, copy_r, clip, copy_hov, false);
            icons::copy(
                frame,
                (copy_r.x + 9.0, copy_r.y + 10.0),
                if copy_hov { p.text } else { p.text_dim },
                clip,
            );
            ui_text_small(
                frame,
                app,
                copy_r.x + 18.0,
                copy_r,
                "复制",
                if copy_hov { p.text } else { p.text_muted },
                clip,
            );
            app.hits.agent.push(copy_r.intersect(clip), copy_hit);

            let ins_hov = hover == Some(insert_hit);
            draw_button(frame, p, ins_r, clip, ins_hov, false);
            icons::plus(
                frame,
                (ins_r.x + 9.0, ins_r.y + 10.0),
                7.5,
                if ins_hov { p.text } else { p.text_muted },
                clip,
            );
            ui_text_small(
                frame,
                app,
                ins_r.x + 17.0,
                ins_r,
                "插入",
                if ins_hov { p.text } else { p.text_muted },
                clip,
            );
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
            let row = Rect::new(rect.x, y, rect.w, 21.0);
            ui_text(frame, app, row.x, row, line, p.text, clip);
            y += 21.0;
        }
        y
    };

    // 3. Synara 静谧操作与元信息尾栏（轻柔复制回复图标 + 纯淡灰元信息）
    let has_text = !entry.text.trim().is_empty();
    if has_text || done_line.is_some() {
        let foot = Rect::new(rect.x, blocks_drawn + 4.0, rect.w, 20.0);
        let mut x = foot.x;
        if has_text {
            app.hits
                .agent
                .assistant_texts
                .push((entry.id, Arc::from(entry.text.as_str())));
            let copy_hit = AgentHit::AssistantCopy(entry.id);
            let copy_r = Rect::new(x, foot.y, 22.0, 20.0);
            let copy_hov = hover == Some(copy_hit);
            draw_button(frame, p, copy_r, clip, copy_hov, false);
            icons::copy(
                frame,
                (copy_r.x + 11.0, copy_r.y + 10.0),
                if copy_hov { p.text } else { p.text_dim },
                clip,
            );
            app.hits.agent.push(copy_r.intersect(clip), copy_hit);
            x = copy_r.right() + 6.0;
        }
        if let Some(done) = done_line {
            let max_w = (foot.right() - x).max(0.0);
            if max_w > 16.0 {
                let msg = truncate_end(frame, done, app.fonts.ui_small, max_w);
                ui_text_small(frame, app, x, foot, &msg, p.text_dim, clip);
            }
        }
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

/// 按给定最大逻辑像素宽度折行（英文单词优先按空白边界回退换行，中文与超长连续标识按字素折行不切断）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `text`: 待折行文本
/// - `size`: 字号
/// - `max_w`: 最大逻辑像素宽度
///
/// 返回:
/// - 折行后的字符串列表
pub(super) fn wrap_text_lines(
    frame: &mut Frame<'_>,
    text: &str,
    size: f32,
    max_w: f32,
) -> Vec<String> {
    wrap_font_lines(frame, text, Font::ui(size), max_w)
}

/// 按指定字体与最大逻辑像素宽度折行（支持比例字体与等宽终端字体统一排版）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `text`: 待折行文本
/// - `font`: 目标测量字体（如 `Font::ui` 或 `Font::mono`）
/// - `max_w`: 最大逻辑像素宽度
///
/// 返回:
/// - 折行后的字符串列表
pub(super) fn wrap_font_lines(
    frame: &mut Frame<'_>,
    text: &str,
    font: Font,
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
            let gw = frame.measure(font, g);
            if !cur.is_empty() && cur_w + gw > max_w {
                if g == " " || g == "\t" {
                    out.push(cur.trim_end().to_owned());
                    cur.clear();
                    cur_w = 0.0;
                    continue;
                }
                if let Some(sp) = cur.rfind([' ', '\t']) {
                    let head = cur[..sp].trim_end();
                    let tail = cur[sp..].trim_start();
                    if !head.is_empty() && !tail.is_empty() {
                        let mut next = String::with_capacity(tail.len() + g.len());
                        next.push_str(tail);
                        next.push_str(g);
                        let next_w = frame.measure(font, &next);
                        if next_w <= max_w {
                            out.push(head.to_owned());
                            cur = next;
                            cur_w = next_w;
                            continue;
                        }
                    }
                }
                out.push(cur);
                cur = String::from(g);
                cur_w = gw;
            } else {
                cur.push_str(g);
                cur_w += gw;
            }
        }
        if !cur.is_empty() || out.is_empty() {
            out.push(cur);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}
