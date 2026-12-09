//! 【Winc Agent】【会话分支树局部浮层】`/tree` 会话分支树检查器：
//! - 锚定在 Agent 主工作区内（无全局暗幕）；
//! - 贯通连续的 1px 矢量树形连线（主干 `│`、分叉肘线 `├─`/`└─` 与激活路径高亮着色）；
//! - 默认将高频工具调用与工具结果折叠为可点击展开的「工具」分组行，底部附选中节点实时摘要预览。

use cpui_render::{Font, Frame, Rect, Stroke};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::modals::TreeDisplayRow;
use crate::app::agent::tree_view::TreeRowTopology;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, draw_button, truncate_end, ui_text_small};

/// 树形缩进单列步进宽度（逻辑像素）。
const TREE_INDENT_STEP: f32 = 18.0;
/// 根节点圆点基准横坐标偏移（相对行左缘）。
const TREE_BASE_X: f32 = 14.0;
/// 树列表单行槽高（逻辑像素）。
const TREE_ROW_H: f32 = 30.0;

/// 绘制 `/tree` 会话分支树局部浮层内容（含贯通矢量树线、节点详情预览与可点击拖拽滚动条）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 局部浮层卡片外框
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    // 1. 临时移出分支树状态，零克隆直借 `tree.snapshot.nodes` 与已缓存 `display_rows()`
    let Some(AgentModal::Tree(tree)) = app.agent.modal.take() else {
        return;
    };
    let title = format!(
        "会话分支树 · {} 节点 / {} 分支",
        tree.snapshot.total_entries, tree.snapshot.branch_count
    );
    let show_all_tools = tree.show_all_tools;
    let fork_mode = tree.fork_mode;
    let selected = tree.selected;
    let scroll = tree.scroll;
    let rows = tree.display_rows();
    let nodes_snapshot = &tree.snapshot.nodes;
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

    // 1. 顶部轻量过滤栏：显示可见行数统计 + 「展开全部工具 / 折叠工具节点」切换开关
    let filter_bar = Rect::new(body.x, body.y, body.w, 24.0);
    let visible_summary = if show_all_tools {
        format!("全部节点 · {} 行（绿线为当前激活分支）", rows.len())
    } else {
        format!("分支主干 · {} 行（已折叠工具节点，点击展开）", rows.len())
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
        ui::tinted_surface(p.popup_bg, p.accent, if tog_hov { 0.22 } else { 0.14 })
    } else if tog_hov {
        ui::hover_over(ui::soft_surface(p), p)
    } else {
        ui::soft_surface(p)
    };
    let tog_bd = if show_all_tools {
        p.accent.alpha(if tog_hov { 0.55 } else { 0.35 })
    } else if tog_hov {
        ui::hairline(p)
    } else {
        ui::soft_divider(p)
    };
    ui::draw_bordered_card(frame, tog_r, RADIUS_ROW + 1.0, tog_bd, tog_bg, filter_bar);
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
    ui_text_small(
        frame,
        app,
        filter_bar.x + 2.0,
        filter_bar,
        &sum_txt,
        p.text_dim,
        filter_bar,
    );

    // 2. 分支树滚动列表区（底部预留选中节点预览条与动作栏）
    let preview_h = 40.0;
    let footer_h = 34.0;
    let list_y = filter_bar.bottom() + 6.0;
    let list_h = (body.bottom() - preview_h - footer_h - 10.0 - list_y).max(60.0);
    let list = Rect::new(body.x, list_y, body.w, list_h);
    let cap = (list.h / TREE_ROW_H).floor().max(1.0) as usize;
    let total_rows = rows.len();
    let max_start = total_rows.saturating_sub(cap);
    let start = scroll.min(max_start);
    let has_bar = total_rows > cap;
    let row_w = (list.w - if has_bar { 10.0 } else { 0.0 }).max(40.0);

    let mut y = list.y;
    for (row_idx, item) in rows.iter().enumerate().skip(start).take(cap) {
        let slot = Rect::new(list.x, y, row_w, TREE_ROW_H);
        let row = Rect::new(list.x, y + 1.0, row_w, TREE_ROW_H - 2.0);
        let hit = AgentHit::TreeItem(row_idx);
        let is_selected = row_idx == selected;
        if is_selected {
            frame.rect_clipped(
                row,
                RADIUS_ROW + 3.0,
                ui::neutral_selected(p, p.popup_bg),
                list,
            );
        } else if hover == Some(hit) {
            frame.rect_clipped(row, RADIUS_ROW + 3.0, p.hover, list);
        }

        let topo = item.topo();
        let rcy = slot.y + slot.h / 2.0;
        let dot_x = slot.x + TREE_BASE_X + topo.depth as f32 * TREE_INDENT_STEP;

        // 先绘贯通树形连线（覆盖整个 slot 高度，上下行严丝合缝衔接）
        draw_tree_connectors(frame, slot, topo, dot_x, rcy, p, list);

        match item {
            TreeDisplayRow::ToolGroup {
                expanded,
                count,
                summary,
                ..
            } => {
                let ink = if *expanded || hover == Some(hit) {
                    p.text_muted
                } else {
                    p.text_dim
                };
                // 分组节点使用圆角小底框承托折叠箭头，清晰打断主干竖线
                let chev_box = Rect::new(dot_x - 6.0, rcy - 6.0, 12.0, 12.0);
                frame.rect_clipped(chev_box, 3.0, p.popup_bg, list);
                icons::chevron(
                    frame,
                    (dot_x, rcy),
                    4.8,
                    if *expanded {
                        Direction::Down
                    } else {
                        Direction::Right
                    },
                    if topo.on_active_path { p.git_added } else { ink },
                    list,
                );
                let badge = format!("工具 ×{count}");
                let bx = ui::draw_pill_badge(
                    app,
                    frame,
                    dot_x + 11.0,
                    rcy,
                    &badge,
                    ui::soft_surface(p),
                    Some(ui::soft_divider(p)),
                    if topo.on_active_path { p.git_added } else { p.text_dim },
                    row,
                );
                let sum_x = bx + 8.0;
                let sum_w = (row.right() - 10.0 - sum_x).max(20.0);
                let lbl = truncate_end(frame, summary, app.fonts.ui_small, sum_w);
                ui_text_small(frame, app, sum_x, row, &lbl, ink, row);
            }
            TreeDisplayRow::Node {
                node_idx,
                is_tool_child,
                ..
            } => {
                if let Some(node) = nodes_snapshot.get(*node_idx) {
                    let dot_col = if node.is_active_leaf {
                        p.accent
                    } else if node.on_active_path {
                        p.git_added
                    } else {
                        p.text_dim
                    };
                    let radius = if node.is_active_leaf {
                        3.6
                    } else if *is_tool_child {
                        2.3
                    } else {
                        3.0
                    };
                    // 节点圆点底衬遮罩使连线在圆点边缘干净收口
                    frame.rect_clipped(
                        Rect::new(dot_x - radius - 1.2, rcy - radius - 1.2, (radius + 1.2) * 2.0, (radius + 1.2) * 2.0),
                        radius + 1.2,
                        p.popup_bg,
                        list,
                    );
                    agent_icons::status_dot(frame, (dot_x, rcy), radius, dot_col, list);

                    let badge = node.kind.badge();
                    let bx = ui::draw_pill_badge(
                        app,
                        frame,
                        dot_x + 11.0,
                        rcy,
                        badge,
                        ui::soft_surface(p),
                        Some(ui::soft_divider(p)),
                        if *is_tool_child { p.text_dim } else { dot_col },
                        row,
                    );

                    // 右侧状态标记（当前叶节点「当前」徽标 / 分叉点「N 分支」徽标）
                    let mut right_edge = row.right() - 8.0;
                    if node.is_active_leaf {
                        let cw = ui::measure_pill_w(app, frame, "当前");
                        ui::draw_pill_badge(
                            app,
                            frame,
                            right_edge - cw,
                            rcy,
                            "当前",
                            ui::tinted_surface(p.popup_bg, p.accent, 0.14),
                            Some(p.accent.alpha(0.32)),
                            p.accent,
                            row,
                        );
                        right_edge -= cw + 6.0;
                    } else if topo.branch_children > 1 {
                        let br = format!("{} 分支", topo.branch_children);
                        let bw = ui::measure_pill_w(app, frame, &br);
                        ui::draw_pill_badge(
                            app,
                            frame,
                            right_edge - bw,
                            rcy,
                            &br,
                            ui::soft_surface(p),
                            Some(ui::soft_divider(p)),
                            p.text_dim,
                            row,
                        );
                        right_edge -= bw + 6.0;
                    }

                    let sum_x = bx + 8.0;
                    let sum_w = (right_edge - sum_x).max(20.0);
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
        y += TREE_ROW_H;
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
            start as f32 * TREE_ROW_H,
            total_rows as f32 * TREE_ROW_H,
            list.h,
            TREE_ROW_H,
            list,
        );
    }

    // 4. 选中节点紧凑预览条（展示节点 ID、类型与摘要，避免误跳）
    let prev_r = Rect::new(body.x, list.bottom() + 6.0, body.w, preview_h);
    ui::draw_bordered_card(
        frame,
        prev_r,
        RADIUS_ROW + 2.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        body,
    );
    let preview_text = match rows.get(selected) {
        Some(TreeDisplayRow::Node { node_idx, .. }) => nodes_snapshot.get(*node_idx).map_or_else(
            || "选择一个节点以预览详情".to_owned(),
            |n| {
                let first_line = n
                    .summary
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .unwrap_or(&n.short_id);
                format!("#{} · [{}]  {}", n.short_id, n.kind.badge(), first_line)
            },
        ),
        Some(TreeDisplayRow::ToolGroup { count, summary, .. }) => {
            format!("工具折叠组（{count} 项）：{summary} · 点击展开查看组内节点")
        }
        None => "当前会话暂无树节点".to_owned(),
    };
    let prev_shown = truncate_end(frame, &preview_text, app.fonts.ui_small, prev_r.w - 20.0);
    ui_text_small(frame, app, prev_r.x + 10.0, prev_r, &prev_shown, p.text_muted, prev_r);

    // 5. 底部操作栏：分叉勾选 + 确认跳转按钮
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
    let confirm_w = ui::action_button_w(app, frame, btn_label, 124.0).min((body.w * 0.55).max(110.0));
    let confirm_r = Rect::new(body.right() - confirm_w, foot_y, confirm_w, 30.0);
    draw_action_button(
        app,
        frame,
        confirm_r,
        btn_label,
        ButtonRole::Primary,
        can_confirm,
        can_confirm && hover == Some(AgentHit::TreeConfirm),
    );
    if can_confirm {
        app.hits.agent.push(confirm_r, AgentHit::TreeConfirm);
    }
    app.agent.modal = Some(AgentModal::Tree(tree));
}

/// 绘制贯通连续的 1px 矢量树形分支连线（祖先持续竖线 `│`、同列直干、分叉肘线 `├─`/`└─` 与向下子干）。
fn draw_tree_connectors(
    frame: &mut Frame<'_>,
    slot: Rect,
    topo: &TreeRowTopology,
    dot_x: f32,
    rcy: f32,
    p: &Palette,
    clip: Rect,
) {
    let neutral = ui::hairline(p);
    let active_col = p.git_added.alpha(if p.dark { 0.72 } else { 0.65 });
    let own_col = if topo.on_active_path { active_col } else { neutral };
    let top = slot.y;
    let bot = slot.bottom();

    // 1. 祖先列 `0..depth` 中尚未闭合的同级分支持续竖线 `│`
    let mut neutral_strokes: Vec<Stroke> = Vec::new();
    let mut own_strokes: Vec<Stroke> = Vec::new();

    for (d, &continues) in topo.ancestor_continues.iter().enumerate() {
        if continues {
            let x = (slot.x + TREE_BASE_X + d as f32 * TREE_INDENT_STEP).round() + 0.5;
            neutral_strokes.push(Stroke::Line(x, top, x, bot));
        }
    }

    // 2. 当前行承接父节点的连线：同列线性主干用垂直贯通线；分叉新列用 `├─` 或 `└─` 折角肘线
    let cx = dot_x.round() + 0.5;
    if topo.has_parent {
        if topo.same_column_as_parent {
            own_strokes.push(Stroke::Line(cx, top, cx, rcy));
        } else if topo.depth > 0 {
            let parent_x =
                (slot.x + TREE_BASE_X + (topo.depth - 1) as f32 * TREE_INDENT_STEP).round() + 0.5;
            own_strokes.push(Stroke::Line(parent_x, top, parent_x, rcy));
            if !topo.is_last_child {
                neutral_strokes.push(Stroke::Line(parent_x, rcy, parent_x, bot));
            }
            own_strokes.push(Stroke::Line(parent_x, rcy, cx, rcy));
        }
    }

    // 3. 当前行向下方子节点延伸的半段竖线
    if topo.has_child_below {
        own_strokes.push(Stroke::Line(cx, rcy, cx, bot));
    }

    if !neutral_strokes.is_empty() {
        frame.stroke(&neutral_strokes, 1.2, neutral, clip);
    }
    if !own_strokes.is_empty() {
        frame.stroke(&own_strokes, 1.35, own_col, clip);
    }
}
