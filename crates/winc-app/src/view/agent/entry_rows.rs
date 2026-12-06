//! 【Winc Agent】【基础条目行渲染】承接用户气泡、带单行预览的可展开思考条与系统通知/错误条绘制，
//! 保持与时间线聚合层解耦，确保单文件职责单一且可维护。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, ThoughtDisplay};

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_button, truncate_end, ui_text, ui_text_small};

/// 用户气泡单行行高（逻辑像素）。
pub(super) const USER_LINE_H: f32 = 21.0;

/// 计算右对齐用户消息气泡的最大宽度（与 Synara `max-w-[82%]` 一致）。
pub(super) fn user_bubble_max_w(content_w: f32) -> f32 {
    (content_w * 0.82).clamp(120.0, 560.0).min(content_w)
}

/// 绘制右对齐且贴合内容宽度的用户消息气泡。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry`: 用户消息条目
/// - `images`: 附图芯片列表
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(super) fn draw_user_entry(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    images: &[winc_agent::transcript::ImageChip],
    rect: Rect,
    clip: Rect,
) {
    let p = &*app.palette;
    let max_bw = user_bubble_max_w(rect.w);
    let inner_max = (max_bw - 28.0).max(40.0);
    let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, inner_max);

    // 1. 按真实最长行与附图胶囊宽度贴合计算气泡宽度，并右对齐于阅读列右缘
    let mut max_line_w = 0.0_f32;
    for line in &lines {
        let lw = frame.measure(Font::ui(app.fonts.ui), line);
        if lw > max_line_w {
            max_line_w = lw;
        }
    }
    if !images.is_empty() {
        let chips_w: f32 = images
            .iter()
            .map(|img| ui::measure_pill_w(app, frame, &img.label) + 6.0)
            .sum();
        max_line_w = max_line_w.max(chips_w);
    }
    let min_bw = 52.0_f32.min(max_bw);
    let bubble_w = (max_line_w + 28.0).clamp(min_bw, max_bw);
    let bubble = Rect::new(
        (rect.right() - bubble_w).round(),
        rect.y,
        bubble_w,
        rect.h,
    );
    ui::draw_bordered_card(
        frame,
        bubble,
        ui::RADIUS_COMPOSER,
        ui::soft_divider(p),
        ui::user_bubble_surface(p),
        clip,
    );

    // 2. 绘制多行用户正文与可选附图胶囊
    let text_w = (bubble.w - 28.0).max(24.0);
    let mut y = bubble.y + 9.0;
    for line in &lines {
        let row = Rect::new(bubble.x + 14.0, y, text_w, USER_LINE_H);
        ui_text(frame, app, row.x, row, line, p.text, clip);
        y += USER_LINE_H;
    }
    if !images.is_empty() {
        let mut cx = bubble.x + 14.0;
        let cy = y + 11.0;
        for img in images {
            if cx + 48.0 > bubble.right() - 10.0 {
                break;
            }
            let right = ui::draw_pill_badge(
                app,
                frame,
                cx,
                cy,
                &img.label,
                ui::elevated_surface(p),
                Some(ui::hairline(p)),
                p.text_muted,
                clip,
            );
            cx = right + 6.0;
        }
    }
}

/// 绘制带单行正文预览的可展开思考条（折叠态单行 `已思考 0.9s · 单行摘要… ›`，点击展开完整思考正文）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry`: 思考条目
/// - `elapsed`: 思考耗时
/// - `display`: 思考块展示模式
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(super) fn draw_thought_entry(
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
    let is_expanded = app.agent.expanded_thoughts.contains(&entry.id)
        || display == ThoughtDisplay::Expanded;
    let body_trimmed = entry.text.trim();
    let has_body = !body_trimmed.is_empty();
    let is_streaming = elapsed.is_none() && app.agent.busy;
    if is_streaming && !has_body {
        return;
    }

    let label = match elapsed {
        Some(d) if d.as_secs_f32() >= 0.05 => format!("已思考 {:.1}s", d.as_secs_f32()),
        _ => "思考过程".to_owned(),
    };
    let font = Font::ui(app.fonts.ui_small);
    let label_w = frame.measure(font, &label);

    // 1. 折叠态提炼单行思考摘要预览（流式期间取最新非空行，完成后取首条非空行）
    let preview_snippet = if !is_expanded && has_body {
        let chosen = if is_streaming {
            body_trimmed
                .lines()
                .rev()
                .map(str::trim)
                .find(|l| !l.is_empty())
        } else {
            body_trimmed.lines().map(str::trim).find(|l| !l.is_empty())
        };
        chosen.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
    } else {
        None
    };

    let preview_budget = (rect.w - label_w - 36.0).max(0.0);
    let shown_preview = preview_snippet
        .filter(|s| !s.is_empty() && preview_budget >= 36.0)
        .map(|s| {
            let prefixed = format!("· {s}");
            truncate_end(frame, &prefixed, app.fonts.ui_small, preview_budget).into_owned()
        });
    let preview_w = shown_preview
        .as_deref()
        .map_or(0.0, |s| frame.measure(font, s) + 6.0);
    let trigger_w = (label_w + preview_w + 26.0).min(rect.w);
    let head = Rect::new(rect.x, rect.y, trigger_w, 24.0);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;
    let ink = if hovered { p.text_muted } else { p.text_dim };
    ui_text_small(frame, app, head.x + 4.0, head, &label, ink, clip);
    let mut after_x = head.x + 4.0 + label_w;
    if let Some(prev) = shown_preview.as_deref() {
        let px = after_x + 6.0;
        let prev_col = if hovered {
            p.text_muted
        } else {
            p.text_dim.alpha(0.85)
        };
        ui_text_small(frame, app, px, head, prev, prev_col, clip);
        after_x = px + frame.measure(font, prev);
    }
    if has_body {
        icons::chevron(
            frame,
            ((after_x + 9.0).min(head.right() - 8.0), cy + 0.5),
            5.0,
            if is_expanded {
                Direction::Down
            } else {
                Direction::Right
            },
            ink,
            clip,
        );
        app.hits.agent.push(head.intersect(clip), hit);
    }

    if !is_expanded || !has_body {
        return;
    }

    let inner_w = (rect.w - 22.0).max(40.0);
    let lines = wrap_text_lines(frame, body_trimmed, app.fonts.ui_small, inner_w);
    let body_top = head.bottom() + 4.0;
    let body_h = (lines.len().max(1) as f32 * 17.5).max(8.0);
    let guide = Rect::new(rect.x + 6.0, body_top + 2.0, 1.5, (body_h - 4.0).max(4.0));
    frame.rect_clipped(guide, 1.0, ui::soft_divider(p), clip);

    let mut y = body_top;
    for line in &lines {
        let row = Rect::new(rect.x + 16.0, y, inner_w, 17.5);
        ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
        y += 17.5;
    }
}

/// 绘制系统通知与错误提示条（克制 1px 柔色描边圆角卡，错误条目附带静谧一键复制按钮）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry_id`: 通知条目 ID
/// - `text`: 通知正文
/// - `is_error`: 是否为错误样式
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(super) fn draw_notice_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    text: &str,
    is_error: bool,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (border, bg, ink) = if is_error {
        (
            p.error.alpha(0.32),
            ui::tinted_surface(ui::elevated_surface(p), p.error, 0.08),
            p.error,
        )
    } else {
        (ui::hairline(p), ui::soft_surface(p), p.text_muted)
    };
    ui::draw_bordered_card(frame, rect, ui::RADIUS_SURFACE, border, bg, clip);
    let cy = rect.y + 17.0;
    if is_error {
        icons::error(frame, (rect.x + 14.0, cy), p.error, clip);
    } else {
        icons::info(frame, (rect.x + 14.0, cy), p.text_dim, clip);
    }
    let right_pad = if is_error { 68.0 } else { 42.0 };
    let inner_w = (rect.w - right_pad).max(60.0);
    let lines = wrap_text_lines(frame, text, app.fonts.ui_small, inner_w);
    let mut y = rect.y + 8.0;
    for line in &lines {
        let row = Rect::new(rect.x + 28.0, y, inner_w, 18.0);
        ui_text_small(frame, app, row.x, row, line, ink, clip);
        y += 18.0;
    }
    if is_error && !text.trim().is_empty() {
        app.hits
            .agent
            .assistant_texts
            .push((entry_id, Arc::from(text)));
        let copy_hit = AgentHit::NoticeCopy(entry_id);
        let copy_r = Rect::new(rect.right() - 28.0, rect.y + 6.0, 22.0, 22.0);
        let copy_hov = hover == Some(copy_hit);
        draw_button(frame, p, copy_r, clip, copy_hov, false);
        icons::copy(
            frame,
            (copy_r.x + 11.0, copy_r.y + 11.0),
            if copy_hov { p.error } else { p.error.alpha(0.70) },
            clip,
        );
        app.hits.agent.push(copy_r.intersect(clip), copy_hit);
    }
}
