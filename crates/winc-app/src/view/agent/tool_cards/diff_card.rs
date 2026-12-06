//! 【Winc Agent】【文件改动分组卡片】参考 Synara Edited Files 视觉语言：
//! - 12px 细描边圆角卡，顶栏展示改动汇总、`+N -M` 与折叠箭头；
//! - 内部以极淡 1px 分隔线列出文件图标、简短相对路径、行差计数与 Diff 跳转入口；
//! - 超过 6 个文件时在底部展示汇总引导行，并兼容展开输出与内联图片附件。

use cpui_render::{Frame, Rect};

use super::{ToolViewArgs, draw_status_mark, is_tool_open};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::agent::icons as agent_icons;
use crate::view::agent::tool_card::{
    draw_console_output, draw_tool_images, measure_console_output_height,
    measure_tool_images_height,
};
use crate::view::agent::ui;
use crate::view::{draw_file_icon, ellipsize, truncate_end, ui_text_small};

/// 文件改动卡片头部高度（逻辑像素）。
const DIFF_CARD_HEADER_H: f32 = 36.0;
/// 文件改动卡片内单行文件条目高度（逻辑像素）。
const DIFF_CARD_ROW_H: f32 = 30.0;

/// 估算改动文件分组卡片占用的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let extra_diff_row = if args.diffs.len() > 6 { 24.0 } else { 0.0 };
    let mut h = DIFF_CARD_HEADER_H
        + args.diffs.len().min(6) as f32 * DIFF_CARD_ROW_H
        + extra_diff_row;
    h += measure_console_output_height(app, frame, args.output, is_open, content_w);
    h += measure_tool_images_height(app, args.entry_id, args.images, args.image_collapsed);
    h + 4.0
}

/// 绘制 Synara 标志性改动文件分组卡片。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ToolToggle(args.entry_id);
    let is_open = is_tool_open(app, args);

    // 1. 外层 12px 细描边浮起卡片容器
    ui::draw_bordered_card(
        frame,
        rect,
        ui::RADIUS_SURFACE,
        ui::hairline(p),
        ui::elevated_surface(p),
        clip,
    );

    // 2. 卡片顶栏：编辑文件图标 + 标题 + 累计 +N -M + 右侧折叠箭头
    let head = Rect::new(
        rect.x + 1.0,
        rect.y + 1.0,
        (rect.w - 2.0).max(0.0),
        DIFF_CARD_HEADER_H - 1.0,
    );
    if hover == Some(hit) {
        frame.rect_clipped(head.inset(2.0, 2.0), RADIUS_ROW, p.hover, clip);
    }
    let hcy = head.y + head.h / 2.0;
    agent_icons::file_diff_mark(frame, (head.x + 14.0, hcy), p.text_muted, clip);

    let chevron_x = head.right() - 12.0;
    let right_edge = draw_status_mark(frame, p, args.status, chevron_x - 10.0, hcy, clip);
    icons::chevron(
        frame,
        (chevron_x, hcy),
        5.0,
        if is_open {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_dim,
        clip,
    );

    let (tot_add, tot_rem) = ui::sum_diff_stats(args.diffs);
    let counts_left =
        ui::draw_diff_counts_right(app, frame, right_edge, head, tot_add, tot_rem, clip);

    let heading = if args.title.trim().is_empty() {
        format!("已编辑 {} 个文件", args.diffs.len())
    } else {
        args.title.to_owned()
    };
    let text_x = head.x + 27.0;
    let txt = truncate_end(
        frame,
        &heading,
        app.fonts.ui_small,
        (counts_left - 10.0 - text_x).max(20.0),
    );
    ui_text_small(frame, app, text_x, head, &txt, p.text, clip);
    app.hits.agent.push(head.intersect(clip), hit);

    // 3. 内部文件行列表（极淡 1px 顶部分隔线 + 文件图标 + 简短路径 + 绿/红行差 + 右箭头）
    let mut y = rect.y + DIFF_CARD_HEADER_H;
    for diff in args.diffs.iter().take(6) {
        frame.rect_clipped(
            Rect::new(rect.x + 1.0, y, (rect.w - 2.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
        let row = Rect::new(
            rect.x + 3.0,
            y + 1.0,
            (rect.w - 6.0).max(20.0),
            DIFF_CARD_ROW_H - 2.0,
        );
        let diff_idx = app.hits.agent.tool_diffs.len();
        app.hits.agent.tool_diffs.push(diff.clone());
        let diff_hit = AgentHit::ToolDiffOpen(diff_idx);
        let hovered = hover == Some(diff_hit);
        if hovered {
            frame.rect_clipped(row, RADIUS_ROW, p.hover, clip);
        }
        let rcy = row.y + row.h / 2.0;
        let fx = draw_file_icon(frame, p, (row.x + 10.0, rcy), &diff.path, clip) + 6.0;
        icons::chevron(
            frame,
            (row.right() - 9.0, rcy),
            4.8,
            Direction::Right,
            if hovered { p.text_muted } else { p.text_dim },
            clip,
        );
        let (da, dr) = ui::diff_line_stats(diff);
        let counts_x = ui::draw_diff_counts_right(app, frame, row.right() - 20.0, row, da, dr, clip);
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
            if hovered { p.text } else { p.text_muted },
            clip,
        );
        app.hits.agent.push(row.intersect(clip), diff_hit);
        y += DIFF_CARD_ROW_H;
    }
    if args.diffs.len() > 6 {
        frame.rect_clipped(
            Rect::new(rect.x + 1.0, y, (rect.w - 2.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
        let more_row = Rect::new(rect.x + 12.0, y + 1.0, (rect.w - 24.0).max(20.0), 23.0);
        let more_txt = format!("还有 {} 个改动文件（可在顶部改动汇总查看）", args.diffs.len() - 6);
        let truncated = truncate_end(frame, &more_txt, app.fonts.ui_small, more_row.w);
        ui_text_small(frame, app, more_row.x, more_row, &truncated, p.text_dim, clip);
        y += 24.0;
    }

    // 4. 可选展开输出框与内联图像附件
    y += 2.0;
    y = draw_console_output(app, frame, args.output, is_open, rect, y, clip);
    let _ = draw_tool_images(
        app,
        frame,
        args.entry_id,
        args.images,
        args.image_collapsed,
        rect,
        y,
        clip,
    );
}
