//! 【Winc Agent】【基础条目行渲染】承接用户气泡、带单行预览的可展开思考条与系统通知/错误条绘制，
//! 保持与时间线聚合层解耦，确保单文件职责单一且可维护。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, ThoughtDisplay};

use super::history_edit_card::{draw_history_edit_card, measure_history_edit_height};
use super::icons as agent_icons;
use super::markdown::wrap_text_lines;
use super::ui;
use super::user_rich::draw_rich_user_content;
use super::user_rich_cache::get_or_layout_user_bubble;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{center, draw_button, truncate_end, ui_text_small};

/// 用户气泡单行行高（逻辑像素）。
pub(super) const USER_LINE_H: f32 = 21.0;
/// 用户气泡多图网格单格边长与间距（逻辑像素）。
const USER_MULTI_TILE: f32 = 76.0;
const USER_MULTI_GAP: f32 = 6.0;

/// 生成用户消息气泡中第 `idx` 张图片在 `app.agent.image_cache` 中的稳定缓存键。
pub(super) fn user_image_cache_key(
    entry_id: u64,
    idx: usize,
    img: &winc_agent::transcript::ImageChip,
) -> String {
    img.path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|p| format!("user:{entry_id}:{idx}:{p}"))
        .unwrap_or_else(|| format!("user:{entry_id}:img:{idx}"))
}

/// 计算右对齐用户消息气泡的最大宽度（与 Synara `max-w-[82%]` 一致）。
pub(super) fn user_bubble_max_w(content_w: f32) -> f32 {
    (content_w * 0.82).clamp(120.0, 560.0).min(content_w)
}

/// 计算用户气泡附图区所需的 `(宽度, 高度)`（测量与绘制共用，确保像素严丝合缝）。
fn measure_user_gallery(
    app: &App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    images: &[winc_agent::transcript::ImageChip],
    inner_max: f32,
) -> (f32, f32) {
    if images.is_empty() {
        return (0.0, 0.0);
    }
    if images.len() == 1 {
        let key = user_image_cache_key(entry_id, 0, &images[0]);
        if let Some(cached) = app.agent.image_cache.get(&key) {
            let cw = (cached.width as f32 + 6.0).clamp(52.0, inner_max.min(194.0));
            let ch = (cached.height as f32 + 6.0).clamp(44.0, 138.0);
            return (cw, ch);
        }
        let pw = ui::measure_pill_w(app, frame, &images[0].label).min(inner_max);
        return (pw, 24.0);
    }
    let per_row = ((inner_max + USER_MULTI_GAP) / (USER_MULTI_TILE + USER_MULTI_GAP))
        .floor()
        .max(1.0) as usize;
    let cols = images.len().min(per_row);
    let rows = images.len().div_ceil(per_row);
    let w = cols as f32 * USER_MULTI_TILE + (cols.saturating_sub(1)) as f32 * USER_MULTI_GAP;
    let h = rows as f32 * USER_MULTI_TILE + (rows.saturating_sub(1)) as f32 * USER_MULTI_GAP;
    (w.min(inner_max), h)
}

/// 估算用户消息气泡总高度（含多行文本与真实附图网格/单图预览）。
pub(super) fn measure_user_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    images: &[winc_agent::transcript::ImageChip],
    content_w: f32,
) -> f32 {
    if app
        .agent
        .history_edit
        .as_ref()
        .is_some_and(|st| st.entry_id == entry.id)
    {
        return measure_history_edit_height(app, frame, content_w);
    }
    let max_bw = user_bubble_max_w(content_w);
    let inner_w = (max_bw - 28.0).max(40.0);
    let expanded = app.agent.fold_state.is_user_bubble_expanded(entry.id);
    let rich = get_or_layout_user_bubble(
        app,
        frame,
        entry.id,
        &entry.text,
        images.len(),
        inner_w,
        expanded,
    );
    let text_h = if rich.has_content {
        rich.total_h
    } else if images.is_empty() {
        USER_LINE_H
    } else {
        0.0
    };
    let (_, gallery_h) = measure_user_gallery(app, frame, entry.id, images, inner_w);
    let gap_h = if rich.has_content && gallery_h > 0.0 {
        8.0
    } else {
        0.0
    };
    18.0 + text_h + gap_h + gallery_h
}

/// 绘制右对齐且贴合内容宽度的用户消息气泡（含真实圆角图片缩略图与点击看原图热区）。
///
/// 参数:
/// - `app`: 应用状态（用于读取图片解码缓存并写入点击热区）
/// - `frame`: 当前渲染帧
/// - `entry`: 用户消息条目
/// - `images`: 附图芯片列表
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(super) fn draw_user_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    images: &[winc_agent::transcript::ImageChip],
    rect: Rect,
    clip: Rect,
) {
    if app
        .agent
        .history_edit
        .as_ref()
        .is_some_and(|st| st.entry_id == entry.id)
    {
        draw_history_edit_card(app, frame, rect, clip);
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let max_bw = user_bubble_max_w(rect.w);
    let inner_max = (max_bw - 28.0).max(40.0);
    let expanded = app.agent.fold_state.is_user_bubble_expanded(entry.id);
    let rich = get_or_layout_user_bubble(
        app,
        frame,
        entry.id,
        &entry.text,
        images.len(),
        inner_max,
        expanded,
    );

    // 1. 按真实富文本行宽、附件胶囊宽与附图网格宽度贴合计算气泡宽度，并右对齐于阅读列右缘
    let (gallery_w, gallery_h) = measure_user_gallery(app, frame, entry.id, images, inner_max);
    let max_line_w = rich.max_w.max(gallery_w);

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

    // 1.4 始终登记用户气泡热区（供右键菜单复制/重用/分叉编辑；空闲内置内核额外点亮编辑铅笔入口）
    app.hits
        .agent
        .push(bubble.intersect(clip), AgentHit::UserBubble(entry.id));

    // 1.5 内置内核空闲态支持编辑历史用户消息：在气泡左侧绘制克制的编辑铅笔入口
    if app.can_edit_agent_history() {
        let edit_r = Rect::new(
            (bubble.x - 30.0).max(rect.x),
            (bubble.bottom() - 31.0).max(bubble.y + (bubble.h - 24.0) / 2.0),
            24.0,
            24.0,
        );
        let edit_hit = AgentHit::UserEdit(entry.id);
        let edit_hov = hover == Some(edit_hit);
        let group_hov = edit_hov || hover == Some(AgentHit::UserBubble(entry.id));
        if edit_hov {
            frame.rect_clipped(edit_r, 12.0, p.hover, clip);
        } else if group_hov {
            frame.rect_clipped(edit_r, 12.0, ui::soft_surface(p), clip);
        }
        let icon_col = if edit_hov {
            p.text
        } else if group_hov {
            p.text_muted
        } else {
            p.text_dim.alpha(0.48)
        };
        agent_icons::pencil_edit(frame, center(edit_r), icon_col, edit_r.intersect(clip));
        app.hits.agent.push(edit_r.intersect(clip), edit_hit);
    }

    // 2. 绘制富文本用户正文与引用胶囊（@file / #skill / 选区 / 诊断）及长消息折叠底栏
    let text_w = (bubble.w - 28.0).max(24.0);
    let mut y = bubble.y + 9.0;
    if rich.has_content {
        y = draw_rich_user_content(app, frame, entry.id, &rich, bubble.x + 14.0, y, text_w, clip);
    }

    if images.is_empty() || gallery_h <= 0.0 {
        return;
    }
    if rich.has_content {
        y += 8.0;
    }

    // 3. 在用户气泡内渲染真实解码图片缩略图（单图自适应等比卡片，多图整齐方格；未解码时回退胶囊，均支持点击看原图）
    let scale = frame.scale().max(1.0);
    if images.len() == 1 {
        let key = user_image_cache_key(entry.id, 0, &images[0]);
        let hit = AgentHit::UserImageOpen(entry.id, 0);
        let hov = hover == Some(hit);
        if let Some(cached) = app.agent.image_cache.get(&key) {
            let cw = (cached.width as f32 + 6.0).clamp(52.0, text_w.min(194.0));
            let ch = (cached.height as f32 + 6.0).clamp(44.0, 138.0);
            let tile = Rect::new(bubble.x + 14.0, y, cw, ch);
            ui::draw_bordered_card(
                frame,
                tile,
                8.0,
                if hov { p.accent.alpha(0.75) } else { ui::hairline(p) },
                ui::elevated_surface(p),
                clip,
            );
            let inner = tile.inset(3.0, 3.0);
            let draw_w = cached.pixels.width as f32 / scale;
            let draw_h = cached.pixels.height as f32 / scale;
            let ox = inner.x + (inner.w - draw_w) / 2.0;
            let oy = inner.y + (inner.h - draw_h) / 2.0;
            frame.pixels(
                (ox, oy),
                cached.pixels.width,
                cached.pixels.height,
                &cached.pixels.rgba,
                inner.intersect(clip),
            );
            app.hits.agent.push(tile.intersect(clip), hit);
        } else {
            let cy = y + 12.0;
            let right = ui::draw_pill_badge(
                app,
                frame,
                bubble.x + 14.0,
                cy,
                &images[0].label,
                ui::elevated_surface(p),
                Some(if hov { p.accent } else { ui::hairline(p) }),
                if hov { p.text } else { p.text_muted },
                clip,
            );
            let pill_r = Rect::new(bubble.x + 14.0, y + 2.0, (right - (bubble.x + 14.0)).max(24.0), 20.0);
            app.hits.agent.push(pill_r.intersect(clip), hit);
        }
        return;
    }

    let per_row = ((text_w + USER_MULTI_GAP) / (USER_MULTI_TILE + USER_MULTI_GAP))
        .floor()
        .max(1.0) as usize;
    for (idx, img) in images.iter().enumerate() {
        let col = idx % per_row;
        let row_i = idx / per_row;
        let tx = bubble.x + 14.0 + col as f32 * (USER_MULTI_TILE + USER_MULTI_GAP);
        let ty = y + row_i as f32 * (USER_MULTI_TILE + USER_MULTI_GAP);
        let tile = Rect::new(tx, ty, USER_MULTI_TILE, USER_MULTI_TILE);
        let hit = AgentHit::UserImageOpen(entry.id, idx);
        let hov = hover == Some(hit);
        ui::draw_bordered_card(
            frame,
            tile,
            8.0,
            if hov { p.accent.alpha(0.75) } else { ui::hairline(p) },
            ui::elevated_surface(p),
            clip,
        );
        let key = user_image_cache_key(entry.id, idx, img);
        if let Some(cached) = app.agent.image_cache.get(&key) {
            let inner = tile.inset(3.0, 3.0);
            let draw_w = cached.pixels.width as f32 / scale;
            let draw_h = cached.pixels.height as f32 / scale;
            let ox = inner.x + (inner.w - draw_w) / 2.0;
            let oy = inner.y + (inner.h - draw_h) / 2.0;
            frame.pixels(
                (ox, oy),
                cached.pixels.width,
                cached.pixels.height,
                &cached.pixels.rgba,
                inner.intersect(clip),
            );
        } else {
            let lbl = truncate_end(frame, &img.label, app.fonts.ui_small, tile.w - 8.0);
            ui_text_small(frame, app, tile.x + 4.0, tile, &lbl, p.text_dim, tile.intersect(clip));
        }
        app.hits.agent.push(tile.intersect(clip), hit);
    }
}

/// 思考块顶部触发行高度、正文单行高度与底部收起按钮尺寸常数（测量与绘制严格共用）。
const THOUGHT_HEAD_H: f32 = 24.0;
const THOUGHT_LINE_H: f32 = 17.5;
/// 展开态折行数达到该阈值时在正文下方附带独立「收起思考 ⌃」快捷按钮，避免超长思考需回滚顶部。
const THOUGHT_BOTTOM_COLLAPSE_MIN_LINES: usize = 8;
const THOUGHT_BOTTOM_BAR_GAP: f32 = 6.0;
const THOUGHT_BOTTOM_BAR_H: f32 = 22.0;

/// 测量单条思考过程条目占用的逻辑高度（与 [`draw_thought_entry`] 共用折行与底部收起按钮高度）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry`: 思考条目
/// - `elapsed`: 思考耗时
/// - `display`: 思考块展示模式
/// - `content_w`: 阅读列宽度
///
/// 返回:
/// - 思考条目所需逻辑像素高度
pub(super) fn measure_thought_entry(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    elapsed: Option<std::time::Duration>,
    display: ThoughtDisplay,
    content_w: f32,
) -> f32 {
    let body_trimmed = entry.text.trim();
    let is_streaming =
        elapsed.is_none() && (app.agent.busy || app.agent.async_turn_last_event.is_some());
    if is_streaming && body_trimmed.is_empty() {
        return 0.0;
    }
    let expanded =
        app.agent.expanded_thoughts.contains(&entry.id) || display == ThoughtDisplay::Expanded;
    if !expanded || body_trimmed.is_empty() {
        return THOUGHT_HEAD_H;
    }
    let inner_w = (content_w - 22.0).max(40.0);
    let lines = wrap_text_lines(frame, body_trimmed, app.fonts.ui_small, inner_w);
    let body_h = (lines.len().max(1) as f32 * THOUGHT_LINE_H).max(8.0);
    if lines.len() >= THOUGHT_BOTTOM_COLLAPSE_MIN_LINES {
        THOUGHT_HEAD_H + 4.0 + body_h + THOUGHT_BOTTOM_BAR_GAP + THOUGHT_BOTTOM_BAR_H + 4.0
    } else {
        THOUGHT_HEAD_H + 4.0 + body_h + 6.0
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
    let is_streaming =
        elapsed.is_none() && (app.agent.busy || app.agent.async_turn_last_event.is_some());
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

    if has_body {
        app.hits.agent.thought_rects.push((rect.intersect(clip), entry.id));
    }
    let inner_w = (rect.w - 22.0).max(40.0);
    let lines = wrap_text_lines(frame, body_trimmed, app.fonts.ui_small, inner_w);
    let body_top = head.bottom() + 4.0;
    let body_h = (lines.len().max(1) as f32 * THOUGHT_LINE_H).max(8.0);
    let guide = Rect::new(rect.x + 6.0, body_top + 2.0, 1.5, (body_h - 4.0).max(4.0));
    frame.rect_clipped(guide, 1.0, ui::soft_divider(p), clip);

    let mut y = body_top;
    for line in lines.iter() {
        let row = Rect::new(rect.x + 16.0, y, inner_w, THOUGHT_LINE_H);
        if row.bottom() >= clip.y && row.y <= clip.bottom() {
            ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
        }
        y += THOUGHT_LINE_H;
    }

    // 2. 展开后行数较长时在底部补充紧凑「收起思考 ⌃」按钮，无需回滚至顶部折叠头即可收起
    if lines.len() >= THOUGHT_BOTTOM_COLLAPSE_MIN_LINES {
        let collapse_hit = AgentHit::ThoughtCollapse(entry.id);
        let collapse_hov = hover == Some(collapse_hit);
        let collapse_label = "收起思考";
        let lbl_w = frame.measure(font, collapse_label);
        let btn_w = (lbl_w + 26.0).min((rect.w - 12.0).max(48.0));
        let btn_r = Rect::new(
            (rect.x + 12.0).round(),
            (y + THOUGHT_BOTTOM_BAR_GAP).round(),
            btn_w,
            THOUGHT_BOTTOM_BAR_H,
        );
        let btn_bg = if collapse_hov {
            ui::hover_over(ui::soft_surface(p), p)
        } else {
            ui::soft_surface(p)
        };
        ui::draw_bordered_card(frame, btn_r, RADIUS_ROW, ui::hairline(p), btn_bg, clip);
        let btn_ink = if collapse_hov { p.text } else { p.text_muted };
        ui_text_small(
            frame,
            app,
            btn_r.x + 8.0,
            btn_r,
            collapse_label,
            btn_ink,
            btn_r.intersect(clip),
        );
        icons::chevron(
            frame,
            (btn_r.right() - 9.0, btn_r.y + btn_r.h / 2.0 + 0.5),
            4.6,
            Direction::Up,
            btn_ink,
            btn_r.intersect(clip),
        );
        app.hits.agent.push(btn_r.intersect(clip), collapse_hit);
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
    app.hits
        .agent
        .notice_rects
        .push((rect.intersect(clip), entry_id, is_error));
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
    for line in lines.iter() {
        let row = Rect::new(rect.x + 28.0, y, inner_w, 18.0);
        if row.bottom() >= clip.y && row.y <= clip.bottom() {
            ui_text_small(frame, app, row.x, row, line, ink, clip);
        }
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
