//! 【Winc Agent】【助手 Markdown 排版与静谧尾栏】复用 `winc_typeset` 渲染正文与代码块卡片，
//! 参考 Synara 排版审美提供简洁 12px 代码块外框与无噪点轮次元信息尾栏。

use std::sync::Arc;

use cpui_render::{Color, Font, Frame, Rect, Stroke};
use winc_agent::transcript::Entry;
use winc_typeset::{Item, LaidBlock};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::agent::hits::{AgentHits, AssistantTextBox};
use crate::app::agent::path_links::decode_local_path_url;
use crate::app::agent::typeset_cache::CODE_BLOCK_HEADER_H;
use crate::app::preview::markdown::laid::line_box;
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
    // 【Winc Agent】【回复绘制】时间线比阅读列宽，绘制与点击区域都应限制在本条消息内
    let clip = clip.intersect(rect);
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let has_text = !entry.text.trim().is_empty();
    let mut cached_source_arc: Option<Arc<str>> = None;
    let blocks_drawn = if !has_text {
        rect.y
    } else if let Some(cached) = app.agent.markdown_cache.entries.get(&entry.id) {
        cached_source_arc = Some(Arc::clone(&cached.source_arc));
        // 1. 为每个可见代码块绘制统一 12px 圆角描边外框与轻柔顶栏（语言在左，复制/插入在右）
        for (idx, meta) in cached.code_blocks.iter().enumerate() {
            let card_y = rect.y + meta.top_y;
            let card_h = CODE_BLOCK_HEADER_H + meta.body_h + 1.0;
            let card_r = Rect::new(rect.x, card_y, rect.w, card_h);
            if card_r.bottom() < clip.y || card_r.y > clip.bottom() {
                continue;
            }
            let cid = (entry.id << 16) ^ (idx as u64);
            app.hits.agent.code_blocks.push((cid, Arc::clone(&meta.code)));
            ui::draw_bordered_card(
                frame,
                card_r,
                ui::RADIUS_SURFACE,
                ui::hairline(p),
                ui::soft_surface(p),
                clip,
            );
            app.hits
                .agent
                .code_block_rects
                .push((card_r.intersect(clip), cid));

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

        // 2. 记录本条助手正文的可拖选外框并按字符选区绘制原生选中高亮与全部排版块
        let body_box = Rect::new(rect.x, rect.y, rect.w, cached.total_height);
        let sel_range = app.agent_text_selection_for_entry(entry.id, cached.total_chars);
        app.hits.agent.assistant_boxes.push(AssistantTextBox {
            entry_id: entry.id,
            rect: body_box,
        });
        for (idx, (top_y, left_x, block)) in cached.blocks.iter().enumerate() {
            let block_start = cached.block_starts.get(idx).copied().unwrap_or(0);
            draw_laid_block(
                frame,
                block,
                rect.x + *left_x,
                rect.y + *top_y,
                block_start,
                sel_range,
                p.selection,
                p.editor_bg,
                p.accent,
                p.dark,
                hover,
                &mut app.hits.agent,
                clip,
            );
        }
        rect.y + cached.total_height
    } else {
        let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, rect.w);
        let mut y = rect.y;
        for line in lines.iter() {
            let row = Rect::new(rect.x, y, rect.w, 21.0);
            if row.bottom() >= clip.y && row.y <= clip.bottom() {
                ui_text(frame, app, row.x, row, line, p.text, clip);
            }
            y += 21.0;
        }
        y
    };

    // 3. 静谧轮次完成元信息尾栏（仅展示 ▣ 完整指标行，复用缓存 Arc 零全量文本拷贝）
    if has_text {
        let arc = cached_source_arc.unwrap_or_else(|| Arc::from(entry.text.as_str()));
        app.hits.agent.assistant_texts.push((entry.id, arc));
    }
    if let Some(done) = done_line {
        let foot_y = if has_text { blocks_drawn + 4.0 } else { rect.y + 2.0 };
        let foot = Rect::new(rect.x, foot_y, rect.w, 20.0);
        let trimmed = done.trim();
        let clean_done = trimmed
            .strip_prefix("▣ ")
            .or_else(|| trimmed.strip_prefix('▣'))
            .map(str::trim_start)
            .unwrap_or(trimmed);
        if foot.w > 28.0 && !clean_done.is_empty() {
            agent_icons::turn_done_box(
                frame,
                (foot.x + 4.5, foot.y + foot.h / 2.0),
                p.text_dim.alpha(0.9),
                clip,
            );
            let tx = foot.x + 13.0;
            let max_w = (foot.right() - tx).max(0.0);
            if max_w > 16.0 {
                let msg = truncate_end(frame, clean_done, app.fonts.ui_small, max_w);
                ui_text_small(frame, app, tx, foot, &msg, p.text_dim, clip);
            }
        }
    }
}

/// 单个可点击本地路径片段在当前排版块内的几何与悬停元信息。
struct PathLinkSpan {
    /// 相对当前排版块原点的链接包围盒。
    local_rect: Rect,
    /// 与该链接对应的 `Style::CODE` 胶囊 `Item::Fill` 下标（显式非代码链接为 `None`）。
    fill_idx: Option<usize>,
    /// 本帧是否处于鼠标悬停态。
    hovered: bool,
}

/// 判断排版块中的 `Item::Fill` 是否属于指定路径链接的代码胶囊底框。
fn is_code_pill_for_link(fill_rect: Rect, radius: f32, link_rect: Rect) -> bool {
    if radius < 3.0 {
        return false;
    }
    let cx = fill_rect.x + fill_rect.w * 0.5;
    let cy = fill_rect.y + fill_rect.h * 0.5;
    cx >= link_rect.x - 3.0
        && cx <= link_rect.right() + 3.0
        && cy >= link_rect.y - 3.0
        && cy <= link_rect.bottom() + 3.0
}

#[allow(clippy::too_many_arguments)]
fn draw_laid_block(
    frame: &mut Frame<'_>,
    block: &Arc<LaidBlock>,
    left: f32,
    top: f32,
    block_start: usize,
    selection: Option<(usize, usize)>,
    selection_color: Color,
    surface: Color,
    accent: Color,
    dark: bool,
    hover: Option<AgentHit>,
    hits: &mut AgentHits,
    clip: Rect,
) {
    if top + block.height < clip.y || top > clip.bottom() {
        return;
    }
    let at = |r: &Rect| Rect::new(left + r.x, top + r.y, r.w, r.h);

    // 1. 【Winc Agent】【回复链接】折行片段共用同一点击目标，仅本地路径使用代码胶囊样式
    let mut path_spans: Vec<PathLinkSpan> = Vec::new();
    let mut seen_urls = std::collections::HashMap::<&str, AgentHit>::new();
    for item in &block.items {
        let Item::Link { rect, url, .. } = item else {
            continue;
        };
        let hit_r = at(rect).intersect(clip);
        if hit_r.w <= 0.0 || hit_r.h <= 0.0 {
            continue;
        }
        let hit = match seen_urls.entry(url.as_ref()) {
            std::collections::hash_map::Entry::Occupied(entry) => *entry.get(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let target = if let Some(file) = decode_local_path_url(url) {
                    let idx = hits.file_targets.len();
                    hits.file_targets.push(file);
                    AgentHit::ToolOpenFile(idx)
                } else if crate::system::openable_url(url) {
                    let idx = hits.url_targets.len();
                    hits.url_targets.push(url.to_string());
                    AgentHit::ToolOpenUrl(idx)
                } else {
                    continue;
                };
                *entry.insert(target)
            }
        };
        hits.push(hit_r, hit);
        if matches!(hit, AgentHit::ToolOpenFile(_)) {
            path_spans.push(PathLinkSpan {
                local_rect: *rect,
                fill_idx: None,
                hovered: hover == Some(hit),
            });
        }
    }

    // 2. 匹配各路径链接对应的行内代码底框索引，并在需要时预绘非代码显式链接的悬停淡蓝胶囊
    let hover_pill_bg = ui::tinted_surface(surface, accent, if dark { 0.22 } else { 0.13 });
    if !path_spans.is_empty() {
        for (item_idx, item) in block.items.iter().enumerate() {
            if let Item::Fill { rect, radius, .. } = item {
                for span in &mut path_spans {
                    if span.fill_idx.is_none()
                        && is_code_pill_for_link(*rect, *radius, span.local_rect)
                    {
                        span.fill_idx = Some(item_idx);
                        break;
                    }
                }
            }
        }
        for span in &path_spans {
            if span.hovered && span.fill_idx.is_none() {
                let pill = Rect::new(
                    left + span.local_rect.x - 2.0,
                    top + span.local_rect.y + 1.0,
                    span.local_rect.w + 4.0,
                    (span.local_rect.h - 2.0).max(12.0),
                );
                frame.rect_clipped(pill, 4.0, hover_pill_bg, clip);
            }
        }
    }

    // 3. 绘制可见视口内的正文、背景与矢量图元：跳过视口外项避免长代码块/大表格无效提交
    for (item_idx, item) in block.items.iter().enumerate() {
        match item {
            Item::Text {
                x,
                baseline,
                text,
                font,
                color,
                span,
            } => {
                let (y0, h) = line_box(top + baseline, font.size);
                if y0 + h < clip.y || y0 > clip.bottom() {
                    continue;
                }
                if let (Some((sel_a, sel_b)), Some(span)) = (selection, span)
                    && sel_a < sel_b
                {
                    let from = block_start + span.start;
                    let to = from + span.advances.len();
                    let a = sel_a.max(from);
                    let b = sel_b.min(to);
                    if a < b {
                        let lo = a - from;
                        let hi = b - from;
                        let x0: f32 = span.advances[..lo].iter().sum();
                        let x1: f32 = x0 + span.advances[lo..hi].iter().sum::<f32>();
                        let sel_r = Rect::new(left + x + x0, y0, (x1 - x0).max(2.0), h);
                        frame.rect_clipped(sel_r, 2.0, selection_color, clip);
                    }
                }
                text.draw(frame, *font, (left + x, top + baseline), *color, clip);
            }
            Item::Fill {
                rect,
                color,
                radius,
            } => {
                let dst = at(rect);
                if dst.bottom() < clip.y || dst.y > clip.bottom() {
                    continue;
                }
                if let Some(span) = path_spans.iter().find(|s| s.fill_idx == Some(item_idx)) {
                    if span.hovered {
                        frame.rect_clipped(dst, *radius, hover_pill_bg, clip);
                    }
                } else {
                    frame.rect_clipped(dst, *radius, *color, clip);
                }
            }
            Item::Corners { rect, color, radii } => {
                let dst = at(rect);
                if dst.bottom() < clip.y || dst.y > clip.bottom() {
                    continue;
                }
                frame.rect_clipped(dst, *radii, *color, clip);
            }
            Item::Path {
                strokes,
                width,
                color,
                rect,
            } => {
                let dst = at(rect);
                if dst.bottom() < clip.y || dst.y > clip.bottom() {
                    continue;
                }
                let moved: Vec<Stroke> = strokes
                    .iter()
                    .map(|&s| winc_typeset::shift(s, left, top))
                    .collect();
                frame.stroke(&moved, *width, *color, clip);
            }
            Item::Polygon {
                points,
                color,
                rect,
            } => {
                let dst = at(rect);
                if dst.bottom() < clip.y || dst.y > clip.bottom() {
                    continue;
                }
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

/// 按给定最大逻辑像素宽度折行（走有界 LRU 缓存与 `frame.advances` 单遍快速折行）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `text`: 待折行文本
/// - `size`: 字号
/// - `max_w`: 最大逻辑像素宽度
///
/// 返回:
/// - 共享所有权的折行字符串列表 `Arc<Vec<String>>`
pub(super) fn wrap_text_lines(
    frame: &mut Frame<'_>,
    text: &str,
    size: f32,
    max_w: f32,
) -> Arc<Vec<String>> {
    wrap_font_lines(frame, text, Font::ui(size), max_w)
}

/// 按指定字体与最大逻辑像素宽度折行（复用 `wrap_cache` 消除同帧 `measure` 与 `draw` 重复排版）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `text`: 待折行文本
/// - `font`: 目标测量字体（如 `Font::ui` 或 `Font::mono`）
/// - `max_w`: 最大逻辑像素宽度
///
/// 返回:
/// - 共享所有权的折行字符串列表 `Arc<Vec<String>>`
pub(super) fn wrap_font_lines(
    frame: &mut Frame<'_>,
    text: &str,
    font: Font,
    max_w: f32,
) -> Arc<Vec<String>> {
    super::wrap_cache::wrap_font_lines_cached(frame, text, font, max_w)
}
