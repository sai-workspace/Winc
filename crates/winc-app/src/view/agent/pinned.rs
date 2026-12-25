//! 【Winc Agent】【右上角悬浮状态面板】将执行计划、本轮改动文件与运行中子代理/后台任务收敛至
//! 时间线右上角的紧凑悬浮胶囊栏，点击任意胶囊在正下方展开悬浮详情卡片，零占用对话区垂直空间。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::pinned_popovers::{draw_hud_popover, goal_status_meta};
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use winc_theme::RADIUS_ROW;
use crate::view::{truncate_end, ui_text_small};

/// 悬浮胶囊条目描述。
struct HudChip {
    tab: u8,
    hit: AgentHit,
    width: f32,
    label: String,
}

/// 统计当前全部 Worker 数量 `(托管Worker总数, 托管待审数, 子代理, 内置后台命令, 后台并行标签)`。
fn count_live_workers(app: &App) -> (usize, usize, usize, usize, usize) {
    let managed = app.agent.managed_workers.len();
    let managed_perm = app
        .agent
        .managed_workers
        .iter()
        .filter(|w| w.pending_permission.is_some())
        .count();
    let active_sub = app
        .agent
        .subagents
        .agents
        .iter()
        .filter(|a| {
            let res = app.resolve_subagent_view_source(a.entry_id);
            if matches!(
                res,
                Some(crate::app::agent::subagent_view::ResolvedChildTarget::Worker(_))
            ) {
                return false;
            }
            !a.phase.finished() || res.is_some()
        })
        .count();
    let active_bg = app.agent.background.running_tasks().len();
    let active_tabs = app
        .agent
        .parallel_sessions
        .values()
        .filter(|s| s.busy || s.permission.is_some() || s.elicitation.is_some())
        .count();
    (managed, managed_perm, active_sub, active_bg, active_tabs)
}

/// 判断当前时间线右上角是否需要展示悬浮状态胶囊栏（覆盖长程目标 Goal、执行计划与运行中 Worker/后台任务）。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - 存在长程目标、执行计划或运行中 Worker/子代理/后台任务时返回 `true`
pub(super) fn has_floating_hud(app: &App) -> bool {
    let (managed, _, sub, bg, tabs) = count_live_workers(app);
    app.agent.current_goal.is_some()
        || !app.agent.transcript.latest_plan.is_empty()
        || (managed + sub + bg + tabs) > 0
}

/// 在时间线 `timeline_rect` 右上角绘制紧凑悬浮状态胶囊条及可展开详情浮窗。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `timeline_rect`: 主对话时间线矩形
pub(super) fn draw_floating_hud(app: &mut App, frame: &mut Frame<'_>, timeline_rect: Rect) {
    app.hits.agent.pinned_hud_card = None;
    if timeline_rect.w < 160.0 || timeline_rect.h < 64.0 {
        return;
    }

    let has_goal = app.agent.current_goal.is_some();
    let plan_total = app.agent.transcript.latest_plan.len();
    let plan_done = app
        .agent
        .transcript
        .latest_plan
        .iter()
        .filter(|it| it.status == "completed")
        .count();
    let plan_in_progress = app
        .agent
        .transcript
        .latest_plan
        .iter()
        .any(|it| it.status == "in_progress");
    let (managed_total, managed_perm, active_sub, active_bg, active_tabs) = count_live_workers(app);
    let live_count = managed_total + active_sub + active_bg + active_tabs;

    if !has_goal && plan_total == 0 && live_count == 0 {
        app.agent.pinned_hud_tab = None;
        return;
    }

    let active_tab = app
        .agent
        .pinned_hud_tab
        .filter(|&t| {
            (t == 0 && plan_total > 0) || (t == 2 && live_count > 0) || (t == 3 && has_goal)
        })
        .or(if app.agent.plan_expanded && plan_total > 0 {
            Some(0)
        } else {
            None
        });

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let font = Font::ui(app.fonts.ui_small);

    // 1. 组装右上角胶囊栏各项宽度（Goal / 执行计划 / 内置 Worker 与后台任务）
    let mut chips: Vec<HudChip> = Vec::with_capacity(3);
    if let Some(goal) = &app.agent.current_goal {
        let (st_lbl, _) = goal_status_meta(p, goal.status);
        let lbl = if let Some(budget) = goal.token_budget.filter(|&b| b > 0) {
            let pct = ((goal.tokens_used as f64 / budget as f64) * 100.0)
                .clamp(0.0, 100.0)
                .round() as u32;
            format!("目标 · {st_lbl} {pct}%")
        } else {
            format!("目标 · {st_lbl}")
        };
        let w = frame.measure(font, &lbl) + 28.0;
        chips.push(HudChip {
            tab: 3,
            hit: AgentHit::PinnedHudTab(3),
            width: w,
            label: lbl,
        });
    }
    if plan_total > 0 {
        let lbl = format!("计划 {plan_done}/{plan_total}");
        let w = frame.measure(font, &lbl) + 28.0;
        chips.push(HudChip {
            tab: 0,
            hit: AgentHit::TogglePlan,
            width: w,
            label: lbl,
        });
    }
    if live_count > 0 {
        let managed_running = app.agent.managed_workers.iter().filter(|w| w.busy).count();
        let lbl = if managed_perm > 0 {
            format!("{live_count} Worker · {managed_perm} 待审")
        } else if managed_total > 0 && managed_running == 0 && active_sub == 0 && active_bg == 0 && active_tabs == 0 {
            format!("{managed_total} Worker")
        } else if active_sub > 0 && managed_total == 0 && active_bg == 0 && active_tabs == 0 {
            format!("{active_sub} 子代理")
        } else if active_bg > 0 && managed_total == 0 && active_sub == 0 && active_tabs == 0 {
            format!("{active_bg} 后台 Worker")
        } else {
            format!("{live_count} Worker 运行中")
        };
        let w = frame.measure(font, &lbl) + 26.0;
        chips.push(HudChip {
            tab: 2,
            hit: AgentHit::PinnedHudTab(2),
            width: w,
            label: lbl,
        });
    }

    // 1.5 宽屏下将悬浮 HUD 收拢在居中正文阅读列右侧留白（`col_right + 14px`），避免飘在窗口最右侧且不遮挡正文；
    //     若右侧留白不足以容纳全部胶囊，则平滑贴靠时间线右缘并在与吸顶条水平重叠时自动下移避让
    let (col_x, content_w) = super::timeline::column_span_for_timeline(app, timeline_rect);
    let col_right = (col_x + content_w).round();
    let max_bar_w = (timeline_rect.w - 20.0).max(120.0);
    let mut total_w = 8.0_f32;
    let mut visible_chips = 0usize;
    for chip in &chips {
        let sep = if visible_chips > 0 { 5.0 } else { 0.0 };
        if total_w + sep + chip.width <= max_bar_w || visible_chips == 0 {
            total_w += sep + chip.width;
            visible_chips += 1;
        } else {
            break;
        }
    }
    let bar_w = total_w.min(max_bar_w);
    let bar_h = 28.0;
    let gutter_gap = 14.0;
    let max_bar_x = (timeline_rect.right() - bar_w - 10.0).max(timeline_rect.x + 10.0);
    let bar_x = (col_right + gutter_gap).min(max_bar_x).round();
    let sticky_offset = app.hits.agent.sticky_prompt_height;
    let overlaps_sticky_horizontally = bar_x < col_right + 6.0;
    let hud_top_gap = if sticky_offset > 0.0 && overlaps_sticky_horizontally {
        sticky_offset + 8.0
    } else {
        8.0
    };
    let bar = Rect::new(
        bar_x,
        (timeline_rect.y + hud_top_gap).round(),
        bar_w,
        bar_h,
    );

    // 2. 绘制悬浮外框胶囊（柔和投影 + 1px 细描边）
    ui::draw_elevated_card(
        frame,
        bar,
        bar_h / 2.0,
        ui::hairline(p),
        ui::elevated_surface(p),
        p.shadow,
        timeline_rect,
    );

    let mut cx = bar.x + 4.0;
    for (idx, chip) in chips.iter().take(visible_chips).enumerate() {
        if idx > 0 {
            frame.rect_clipped(
                Rect::new(cx + 1.0, bar.y + 7.0, 1.0, bar.h - 14.0),
                0.0,
                ui::soft_divider(p),
                bar,
            );
            cx += 5.0;
        }
        let avail = (bar.right() - 4.0 - cx).max(20.0);
        let cw = chip.width.min(avail);
        let r = Rect::new(cx, bar.y + 3.0, cw, bar.h - 6.0);
        let is_open = active_tab == Some(chip.tab);
        let hovered = hover == Some(chip.hit);
        if is_open {
            frame.rect_clipped(r, r.h / 2.0, ui::neutral_selected(p, ui::elevated_surface(p)), bar);
            if hovered {
                frame.rect_clipped(r, r.h / 2.0, p.hover, bar);
            }
        } else if hovered {
            frame.rect_clipped(r, r.h / 2.0, p.hover, bar);
        }
        let rcy = r.y + r.h / 2.0;
        match chip.tab {
            3 => {
                let goal_col = app
                    .agent
                    .current_goal
                    .as_ref()
                    .map(|g| goal_status_meta(p, g.status).1)
                    .unwrap_or(p.accent);
                agent_icons::goal_target(frame, (r.x + 11.0, rcy), goal_col, r);
                let txt = truncate_end(frame, &chip.label, app.fonts.ui_small, (r.w - 22.0).max(12.0));
                if app
                    .agent
                    .current_goal
                    .as_ref()
                    .is_some_and(|g| g.status.is_active())
                {
                    ui::draw_shimmer_text(app, frame, r.x + 21.0, r, &txt, p.text_dim, p.text, r);
                } else {
                    ui_text_small(
                        frame,
                        app,
                        r.x + 21.0,
                        r,
                        &txt,
                        if is_open || hovered { p.text } else { p.text_muted },
                        r,
                    );
                }
            }
            0 => {
                let frac = (plan_done as f32 / plan_total.max(1) as f32).clamp(0.05, 1.0);
                let all_done = plan_total > 0 && plan_done == plan_total;
                // 1. 【Winc Agent】【悬浮 HUD】收起态按计划状态区分图标与配色：全部完成、进行中、尚未开始
                if all_done {
                    icons::done(frame, (r.x + 11.0, rcy), p.git_added, r);
                } else {
                    let ring_col = if plan_in_progress {
                        p.accent
                    } else {
                        p.text_dim
                    };
                    icons::progress_ring(
                        frame,
                        (r.x + 11.0, rcy),
                        frac,
                        ring_col,
                        ui::hairline(p),
                        r,
                    );
                }
                let txt = truncate_end(frame, &chip.label, app.fonts.ui_small, (r.w - 22.0).max(12.0));
                let text_col = if is_open || hovered {
                    p.text
                } else if all_done {
                    p.git_added
                } else if plan_in_progress {
                    p.accent
                } else {
                    p.text_muted
                };
                ui_text_small(
                    frame,
                    app,
                    r.x + 21.0,
                    r,
                    &txt,
                    text_col,
                    r,
                );
            }
            _ => {
                agent_icons::subagent_nodes(frame, (r.x + 11.0, rcy), p.accent, r);
                let txt = truncate_end(frame, &chip.label, app.fonts.ui_small, (r.w - 22.0).max(12.0));
                ui::draw_shimmer_text(app, frame, r.x + 21.0, r, &txt, p.text_dim, p.text, r);
            }
        }
        app.hits.agent.push(r.intersect(timeline_rect), chip.hit);
        cx += cw;
    }

    // 3. 若有激活标签，则在胶囊栏正下方绘制悬浮详情面板
    let Some(tab) = active_tab else {
        return;
    };
    draw_hud_popover(app, frame, timeline_rect, bar, tab);
}

/// 估算时间线内联计划更新行的逻辑高度（默认单行 28px，点击展开后显示全量步骤清单）。
pub(super) fn measure_inline_plan_height(
    app: &App,
    entry_id: u64,
    items: &[winc_agent::acp::PlanItem],
) -> f32 {
    if app.agent.expanded_plans.contains(&entry_id) {
        30.0 + items.len().min(8) as f32 * 21.0 + 6.0
    } else {
        28.0
    }
}

/// 比较前后计划快照，定位本轮实际发生变更或当前推进的那一项任务步骤。
fn pick_updated_plan_item<'a>(
    items: &'a [winc_agent::acp::PlanItem],
    prev: Option<&'a [winc_agent::acp::PlanItem]>,
) -> Option<(&'static str, &'a winc_agent::acp::PlanItem)> {
    if items.is_empty() {
        return None;
    }
    if let Some(old) = prev {
        // 1. 优先展示本轮刚切换为「进行中」的项
        for item in items {
            if item.status.eq_ignore_ascii_case("in_progress")
                && !old.iter().any(|o| {
                    o.content == item.content && o.status.eq_ignore_ascii_case("in_progress")
                })
            {
                return Some(("进行中", item));
            }
        }
        // 2. 其次展示本轮刚标记为「已完成」的项
        for item in items.iter().rev() {
            if item.status.eq_ignore_ascii_case("completed")
                && !old.iter().any(|o| {
                    o.content == item.content && o.status.eq_ignore_ascii_case("completed")
                })
            {
                return Some(("已完成", item));
            }
        }
        // 3. 再次展示新增或状态有变化的首项
        for item in items {
            if !old
                .iter()
                .any(|o| o.content == item.content && o.status == item.status)
            {
                let verb = if item.status.eq_ignore_ascii_case("completed") {
                    "已完成"
                } else if item.status.eq_ignore_ascii_case("in_progress") {
                    "进行中"
                } else {
                    "新增步骤"
                };
                return Some((verb, item));
            }
        }
    }
    // 4. 首次创建计划或无增量差异时，展示当前进行中或首条待办项
    if let Some(ip) = items
        .iter()
        .find(|i| i.status.eq_ignore_ascii_case("in_progress"))
    {
        return Some(("进行中", ip));
    }
    if let Some(pend) = items
        .iter()
        .find(|i| !i.status.eq_ignore_ascii_case("completed"))
    {
        return Some(("计划步骤", pend));
    }
    items.last().map(|it| ("已完成", it))
}

/// 绘制内联任务步骤更新行（默认仅展示发生更新的单一项，避免重复刷屏；点击可展开查看全量步骤）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_inline_plan(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    items: &[winc_agent::acp::PlanItem],
    prev_items: Option<&[winc_agent::acp::PlanItem]>,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::PlanEntryToggle(entry_id);
    let expanded = app.agent.expanded_plans.contains(&entry_id);
    let done = items
        .iter()
        .filter(|i| i.status.eq_ignore_ascii_case("completed"))
        .count();
    let total = items.len();
    let progress = format!("{done}/{total}");

    if !expanded {
        // 1. 默认紧凑单行：仅展示本轮更新的那一项 + 右侧进度比 + 折叠箭头
        let hovered = hover == Some(hit);
        let bg = if hovered {
            ui::hover_over(ui::soft_surface(p), p)
        } else {
            ui::soft_surface(p)
        };
        let edge = if hovered {
            ui::hairline(p)
        } else {
            ui::soft_divider(p)
        };
        ui::draw_bordered_card(frame, rect, RADIUS_ROW + 2.0, edge, bg, clip);
        let cy = rect.y + rect.h / 2.0;

        let font = Font::ui(app.fonts.ui_small);
        let prog_w = frame.measure(font, &progress);
        let chev_x = rect.right() - 10.0;
        let prog_x = chev_x - 10.0 - prog_w;
        ui_text_small(frame, app, prog_x, rect, &progress, p.text_dim, clip);
        icons::chevron(
            frame,
            (chev_x, cy + 0.5),
            4.8,
            Direction::Right,
            if hovered { p.text_muted } else { p.text_dim },
            clip,
        );

        if let Some((verb, item)) = pick_updated_plan_item(items, prev_items) {
            if item.status.eq_ignore_ascii_case("completed") {
                icons::done(frame, (rect.x + 12.0, cy), p.git_added, clip);
            } else if item.status.eq_ignore_ascii_case("in_progress") {
                agent_icons::status_dot(frame, (rect.x + 12.0, cy), 3.0, p.accent, clip);
            } else {
                icons::checkbox(
                    frame,
                    (rect.x + 12.0, cy),
                    None,
                    p.accent,
                    p.text_dim,
                    p.text_on_accent,
                    clip,
                );
            }
            let summary = format!("{verb}：{}", item.content.trim());
            let max_w = (prog_x - 10.0 - (rect.x + 24.0)).max(20.0);
            let txt = truncate_end(frame, &summary, app.fonts.ui_small, max_w);
            let ink = if item.status.eq_ignore_ascii_case("in_progress") {
                p.text
            } else {
                p.text_muted
            };
            ui_text_small(frame, app, rect.x + 24.0, rect, &txt, ink, clip);
        } else {
            ui_text_small(frame, app, rect.x + 12.0, rect, "任务计划已更新", p.text_muted, clip);
        }
        app.hits.agent.push(rect.intersect(clip), hit);
        return;
    }

    // 2. 点击展开后展示该快照下的完整步骤清单
    ui::draw_bordered_card(
        frame,
        rect,
        ui::RADIUS_SURFACE,
        ui::hairline(p),
        ui::elevated_surface(p),
        clip,
    );
    let head = Rect::new(rect.x + 2.0, rect.y + 2.0, (rect.w - 4.0).max(20.0), 24.0);
    let head_hov = hover == Some(hit);
    if head_hov {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let hcy = head.y + head.h / 2.0;
    ui_text_small(
        frame,
        app,
        head.x + 10.0,
        head,
        &format!("任务步骤 · {progress}"),
        p.text_muted,
        clip,
    );
    icons::chevron(
        frame,
        (head.right() - 10.0, hcy + 0.5),
        4.8,
        Direction::Down,
        if head_hov { p.text_muted } else { p.text_dim },
        clip,
    );
    app.hits.agent.push(head.intersect(clip), hit);

    let mut y = rect.y + 28.0;
    for item in items.iter().take(8) {
        let row = Rect::new(rect.x + 12.0, y, (rect.w - 24.0).max(20.0), 20.0);
        let cy = row.y + row.h / 2.0;
        if item.status.eq_ignore_ascii_case("completed") {
            icons::done(frame, (row.x + 6.0, cy), p.git_added, clip);
        } else if item.status.eq_ignore_ascii_case("in_progress") {
            agent_icons::status_dot(frame, (row.x + 6.0, cy), 2.8, p.accent, clip);
        } else {
            icons::checkbox(
                frame,
                (row.x + 6.0, cy),
                None,
                p.accent,
                p.text_dim,
                p.text_on_accent,
                clip,
            );
        }
        let txt = truncate_end(
            frame,
            &item.content,
            app.fonts.ui_small,
            (row.w - 20.0).max(20.0),
        );
        ui_text_small(frame, app, row.x + 18.0, row, &txt, p.text_muted, clip);
        y += 21.0;
    }
}
