//! 【Winc Agent】【右上角悬浮状态面板】将执行计划、本轮改动文件与运行中子代理/后台任务收敛至
//! 时间线右上角的紧凑悬浮胶囊栏，点击任意胶囊在正下方展开悬浮详情卡片，零占用对话区垂直空间。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{draw_file_icon, ellipsize, truncate_end, ui_text_small};

/// 悬浮胶囊条目描述。
struct HudChip {
    tab: u8,
    hit: AgentHit,
    width: f32,
    label: String,
    extra: Option<(usize, usize)>,
}

/// 判断当前时间线右上角是否需要展示悬浮状态胶囊栏（供时间线预留安全顶部留白，避免遮挡首条消息气泡）。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - 存在执行计划、本轮改动文件或运行中子代理/后台任务时返回 `true`
pub(super) fn has_floating_hud(app: &App) -> bool {
    !app.agent.transcript.latest_plan.is_empty()
        || !app.agent.changed_files.is_empty()
        || app
            .agent
            .subagents
            .agents
            .iter()
            .any(|a| !a.phase.finished())
        || !app.agent.background.running_tasks().is_empty()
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

    let plan_total = app.agent.transcript.latest_plan.len();
    let plan_done = app
        .agent
        .transcript
        .latest_plan
        .iter()
        .filter(|it| it.status == "completed")
        .count();
    let file_count = app.agent.changed_files.len();
    let active_sub = app
        .agent
        .subagents
        .agents
        .iter()
        .filter(|a| !a.phase.finished())
        .count();
    let active_bg = app.agent.background.running_tasks().len();
    let live_count = active_sub + active_bg;

    if plan_total == 0 && file_count == 0 && live_count == 0 {
        app.agent.pinned_hud_tab = None;
        return;
    }

    // 同步历史字段 `plan_expanded` / `files_strip_expanded` 到统一激活标签
    let active_tab = app.agent.pinned_hud_tab.or(
        if app.agent.plan_expanded && plan_total > 0 {
            Some(0)
        } else if app.agent.files_strip_expanded && file_count > 0 {
            Some(1)
        } else {
            None
        },
    );

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let font = Font::ui(app.fonts.ui_small);

    // 1. 组装右上角胶囊栏各项宽度
    let mut chips: Vec<HudChip> = Vec::with_capacity(3);
    if plan_total > 0 {
        let lbl = format!("计划 {plan_done}/{plan_total}");
        let w = frame.measure(font, &lbl) + 28.0;
        chips.push(HudChip {
            tab: 0,
            hit: AgentHit::TogglePlan,
            width: w,
            label: lbl,
            extra: None,
        });
    }
    if file_count > 0 {
        let (add, rem) = ui::sum_diff_stats(&app.agent.changed_files);
        let lbl = format!("{file_count} 文件");
        let add_txt = format!("+{add}");
        let rem_txt = format!("-{rem}");
        let counts_w = frame.measure(font, &add_txt) + frame.measure(font, &rem_txt) + 10.0;
        let w = frame.measure(font, &lbl) + counts_w + 30.0;
        chips.push(HudChip {
            tab: 1,
            hit: AgentHit::ToggleFilesStrip,
            width: w,
            label: lbl,
            extra: Some((add, rem)),
        });
    }
    if live_count > 0 {
        let lbl = if active_sub > 0 && active_bg > 0 {
            format!("{active_sub} 子代理 · {active_bg} 后台")
        } else if active_sub > 0 {
            format!("{active_sub} 子代理")
        } else {
            format!("{active_bg} 后台任务")
        };
        let w = frame.measure(font, &lbl) + 26.0;
        chips.push(HudChip {
            tab: 2,
            hit: AgentHit::PinnedHudTab(2),
            width: w,
            label: lbl,
            extra: None,
        });
    }

    let max_bar_w = (timeline_rect.w - 28.0).max(120.0);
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
    let bar = Rect::new(
        (timeline_rect.right() - bar_w - 14.0).max(timeline_rect.x + 10.0).round(),
        (timeline_rect.y + 10.0).round(),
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
        } else if hovered {
            frame.rect_clipped(r, r.h / 2.0, p.hover, bar);
        }
        let rcy = r.y + r.h / 2.0;
        match chip.tab {
            0 => {
                let frac = (plan_done as f32 / plan_total.max(1) as f32).clamp(0.05, 1.0);
                icons::progress_ring(frame, (r.x + 11.0, rcy), frac, p.accent, ui::hairline(p), r);
                let txt = truncate_end(frame, &chip.label, app.fonts.ui_small, (r.w - 22.0).max(12.0));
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
            1 => {
                agent_icons::file_diff_mark(frame, (r.x + 11.0, rcy), p.text_muted, r);
                let mut right_edge = r.right() - 6.0;
                if let Some((add, rem)) = chip.extra {
                    right_edge = ui::draw_diff_counts_right(app, frame, right_edge, r, add, rem, r);
                }
                let txt = truncate_end(
                    frame,
                    &chip.label,
                    app.fonts.ui_small,
                    (right_edge - (r.x + 21.0) - 4.0).max(12.0),
                );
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

/// 在右上角胶囊栏正下方绘制展开的悬浮详情卡片（计划步骤 / 改动文件清单 / 运行中子代理）。
fn draw_hud_popover(
    app: &mut App,
    frame: &mut Frame<'_>,
    timeline_rect: Rect,
    bar: Rect,
    tab: u8,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let row_count = match tab {
        0 => app.agent.transcript.latest_plan.len().min(8),
        1 => app.agent.changed_files.len().min(8),
        _ => (app
            .agent
            .subagents
            .agents
            .iter()
            .filter(|a| !a.phase.finished())
            .count()
            + app.agent.background.running_tasks().len())
        .min(6),
    };
    if row_count == 0 {
        return;
    }

    let card_w = 324.0_f32.min((timeline_rect.w - 24.0).max(180.0));
    let row_h = if tab == 1 { 28.0 } else { 24.0 };
    let card_h = (32.0 + row_count as f32 * row_h + 8.0).min((timeline_rect.h - 52.0).max(80.0));
    let card_x = (bar.right() - card_w).max(timeline_rect.x + 10.0).round();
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

    let title = match tab {
        0 => format!("执行计划 · {} 项", app.agent.transcript.latest_plan.len()),
        1 => format!("本轮改动文件 · {} 个", app.agent.changed_files.len()),
        _ => "运行中的子代理与后台任务".to_owned(),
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
    match tab {
        0 => {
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
        }
        1 => {
            let files: Vec<(usize, String, usize, usize)> = app
                .agent
                .changed_files
                .iter()
                .take(8)
                .enumerate()
                .map(|(idx, d)| {
                    let (a, r) = ui::diff_line_stats(d);
                    (idx, d.path.clone(), a, r)
                })
                .collect();
            for (idx, path, a, r) in &files {
                if y + row_h > card.bottom() - 4.0 {
                    break;
                }
                let row = Rect::new(card.x + 6.0, y, card.w - 12.0, row_h - 2.0);
                let hit = AgentHit::OpenChangedDiff(*idx);
                let hov = hover == Some(hit);
                if hov {
                    frame.rect_clipped(row, RADIUS_ROW, p.hover, card);
                }
                let cy = row.y + row.h / 2.0;
                let fx = draw_file_icon(frame, p, (row.x + 10.0, cy), path, row) + 6.0;
                icons::chevron(
                    frame,
                    (row.right() - 8.0, cy),
                    4.8,
                    Direction::Right,
                    if hov { p.text_muted } else { p.text_dim },
                    row,
                );
                let counts_x =
                    ui::draw_diff_counts_right(app, frame, row.right() - 18.0, row, *a, *r, row);
                let rel = ui::display_rel_path(app, path);
                let name = ellipsize(frame, &rel, app.fonts.ui_small, (counts_x - 8.0 - fx).max(16.0));
                ui_text_small(
                    frame,
                    app,
                    fx,
                    row,
                    &name,
                    if hov { p.text } else { p.text_muted },
                    row,
                );
                app.hits.agent.push(row.intersect(timeline_rect), hit);
                y += row_h;
            }
        }
        _ => {
            let subs: Vec<String> = app
                .agent
                .subagents
                .agents
                .iter()
                .filter(|a| !a.phase.finished())
                .take(4)
                .map(|a| a.headline_styled(winc_agent::transcript::ToolLabelStyle::Zh))
                .collect();
            let bgs: Vec<String> = app
                .agent
                .background
                .running_tasks()
                .into_iter()
                .take(4)
                .map(|t| t.label.clone())
                .collect();
            for label in subs.iter().chain(bgs.iter()) {
                if y + row_h > card.bottom() - 4.0 {
                    break;
                }
                let row = Rect::new(card.x + 10.0, y, card.w - 20.0, row_h);
                let cy = row.y + row.h / 2.0;
                agent_icons::subagent_nodes(frame, (row.x + 7.0, cy), p.accent, card);
                let txt = truncate_end(frame, label, app.fonts.ui_small, (row.w - 22.0).max(20.0));
                ui::draw_shimmer_text(app, frame, row.x + 20.0, row, &txt, p.text_dim, p.text, card);
                y += row_h;
            }
        }
    }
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
            p.hover
        } else {
            ui::soft_surface(p)
        };
        ui::draw_bordered_card(frame, rect, RADIUS_ROW + 2.0, ui::soft_divider(p), bg, clip);
        let cy = rect.y + rect.h / 2.0;

        let font = Font::ui(app.fonts.ui_small);
        let prog_w = frame.measure(font, &progress);
        let chev_x = rect.right() - 10.0;
        let prog_x = chev_x - 10.0 - prog_w;
        ui_text_small(frame, app, prog_x, rect, &progress, p.text_dim, clip);
        icons::chevron(frame, (chev_x, cy + 0.5), 4.8, Direction::Right, p.text_dim, clip);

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
    if hover == Some(hit) {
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
    icons::chevron(frame, (head.right() - 10.0, hcy + 0.5), 4.8, Direction::Down, p.text_dim, clip);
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
