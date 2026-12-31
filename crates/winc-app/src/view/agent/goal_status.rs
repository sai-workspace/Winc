//! 【Winc Agent】【目标摘要】时间线与表单共用目标状态、用量、轮次和允许的操作。

use std::time::Instant;

use cpui_render::{Color, Frame, Rect};
use winc_agent::acp::{ThreadGoal, ThreadGoalStatus as Status};
use winc_agent::kernel::goal::{display, persistent};
use winc_agent::transcript::format_short;
use winc_theme::Palette;

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text_small};

/// 【Winc Agent】【持续模式】仅从 app 当前内置会话的已确认配置读取开关。
pub(super) fn persistent_on(app: &App) -> bool {
    app.active_agent_is_builtin() && persistent::enabled(&app.agent.config_options)
}

/// 【Winc Agent】【目标执行】从 app 提取真正执行中的回合起点，计划模式及历史回放不补算时间。
pub(super) fn started(app: &App) -> Option<Instant> {
    app.agent.transcript.turn_started.filter(|_| {
        !app.agent.connecting
            && app.agent.current_mode != "plan"
            && (app.agent.busy || app.agent.async_turn_last_event.is_some())
    })
}

/// 【Winc Agent】【阶段】按 app 的工作模式区分 goal 正在执行、暂时等待和计划模式。
fn stage(app: &App, goal: &ThreadGoal) -> &'static str {
    if !goal.status.is_active() || started(app).is_some() {
        display::status_label(goal, false)
    } else if app.agent.current_mode == "plan" {
        "计划模式"
    } else {
        "等待执行"
    }
}

/// 【Winc Agent】【目标计时】根据 app 正在执行的回合和 goal 最近一次快照计算有效耗时。
fn elapsed(app: &App, goal: &ThreadGoal) -> String {
    display::elapsed(display::live_seconds(
        goal,
        app.agent.goal_observed,
        started(app),
        Instant::now(),
    ))
}

/// 【Winc Agent】【目标配色】按状态 status 从主题 p 选择强调色，不用颜色单独传达状态。
pub(super) fn color(p: &Palette, status: Status) -> Color {
    match status {
        Status::Active => p.accent,
        Status::Complete => p.git_added,
        Status::Sleeping => p.text_muted,
        _ => p.warning,
    }
}

/// 【Winc Agent】【目标胶囊】按 app 会话状态和紧凑布局 compact 返回状态与首要指标。
pub(super) fn chip(app: &App, compact: bool) -> String {
    let Some(goal) = &app.agent.current_goal else {
        return if app.agent.current_mode == "plan" {
            "持续 · 计划模式"
        } else {
            "持续 · 待命"
        }
        .into();
    };
    let title = if persistent_on(app) {
        "持续"
    } else {
        "目标"
    };
    let stage = stage(app, goal);
    let value =
        display::budget_percent(goal).map_or_else(|| elapsed(app, goal), |pct| format!("{pct}%"));
    let c = goal.continuation;
    if compact {
        format!("{title} · {stage} {value}")
    } else if let Some(limit) = c.max_turns {
        format!("{title} · {stage}  {}/{limit} 轮 · {value}", c.run_turns)
    } else {
        format!("{title} · {stage}  {value}")
    }
}

/// 【Winc Agent】【目标统计】返回 app 中 goal 的用量与有效耗时，预算占比截断至 100%。
fn usage(app: &App, goal: &ThreadGoal) -> String {
    let used = format_short(goal.tokens_used);
    let time = elapsed(app, goal);
    if let Some((budget, pct)) = goal.token_budget.zip(display::budget_percent(goal)) {
        format!("{used} / {} Token · {pct}% · {time}", format_short(budget))
    } else {
        format!("{used} Token · {time}")
    }
}

/// 【Winc Agent】【轮次】按 goal 返回累计自动轮次及本次恢复后的连续轮次。
pub(super) fn rounds(goal: &ThreadGoal) -> String {
    let c = goal.continuation;
    let limit = c.max_turns.map(|n| format!("/{n}")).unwrap_or_default();
    format!("累计 {} 轮 · 本次 {}{limit} 轮", c.round, c.run_turns)
}

/// 【Winc Agent】【单行展示】在 app 的 frame 中绘制适配 row 宽度的 text，使用 ink 指定的颜色。
pub(super) fn line(app: &App, frame: &mut Frame<'_>, row: Rect, text: &str, ink: Color) {
    let shown = truncate_end(frame, text, app.fonts.ui_small, row.w.max(1.0));
    ui_text_small(frame, app, row.x, row, &shown, ink, row);
}

/// 【Winc Agent】【目标状态】按 app 的 goal 数据在 frame 的 rect 内绘制阶段、用量和可选进度条。
pub(super) fn summary(app: &App, frame: &mut Frame<'_>, rect: Rect, goal: &ThreadGoal) {
    let p = &*app.palette;
    let ink = color(p, goal.status);
    let right = ui::draw_pill_badge(
        app,
        frame,
        rect.x,
        rect.y + 10.0,
        stage(app, goal),
        ui::tinted_surface(p.popup_bg, ink, 0.12),
        None,
        ink,
        rect,
    );
    let x = right + 8.0;
    let stats = if rect.h >= 40.0 {
        Rect::new(rect.x, rect.y + 20.0, rect.w, 20.0)
    } else {
        Rect::new(x, rect.y, (rect.right() - x).max(1.0), 20.0)
    };
    line(app, frame, stats, &usage(app, goal), p.text_muted);
    if rect.h >= 28.0
        && let Some(pct) = display::budget_percent(goal)
    {
        let bar = Rect::new(rect.x, rect.bottom() - 4.0, rect.w, 4.0);
        ui::draw_progress_bar(
            frame,
            bar,
            f32::from(pct) / 100.0,
            ui::soft_divider(p),
            if pct >= 85 { p.warning } else { p.accent },
            rect,
        );
    }
}

/// 【Winc Agent】【目标操作】按状态 status 返回可用的暂停或恢复按钮，终态不提供切换。
pub(super) fn toggle(status: Status) -> Option<(AgentHit, &'static str)> {
    display::toggle(status).map(|next| {
        if next.is_active() {
            (
                AgentHit::GoalResume,
                if status == Status::Sleeping {
                    "唤醒"
                } else {
                    "恢复"
                },
            )
        } else {
            (AgentHit::GoalPause, "暂停")
        }
    })
}

/// 【Winc Agent】【操作布局】在 app 当前 frame 的 row 内按 actions 自适应按钮宽度，绘制与命中共用坐标。
pub(super) fn actions(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    actions: &[(AgentHit, &str)],
) {
    let natural: Vec<_> = actions
        .iter()
        .map(|(_, s)| ui::action_button_w(app, frame, s, 60.0))
        .collect();
    let widths = ui::fit_inline_button_widths(&natural, row.w, 6.0, false);
    let mut x = row.right();
    for ((hit, label), w) in actions.iter().zip(widths).rev() {
        let r = Rect::new(x - w, row.y, w, row.h);
        let role = match hit {
            AgentHit::GoalStop | AgentHit::GoalConfirm => ButtonRole::Destructive,
            AgentHit::HeaderGoal | AgentHit::GoalStart | AgentHit::GoalBack => ButtonRole::Primary,
            _ => ButtonRole::Normal,
        };
        draw_action_button(
            app,
            frame,
            r,
            label,
            role,
            true,
            app.pointer.hover == Hover::Agent(*hit),
        );
        app.hits.agent.push(r, *hit);
        x = r.x - 6.0;
    }
}
