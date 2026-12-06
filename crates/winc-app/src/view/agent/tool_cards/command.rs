//! 【Winc Agent】【终端命令工具卡片】适配 `run_command`/`bash`/`execute`/`bash_output`/`kill_shell`：
//! - 折叠态保持 Synara 静谧去盒化单行（终端图标 + 语义标签/等宽命令预览 + 展开箭头）；
//! - 展开态升级为 12px 圆角终端卡片：顶栏附带一键复制命令与输出，内部以等宽字体展示 `$ command` 与截断可控的输出区。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use serde_json::Value;

use super::{ToolViewArgs, draw_status_mark, is_tool_open, status_reserve};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::agent::markdown::wrap_font_lines;
use crate::view::agent::tool_card::{
    MAX_CONSOLE_LINES, draw_tool_images, measure_tool_images_height,
};
use crate::view::agent::ui;
use crate::view::{draw_button, truncate_end, ui_text_small};

/// 从 `raw_input` 或标题中提取可读的终端命令行字符串。
fn extract_command_text<'a>(args: &'a ToolViewArgs<'a>) -> Option<String> {
    if let Some(inp) = args.raw_input {
        for key in ["command", "CommandLine", "cmd", "command_line"] {
            if let Some(val) = inp.get(key) {
                if let Some(s) = val.as_str()
                    && !s.trim().is_empty()
                {
                    return Some(s.trim().to_owned());
                }
                if let Some(arr) = val.as_array() {
                    let parts: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
                    if !parts.is_empty() {
                        return Some(parts.join(" "));
                    }
                }
            }
        }
    }
    let trimmed = args.title.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_owned());
    }
    None
}

/// 返回命令工具的轻量语义前缀标签（终止进程 / 终端输出 / 运行命令）。
fn command_badge(name: &str, is_failed: bool, is_running: bool) -> Option<&'static str> {
    let low = name.trim().to_ascii_lowercase();
    if low == "kill_shell" {
        return Some("终止进程");
    }
    if low == "bash_output" {
        return Some("终端输出");
    }
    if is_failed {
        return Some("失败");
    }
    if is_running {
        return Some("运行中");
    }
    None
}

/// 按等宽字体单行绘制，基线居中对齐于 `row`。
fn draw_mono_line(
    frame: &mut Frame<'_>,
    size: f32,
    x: f32,
    row: Rect,
    text: &str,
    color: cpui_render::Color,
    clip: Rect,
) {
    let font = Font::mono(size);
    let baseline = row.y + (row.h + size * 0.72) / 2.0;
    frame.text(font, (x, baseline), text, color, clip);
}

/// 计算展开态终端井区（`$ cmd` + 输出行）的逻辑高度。
fn measure_terminal_well_height(
    app: &App,
    frame: &mut Frame<'_>,
    cmd: Option<&str>,
    output: &str,
    content_w: f32,
) -> f32 {
    let inner_w = (content_w - 36.0).max(60.0);
    let mono = Font::mono(app.fonts.ui_small);
    let mut lines_count = 0usize;
    let mut has_cmd = false;
    if let Some(c) = cmd {
        let cmd_lines = wrap_font_lines(frame, &format!("$ {c}"), mono, inner_w);
        lines_count += cmd_lines.len().min(3);
        has_cmd = true;
    }
    let out_trimmed = output.trim();
    let mut has_more = false;
    if !out_trimmed.is_empty() {
        let out_lines = wrap_font_lines(frame, out_trimmed, mono, inner_w);
        lines_count += out_lines.len().min(MAX_CONSOLE_LINES);
        has_more = out_lines.len() > MAX_CONSOLE_LINES;
    }
    if lines_count == 0 {
        return 0.0;
    }
    let sep_h = if has_cmd && !out_trimmed.is_empty() {
        7.0
    } else {
        0.0
    };
    let more_h = if has_more { 16.0 } else { 0.0 };
    lines_count as f32 * 16.5 + sep_h + more_h + 20.0
}

/// 估算终端命令工具卡片的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let cmd = extract_command_text(args);
    let well_h = if is_open {
        measure_terminal_well_height(app, frame, cmd.as_deref(), args.output, content_w)
    } else {
        0.0
    };
    let img_h = measure_tool_images_height(app, args.entry_id, args.images, args.image_collapsed);
    if well_h > 0.0 || img_h > 0.0 {
        30.0 + well_h + img_h + 6.0
    } else {
        26.0
    }
}

/// 绘制终端命令执行卡片（去盒化静谧折叠行 / 等宽终端展开卡）。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ToolToggle(args.entry_id);
    let is_open = is_tool_open(app, args);
    let cmd = extract_command_text(args);
    let has_well = is_open && (cmd.is_some() || !args.output.trim().is_empty());
    let has_images = !args.images.is_empty() && !args.image_collapsed;
    let has_body = has_well || has_images;

    let s_low = args.status.trim().to_ascii_lowercase();
    let is_failed = matches!(s_low.as_str(), "failed" | "error");
    let is_running = matches!(s_low.as_str(), "in_progress" | "running" | "pending");
    let badge = command_badge(args.name, is_failed, is_running);

    // 1. 展开态使用 12px 细描边圆角卡片，折叠态融入时间线
    if has_body {
        let border = if is_failed {
            p.error.alpha(0.32)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(
            frame,
            rect,
            ui::RADIUS_SURFACE,
            border,
            ui::elevated_surface(p),
            clip,
        );
    }

    let summary_raw = if has_body {
        if !args.title.trim().is_empty() {
            args.title.trim().to_owned()
        } else {
            "终端命令".to_owned()
        }
    } else {
        cmd.clone()
            .unwrap_or_else(|| {
                if args.title.trim().is_empty() {
                    args.name.to_owned()
                } else {
                    args.title.trim().to_owned()
                }
            })
            .replace('\n', " ")
    };

    let badge_w = badge
        .map(|b| ui::measure_pill_w(app, frame, b) + 8.0)
        .unwrap_or(0.0);
    let text_w = frame.measure(Font::ui(app.fonts.ui_small), &summary_raw);
    let head_h = if has_body { 30.0 } else { 26.0 };
    let head_w = if has_body {
        rect.w
    } else {
        (text_w + 48.0 + badge_w + status_reserve(args.status)).min(rect.w)
    };
    let head = Rect::new(rect.x, rect.y, head_w, head_h);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(
            if has_body { head.inset(2.0, 2.0) } else { head },
            RADIUS_ROW,
            p.hover,
            clip,
        );
    }
    let cy = head.y + head.h / 2.0;

    // 2. 终端语义图标与右侧折叠/状态/复制控件
    let ix = if has_body { head.x + 13.0 } else { head.x + 10.0 };
    let icon_col = if is_failed {
        p.error
    } else if hovered || has_body {
        p.text_muted
    } else {
        p.text_dim
    };
    icons::terminal(frame, (ix, cy), icon_col, clip);

    let chevron_x = head.right() - 10.0;
    let mut right_edge = draw_status_mark(frame, p, args.status, chevron_x - 10.0, cy, clip);
    icons::chevron(
        frame,
        (chevron_x, cy),
        5.0,
        if is_open {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_dim,
        clip,
    );

    if has_well {
        let copy_id = (args.entry_id << 16) ^ 0xC0DE;
        let payload = match (&cmd, args.output.trim()) {
            (Some(c), "") => c.clone(),
            (Some(c), out) => format!("$ {c}\n{out}"),
            (None, out) => out.to_owned(),
        };
        app.hits
            .agent
            .code_blocks
            .push((copy_id, Arc::from(payload.as_str())));
        let copy_hit = AgentHit::CodeCopy(copy_id);
        let copy_r = Rect::new(right_edge - 22.0, cy - 10.0, 22.0, 20.0);
        let copy_hov = hover == Some(copy_hit);
        draw_button(frame, p, copy_r, clip, copy_hov, false);
        icons::copy(
            frame,
            (copy_r.x + 11.0, copy_r.y + 10.0),
            if copy_hov { p.text } else { p.text_dim },
            clip,
        );
        app.hits.agent.push(copy_r.intersect(clip), copy_hit);
        right_edge = copy_r.x - 4.0;
    }

    if let Some(b) = badge {
        let bw = ui::measure_pill_w(app, frame, b);
        if right_edge - bw > ix + 48.0 {
            let (bg, fg) = if is_failed {
                (ui::tinted_surface(ui::elevated_surface(p), p.error, 0.12), p.error)
            } else if is_running {
                (ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.12), p.accent)
            } else {
                (ui::soft_surface(p), p.text_dim)
            };
            ui::draw_pill_badge(app, frame, right_edge - bw, cy, b, bg, None, fg, clip);
            right_edge = right_edge - bw - 8.0;
        }
    }

    let text_x = ix + 13.0;
    let max_title_w = (right_edge - text_x).max(20.0);
    let txt = truncate_end(frame, &summary_raw, app.fonts.ui_small, max_title_w);
    let title_col = if has_body || hovered {
        p.text
    } else {
        p.text_muted
    };
    ui_text_small(frame, app, text_x, head, &txt, title_col, clip);
    app.hits.agent.push(head.intersect(clip), hit);

    // 3. 展开态等宽终端井区（$ command + 输出行）
    let mut y = head.bottom() + 4.0;
    if has_well {
        let inner_w = (rect.w - 36.0).max(60.0);
        let mono = Font::mono(app.fonts.ui_small);
        let cmd_lines = cmd
            .as_deref()
            .map(|c| wrap_font_lines(frame, &format!("$ {c}"), mono, inner_w))
            .unwrap_or_default();
        let out_trimmed = args.output.trim();
        let out_lines = if out_trimmed.is_empty() {
            Vec::new()
        } else {
            wrap_font_lines(frame, out_trimmed, mono, inner_w)
        };
        let cmd_shown = cmd_lines.len().min(3);
        let out_shown = out_lines.len().min(MAX_CONSOLE_LINES);
        let has_more = out_lines.len() > MAX_CONSOLE_LINES;
        let sep_h = if cmd_shown > 0 && out_shown > 0 {
            7.0
        } else {
            0.0
        };
        let well_h = (cmd_shown + out_shown) as f32 * 16.5
            + sep_h
            + if has_more { 16.0 } else { 0.0 }
            + 12.0;
        let well = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(30.0), well_h);
        ui::draw_bordered_card(
            frame,
            well,
            RADIUS_ROW + 2.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            clip,
        );
        let mut ly = well.y + 6.0;
        for line in cmd_lines.iter().take(cmd_shown) {
            let row = Rect::new(well.x + 8.0, ly, inner_w, 16.5);
            let col = if is_failed { p.error } else { p.text };
            draw_mono_line(frame, app.fonts.ui_small, row.x, row, line, col, clip);
            ly += 16.5;
        }
        if cmd_shown > 0 && out_shown > 0 {
            frame.rect_clipped(
                Rect::new(well.x + 8.0, ly + 3.0, (well.w - 16.0).max(0.0), 1.0),
                0.0,
                ui::soft_divider(p),
                clip,
            );
            ly += 7.0;
        }
        for line in out_lines.iter().take(out_shown) {
            let row = Rect::new(well.x + 8.0, ly, inner_w, 16.5);
            draw_mono_line(frame, app.fonts.ui_small, row.x, row, line, p.text_muted, clip);
            ly += 16.5;
        }
        if has_more {
            let foot = Rect::new(well.x + 8.0, ly, inner_w, 16.0);
            let hint = format!("… 仅展示前 {MAX_CONSOLE_LINES} 行（共 {} 行）", out_lines.len());
            ui_text_small(frame, app, foot.x, foot, &hint, p.text_dim, clip);
        }
        y = well.bottom() + 6.0;
    }
    let _ = draw_tool_images(
        app,
        frame,
        args.entry_id,
        args.images,
        args.image_collapsed,
        rect,
        y,
        clip,
    );
}
