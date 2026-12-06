//! 置顶上下文条绘制：
//! 1. 可折叠任务执行计划（`transcript.latest_plan`）
//! 2. 会话累计修改文件（`agent.changed_files`），点击直达原生 `DiffView`
//! 3. 活跃子代理与后台常驻任务遥测条

use cpui_render::{Color, Font, Frame, Rect};

use super::icons as agent_icons;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_button, ellipsize, truncate_end, ui_text_small};

/// 在时间线顶部绘制全部置顶卡片，返回时间线主体应开始的纵坐标。
pub(super) fn draw_pinned_strips(app: &mut App, frame: &mut Frame<'_>, area: Rect, mut y: f32) -> f32 {
    let p = &*app.palette;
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
        let h = 28.0 + visible_rows as f32 * 20.0 + if expanded { 6.0 } else { 0.0 };
        let strip = Rect::new(area.x + 10.0, y + 6.0, (area.w - 20.0).max(40.0), h);
        frame.rect_clipped(strip, RADIUS_ROW + 2.0, p.group_bg, area);

        let head = Rect::new(strip.x, strip.y, strip.w, 28.0);
        draw_button(
            frame,
            p,
            head,
            strip,
            hover == Some(AgentHit::TogglePlan),
            false,
        );
        agent_icons::status_dot(
            frame,
            (head.x + 12.0, head.y + 14.0),
            3.0,
            if done == total { p.git_added } else { p.accent },
            head,
        );
        let summary = format!("执行计划 · {done}/{total}");
        ui_text_small(frame, app, head.x + 22.0, head, &summary, p.text, head);
        let chev = if expanded { "收起" } else { "展开" };
        let cw = frame.measure(Font::ui(app.fonts.ui_small), chev);
        ui_text_small(frame, app, head.right() - cw - 10.0, head, chev, p.text_dim, head);
        app.hits.agent.push(head, AgentHit::TogglePlan);

        if expanded {
            let mut ry = head.bottom();
            for item in app.agent.transcript.latest_plan.iter().take(6) {
                let row = Rect::new(strip.x + 12.0, ry, (strip.w - 24.0).max(20.0), 20.0);
                let (tag, col) = match item.status.to_ascii_lowercase().as_str() {
                    "completed" | "done" => ("[完成]", p.git_added),
                    "in_progress" | "running" => ("[进行]", p.accent),
                    _ => ("[待办]", p.text_dim),
                };
                let tx = ui_text_small(frame, app, row.x, row, tag, col, row);
                let text = truncate_end(
                    frame,
                    &item.content,
                    app.fonts.ui_small,
                    (row.right() - tx - 6.0).max(16.0),
                );
                ui_text_small(frame, app, tx + 6.0, row, &text, p.text_muted, row);
                ry += 20.0;
            }
        }
        y = strip.bottom() + 2.0;
    }

    // 2. 改动文件统计条（点击每行直接呼出原生 DiffView）
    if !app.agent.changed_files.is_empty() {
        let count = app.agent.changed_files.len();
        let expanded = app.agent.files_strip_expanded;
        let visible_files = if expanded { count.min(6) } else { 0 };
        let h = 28.0 + visible_files as f32 * 22.0 + if expanded { 4.0 } else { 0.0 };
        let strip = Rect::new(area.x + 10.0, y + 6.0, (area.w - 20.0).max(40.0), h);
        frame.rect_clipped(strip, RADIUS_ROW + 2.0, p.group_bg, area);

        let head = Rect::new(strip.x, strip.y, strip.w, 28.0);
        draw_button(
            frame,
            p,
            head,
            strip,
            hover == Some(AgentHit::ToggleFilesStrip),
            false,
        );
        agent_icons::status_dot(frame, (head.x + 12.0, head.y + 14.0), 3.0, p.git_modified, head);
        let summary = format!("本轮涉及文件 · {count} 个改动");
        ui_text_small(frame, app, head.x + 22.0, head, &summary, p.text, head);
        let hint = if expanded { "收起" } else { "查看 Diff" };
        let hw = frame.measure(Font::ui(app.fonts.ui_small), hint);
        ui_text_small(frame, app, head.right() - hw - 10.0, head, hint, p.accent, head);
        app.hits.agent.push(head, AgentHit::ToggleFilesStrip);

        if expanded {
            let mut ry = head.bottom();
            for (idx, diff) in app.agent.changed_files.iter().take(6).enumerate() {
                let row = Rect::new(strip.x + 6.0, ry, (strip.w - 12.0).max(20.0), 21.0);
                draw_button(
                    frame,
                    p,
                    row,
                    strip,
                    hover == Some(AgentHit::OpenChangedDiff(idx)),
                    false,
                );
                let label = ellipsize(frame, &diff.path, app.fonts.ui_small, (row.w - 64.0).max(20.0));
                ui_text_small(frame, app, row.x + 10.0, row, &label, p.text_muted, row);
                ui_text_small(frame, app, row.right() - 48.0, row, "打开差异", p.accent, row);
                app.hits.agent.push(row, AgentHit::OpenChangedDiff(idx));
                ry += 22.0;
            }
        }
        y = strip.bottom() + 2.0;
    }

    // 3. 活跃子代理 / 后台命令遥测徽章条
    let sub_active = app
        .agent
        .subagents
        .agents
        .iter()
        .filter(|a| !a.phase.finished())
        .count();
    let bg_active = app.agent.background.running_tasks().len();
    if sub_active > 0 || bg_active > 0 {
        let strip = Rect::new(area.x + 10.0, y + 6.0, (area.w - 20.0).max(40.0), 24.0);
        frame.rect_clipped(strip, RADIUS_ROW, p.selected_unfocused, area);
        let text = match (sub_active, bg_active) {
            (s, b) if s > 0 && b > 0 => format!("并行活动: {s} 个子代理 · {b} 个后台任务"),
            (s, 0) => format!("并行活动: {s} 个子代理执行中"),
            (_, b) => format!("后台任务: {b} 个命令运行中"),
        };
        let label = truncate_end(frame, &text, app.fonts.ui_small, (strip.w - 20.0).max(20.0));
        ui_text_small(frame, app, strip.x + 10.0, strip, &label, p.accent, strip);
        y = strip.bottom() + 2.0;
    }

    y
}

#[allow(dead_code)]
fn _unused_color_anchor(_c: Color) {}
