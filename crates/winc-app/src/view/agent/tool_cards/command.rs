//! 【Winc Agent】【终端命令工具卡片】适配 `run_command`/`bash`/`execute`/`bash_output`/`kill_shell`：
//! - 折叠态保持 Synara 静谧去盒化单行（终端图标 + 命令预览 + 退出码/运行流光/状态徽标）；
//! - 展开态升级为 12px 圆角终端卡片：顶栏附带退出码绿/红胶囊与一键复制，内部以等宽字体绘制
//!   Shell 语法着色命令行（`$ cmd`）及经过提炼与语义着色的终端输出结果。

use std::sync::Arc;

use cpui_render::{Color, Font, Frame, Rect};
use serde_json::Value;

use super::shell_fmt::{
    classify_output_line, extract_exit_code_fast, output_line_color, parse_shell_output,
    shell_token_color, tokenize_shell_line,
};
use super::{ToolViewArgs, draw_status_mark, is_tool_open, status_reserve};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::agent::markdown::wrap_font_lines;
use crate::view::agent::tool_card::{
    MAX_CONSOLE_LINES, MAX_EXPANDED_CONSOLE_LINES, draw_tool_images, measure_tool_images_height,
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

/// 返回命令工具的轻量语义状态标签（退出码 / 失败 / 运行中 / 终止进程 / 终端输出）。
fn command_badge(
    name: &str,
    exit_code: Option<i32>,
    is_failed: bool,
    is_running: bool,
) -> Option<(String, bool, bool)> {
    let low = name.trim().to_ascii_lowercase();
    if low == "kill_shell" {
        return Some(("终止进程".into(), false, false));
    }
    if low == "bash_output" {
        return Some(("终端输出".into(), false, false));
    }
    if let Some(code) = exit_code {
        return Some((format!("exit {code}"), code != 0, code == 0));
    }
    if is_failed {
        return Some(("失败".into(), true, false));
    }
    if is_running {
        return Some(("运行中".into(), false, false));
    }
    None
}

/// 以 Shell 语法着色绘制单行等宽命令。
fn draw_colored_shell_line(
    frame: &mut Frame<'_>,
    p: &Palette,
    size: f32,
    x: f32,
    row: Rect,
    line: &str,
    clip: Rect,
) {
    let font = Font::mono(size);
    let baseline = row.y + (row.h + size * 0.72) / 2.0;
    let mut cx = x;
    for (tok, kind) in tokenize_shell_line(line) {
        let col = shell_token_color(p, kind);
        frame.text(font, (cx, baseline), tok, col, clip);
        cx += frame.measure(font, tok);
    }
}

/// 按等宽字体绘制单行输出。
fn draw_mono_line(
    frame: &mut Frame<'_>,
    size: f32,
    x: f32,
    row: Rect,
    text: &str,
    color: Color,
    clip: Rect,
) {
    let font = Font::mono(size);
    let baseline = row.y + (row.h + size * 0.72) / 2.0;
    frame.text(font, (x, baseline), text, color, clip);
}

/// 计算展开态终端井区（着色 `$ cmd` + 结构化输出行 + 可点击展开/收起尾行）的逻辑高度。
fn measure_terminal_well_height(
    app: &App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    cmd: Option<&str>,
    output: &str,
    content_w: f32,
) -> f32 {
    let inner_w = (content_w - 36.0).max(60.0);
    let mono = Font::mono(app.fonts.ui_small);
    let parsed = parse_shell_output(output);
    let full_open = app.agent.expanded_full_outputs.contains(&entry_id);
    let mut lines_count = 0usize;
    let mut has_cmd = false;
    if let Some(c) = cmd {
        let cmd_lines = wrap_font_lines(frame, &format!("$ {c}"), mono, inner_w);
        lines_count += cmd_lines.len().min(if full_open { 8 } else { 3 });
        has_cmd = true;
    }
    let body_joined = parsed.body_lines.join("\n");
    let mut has_out = false;
    let mut has_toggle = false;
    if !body_joined.trim().is_empty() {
        let out_lines = wrap_font_lines(frame, &body_joined, mono, inner_w);
        let cap = if full_open {
            MAX_EXPANDED_CONSOLE_LINES
        } else {
            MAX_CONSOLE_LINES
        };
        lines_count += out_lines.len().min(cap);
        has_toggle = out_lines.len() > MAX_CONSOLE_LINES;
        has_out = true;
    } else if parsed.exit_code.is_some() {
        lines_count += 1;
        has_out = true;
    }
    if lines_count == 0 {
        return 0.0;
    }
    let sep_h = if has_cmd && has_out { 7.0 } else { 0.0 };
    let more_h = if has_toggle { 22.0 } else { 0.0 };
    lines_count as f32 * 16.5 + sep_h + more_h + 20.0
}

/// 为顶部吸顶折叠标题栏提供终端命令精简摘要与退出码/运行状态胶囊。
pub(super) fn sticky_summary(args: &ToolViewArgs<'_>) -> (String, Option<String>) {
    let cmd = extract_command_text(args);
    let exit_code = extract_exit_code_fast(args.output);
    let s_low = args.status.trim().to_ascii_lowercase();
    let is_failed = matches!(s_low.as_str(), "failed" | "error")
        || exit_code.is_some_and(|c| c != 0);
    let is_running = matches!(s_low.as_str(), "in_progress" | "running" | "pending");
    let badge = command_badge(args.name, exit_code, is_failed, is_running).map(|(b, _, _)| b);
    let raw = if !args.title.trim().is_empty() {
        args.title.trim().to_owned()
    } else if let Some(c) = cmd {
        c
    } else {
        "终端命令".to_owned()
    };
    let summary = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    (summary, badge)
}

/// 估算终端命令工具卡片的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let well_h = if is_open {
        let cmd = extract_command_text(args);
        measure_terminal_well_height(
            app,
            frame,
            args.entry_id,
            cmd.as_deref(),
            args.output,
            content_w,
        )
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

/// 绘制终端命令执行卡片（去盒化静谧折叠行 / Shell 语法着色展开卡）。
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
    // 折叠态仅零拷贝提取退出码，避免对大型命令输出逐行克隆解析
    let parsed_open = is_open.then(|| parse_shell_output(args.output));
    let exit_code = parsed_open
        .as_ref()
        .map_or_else(|| extract_exit_code_fast(args.output), |po| po.exit_code);
    let has_well = parsed_open.as_ref().is_some_and(|po| {
        cmd.is_some() || !po.body_lines.is_empty() || po.exit_code.is_some()
    });
    let has_images = !args.images.is_empty() && !args.image_collapsed;
    let has_body = has_well || has_images;

    let s_low = args.status.trim().to_ascii_lowercase();
    let is_failed = matches!(s_low.as_str(), "failed" | "error")
        || exit_code.is_some_and(|c| c != 0);
    let is_running = matches!(s_low.as_str(), "in_progress" | "running" | "pending");
    let badge = command_badge(args.name, exit_code, is_failed, is_running);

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
            args.title
                .trim()
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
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
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    };

    let badge_w = badge
        .as_ref()
        .map(|(b, _, _)| ui::measure_pill_w(app, frame, b) + 8.0)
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
    // 1. 先压入整行折叠热区，再压入右上角复制按钮热区，避免逆序命中测试遮蔽复制键
    app.hits.agent.push(head.intersect(clip), hit);
    let cy = head.y + head.h / 2.0;

    // 2. 终端语义图标与右侧折叠/状态/复制/退出码胶囊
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
        if hovered { p.text } else { p.text_dim },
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

    if let Some((b, is_err_badge, is_ok_badge)) = badge.as_ref() {
        let bw = ui::measure_pill_w(app, frame, b);
        if right_edge - bw > ix + 48.0 {
            let base = ui::elevated_surface(p);
            let (bg, fg) = if *is_err_badge {
                (ui::tinted_surface(base, p.error, 0.12), p.error)
            } else if *is_ok_badge {
                (ui::tinted_surface(base, p.git_added, 0.12), p.git_added)
            } else if is_running {
                (ui::tinted_surface(base, p.accent, 0.12), p.accent)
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
    if is_running {
        ui::draw_shimmer_text(app, frame, text_x, head, &txt, p.text_dim, p.text, clip);
    } else {
        ui_text_small(frame, app, text_x, head, &txt, title_col, clip);
    }

    // 3. 展开态等宽终端井区（Shell 语法着色 `$ cmd` + 语义着色终端输出，并跳过裁剪外行）
    let mut y = head.bottom() + 4.0;
    if has_well
        && let Some(parsed) = parsed_open.as_ref()
    {
        let inner_w = (rect.w - 36.0).max(60.0);
        let mono = Font::mono(app.fonts.ui_small);
        let cmd_lines = cmd
            .as_deref()
            .map(|c| wrap_font_lines(frame, &format!("$ {c}"), mono, inner_w))
            .unwrap_or_else(|| Arc::new(Vec::new()));
        let body_joined = parsed.body_lines.join("\n");
        let out_lines = if !body_joined.trim().is_empty() {
            wrap_font_lines(frame, &body_joined, mono, inner_w)
        } else if let Some(code) = parsed.exit_code {
            Arc::new(vec![format!("命令已结束（退出码 {code}，无标准输出）")])
        } else {
            Arc::new(Vec::new())
        };
        let full_open = app.agent.expanded_full_outputs.contains(&args.entry_id);
        let cmd_shown = cmd_lines.len().min(if full_open { 8 } else { 3 });
        let out_cap = if full_open {
            MAX_EXPANDED_CONSOLE_LINES
        } else {
            MAX_CONSOLE_LINES
        };
        let out_shown = out_lines.len().min(out_cap);
        let has_toggle = out_lines.len() > MAX_CONSOLE_LINES;
        let sep_h = if cmd_shown > 0 && out_shown > 0 {
            7.0
        } else {
            0.0
        };
        let well_h = (cmd_shown + out_shown) as f32 * 16.5
            + sep_h
            + if has_toggle { 22.0 } else { 0.0 }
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
            if row.bottom() >= clip.y && row.y <= clip.bottom() {
                draw_colored_shell_line(frame, p, app.fonts.ui_small, row.x, row, line, clip);
            }
            ly += 16.5;
        }
        if cmd_shown > 0 && out_shown > 0 {
            if ly + 7.0 >= clip.y && ly <= clip.bottom() {
                frame.rect_clipped(
                    Rect::new(well.x + 8.0, ly + 3.0, (well.w - 16.0).max(0.0), 1.0),
                    0.0,
                    ui::soft_divider(p),
                    clip,
                );
            }
            ly += 7.0;
        }
        for line in out_lines.iter().take(out_shown) {
            let row = Rect::new(well.x + 8.0, ly, inner_w, 16.5);
            if row.bottom() >= clip.y && row.y <= clip.bottom() {
                let kind = classify_output_line(line);
                let col = output_line_color(p, kind);
                draw_mono_line(frame, app.fonts.ui_small, row.x, row, line, col, clip);
            }
            ly += 16.5;
        }
        if has_toggle {
            let exp_hit = AgentHit::ToolOutputExpand(args.entry_id);
            let exp_hov = hover == Some(exp_hit);
            let foot = Rect::new(well.x + 6.0, ly + 2.0, (well.w - 12.0).max(24.0), 20.0);
            if exp_hov {
                frame.rect_clipped(foot, RADIUS_ROW, p.hover, clip);
            }
            let hint = if full_open {
                if out_lines.len() > MAX_EXPANDED_CONSOLE_LINES {
                    format!(
                        "收起长输出（已展示 {MAX_EXPANDED_CONSOLE_LINES}/{} 行，完整内容可点右上角复制）",
                        out_lines.len()
                    )
                } else {
                    format!("收起长输出（共 {} 行）", out_lines.len())
                }
            } else {
                format!("展开全部 {} 行（当前仅展示前 {MAX_CONSOLE_LINES} 行）", out_lines.len())
            };
            let hint_w = frame.measure(Font::ui(app.fonts.ui_small), &hint);
            let ink = if exp_hov { p.accent } else { p.text_muted };
            let shown_hint = truncate_end(frame, &hint, app.fonts.ui_small, (foot.w - 22.0).max(20.0));
            ui_text_small(frame, app, foot.x + 4.0, foot, &shown_hint, ink, clip);
            let chev_x = (foot.x + 4.0 + hint_w + 9.0).min(foot.right() - 8.0);
            icons::chevron(
                frame,
                (chev_x, foot.y + foot.h / 2.0),
                4.8,
                if full_open {
                    Direction::Up
                } else {
                    Direction::Down
                },
                ink,
                clip,
            );
            app.hits.agent.push(foot.intersect(clip), exp_hit);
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
