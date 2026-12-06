//! Agent 对话时间线单条条目与聚合分组卡片渲染：
//! - 用户消息气泡（含截图标签）
//! - 可折叠思考卡片（收起 / 预览末尾 3 行 / 全文展开）
//! - 连续只读工具聚合成组（`ReadGroup` 折叠条）
//! - 工具卡片（命令/编辑/差异/Jev/通用），支持 Diff 直达对比与内联 PNG 图像渲染
//! - 助手 Markdown 正文（复用 `AgentMarkdownCache` + `winc_typeset`）与代码块 Copy/Insert 按钮

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind, ThoughtDisplay};
use winc_preview::image::{decode_bytes, load_full};

use super::icons as agent_icons;
use super::markdown::{draw_assistant_entry, wrap_text_lines};
use crate::app::agent::{AgentDecodedImage, AgentHit};
use crate::app::{App, Hover};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_button, truncate_end, ui_text, ui_text_small};

/// 时间线可渲染单元：单条记录或聚合后的连续只读工具组。
pub(super) enum RenderUnit<'a> {
    Single(&'a Entry),
    ReadGroup {
        group_id: u64,
        entries: Vec<&'a Entry>,
    },
}

/// 将原始对话流按连续只读探索工具合并为渲染单元序列。
pub(super) fn group_entries(entries: &[Entry]) -> Vec<RenderUnit<'_>> {
    let mut units = Vec::new();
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
    matches!(k.as_str(), "read" | "search" | "explore")
        || matches!(
            n.as_str(),
            "read_file"
                | "read"
                | "view_file"
                | "glob"
                | "grep"
                | "list_dir"
                | "find_files"
                | "fast_context"
                | "search_code"
                | "semble_search"
        )
}

/// 预先确保助手正文 Markdown 排版与内联工具图片像素缓存均已就绪。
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
                        let max_logical = (content_w - 20.0).clamp(120.0, 420.0);
                        let target_w = ((px.width as f32).min(max_logical * scale)).round().max(1.0) as u32;
                        let aspect = (px.height as f32 / px.width.max(1) as f32).max(0.05);
                        let target_h = ((target_w as f32 * aspect).round().max(1.0) as u32).min((240.0 * scale) as u32);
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
        RenderUnit::ReadGroup { .. } => {}
    }
}

/// 估算渲染单元占用的总高度（逻辑像素）。
pub(super) fn measure_unit_height(
    app: &App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    content_w: f32,
) -> f32 {
    match unit {
        RenderUnit::ReadGroup { group_id, entries } => {
            let expanded = app.agent.expanded_read_groups.contains(group_id);
            if expanded {
                28.0 + entries.len() as f32 * 22.0 + 8.0
            } else {
                30.0
            }
        }
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::User { images } => {
                let inner_w = (content_w - 24.0).max(60.0);
                let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, inner_w);
                let img_h = if images.is_empty() { 0.0 } else { 24.0 };
                14.0 + lines.len().max(1) as f32 * 19.0 + img_h + 4.0
            }
            EntryKind::Thought { display, .. } => {
                let expanded = app.agent.expanded_thoughts.contains(&entry.id)
                    || *display == ThoughtDisplay::Expanded;
                if *display == ThoughtDisplay::Collapsed && !app.agent.expanded_thoughts.contains(&entry.id) {
                    28.0
                } else {
                    let inner_w = (content_w - 20.0).max(60.0);
                    let mut lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
                    if !expanded && lines.len() > 3 {
                        lines.drain(..lines.len() - 3);
                    }
                    28.0 + lines.len().max(1) as f32 * 16.0 + 8.0
                }
            }
            EntryKind::Tool {
                output,
                diffs,
                images,
                expanded,
                image_collapsed,
                ..
            } => {
                let is_open = *expanded || app.agent.expanded_tools.contains(&entry.id);
                let mut h = 30.0;
                if is_open && !output.trim().is_empty() {
                    let inner_w = (content_w - 22.0).max(60.0);
                    let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
                    h += lines.len().min(14) as f32 * 16.0 + 8.0;
                }
                if !diffs.is_empty() {
                    h += diffs.len().min(6) as f32 * 24.0 + 4.0;
                }
                if !images.is_empty() && !*image_collapsed {
                    for (i, img) in images.iter().enumerate() {
                        let key = img
                            .path
                            .clone()
                            .unwrap_or_else(|| format!("entry:{}:img:{i}", entry.id));
                        if let Some(cached) = app.agent.image_cache.get(&key) {
                            h += cached.height as f32 + 10.0;
                        } else {
                            h += 24.0;
                        }
                    }
                }
                h + 4.0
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
                        lines.len().max(1) as f32 * 20.0
                    });
                let done_h = if done_line.is_some() { 20.0 } else { 4.0 };
                md_h + done_h + 6.0
            }
            EntryKind::Plan { items, .. } => {
                let count = items.len().min(5);
                28.0 + count as f32 * 18.0 + 6.0
            }
            EntryKind::Notice { .. } => {
                let inner_w = (content_w - 22.0).max(60.0);
                let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
                12.0 + lines.len().max(1) as f32 * 17.0
            }
        },
    }
}

/// 在时间线裁剪区 `clip` 内绘制指定渲染单元，并将内部可点击热点写入 `app.hits.agent`。
pub(super) fn draw_unit(
    app: &mut App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    box_rect: Rect,
    clip: Rect,
) {
    match unit {
        RenderUnit::ReadGroup { group_id, entries } => {
            draw_read_group(app, frame, *group_id, entries, box_rect, clip);
        }
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::User { images } => draw_user_entry(app, frame, entry, images, box_rect, clip),
            EntryKind::Thought { elapsed, display, .. } => {
                draw_thought_entry(app, frame, entry, *elapsed, *display, box_rect, clip);
            }
            EntryKind::Tool {
                name,
                title,
                kind,
                status,
                output,
                diffs,
                images,
                expanded,
                image_collapsed,
                ..
            } => {
                draw_tool_entry(
                    app,
                    frame,
                    entry.id,
                    name,
                    title,
                    kind,
                    status,
                    output,
                    diffs,
                    images,
                    *expanded,
                    *image_collapsed,
                    box_rect,
                    clip,
                );
            }
            EntryKind::Assistant { done_line } => {
                draw_assistant_entry(app, frame, entry, done_line.as_deref(), box_rect, clip);
            }
            EntryKind::Plan { items, .. } => draw_inline_plan(app, frame, items, box_rect, clip),
            EntryKind::Notice { is_error } => draw_notice_entry(app, frame, &entry.text, *is_error, box_rect, clip),
        },
    }
}

fn draw_user_entry(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    images: &[winc_agent::transcript::ImageChip],
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    frame.rect_clipped(rect, RADIUS_ROW + 3.0, p.group_bg, clip);
    let inner_w = (rect.w - 24.0).max(40.0);
    let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, inner_w);
    let mut y = rect.y + 7.0;
    for line in &lines {
        let row = Rect::new(rect.x + 12.0, y, inner_w, 19.0);
        ui_text(frame, app, row.x, row, line, p.text, clip);
        y += 19.0;
    }
    if !images.is_empty() {
        let mut cx = rect.x + 12.0;
        for img in images {
            let tag = format!("[附图: {}]", img.label);
            let tw = frame.measure(Font::ui(app.fonts.ui_small), &tag) + 12.0;
            if cx + tw > rect.right() - 8.0 {
                break;
            }
            let chip = Rect::new(cx, y + 2.0, tw, 18.0);
            frame.rect_clipped(chip, 4.0, p.selected_inactive, clip);
            ui_text_small(frame, app, chip.x + 6.0, chip, &tag, p.text_muted, clip);
            cx = chip.right() + 6.0;
        }
    }
}

fn draw_thought_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    elapsed: Option<std::time::Duration>,
    display: ThoughtDisplay,
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ThoughtToggle(entry.id);
    frame.rect_clipped(rect, RADIUS_ROW, p.selected_unfocused.alpha(p.selected_unfocused.a * 0.45), clip);
    let head = Rect::new(rect.x, rect.y, rect.w, 26.0);
    draw_button(frame, p, head, clip, hover == Some(hit), false);
    let dur = elapsed
        .map(|d| format!(" · {:.1}s", d.as_secs_f32()))
        .unwrap_or_default();
    let title = format!("思考过程{dur}");
    ui_text_small(frame, app, head.x + 10.0, head, &title, p.text_muted, clip);
    let toggled = app.agent.expanded_thoughts.contains(&entry.id);
    let is_expanded = toggled || display == ThoughtDisplay::Expanded;
    let tip = if is_expanded { "收起" } else { "展开" };
    let tw = frame.measure(Font::ui(app.fonts.ui_small), tip);
    ui_text_small(frame, app, head.right() - tw - 10.0, head, tip, p.text_dim, clip);
    app.hits.agent.push(head.intersect(clip), hit);

    if display == ThoughtDisplay::Collapsed && !toggled {
        return;
    }
    let inner_w = (rect.w - 20.0).max(40.0);
    let mut lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
    if !is_expanded && lines.len() > 3 {
        lines.drain(..lines.len() - 3);
    }
    let mut y = head.bottom();
    for line in &lines {
        let row = Rect::new(rect.x + 10.0, y, inner_w, 16.0);
        ui_text_small(frame, app, row.x, row, line, p.text_dim, clip);
        y += 16.0;
    }
}

fn draw_read_group(
    app: &mut App,
    frame: &mut Frame<'_>,
    group_id: u64,
    entries: &[&Entry],
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ReadGroupToggle(group_id);
    frame.rect_clipped(rect, RADIUS_ROW, p.group_bg, clip);
    let head = Rect::new(rect.x, rect.y, rect.w, 28.0);
    draw_button(frame, p, head, clip, hover == Some(hit), false);
    agent_icons::status_dot(frame, (head.x + 11.0, head.y + 14.0), 2.8, p.accent, clip);
    let summary = format!("检索与读取 · 共 {} 步操作", entries.len());
    ui_text_small(frame, app, head.x + 21.0, head, &summary, p.text_muted, clip);
    let expanded = app.agent.expanded_read_groups.contains(&group_id);
    let tag = if expanded { "收起" } else { "详情" };
    let tw = frame.measure(Font::ui(app.fonts.ui_small), tag);
    ui_text_small(frame, app, head.right() - tw - 10.0, head, tag, p.text_dim, clip);
    app.hits.agent.push(head.intersect(clip), hit);

    if expanded {
        let mut y = head.bottom();
        for e in entries {
            let title = match &e.kind {
                EntryKind::Tool { title, name, .. } => {
                    if title.trim().is_empty() { name } else { title }
                }
                _ => &e.text,
            };
            let row = Rect::new(rect.x + 14.0, y, (rect.w - 24.0).max(20.0), 21.0);
            let txt = truncate_end(frame, title, app.fonts.ui_small, row.w);
            ui_text_small(frame, app, row.x, row, &txt, p.text_dim, clip);
            y += 22.0;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tool_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    name: &str,
    title: &str,
    kind: &str,
    status: &str,
    output: &str,
    diffs: &[winc_agent::acp::ToolDiff],
    images: &[winc_agent::acp::ToolImage],
    expanded: bool,
    image_collapsed: bool,
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ToolToggle(entry_id);
    frame.rect_clipped(rect, RADIUS_ROW, p.group_bg, clip);

    let head = Rect::new(rect.x, rect.y, rect.w, 28.0);
    draw_button(frame, p, head, clip, hover == Some(hit), false);
    let s_low = status.to_ascii_lowercase();
    let dot_col = if matches!(s_low.as_str(), "failed" | "error") {
        p.error
    } else if matches!(s_low.as_str(), "in_progress" | "running" | "pending") {
        p.accent
    } else {
        p.git_added
    };
    agent_icons::status_dot(frame, (head.x + 11.0, head.y + 14.0), 2.8, dot_col, clip);

    let verb = if title.trim().is_empty() {
        name.to_string()
    } else {
        title.to_string()
    };
    let badge = if kind.is_empty() { "TOOL" } else { kind };
    let status_txt = match s_low.as_str() {
        "in_progress" | "running" => "运行中",
        "failed" | "error" => "失败",
        "completed" | "done" | "succeeded" => "完成",
        _ => status,
    };
    let sw = frame.measure(Font::ui(app.fonts.ui_small), status_txt);
    ui_text_small(
        frame,
        app,
        head.right() - sw - 10.0,
        head,
        status_txt,
        dot_col,
        clip,
    );
    let label_max = (head.w - sw - 38.0).max(20.0);
    let header_line = format!("[{badge}] {verb}");
    let txt = truncate_end(frame, &header_line, app.fonts.ui_small, label_max);
    ui_text_small(frame, app, head.x + 21.0, head, &txt, p.text, clip);
    app.hits.agent.push(head.intersect(clip), hit);

    let mut y = head.bottom() + 2.0;
    let is_open = expanded || app.agent.expanded_tools.contains(&entry_id);
    if is_open && !output.trim().is_empty() {
        let inner_w = (rect.w - 22.0).max(40.0);
        let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
        for line in lines.iter().take(14) {
            let row = Rect::new(rect.x + 11.0, y, inner_w, 16.0);
            ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
            y += 16.0;
        }
        y += 4.0;
    }

    for diff in diffs.iter().take(6) {
        let row = Rect::new(rect.x + 8.0, y, (rect.w - 16.0).max(30.0), 21.0);
        let diff_idx = app.hits.agent.tool_diffs.len();
        app.hits.agent.tool_diffs.push(diff.clone());
        let diff_hit = AgentHit::ToolDiffOpen(diff_idx);
        draw_button(frame, p, row, clip, hover == Some(diff_hit), false);
        let path = truncate_end(frame, &diff.path, app.fonts.ui_small, (row.w - 72.0).max(16.0));
        ui_text_small(frame, app, row.x + 8.0, row, &path, p.accent, clip);
        ui_text_small(frame, app, row.right() - 56.0, row, "查看对比", p.text_dim, clip);
        app.hits.agent.push(row.intersect(clip), diff_hit);
        y += 23.0;
    }

    if !images.is_empty() && !image_collapsed {
        for (i, img) in images.iter().enumerate() {
            let key = img
                .path
                .clone()
                .unwrap_or_else(|| format!("entry:{entry_id}:img:{i}"));
            let idx = app.hits.agent.image_keys.len();
            app.hits.agent.image_keys.push(key.clone());
            let img_hit = AgentHit::ImagePreview(idx);
            if let Some(cached) = app.agent.image_cache.get(&key) {
                let target = Rect::new(rect.x + 10.0, y + 2.0, cached.width as f32, cached.height as f32);
                let visible = target.intersect(clip);
                if visible.w > 0.0 && visible.h > 0.0 {
                    frame.pixels(
                        (target.x, target.y),
                        cached.pixels.width,
                        cached.pixels.height,
                        &cached.pixels.rgba,
                        clip,
                    );
                    app.hits.agent.push(visible, img_hit);
                }
                y += cached.height as f32 + 10.0;
            } else {
                let row = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(20.0), 20.0);
                ui_text_small(frame, app, row.x, row, "[图片载荷]", p.text_muted, clip);
                app.hits.agent.push(row.intersect(clip), img_hit);
                y += 22.0;
            }
        }
    }
}

fn draw_inline_plan(
    app: &App,
    frame: &mut Frame<'_>,
    items: &[winc_agent::acp::PlanItem],
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    frame.rect_clipped(rect, RADIUS_ROW, p.group_bg, clip);
    ui_text_small(frame, app, rect.x + 10.0, Rect::new(rect.x, rect.y + 4.0, rect.w, 20.0), "计划更新", p.accent, clip);
    let mut y = rect.y + 24.0;
    for item in items.iter().take(5) {
        let txt = truncate_end(frame, &item.content, app.fonts.ui_small, (rect.w - 24.0).max(20.0));
        ui_text_small(frame, app, rect.x + 12.0, Rect::new(rect.x, y, rect.w, 18.0), &txt, p.text_muted, clip);
        y += 18.0;
    }
}

fn draw_notice_entry(
    app: &App,
    frame: &mut Frame<'_>,
    text: &str,
    is_error: bool,
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let bg = if is_error {
        p.error.alpha(0.14)
    } else {
        p.selected_unfocused.alpha(p.selected_unfocused.a * 0.55)
    };
    let ink = if is_error { p.error } else { p.text_muted };
    frame.rect_clipped(rect, RADIUS_ROW, bg, clip);
    let inner_w = (rect.w - 22.0).max(40.0);
    let lines = wrap_text_lines(frame, text, app.fonts.ui_small, inner_w);
    let mut y = rect.y + 6.0;
    for line in &lines {
        let row = Rect::new(rect.x + 11.0, y, inner_w, 17.0);
        ui_text_small(frame, app, row.x, row, line, ink, clip);
        y += 17.0;
    }
}
