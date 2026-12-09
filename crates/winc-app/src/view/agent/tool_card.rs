//! 【Winc Agent】【公共工具渲染辅助】提供工具卡片共用的工作区路径精简、控制台输出块与
//! 等比缩放 PNG 图像预览测量与绘制。

use std::sync::OnceLock;

use cpui_render::{Font, Frame, Rect};

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{truncate_end, ui_text_small};

/// 控制台/终端输出区最多直接展示的折叠行数。
pub(super) const MAX_CONSOLE_LINES: usize = 14;
/// 点击「展开全部输出」后单张卡片最多安全渲染的行数上限（避免极端万行输出卡顿）。
pub(super) const MAX_EXPANDED_CONSOLE_LINES: usize = 240;

/// 【Winc Agent】【文本路径精简】将文本中出现的工作区根目录绝对路径前缀替换为简洁相对路径。
///
/// 参数:
/// - `app`: 应用状态
/// - `text`: 原始工具标题或输出文本
///
/// 返回:
/// - 精简后的展示文本
pub(super) fn shorten_workspace_in_text(app: &App, text: &str) -> String {
    let Some(root) = app.editor.root() else {
        return text.to_owned();
    };
    let root_str = root.to_string_lossy();
    let trimmed = root_str
        .strip_prefix(r"\\?\")
        .unwrap_or(&root_str)
        .trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return text.to_owned();
    }
    let with_slash = format!("{trimmed}/");
    let with_bslash = format!("{trimmed}\\");
    let mut out = text.replace(&with_slash, "").replace(&with_bslash, "");
    if trimmed.contains('\\') {
        let norm_slash = format!("{}/", trimmed.replace('\\', "/"));
        out = out.replace(&norm_slash, "");
    }
    out
}

/// 估算展开态控制台输出框占用的逻辑高度（支持点击展开全部长输出；未展开或为空时返回 `0.0`）。
pub(super) fn measure_console_output_height(
    app: &App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    output: &str,
    is_open: bool,
    content_w: f32,
) -> f32 {
    if !is_open || output.trim().is_empty() {
        return 0.0;
    }
    let inner_w = (content_w - 32.0).max(60.0);
    let display = shorten_workspace_in_text(app, output.trim());
    let lines = wrap_text_lines(frame, &display, app.fonts.ui_small, inner_w);
    let full_open = app.agent.expanded_full_outputs.contains(&entry_id);
    let cap = if full_open {
        MAX_EXPANDED_CONSOLE_LINES
    } else {
        MAX_CONSOLE_LINES
    };
    let overflow_row = if lines.len() > MAX_CONSOLE_LINES {
        22.0
    } else {
        0.0
    };
    lines.len().min(cap) as f32 * 16.0 + overflow_row + 18.0
}

/// 在工具卡片内部绘制展开后的控制台文本输出框（超过 14 行时提供可点击展开/收起按钮）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_console_output(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    output: &str,
    is_open: bool,
    rect: Rect,
    y: f32,
    clip: Rect,
) -> f32 {
    if !is_open || output.trim().is_empty() {
        return y;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let inner_w = (rect.w - 32.0).max(40.0);
    let display = shorten_workspace_in_text(app, output.trim());
    let lines = wrap_text_lines(frame, &display, app.fonts.ui_small, inner_w);
    let full_open = app.agent.expanded_full_outputs.contains(&entry_id);
    let cap = if full_open {
        MAX_EXPANDED_CONSOLE_LINES
    } else {
        MAX_CONSOLE_LINES
    };
    let shown = lines.len().min(cap);
    let has_toggle = lines.len() > MAX_CONSOLE_LINES;
    let console_h = shown as f32 * 16.0 + if has_toggle { 22.0 } else { 0.0 } + 12.0;
    let console = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(30.0), console_h);
    ui::draw_bordered_card(
        frame,
        console,
        RADIUS_ROW + 2.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        clip,
    );
    let font = Font::ui(app.fonts.ui_small);
    let mut cy_line = console.y + 6.0;
    for line in lines.iter().take(shown) {
        let row = Rect::new(console.x + 8.0, cy_line, inner_w, 16.0);
        if row.bottom() >= clip.y && row.y <= clip.bottom() {
            draw_console_line_with_paths(app, frame, p, font, line, row, hover, clip);
        }
        cy_line += 16.0;
    }
    if has_toggle {
        let exp_hit = AgentHit::ToolOutputExpand(entry_id);
        let exp_hov = hover == Some(exp_hit);
        let foot = Rect::new(console.x + 6.0, cy_line + 2.0, (console.w - 12.0).max(24.0), 20.0);
        if exp_hov {
            frame.rect_clipped(foot, RADIUS_ROW, p.hover, clip);
        }
        let hint = if full_open {
            format!("收起长输出（共 {} 行）", lines.len())
        } else {
            format!("展开全部 {} 行（当前仅展示前 {MAX_CONSOLE_LINES} 行）", lines.len())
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
    console.bottom() + 6.0
}

/// 控制台输出行拆分后的普通文本与可点击文件路径片段。
#[derive(Debug, PartialEq, Eq)]
enum ConsoleSegment<'a> {
    Plain(&'a str),
    FilePath {
        text: &'a str,
        path: String,
        line: Option<usize>,
    },
}

/// 绘制单行控制台输出，仅对行内识别出的文件路径片段注册精确宽度的 `ToolOpenFile` 热区。
#[allow(clippy::too_many_arguments)]
fn draw_console_line_with_paths(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    font: Font,
    line: &str,
    row: Rect,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let segments = split_console_path_segments(line);
    if segments
        .iter()
        .all(|seg| matches!(seg, ConsoleSegment::Plain(_)))
    {
        ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
        return;
    }

    let mut cx = row.x;
    for seg in segments {
        match seg {
            ConsoleSegment::Plain(text) => {
                if text.is_empty() {
                    continue;
                }
                let w = frame.measure(font, text);
                ui_text_small(frame, app, cx, row, text, p.text_muted, clip);
                cx += w;
            }
            ConsoleSegment::FilePath { text, path, line } => {
                let idx = app.hits.agent.file_targets.len();
                app.hits.agent.file_targets.push((path, line));
                let open_hit = AgentHit::ToolOpenFile(idx);
                let path_hov = hover == Some(open_hit);
                let w = frame.measure(font, text);
                let ink = if path_hov { p.accent } else { p.text_muted };
                ui_text_small(frame, app, cx, row, text, ink, clip);
                if path_hov {
                    let line_y = (row.y + (row.h + app.fonts.ui_small * 0.72) / 2.0 + 1.5).round();
                    frame.rect_clipped(
                        Rect::new(cx, line_y, w, 1.0),
                        0.0,
                        p.accent.alpha(0.75),
                        clip,
                    );
                }
                let link_r = Rect::new(cx, row.y, w.max(12.0), row.h);
                app.hits.agent.push(link_r.intersect(clip), open_hit);
                cx += w;
            }
        }
    }
}

/// 将单行控制台输出按空白词元拆分为普通文本与可点击文件路径片段（严格排除 URL、CLI 参数与纯数字分数）。
///
/// 参数:
/// - `line`: 单行输出文本
///
/// 返回:
/// - 有序片段列表（拼接所有片段文本后与原行完全一致）
fn split_console_path_segments(line: &str) -> Vec<ConsoleSegment<'_>> {
    let mut out = Vec::new();
    let mut plain_start = 0usize;
    let bytes = line.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let tok_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let tok = &line[tok_start..i];
        if let Some((rel_start, rel_end, path, line_no)) = parse_console_file_path(tok) {
            let abs_start = tok_start + rel_start;
            let abs_end = tok_start + rel_end;
            if abs_start > plain_start {
                out.push(ConsoleSegment::Plain(&line[plain_start..abs_start]));
            }
            out.push(ConsoleSegment::FilePath {
                text: &line[abs_start..abs_end],
                path,
                line: line_no,
            });
            plain_start = abs_end;
        }
    }

    if plain_start < line.len() {
        out.push(ConsoleSegment::Plain(&line[plain_start..]));
    }
    out
}

/// 从单个非空白词元中剥离外围引号与标点并识别合法文件路径及可选 `:行号`。
fn parse_console_file_path(token: &str) -> Option<(usize, usize, String, Option<usize>)> {
    if token.contains("://") {
        return None;
    }
    let mut start = 0usize;
    let mut end = token.len();

    // 1. 剥离包裹词元的前导引号/括号
    while start < end {
        let ch = token[start..end].chars().next()?;
        if matches!(ch, '\'' | '"' | '`' | '(' | '[' | '{' | '<') {
            start += ch.len_utf8();
        } else {
            break;
        }
    }
    // 2. 剥离尾随标点与右括号
    while start < end {
        let ch = token[start..end].chars().next_back()?;
        if matches!(
            ch,
            '\'' | '"' | '`' | ')' | ']' | '}' | '>' | ',' | ';' | ':' | '。' | '，' | '、'
        ) {
            end -= ch.len_utf8();
        } else {
            break;
        }
    }
    if end > start && token[start..end].ends_with('.') {
        let without_dot = &token[start..end - 1];
        if without_dot
            .rsplit(['/', '\\'])
            .next()
            .is_some_and(|seg| seg.contains('.'))
        {
            end -= 1;
        }
    }
    if start >= end {
        return None;
    }

    let core = &token[start..end];
    if core.starts_with('-') || (!core.contains('/') && !core.contains('\\')) {
        return None;
    }

    // 3. 拆分可选 `:line` 或 `:line:col` 尾缀
    let (raw_path, line_no) = split_path_and_line(core);
    if !is_likely_file_path(raw_path) {
        return None;
    }
    static CACHED_HOME: OnceLock<Option<String>> = OnceLock::new();
    let expanded = if let Some(rest) = raw_path.strip_prefix("~/")
        && let Some(home) = CACHED_HOME
            .get_or_init(|| {
                std::env::var("HOME")
                    .ok()
                    .map(|h| h.trim_end_matches('/').to_owned())
                    .filter(|h| !h.is_empty())
            })
            .as_deref()
    {
        format!("{home}/{rest}")
    } else {
        raw_path.to_owned()
    };
    Some((start, end, expanded, line_no))
}

/// 拆分路径尾部的 `:line` 或 `:line:col` 后缀，返回 `(纯路径, 可选 1-based 行号)`。
fn split_path_and_line(core: &str) -> (&str, Option<usize>) {
    let parts: Vec<&str> = core.rsplitn(3, ':').collect();
    if parts.len() == 3
        && parts[0].chars().all(|c| c.is_ascii_digit())
        && parts[1].chars().all(|c| c.is_ascii_digit())
        && !parts[0].is_empty()
        && !parts[1].is_empty()
        && let Ok(line) = parts[1].parse::<usize>()
        && line > 0
    {
        return (parts[2], Some(line));
    }
    if parts.len() >= 2
        && !parts[0].is_empty()
        && parts[0].chars().all(|c| c.is_ascii_digit())
        && let Ok(line) = parts[0].parse::<usize>()
        && line > 0
    {
        let cut = core.len() - parts[0].len() - 1;
        return (&core[..cut], Some(line));
    }
    (core, None)
}

/// 轻量词法校验候选路径是否为真实文件路径（无磁盘 stat 开销，排除比例数与快捷键文案）。
fn is_likely_file_path(path: &str) -> bool {
    if path.len() < 3 || path.ends_with('/') || path.ends_with('\\') {
        return false;
    }
    let last = path.rsplit(['/', '\\']).next().unwrap_or("");
    if last.is_empty() || last == "." || last == ".." {
        return false;
    }
    if !last.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    let has_ext = last
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| {
            !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 12
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
        });
    let abs_multi_seg = (path.starts_with('/') || path.starts_with("~/"))
        && path.matches('/').count() >= 2;
    has_ext || abs_multi_seg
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
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    for (i, img) in images.iter().enumerate() {
        let key = img
            .path
            .clone()
            .unwrap_or_else(|| format!("entry:{entry_id}:img:{i}"));
        let idx = app.hits.agent.image_keys.len();
        app.hits.agent.image_keys.push(key.clone());
        let img_hit = AgentHit::ImagePreview(idx);
        let img_hov = hover == Some(img_hit);
        if let Some(cached) = app.agent.image_cache.get(&key) {
            let frame_r = Rect::new(
                rect.x + 10.0,
                y + 2.0,
                cached.width as f32 + 4.0,
                cached.height as f32 + 4.0,
            );
            let target = frame_r.inset(2.0, 2.0);
            let visible = frame_r.intersect(clip);
            if visible.w > 0.0 && visible.h > 0.0 {
                let border = if img_hov {
                    p.accent.alpha(0.75)
                } else {
                    ui::hairline(p)
                };
                ui::draw_bordered_card(frame, frame_r, RADIUS_ROW + 2.0, border, p.editor_bg, clip);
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
            if img_hov {
                frame.rect_clipped(row, RADIUS_ROW, p.hover, clip);
            }
            ui_text_small(
                frame,
                app,
                row.x + 4.0,
                row,
                "内联图像附件",
                if img_hov { p.accent } else { p.text_muted },
                clip,
            );
            app.hits.agent.push(row.intersect(clip), img_hit);
            y += 24.0;
        }
    }
    y
}
