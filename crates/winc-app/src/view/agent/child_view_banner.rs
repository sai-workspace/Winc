//! 【Winc Agent】【子 Agent 工作视图横幅与底栏】在切入子 Agent / Worker 渲染视图时，
//! 于时间线顶部绘制返回主会话按钮、状态与元信息胶囊、多子代理快速切换条以及内联人工审批条，
//! 并于底部绘制简洁状态底栏，避免误向父会话发消息。

use cpui_render::{Color, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::subagent_view::{ChildAgentViewSource, ChildViewHit};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text_small};

/// 估算子 Agent 视图顶部横幅（含可选多子代理切换行与挂起审批条）占据的总高度。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - 处于子视图时返回所需逻辑像素高度，主会话视图下返回 `0.0`
pub(super) fn measure_banner_height(app: &App) -> f32 {
    let Some(cv) = app.agent.child_view.as_ref() else {
        return 0.0;
    };
    let mut h = 38.0_f32;
    if app.collect_switchable_child_views().len() > 1 {
        h += 26.0;
    }
    if let ChildAgentViewSource::Worker { worker_id, .. } = &cv.source
        && app
            .agent
            .managed_workers
            .iter()
            .any(|w| w.summary.worker_id == *worker_id && w.pending_permission.is_some())
    {
        h += 42.0;
    }
    h
}

/// 估算子 Agent 视图底部状态栏高度。
pub(super) fn measure_footer_height(app: &App) -> f32 {
    if app.agent.child_view.is_some() {
        38.0
    } else {
        0.0
    }
}

/// 绘制子 Agent 视图顶部返回/状态/切换/审批横幅。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 横幅绘制矩形
pub(super) fn draw_banner(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.h <= 1.0 || rect.w <= 40.0 {
        return;
    }
    let Some(cv_source) = app.agent.child_view.as_ref().map(|v| match &v.source {
        ChildAgentViewSource::Worker { worker_id, .. } => {
            (true, worker_id.clone(), String::new(), String::new(), false)
        }
        ChildAgentViewSource::Subagent {
            role_label,
            phase_label,
            running,
            child_id,
            ..
        } => (false, child_id.clone(), role_label.clone(), phase_label.clone(), *running),
    }) else {
        return;
    };

    let (is_worker, id_or_wid, sub_role, sub_phase, _sub_running) = cv_source;
    let worker_meta = if is_worker {
        app.agent
            .managed_workers
            .iter()
            .find(|w| w.summary.worker_id == id_or_wid)
            .map(|w| {
                (
                    w.summary.name.clone(),
                    w.summary.status.clone(),
                    w.summary.acp.clone(),
                    w.busy,
                    w.summary.worktree_branch.is_some(),
                    w.pending_permission.as_ref().map(|p| {
                        (
                            p.title.clone(),
                            p.options
                                .first()
                                .map(|o| o.name.clone())
                                .unwrap_or_else(|| "允许".to_owned()),
                        )
                    }),
                )
            })
    } else {
        None
    };
    let switchers = app.collect_switchable_child_views();

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    frame.rect_clipped(rect, 0.0, ui::elevated_surface(p), rect);
    frame.rect_clipped(
        Rect::new(rect.x, rect.bottom() - 1.0, rect.w, 1.0),
        0.0,
        ui::soft_divider(p),
        rect,
    );

    // 1. 首行：返回主会话按钮 + 子 Agent 标识与状态胶囊 + 右侧快捷操作
    let row1 = Rect::new(rect.x + 12.0, rect.y + 6.0, (rect.w - 24.0).max(80.0), 26.0);
    let back_w = ui::action_button_w(app, frame, "返回主会话", 82.0);
    let back_r = Rect::new(row1.x, row1.y, back_w, 24.0);
    let back_hit = AgentHit::ChildView(ChildViewHit::Back);
    draw_action_button(
        app,
        frame,
        back_r,
        "返回主会话",
        ButtonRole::Normal,
        true,
        hover == Some(back_hit),
    );
    app.hits.agent.push(back_r, back_hit);

    let mut right_edge = row1.right();
    if let Some((_, _, _, busy, has_worktree, _)) = &worker_meta {
        let gap = 6.0;
        let det_w = ui::action_button_w(app, frame, "摘要", 46.0);
        let det_r = Rect::new(right_edge - det_w, row1.y, det_w, 24.0);
        let det_hit = AgentHit::ChildView(ChildViewHit::OpenWorkerDetail);
        draw_action_button(
            app,
            frame,
            det_r,
            "摘要",
            ButtonRole::Normal,
            true,
            hover == Some(det_hit),
        );
        app.hits.agent.push(det_r, det_hit);
        right_edge = det_r.x - gap;

        if *has_worktree {
            let open_w = ui::action_button_w(app, frame, "打开 Worktree", 92.0);
            if right_edge - open_w > back_r.right() + 90.0 {
                let open_r = Rect::new(right_edge - open_w, row1.y, open_w, 24.0);
                let open_hit = AgentHit::ChildView(ChildViewHit::OpenWorktreeInIde);
                draw_action_button(
                    app,
                    frame,
                    open_r,
                    "打开 Worktree",
                    ButtonRole::Normal,
                    true,
                    hover == Some(open_hit),
                );
                app.hits.agent.push(open_r, open_hit);
                right_edge = open_r.x - gap;
            }
        }

        if *busy {
            let stop_w = ui::action_button_w(app, frame, "停止", 46.0);
            if right_edge - stop_w > back_r.right() + 90.0 {
                let stop_r = Rect::new(right_edge - stop_w, row1.y, stop_w, 24.0);
                let stop_hit = AgentHit::ChildView(ChildViewHit::StopWorker);
                draw_action_button(
                    app,
                    frame,
                    stop_r,
                    "停止",
                    ButtonRole::Destructive,
                    true,
                    hover == Some(stop_hit),
                );
                app.hits.agent.push(stop_r, stop_hit);
                right_edge = stop_r.x - gap;
            }
        } else if *has_worktree {
            let m_w = ui::action_button_w(app, frame, "合并", 48.0);
            if right_edge - m_w > back_r.right() + 90.0 {
                let m_r = Rect::new(right_edge - m_w, row1.y, m_w, 24.0);
                let m_hit = AgentHit::ChildView(ChildViewHit::MergeWorker(false));
                draw_action_button(
                    app,
                    frame,
                    m_r,
                    "合并",
                    ButtonRole::Primary,
                    true,
                    hover == Some(m_hit),
                );
                app.hits.agent.push(m_r, m_hit);
                right_edge = m_r.x - gap;
            }
        }
    }

    let cy = row1.y + 12.0;
    let mut cx = back_r.right() + 10.0;
    agent_icons::subagent_nodes(frame, (cx + 5.0, cy), p.accent, row1);
    cx += 15.0;

    let (title, status_txt, status_col, extra_badge) =
        if let Some((w_name, w_status, w_acp, _, _, perm)) = &worker_meta {
            let (st, col) = worker_status_badge(p, w_status, perm.is_some());
            let badge = winc_agent::backend_display_badge(w_acp);
            (
                format!("Worker · {w_name}"),
                st.to_owned(),
                col,
                Some(badge),
            )
        } else {
        let col = match sub_phase.as_str() {
            "运行中" | "启动中" | "已启动" => p.accent,
            "已完成" => p.git_added,
            "失败" => p.error,
            _ => p.text_dim,
        };
        (
            format!("子代理 · {sub_role}"),
            sub_phase,
            col,
            Some(format!("#{}", winc_agent::transcript::short_id(&id_or_wid))),
        )
    };

    let st_w = ui::measure_pill_w(app, frame, &status_txt);
    let extra_w = extra_badge
        .as_deref()
        .map_or(0.0, |b| ui::measure_pill_w(app, frame, b) + 6.0);
    let title_max = (right_edge - cx - st_w - extra_w - 14.0).max(40.0);
    let shown_title = truncate_end(frame, &title, app.fonts.ui_small, title_max);
    let title_w = frame.measure(cpui_render::Font::ui(app.fonts.ui_small), &shown_title);
    ui_text_small(frame, app, cx, Rect::new(cx, row1.y, title_w + 4.0, 24.0), &shown_title, p.text, row1);
    cx += title_w + 8.0;

    if cx + st_w <= right_edge {
        cx = ui::draw_pill_badge(
            app,
            frame,
            cx,
            cy,
            &status_txt,
            ui::tinted_surface(p.popup_bg, status_col, 0.14),
            Some(status_col.alpha(0.30)),
            status_col,
            row1,
        ) + 6.0;
    }
    if let Some(b) = extra_badge.as_deref() {
        let bw = ui::measure_pill_w(app, frame, b);
        if cx + bw <= right_edge {
            let _ = ui::draw_pill_badge(
                app,
                frame,
                cx,
                cy,
                b,
                ui::soft_surface(p),
                Some(ui::soft_divider(p)),
                p.text_dim,
                row1,
            );
        }
    }

    let mut cur_y = rect.y + 38.0;

    // 2. 多子 Agent 时展示紧凑横向切换胶囊条
    if switchers.len() > 1 && cur_y + 24.0 <= rect.bottom() {
        let sw_row = Rect::new(rect.x + 12.0, cur_y, (rect.w - 24.0).max(80.0), 22.0);
        let mut sx = sw_row.x;
        let scy = sw_row.y + sw_row.h / 2.0;
        for item in &switchers {
            let chip_lbl = format!("{} · {}", item.label, item.status);
            let cw = ui::measure_pill_w(app, frame, &chip_lbl).min(170.0);
            if sx + cw > sw_row.right() {
                break;
            }
            let hit = AgentHit::ChildView(item.hit);
            let hov = hover == Some(hit);
            let chip_r = Rect::new(sx, sw_row.y + 1.0, cw, 20.0);
            let (bg, bd, fg) = if item.active {
                (
                    ui::tinted_surface(p.popup_bg, p.accent, 0.16),
                    Some(p.accent.alpha(0.42)),
                    p.accent,
                )
            } else if hov {
                (p.hover, Some(ui::hairline(p)), p.text)
            } else {
                (ui::soft_surface(p), Some(ui::soft_divider(p)), p.text_muted)
            };
            let _ = ui::draw_pill_badge(app, frame, sx, scy, &chip_lbl, bg, bd, fg, sw_row);
            app.hits.agent.push(chip_r, hit);
            sx += cw + 6.0;
        }
        cur_y += 26.0;
    }

    // 3. 若当前托管 Worker 存在挂起人工权限审批，横幅底部内联呈现快捷审批条
    if let Some((_, _, _, _, _, Some((perm_title, opt0_lbl)))) = &worker_meta
        && cur_y + 36.0 <= rect.bottom()
    {
        let pr = Rect::new(rect.x + 12.0, cur_y + 2.0, (rect.w - 24.0).max(120.0), 34.0);
        ui::draw_bordered_card(
            frame,
            pr,
            RADIUS_ROW + 2.0,
            p.warning.alpha(0.42),
            ui::tinted_surface(p.popup_bg, p.warning, 0.08),
            rect,
        );
        let deny_w = ui::action_button_w(app, frame, "拒绝", 48.0);
        let allow_w = ui::action_button_w(app, frame, opt0_lbl, 56.0);
        let deny_r = Rect::new(pr.right() - 8.0 - deny_w, pr.y + 5.0, deny_w, 24.0);
        let allow_r = Rect::new(deny_r.x - 6.0 - allow_w, pr.y + 5.0, allow_w, 24.0);

        let perm_txt = format!("待审批 · {perm_title}");
        let shown = truncate_end(
            frame,
            &perm_txt,
            app.fonts.ui_small,
            (allow_r.x - pr.x - 16.0).max(40.0),
        );
        ui_text_small(frame, app, pr.x + 10.0, pr, &shown, p.warning, pr);

        let allow_hit = AgentHit::ChildView(ChildViewHit::PermAllow(0));
        draw_action_button(
            app,
            frame,
            allow_r,
            opt0_lbl,
            ButtonRole::Primary,
            true,
            hover == Some(allow_hit),
        );
        app.hits.agent.push(allow_r, allow_hit);

        let deny_hit = AgentHit::ChildView(ChildViewHit::PermDeny);
        draw_action_button(
            app,
            frame,
            deny_r,
            "拒绝",
            ButtonRole::Destructive,
            true,
            hover == Some(deny_hit),
        );
        app.hits.agent.push(deny_r, deny_hit);
    }
}

/// 【Winc Agent】【绘制发送栏】按 app 当前目标在 frame 的 toolbar 内绘制收件人和发送按钮，clip 限制命中范围
pub(super) fn draw_worker_send(app: &mut App, frame: &mut Frame<'_>, toolbar: Rect, clip: Rect) {
    let Some(worker) = app.interactive_child_worker() else {
        return;
    };
    let label = format!("发送给 {} · {}", worker.worker_id, worker.name);
    let pending = app.child_send_pending();
    let caption = if pending { "发送中" } else { "发送" };
    let width = ui::action_button_w(app, frame, caption, 56.0).min(toolbar.w);
    let button = Rect::new(toolbar.right() - width, toolbar.y, width, toolbar.h);
    let text = truncate_end(
        frame,
        &label,
        app.fonts.ui_small,
        (button.x - toolbar.x - 10.0).max(0.0),
    );
    ui_text_small(
        frame,
        app,
        toolbar.x,
        toolbar,
        &text,
        app.palette.text_muted,
        clip,
    );
    let hit = AgentHit::ChildView(ChildViewHit::SendToWorker);
    let enabled = !pending && !app.agent.composer.text().trim().is_empty();
    draw_action_button(
        app,
        frame,
        button,
        caption,
        ButtonRole::Primary,
        enabled,
        app.pointer.hover == Hover::Agent(hit),
    );
    if enabled {
        app.hits.agent.push(button.intersect(clip), hit);
    }
}

/// 在子 Agent 视图底部绘制紧凑状态栏（替代主会话输入台，明确提示只读实时查看与一键返回）。
pub(super) fn draw_footer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.h <= 1.0 || rect.w <= 40.0 || app.agent.child_view.is_none() {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    frame.rect_clipped(rect, 0.0, ui::elevated_surface(p), rect);
    frame.rect_clipped(
        Rect::new(rect.x, rect.y, rect.w, 1.0),
        0.0,
        ui::soft_divider(p),
        rect,
    );

    let inner = Rect::new(rect.x + 14.0, rect.y + 6.0, (rect.w - 28.0).max(80.0), 26.0);
    let back_w = ui::action_button_w(app, frame, "返回主会话", 84.0);
    let back_r = Rect::new(inner.right() - back_w, inner.y + 1.0, back_w, 24.0);
    let back_hit = AgentHit::ChildView(ChildViewHit::Back);
    draw_action_button(
        app,
        frame,
        back_r,
        "返回主会话",
        ButtonRole::Primary,
        true,
        hover == Some(back_hit),
    );
    app.hits.agent.push(back_r, back_hit);

    let cy = inner.y + inner.h / 2.0;
    icons::chevron(frame, (inner.x + 5.0, cy), 4.6, Direction::Left, p.accent, inner);
    let hint = truncate_end(
        frame,
        "只读记录 · 按 Esc 返回主会话",
        app.fonts.ui_small,
        (back_r.x - inner.x - 22.0).max(40.0),
    );
    ui_text_small(frame, app, inner.x + 15.0, inner, &hint, p.text_dim, inner);
}

fn worker_status_badge(p: &Palette, status: &str, has_perm: bool) -> (&'static str, Color) {
    if has_perm {
        return ("待审批", p.warning);
    }
    match status {
        "starting" | "running" => ("运行中", p.accent),
        "waiting_permission" => ("待审批", p.warning),
        "completed" | "idle" => ("已完成", p.git_added),
        "cancelled" => ("已取消", p.text_dim),
        "error" => ("失败", p.error),
        _ => ("就绪", p.text_muted),
    }
}
