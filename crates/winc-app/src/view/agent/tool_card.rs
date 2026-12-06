//! 【Winc Agent】【公共工具渲染辅助】提供工具卡片共用的工作区路径精简、控制台输出块与
//! 等比缩放 PNG 图像预览测量与绘制。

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
    let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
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
    let lines = wrap_text_lines(frame, output.trim(), app.fonts.ui_small, inner_w);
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
    let mut cy_line = console.y + 6.0;
    for line in lines.iter().take(shown) {
        let row = Rect::new(console.x + 8.0, cy_line, inner_w, 16.0);
        ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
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
