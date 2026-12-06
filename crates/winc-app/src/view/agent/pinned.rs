//! 【Winc Agent】【顶部轻量摘要条】承载执行计划、本轮改动文件与后台子任务摘要：
//! - 内容与下方居中阅读列保持同一水平轴线，以极淡底部分割线收束；
//! - 展开改动文件行时展示简短工作区相对路径与绿/红 `+N -M` 行差计数。

use cpui_render::{Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_file_icon, ellipsize, truncate_end, ui_text_small};

/// 测量当前处于激活状态的顶部摘要条总高度（逻辑像素）。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - 摘要条总逻辑高度
pub(super) fn measure_pinned_height(app: &App) -> f32 {
    let mut h = 0.0_f32;
    if !app.agent.transcript.latest_plan.is_empty() {
        h += 30.0;
        if app.agent.plan_expanded {
            h += app.agent.transcript.latest_plan.len().min(6) as f32 * 22.0 + 6.0;
        }
    }
    if !app.agent.changed_files.is_empty() {
        h += 30.0;
        if app.agent.files_strip_expanded {
            h += app.agent.changed_files.len().min(6) as f32 * 24.0 + 6.0;
        }
    }
    let active_sub = app
        .agent
        .subagents
        .agents
        .iter()
        .filter(|a| !a.phase.finished())
        .count();
    let active_bg = app.agent.background.running_tasks().len();
    if active_sub > 0 || active_bg > 0 {
        h += 28.0;
    }
    h
}

/// 在顶部 `rect` 中绘制贴边极简摘要条并注册展开/Diff 命中。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 顶部摘要条可用矩形
pub(super) fn draw_pinned_strips(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.h <= 1.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let mut y = rect.y;

    // 1. 执行计划轻量摘要条
    if !app.agent.transcript.latest_plan.is_empty() {
        let total = app.agent.transcript.latest_plan.len();
        let done = app
            .agent
            .transcript
            .latest_plan
            .iter()
            .filter(|it| it.status == "completed")
            .count();
        let expanded = app.agent.plan_expanded;
        let strip_h = 30.0
            + if expanded {
                total.min(6) as f32 * 22.0 + 6.0
            } else {
                0.0
            };
        let strip = Rect::new(rect.x, y, rect.w, strip_h);

        let hdr = Rect::new(strip.x, strip.y, strip.w, 30.0);
        if hover == Some(AgentHit::TogglePlan) {
            frame.rect_clipped(hdr, 0.0, p.hover, rect);
        }
        let hcy = hdr.y + hdr.h / 2.0;
        let frac = if total > 0 {
            done as f32 / total as f32
        } else {
            0.0
        };
        icons::progress_ring(
            frame,
            (col_x + 7.0, hcy),
            frac,
            p.accent,
            ui::hairline(p),
            hdr,
        );
        let label = format!("执行计划 · {done}/{total}");
        ui_text_small(frame, app, col_x + 20.0, hdr, &label, p.text_muted, hdr);
        let dir = if expanded {
            Direction::Down
        } else {
            Direction::Right
        };
        icons::chevron(frame, (col_x + col_w - 6.0, hcy), 5.5, dir, p.text_dim, hdr);
        app.hits.agent.push(hdr, AgentHit::TogglePlan);

        if expanded {
            let items: Vec<(String, String)> = app
                .agent
                .transcript
                .latest_plan
                .iter()
                .take(6)
                .map(|i| (i.content.clone(), i.status.clone()))
                .collect();
            let turn = icons::spin_turn();
            let mut iy = hdr.bottom() + 1.0;
            for (content, status) in &items {
                let row = Rect::new(col_x + 4.0, iy, (col_w - 4.0).max(20.0), 21.0);
                let cy = row.y + row.h / 2.0;
                let col = match status.as_str() {
                    "completed" => {
                        icons::done(frame, (row.x + 6.0, cy), p.git_added, row);
                        p.text_dim
                    }
                    "in_progress" => {
                        icons::spinner(frame, (row.x + 6.0, cy), 4.0, turn, p.accent, row);
                        p.text
                    }
                    _ => {
                        icons::checkbox(
                            frame,
                            (row.x + 6.0, cy),
                            None,
                            p.accent,
                            p.text_dim,
                            p.text_on_accent,
                            row,
                        );
                        p.text_muted
                    }
                };
                let text = truncate_end(frame, content, app.fonts.ui_small, (row.w - 22.0).max(16.0));
                ui_text_small(frame, app, row.x + 18.0, row, &text, col, row);
                iy += 22.0;
            }
        }
        frame.rect(
            Rect::new(strip.x, strip.bottom() - 1.0, strip.w, 1.0),
            ui::soft_divider(p),
        );
        y = strip.bottom();
    }

    // 2. 本轮改动文件轻量摘要条（展示总增删行并支持一键跳转原生 DiffView）
    if !app.agent.changed_files.is_empty() {
        let count = app.agent.changed_files.len();
        let (tot_add, tot_rem) = ui::sum_diff_stats(&app.agent.changed_files);
        let expanded = app.agent.files_strip_expanded;
        let strip_h = 30.0
            + if expanded {
                count.min(6) as f32 * 24.0 + 6.0
            } else {
                0.0
            };
        let strip = Rect::new(rect.x, y, rect.w, strip_h);

        let hdr = Rect::new(strip.x, strip.y, strip.w, 30.0);
        if hover == Some(AgentHit::ToggleFilesStrip) {
            frame.rect_clipped(hdr, 0.0, p.hover, rect);
        }
        let hcy = hdr.y + hdr.h / 2.0;
        agent_icons::file_diff_mark(frame, (col_x + 7.0, hcy), p.text_muted, hdr);
        let label = format!("已改动 {count} 个文件");
        let label_end = ui_text_small(frame, app, col_x + 20.0, hdr, &label, p.text_muted, hdr);
        let chevron_x = col_x + col_w - 6.0;
        let dir = if expanded {
            Direction::Down
        } else {
            Direction::Right
        };
        icons::chevron(frame, (chevron_x, hcy), 5.5, dir, p.text_dim, hdr);
        if chevron_x - label_end > 68.0 {
            ui::draw_diff_counts_right(app, frame, chevron_x - 14.0, hdr, tot_add, tot_rem, hdr);
        }
        app.hits.agent.push(hdr, AgentHit::ToggleFilesStrip);

        if expanded {
            let diffs = app.agent.changed_files.clone();
            let mut fy = hdr.bottom() + 1.0;
            for (idx, diff) in diffs.iter().take(6).enumerate() {
                let row = Rect::new(col_x - 4.0, fy, (col_w + 8.0).max(20.0), 22.0);
                let hovered = hover == Some(AgentHit::OpenChangedDiff(idx));
                if hovered {
                    frame.rect_clipped(row, RADIUS_ROW, p.hover, rect);
                }
                let cy = row.y + row.h / 2.0;
                let tx = draw_file_icon(frame, p, (row.x + 8.0, cy), &diff.path, row) + 6.0;
                let (da, dr) = ui::diff_line_stats(diff);
                let counts_left = ui::draw_diff_counts_right(
                    app,
                    frame,
                    chevron_x - 14.0,
                    row,
                    da,
                    dr,
                    row,
                );
                let rel = ui::display_rel_path(app, &diff.path);
                let label = ellipsize(
                    frame,
                    &rel,
                    app.fonts.ui_small,
                    (counts_left - 10.0 - tx).max(20.0),
                );
                ui_text_small(
                    frame,
                    app,
                    tx,
                    row,
                    &label,
                    if hovered { p.text } else { p.text_muted },
                    row,
                );
                app.hits.agent.push(row, AgentHit::OpenChangedDiff(idx));
                fy += 24.0;
            }
        }
        frame.rect(
            Rect::new(strip.x, strip.bottom() - 1.0, strip.w, 1.0),
            ui::soft_divider(p),
        );
        y = strip.bottom();
    }

    // 3. 子代理与后台任务运行态单行微条
    let active_sub = app
        .agent
        .subagents
        .agents
        .iter()
        .filter(|a| !a.phase.finished())
        .count();
    let active_bg = app.agent.background.running_tasks().len();
    if active_sub > 0 || active_bg > 0 {
        let row = Rect::new(rect.x, y, rect.w, 28.0);
        let mut parts = Vec::new();
        if active_sub > 0 {
            parts.push(format!("{active_sub} 个子代理运行中"));
        }
        if active_bg > 0 {
            parts.push(format!("{active_bg} 项后台任务"));
        }
        let msg = parts.join(" · ");
        icons::spinner(
            frame,
            (col_x + 7.0, row.y + 14.0),
            4.0,
            icons::spin_turn(),
            p.accent,
            row,
        );
        ui_text_small(frame, app, col_x + 20.0, row, &msg, p.text_muted, row);
        frame.rect(
            Rect::new(row.x, row.bottom() - 1.0, row.w, 1.0),
            ui::soft_divider(p),
        );
    }
}
