//! 【Winc Agent】【居中阅读时间线】参考 Synara 居中单列美学：
//! - 宽屏下时间线与下方悬浮输入台共用同一居中列宽，窄停靠自动平铺适配；
//! - 去盒化留白空态欢迎页、底部居中 28px 圆形向下回底按钮、与输入台同宽的柔和排队条与极细滚动条。

use cpui_render::{Font, Frame, Rect};

use super::activity::{ACTIVITY_ROW_H, draw_activity_row, resolve_live_activity};
use super::icons as agent_icons;
use super::overview_rail::{
    RAIL_CLEARANCE_PAD, draw_overview_rail, should_reserve_rail_clearance,
};
use super::rows::{
    RenderUnit, agent_markdown_roots_hash, draw_unit, group_entries, measure_unit_height,
    prepare_unit_assets,
};
use super::sticky_fold::{collect_sticky_fold_spans, draw_sticky_fold_header};
use super::sticky_prompt::{
    STICKY_BAR_H, STICKY_TOP_GAP, UserBubbleSpan, draw_sticky_prompt_bar,
    resolve_sticky_prompt_for_viewport,
};
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use winc_layout::scrollbar_thumb;
use winc_theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::{center, draw_button, truncate_end, ui_text, ui_text_small};

/// 底部「快捷开始」无边框静谧动作列表。
const STARTER_CARDS: [(&str, &str); 3] = [
    (
        "梳理当前项目核心架构与模块职责",
        "请梳理当前工作区的核心架构、目录职责与主流程入口。",
    ),
    (
        "审查工作区未提交的 Git 改动",
        "请检查当前工作区未提交的 Git 改动，总结变更并指出潜在风险。",
    ),
    (
        "运行测试定位失败原因并修复",
        "请运行项目测试，定位报错原因并给出最小修复方案。",
    ),
];

/// 统一计算时间线、顶部吸顶提问条与悬浮状态 HUD 共享的居中阅读列水平区间 `(col_x, content_w)`。
///
/// 参数:
/// - `app`: 应用状态（用于判断是否需要为左侧多轮跳转轨道预留避让留白）
/// - `rect`: 时间线可视区域
///
/// 返回:
/// - `(列左边界, 列宽)`
pub(super) fn column_span_for_timeline(app: &App, rect: Rect) -> (f32, f32) {
    let usable = Rect::new(rect.x, rect.y, (rect.w - 6.0).max(80.0), rect.h);
    let min_pad = if should_reserve_rail_clearance(&app.agent.transcript.entries, rect) {
        RAIL_CLEARANCE_PAD
    } else {
        14.0
    };
    ui::column_span(app, usable, min_pad)
}

/// 在给定矩形 `rect` 中绘制居中阅读列时间线（或极简空态工作区）与圆形回到底部按钮。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 时间线可视区域
/// - `can_edit`: 当前会话能否编辑历史消息，子会话禁止操作父会话的分支
pub(super) fn draw_timeline(app: &mut App, frame: &mut Frame<'_>, rect: Rect, can_edit: bool) {
    if rect.w <= 20.0 || rect.h <= 20.0 {
        return;
    }
    app.hits.agent.timeline_rect = rect;

    if app.agent.transcript.entries.is_empty()
        && !app.agent.connecting
        && app.agent.transcript.compaction_preview().is_none()
    {
        app.agent.timeline_max_scroll = 0.0;
        app.agent.timeline_scroll = 0.0;
        draw_empty_welcome(app, frame, rect);
        return;
    }

    // 1. 预留极细滚动条宽度后计算与输入台完全对齐的居中阅读列（多轮宽屏时兼顾左侧跳转轨道避让）
    let (col_x, content_w) = column_span_for_timeline(app, rect);
    let top_pad = if super::pinned::has_floating_hud(app) {
        46.0_f32
    } else {
        16.0_f32
    };
    // 零拷贝移出条目列表完成单帧分组/测量/绘制后再原样归还，彻底消除每帧全量深拷贝 `Transcript.entries`
    let entry_snapshot = std::mem::take(&mut app.agent.transcript.entries);

    // 2. 预热 Markdown 排版与 PNG 解码纹理，再逐项测量高度并记录每轮用户气泡的精确纵向锚点
    let units = group_entries(&entry_snapshot, &app.agent.transcript, &app.agent.fold_state);
    let roots_hash = agent_markdown_roots_hash(app);
    for unit in &units {
        prepare_unit_assets(app, frame, unit, content_w, roots_hash);
    }
    let mut heights = Vec::with_capacity(units.len());
    let mut unit_tops = Vec::with_capacity(units.len());
    let mut user_anchors = Vec::new();
    let mut user_spans = Vec::new();
    let mut content_y = top_pad;
    for u in &units {
        let h = measure_unit_height(app, frame, u, content_w);
        unit_tops.push(content_y);
        heights.push(h);
        if h > 0.5 {
            if let RenderUnit::Single(entry) = u
                && matches!(entry.kind, winc_agent::transcript::EntryKind::User { .. })
            {
                user_anchors.push((entry.id, content_y));
                user_spans.push(UserBubbleSpan {
                    entry_id: entry.id,
                    content_top: content_y,
                    content_bottom: content_y + h,
                });
                // 1. 【Winc Agent】【用户操作】预留悬停操作栏，鼠标移入时不改变后续消息的位置
                content_y += super::user_actions::ROW_HEIGHT + 4.0;
            } else {
                content_y += 14.0;
            }
            content_y += h;
        }
    }
    let fold_spans =
        collect_sticky_fold_spans(app, frame, &units, &unit_tops, &heights, content_w);
    let mut total_h = content_y + 4.0;
    // 【上下文压缩】【进度占位】压缩预览取代普通工作状态行，按同一组折行结果测量和绘制
    let preview = super::compaction::LivePreview::layout(app, frame, content_w, rect.h);
    let live_activity = if let Some(ref live) = preview {
        total_h += live.height() + 8.0;
        None
    } else {
        resolve_live_activity(app, &entry_snapshot)
    };
    if live_activity.is_some() {
        total_h += ACTIVITY_ROW_H + 8.0;
    }

    let max_scroll = (total_h - rect.h).max(0.0);
    app.agent.timeline_max_scroll = max_scroll;
    // 【上下文压缩】【阅读位置】展开时保留标题位置，收起后仅在视口回到底部时恢复跟随
    if std::mem::take(&mut app.agent.fold_state.compaction_toggled) {
        app.agent.auto_follow = app.agent.timeline_scroll >= max_scroll - 2.0;
    }
    if app.agent.auto_follow {
        app.agent.timeline_scroll = max_scroll;
    } else {
        app.agent.timeline_scroll = app.agent.timeline_scroll.clamp(0.0, max_scroll);
    }
    let scroll = app.agent.timeline_scroll;

    frame.within(rect, |frame| {
        let origin = rect.y - scroll;
        for ((unit, h), top) in units.iter().zip(heights).zip(&unit_tops) {
            if h <= 0.5 {
                continue;
            }
            let card = Rect::new(col_x, origin + top, content_w, h);
            if card.bottom() >= rect.y - 24.0 && card.y <= rect.bottom() + 24.0 {
                draw_unit(app, frame, unit, card, rect, can_edit);
            }
        }
        if let Some(ref live) = preview {
            let row = Rect::new(col_x, origin + content_y, content_w, live.height());
            live.draw(app, frame, row, rect);
        } else if let Some(ref activity) = live_activity {
            let row = Rect::new(col_x, origin + content_y, content_w, ACTIVITY_ROW_H);
            draw_activity_row(app, frame, activity, row, rect);
        }
    });

    // 3. 向上回翻历史时，于底部居中浮现 Synara 风格 28×28 圆形「↓」回底按钮
    if !app.agent.auto_follow && max_scroll > 12.0 {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        let hover = match app.pointer.hover {
            Hover::Agent(h) => Some(h),
            _ => None,
        };
        let size = 28.0;
        let circle = Rect::new(
            (col_x + (content_w - size) / 2.0).round(),
            rect.bottom() - size - 10.0,
            size,
            size,
        );
        let hovered = hover == Some(AgentHit::HeaderAutoFollow);
        let bg = if hovered {
            ui::hover_over(ui::elevated_surface(p), p)
        } else {
            ui::elevated_surface(p)
        };
        ui::draw_elevated_card(
            frame,
            circle,
            size / 2.0,
            ui::hairline(p),
            bg,
            p.shadow,
            rect,
        );
        agent_icons::arrow_down(
            frame,
            center(circle),
            if hovered { p.text } else { p.text_muted },
            circle,
        );
        app.hits.agent.push(circle, AgentHit::HeaderAutoFollow);
    }

    // 4. 顶部吸顶层级：先评估近期提问条，再绘制其下方超长展开块吸顶折叠栏（推离时自然滑入提问条后方），最后覆盖绘制提问条
    let sticky_prompt = resolve_sticky_prompt_for_viewport(
        rect,
        content_w,
        &entry_snapshot,
        &user_spans,
        scroll,
        max_scroll,
    );
    let prompt_slot_h = if sticky_prompt.is_some() {
        STICKY_TOP_GAP + STICKY_BAR_H
    } else {
        0.0
    };
    let fold_occupied = draw_sticky_fold_header(
        app,
        frame,
        rect,
        col_x,
        content_w,
        &units,
        &fold_spans,
        scroll,
        max_scroll,
        prompt_slot_h,
    );
    let prompt_occupied = if let Some(sticky) = sticky_prompt {
        draw_sticky_prompt_bar(
            app,
            frame,
            rect,
            col_x,
            content_w,
            sticky,
            fold_occupied > prompt_slot_h + 2.0,
        )
    } else {
        0.0
    };
    let sticky_h = fold_occupied.max(prompt_occupied);
    app.hits.agent.sticky_prompt_height = sticky_h;

    // 5. 极细原生圆角滚动条（仅在窄屏吸顶条贴近滚动条时下移避让，宽屏下吸顶条收拢至正文列宽不遮挡滚动条）
    if max_scroll > 1.0 && rect.h > sticky_h + 32.0 {
        let track_x = rect.right() - SCROLLBAR_THUMB - 3.0;
        let sticky_near_track = sticky_h > 0.0 && (col_x + content_w) >= track_x - 6.0;
        let track_top = if sticky_near_track {
            rect.y + sticky_h + 6.0
        } else {
            rect.y + 6.0
        };
        let track = Rect::new(
            track_x,
            track_top,
            SCROLLBAR_THUMB,
            (rect.bottom() - 6.0 - track_top).max(0.0),
        );
        draw_scrollbar(app, frame, track, scroll, total_h, rect);
    } else {
        app.hits.agent.scrollbar_track = Rect::default();
        app.hits.agent.scrollbar_thumb = Rect::default();
    }

    // 6. 左侧用户消息快速跳转刻度轨道与悬停摘要卡片
    draw_overview_rail(
        app,
        frame,
        rect,
        &entry_snapshot,
        &user_anchors,
        scroll,
        max_scroll,
    );
    app.agent.transcript.entries = entry_snapshot;
}

/// 【Winc Agent】【主区滚动条】在 frame 的 track 上按 scroll 和内容高度 total 绘制滑块，裁剪到 clip 并登记 app 命中区，无返回值。
pub(super) fn draw_scrollbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    track: Rect,
    scroll: f32,
    total: f32,
    clip: Rect,
) {
    app.hits.agent.scrollbar_track = track;
    if let Some(thumb) = scrollbar_thumb(track, scroll, total) {
        let p = &*app.palette;
        let active = app.agent_timeline_dragging();
        let color = if active {
            p.scrollbar_active
        } else {
            p.scrollbar
        };
        frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, color, clip);
        app.hits.agent.scrollbar_thumb = thumb;
    } else {
        app.hits.agent.scrollbar_thumb = Rect::default();
    }
}

/// 绘制居中静谧空态欢迎页（无冗余卡片套框，左对齐排版贴合居中阅读列）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 时间线可视区域
fn draw_empty_welcome(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if super::bot_overview::welcome(app, frame, rect) { return; }
    if app.agent_workspace_mode() {
        super::workspace::draw_welcome(app, frame, rect);
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let (_, col_w) = ui::column_span(app, rect, 18.0);
    let content_w = col_w.clamp(160.0, 480.0);
    let left_x = (rect.x + (rect.w - content_w) / 2.0).round();

    let model_lbl = app.current_agent_model_label();
    let needs_connect = model_lbl.trim().is_empty() || model_lbl == "未选择模型";

    // 内容轻居中于中下黄金区间，视线自然衔接下方悬浮输入台
    let block_h =
        60.0 + if needs_connect { 44.0 } else { 0.0 } + (STARTER_CARDS.len() as f32) * 36.0;
    let mut y = (rect.y + ((rect.h - block_h) * 0.56).max(24.0)).round();

    // 1. 工作区主标题（克制字号、清晰层次）
    let workspace_name = app
        .editor
        .root()
        .and_then(|root| root.file_name())
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty());
    let heading = match workspace_name {
        Some(name) => format!("开始处理 {name}"),
        None => "今天想做点什么？".to_owned(),
    };
    let head_font = Font::ui(app.fonts.ui + 4.0);
    let head_txt = truncate_end(frame, &heading, head_font.size, content_w);
    let head_r = Rect::new(left_x, y, content_w, 28.0);
    let base_y = head_r.y + (head_r.h + head_font.size * 0.72) / 2.0;
    frame.text(head_font, (left_x, base_y), &head_txt, p.text, rect);
    y += 30.0;

    let sub_raw = "输入需求、/ 命令、# 技能或 @ 引用工作区文件";
    let sub_txt = truncate_end(frame, sub_raw, app.fonts.ui_small, content_w);
    ui_text_small(
        frame,
        app,
        left_x,
        Rect::new(left_x, y, content_w, 18.0),
        &sub_txt,
        p.text_dim,
        rect,
    );
    y += 30.0;

    // 2. 尚未接入模型时展示一条克制浮起卡片引导
    if needs_connect {
        let conn_r = Rect::new(left_x, y, content_w, 36.0);
        let hovered = hover == Some(AgentHit::EmptyConnectCta);
        let bg = if hovered {
            ui::hover_over(ui::elevated_surface(p), p)
        } else {
            ui::elevated_surface(p)
        };
        ui::draw_bordered_card(frame, conn_r, ui::RADIUS_SURFACE - 2.0, ui::hairline(p), bg, rect);
        agent_icons::plug_connect(frame, (conn_r.x + 15.0, conn_r.y + 18.0), p.accent, conn_r);
        let lbl = truncate_end(
            frame,
            "接入模型供应商 (/connect)",
            app.fonts.ui,
            (conn_r.w - 46.0).max(40.0),
        );
        ui_text(frame, app, conn_r.x + 29.0, conn_r, &lbl, p.text, conn_r);
        icons::chevron(
            frame,
            (conn_r.right() - 12.0, conn_r.y + 18.0),
            6.0,
            Direction::Right,
            if hovered { p.text } else { p.text_dim },
            conn_r,
        );
        app.hits.agent.push(conn_r, AgentHit::EmptyConnectCta);
        y = conn_r.bottom() + 12.0;
    }

    // 3. 无边框静谧快捷建议行（常态融入画布，悬停浮现圆角行底与右箭头）
    for (idx, (title, prompt)) in STARTER_CARDS.iter().enumerate() {
        if y + 34.0 > rect.bottom() - 8.0 {
            break;
        }
        let row = Rect::new(left_x - 8.0, y, content_w + 16.0, 34.0);
        let hit = AgentHit::EmptyStarter(idx);
        let hovered = hover == Some(hit);
        if hovered {
            frame.rect_clipped(row, RADIUS_ROW + 2.0, p.hover, rect);
        }
        let ic_pos = (row.x + 16.0, row.y + 17.0);
        let ic_col = if hovered { p.text } else { p.text_dim };
        match idx {
            0 => icons::tree_view(frame, ic_pos, ic_col, row),
            1 => icons::git(frame, ic_pos, 0.9, ic_col, row),
            _ => icons::terminal(frame, ic_pos, ic_col, row),
        }
        let max_t = (row.w - 46.0).max(40.0);
        let t_str = truncate_end(frame, title, app.fonts.ui, max_t);
        let t_col = if hovered { p.text } else { p.text_muted };
        ui_text(frame, app, row.x + 30.0, row, &t_str, t_col, row);
        if hovered {
            icons::chevron(
                frame,
                (row.right() - 12.0, row.y + 17.0),
                6.0,
                Direction::Right,
                p.text_dim,
                row,
            );
        }
        let _ = prompt;
        app.hits.agent.push(row, hit);
        y += 36.0;
    }
}

/// 计算底部排队提示区高度（逻辑像素）。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - 排队条区域高度
pub(super) fn measure_queue_height(app: &App) -> f32 {
    if app.agent.prompt_queue.is_empty() {
        return 0.0;
    }
    let visible = app.agent.prompt_queue.len().min(3) as f32;
    visible * 29.0 + 6.0
}

/// 在输入台正上方绘制与输入台同宽居中的柔和排队提示条（支持一键插话或移除）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 排队条可用区域
pub(super) fn draw_queue_strip(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if app.agent.prompt_queue.is_empty() || rect.h <= 4.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (col_x, col_w) = ui::column_span(app, rect, 14.0);

    let mut y = rect.y + 2.0;
    for idx in 0..app.agent.prompt_queue.len().min(3) {
        let preview = app.agent.prompt_queue[idx].display_text.clone();
        let row = Rect::new(col_x, y, col_w, 26.0);
        ui::draw_bordered_card(
            frame,
            row,
            RADIUS_ROW + 3.0,
            ui::hairline(p),
            ui::elevated_surface(p),
            rect,
        );
        app.hits.agent.queued_rects.push((row.intersect(rect), idx));
        let rcy = row.y + row.h / 2.0;

        let tag = format!("排队 {}", idx + 1);
        let tag_end = ui::draw_pill_badge(
            app,
            frame,
            row.x + 6.0,
            rcy,
            &tag,
            p.group_bg,
            None,
            p.text_dim,
            row,
        );

        let del_r = Rect::new(row.right() - 23.0, row.y + 3.5, 19.0, 19.0);
        draw_button(
            frame,
            p,
            del_r,
            row,
            hover == Some(AgentHit::QueuedRemove(idx)),
            false,
        );
        icons::close(frame, center(del_r), 5.8, p.text_dim, row);
        app.hits.agent.push(del_r, AgentHit::QueuedRemove(idx));

        let steer_r = Rect::new(del_r.x - 42.0, row.y + 3.5, 38.0, 19.0);
        let steer_hov = hover == Some(AgentHit::QueuedSteer(idx));
        if steer_hov {
            frame.rect_clipped(steer_r, 5.0, p.hover, row);
        }
        ui_text_small(frame, app, steer_r.x + 7.0, steer_r, "插话", p.accent, row);
        app.hits.agent.push(steer_r, AgentHit::QueuedSteer(idx));

        let msg_x = tag_end + 8.0;
        let max_w = (steer_r.x - msg_x - 8.0).max(16.0);
        let first_line = preview.lines().next().unwrap_or("").trim();
        draw_queue_preview_rich(app, frame, row, msg_x, max_w, rcy, first_line);
        y += 29.0;
    }
}

/// 在排队待发条单行区域内绘制含 `@file`、`#skill`、`[LSP 诊断]` 与 `[图片 #N]` 胶囊高亮的紧凑预览。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `row`: 排队条外框矩形
/// - `start_x`: 预览起点横坐标
/// - `max_w`: 最大可用宽度
/// - `rcy`: 垂直居中纵坐标
/// - `line`: 单行待发预览文本
fn draw_queue_preview_rich(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    start_x: f32,
    max_w: f32,
    rcy: f32,
    line: &str,
) {
    use super::user_rich::skill_tint_color;
    use super::user_rich_parse::{InlineToken, tokenize_user_line};

    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small);
    let tokens = tokenize_user_line(line, 16);
    let has_rich = tokens
        .iter()
        .any(|tok| !matches!(tok, InlineToken::Text(_)));
    if !has_rich {
        let text = truncate_end(frame, line, app.fonts.ui_small, max_w);
        ui_text_small(frame, app, start_x, row, &text, p.text_muted, row);
        return;
    }

    let limit_x = start_x + max_w;
    let clip = Rect::new(start_x, row.y, max_w, row.h);
    let mut x = start_x;
    for tok in tokens {
        let rem = limit_x - x;
        if rem < 10.0 {
            break;
        }
        match tok {
            InlineToken::Text(txt) => {
                let shown = truncate_end(frame, &txt, app.fonts.ui_small, rem);
                let w = frame.measure(font, &shown);
                ui_text_small(frame, app, x, row, &shown, p.text_muted, clip);
                x += w;
                if shown != txt {
                    break;
                }
            }
            InlineToken::File {
                display_name,
                line_suffix,
                ..
            } => {
                let raw_lbl = match line_suffix {
                    Some(suf) => format!("@{display_name}{suf}"),
                    None => format!("@{display_name}"),
                };
                let shown = truncate_end(frame, &raw_lbl, app.fonts.ui_small, (rem - 12.0).max(14.0));
                let bg = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.20 } else { 0.11 });
                x = ui::draw_pill_badge(app, frame, x, rcy, &shown, bg, None, p.accent, clip) + 3.0;
            }
            InlineToken::Skill { name } => {
                let raw_lbl = format!("#{name}");
                let shown = truncate_end(frame, &raw_lbl, app.fonts.ui_small, (rem - 12.0).max(14.0));
                let tint = skill_tint_color(p);
                let bg = ui::tinted_surface(p.popup_bg, tint, if p.dark { 0.22 } else { 0.12 });
                x = ui::draw_pill_badge(app, frame, x, rcy, &shown, bg, None, tint, clip) + 3.0;
            }
            InlineToken::Diagnostics { label } => {
                let shown = truncate_end(frame, &label, app.fonts.ui_small, (rem - 12.0).max(14.0));
                let bg = ui::tinted_surface(p.popup_bg, p.warning, if p.dark { 0.20 } else { 0.12 });
                x = ui::draw_pill_badge(app, frame, x, rcy, &shown, bg, None, p.warning, clip) + 3.0;
            }
            InlineToken::ImageRef { label, .. } => {
                let shown = truncate_end(frame, &label, app.fonts.ui_small, (rem - 12.0).max(14.0));
                let bg = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.20 } else { 0.11 });
                x = ui::draw_pill_badge(app, frame, x, rcy, &shown, bg, None, p.accent, clip) + 3.0;
            }
        }
    }
}
