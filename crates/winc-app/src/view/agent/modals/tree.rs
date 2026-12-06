//! 【Winc Agent】【会话分支树局部浮层】`/tree` 会话分支树检查器：
//! - 锚定在 Agent 主工作区内（无全局暗幕）；
//! - 默认将高频工具调用与工具结果节点折叠为「工具节点 · N 项」分组行，点击按需展开查看明细；
//! - 仅在真实分支分叉与工具子节点处绘制简洁导引线，配备可点击跳转与拖拽的原生滚动条。

use cpui_render::{Font, Frame, Rect};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::modals::TreeDisplayRow;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, draw_button, truncate_end, ui_text_small};

/// 绘制 `/tree` 会话分支树局部浮层内容（含工具节点折叠切换、分支列表与可点击拖拽滚动条）。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let (title, show_all_tools, fork_mode, selected, scroll, rows, nodes_snapshot) = {
        let Some(AgentModal::Tree(tree)) = app.agent.modal.as_ref() else {
            return;
        };
        let title = format!(
            "会话分支树 · {} 节点 / {} 分支",
            tree.snapshot.total_entries, tree.snapshot.branch_count
        );
        (
            title,
            tree.show_all_tools,
            tree.fork_mode,
            tree.selected,
            tree.scroll,
            tree.display_rows(),
            tree.snapshot.nodes.clone(),
        )
    };
    let top_y = draw_modal_header(app, frame, card, &title);

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let body = Rect::new(
        card.x + 16.0,
        top_y - 2.0,
        (card.w - 32.0).max(120.0),
        (card.bottom() - top_y - 12.0).max(80.0),
    );

    // 1. 顶部轻量过滤栏：显示可见行数统计 + 「显示/隐藏工具节点」开关
    let filter_bar = Rect::new(body.x, body.y, body.w, 24.0);
    let visible_summary = if show_all_tools {
        format!("当前展示全部 {} 行（含工具节点）", rows.len())
    } else {
        format!("主干视图 · {} 行（已折叠工具节点，点击分组展开）", rows.len())
    };
    let toggle_lbl = if show_all_tools {
        "折叠工具节点"
    } else {
        "展开全部工具"
    };
    let font = Font::ui(app.fonts.ui_small);
    let tog_w = frame.measure(font, toggle_lbl) + 18.0;
    let tog_r = Rect::new(filter_bar.right() - tog_w, filter_bar.y + 1.0, tog_w, 22.0);
    let tog_hov = hover == Some(AgentHit::TreeToggleAllTools);
    let tog_bg = if show_all_tools {
        ui::tinted_surface(p.popup_bg, p.accent, 0.14)
    } else if tog_hov {
        p.hover
    } else {
        ui::soft_surface(p)
    };
    ui::draw_bordered_card(
        frame,
        tog_r,
        RADIUS_ROW + 1.0,
        if show_all_tools {
            p.accent.alpha(0.35)
        } else {
            ui::soft_divider(p)
        },
        tog_bg,
        filter_bar,
    );
    ui_text_small(
        frame,
        app,
        tog_r.x + 9.0,
        tog_r,
        toggle_lbl,
        if show_all_tools || tog_hov {
            p.accent
        } else {
            p.text_muted
        },
        tog_r,
    );
    app.hits.agent.push(tog_r, AgentHit::TreeToggleAllTools);

    let sum_txt = truncate_end(
        frame,
        &visible_summary,
        app.fonts.ui_small,
        (tog_r.x - 10.0 - filter_bar.x).max(24.0),
    );
    ui_text_small(frame, app, filter_bar.x + 2.0, filter_bar, &sum_txt, p.text_dim, filter_bar);

    // 2. 分支树滚动列表区
    let list_y = filter_bar.bottom() + 6.0;
    let list_h = (body.bottom() - 40.0 - list_y).max(48.0);
    let list = Rect::new(body.x, list_y, body.w, list_h);
    let row_h = 30.0;
    let cap = (list.h / row_h).floor().max(1.0) as usize;
    let total_rows = rows.len();
    let max_start = total_rows.saturating_sub(cap);
    let start = scroll.min(max_start);
    let has_bar = total_rows > cap;
    let row_w = (list.w - if has_bar { 10.0 } else { 0.0 }).max(40.0);

    let mut y = list.y;
    for (row_idx, item) in rows.iter().enumerate().skip(start).take(cap) {
        let row = Rect::new(list.x, y, row_w, row_h - 3.0);
        let hit = AgentHit::TreeItem(row_idx);
        let is_selected = row_idx == selected;
        if is_selected {
            frame.rect_clipped(
                row,
                RADIUS_ROW + 4.0,
                ui::neutral_selected(p, p.popup_bg),
                list,
            );
        } else if hover == Some(hit) {
            frame.rect_clipped(row, RADIUS_ROW + 4.0, p.hover, list);
        }

        let rcy = row.y + row.h / 2.0;
        match item {
            TreeDisplayRow::ToolGroup {
                visual_depth,
                expanded,
                on_active_path,
                summary,
                ..
            } => {
                draw_guides(frame, row, *visual_depth, p);
                let x0 = row.x + 12.0 + *visual_depth as f32 * 14.0;
                let ink = if *expanded || hover == Some(hit) {
                    p.text_muted
                } else {
                    p.text_dim
                };
                icons::chevron(
                    frame,
                    (x0, rcy),
                    4.8,
                    if *expanded {
                        Direction::Down
                    } else {
                        Direction::Right
                    },
                    ink,
                    row,
                );
                let bx = ui::draw_pill_badge(
                    app,
                    frame,
                    x0 + 10.0,
                    rcy,
                    "工具",
                    ui::soft_surface(p),
                    Some(ui::soft_divider(p)),
                    if *on_active_path { p.git_added } else { p.text_dim },
                    row,
                );
                let sum_x = bx + 8.0;
                let sum_w = (row.right() - 10.0 - sum_x).max(20.0);
                let lbl = truncate_end(frame, summary, app.fonts.ui_small, sum_w);
                ui_text_small(frame, app, sum_x, row, &lbl, ink, row);
            }
            TreeDisplayRow::Node {
                node_idx,
                visual_depth,
                is_tool_child,
            } => {
                if let Some(node) = nodes_snapshot.get(*node_idx) {
                    draw_guides(frame, row, *visual_depth, p);
                    let dot_x = row.x + 12.0 + *visual_depth as f32 * 14.0;
                    let dot_col = if node.is_active_leaf {
                        p.accent
                    } else if node.on_active_path {
                        p.git_added
                    } else {
                        p.text_dim
                    };
                    agent_icons::status_dot(
                        frame,
                        (dot_x, rcy),
                        if *is_tool_child { 2.2 } else { 2.8 },
                        dot_col,
                        row,
                    );

                    let badge = node.kind.badge();
                    let bx = ui::draw_pill_badge(
                        app,
                        frame,
                        dot_x + 10.0,
                        rcy,
                        badge,
                        ui::soft_surface(p),
                        Some(ui::soft_divider(p)),
                        if *is_tool_child { p.text_dim } else { dot_col },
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
                    let text_col = if *is_tool_child { p.text_muted } else { p.text };
                    ui_text_small(frame, app, sum_x, row, &label, text_col, row);
                }
            }
        }
        app.hits.agent.push(row, hit);
        y += row_h;
    }

    // 3. 可点击跳转与拖拽的原生滚动条
    if has_bar && list.h > 28.0 {
        let track = Rect::new(
            list.right() - SCROLLBAR_THUMB,
            list.y + 2.0,
            SCROLLBAR_THUMB,
            (list.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            start as f32 * row_h,
            total_rows as f32 * row_h,
            list.h,
            row_h,
            list,
        );
    }

    // 4. 底部操作栏：分叉勾选 + 确认跳转按钮（选中折叠分组时提示点击展开）
    let can_confirm = matches!(rows.get(selected), Some(TreeDisplayRow::Node { .. }));
    let foot_y = body.bottom() - 30.0;
    let fork_row = Rect::new(body.x, foot_y, 206.0, 30.0);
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
        fork_mode.then_some(true),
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

    let btn_label = if fork_mode {
        "创建分支会话"
    } else {
        "原地切换至此节点"
    };
    let confirm_r = Rect::new(body.right() - 138.0, foot_y, 138.0, 30.0);
    draw_action_button(
        app,
        frame,
        confirm_r,
        btn_label,
        ButtonRole::Primary,
        can_confirm,
        hover == Some(AgentHit::TreeConfirm),
    );
    app.hits.agent.push(confirm_r, AgentHit::TreeConfirm);
}

/// 按压缩分支层级绘制克制树形竖直导引线。
fn draw_guides(frame: &mut Frame<'_>, row: Rect, depth: usize, p: &crate::theme::Palette) {
    for d in 0..depth.min(6) {
        let guide_x = row.x + 12.0 + d as f32 * 14.0;
        frame.rect_clipped(
            Rect::new(guide_x, row.y + 2.0, 1.0, row.h - 4.0),
            0.0,
            ui::soft_divider(p),
            row,
        );
    }
}
