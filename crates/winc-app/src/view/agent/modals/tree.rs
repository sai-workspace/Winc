//! `/tree` 会话分支树视图与原地分叉/切换弹窗。

use cpui_render::{Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons;
use crate::layout::scrollbar_thumb;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, draw_button, truncate_end, ui_text_small};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let Some(AgentModal::Tree(tree)) = app.agent.modal.as_ref() else {
        return;
    };
    let title = format!(
        "会话分支树 (/tree) · {} 节点 / {} 分支",
        tree.snapshot.total_entries, tree.snapshot.branch_count
    );
    let top_y = draw_modal_header(app, frame, card, &title);
    let Some(AgentModal::Tree(tree)) = app.agent.modal.as_ref() else {
        return;
    };

    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(120.0),
        (card.bottom() - top_y - 16.0).max(80.0),
    );
    let list_h = (body.h - 44.0).max(40.0);
    let list = Rect::new(body.x, body.y, body.w, list_h);
    let row_h = 30.0;
    let cap = (list.h / row_h).floor().max(1.0) as usize;
    let total_nodes = tree.snapshot.nodes.len();
    let max_start = total_nodes.saturating_sub(cap);
    let start = tree.scroll.min(max_start);
    let has_bar = total_nodes > cap;
    let row_w = (list.w - if has_bar { 8.0 } else { 0.0 }).max(40.0);

    let mut y = list.y;
    for (idx, node) in tree.snapshot.nodes.iter().enumerate().skip(start).take(cap) {
        let row = Rect::new(list.x, y, row_w, row_h - 3.0);
        let hit = AgentHit::TreeItem(idx);
        let selected = idx == tree.selected;
        if selected {
            frame.rect_clipped(
                row,
                RADIUS_ROW + 4.0,
                ui::neutral_selected(p, p.popup_bg),
                list,
            );
        } else if hover == Some(hit) {
            frame.rect_clipped(row, RADIUS_ROW + 4.0, p.hover, list);
        }

        let depth = node.depth.min(8);
        for d in 0..depth {
            let guide_x = row.x + 12.0 + d as f32 * 14.0;
            frame.rect_clipped(
                Rect::new(guide_x, row.y + 2.0, 1.0, row.h - 4.0),
                0.0,
                ui::soft_divider(p),
                row,
            );
        }
        let dot_x = row.x + 12.0 + depth as f32 * 14.0;
        let dot_col = if node.is_active_leaf {
            p.accent
        } else if node.on_active_path {
            p.git_added
        } else {
            p.text_dim
        };
        agent_icons::status_dot(frame, (dot_x, row.y + row.h / 2.0), 2.8, dot_col, row);

        let badge = node.kind.badge();
        let bx = ui::draw_pill_badge(
            app,
            frame,
            dot_x + 10.0,
            row.y + row.h / 2.0,
            badge,
            ui::soft_surface(p),
            Some(ui::soft_divider(p)),
            dot_col,
            row,
        );

        let sum_x = bx + 8.0;
        let sum_w = (row.right() - 10.0 - sum_x).max(20.0);
        let sum = if node.summary.trim().is_empty() {
            node.short_id.as_str()
        } else {
            node.summary.as_str()
        };
        let label = truncate_end(frame, sum, app.fonts.ui_small, sum_w);
        ui_text_small(frame, app, sum_x, row, &label, p.text, row);
        app.hits.agent.push(row, hit);
        y += row_h;
    }
    if has_bar && list.h > 28.0 {
        let track = Rect::new(
            list.right() - SCROLLBAR_THUMB,
            list.y + 2.0,
            SCROLLBAR_THUMB,
            (list.h - 4.0).max(0.0),
        );
        if let Some(thumb) =
            scrollbar_thumb(track, start as f32 * row_h, total_nodes as f32 * row_h)
        {
            frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, p.scrollbar, list);
        }
    }

    let foot_y = body.bottom() - 30.0;
    let fork_row = Rect::new(body.x, foot_y, 210.0, 30.0);
    draw_button(
        frame,
        p,
        fork_row,
        body,
        hover == Some(AgentHit::TreeSummarizeToggle),
        false,
    );
    icons::checkbox(
        frame,
        (fork_row.x + 10.0, fork_row.y + 15.0),
        tree.fork_mode.then_some(true),
        p.accent,
        p.text_dim.alpha(0.65),
        p.text_on_accent,
        fork_row,
    );
    ui_text_small(
        frame,
        app,
        fork_row.x + 22.0,
        fork_row,
        "从选中节点分叉为独立新会话",
        p.text,
        fork_row,
    );
    app.hits.agent.push(fork_row, AgentHit::TreeSummarizeToggle);

    let btn_label = if tree.fork_mode {
        "创建分支会话"
    } else {
        "原地切换至此节点"
    };
    let confirm_r = Rect::new(body.right() - 140.0, foot_y, 140.0, 30.0);
    draw_action_button(
        app,
        frame,
        confirm_r,
        btn_label,
        ButtonRole::Primary,
        !tree.snapshot.nodes.is_empty(),
        hover == Some(AgentHit::TreeConfirm),
    );
    app.hits.agent.push(confirm_r, AgentHit::TreeConfirm);
}
