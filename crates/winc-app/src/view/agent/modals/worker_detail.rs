//! 【Winc Agent】【Worker 详情与审批控制浮卡】点击右上角 Worker HUD 条目后弹出，
//! 集中呈现托管 Worker 的元信息、Worktree 分支与改动统计、实时对话/工具动态流，
//! 以及内联人工权限审批与一键合并 Worktree / 停止 / 关闭控制。

use cpui_render::{Color, Frame, Rect};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::subagent_view::ChildViewHit;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::theme::{Palette, RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::markdown::wrap_text_lines;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text_small};

/// 绘制托管 Worker 详情、实时动态流、人工权限审批与 Worktree 操作浮卡。
///
/// 参数:
/// - `app`: 应用全局状态
/// - `frame`: 当前渲染帧
/// - `card`: 锚定后的浮卡矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let Some((worker_id, initial_scroll, status_note)) = (match &app.agent.modal {
        Some(AgentModal::WorkerDetail(st)) => {
            Some((st.worker_id.clone(), st.scroll, st.status_note.clone()))
        }
        _ => None,
    }) else {
        return;
    };

    let Some((worker_idx, snap)) = app
        .agent
        .managed_workers
        .iter()
        .enumerate()
        .find(|(_, w)| w.summary.worker_id == worker_id)
        .map(|(i, w)| (i, w.clone()))
    else {
        let _ = draw_modal_header(app, frame, card, "Worker 详情（已关闭）");
        return;
    };

    let heading = format!("Worker · {} ({})", snap.summary.name, snap.summary.worker_id);
    let top_y = draw_modal_header(app, frame, card, &heading);

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(180.0),
        (card.bottom() - top_y - 14.0).max(120.0),
    );

    // 1. 元信息参数胶囊（后端、状态、角色、模型、耗时、Worktree 分支与改动数）
    let (status_lbl, status_col) = worker_status_meta(p, &snap.summary.status, snap.pending_permission.is_some());
    let mut pills: Vec<(String, Color)> = vec![
        (status_lbl.to_owned(), status_col),
        (
            winc_agent::backend_display_badge(&snap.summary.acp),
            p.accent,
        ),
    ];
    if let Some(role) = snap.summary.role.as_deref().filter(|s| !s.is_empty()) {
        pills.push((format!("角色: {role}"), p.text_muted));
    }
    if !snap.summary.model.trim().is_empty() {
        pills.push((snap.summary.model.clone(), p.text_muted));
    }
    if let Some(ms) = snap.summary.duration_ms.filter(|&v| v > 0) {
        pills.push((format!("{:.1}s", ms as f64 / 1000.0), p.text_dim));
    }
    if let Some(branch) = snap.summary.worktree_branch.as_deref() {
        pills.push((format!("分支: {branch}"), p.git_added));
    }
    if !snap.summary.changed_files.is_empty() {
        pills.push((
            format!("{} 个改动文件", snap.summary.changed_files.len()),
            p.git_modified,
        ));
    }

    let mut cx = body.x;
    let mut row_y = body.y;
    for (txt, col) in &pills {
        let pw = ui::measure_pill_w(app, frame, txt);
        if cx > body.x && cx + pw > body.right() {
            cx = body.x;
            row_y += 23.0;
        }
        cx = ui::draw_pill_badge(
            app,
            frame,
            cx,
            row_y + 10.0,
            txt,
            ui::soft_surface(p),
            Some(ui::soft_divider(p)),
            *col,
            body,
        ) + 6.0;
    }
    let mut y = row_y + 26.0;

    // 2. 若存在挂起的人工权限审批请求，顶部直接呈现紧凑审批卡
    if let Some(perm) = &snap.pending_permission {
        let perm_h = 74.0;
        let perm_r = Rect::new(body.x, y, body.w, perm_h);
        ui::draw_bordered_card(
            frame,
            perm_r,
            RADIUS_ROW + 2.0,
            p.warning.alpha(0.45),
            ui::tinted_surface(p.popup_bg, p.warning, 0.08),
            body,
        );
        let title_line = format!("等待人工审批 · {}", perm.title);
        let t_shown = truncate_end(frame, &title_line, app.fonts.ui_small, perm_r.w - 20.0);
        ui_text_small(
            frame,
            app,
            perm_r.x + 10.0,
            Rect::new(perm_r.x + 10.0, perm_r.y + 8.0, perm_r.w - 20.0, 18.0),
            &t_shown,
            p.warning,
            perm_r,
        );

        // 2.2 按实际按钮字号自适应分配所有审批按钮与拒绝键，避免字体错配裁切或静默丢弃后置选项
        let btn_y = perm_r.bottom() - 32.0;
        let btn_gap = 6.0;
        let opts: Vec<_> = perm.options.iter().take(3).collect();
        let mut natural_ws: Vec<f32> = opts
            .iter()
            .map(|opt| ui::action_button_w(app, frame, &opt.name, 60.0))
            .collect();
        natural_ws.push(ui::action_button_w(app, frame, "拒绝", 56.0));
        let fitted_ws = ui::fit_inline_button_widths(
            &natural_ws,
            (perm_r.w - 20.0).max(120.0),
            btn_gap,
            false,
        );
        let deny_w = fitted_ws.last().copied().unwrap_or(56.0);
        let mut bx = perm_r.x + 10.0;
        for (opt_idx, opt) in opts.iter().enumerate() {
            let bw = fitted_ws.get(opt_idx).copied().unwrap_or(62.0);
            let br = Rect::new(bx, btn_y, bw, 24.0);
            let hit = AgentHit::WorkerPermAllow(opt_idx);
            draw_action_button(
                app,
                frame,
                br,
                &opt.name,
                if opt_idx == 0 {
                    ButtonRole::Primary
                } else {
                    ButtonRole::Normal
                },
                true,
                hover == Some(hit),
            );
            app.hits.agent.push(br, hit);
            bx += bw + btn_gap;
        }
        let deny_r = Rect::new(perm_r.right() - 10.0 - deny_w, btn_y, deny_w, 24.0);
        draw_action_button(
            app,
            frame,
            deny_r,
            "拒绝",
            ButtonRole::Destructive,
            true,
            hover == Some(AgentHit::WorkerPermDeny),
        );
        app.hits.agent.push(deny_r, AgentHit::WorkerPermDeny);
        y = perm_r.bottom() + 8.0;
    }

    // 3. 底部快捷控制栏预留高度（合并 Worktree / 停止 / 关闭 + 可选操作反馈）
    let note_h = if status_note.is_some() { 20.0 } else { 0.0 };
    let footer_h = 34.0 + note_h;
    let stream_r = Rect::new(
        body.x,
        y,
        body.w,
        (body.bottom() - y - footer_h - 6.0).max(72.0),
    );
    ui::draw_bordered_card(
        frame,
        stream_r,
        RADIUS_ROW + 2.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        body,
    );

    // 4. 组装并绘制可滚实时对话/工具动态流
    let text_w = (stream_r.w - 24.0 - SCROLLBAR_THUMB).max(80.0);
    let mut rows: Vec<(String, Color)> = Vec::new();
    if let Some(stat) = snap.summary.diff_stat.as_deref().filter(|s| !s.is_empty()) {
        rows.push((format!("[Worktree 变更] {stat}"), p.git_added));
    }
    if snap.recent_lines.is_empty() {
        rows.push((
            if snap.busy {
                "Worker 正在初始化并等待首轮响应...".to_owned()
            } else {
                "暂无对话输出记录。".to_owned()
            },
            p.text_dim,
        ));
    } else {
        for item in &snap.recent_lines {
            let (prefix, col) = match item.kind.as_str() {
                "user" => ("指令", p.accent),
                "tool" => ("工具", p.text_muted),
                "thought" => ("思考", p.text_dim),
                "error" => ("错误", p.error),
                "notice" => ("状态", p.text_dim),
                _ => ("回复", p.text),
            };
            let header = match item.status.as_deref() {
                Some(st) if !st.is_empty() => format!("[{prefix}] {} ({st})", item.title),
                _ => format!("[{prefix}] {}", item.title),
            };
            for line in wrap_text_lines(frame, &header, app.fonts.ui_small, text_w).iter() {
                rows.push((line.clone(), col));
            }
            if !item.text.trim().is_empty() {
                for line in wrap_text_lines(frame, item.text.trim(), app.fonts.ui_small, text_w).iter() {
                    rows.push((format!("  {line}"), p.text));
                }
            }
        }
    }

    let line_h = 17.5_f32;
    let content_h = rows.len() as f32 * line_h + 12.0;
    let max_scroll = (content_h - stream_r.h).max(0.0);
    let clamped_scroll = initial_scroll.clamp(0.0, max_scroll);
    if let Some(AgentModal::WorkerDetail(st)) = &mut app.agent.modal {
        st.scroll = clamped_scroll;
    }

    let inner = Rect::new(
        stream_r.x + 10.0,
        stream_r.y + 6.0,
        text_w,
        (stream_r.h - 12.0).max(20.0),
    );
    let mut ly = inner.y - clamped_scroll;
    for (line, col) in &rows {
        if ly + line_h >= inner.y && ly <= inner.bottom() {
            ui_text_small(
                frame,
                app,
                inner.x,
                Rect::new(inner.x, ly, inner.w, line_h),
                line,
                *col,
                inner,
            );
        }
        ly += line_h;
    }

    let sb_track = Rect::new(
        stream_r.right() - SCROLLBAR_THUMB - 4.0,
        stream_r.y + 4.0,
        SCROLLBAR_THUMB,
        (stream_r.h - 8.0).max(0.0),
    );
    draw_modal_scrollbar(
        app,
        frame,
        sb_track,
        clamped_scroll,
        content_h,
        stream_r.h,
        line_h,
        stream_r,
    );

    // 5. 操作结果反馈条（若有）
    let mut foot_y = stream_r.bottom() + 8.0;
    if let Some((note, is_err)) = &status_note {
        let shown = truncate_end(frame, note, app.fonts.ui_small, body.w);
        ui_text_small(
            frame,
            app,
            body.x,
            Rect::new(body.x, foot_y, body.w, 16.0),
            &shown,
            if *is_err { p.error } else { p.git_added },
            body,
        );
        foot_y += 20.0;
    }

    // 6. 底部控制按钮：切换工作视图 / 合并 Worktree / Squash 合并 / 停止 / 关闭（按真实字号自适应宽度，窄宽下不重叠）
    let btn_h = 26.0;
    let btn_gap = 6.0;
    let show_merge = snap.summary.worktree_branch.is_some() && !snap.busy;
    let show_stop = snap.busy;
    let view_nat = ui::action_button_w(app, frame, "工作视图", 76.0);
    let merge_nat = ui::action_button_w(app, frame, "合并 Worktree", 96.0);
    let sq_nat = ui::action_button_w(app, frame, "Squash 合并", 88.0);
    let stop_nat = ui::action_button_w(app, frame, "停止", 58.0);
    let close_nat = ui::action_button_w(app, frame, "关闭清理", 78.0);

    let mut nat_all = vec![view_nat];
    if show_merge {
        nat_all.push(merge_nat);
        nat_all.push(sq_nat);
    }
    if show_stop {
        nat_all.push(stop_nat);
    }
    nat_all.push(close_nat);
    let fitted = ui::fit_inline_button_widths(&nat_all, body.w, btn_gap, false);
    let mut fi = 0usize;

    let mut lx = body.x;
    let view_w = fitted[fi];
    fi += 1;
    let view_r = Rect::new(lx, foot_y, view_w, btn_h);
    let view_hit = AgentHit::ChildView(ChildViewHit::OpenWorker(worker_idx));
    draw_action_button(
        app,
        frame,
        view_r,
        "工作视图",
        if show_merge {
            ButtonRole::Normal
        } else {
            ButtonRole::Primary
        },
        true,
        hover == Some(view_hit),
    );
    app.hits.agent.push(view_r, view_hit);
    lx += view_w + btn_gap;

    if show_merge {
        let merge_w = fitted[fi];
        fi += 1;
        let merge_r = Rect::new(lx, foot_y, merge_w, btn_h);
        draw_action_button(
            app,
            frame,
            merge_r,
            "合并 Worktree",
            ButtonRole::Primary,
            true,
            hover == Some(AgentHit::WorkerMerge(false)),
        );
        app.hits.agent.push(merge_r, AgentHit::WorkerMerge(false));
        lx += merge_w + btn_gap;

        let sq_w = fitted[fi];
        fi += 1;
        let sq_r = Rect::new(lx, foot_y, sq_w, btn_h);
        draw_action_button(
            app,
            frame,
            sq_r,
            "Squash 合并",
            ButtonRole::Normal,
            true,
            hover == Some(AgentHit::WorkerMerge(true)),
        );
        app.hits.agent.push(sq_r, AgentHit::WorkerMerge(true));
    }

    let stop_w = if show_stop {
        let w = fitted[fi];
        fi += 1;
        Some(w)
    } else {
        None
    };
    let close_w = fitted[fi];
    let close_r = Rect::new(body.right() - close_w, foot_y, close_w, btn_h);
    draw_action_button(
        app,
        frame,
        close_r,
        "关闭清理",
        ButtonRole::Destructive,
        true,
        hover == Some(AgentHit::WorkerClose),
    );
    app.hits.agent.push(close_r, AgentHit::WorkerClose);

    if let Some(sw) = stop_w {
        let stop_r = Rect::new(close_r.x - btn_gap - sw, foot_y, sw, btn_h);
        draw_action_button(
            app,
            frame,
            stop_r,
            "停止",
            ButtonRole::Normal,
            true,
            hover == Some(AgentHit::WorkerCancel),
        );
        app.hits.agent.push(stop_r, AgentHit::WorkerCancel);
    }
}

fn worker_status_meta(p: &Palette, status: &str, has_perm: bool) -> (&'static str, Color) {
    if has_perm {
        return ("等待审批", p.warning);
    }
    match status {
        "starting" => ("启动中", p.accent),
        "running" => ("运行中", p.accent),
        "waiting_permission" => ("等待审批", p.warning),
        "completed" | "idle" => ("已完成", p.git_added),
        "cancelled" => ("已取消", p.text_dim),
        "error" => ("失败", p.error),
        _ => ("就绪", p.text_muted),
    }
}
