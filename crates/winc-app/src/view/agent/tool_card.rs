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
    ui::draw_bordered_card(
        frame,
        rect,
        RADIUS_ROW + 2.0,
        p.separator,
        ui::elevated_surface(p),
        clip,
    );

    let head = Rect::new(rect.x, rect.y, rect.w, 30.0);
    draw_button(frame, p, head, clip, hover == Some(hit), false);
    let cy = head.y + head.h / 2.0;
    icons::search(frame, (head.x + 14.0, cy), 0.85, p.accent, clip);
    let summary = format!("探索工作区 · {} 项检索与读取", entries.len());
    ui_text_small(frame, app, head.x + 26.0, head, &summary, p.text, clip);
    icons::chevron(
        frame,
        (head.right() - 14.0, cy),
        6.5,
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
        let sep = Rect::new(rect.x + 10.0, head.bottom(), rect.w - 20.0, 1.0);
        frame.rect_clipped(sep, 0.0, p.separator, clip);
        let mut y = head.bottom() + 4.0;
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
            let row = Rect::new(rect.x + 14.0, y, (rect.w - 28.0).max(20.0), 21.0);
            let dot = Rect::new(row.x + 2.0, row.y + 8.5, 4.0, 4.0);
            frame.rect_clipped(dot, 2.0, p.text_dim, clip);
            let txt = truncate_end(frame, title, app.fonts.ui_small, row.w - 14.0);
            ui_text_small(frame, app, row.x + 12.0, row, &txt, p.text_muted, clip);
            y += 22.0;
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
    ui::draw_bordered_card(
        frame,
        rect,
        RADIUS_ROW + 2.0,
        p.separator,
        ui::elevated_surface(p),
        clip,
    );

    let head = Rect::new(rect.x, rect.y, rect.w, 30.0);
    draw_button(frame, p, head, clip, hover == Some(hit), false);
    let cy = head.y + head.h / 2.0;

    // 1. 语义类型图标（命令 / 搜索 / 差异 / 智能体）
    let k_low = kind.to_ascii_lowercase();
    match k_low.as_str() {
        "execute" | "command" | "bash" => {
            icons::terminal(frame, (head.x + 14.0, cy), p.accent, clip);
        }
        "read" | "search" | "explore" => {
            icons::search(frame, (head.x + 14.0, cy), 0.85, p.accent, clip);
        }
        "edit" | "write" => {
            icons::compare(frame, (head.x + 14.0, cy), p.git_modified, clip);
        }
        _ => {
            icons::sparkle(frame, (head.x + 14.0, cy), p.accent, clip);
        }
    }

    // 2. 右侧状态矢量图标与折叠指示箭头
    let s_low = status.to_ascii_lowercase();
    let status_x = head.right() - 28.0;
    if matches!(s_low.as_str(), "failed" | "error") {
        icons::error(frame, (status_x, cy), p.error, clip);
    } else if matches!(s_low.as_str(), "in_progress" | "running" | "pending") {
        icons::spinner(frame, (status_x, cy), 4.2, icons::spin_turn(), p.accent, clip);
    } else {
        icons::done(frame, (status_x, cy), p.git_added, clip);
    }
    let is_open = expanded || app.agent.expanded_tools.contains(&entry_id);
    icons::chevron(
        frame,
        (head.right() - 12.0, cy),
        6.0,
        if is_open {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_dim,
        clip,
    );

    // 3. 类别胶囊徽标 + 工具标题
    let kind_badge = match k_low.as_str() {
        "execute" | "command" | "bash" => "命令",
        "edit" | "write" => "编辑",
        "read" => "读取",
        "search" | "explore" => "检索",
        "" => "工具",
        _ => kind,
    };
    let badge_end = ui::draw_pill_badge(
        app,
        frame,
        head.x + 25.0,
        cy,
        kind_badge,
        p.selected_inactive,
        None,
        p.text_muted,
        clip,
    );
    let verb = if title.trim().is_empty() { name } else { title };
    let max_title_w = (status_x - 10.0 - (badge_end + 6.0)).max(20.0);
    let txt = truncate_end(frame, verb, app.fonts.ui_small, max_title_w);
    ui_text_small(frame, app, badge_end + 6.0, head, &txt, p.text, clip);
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
            (row.right() - 56.0 - fx).max(16.0),
        );
        ui_text_small(frame, app, fx, row, &path, p.text, clip);
        ui::draw_pill_badge(
            app,
            frame,
            row.right() - 48.0,
            rcy,
            "Diff",
            p.selected_inactive,
            Some(p.separator),
            p.accent,
            clip,
        );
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
