//! 【Winc Agent】【时间线条目与聚合渲染】参考 Synara 对话流视觉语言：
//! - 右对齐且贴合内容宽度的柔和圆角用户气泡（不再整行铺满）；
//! - 静谧尾部箭头思考折叠行（`已思考 1.2s ›`）；
//! - 连续只读探索组聚合、分组文件改动卡片与等比缩放的内联图像解码缓存。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind, ThoughtDisplay};
use winc_preview::image::{decode_bytes, load_full};

use super::markdown::{draw_assistant_entry, wrap_text_lines};
use super::tool_cards::{
    ToolViewArgs, draw_read_group, draw_tool, measure_read_group_height, measure_tool_height,
};
use super::ui;
use crate::app::agent::{AgentDecodedImage, AgentHit};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_button, truncate_end, ui_text, ui_text_small};

/// 用户气泡单行行高（逻辑像素）。
const USER_LINE_H: f32 = 21.0;

/// 时间线可渲染单元：单条记录、增量计划更新或聚合后的连续只读工具组。
pub(super) enum RenderUnit<'a> {
    Single(&'a Entry),
    PlanUpdate {
        entry: &'a Entry,
        prev_items: Option<&'a [winc_agent::acp::PlanItem]>,
    },
    ReadGroup {
        group_id: u64,
        entries: Vec<&'a Entry>,
    },
}

/// 将原始对话流按连续只读探索工具合并为渲染单元序列，并串联相邻计划快照以提炼单条更新项。
pub(super) fn group_entries(entries: &[Entry]) -> Vec<RenderUnit<'_>> {
    let mut units = Vec::new();
    let mut prev_plan: Option<&[winc_agent::acp::PlanItem]> = None;
    let mut i = 0;
    while i < entries.len() {
        if is_read_group_candidate(&entries[i]) {
            let start = i;
            while i < entries.len() && is_read_group_candidate(&entries[i]) {
                i += 1;
            }
            if i - start >= 2 {
                units.push(RenderUnit::ReadGroup {
                    group_id: entries[start].id,
                    entries: entries[start..i].iter().collect(),
                });
            } else {
                units.push(RenderUnit::Single(&entries[start]));
            }
        } else if let EntryKind::Plan { items, .. } = &entries[i].kind {
            units.push(RenderUnit::PlanUpdate {
                entry: &entries[i],
                prev_items: prev_plan,
            });
            prev_plan = Some(items.as_slice());
            i += 1;
        } else {
            units.push(RenderUnit::Single(&entries[i]));
            i += 1;
        }
    }
    units
}

fn is_read_group_candidate(entry: &Entry) -> bool {
    let EntryKind::Tool {
        name,
        kind,
        diffs,
        images,
        ..
    } = &entry.kind
    else {
        return false;
    };
    if !diffs.is_empty() || !images.is_empty() {
        return false;
    }
    let k = kind.to_ascii_lowercase();
    let n = name.to_ascii_lowercase();
    if matches!(n.as_str(), "web_search" | "search_web" | "websearch") {
        return false;
    }
    matches!(k.as_str(), "read" | "search" | "explore")
        || matches!(
            n.as_str(),
            "read_file"
                | "read"
                | "view_file"
                | "cat"
                | "read_resource"
                | "glob"
                | "grep"
                | "grep_search"
                | "ls"
                | "list_dir"
                | "list_directory"
                | "find"
                | "find_files"
                | "find_by_name"
                | "fast_context"
                | "search_code"
                | "semble_search"
        )
}

/// 计算右对齐用户消息气泡的最大宽度（与 Synara `max-w-[82%]` 一致）。
fn user_bubble_max_w(content_w: f32) -> f32 {
    (content_w * 0.82).clamp(120.0, 560.0).min(content_w)
}

/// 预先确保助手正文 Markdown 排版与等比缩放后的内联工具图片像素缓存就绪。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `unit`: 待预热的渲染单元
/// - `content_w`: 居中阅读列宽度
pub(super) fn prepare_unit_assets(
    app: &mut App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    content_w: f32,
) {
    let scale = frame.scale().max(1.0);
    match unit {
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::Assistant { .. } => {
                let p = Arc::clone(&app.palette);
                let text = entry.text.clone();
                let cache = &mut app.agent.markdown_cache;
                let base = app.fonts.ui;
                cache.get_or_layout(
                    entry.id,
                    &text,
                    content_w,
                    base,
                    frame,
                    p.text,
                    p.text_muted,
                    p.accent,
                    p.editor_bg,
                    p.dark,
                    &|kind| p.token(kind),
                );
            }
            EntryKind::Tool { images, .. } => {
                for (i, img) in images.iter().enumerate() {
                    let key = img
                        .path
                        .clone()
                        .unwrap_or_else(|| format!("entry:{}:img:{i}", entry.id));
                    if app.agent.image_cache.contains_key(&key) {
                        continue;
                    }
                    let decoded = img
                        .base64_data
                        .as_deref()
                        .and_then(winc_agent::decode_base64)
                        .and_then(|raw| decode_bytes(&raw).ok())
                        .or_else(|| {
                            img.path
                                .as_deref()
                                .map(std::path::Path::new)
                                .and_then(|p| load_full(p).ok())
                        });
                    if let Some(px) = decoded {
                        // 1. 按最大宽高盒统一等比缩放，避免超长移动端竖图被纵向压扁变形
                        let max_w = (content_w - 28.0).clamp(120.0, 420.0) * scale;
                        let max_h = 240.0 * scale;
                        let factor = (max_w / px.width.max(1) as f32)
                            .min(max_h / px.height.max(1) as f32)
                            .min(1.0);
                        let target_w = ((px.width as f32 * factor).round().max(1.0)) as u32;
                        let target_h = ((px.height as f32 * factor).round().max(1.0)) as u32;
                        let scaled = if target_w != px.width || target_h != px.height {
                            px.bilinear_region((target_w, target_h), [0, 0, target_w, target_h])
                        } else {
                            px
                        };
                        let w_l = (scaled.width as f32 / scale).round().max(1.0) as u32;
                        let h_l = (scaled.height as f32 / scale).round().max(1.0) as u32;
                        app.agent.image_cache.insert(
                            key,
                            AgentDecodedImage {
                                width: w_l,
                                height: h_l,
                                pixels: scaled,
                            },
                        );
                    }
                }
            }
            _ => {}
        },
        RenderUnit::ReadGroup { .. } | RenderUnit::PlanUpdate { .. } => {}
    }
}

/// 估算渲染单元占用的总高度（逻辑像素，需与绘制层严格一致）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `unit`: 渲染单元
/// - `content_w`: 居中阅读列宽度
///
/// 返回:
/// - 单元逻辑高度
pub(super) fn measure_unit_height(
    app: &App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    content_w: f32,
) -> f32 {
    match unit {
        RenderUnit::PlanUpdate { entry, .. } => {
            if let EntryKind::Plan { items, .. } = &entry.kind {
                super::pinned::measure_inline_plan_height(app, entry.id, items)
            } else {
                28.0
            }
        }
        RenderUnit::ReadGroup { group_id, entries } => {
            measure_read_group_height(app, frame, *group_id, entries, content_w)
        }
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::User { images } => {
                let max_bw = user_bubble_max_w(content_w);
                let inner_w = (max_bw - 28.0).max(40.0);
                let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, inner_w);
                let img_h = if images.is_empty() { 0.0 } else { 26.0 };
                18.0 + lines.len().max(1) as f32 * USER_LINE_H + img_h
            }
            EntryKind::Thought {
                elapsed, display, ..
            } => {
                let is_streaming = elapsed.is_none() && app.agent.busy;
                if is_streaming && entry.text.trim().is_empty() {
                    return 0.0;
                }
                let expanded = app.agent.expanded_thoughts.contains(&entry.id)
                    || *display == ThoughtDisplay::Expanded;
                if !expanded || entry.text.trim().is_empty() {
                    24.0
                } else {
                    let inner_w = (content_w - 22.0).max(60.0);
                    let lines =
                        wrap_text_lines(frame, entry.text.trim(), app.fonts.ui_small, inner_w);
                    24.0 + lines.len().max(1) as f32 * 17.5 + 10.0
                }
            }
            EntryKind::Tool {
                name,
                title,
                kind,
                status,
                raw_input,
                output,
                diffs,
                images,
                expanded,
                image_collapsed,
                ..
            } => {
                let args = ToolViewArgs {
                    entry_id: entry.id,
                    name,
                    title,
                    kind,
                    status,
                    raw_input: raw_input.as_ref(),
                    output,
                    diffs,
                    images,
                    expanded: *expanded,
                    image_collapsed: *image_collapsed,
                };
                measure_tool_height(app, frame, &args, content_w)
            }
            EntryKind::Assistant { done_line } => {
                let md_h = app
                    .agent
                    .markdown_cache
                    .entries
                    .get(&entry.id)
                    .map(|e| e.total_height)
                    .unwrap_or_else(|| {
                        let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, content_w);
                        lines.len().max(1) as f32 * 21.0
                    });
                let has_footer = !entry.text.trim().is_empty() || done_line.is_some();
                let done_h = if has_footer { 24.0 } else { 4.0 };
                md_h + done_h + 4.0
            }
            EntryKind::Plan { items, .. } => {
                super::pinned::measure_inline_plan_height(app, entry.id, items)
            }
            EntryKind::Notice { is_error } => {
                let right_pad = if *is_error { 68.0 } else { 42.0 };
                let inner_w = (content_w - right_pad).max(60.0);
                let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
                16.0 + lines.len().max(1) as f32 * 18.0
            }
        },
    }
}

/// 在时间线裁剪区 `clip` 内绘制指定渲染单元，并将内部可点击热点写入 `app.hits.agent`。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `unit`: 渲染单元
/// - `box_rect`: 单元边界矩形
/// - `clip`: 裁剪区域
pub(super) fn draw_unit(
    app: &mut App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    box_rect: Rect,
    clip: Rect,
) {
    match unit {
        RenderUnit::PlanUpdate { entry, prev_items } => {
            if let EntryKind::Plan { items, .. } = &entry.kind {
                super::pinned::draw_inline_plan(
                    app,
                    frame,
                    entry.id,
                    items,
                    *prev_items,
                    box_rect,
                    clip,
                );
            }
        }
        RenderUnit::ReadGroup { group_id, entries } => {
            draw_read_group(app, frame, *group_id, entries, box_rect, clip);
        }
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::User { images } => {
                draw_user_entry(app, frame, entry, images, box_rect, clip);
            }
            EntryKind::Thought {
                elapsed, display, ..
            } => {
                draw_thought_entry(app, frame, entry, *elapsed, *display, box_rect, clip);
            }
            EntryKind::Tool {
                name,
                title,
                kind,
                status,
                raw_input,
                output,
                diffs,
                images,
                expanded,
                image_collapsed,
                ..
            } => {
                let args = ToolViewArgs {
                    entry_id: entry.id,
                    name,
                    title,
                    kind,
                    status,
                    raw_input: raw_input.as_ref(),
                    output,
                    diffs,
                    images,
                    expanded: *expanded,
                    image_collapsed: *image_collapsed,
                };
                draw_tool(app, frame, &args, box_rect, clip);
            }
            EntryKind::Assistant { done_line } => {
                draw_assistant_entry(app, frame, entry, done_line.as_deref(), box_rect, clip);
            }
            EntryKind::Plan { items, .. } => {
                super::pinned::draw_inline_plan(app, frame, entry.id, items, None, box_rect, clip);
            }
            EntryKind::Notice { is_error } => {
                draw_notice_entry(app, frame, entry.id, &entry.text, *is_error, box_rect, clip);
            }
        },
    }
}

/// 绘制右对齐且贴合内容宽度的 Synara 用户气泡。
fn draw_user_entry(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    images: &[winc_agent::transcript::ImageChip],
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let max_bw = user_bubble_max_w(rect.w);
    let inner_max = (max_bw - 28.0).max(40.0);
    let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, inner_max);

    // 1. 按真实最长行与附图胶囊宽度贴合计算气泡宽度，并右对齐于阅读列右缘
    let mut max_line_w = 0.0_f32;
    for line in &lines {
        let lw = frame.measure(Font::ui(app.fonts.ui), line);
        if lw > max_line_w {
            max_line_w = lw;
        }
    }
    if !images.is_empty() {
        let chips_w: f32 = images
            .iter()
            .map(|img| ui::measure_pill_w(app, frame, &img.label) + 6.0)
            .sum();
        max_line_w = max_line_w.max(chips_w);
    }
    let min_bw = 52.0_f32.min(max_bw);
    let bubble_w = (max_line_w + 28.0).clamp(min_bw, max_bw);
    let bubble = Rect::new(
        (rect.right() - bubble_w).round(),
        rect.y,
        bubble_w,
        rect.h,
    );
    ui::draw_bordered_card(
        frame,
        bubble,
        ui::RADIUS_COMPOSER,
        ui::soft_divider(p),
        ui::user_bubble_surface(p),
        clip,
    );

    // 2. 绘制多行用户正文与可选附图胶囊
    let text_w = (bubble.w - 28.0).max(24.0);
    let mut y = bubble.y + 9.0;
    for line in &lines {
        let row = Rect::new(bubble.x + 14.0, y, text_w, USER_LINE_H);
        ui_text(frame, app, row.x, row, line, p.text, clip);
        y += USER_LINE_H;
    }
    if !images.is_empty() {
        let mut cx = bubble.x + 14.0;
        let cy = y + 11.0;
        for img in images {
            if cx + 48.0 > bubble.right() - 10.0 {
                break;
            }
            let right = ui::draw_pill_badge(
                app,
                frame,
                cx,
                cy,
                &img.label,
                ui::elevated_surface(p),
                Some(ui::hairline(p)),
                p.text_muted,
                clip,
            );
            cx = right + 6.0;
        }
    }
}

/// 绘制带单行正文预览的可展开思考条（折叠态单行 `已思考 0.9s · 单行摘要… ›`，点击展开完整思考正文）。
fn draw_thought_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    elapsed: Option<std::time::Duration>,
    display: ThoughtDisplay,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ThoughtToggle(entry.id);
    let is_expanded = app.agent.expanded_thoughts.contains(&entry.id)
        || display == ThoughtDisplay::Expanded;
    let body_trimmed = entry.text.trim();
    let has_body = !body_trimmed.is_empty();
    let is_streaming = elapsed.is_none() && app.agent.busy;
    if is_streaming && !has_body {
        return;
    }

    // 思考中流光已收敛到底部唯一状态行（activity.rs），此处仅保持静谧单行预览，杜绝双思考动效
    let label = match elapsed {
        Some(d) if d.as_secs_f32() >= 0.05 => format!("已思考 {:.1}s", d.as_secs_f32()),
        _ => "思考过程".to_owned(),
    };
    let font = Font::ui(app.fonts.ui_small);
    let label_w = frame.measure(font, &label);

    // 1. 折叠态提炼单行思考摘要预览（流式期间取最新非空行，完成后取首条非空行，单行内联展示）
    let preview_snippet = if !is_expanded && has_body {
        let chosen = if is_streaming {
            body_trimmed
                .lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty())
        } else {
            body_trimmed.lines().map(str::trim).find(|l| !l.is_empty())
        };
        chosen.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
    } else {
        None
    };

    let preview_budget = (rect.w - label_w - 36.0).max(0.0);
    let shown_preview = preview_snippet
        .filter(|s| !s.is_empty() && preview_budget >= 36.0)
        .map(|s| {
            let prefixed = format!("· {s}");
            truncate_end(frame, &prefixed, app.fonts.ui_small, preview_budget).into_owned()
        });
    let preview_w = shown_preview
        .as_deref()
        .map_or(0.0, |s| frame.measure(font, s) + 6.0);
    let trigger_w = (label_w + preview_w + 26.0).min(rect.w);
    let head = Rect::new(rect.x, rect.y, trigger_w, 24.0);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;
    let ink = if hovered { p.text_muted } else { p.text_dim };
    ui_text_small(frame, app, head.x + 4.0, head, &label, ink, clip);
    let mut after_x = head.x + 4.0 + label_w;
    if let Some(prev) = shown_preview.as_deref() {
        let px = after_x + 6.0;
        let prev_col = if hovered {
            p.text_muted
        } else {
            p.text_dim.alpha(0.85)
        };
        ui_text_small(frame, app, px, head, prev, prev_col, clip);
        after_x = px + frame.measure(font, prev);
    }
    if has_body {
        icons::chevron(
            frame,
            ((after_x + 9.0).min(head.right() - 8.0), cy + 0.5),
            5.0,
            if is_expanded {
                Direction::Down
            } else {
                Direction::Right
            },
            ink,
            clip,
        );
        app.hits.agent.push(head.intersect(clip), hit);
    }

    if !is_expanded || !has_body {
        return;
    }

    let inner_w = (rect.w - 22.0).max(40.0);
    let lines = wrap_text_lines(frame, body_trimmed, app.fonts.ui_small, inner_w);
    let body_top = head.bottom() + 4.0;
    let body_h = (lines.len().max(1) as f32 * 17.5).max(8.0);
    let guide = Rect::new(rect.x + 6.0, body_top + 2.0, 1.5, (body_h - 4.0).max(4.0));
    frame.rect_clipped(guide, 1.0, ui::soft_divider(p), clip);

    let mut y = body_top;
    for line in &lines {
        let row = Rect::new(rect.x + 16.0, y, inner_w, 17.5);
        ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
        y += 17.5;
    }
}

/// 绘制系统通知与错误提示条（克制 1px 柔色描边圆角卡，错误条目附带静谧一键复制按钮）。
fn draw_notice_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    text: &str,
    is_error: bool,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (border, bg, ink) = if is_error {
        (
            p.error.alpha(0.32),
            ui::tinted_surface(ui::elevated_surface(p), p.error, 0.08),
            p.error,
        )
    } else {
        (ui::hairline(p), ui::soft_surface(p), p.text_muted)
    };
    ui::draw_bordered_card(frame, rect, ui::RADIUS_SURFACE, border, bg, clip);
    let cy = rect.y + 17.0;
    if is_error {
        icons::error(frame, (rect.x + 14.0, cy), p.error, clip);
    } else {
        icons::info(frame, (rect.x + 14.0, cy), p.text_dim, clip);
    }
    let right_pad = if is_error { 68.0 } else { 42.0 };
    let inner_w = (rect.w - right_pad).max(60.0);
    let lines = wrap_text_lines(frame, text, app.fonts.ui_small, inner_w);
    let mut y = rect.y + 8.0;
    for line in &lines {
        let row = Rect::new(rect.x + 28.0, y, inner_w, 18.0);
        ui_text_small(frame, app, row.x, row, line, ink, clip);
        y += 18.0;
    }
    if is_error && !text.trim().is_empty() {
        app.hits
            .agent
            .assistant_texts
            .push((entry_id, Arc::from(text)));
        let copy_hit = AgentHit::NoticeCopy(entry_id);
        let copy_r = Rect::new(rect.right() - 28.0, rect.y + 6.0, 22.0, 22.0);
        let copy_hov = hover == Some(copy_hit);
        draw_button(frame, p, copy_r, clip, copy_hov, false);
        icons::copy(
            frame,
            (copy_r.x + 11.0, copy_r.y + 11.0),
            if copy_hov { p.error } else { p.error.alpha(0.70) },
            clip,
        );
        app.hits.agent.push(copy_r.intersect(clip), copy_hit);
    }
}
