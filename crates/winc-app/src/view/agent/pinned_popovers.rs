//! 【Winc Agent】【右上角悬浮状态详情浮窗】承接执行计划、内置 Worker（子代理 + 后台命令 + 并行线程）
//! 与长程目标（Goal）三类右上角胶囊展开后的详情卡片渲染与快捷控制。

use cpui_render::{Color, Frame, Rect};
use winc_agent::acp::{ThreadGoal, ThreadGoalStatus};
use winc_agent::transcript::format_duration;

use super::icons as agent_icons;
use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::subagent_view::{ChildViewHit, ResolvedChildTarget};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use winc_theme::{Palette, RADIUS_ROW};
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text_small};

/// 计算悬浮状态详情浮窗的水平起点：右侧留白充足时与胶囊左缘齐平（不遮挡正文列），
/// 右侧空间不足时回退至与胶囊右缘齐平并贴靠时间线右边界。
///
/// 参数:
/// - `timeline_rect`: 时间线可视区域
/// - `bar`: 顶部悬浮胶囊栏矩形
/// - `card_w`: 详情浮窗宽度
///
/// 返回:
/// - 浮窗左边界横坐标（已取整）
fn popover_card_x(timeline_rect: Rect, bar: Rect, card_w: f32) -> f32 {
    let max_x = (timeline_rect.right() - card_w - 10.0).max(timeline_rect.x + 10.0);
    if bar.x <= max_x {
        bar.x.max(timeline_rect.x + 10.0).round()
    } else {
        (bar.right() - card_w).max(timeline_rect.x + 10.0).round()
    }
}

/// 返回目标状态对应的中文展示标签与语义配色。
pub(super) fn goal_status_meta(p: &Palette, status: ThreadGoalStatus) -> (&'static str, Color) {
    match status {
        ThreadGoalStatus::Active => ("运行中", p.accent),
        ThreadGoalStatus::Sleeping => ("休眠待唤醒", p.text_muted),
        ThreadGoalStatus::Paused => ("已暂停", p.warning),
        ThreadGoalStatus::Blocked => ("已阻塞", p.warning),
        ThreadGoalStatus::UsageLimited => ("限流等待", p.warning),
        ThreadGoalStatus::BudgetLimited => ("预算耗尽", p.warning),
        ThreadGoalStatus::Complete => ("已完成", p.git_added),
    }
}

/// 在右上角胶囊栏正下方绘制展开的悬浮详情卡片（`0`=计划、`2`=Worker/子代理/后台、`3`=长程目标）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `timeline_rect`: 时间线可视区域
/// - `bar`: 顶部悬浮胶囊栏矩形
/// - `tab`: 激活的悬浮标签序号
pub(super) fn draw_hud_popover(
    app: &mut App,
    frame: &mut Frame<'_>,
    timeline_rect: Rect,
    bar: Rect,
    tab: u8,
) {
    if tab == 3 {
        draw_goal_popover(app, frame, timeline_rect, bar);
        return;
    }

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let worker_items = if tab == 2 {
        collect_live_workers(app)
    } else {
        Vec::new()
    };

    let row_count = match tab {
        0 => app.agent.transcript.latest_plan.len().min(8),
        _ => worker_items.len().min(8),
    };
    if row_count == 0 {
        return;
    }

    let card_w = 336.0_f32.min((timeline_rect.w - 24.0).max(180.0));
    let row_h = if tab == 2 { 26.0 } else { 24.0 };
    let max_h = (timeline_rect.h - 52.0).max(80.0);
    let base_h = 40.0 + row_count as f32 * row_h;
    // 【Winc Agent】【协作进度】空间紧张时优先保留原有任务数和详情入口
    let extra = worker_items.iter().take(row_count).filter(|r| r.note.is_some()).count();
    let notes = ((max_h - base_h) / 18.0).max(0.0) as usize;
    let card_h = (base_h + extra.min(notes) as f32 * 18.0).min(max_h);
    let card_x = popover_card_x(timeline_rect, bar, card_w);
    let card_y = (bar.bottom() + 6.0).round();
    let card = Rect::new(card_x, card_y, card_w, card_h);

    ui::draw_elevated_card(
        frame,
        card,
        ui::RADIUS_PANEL,
        ui::hairline(p),
        p.popup_bg,
        p.shadow,
        timeline_rect,
    );
    app.hits.agent.pinned_hud_card = Some(card);

    let active_running = worker_items.iter().filter(|i| i.animated || i.urgent).count();
    let title = match tab {
        0 => format!("执行计划 · {} 项", app.agent.transcript.latest_plan.len()),
        _ if active_running == 0 => {
            format!("Worker 与后台任务 · {}（全部已结束）", worker_items.len())
        }
        _ if active_running == worker_items.len() => {
            format!("运行中的 Worker 与后台任务 · {}", worker_items.len())
        }
        _ => format!(
            "Worker 与后台任务 · {active_running} 运行中 / {}",
            worker_items.len()
        ),
    };
    let head = Rect::new(card.x + 12.0, card.y + 6.0, card.w - 24.0, 20.0);
    ui_text_small(frame, app, head.x, head, &title, p.text_dim, card);
    frame.rect_clipped(
        Rect::new(card.x + 1.0, card.y + 29.0, card.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(p),
        card,
    );

    let mut y = card.y + 34.0;
    if tab == 0 {
        let items: Vec<(String, String)> = app
            .agent
            .transcript
            .latest_plan
            .iter()
            .take(8)
            .map(|i| (i.content.clone(), i.status.clone()))
            .collect();
        for (content, status) in &items {
            if y + row_h > card.bottom() - 4.0 {
                break;
            }
            let row = Rect::new(card.x + 10.0, y, card.w - 20.0, row_h);
            let cy = row.y + row.h / 2.0;
            let txt = truncate_end(frame, content, app.fonts.ui_small, (row.w - 22.0).max(20.0));
            match status.as_str() {
                "completed" => {
                    icons::done(frame, (row.x + 7.0, cy), p.git_added, card);
                    ui_text_small(frame, app, row.x + 20.0, row, &txt, p.text_dim, card);
                }
                "in_progress" => {
                    agent_icons::status_dot(frame, (row.x + 7.0, cy), 2.5, p.accent, card);
                    ui::draw_shimmer_text(app, frame, row.x + 20.0, row, &txt, p.text_dim, p.text, card);
                }
                _ => {
                    icons::checkbox(
                        frame,
                        (row.x + 7.0, cy),
                        None,
                        p.accent,
                        p.text_dim,
                        p.text_on_accent,
                        card,
                    );
                    ui_text_small(frame, app, row.x + 20.0, row, &txt, p.text_muted, card);
                }
            }
            y += row_h;
        }
        return;
    }

    // Worker / 子代理 / 后台命令 / 并行后台线程列表
    let mut remaining = notes;
    for item in worker_items.iter().take(8) {
        let note = item.note.as_deref().filter(|_| remaining > 0);
        let height = if note.is_some() { row_h + 18.0 } else { row_h };
        if y + height > card.bottom() - 4.0 {
            break;
        }
        let full = Rect::new(card.x + 6.0, y, card.w - 12.0, height - 2.0);
        let row = Rect::new(full.x, full.y, full.w, row_h - 2.0);
        let cy = row.y + row.h / 2.0;
        let hov = item.hit.is_some_and(|h| hover == Some(h));
        if hov {
            frame.rect_clipped(full, RADIUS_ROW, p.hover, card);
        }
        agent_icons::subagent_nodes(frame, (row.x + 10.0, cy), p.accent, card);

        let mut right_x = row.right() - 6.0;
        let mut view_pill_rect: Option<(Rect, AgentHit)> = None;
        if let Some(vhit) = item.view_hit {
            let action = if matches!(vhit, AgentHit::WorkerDetailOpen(_)) {
                "详情"
            } else {
                "视图"
            };
            let vw = ui::measure_pill_w(app, frame, action);
            let vhov = hover == Some(vhit);
            let vr = Rect::new(right_x - vw, row.y + (row.h - 18.0) / 2.0, vw, 18.0);
            let (vbg, vbd, vfg) = if vhov {
                (
                    ui::tinted_surface(p.popup_bg, p.accent, 0.22),
                    Some(p.accent.alpha(0.55)),
                    p.accent,
                )
            } else {
                (
                    ui::tinted_surface(p.popup_bg, p.accent, 0.10),
                    Some(p.accent.alpha(0.28)),
                    p.accent,
                )
            };
            let _ = ui::draw_pill_badge(app, frame, vr.x, cy, action, vbg, vbd, vfg, card);
            view_pill_rect = Some((vr, vhit));
            right_x -= vw + 6.0;
        } else if item.hit.is_some() {
            icons::chevron(
                frame,
                (right_x - 3.0, cy),
                4.6,
                Direction::Right,
                if hov { p.text_muted } else { p.text_dim },
                card,
            );
            right_x -= 12.0;
        }
        if !item.badge.is_empty() {
            let limit = (right_x - row.x - 78.0).max(32.0);
            let badge = truncate_end(frame, &item.badge, app.fonts.ui_small, limit - 14.0);
            let bw = ui::measure_pill_w(app, frame, &badge);
            let (bg, bd, fg) = if item.urgent {
                (
                    ui::tinted_surface(p.popup_bg, p.warning, 0.16),
                    Some(p.warning.alpha(0.36)),
                    p.warning,
                )
            } else {
                (ui::soft_surface(p), Some(ui::soft_divider(p)), p.text_dim)
            };
            ui::draw_pill_badge(app, frame, right_x - bw, cy, &badge, bg, bd, fg, card);
            right_x -= bw + 6.0;
        }
        let max_w = (right_x - (row.x + 22.0)).max(24.0);
        let txt = truncate_end(frame, &item.label, app.fonts.ui_small, max_w);
        if item.animated {
            ui::draw_shimmer_text(app, frame, row.x + 22.0, row, &txt, p.text_dim, p.text, card);
        } else {
            ui_text_small(frame, app, row.x + 22.0, row, &txt, p.text, card);
        }
        if let Some(note) = note {
            remaining -= 1;
            let line = Rect::new(row.x + 22.0, row.bottom() - 1.0, row.w - 28.0, 18.0);
            let shown = truncate_end(frame, note, app.fonts.ui_small, line.w);
            let ink = if item.urgent { p.warning } else { p.text_muted };
            ui_text_small(frame, app, line.x, line, &shown, ink, card);
        }
        if let Some(hit) = item.hit {
            app.hits.agent.push(full.intersect(timeline_rect), hit);
        }
        if let Some((vr, vhit)) = view_pill_rect {
            app.hits.agent.push(vr.intersect(timeline_rect), vhit);
        }
        y += height;
    }
}

/// 在右上角胶囊栏正下方绘制内置长程目标（Goal）详情浮窗及暂停/恢复/编辑/终止快捷操作。
fn draw_goal_popover(
    app: &mut App,
    frame: &mut Frame<'_>,
    timeline_rect: Rect,
    bar: Rect,
) {
    let Some(goal): Option<ThreadGoal> = app.agent.current_goal.clone() else {
        return;
    };
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let card_w = 344.0_f32.min((timeline_rect.w - 24.0).max(200.0));
    let obj_lines = wrap_text_lines(frame, goal.objective.trim(), app.fonts.ui_small, card_w - 24.0);
    let visible_obj = obj_lines.len().clamp(1, 3);
    let has_budget = goal.token_budget.is_some_and(|b| b > 0);
    let wake = if goal.status == ThreadGoalStatus::Sleeping {
        goal.wake_at.map(|at| {
            let (_, month, day, hour, minute, _) = crate::system::local_time_at(at.div_euclid(1000));
            format!("预计唤醒  {month:02}-{day:02} {hour:02}:{minute:02}（本地时间）")
        })
    } else {
        None
    };
    let reason = goal.wake_reason.as_deref().filter(|s| {
        goal.status == ThreadGoalStatus::Sleeping && !s.trim().is_empty()
    });
    let sleep_rows = [wake.as_deref(), reason];
    let rows_h = sleep_rows.iter().flatten().count() as f32 * 18.0;
    let reserve = if has_budget { 74.0 } else { 62.0 };
    let card_h = (35.0 + visible_obj as f32 * 17.0 + rows_h + reserve)
        .min((timeline_rect.h - 48.0).max(110.0));
    let card_x = popover_card_x(timeline_rect, bar, card_w);
    let card_y = (bar.bottom() + 6.0).round();
    let card = Rect::new(card_x, card_y, card_w, card_h);

    ui::draw_elevated_card(
        frame,
        card,
        ui::RADIUS_PANEL,
        ui::hairline(p),
        p.popup_bg,
        p.shadow,
        timeline_rect,
    );
    app.hits.agent.pinned_hud_card = Some(card);

    // 1. 头部：目标标题 + 语义状态徽标
    let (status_lbl, status_col) = goal_status_meta(p, goal.status);
    let head = Rect::new(card.x + 12.0, card.y + 6.0, card.w - 24.0, 20.0);
    ui_text_small(frame, app, head.x, head, "长程自治目标 (/goal)", p.text_dim, card);
    let sw = ui::measure_pill_w(app, frame, status_lbl);
    ui::draw_pill_badge(
        app,
        frame,
        head.right() - sw,
        head.y + 10.0,
        status_lbl,
        ui::tinted_surface(p.popup_bg, status_col, 0.14),
        Some(status_col.alpha(0.32)),
        status_col,
        card,
    );
    frame.rect_clipped(
        Rect::new(card.x + 1.0, card.y + 29.0, card.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(p),
        card,
    );

    // 2. 目标正文摘要（至多 3 行）
    let mut y = card.y + 35.0;
    for line in obj_lines.iter().take(3) {
        let row = Rect::new(card.x + 12.0, y, card.w - 24.0, 17.0);
        ui_text_small(frame, app, row.x, row, line, p.text, card);
        y += 17.0;
    }

    for text in sleep_rows.into_iter().flatten() {
        if y + 18.0 > card.bottom() - reserve {
            break;
        }
        let row = Rect::new(card.x + 12.0, y, card.w - 24.0, 18.0);
        let shown = truncate_end(frame, text, app.fonts.ui_small, row.w);
        ui_text_small(frame, app, row.x, row, &shown, p.text_muted, card);
        y += 18.0;
    }

    // 3. 用量统计与可选预算进度条
    y += 4.0;
    let stat_txt = if let Some(budget) = goal.token_budget.filter(|&b| b > 0) {
        let pct = ((goal.tokens_used as f64 / budget as f64) * 100.0).clamp(0.0, 100.0).round() as u32;
        format!(
            "已耗 {} / {} tokens ({pct}%) · {}s",
            winc_agent::transcript::format_short(goal.tokens_used),
            winc_agent::transcript::format_short(budget),
            goal.time_used_seconds
        )
    } else {
        format!(
            "已耗 {} tokens · {}s",
            winc_agent::transcript::format_short(goal.tokens_used),
            goal.time_used_seconds
        )
    };
    let stat_r = Rect::new(card.x + 12.0, y, card.w - 24.0, 16.0);
    let stat_shown = truncate_end(frame, &stat_txt, app.fonts.ui_small, stat_r.w);
    ui_text_small(frame, app, stat_r.x, stat_r, &stat_shown, p.text_dim, card);
    y += 18.0;

    if let Some(budget) = goal.token_budget.filter(|&b| b > 0) {
        let frac = (goal.tokens_used as f32 / budget as f32).clamp(0.0, 1.0);
        let bar_r = Rect::new(card.x + 12.0, y + 2.0, card.w - 24.0, 4.5);
        ui::draw_progress_bar(frame, bar_r, frac, ui::soft_surface(p), status_col, card);
    }

    // 4. 底部快捷控制按钮：暂停/恢复、编辑配置、终止目标（自适应字号防裁切）
    let btn_y = card.bottom() - 32.0;
    let btn_h = 24.0;
    let (toggle_hit, toggle_lbl) = if goal.status == ThreadGoalStatus::Paused {
        (AgentHit::GoalResume, "恢复")
    } else {
        (AgentHit::GoalPause, "暂停")
    };
    let btn_ws = ui::fit_inline_button_widths(
        &[
            ui::action_button_w(app, frame, "终止", 52.0),
            ui::action_button_w(app, frame, toggle_lbl, 52.0),
            ui::action_button_w(app, frame, "配置", 52.0),
        ],
        (card.w - 24.0).max(120.0),
        6.0,
        false,
    );
    let edit_r = Rect::new(card.right() - 12.0 - btn_ws[2], btn_y, btn_ws[2], btn_h);
    draw_action_button(
        app,
        frame,
        edit_r,
        "配置",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::HeaderGoal),
    );
    app.hits.agent.push(edit_r.intersect(timeline_rect), AgentHit::HeaderGoal);

    let toggle_r = Rect::new(edit_r.x - 6.0 - btn_ws[1], btn_y, btn_ws[1], btn_h);
    draw_action_button(
        app,
        frame,
        toggle_r,
        toggle_lbl,
        ButtonRole::Normal,
        !goal.status.is_terminal(),
        hover == Some(toggle_hit),
    );
    if !goal.status.is_terminal() {
        app.hits.agent.push(toggle_r.intersect(timeline_rect), toggle_hit);
    }

    let stop_r = Rect::new(card.x + 12.0, btn_y, btn_ws[0], btn_h);
    draw_action_button(
        app,
        frame,
        stop_r,
        "终止",
        ButtonRole::Destructive,
        true,
        hover == Some(AgentHit::GoalStop),
    );
    app.hits.agent.push(stop_r.intersect(timeline_rect), AgentHit::GoalStop);
}

/// 运行中 Worker / 子代理 / 后台命令 / 并行标签的统一展示条目。
struct LiveWorkerRow {
    label: String,
    badge: String,
    note: Option<String>,
    urgent: bool,
    animated: bool,
    hit: Option<AgentHit>,
    view_hit: Option<AgentHit>,
}

/// 汇总当前全部活跃 Worker（统一 `WorkerRuntime` 托管 Worker、子代理、内置后台任务及并行标签）。
fn collect_live_workers(app: &App) -> Vec<LiveWorkerRow> {
    let mut out = Vec::new();
    for (idx, w) in app.agent.managed_workers.iter().enumerate() {
        let backend_lbl = winc_agent::backend_display_badge(&w.summary.acp);
        let status_lbl = if w.pending_permission.is_some() {
            "待审批"
        } else {
            match w.summary.status.as_str() {
                "starting" => "启动中",
                "running" => "运行中",
                "waiting_permission" => "待审批",
                "completed" => "已完成",
                "idle" => "空闲",
                "blocked" => "已阻塞",
                "disconnected" => "连接中断",
                "cancelled" => "已取消",
                "error" => "失败",
                other => other,
            }
        };
        let files_suffix = if w.summary.changed_files.is_empty() {
            String::new()
        } else {
            format!(" · {}改动", w.summary.changed_files.len())
        };
        let label = match w.summary.role.as_deref() {
            Some(role) if !role.is_empty() => format!("{} ({role})", w.summary.name),
            _ => w.summary.name.clone(),
        };
        out.push(LiveWorkerRow {
            label,
            badge: format!("{status_lbl} · {backend_lbl}{files_suffix}"),
            note: w.summary.progress.clone(),
            urgent: w.pending_permission.is_some() || w.summary.status == "waiting_permission",
            animated: w.busy && w.pending_permission.is_none(),
            hit: Some(AgentHit::ChildView(ChildViewHit::OpenWorker(idx))),
            view_hit: Some(AgentHit::WorkerDetailOpen(idx)),
        });
    }
    for agent in &app.agent.subagents.agents {
        let resolved = app.resolve_subagent_view_source(agent.entry_id);
        // 已归入托管 Worker 列表的子代理不再重复展示
        if matches!(resolved, Some(ResolvedChildTarget::Worker(_))) {
            continue;
        }
        let inspectable = matches!(resolved, Some(ResolvedChildTarget::LocalSubagent(_)));
        let running = !agent.phase.finished();
        if !running && !inspectable {
            continue;
        }
        let open_hit = AgentHit::ChildView(ChildViewHit::OpenSubagent(agent.entry_id));
        out.push(LiveWorkerRow {
            label: agent.headline_styled(winc_agent::transcript::ToolLabelStyle::Zh),
            note: None,
            badge: if running {
                "子代理".into()
            } else {
                "子代理 · 已完成".into()
            },
            urgent: false,
            animated: running,
            hit: Some(if inspectable {
                open_hit
            } else {
                AgentHit::ToolToggle(agent.entry_id)
            }),
            view_hit: inspectable.then_some(open_hit),
        });
    }
    for task in app.agent.background.running_tasks() {
        out.push(LiveWorkerRow {
            label: task.label.clone(),
            note: None,
            badge: format!("后台 {}", format_duration(task.elapsed())),
            urgent: false,
            animated: true,
            hit: Some(AgentHit::ToolToggle(task.entry_id)),
            view_hit: None,
        });
    }
    for (idx, tab) in app.agent_open_tabs().into_iter().enumerate() {
        let is_live = matches!(
            tab.status,
            crate::app::agent::sessions::ThreadStatusKind::Running
                | crate::app::agent::sessions::ThreadStatusKind::WaitingInput
        );
        if !tab.is_active && !tab.is_child() && is_live {
            let b = winc_agent::backend_display_badge(&tab.backend);
            let waiting = tab.status == crate::app::agent::sessions::ThreadStatusKind::WaitingInput;
            let badge = if waiting {
                format!("待确认 · {b}")
            } else {
                format!("标签 · {b}")
            };
            out.push(LiveWorkerRow {
                label: tab.title,
                note: None,
                badge,
                urgent: waiting,
                animated: !waiting,
                hit: Some(AgentHit::AgentTab(idx)),
                view_hit: None,
            });
        }
    }
    out
}
