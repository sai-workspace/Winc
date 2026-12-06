//! Agent 对话时间线主视口、居中 Hero 欢迎页与待发排队条绘制。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::markdown::wrap_text_lines;
use super::rows::{draw_unit, group_entries, measure_unit_height, prepare_unit_assets};
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::layout::scrollbar_thumb;
use crate::theme::{RADIUS_CARD, RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::{center, draw_button, truncate_end, ui_text, ui_text_small};

/// 绘制对话时间线区域及滚动条，并在有排队消息时于底部紧贴绘制排队队列条。
pub(super) fn draw_timeline(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.w <= 20.0 || rect.h <= 20.0 {
        app.hits.agent.timeline_rect = Rect::default();
        return;
    }

    let queue_h = if app.agent.prompt_queue.is_empty() {
        0.0
    } else {
        (app.agent.prompt_queue.len().min(3) as f32 * 30.0 + 12.0).min(rect.h * 0.4)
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
    let pad_x = 14.0;
    let content_w = (rect.w - pad_x * 2.0 - 8.0).max(60.0);

    let raw_entries = std::mem::take(&mut app.agent.transcript.entries);
    {
        let units = group_entries(&raw_entries);
        for u in &units {
            prepare_unit_assets(app, frame, u, content_w);
        }
        let mut heights = Vec::with_capacity(units.len());
        let mut total_h = 16.0f32;
        for u in &units {
            let h = measure_unit_height(app, frame, u, content_w);
            heights.push(h);
            total_h += h + 12.0;
        }

        let max_scroll = (total_h - rect.h).max(0.0);
        app.agent.timeline_max_scroll = max_scroll;
        if app.agent.auto_follow {
            app.agent.timeline_scroll = max_scroll;
        } else {
            app.agent.timeline_scroll = app.agent.timeline_scroll.clamp(0.0, max_scroll);
        }
        let scroll = app.agent.timeline_scroll;

        frame.within(rect, |frame| {
            let mut y = rect.y + 10.0 - scroll;
            for (unit, h) in units.iter().zip(heights) {
                let card = Rect::new(rect.x + pad_x, y, content_w, h);
                if card.bottom() >= rect.y - 24.0 && card.y <= rect.bottom() + 24.0 {
                    draw_unit(app, frame, unit, card, rect);
                }
                y += h + 12.0;
            }
        });

        let track = Rect::new(
            rect.right() - SCROLLBAR_THUMB - 3.0,
            rect.y + 6.0,
            SCROLLBAR_THUMB,
            (rect.h - 12.0).max(0.0),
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

    let card_w = (rect.w - 36.0).clamp(180.0, 440.0);
    let x = (rect.x + (rect.w - card_w) / 2.0).round();
    let est_h = 330.0f32;
    let mut y = (rect.y + ((rect.h - est_h) * 0.42).max(16.0)).round();

    frame.within(rect, |frame| {
        // 1. 居中的发光主徽章与标题、模型状态胶囊
        let emblem = Rect::new((x + (card_w - 42.0) / 2.0).round(), y, 42.0, 42.0);
        let emblem_bg = ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.14);
        ui::draw_bordered_card(frame, emblem, RADIUS_CARD, p.accent.alpha(0.35), emblem_bg, rect);
        icons::sparkle(frame, center(emblem), p.accent, rect);
        y = emblem.bottom() + 12.0;

        let heading = "Winc AI 工作区";
        let hw = frame.measure(Font::ui(app.fonts.ui), heading);
        let hx = (x + (card_w - hw) / 2.0).max(x);
        ui_text(frame, app, hx, Rect::new(x, y, card_w, 22.0), heading, p.text, rect);
        y += 24.0;

        let model_lbl = app.current_agent_model_label();
        let pill_txt = if app.agent.host.is_some() {
            format!("当前模型 · {model_lbl}")
        } else {
            "内置 ACP 多模型工作台".to_string()
        };
        let pill_w = ui::measure_pill_w(app, frame, &pill_txt).min(card_w);
        let pill_x = (x + (card_w - pill_w) / 2.0).max(x);
        ui::draw_pill_badge(
            app,
            frame,
            pill_x,
            y + 9.0,
            &pill_txt,
            ui::elevated_surface(p),
            Some(p.separator),
            p.text_muted,
            rect,
        );
        y += 28.0;

        let sub = "直接键入问题、使用 / 命令、# 技能或 @ 引用项目源码";
        let sub_lines = wrap_text_lines(frame, sub, app.fonts.ui_small, card_w);
        for line in &sub_lines {
            let lw = frame.measure(Font::ui(app.fonts.ui_small), line);
            let lx = (x + (card_w - lw) / 2.0).max(x);
            ui_text_small(
                frame,
                app,
                lx,
                Rect::new(x, y, card_w, 16.0),
                line,
                p.text_dim,
                rect,
            );
            y += 16.0;
        }
        y += 14.0;

        // 2. 供应商与模型接入主卡
        let cta = Rect::new(x, y, card_w, 38.0);
        let cta_hover = hover == Some(AgentHit::EmptyConnectCta);
        let cta_bg = if cta_hover {
            ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.16)
        } else {
            ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.08)
        };
        ui::draw_bordered_card(
            frame,
            cta,
            RADIUS_ROW + 2.0,
            p.accent.alpha(if cta_hover { 0.7 } else { 0.35 }),
            cta_bg,
            rect,
        );
        agent_icons::plug_connect(frame, (cta.x + 18.0, cta.y + cta.h / 2.0), p.accent, cta);
        let cta_txt = truncate_end(
            frame,
            "接入模型或配置供应商 (/connect)",
            app.fonts.ui,
            (cta.w - 62.0).max(40.0),
        );
        ui_text(frame, app, cta.x + 34.0, cta, &cta_txt, p.text, cta);
        icons::chevron(
            frame,
            (cta.right() - 14.0, cta.y + cta.h / 2.0),
            6.5,
            Direction::Right,
            p.accent,
            cta,
        );
        app.hits.agent.push(cta.intersect(rect), AgentHit::EmptyConnectCta);
        y = cta.bottom() + 14.0;

        // 3. 三张带前置图标的快速起始动作卡片
        ui::draw_section_label(
            app,
            frame,
            Rect::new(x + 2.0, y, card_w - 4.0, 18.0),
            "快速开始",
            rect,
        );
        y += 20.0;

        let starters = [
            ("梳理项目核心架构", "分析目录划分、关键入口与模块职责"),
            ("审查当前工作区改动", "总结未提交 Git 差异与潜在风险"),
            ("定位并修复测试报错", "运行测试排查失败原因并直接修复"),
        ];
        for (idx, (title, detail)) in starters.iter().enumerate() {
            if y + 46.0 > rect.bottom() {
                break;
            }
            let row = Rect::new(x, y, card_w, 44.0);
            let row_hover = hover == Some(AgentHit::EmptyStarter(idx));
            let fill = if row_hover {
                p.hover
            } else {
                ui::elevated_surface(p)
            };
            let border = if row_hover { p.border } else { p.separator };
            ui::draw_bordered_card(frame, row, RADIUS_ROW + 2.0, border, fill, rect);

            let icon_center = (row.x + 18.0, row.y + row.h / 2.0);
            match idx {
                0 => icons::sparkle(frame, icon_center, p.accent, row),
                1 => icons::git(frame, icon_center, 0.9, p.git_modified, row),
                _ => icons::terminal(frame, icon_center, p.git_added, row),
            }
            let max_tw = (row.w - 60.0).max(30.0);
            let t_txt = truncate_end(frame, title, app.fonts.ui, max_tw);
            ui_text(
                frame,
                app,
                row.x + 34.0,
                Rect::new(row.x, row.y + 5.0, row.w, 18.0),
                &t_txt,
                p.text,
                row,
            );
            let d_txt = truncate_end(frame, detail, app.fonts.ui_small, max_tw);
            ui_text_small(
                frame,
                app,
                row.x + 34.0,
                Rect::new(row.x, row.y + 23.0, row.w, 16.0),
                &d_txt,
                p.text_dim,
                row,
            );
            icons::chevron(
                frame,
                (row.right() - 14.0, row.y + row.h / 2.0),
                6.0,
                Direction::Right,
                p.text_dim,
                row,
            );
            app.hits
                .agent
                .push(row.intersect(rect), AgentHit::EmptyStarter(idx));
            y += 50.0;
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
    frame.within(rect, |frame| {
        let mut y = rect.y + 4.0;
        for (idx, q) in app.agent.prompt_queue.iter().take(3).enumerate() {
            let row = Rect::new(rect.x + 12.0, y, (rect.w - 24.0).max(40.0), 26.0);
            ui::draw_bordered_card(
                frame,
                row,
                RADIUS_ROW,
                p.separator,
                ui::elevated_surface(p),
                rect,
            );

            let badge = format!("排队 {}", idx + 1);
            let bx = ui::draw_pill_badge(
                app,
                frame,
                row.x + 6.0,
                row.y + row.h / 2.0,
                &badge,
                p.selected_inactive,
                None,
                p.text_muted,
                row,
            );

            let steer_r = Rect::new(row.right() - 72.0, row.y + 3.0, 44.0, 20.0);
            let del_r = Rect::new(row.right() - 24.0, row.y + 3.0, 20.0, 20.0);

            let text_w = (steer_r.x - bx - 12.0).max(20.0);
            let label = truncate_end(frame, q.display_text.trim(), app.fonts.ui_small, text_w);
            ui_text_small(frame, app, bx + 6.0, row, &label, p.text, row);

            let steer_bg = ui::tinted_surface(p.group_bg, p.accent, 0.14);
            ui::draw_bordered_card(
                frame,
                steer_r,
                4.0,
                p.accent.alpha(if hover == Some(AgentHit::QueuedSteer(idx)) {
                    0.75
                } else {
                    0.35
                }),
                steer_bg,
                row,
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
            app.hits
                .agent
                .push(steer_r.intersect(rect), AgentHit::QueuedSteer(idx));

            draw_button(
                frame,
                p,
                del_r,
                row,
                hover == Some(AgentHit::QueuedRemove(idx)),
                false,
            );
            icons::close(frame, center(del_r), 6.5, p.text_dim, row);
            app.hits
                .agent
                .push(del_r.intersect(rect), AgentHit::QueuedRemove(idx));

            y += 29.0;
        }
    });
}
