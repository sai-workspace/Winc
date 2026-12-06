//! 【Winc Agent】【工具组与公共工具渲染辅助】提供：
//! - 连续只读探索聚合组（Synara `.work-row-branches` 树形分支连线）；
//! - 工具卡片共用的控制台输出块、等宽终端行与等比缩放 PNG 图像预览测量与绘制。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind};

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{truncate_end, ui_text_small};

/// 控制台/终端输出区最多直接展示的折叠行数。
pub(super) const MAX_CONSOLE_LINES: usize = 14;

/// 绘制连续只读探索工具聚合组（带 Synara 树形分支连线展开明细）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `group_id`: 聚合组唯一标识
/// - `entries`: 组内条目切片
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(super) fn draw_read_group(
    app: &mut App,
    frame: &mut Frame<'_>,
    group_id: u64,
    entries: &[&Entry],
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ReadGroupToggle(group_id);
    let expanded = app.agent.expanded_read_groups.contains(&group_id);

    // 1. 紧凑贴合内容的去盒化折叠标题行（悬停仅轻染标题胶囊）
    let summary = format!("已查阅工作区 · {} 项检索与读取", entries.len());
    let summary_w = frame.measure(Font::ui(app.fonts.ui_small), &summary);
    let head_w = (summary_w + 42.0).min(rect.w);
    let head = Rect::new(rect.x, rect.y, head_w, 26.0);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;
    let ink = if hovered { p.text_muted } else { p.text_dim };
    icons::search(frame, (head.x + 10.0, cy), 0.78, ink, clip);
    ui_text_small(frame, app, head.x + 22.0, head, &summary, ink, clip);
    icons::chevron(
        frame,
        (head.x + 22.0 + summary_w + 9.0, cy + 0.5),
        5.0,
        if expanded {
            Direction::Down
        } else {
            Direction::Right
        },
        ink,
        clip,
    );
    app.hits.agent.push(head.intersect(clip), hit);

    // 2. 展开后绘制 Synara 风格树形分支连线与缩短路径后的子项清单
    if expanded {
        let mut row_centers = Vec::with_capacity(entries.len());
        let mut y = head.bottom() + 4.0;
        for e in entries {
            let raw_title = match &e.kind {
                EntryKind::Tool { title, name, .. } => {
                    if title.trim().is_empty() {
                        name.as_str()
                    } else {
                        title.as_str()
                    }
                }
                _ => e.text.as_str(),
            };
            let title = shorten_workspace_in_text(app, raw_title);
            let row = Rect::new(rect.x + 22.0, y, (rect.w - 28.0).max(20.0), 20.0);
            row_centers.push(row.y + row.h / 2.0);
            let txt = truncate_end(frame, &title, app.fonts.ui_small, row.w);
            ui_text_small(frame, app, row.x, row, &txt, p.text_dim, clip);
            y += 22.0;
        }
        ui::draw_work_branches(
            frame,
            head.x + 10.0,
            head.bottom() - 2.0,
            &row_centers,
            rect.x + 19.0,
            ui::hairline(p),
            clip,
        );
    }
}

/// 将标题字符串中出现的工作区根目录绝对路径前缀替换为简洁相对路径。
///
/// 参数:
/// - `app`: 应用状态
/// - `text`: 原始工具标题文本
///
/// 返回:
/// - 精简后的展示文本
pub(super) fn shorten_workspace_in_text(app: &App, text: &str) -> String {
    let Some(root) = app.editor.root() else {
        return text.to_owned();
    };
    let root_str = root.to_string_lossy();
    if root_str.is_empty() {
        return text.to_owned();
    }
    let with_slash = format!("{}/", root_str.trim_end_matches(['/', '\\']));
    let with_bslash = format!("{}\\", root_str.trim_end_matches(['/', '\\']));
    text.replace(&with_slash, "").replace(&with_bslash, "")
}

/// 估算展开态控制台输出框占用的逻辑高度（未展开或为空时返回 `0.0`）。
pub(super) fn measure_console_output_height(
    app: &App,
    frame: &mut Frame<'_>,
    output: &str,
    is_open: bool,
    content_w: f32,
) -> f32 {
    if !is_open || output.trim().is_empty() {
        return 0.0;
    }
    let inner_w = (content_w - 32.0).max(60.0);
    let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
    let overflow_row = if lines.len() > MAX_CONSOLE_LINES {
        16.0
    } else {
        0.0
    };
    lines.len().min(MAX_CONSOLE_LINES) as f32 * 16.0 + overflow_row + 18.0
}

/// 在工具卡片内部绘制展开后的控制台文本输出框。
pub(super) fn draw_console_output(
    app: &App,
    frame: &mut Frame<'_>,
    output: &str,
    is_open: bool,
    rect: Rect,
    y: f32,
    clip: Rect,
) -> f32 {
    if !is_open || output.trim().is_empty() {
        return y;
    }
    let p = &*app.palette;
    let inner_w = (rect.w - 32.0).max(40.0);
    let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
    let shown = lines.len().min(MAX_CONSOLE_LINES);
    let has_more = lines.len() > MAX_CONSOLE_LINES;
    let console_h = shown as f32 * 16.0 + if has_more { 16.0 } else { 0.0 } + 12.0;
    let console = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(30.0), console_h);
    ui::draw_bordered_card(
        frame,
        console,
        RADIUS_ROW + 2.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        clip,
    );
    let mut cy_line = console.y + 6.0;
    for line in lines.iter().take(MAX_CONSOLE_LINES) {
        let row = Rect::new(console.x + 8.0, cy_line, inner_w, 16.0);
        ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
        cy_line += 16.0;
    }
    if has_more {
        let foot = Rect::new(console.x + 8.0, cy_line, inner_w, 16.0);
        let hint = format!("… 仅展示前 {MAX_CONSOLE_LINES} 行（共 {} 行）", lines.len());
        ui_text_small(frame, app, foot.x, foot, &hint, p.text_dim, clip);
    }
    console.bottom() + 6.0
}

/// 估算工具附带内联图片占用的逻辑高度。
pub(super) fn measure_tool_images_height(
    app: &App,
    entry_id: u64,
    images: &[winc_agent::acp::ToolImage],
    image_collapsed: bool,
) -> f32 {
    if images.is_empty() || image_collapsed {
        return 0.0;
    }
    let mut h = 0.0;
    for (i, img) in images.iter().enumerate() {
        let key = img
            .path
            .clone()
            .unwrap_or_else(|| format!("entry:{entry_id}:img:{i}"));
        if let Some(cached) = app.agent.image_cache.get(&key) {
            h += cached.height as f32 + 14.0;
        } else {
            h += 24.0;
        }
    }
    h
}

/// 在工具卡片内部绘制工具产出的等比缩放 PNG 图像预览。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tool_images(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    images: &[winc_agent::acp::ToolImage],
    image_collapsed: bool,
    rect: Rect,
    mut y: f32,
    clip: Rect,
) -> f32 {
    if images.is_empty() || image_collapsed {
        return y;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    for (i, img) in images.iter().enumerate() {
        let key = img
            .path
            .clone()
            .unwrap_or_else(|| format!("entry:{entry_id}:img:{i}"));
        let idx = app.hits.agent.image_keys.len();
        app.hits.agent.image_keys.push(key.clone());
        let img_hit = AgentHit::ImagePreview(idx);
        if let Some(cached) = app.agent.image_cache.get(&key) {
            let frame_r = Rect::new(
                rect.x + 10.0,
                y + 2.0,
                cached.width as f32 + 4.0,
                cached.height as f32 + 4.0,
            );
            let target = frame_r.inset(2.0, 2.0);
            let visible = target.intersect(clip);
            if visible.w > 0.0 && visible.h > 0.0 {
                ui::draw_bordered_card(
                    frame,
                    frame_r,
                    RADIUS_ROW + 2.0,
                    ui::hairline(p),
                    p.editor_bg,
                    clip,
                );
                frame.pixels(
                    (target.x, target.y),
                    cached.pixels.width,
                    cached.pixels.height,
                    &cached.pixels.rgba,
                    clip,
                );
                app.hits.agent.push(visible, img_hit);
            }
            y += cached.height as f32 + 14.0;
        } else {
            let row = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(20.0), 22.0);
            ui_text_small(frame, app, row.x, row, "内联图像附件", p.text_muted, clip);
            app.hits.agent.push(row.intersect(clip), img_hit);
            y += 24.0;
        }
    }
    y
}
