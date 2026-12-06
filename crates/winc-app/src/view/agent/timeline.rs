//! Agent 对话时间线主视口、空状态欢迎卡片与待发排队条绘制。

use cpui_render::{Font, Frame, Rect};

use super::rows::{draw_unit, group_entries, measure_unit_height, prepare_unit_assets};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons;
use crate::layout::scrollbar_thumb;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::{center, draw_action_button, draw_button, truncate_end, ui_text, ui_text_small, ButtonRole};

/// 绘制对话时间线区域及滚动条，并在有排队消息时于底部紧贴绘制排队队列条。
pub(super) fn draw_timeline(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.w <= 20.0 || rect.h <= 20.0 {
        app.hits.agent.timeline_rect = Rect::default();
        return;
    }

    // 1. 先绘制待发队列提示条（占据时间线底部），压缩主时间线可视高度
    let queue_h = if app.agent.prompt_queue.is_empty() {
        0.0
    } else {
        (app.agent.prompt_queue.len().min(3) as f32 * 26.0 + 10.0).min(rect.h * 0.4)
    };
    let feed_rect = Rect::new(rect.x, rect.y, rect.w, (rect.h - queue_h).max(0.0));
    app.hits.agent.timeline_rect = feed_rect;

    if app.agent.transcript.entries.is_empty() && !app.agent.busy {
        draw_empty_welcome(app, frame, feed_rect);
        app.agent.timeline_max_scroll = 0.0;
        app.agent.timeline_scroll = 0.0;
    } else {
        draw_entries_feed(app, frame, feed_rect);
    }

    if queue_h > 0.0 {
        let q_rect = Rect::new(rect.x, feed_rect.bottom(), rect.w, queue_h);
        draw_queued_prompts_tray(app, frame, q_rect);
    }
}

fn draw_entries_feed(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let pad_x = 12.0;
    let content_w = (rect.w - pad_x * 2.0 - 8.0).max(60.0);

    // 1. 按连续只读组切分时间线并预先保证助手 Markdown 与图片资源排版缓存就绪
    let raw_entries = std::mem::take(&mut app.agent.transcript.entries);
    {
        let units = group_entries(&raw_entries);
        for u in &units {
            prepare_unit_assets(app, frame, u, content_w);
        }
        let mut heights = Vec::with_capacity(units.len());
        let mut total_h = 12.0f32;
        for u in &units {
            let h = measure_unit_height(app, frame, u, content_w);
            heights.push(h);
            total_h += h + 10.0;
        }

        let max_scroll = (total_h - rect.h).max(0.0);
        app.agent.timeline_max_scroll = max_scroll;
        if app.agent.auto_follow {
            app.agent.timeline_scroll = max_scroll;
        } else {
            app.agent.timeline_scroll = app.agent.timeline_scroll.clamp(0.0, max_scroll);
        }
        let scroll = app.agent.timeline_scroll;

        // 2. 虚拟化裁剪：只绘制当前与视口相交的条目并注册热区
        frame.within(rect, |frame| {
            let mut y = rect.y + 8.0 - scroll;
            for (unit, h) in units.iter().zip(heights) {
                let card = Rect::new(rect.x + pad_x, y, content_w, h);
                if card.bottom() >= rect.y - 20.0 && card.y <= rect.bottom() + 20.0 {
                    draw_unit(app, frame, unit, card, rect);
                }
                y += h + 10.0;
            }
        });

        // 3. 右侧细滚动条
        let track = Rect::new(
            rect.right() - SCROLLBAR_THUMB - 3.0,
            rect.y + 4.0,
            SCROLLBAR_THUMB,
            (rect.h - 8.0).max(0.0),
        );
        app.hits.agent.scrollbar_track = track;
        if let Some(thumb) = scrollbar_thumb(track, scroll, total_h) {
            let p = &*app.palette;
            let active = app.agent_timeline_dragging();
            let color = if active { p.scrollbar_active } else { p.scrollbar };
            frame.rounded(thumb, 3.0, color);
            app.hits.agent.scrollbar_thumb = thumb;
        } else {
            app.hits.agent.scrollbar_thumb = Rect::default();
        }
    }
    app.agent.transcript.entries = raw_entries;
}

fn draw_empty_welcome(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let card_w = (rect.w - 32.0).clamp(180.0, 460.0);
    let x = rect.x + ((rect.w - card_w) / 2.0).max(12.0);
    let mut y = (rect.y + (rect.h * 0.16).min(64.0)).round();

    frame.within(rect, |frame| {
        icons::sparkle(frame, (x + 12.0, y + 12.0), p.accent, rect);
        ui_text(frame, app, x + 28.0, Rect::new(x, y, card_w, 24.0), "Winc Agent 工作区", p.text, rect);
        y += 28.0;

        let sub = if app.agent.host.is_none() {
            "内置 Agent 内核与 ACP 协议就绪，可直接提问或连接自定义供应商模型。"
        } else {
            "已绑定当前工程目录，可使用 /、#、@ 快速插入命令、技能或代码文件。"
        };
        let lines = super::markdown::wrap_text_lines(frame, sub, app.fonts.ui_small, card_w);
        for line in &lines {
            ui_text_small(frame, app, x, Rect::new(x, y, card_w, 17.0), line, p.text_muted, rect);
            y += 17.0;
        }
        y += 10.0;

        // 连接供应商向导主 CTA
        let cta = Rect::new(x, y, card_w.min(200.0), 28.0);
        draw_action_button(
            app,
            frame,
            cta,
            "接入模型或测试供应商 (/connect)",
            ButtonRole::Primary,
            true,
            hover == Some(AgentHit::EmptyConnectCta),
        );
        app.hits.agent.push(cta.intersect(rect), AgentHit::EmptyConnectCta);
        y = cta.bottom() + 14.0;

        // 3 个快速起始提示按钮
        let starters = [
            "梳理当前代码库核心架构与模块分工",
            "审查工作区未提交 Git 改动的风险点",
            "排查当前编译或测试失败并自动修复",
        ];
        for (idx, title) in starters.iter().enumerate() {
            if y + 28.0 > rect.bottom() {
                break;
            }
            let row = Rect::new(x, y, card_w, 28.0);
            frame.rect_clipped(row, RADIUS_ROW, p.group_bg, rect);
            draw_button(
                frame,
                p,
                row,
                rect,
                hover == Some(AgentHit::EmptyStarter(idx)),
                false,
            );
            let txt = truncate_end(frame, title, app.fonts.ui_small, (row.w - 20.0).max(20.0));
            ui_text_small(frame, app, row.x + 10.0, row, &txt, p.text_muted, rect);
            app.hits.agent.push(row.intersect(rect), AgentHit::EmptyStarter(idx));
            y += 34.0;
        }
    });
}

fn draw_queued_prompts_tray(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    frame.rect(Rect::new(rect.x, rect.y, rect.w, 1.0), p.border);
    frame.within(rect, |frame| {
        let mut y = rect.y + 4.0;
        for (idx, q) in app.agent.prompt_queue.iter().take(3).enumerate() {
            let row = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(40.0), 22.0);
            frame.rect_clipped(row, RADIUS_ROW, p.group_bg, rect);
            let steer_r = Rect::new(row.right() - 68.0, row.y + 2.0, 42.0, 18.0);
            let del_r = Rect::new(row.right() - 22.0, row.y + 2.0, 18.0, 18.0);

            let raw_lbl = format!("排队 #{}: {}", idx + 1, q.display_text.trim());
            let label = truncate_end(
                frame,
                &raw_lbl,
                app.fonts.ui_small,
                (steer_r.x - row.x - 12.0).max(20.0),
            );
            ui_text_small(frame, app, row.x + 8.0, row, &label, p.text_muted, row);

            draw_button(
                frame,
                p,
                steer_r,
                row,
                hover == Some(AgentHit::QueuedSteer(idx)),
                false,
            );
            let sw = frame.measure(Font::ui(app.fonts.ui_small), "插话");
            ui_text_small(
                frame,
                app,
                steer_r.x + (steer_r.w - sw) / 2.0,
                steer_r,
                "插话",
                p.accent,
                row,
            );
            app.hits.agent.push(steer_r.intersect(rect), AgentHit::QueuedSteer(idx));

            draw_button(
                frame,
                p,
                del_r,
                row,
                hover == Some(AgentHit::QueuedRemove(idx)),
                false,
            );
            icons::close(frame, center(del_r), 0.78, p.text_dim, row);
            app.hits.agent.push(del_r.intersect(rect), AgentHit::QueuedRemove(idx));

            y += 25.0;
        }
    });
}
