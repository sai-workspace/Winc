//! `/tree` 会话分支树视图与原地分叉/切换弹窗。

use cpui_render::{Font, Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::theme::RADIUS_ROW;
use crate::view::{ButtonRole, draw_action_button, draw_button, draw_check_option, truncate_end, ui_text_small};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let Some(modal) = app.agent.modal.as_ref() else {
        return;
    };
    let AgentModal::Tree(tree) = modal else {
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
        card.x + 16.0,
        top_y,
        (card.w - 32.0).max(120.0),
        (card.bottom() - top_y - 14.0).max(80.0),
    );
    let list_h = (body.h - 40.0).max(40.0);
    let list = Rect::new(body.x, body.y, body.w, list_h);
    let row_h = 28.0;
    let cap = (list.h / row_h).floor().max(1.0) as usize;
    let start = tree.scroll.min(tree.snapshot.nodes.len().saturating_sub(1));

    let mut y = list.y;
    for (idx, node) in tree.snapshot.nodes.iter().enumerate().skip(start).take(cap) {
        let row = Rect::new(list.x, y, list.w, row_h - 2.0);
        let hit = AgentHit::TreeItem(idx);
        let selected = idx == tree.selected;
        if selected {
            frame.rect_clipped(row, RADIUS_ROW, p.selected, list);
        } else {
            draw_button(frame, p, row, list, hover == Some(hit), node.on_active_path);
        }

        let indent = (node.depth.min(8) as f32) * 14.0;
        let badge = node.kind.badge();
        let bw = frame.measure(Font::ui(app.fonts.ui_small), badge) + 10.0;
        let br = Rect::new(row.x + 8.0 + indent, row.y + 4.0, bw, 18.0);
        let badge_col = if node.is_active_leaf {
            p.accent
        } else if node.on_active_path {
            p.text
        } else {
            p.text_dim
        };
        frame.rect_clipped(br, 4.0, p.selected_inactive, row);
        ui_text_small(frame, app, br.x + 5.0, br, badge, badge_col, br);

        let sum_x = br.right() + 8.0;
        let sum_w = (row.right() - 8.0 - sum_x).max(20.0);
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

    // 底部交互操作：切换「从该点分叉新会话」与确认按钮
    let foot_y = body.bottom() - 28.0;
    let fork_row = Rect::new(body.x, foot_y, 200.0, 28.0);
    let _ = draw_check_option(app, frame, fork_row, "从选中节点分叉新建会话", tree.fork_mode);
    app.hits.agent.push(fork_row, AgentHit::TreeSummarizeToggle);

    let btn_label = if tree.fork_mode {
        "创建分支会话"
    } else {
        "原地切换至此分支"
    };
    let confirm_r = Rect::new(body.right() - 136.0, foot_y, 136.0, 28.0);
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
