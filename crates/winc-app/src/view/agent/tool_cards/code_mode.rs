//! 【Winc Agent】【Code Mode JS 沙箱工具卡片】适配 `exec` 与 `wait` 持久 `QuickJS` 编排工具：
//! - 折叠态保持 Synara 静谧去盒化单行（沙箱图标 + JS 首行摘要或 Cell ID + 紧凑胶囊 + 状态指示）；
//! - 展开态采用 12px 圆角卡片：顶栏附带 `JS · NL` / `cell-N` 胶囊与一键复制，内部井区以等宽字体
//!   呈现轻量 JavaScript 语法着色脚本、`@exec` 参数元行以及语义着色 Cell 输出。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use serde_json::Value;
use winc_agent::kernel::code_mode::parse_exec_source;

use super::shell_fmt::{classify_output_line, output_line_color};
use super::{ToolViewArgs, draw_status_mark, is_tool_open, status_reserve};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::markdown::wrap_font_lines;
use crate::view::agent::tool_card::{
    MAX_CONSOLE_LINES, MAX_EXPANDED_CONSOLE_LINES, draw_tool_images, measure_tool_images_height,
};
use crate::view::agent::ui;
use crate::view::{draw_button, truncate_end, ui_text_small};

/// 展开态 JS 脚本默认展示最大行数（点击底部展开后放宽至全量上限）。
const MAX_JS_PREVIEW_LINES: usize = 10;
const MAX_JS_EXPANDED_LINES: usize = 80;

/// 解析后的 Code Mode 工具展示元数据。
struct CodeModeMeta {
    is_terminate: bool,
    header_summary: String,
    badge: Option<String>,
    pragma_line: Option<String>,
    script: Option<String>,
    output_text: String,
}

/// 从 `exec` / `wait` 入参与输出提取结构化展示摘要、脚本正文与 Cell 元信息。
fn extract_meta(args: &ToolViewArgs<'_>) -> CodeModeMeta {
    let is_wait = args.name.trim().eq_ignore_ascii_case("wait");
    let is_terminate = is_wait
        && args
            .raw_input
            .and_then(|v| v.get("terminate"))
            .and_then(Value::as_bool)
            == Some(true);
    let output_text = args.output.trim().to_owned();

    if is_wait {
        let cell_id = args
            .raw_input
            .and_then(|v| v.get("cell_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("cell");
        let mut params = vec![format!("cell={cell_id}")];
        if let Some(ms) = args
            .raw_input
            .and_then(|v| v.get("yield_time_ms"))
            .and_then(Value::as_u64)
        {
            params.push(format!("yield={ms}ms"));
        }
        if let Some(tok) = args
            .raw_input
            .and_then(|v| v.get("max_tokens"))
            .and_then(Value::as_u64)
        {
            params.push(format!("max_tokens={tok}"));
        }
        if is_terminate {
            params.push("terminate=true".into());
        }
        let prefix = if is_terminate { "终止 Cell" } else { "等待 Cell" };
        let badge = if is_terminate {
            Some("已终止".to_owned())
        } else {
            Some(cell_id.to_owned())
        };
        return CodeModeMeta {
            is_terminate,
            header_summary: format!("{prefix} · {cell_id}"),
            badge,
            pragma_line: Some(params.join(" · ")),
            script: None,
            output_text,
        };
    }

    let raw_code = args
        .raw_input
        .and_then(|v| v.get("code"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let Some(src) = raw_code else {
        let clean = args.title.trim();
        let brief = clean
            .strip_prefix("exec:")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(if clean.is_empty() { "Code Mode" } else { clean });
        return CodeModeMeta {
            is_terminate: false,
            header_summary: format!("Code Mode · {brief}"),
            badge: extract_cell_id(&output_text),
            pragma_line: None,
            script: None,
            output_text,
        };
    };

    let (clean_code, pragma_yield, pragma_tok) = match parse_exec_source(src) {
        Ok(parsed) => (parsed.code, parsed.yield_time_ms, parsed.max_output_tokens),
        Err(_) => (src.to_owned(), None, None),
    };
    let line_cnt = clean_code.lines().count().max(1);
    let first_line = clean_code
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("//"))
        .or_else(|| clean_code.lines().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or("js");

    let yield_ms = args
        .raw_input
        .and_then(|v| v.get("yield_time_ms"))
        .and_then(Value::as_u64)
        .or(pragma_yield);
    let max_tok = args
        .raw_input
        .and_then(|v| v.get("max_output_tokens"))
        .and_then(Value::as_u64)
        .or(pragma_tok.map(|v| v as u64));

    let mut badge_parts = vec![format!("JS · {line_cnt}L")];
    if let Some(cid) = extract_cell_id(&output_text) {
        badge_parts.push(cid);
    }
    let mut param_parts = Vec::new();
    if let Some(ms) = yield_ms {
        param_parts.push(format!("yield={ms}ms"));
    }
    if let Some(tok) = max_tok {
        param_parts.push(format!("max_tokens={tok}"));
    }
    let pragma_line =
        (!param_parts.is_empty()).then(|| format!("@exec · {}", param_parts.join(" · ")));

    CodeModeMeta {
        is_terminate: false,
        header_summary: format!("Code Mode · {first_line}"),
        badge: Some(badge_parts.join(" · ")),
        pragma_line,
        script: Some(clean_code),
        output_text,
    }
}

/// 从 Cell 输出文本中提取首个 `cell-N` 标识。
fn extract_cell_id(output: &str) -> Option<String> {
    let idx = output.find("cell-")?;
    let rest = &output[idx..];
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .unwrap_or(rest.len());
    let cid = &rest[..end];
    (cid.len() > "cell-".len()).then(|| cid.to_owned())
}

/// 轻量级 JS 词法着色单元类别。
#[derive(Clone, Copy)]
enum JsTok {
    Keyword,
    Builtin,
    StringLit,
    Number,
    Comment,
    Func,
    Plain,
}

/// 将单行 JS 源码切分为轻量着色片段（无正则、零回溯、单遍 O(n)）。
fn tokenize_js_line(line: &str) -> Vec<(&str, JsTok)> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut out = Vec::new();

    while i < len {
        // 1. 行注释 `// ...`
        if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            out.push((&line[i..], JsTok::Comment));
            break;
        }
        // 2. 字符串字面量（单引号 / 双引号 / 反引号）
        if matches!(bytes[i], b'"' | b'\'' | b'`') {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((&line[start..i], JsTok::StringLit));
            continue;
        }
        // 3. 数值字面量
        if bytes[i].is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            out.push((&line[start..i], JsTok::Number));
            continue;
        }
        // 4. 标识符与关键字
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' || bytes[i] == b'$' {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'$')
            {
                i += 1;
            }
            let word = &line[start..i];
            let is_call = bytes.get(i) == Some(&b'(');
            let kind = if matches!(
                word,
                "const"
                    | "let"
                    | "var"
                    | "async"
                    | "await"
                    | "function"
                    | "return"
                    | "if"
                    | "else"
                    | "for"
                    | "while"
                    | "of"
                    | "in"
                    | "try"
                    | "catch"
                    | "finally"
                    | "throw"
                    | "new"
                    | "true"
                    | "false"
                    | "null"
                    | "undefined"
            ) {
                JsTok::Keyword
            } else if matches!(
                word,
                "tools" | "Promise" | "console" | "JSON" | "Math" | "Object" | "Array" | "store"
            ) {
                JsTok::Builtin
            } else if is_call {
                JsTok::Func
            } else {
                JsTok::Plain
            };
            out.push((word, kind));
            continue;
        }
        // 5. 空白与标点（按 UTF-8 字符边界推进，安全支持中文字符串外字符）
        let start = i;
        let ch = line[i..].chars().next().unwrap_or(' ');
        i += ch.len_utf8();
        out.push((&line[start..i], JsTok::Plain));
    }
    out
}

/// 按 JS 语法着色绘制单行等宽代码。
fn draw_colored_js_line(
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
    for (tok, kind) in tokenize_js_line(line) {
        let col = match kind {
            JsTok::Keyword => p.syntax_keyword,
            JsTok::Builtin => p.syntax_builtin,
            JsTok::StringLit => p.syntax_string,
            JsTok::Number => p.syntax_number,
            JsTok::Comment => p.syntax_comment,
            JsTok::Func => p.syntax_function,
            JsTok::Plain => p.text,
        };
        frame.text(font, (cx, baseline), tok, col, clip);
        cx += frame.measure(font, tok);
    }
}

/// 为顶部吸顶折叠标题栏提供 Code Mode 精简摘要与胶囊徽标（仅在吸顶激活时按需调用）。
pub(super) fn sticky_summary(args: &ToolViewArgs<'_>) -> (String, Option<String>) {
    let meta = extract_meta(args);
    (meta.header_summary, meta.badge)
}

/// 估算 Code Mode 工具卡片的逻辑高度（与绘制阶段严格对齐）。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let well_h = if is_open {
        let meta = extract_meta(args);
        measure_well_height(app, frame, args.entry_id, &meta, content_w)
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

fn measure_well_height(
    app: &App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    meta: &CodeModeMeta,
    content_w: f32,
) -> f32 {
    let inner_w = (content_w - 36.0).max(60.0);
    let mono = Font::mono(app.fonts.ui_small);
    let full_open = app.agent.expanded_full_outputs.contains(&entry_id);
    let mut lines_count = 0usize;
    let mut has_pragma = false;
    let mut has_code = false;
    let mut has_out = false;
    let mut has_toggle = false;

    if meta.pragma_line.is_some() {
        lines_count += 1;
        has_pragma = true;
    }
    if let Some(code) = meta.script.as_deref() {
        let wrapped = wrap_font_lines(frame, code, mono, inner_w);
        let cap = if full_open {
            MAX_JS_EXPANDED_LINES
        } else {
            MAX_JS_PREVIEW_LINES
        };
        lines_count += wrapped.len().min(cap);
        if wrapped.len() > MAX_JS_PREVIEW_LINES {
            has_toggle = true;
        }
        has_code = true;
    }
    if !meta.output_text.is_empty() {
        let wrapped = wrap_font_lines(frame, &meta.output_text, mono, inner_w);
        let cap = if full_open {
            MAX_EXPANDED_CONSOLE_LINES
        } else {
            MAX_CONSOLE_LINES
        };
        lines_count += wrapped.len().min(cap);
        if wrapped.len() > MAX_CONSOLE_LINES {
            has_toggle = true;
        }
        has_out = true;
    }
    if lines_count == 0 {
        return 0.0;
    }
    let sep_h = if (has_pragma || has_code) && has_out {
        7.0
    } else {
        0.0
    };
    let more_h = if has_toggle { 22.0 } else { 0.0 };
    lines_count as f32 * 16.5 + sep_h + more_h + 20.0
}

/// 绘制 Code Mode 持久 JS 沙箱工具卡片（折叠单行 / 展开圆角 JS 语法着色卡）。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
) {
    let palette = Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ToolToggle(args.entry_id);
    let is_open = is_tool_open(app, args);
    let meta = extract_meta(args);
    let has_well = is_open
        && (meta.pragma_line.is_some() || meta.script.is_some() || !meta.output_text.is_empty());
    let has_images = !args.images.is_empty() && !args.image_collapsed;
    let has_body = has_well || has_images;

    let s_low = args.status.trim().to_ascii_lowercase();
    let is_failed = matches!(s_low.as_str(), "failed" | "error");
    let is_running = matches!(s_low.as_str(), "in_progress" | "running" | "pending");

    // 1. 展开态绘制 12px 细描边圆角卡片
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

    let badge_w = meta
        .badge
        .as_deref()
        .map(|b| ui::measure_pill_w(app, frame, b) + 8.0)
        .unwrap_or(0.0);
    let text_w = frame.measure(Font::ui(app.fonts.ui_small), &meta.header_summary);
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

    // 2. 沙箱语义图标 + 右侧状态/复制/胶囊
    let ix = if has_body { head.x + 13.0 } else { head.x + 10.0 };
    let icon_col = if is_failed {
        p.error
    } else if is_running || has_body {
        p.accent
    } else if hovered {
        p.text_muted
    } else {
        p.text_dim
    };
    agent_icons::code_sandbox(frame, (ix, cy), icon_col, clip);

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
        let copy_id = (args.entry_id << 16) ^ 0xC0D3;
        let payload = match (meta.script.as_deref(), meta.output_text.as_str()) {
            (Some(js), "") => js.to_owned(),
            (Some(js), out) => format!("{js}\n\n// Output\n{out}"),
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

    if let Some(b) = meta.badge.as_deref() {
        let bw = ui::measure_pill_w(app, frame, b);
        if right_edge - bw > ix + 48.0 {
            let base = ui::elevated_surface(p);
            let (bg, fg) = if is_failed {
                (ui::tinted_surface(base, p.error, 0.12), p.error)
            } else if meta.is_terminate {
                (ui::tinted_surface(base, p.warning, 0.12), p.warning)
            } else if is_running {
                (ui::tinted_surface(base, p.accent, 0.14), p.accent)
            } else {
                (ui::tinted_surface(base, p.accent, 0.10), p.accent)
            };
            ui::draw_pill_badge(app, frame, right_edge - bw, cy, b, bg, None, fg, clip);
            right_edge = right_edge - bw - 8.0;
        }
    }

    let text_x = ix + 13.0;
    let max_title_w = (right_edge - text_x).max(20.0);
    let txt = truncate_end(frame, &meta.header_summary, app.fonts.ui_small, max_title_w);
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

    // 3. 展开态 JS 源码与 Cell 输出井区
    let mut y = head.bottom() + 4.0;
    if has_well {
        let inner_w = (rect.w - 36.0).max(60.0);
        let mono = Font::mono(app.fonts.ui_small);
        let full_open = app.agent.expanded_full_outputs.contains(&args.entry_id);

        let js_lines = meta
            .script
            .as_deref()
            .map(|c| wrap_font_lines(frame, c, mono, inner_w))
            .unwrap_or_else(|| Arc::new(Vec::new()));
        let out_lines = if meta.output_text.is_empty() {
            Arc::new(Vec::new())
        } else {
            wrap_font_lines(frame, &meta.output_text, mono, inner_w)
        };
        let js_cap = if full_open {
            MAX_JS_EXPANDED_LINES
        } else {
            MAX_JS_PREVIEW_LINES
        };
        let out_cap = if full_open {
            MAX_EXPANDED_CONSOLE_LINES
        } else {
            MAX_CONSOLE_LINES
        };
        let js_shown = js_lines.len().min(js_cap);
        let out_shown = out_lines.len().min(out_cap);
        let pragma_shown = usize::from(meta.pragma_line.is_some());
        let has_toggle =
            js_lines.len() > MAX_JS_PREVIEW_LINES || out_lines.len() > MAX_CONSOLE_LINES;
        let sep_h = if (pragma_shown + js_shown) > 0 && out_shown > 0 {
            7.0
        } else {
            0.0
        };
        let well_h = (pragma_shown + js_shown + out_shown) as f32 * 16.5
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
        if let Some(pragma) = meta.pragma_line.as_deref() {
            let row = Rect::new(well.x + 8.0, ly, inner_w, 16.5);
            if row.bottom() >= clip.y && row.y <= clip.bottom() {
                let baseline = row.y + (row.h + app.fonts.ui_small * 0.72) / 2.0;
                let shown = truncate_end(frame, pragma, app.fonts.ui_small, inner_w);
                frame.text(mono, (row.x, baseline), &shown, p.syntax_comment, clip);
            }
            ly += 16.5;
        }
        for line in js_lines.iter().take(js_shown) {
            let row = Rect::new(well.x + 8.0, ly, inner_w, 16.5);
            if row.bottom() >= clip.y && row.y <= clip.bottom() {
                draw_colored_js_line(frame, p, app.fonts.ui_small, row.x, row, line, clip);
            }
            ly += 16.5;
        }
        if (pragma_shown + js_shown) > 0 && out_shown > 0 {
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
                let col = output_line_color(p, classify_output_line(line));
                let baseline = row.y + (row.h + app.fonts.ui_small * 0.72) / 2.0;
                frame.text(mono, (row.x, baseline), line, col, clip);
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
            let total_lines = js_lines.len() + out_lines.len();
            let hint = if full_open {
                format!("收起完整脚本与输出（共 {total_lines} 行）")
            } else {
                format!("展开完整脚本与输出（共 {total_lines} 行）")
            };
            let hint_w = frame.measure(Font::ui(app.fonts.ui_small), &hint);
            let ink = if exp_hov { p.accent } else { p.text_muted };
            let shown_hint =
                truncate_end(frame, &hint, app.fonts.ui_small, (foot.w - 22.0).max(20.0));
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
