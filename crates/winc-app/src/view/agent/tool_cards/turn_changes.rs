//! 【Winc Agent】【回合末尾改动文件列表卡片】仅在每轮最终回答正文末尾展示本轮改动文件清单，
//! 不在工具执行阶段或顶部提前暴露改动列表；支持一键折叠/展开与点击任意文件直达原生并排 `DiffView`。

use cpui_render::{Font, Frame, Rect};
use winc_agent::acp::ToolDiff;

use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::{draw_file_icon, ellipsize, truncate_end, ui_text_small};

/// 改动清单卡片顶栏高度（逻辑像素）。
const HEADER_H: f32 = 30.0;
/// 单条改动文件行高度（逻辑像素）。
const FILE_ROW_H: f32 = 27.0;
/// 单张回合汇总卡默认展示的最大文件行数。
const MAX_VISIBLE_FILES: usize = 12;

/// 估算回合末尾改动文件列表卡片占用的逻辑高度。
///
/// 参数:
/// - `app`: 应用状态
/// - `turn_id`: 当前回合唯一标识（通常取末条助手条目 ID）
/// - `diffs`: 本轮去重后的改动文件列表
///
/// 返回:
/// - 卡片逻辑像素高度
pub(in crate::view::agent) fn measure_height(app: &App, turn_id: u64, diffs: &[ToolDiff]) -> f32 {
    if diffs.is_empty() {
        return 0.0;
    }
    if !app.agent.fold_state.is_turn_changes_expanded(turn_id) {
        return HEADER_H + 2.0;
    }
    let visible = diffs.len().min(MAX_VISIBLE_FILES);
    let overflow = if diffs.len() > MAX_VISIBLE_FILES {
        24.0
    } else {
        0.0
    };
    HEADER_H + visible as f32 * FILE_ROW_H + overflow + 2.0
}

/// 绘制回合最终回答末尾的改动文件列表卡片。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `turn_id`: 当前回合唯一标识
/// - `diffs`: 本轮去重后的改动文件列表
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(in crate::view::agent) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    turn_id: u64,
    diffs: &[ToolDiff],
    rect: Rect,
    clip: Rect,
) {
    if diffs.is_empty() {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let expanded = app.agent.fold_state.is_turn_changes_expanded(turn_id);
    let toggle_hit = AgentHit::TurnChangesToggle(turn_id);

    // 1. 12px 极细描边圆角表面容器
    ui::draw_bordered_card(
        frame,
        rect,
        ui::RADIUS_SURFACE,
        ui::hairline(p),
        ui::elevated_surface(p),
        clip,
    );

    // 2. 顶部汇总标题行（改动文件数 + 总增删行数 + 折叠箭头）
    let head = Rect::new(
        rect.x + 1.0,
        rect.y + 1.0,
        (rect.w - 2.0).max(0.0),
        HEADER_H - 1.0,
    );
    let head_hov = hover == Some(toggle_hit);
    if head_hov {
        frame.rect_clipped(head.inset(2.0, 2.0), RADIUS_ROW, p.hover, clip);
    }
    let hcy = head.y + head.h / 2.0;
    agent_icons::file_diff_mark(
        frame,
        (head.x + 14.0, hcy),
        if head_hov { p.text } else { p.text_muted },
        clip,
    );

    let chevron_x = head.right() - 12.0;
    icons::chevron(
        frame,
        (chevron_x, hcy),
        4.8,
        if expanded {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_dim,
        clip,
    );
    let (tot_add, tot_rem) = ui::sum_diff_stats(diffs);
    let counts_left =
        ui::draw_diff_counts_right(app, frame, chevron_x - 10.0, head, tot_add, tot_rem, clip);

    let heading = format!("已改动 {} 个文件", diffs.len());
    let tx = head.x + 27.0;
    let title = truncate_end(
        frame,
        &heading,
        app.fonts.ui_small,
        (counts_left - 10.0 - tx).max(20.0),
    );
    ui_text_small(frame, app, tx, head, &title, p.text, clip);
    app.hits.agent.push(head.intersect(clip), toggle_hit);

    if !expanded {
        return;
    }

    // 3. 逐文件渲染改动清单，点击任意行直达 Winc 原生并排差异对比视图
    let mut cy = rect.y + HEADER_H;
    for diff in diffs.iter().take(MAX_VISIBLE_FILES) {
        frame.rect_clipped(
            Rect::new(rect.x + 1.0, cy, (rect.w - 2.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
        let row = Rect::new(
            rect.x + 3.0,
            cy + 1.0,
            (rect.w - 6.0).max(20.0),
            FILE_ROW_H - 2.0,
        );
        let diff_idx = app.hits.agent.tool_diffs.len();
        app.hits.agent.tool_diffs.push(diff.clone());
        let diff_hit = AgentHit::ToolDiffOpen(diff_idx);
        let row_hov = hover == Some(diff_hit);
        if row_hov {
            frame.rect_clipped(row, RADIUS_ROW, p.hover, clip);
        }
        let rcy = row.y + row.h / 2.0;
        let fx = draw_file_icon(frame, p, (row.x + 10.0, rcy), &diff.path, clip) + 6.0;
        icons::chevron(
            frame,
            (row.right() - 9.0, rcy),
            4.6,
            Direction::Right,
            if row_hov { p.text_muted } else { p.text_dim },
            clip,
        );
        let (da, dr) = ui::diff_line_stats(diff);
        let counts_x =
            ui::draw_diff_counts_right(app, frame, row.right() - 20.0, row, da, dr, clip);
        let rel = ui::display_rel_path(app, &diff.path);
        let path_txt = ellipsize(
            frame,
            &rel,
            app.fonts.ui_small,
            (counts_x - 10.0 - fx).max(16.0),
        );
        ui_text_small(
            frame,
            app,
            fx,
            row,
            &path_txt,
            if row_hov { p.text } else { p.text_muted },
            clip,
        );
        app.hits.agent.push(row.intersect(clip), diff_hit);
        cy += FILE_ROW_H;
    }

    if diffs.len() > MAX_VISIBLE_FILES {
        frame.rect_clipped(
            Rect::new(rect.x + 1.0, cy, (rect.w - 2.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
        let more_row = Rect::new(rect.x + 12.0, cy + 1.0, (rect.w - 24.0).max(20.0), 23.0);
        let more_txt = format!("其余 {} 个改动文件已合并记录", diffs.len() - MAX_VISIBLE_FILES);
        let shown = truncate_end(frame, &more_txt, app.fonts.ui_small, more_row.w);
        ui_text_small(frame, app, more_row.x, more_row, &shown, p.text_dim, clip);
    }

    let _ = Font::ui(app.fonts.ui_small);
}
