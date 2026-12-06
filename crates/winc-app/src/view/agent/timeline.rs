//! Agent 对话流时间线（去盒化留白空态欢迎页、悬浮回到底部胶囊、柔和排队条与自定义滚动条）。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::rows::{draw_unit, group_entries, measure_unit_height, prepare_unit_assets};
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::layout::scrollbar_thumb;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::{center, draw_button, truncate_end, ui_text, ui_text_small};

/// 底部「快捷开始」无边框静谧动作列表（对齐 Winc 原生 Start 页视觉语言）。
const STARTER_CARDS: [(&str, &str); 3] = [
    ("梳理当前项目核心架构与模块职责", "请梳理当前工作区的核心架构、目录职责与主流程入口。"),
    ("审查工作区未提交的 Git 改动", "请检查当前工作区未提交的 Git 改动，总结变更并指出潜在风险。"),
    ("运行测试定位失败原因并修复", "请运行项目测试，定位报错原因并给出最小修复方案。"),
];

/// 在给定矩形 `rect` 中绘制 Agent 对话时间线（或极简空态工作区）与悬浮回到底部按钮。
pub(super) fn draw_timeline(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.w <= 20.0 || rect.h <= 20.0 {
        return;
    }
    app.hits.agent.timeline_rect = rect;

    if app.agent.transcript.entries.is_empty() && !app.agent.connecting {
        app.agent.timeline_max_scroll = 0.0;
        app.agent.timeline_scroll = 0.0;
        draw_empty_welcome(app, frame, rect);
        return;
    }

    let pad_x = if rect.w >= 620.0 { 28.0 } else { 14.0 };
    let content_w = (rect.w - pad_x * 2.0 - 8.0).max(80.0);

    // 1. 预热 Markdown 排版与 PNG 解码纹理，再逐项测量高度并渲染
    let entry_snapshot = app.agent.transcript.entries.clone();
    let units = group_entries(&entry_snapshot);
    for unit in &units {
        prepare_unit_assets(app, frame, unit, content_w);
    }

    // 2. 逐项测量逻辑高度并排版渲染
    let mut heights = Vec::with_capacity(units.len());
    let mut total_h = 16.0_f32;
    for u in &units {
        let h = measure_unit_height(app, frame, u, content_w);
        heights.push(h);
        total_h += h + 14.0;
    }
    if app.agent.connecting {
        total_h += 32.0;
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
        let mut y = rect.y + 12.0 - scroll;
        for (unit, h) in units.iter().zip(heights) {
            let card = Rect::new(rect.x + pad_x, y, content_w, h);
            if card.bottom() >= rect.y - 24.0 && card.y <= rect.bottom() + 24.0 {
                draw_unit(app, frame, unit, card, rect);
            }
            y += h + 14.0;
        }
        if app.agent.connecting {
            let palette = std::sync::Arc::clone(&app.palette);
            let p = &*palette;
            let row = Rect::new(rect.x + pad_x, y, content_w, 24.0);
            icons::spinner(
                frame,
                (row.x + 8.0, row.y + 12.0),
                4.2,
                icons::spin_turn(),
                p.accent,
                rect,
            );
            ui_text_small(
                frame,
                app,
                row.x + 22.0,
                row,
                "正在连接 Agent 内核…",
                p.text_dim,
                rect,
            );
        }
    });

    // 3. 仅在用户向上回翻历史时，于底部居中浮现「回到底部」胶囊（取代原先常驻顶栏的蓝色方框按钮）
    if !app.agent.auto_follow && max_scroll > 12.0 {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        let hover = match app.pointer.hover {
            Hover::Agent(h) => Some(h),
            _ => None,
        };
        let pill_w = 92.0;
        let pill_h = 26.0;
        let pill = Rect::new(
            (rect.x + (rect.w - pill_w) / 2.0).round(),
            rect.bottom() - pill_h - 10.0,
            pill_w,
            pill_h,
        );
        let bg = if hover == Some(AgentHit::HeaderAutoFollow) {
            p.hover
        } else {
            ui::elevated_surface(p)
        };
        ui::draw_elevated_card(
            frame,
            pill,
            pill_h / 2.0,
            ui::hairline(p),
            bg,
            p.shadow,
            rect,
        );
        agent_icons::follow_bottom(
            frame,
            (pill.x + 15.0, pill.y + pill.h / 2.0),
            p.text_muted,
            pill,
        );
        ui_text_small(frame, app, pill.x + 26.0, pill, "回到底部", p.text_muted, pill);
        app.hits.agent.push(pill, AgentHit::HeaderAutoFollow);
    }

    // 4. 极细原生圆角滚动条（保留拖拽轨道与滑块命中区）
    if max_scroll > 1.0 && rect.h > 32.0 {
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
            frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, color, rect);
            app.hits.agent.scrollbar_thumb = thumb;
        } else {
            app.hits.agent.scrollbar_thumb = Rect::default();
        }
    } else {
        app.hits.agent.scrollbar_track = Rect::default();
        app.hits.agent.scrollbar_thumb = Rect::default();
    }
}

/// 绘制去盒化留白空态页（对齐 Winc Start 页静谧美学：左对齐排版、无发光 AI 图标框、无边框静谧快捷行）。
fn draw_empty_welcome(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let pad_x = if rect.w >= 540.0 { 32.0 } else { 18.0 };
    let content_w = (rect.w - pad_x * 2.0).clamp(160.0, 440.0);
    let left_x = if rect.w >= 540.0 {
        (rect.x + (rect.w - content_w) / 2.0).round()
    } else {
        rect.x + pad_x
    };

    let model_lbl = app.current_agent_model_label();
    let needs_connect = model_lbl.trim().is_empty() || model_lbl == "未选择模型";

    // 内容贴近黄金中下位置，让目光自然落向下方输入台
    let block_h = 56.0 + if needs_connect { 42.0 } else { 0.0 } + (STARTER_CARDS.len() as f32) * 36.0;
    let mut y = (rect.y + ((rect.h - block_h) * 0.56).max(24.0)).round();

    // 1. 项目上下文主标题（克制字号，无多余徽章与发光方块）
    let workspace_name = app
        .editor
        .root()
        .and_then(|root| root.file_name())
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty());
    let heading = match workspace_name {
        Some(name) => format!("开始处理 {name}"),
        None => "有什么可以帮你？".to_owned(),
    };
    let head_font = Font::ui(app.fonts.ui + 3.0);
    let head_txt = truncate_end(frame, &heading, head_font.size, content_w);
    let head_r = Rect::new(left_x, y, content_w, 26.0);
    let base_y = head_r.y + (head_r.h + head_font.size * 0.72) / 2.0;
    frame.text(head_font, (left_x, base_y), &head_txt, p.text, rect);
    y += 28.0;

    let sub_raw = "输入问题、/ 命令、# 技能或 @ 引用文件";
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

    // 2. 仅在尚未接入任何模型时展示一条克制的引导行；已连通模型后绝不喧宾夺主
    if needs_connect {
        let conn_r = Rect::new(left_x, y, content_w, 34.0);
        let hovered = hover == Some(AgentHit::EmptyConnectCta);
        let bg = if hovered {
            ui::tinted_surface(p.hover, p.accent, 0.08)
        } else {
            ui::soft_surface(p)
        };
        ui::draw_bordered_card(frame, conn_r, RADIUS_ROW + 2.0, ui::hairline(p), bg, rect);
        agent_icons::plug_connect(frame, (conn_r.x + 15.0, conn_r.y + 17.0), p.accent, conn_r);
        let lbl = truncate_end(
            frame,
            "接入模型供应商 (/connect)",
            app.fonts.ui,
            (conn_r.w - 46.0).max(40.0),
        );
        ui_text(frame, app, conn_r.x + 28.0, conn_r, &lbl, p.text, conn_r);
        icons::chevron(
            frame,
            (conn_r.right() - 12.0, conn_r.y + 17.0),
            6.5,
            Direction::Right,
            p.text_dim,
            conn_r,
        );
        app.hits.agent.push(conn_r, AgentHit::EmptyConnectCta);
        y = conn_r.bottom() + 12.0;
    }

    // 3. 极简无边框快捷动作行（与 Winc Start 页统一，常态透明融入画布，悬停浮现柔和行底）
    for (idx, (title, prompt)) in STARTER_CARDS.iter().enumerate() {
        if y + 34.0 > rect.bottom() - 8.0 {
            break;
        }
        let row = Rect::new(left_x - 8.0, y, content_w + 16.0, 34.0);
        let hit = AgentHit::EmptyStarter(idx);
        let hovered = hover == Some(hit);
        if hovered {
            frame.rect_clipped(row, RADIUS_ROW, p.hover, rect);
        }
        let ic_pos = (row.x + 16.0, row.y + 17.0);
        let ic_col = if hovered { p.text } else { p.text_dim };
        match idx {
            0 => icons::sparkle(frame, ic_pos, ic_col, row),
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
pub(super) fn measure_queue_height(app: &App) -> f32 {
    if app.agent.prompt_queue.is_empty() {
        return 0.0;
    }
    let visible = app.agent.prompt_queue.len().min(3) as f32;
    visible * 28.0 + 6.0
}

/// 在输入台正上方绘制柔和无重框的排队提示条（支持一键插话或移除）。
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

    let mut y = rect.y + 2.0;
    for idx in 0..app.agent.prompt_queue.len().min(3) {
        let preview = app.agent.prompt_queue[idx].display_text.clone();
        let row = Rect::new(rect.x + 14.0, y, (rect.w - 28.0).max(40.0), 25.0);
        frame.rect_clipped(row, RADIUS_ROW, ui::soft_surface(p), rect);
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

        let del_r = Rect::new(row.right() - 22.0, row.y + 3.0, 19.0, 19.0);
        draw_button(
            frame,
            p,
            del_r,
            row,
            hover == Some(AgentHit::QueuedRemove(idx)),
            false,
        );
        icons::close(frame, center(del_r), 6.0, p.text_dim, row);
        app.hits.agent.push(del_r, AgentHit::QueuedRemove(idx));

        let steer_r = Rect::new(del_r.x - 42.0, row.y + 3.0, 38.0, 19.0);
        let steer_hov = hover == Some(AgentHit::QueuedSteer(idx));
        if steer_hov {
            frame.rect_clipped(steer_r, 5.0, p.hover, row);
        }
        ui_text_small(frame, app, steer_r.x + 7.0, steer_r, "插话", p.accent, row);
        app.hits.agent.push(steer_r, AgentHit::QueuedSteer(idx));

        let msg_x = tag_end + 8.0;
        let max_w = (steer_r.x - msg_x - 8.0).max(16.0);
        let text = truncate_end(frame, &preview, app.fonts.ui_small, max_w);
        ui_text_small(frame, app, msg_x, row, &text, p.text_muted, row);
        y += 28.0;
    }
}
