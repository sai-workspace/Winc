//! Agent 对话时间线工具聚合卡（ReadGroup）与单条工具执行卡渲染：
//! - 支持语义图标、动态加载/完成/失败状态指示；
//! - 内凹 1px 描边输出控制台（终端输出、代码结果预览）；
//! - 带真实文件类型图标的 `ToolDiff` 跳转行与带边框的内联 PNG 图像渲染。

use cpui_render::{Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind};

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_button, draw_file_icon, ellipsize, truncate_end, ui_text_small};

/// 绘制连续只读探索工具聚合组卡片。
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

    // 去盒化只读探索行：无外框直接落在画布上，悬停显现轻柔行底
    let head = Rect::new(rect.x, rect.y, rect.w, 26.0);
    if hover == Some(hit) {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;
    icons::search(frame, (head.x + 10.0, cy), 0.8, p.text_dim, clip);
    let summary = format!("已查阅工作区 · {} 项检索与读取", entries.len());
    ui_text_small(frame, app, head.x + 22.0, head, &summary, p.text_dim, clip);
    icons::chevron(
        frame,
        (head.right() - 10.0, cy),
        5.5,
        if expanded {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_dim,
        clip,
    );
    app.hits.agent.push(head.intersect(clip), hit);

    if expanded {
        let body_top = head.bottom() + 2.0;
        let body_h = (entries.len() as f32 * 21.0).max(8.0);
        let guide = Rect::new(rect.x + 10.0, body_top + 2.0, 1.5, body_h - 4.0);
        frame.rect_clipped(guide, 1.0, ui::hairline(p), clip);
        let mut y = body_top;
        for e in entries {
            let title = match &e.kind {
                EntryKind::Tool { title, name, .. } => {
                    if title.trim().is_empty() {
                        name
                    } else {
                        title
                    }
                }
                _ => &e.text,
            };
            let row = Rect::new(rect.x + 20.0, y, (rect.w - 28.0).max(20.0), 20.0);
            let txt = truncate_end(frame, title, app.fonts.ui_small, row.w);
            ui_text_small(frame, app, row.x, row, &txt, p.text_dim, clip);
            y += 21.0;
        }
    }
}

/// 绘制单条工具调用记录卡片（含输出控制台、Diff 文件跳转行与内联解码 PNG 图片）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tool_entry(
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
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ToolToggle(entry_id);
    let is_open = expanded || app.agent.expanded_tools.contains(&entry_id);
    let has_body = (is_open && !output.trim().is_empty())
        || !diffs.is_empty()
        || (!images.is_empty() && !image_collapsed);
    // 仅在包含展开输出、Diff 或图片内容时使用柔色底面；纯折叠行直接去盒化融入时间线
    if has_body {
        frame.rect_clipped(rect, RADIUS_ROW + 2.0, ui::soft_surface(p), clip);
    }

    let head = Rect::new(rect.x, rect.y, rect.w, 28.0);
    if hover == Some(hit) {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;

    // 1. 语义类型图标（命令 / 搜索 / 差异 / 智能体）
    let k_low = kind.to_ascii_lowercase();
    let ix = if has_body { head.x + 12.0 } else { head.x + 10.0 };
    match k_low.as_str() {
        "execute" | "command" | "bash" => {
            icons::terminal(frame, (ix, cy), p.text_muted, clip);
        }
        "read" | "search" | "explore" => {
            icons::search(frame, (ix, cy), 0.8, p.text_dim, clip);
        }
        "edit" | "write" => {
            icons::compare(frame, (ix, cy), p.git_modified, clip);
        }
        _ => {
            icons::sparkle(frame, (ix, cy), p.text_dim, clip);
        }
    }

    // 2. 右侧状态矢量图标与折叠指示箭头
    let s_low = status.to_ascii_lowercase();
    let status_x = head.right() - 26.0;
    if matches!(s_low.as_str(), "failed" | "error") {
        icons::error(frame, (status_x, cy), p.error, clip);
    } else if matches!(s_low.as_str(), "in_progress" | "running" | "pending") {
        icons::spinner(frame, (status_x, cy), 4.0, icons::spin_turn(), p.accent, clip);
    } else {
        icons::done(frame, (status_x, cy), p.git_added, clip);
    }
    icons::chevron(
        frame,
        (head.right() - 10.0, cy),
        5.5,
        if is_open {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_dim,
        clip,
    );

    // 3. 简洁单行标题（去掉与动词重复的灰底胶囊前缀）
    let verb = if title.trim().is_empty() { name } else { title };
    let text_x = ix + 13.0;
    let max_title_w = (status_x - 10.0 - text_x).max(20.0);
    let txt = truncate_end(frame, verb, app.fonts.ui_small, max_title_w);
    let title_col = if has_body { p.text } else { p.text_muted };
    ui_text_small(frame, app, text_x, head, &txt, title_col, clip);
    app.hits.agent.push(head.intersect(clip), hit);

    // 4. 展开后的控制台输出内凹卡片
    let mut y = head.bottom() + 2.0;
    if is_open && !output.trim().is_empty() {
        let inner_w = (rect.w - 30.0).max(40.0);
        let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
        let shown = lines.len().min(14);
        let console_h = shown as f32 * 16.0 + 10.0;
        let console = Rect::new(rect.x + 8.0, y, (rect.w - 16.0).max(30.0), console_h);
        ui::draw_bordered_card(frame, console, RADIUS_ROW, p.separator, p.editor_bg, clip);
        let mut cy_line = console.y + 5.0;
        for line in lines.iter().take(14) {
            let row = Rect::new(console.x + 7.0, cy_line, inner_w, 16.0);
            ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
            cy_line += 16.0;
        }
        y = console.bottom() + 6.0;
    }

    // 5. Diff 文件跳转行
    for diff in diffs.iter().take(6) {
        let row = Rect::new(rect.x + 8.0, y, (rect.w - 16.0).max(30.0), 23.0);
        let diff_idx = app.hits.agent.tool_diffs.len();
        app.hits.agent.tool_diffs.push(diff.clone());
        let diff_hit = AgentHit::ToolDiffOpen(diff_idx);
        draw_button(frame, p, row, clip, hover == Some(diff_hit), false);
        let rcy = row.y + row.h / 2.0;
        let fx = draw_file_icon(frame, p, (row.x + 8.0, rcy), &diff.path, clip) + 6.0;
        let path = ellipsize(
            frame,
            &diff.path,
            app.fonts.ui_small,
            (row.right() - 42.0 - fx).max(16.0),
        );
        ui_text_small(frame, app, fx, row, &path, p.text_muted, clip);
        ui_text_small(frame, app, row.right() - 32.0, row, "Diff", p.accent, clip);
        app.hits.agent.push(row.intersect(clip), diff_hit);
        y += 25.0;
    }

    // 6. 工具附带图像的内联带边框渲染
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
                        RADIUS_ROW,
                        p.separator,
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
                y += cached.height as f32 + 12.0;
            } else {
                let row = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(20.0), 22.0);
                ui_text_small(frame, app, row.x, row, "内联图像附件", p.text_muted, clip);
                app.hits.agent.push(row.intersect(clip), img_hit);
                y += 24.0;
            }
        }
    }
}
