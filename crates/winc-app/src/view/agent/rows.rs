//! Agent 对话时间线单条条目与聚合分组卡片渲染：
//! - 用户消息卡片（柔色描边气泡与清爽附图胶囊）
//! - 思考过程步骤（极简中性引导线 + 折叠箭头 + 耗时徽章）
//! - 连续只读探索组聚合条（带搜索矢量图标与明细切换）
//! - 语义化工具执行卡片（Bash / Read / Edit / Search / Jev，配备实时状态与独立控制台输出框）
//! - 助手 Markdown 正文渲染（接入 `markdown::draw_assistant_entry`）

use std::sync::Arc;

use cpui_render::Frame;
use cpui_render::Rect;
use winc_agent::transcript::{Entry, EntryKind, ThoughtDisplay};
use winc_preview::image::{decode_bytes, load_full};

use super::markdown::{draw_assistant_entry, wrap_text_lines};
use super::tool_card::{draw_read_group, draw_tool_entry};
use super::ui;
use crate::app::agent::{AgentDecodedImage, AgentHit};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{RADIUS_CARD, RADIUS_ROW};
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
                        let max_logical = (content_w - 24.0).clamp(120.0, 420.0);
                        let target_w =
                            ((px.width as f32).min(max_logical * scale)).round().max(1.0) as u32;
                        let aspect = (px.height as f32 / px.width.max(1) as f32).max(0.05);
                        let target_h = ((target_w as f32 * aspect).round().max(1.0) as u32)
                            .min((240.0 * scale) as u32);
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
                32.0 + entries.len() as f32 * 22.0 + 8.0
            } else {
                32.0
            }
        }
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::User { images } => {
                let inner_w = (content_w - 28.0).max(60.0);
                let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, inner_w);
                let img_h = if images.is_empty() { 0.0 } else { 26.0 };
                18.0 + lines.len().max(1) as f32 * 20.0 + img_h
            }
            EntryKind::Thought { display, .. } => {
                let expanded = app.agent.expanded_thoughts.contains(&entry.id)
                    || *display == ThoughtDisplay::Expanded;
                if *display == ThoughtDisplay::Collapsed
                    && !app.agent.expanded_thoughts.contains(&entry.id)
                {
                    26.0
                } else {
                    let inner_w = (content_w - 28.0).max(60.0);
                    let mut lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
                    if !expanded && lines.len() > 3 {
                        lines.drain(..lines.len() - 3);
                    }
                    26.0 + lines.len().max(1) as f32 * 17.0 + 6.0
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
                let mut h = 32.0;
                if is_open && !output.trim().is_empty() {
                    let inner_w = (content_w - 30.0).max(60.0);
                    let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
                    h += lines.len().min(14) as f32 * 16.0 + 16.0;
                }
                if !diffs.is_empty() {
                    h += diffs.len().min(6) as f32 * 25.0 + 4.0;
                }
                if !images.is_empty() && !*image_collapsed {
                    for (i, img) in images.iter().enumerate() {
                        let key = img
                            .path
                            .clone()
                            .unwrap_or_else(|| format!("entry:{}:img:{i}", entry.id));
                        if let Some(cached) = app.agent.image_cache.get(&key) {
                            h += cached.height as f32 + 12.0;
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
                let done_h = if done_line.is_some() { 22.0 } else { 4.0 };
                md_h + done_h + 6.0
            }
            EntryKind::Plan { items, .. } => {
                let count = items.len().min(5);
                30.0 + count as f32 * 20.0 + 6.0
            }
            EntryKind::Notice { .. } => {
                let inner_w = (content_w - 28.0).max(60.0);
                let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
                14.0 + lines.len().max(1) as f32 * 18.0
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
            EntryKind::Notice { is_error } => {
                draw_notice_entry(app, frame, &entry.text, *is_error, box_rect, clip);
            }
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
    let fill = ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.06);
    ui::draw_bordered_card(frame, rect, RADIUS_CARD - 2.0, p.tab_edge, fill, clip);

    let inner_w = (rect.w - 28.0).max(40.0);
    let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, inner_w);
    let mut y = rect.y + 9.0;
    for line in &lines {
        let row = Rect::new(rect.x + 14.0, y, inner_w, 20.0);
        ui_text(frame, app, row.x, row, line, p.text, clip);
        y += 20.0;
    }
    if !images.is_empty() {
        let mut cx = rect.x + 14.0;
        let cy = y + 11.0;
        for img in images {
            if cx + 48.0 > rect.right() - 10.0 {
                break;
            }
            let right = ui::draw_pill_badge(
                app,
                frame,
                cx,
                cy,
                &img.label,
                p.selected_inactive,
                Some(p.separator),
                p.accent,
                clip,
            );
            cx = right + 6.0;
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
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ThoughtToggle(entry.id);
    let toggled = app.agent.expanded_thoughts.contains(&entry.id);
    let is_expanded = toggled || display == ThoughtDisplay::Expanded;
    let collapsed = display == ThoughtDisplay::Collapsed && !toggled;

    let head = Rect::new(rect.x, rect.y, rect.w, 24.0);
    draw_button(frame, p, head, clip, hover == Some(hit), false);
    let cy = head.y + head.h / 2.0;
    icons::chevron(
        frame,
        (head.x + 10.0, cy),
        6.0,
        if collapsed {
            Direction::Right
        } else {
            Direction::Down
        },
        p.text_dim,
        clip,
    );
    let tx = ui_text_small(frame, app, head.x + 20.0, head, "思考过程", p.text_muted, clip);
    if let Some(d) = elapsed {
        let dur = format!("{:.1}s", d.as_secs_f32());
        ui::draw_pill_badge(
            app,
            frame,
            tx + 8.0,
            cy,
            &dur,
            p.group_bg,
            Some(p.separator),
            p.text_dim,
            clip,
        );
    }
    app.hits.agent.push(head.intersect(clip), hit);

    if collapsed {
        return;
    }

    let inner_w = (rect.w - 28.0).max(40.0);
    let mut lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
    if !is_expanded && lines.len() > 3 {
        lines.drain(..lines.len() - 3);
    }
    let body_top = head.bottom() + 2.0;
    let body_h = (lines.len().max(1) as f32 * 17.0).max(8.0);
    // 极简中性竖向导引线（使用中性 separator 色且圆角柔和）
    let guide = Rect::new(rect.x + 10.0, body_top + 2.0, 2.0, body_h - 4.0);
    frame.rect_clipped(guide, 1.0, p.separator, clip);

    let mut y = body_top;
    for line in &lines {
        let row = Rect::new(rect.x + 20.0, y, inner_w, 17.0);
        ui_text_small(frame, app, row.x, row, line, p.text_dim, clip);
        y += 17.0;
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
    ui::draw_bordered_card(
        frame,
        rect,
        RADIUS_ROW + 2.0,
        p.separator,
        ui::elevated_surface(p),
        clip,
    );
    ui_text_small(
        frame,
        app,
        rect.x + 12.0,
        Rect::new(rect.x, rect.y + 4.0, rect.w, 22.0),
        "任务步骤更新",
        p.accent,
        clip,
    );
    let mut y = rect.y + 26.0;
    for item in items.iter().take(5) {
        let row = Rect::new(rect.x + 12.0, y, (rect.w - 24.0).max(20.0), 19.0);
        let cy = row.y + row.h / 2.0;
        if item.status.eq_ignore_ascii_case("completed") {
            icons::done(frame, (row.x + 6.0, cy), p.git_added, clip);
        } else {
            icons::checkbox(frame, (row.x + 6.0, cy), None, p.accent, p.text_dim, p.text_on_accent, clip);
        }
        let txt = truncate_end(frame, &item.content, app.fonts.ui_small, (row.w - 20.0).max(20.0));
        ui_text_small(frame, app, row.x + 18.0, row, &txt, p.text_muted, clip);
        y += 20.0;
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
    let (border, bg, ink) = if is_error {
        (
            p.error.alpha(0.45),
            ui::tinted_surface(ui::elevated_surface(p), p.error, 0.12),
            p.error,
        )
    } else {
        (
            p.separator,
            ui::elevated_surface(p),
            p.text_muted,
        )
    };
    ui::draw_bordered_card(frame, rect, RADIUS_ROW + 2.0, border, bg, clip);
    let cy = rect.y + 15.0;
    if is_error {
        icons::error(frame, (rect.x + 14.0, cy), p.error, clip);
    } else {
        icons::info(frame, (rect.x + 14.0, cy), p.accent, clip);
    }
    let inner_w = (rect.w - 38.0).max(40.0);
    let lines = wrap_text_lines(frame, text, app.fonts.ui_small, inner_w);
    let mut y = rect.y + 7.0;
    for line in &lines {
        let row = Rect::new(rect.x + 26.0, y, inner_w, 18.0);
        ui_text_small(frame, app, row.x, row, line, ink, clip);
        y += 18.0;
    }
}
