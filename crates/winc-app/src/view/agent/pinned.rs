//! 置顶上下文条绘制：
//! 1. 可折叠任务执行计划（真实矢量复选框/完成钩 + 进度条）
//! 2. 会话累计修改文件（文件类型图标 + 对比入口）
//! 3. 活跃子代理与后台常驻任务动态遥测徽标条

use cpui_render::Frame;
use cpui_render::Rect;

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_button, draw_file_icon, ellipsize, truncate_end, ui_text_small};

/// 在时间线顶部绘制全部置顶卡片，返回时间线主体应开始的纵坐标。
pub(super) fn draw_pinned_strips(app: &mut App, frame: &mut Frame<'_>, area: Rect, mut y: f32) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(hit) => Some(hit),
        _ => None,
    };

    // 1. 执行计划 / Todo 清单置顶条
    if !app.agent.transcript.latest_plan.is_empty() {
        let total = app.agent.transcript.latest_plan.len();
        let done = app
            .agent
            .transcript
            .latest_plan
            .iter()
            .filter(|i| i.status.eq_ignore_ascii_case("completed"))
            .count();
        let expanded = app.agent.plan_expanded;
        let visible_rows = if expanded { total.min(6) } else { 0 };
        let h = 30.0 + visible_rows as f32 * 22.0 + if expanded { 6.0 } else { 0.0 };
        let strip = Rect::new(area.x + 12.0, y + 6.0, (area.w - 24.0).max(40.0), h);
        ui::draw_bordered_card(
            frame,
            strip,
            RADIUS_ROW + 2.0,
            p.separator,
            ui::elevated_surface(p),
            area,
        );

        let head = Rect::new(strip.x, strip.y, strip.w, 30.0);
        draw_button(
            frame,
            p,
            head,
            strip,
            hover == Some(AgentHit::TogglePlan),
            false,
        );
        let ratio = if total == 0 { 0.0 } else { done as f32 / total as f32 };
        let ring_col = if done == total { p.git_added } else { p.accent };
        icons::progress_ring(
            frame,
            (head.x + 14.0, head.y + 15.0),
            ratio,
            ring_col,
            p.separator,
            head,
        );
        let summary = format!("执行计划 · {done}/{total}");
        ui_text_small(frame, app, head.x + 26.0, head, &summary, p.text, head);
        icons::chevron(
            frame,
            (head.right() - 14.0, head.y + 15.0),
            6.5,
            if expanded {
                Direction::Down
            } else {
                Direction::Right
            },
            p.text_dim,
            head,
        );
        app.hits.agent.push(head, AgentHit::TogglePlan);

        if expanded {
            let mut ry = head.bottom();
            for item in app.agent.transcript.latest_plan.iter().take(6) {
                let row = Rect::new(strip.x + 12.0, ry, (strip.w - 24.0).max(20.0), 21.0);
                let cy = row.y + row.h / 2.0;
                match item.status.to_ascii_lowercase().as_str() {
                    "completed" | "done" => {
                        icons::done(frame, (row.x + 6.0, cy), p.git_added, row);
                    }
                    "in_progress" | "running" => {
                        icons::spinner(frame, (row.x + 6.0, cy), 4.0, icons::spin_turn(), p.accent, row);
                    }
                    _ => {
                        icons::checkbox(frame, (row.x + 6.0, cy), None, p.accent, p.text_dim, p.text_on_accent, row);
                    }
                }
                let ink = if item.status.eq_ignore_ascii_case("completed") {
                    p.text_dim
                } else {
                    p.text_muted
                };
                let text = truncate_end(frame, &item.content, app.fonts.ui_small, (row.w - 22.0).max(16.0));
                ui_text_small(frame, app, row.x + 18.0, row, &text, ink, row);
                ry += 22.0;
            }
        }
        y = strip.bottom() + 2.0;
    }

    // 2. 改动文件统计条（带文件图标与对比入口）
    if !app.agent.changed_files.is_empty() {
        let count = app.agent.changed_files.len();
        let expanded = app.agent.files_strip_expanded;
        let visible_files = if expanded { count.min(6) } else { 0 };
        let h = 30.0 + visible_files as f32 * 24.0 + if expanded { 6.0 } else { 0.0 };
        let strip = Rect::new(area.x + 12.0, y + 6.0, (area.w - 24.0).max(40.0), h);
        ui::draw_bordered_card(
            frame,
            strip,
            RADIUS_ROW + 2.0,
            p.separator,
            ui::elevated_surface(p),
            area,
        );

        let head = Rect::new(strip.x, strip.y, strip.w, 30.0);
        draw_button(
            frame,
            p,
            head,
            strip,
            hover == Some(AgentHit::ToggleFilesStrip),
            false,
        );
        icons::compare(frame, (head.x + 14.0, head.y + 15.0), p.git_modified, head);
        let summary = format!("改动文件 · {count} 个文件");
        ui_text_small(frame, app, head.x + 26.0, head, &summary, p.text, head);
        icons::chevron(
            frame,
            (head.right() - 14.0, head.y + 15.0),
            6.5,
            if expanded {
                Direction::Down
            } else {
                Direction::Right
            },
            p.text_dim,
            head,
        );
        app.hits.agent.push(head, AgentHit::ToggleFilesStrip);

        if expanded {
            let mut ry = head.bottom();
            for (idx, diff) in app.agent.changed_files.iter().take(6).enumerate() {
                let row = Rect::new(strip.x + 6.0, ry, (strip.w - 12.0).max(20.0), 23.0);
                draw_button(
                    frame,
                    p,
                    row,
                    strip,
                    hover == Some(AgentHit::OpenChangedDiff(idx)),
                    false,
                );
                let cy = row.y + row.h / 2.0;
                let tx = draw_file_icon(frame, p, (row.x + 8.0, cy), &diff.path, row) + 6.0;
                let label = ellipsize(frame, &diff.path, app.fonts.ui_small, (row.right() - 48.0 - tx).max(20.0));
                ui_text_small(frame, app, tx, row, &label, p.text_muted, row);
                ui::draw_pill_badge(
                    app,
                    frame,
                    row.right() - 42.0,
                    cy,
                    "Diff",
                    p.selected_inactive,
                    None,
                    p.accent,
                    row,
                );
                app.hits.agent.push(row, AgentHit::OpenChangedDiff(idx));
                ry += 24.0;
            }
        }
        y = strip.bottom() + 2.0;
    }

    // 3. 活跃子代理 / 后台命令遥测徽标条
    let sub_active = app
        .agent
        .subagents
        .agents
        .iter()
        .filter(|a| !a.phase.finished())
        .count();
    let bg_active = app.agent.background.running_tasks().len();
    if sub_active > 0 || bg_active > 0 {
        let strip = Rect::new(area.x + 12.0, y + 6.0, (area.w - 24.0).max(40.0), 26.0);
        let bg = ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.08);
        ui::draw_bordered_card(frame, strip, RADIUS_ROW + 2.0, p.accent.alpha(0.35), bg, area);
        icons::spinner(
            frame,
            (strip.x + 14.0, strip.y + 13.0),
            4.2,
            icons::spin_turn(),
            p.accent,
            strip,
        );
        let text = match (sub_active, bg_active) {
            (s, b) if s > 0 && b > 0 => format!("并行执行中: {s} 个子代理 · {b} 个后台任务"),
            (s, 0) => format!("并行执行中: {s} 个子代理运行中"),
            (_, b) => format!("后台任务: {b} 个命令运行中"),
        };
        let label = truncate_end(frame, &text, app.fonts.ui_small, (strip.w - 36.0).max(20.0));
        ui_text_small(frame, app, strip.x + 25.0, strip, &label, p.accent, strip);
        y = strip.bottom() + 2.0;
    }

    y
}
