//! 【Winc Agent】【文件改动分组卡片与内联小 Diff】参考 Synara Edited Files 视觉语言：
//! - 12px 细描边圆角卡，顶栏展示改动汇总、`+N -M` 与折叠箭头；
//! - 单文件编辑默认展示紧凑内联小 Diff（绿底 `+` 行 / 红底 `-` 行 / 灰上下文行），多文件展开后逐文件预览；
//! - 点击任意文件行仍可直接跳转 Winc 原生并排 `DiffView` 标签页。

use cpui_render::{Font, Frame, Rect};
use winc_agent::acp::ToolDiff;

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

/// 单文件改动卡片精简顶栏高度（逻辑像素）。
const SINGLE_DIFF_HEADER_H: f32 = 32.0;
/// 多文件改动卡片头部高度（逻辑像素）。
const DIFF_CARD_HEADER_H: f32 = 34.0;
/// 多文件改动卡片内单行文件条目高度（逻辑像素）。
const DIFF_CARD_ROW_H: f32 = 28.0;
/// 内联小 Diff 单行等宽高度（逻辑像素）。
const MINI_DIFF_LINE_H: f32 = 16.5;

/// 内联小 Diff 单行类型。
#[derive(Clone, Copy, PartialEq, Eq)]
enum MiniDiffTag {
    Context,
    Removed,
    Added,
}

/// 生成单份文件差异的紧凑小 Diff 片段（自动剥离未变首尾，仅保留变动区与前后各 1 行上下文）。
fn build_mini_diff(diff: &ToolDiff, max_lines: usize) -> (Vec<(MiniDiffTag, String)>, bool) {
    let old_lines: Vec<&str> = diff.old_text.lines().collect();
    let new_lines: Vec<&str> = diff.new_text.lines().collect();
    if old_lines == new_lines {
        return (Vec::new(), false);
    }

    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < old_lines.len().saturating_sub(prefix)
        && suffix < new_lines.len().saturating_sub(prefix)
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mut out = Vec::new();
    if prefix > 0 {
        out.push((MiniDiffTag::Context, old_lines[prefix - 1].to_owned()));
    }
    let old_end = old_lines.len().saturating_sub(suffix);
    let new_end = new_lines.len().saturating_sub(suffix);
    for &line in &old_lines[prefix..old_end] {
        out.push((MiniDiffTag::Removed, line.to_owned()));
    }
    for &line in &new_lines[prefix..new_end] {
        out.push((MiniDiffTag::Added, line.to_owned()));
    }
    if suffix > 0 {
        out.push((MiniDiffTag::Context, old_lines[old_end].to_owned()));
    }
    let truncated = out.len() > max_lines;
    if truncated {
        out.truncate(max_lines);
    }
    (out, truncated)
}

/// 判断当前改动卡片是否应展示内联小 Diff（单文件编辑默认展示紧凑小 Diff，多文件点击展开后展示）。
fn shows_inline_mini_diff(args: &ToolViewArgs<'_>, is_open: bool) -> bool {
    if args.diffs.len() == 1 {
        !is_open
    } else {
        is_open
    }
}

/// 计算单份小 Diff 块高度（无实质改动行时返回 `0.0`）。
fn mini_diff_box_height(diff: &ToolDiff, max_lines: usize, flush: bool) -> f32 {
    let (lines, truncated) = build_mini_diff(diff, max_lines);
    if lines.is_empty() {
        return 0.0;
    }
    let extra = if flush { 9.0 } else { 15.0 };
    lines.len() as f32 * MINI_DIFF_LINE_H + if truncated { 18.0 } else { 0.0 } + extra
}

/// 估算改动文件分组卡片占用的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let show_mini = shows_inline_mini_diff(args, is_open);
    let mut h = if args.diffs.len() == 1 {
        // 单文件改动：合并为单行顶栏 + 直接衔接精简内联小 Diff，去除冗余重复文件行
        let mut sh = SINGLE_DIFF_HEADER_H;
        if show_mini {
            sh += mini_diff_box_height(&args.diffs[0], 10, true);
        }
        sh
    } else {
        let extra_diff_row = if args.diffs.len() > 6 { 24.0 } else { 0.0 };
        let mut mh = DIFF_CARD_HEADER_H
            + args.diffs.len().min(6) as f32 * DIFF_CARD_ROW_H
            + extra_diff_row;
        if show_mini {
            for diff in args.diffs.iter().take(3) {
                mh += mini_diff_box_height(diff, 6, false);
            }
        }
        mh
    };
    h += measure_console_output_height(app, frame, args.entry_id, args.output, is_open, content_w);
    h += measure_tool_images_height(app, args.entry_id, args.images, args.image_collapsed);
    h + 4.0
}

/// 绘制精简版改动文件卡片及内联小 Diff 预览（单文件去重单顶栏；多文件分组列表）。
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
    let show_mini = shows_inline_mini_diff(args, is_open);

    // 1. 外层 12px 细描边圆角卡片容器
    ui::draw_bordered_card(
        frame,
        rect,
        ui::RADIUS_SURFACE,
        ui::hairline(p),
        ui::elevated_surface(p),
        clip,
    );

    // 2. 单文件编辑极简分支：仅 1 行文件顶栏（类型图标 + 相对短路径 + `+N -M` + 对比 + 折叠）直连小 Diff
    let mut y = if args.diffs.len() == 1 {
        let diff = &args.diffs[0];
        let diff_idx = app.hits.agent.tool_diffs.len();
        app.hits.agent.tool_diffs.push(diff.clone());
        let diff_hit = AgentHit::ToolDiffOpen(diff_idx);

        let head = Rect::new(
            rect.x + 1.0,
            rect.y + 1.0,
            (rect.w - 2.0).max(0.0),
            SINGLE_DIFF_HEADER_H - 1.0,
        );
        let hcy = head.y + head.h / 2.0;

        // 2.1 右侧折叠小箭头（独立点击区，用于收起/展开内联小 Diff）
        let toggle_r = Rect::new(head.right() - 26.0, head.y + 3.0, 22.0, head.h - 6.0);
        let tog_hov = hover == Some(hit);
        if tog_hov {
            frame.rect_clipped(toggle_r, RADIUS_ROW, p.hover, clip);
        }
        icons::chevron(
            frame,
            (toggle_r.x + toggle_r.w / 2.0, hcy),
            5.0,
            if show_mini {
                Direction::Down
            } else {
                Direction::Right
            },
            if tog_hov { p.text } else { p.text_dim },
            clip,
        );

        let right_edge = draw_status_mark(frame, p, args.status, toggle_r.x - 6.0, hcy, clip);
        let (da, dr) = ui::diff_line_stats(diff);
        let counts_left =
            ui::draw_diff_counts_right(app, frame, right_edge, head, da, dr, clip);

        // 2.2 左侧文件图标 + 简洁相对路径（整段点击直接打开原生并排 DiffView）
        let open_r = Rect::new(
            head.x + 2.0,
            head.y + 2.0,
            (toggle_r.x - head.x - 4.0).max(24.0),
            head.h - 4.0,
        );
        let open_hov = hover == Some(diff_hit);
        if open_hov {
            frame.rect_clipped(open_r, RADIUS_ROW, p.hover, clip);
        }
        let fx = draw_file_icon(frame, p, (head.x + 12.0, hcy), &diff.path, clip) + 6.0;
        let rel = ui::display_rel_path(app, &diff.path);
        let path_txt = ellipsize(
            frame,
            &rel,
            app.fonts.ui_small,
            (counts_left - 10.0 - fx).max(16.0),
        );
        ui_text_small(
            frame,
            app,
            fx,
            head,
            &path_txt,
            if open_hov { p.text } else { p.text_muted },
            clip,
        );
        app.hits.agent.push(open_r.intersect(clip), diff_hit);
        app.hits.agent.push(toggle_r.intersect(clip), hit);

        let mut cy = rect.y + SINGLE_DIFF_HEADER_H;
        if show_mini {
            cy = draw_mini_diff_box(app, frame, diff, 10, rect, cy, diff_hit, true, clip);
        }
        cy
    } else {
        // 3. 多文件编辑分支：简洁汇总顶栏 + 相对路径列表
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
            if show_mini {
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

        let heading = format!("已编辑 {} 个文件", args.diffs.len());
        let text_x = head.x + 27.0;
        let txt = truncate_end(
            frame,
            &heading,
            app.fonts.ui_small,
            (counts_left - 10.0 - text_x).max(20.0),
        );
        ui_text_small(frame, app, text_x, head, &txt, p.text, clip);
        app.hits.agent.push(head.intersect(clip), hit);

        let mut cy = rect.y + DIFF_CARD_HEADER_H;
        for (file_i, diff) in args.diffs.iter().take(6).enumerate() {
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
                if hovered { p.text } else { p.text_muted },
                clip,
            );
            app.hits.agent.push(row.intersect(clip), diff_hit);
            cy += DIFF_CARD_ROW_H;

            if show_mini && file_i < 3 {
                cy = draw_mini_diff_box(app, frame, diff, 6, rect, cy, diff_hit, false, clip);
            }
        }
        if args.diffs.len() > 6 {
            frame.rect_clipped(
                Rect::new(rect.x + 1.0, cy, (rect.w - 2.0).max(0.0), 1.0),
                0.0,
                ui::soft_divider(p),
                clip,
            );
            let more_row = Rect::new(rect.x + 12.0, cy + 1.0, (rect.w - 24.0).max(20.0), 23.0);
            let more_txt = format!("还有 {} 个改动文件（可在右上角改动面板查看）", args.diffs.len() - 6);
            let truncated = truncate_end(frame, &more_txt, app.fonts.ui_small, more_row.w);
            ui_text_small(frame, app, more_row.x, more_row, &truncated, p.text_dim, clip);
            cy += 24.0;
        }
        cy
    };

    // 4. 可选展开输出框与内联图像附件
    y += 2.0;
    y = draw_console_output(app, frame, args.entry_id, args.output, is_open, rect, y, clip);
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

/// 绘制等宽内联小 Diff 代码区（`flush` 为真时贴合外卡无缝衔接，减少套娃边框）。
#[allow(clippy::too_many_arguments)]
fn draw_mini_diff_box(
    app: &mut App,
    frame: &mut Frame<'_>,
    diff: &ToolDiff,
    max_lines: usize,
    rect: Rect,
    y: f32,
    diff_hit: AgentHit,
    flush: bool,
    clip: Rect,
) -> f32 {
    let (lines, truncated) = build_mini_diff(diff, max_lines);
    if lines.is_empty() {
        return y;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let pad_v = if flush { 4.0 } else { 5.0 };
    let box_h =
        lines.len() as f32 * MINI_DIFF_LINE_H + if truncated { 18.0 } else { 0.0 } + pad_v * 2.0;
    let well = if flush {
        frame.rect_clipped(
            Rect::new(rect.x + 1.0, y, (rect.w - 2.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
        let w = Rect::new(rect.x + 1.0, y + 1.0, (rect.w - 2.0).max(20.0), box_h);
        frame.rect_clipped(w, ui::RADIUS_SURFACE - 2.0, ui::soft_surface(p), clip);
        w
    } else {
        let w = Rect::new(rect.x + 10.0, y + 1.0, (rect.w - 20.0).max(30.0), box_h);
        ui::draw_bordered_card(
            frame,
            w,
            RADIUS_ROW + 2.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            clip,
        );
        w
    };

    let mono = Font::mono(app.fonts.ui_small);
    let text_w = (well.w - 22.0).max(24.0);
    let mut ly = well.y + pad_v;
    for (tag, code) in &lines {
        let row = Rect::new(well.x + 1.0, ly, (well.w - 2.0).max(16.0), MINI_DIFF_LINE_H);
        let (bg, prefix, fg) = match tag {
            MiniDiffTag::Added => (
                Some(p.git_added.alpha(if p.dark { 0.14 } else { 0.10 })),
                "+ ",
                p.git_added,
            ),
            MiniDiffTag::Removed => (
                Some(p.error.alpha(if p.dark { 0.14 } else { 0.10 })),
                "- ",
                p.error,
            ),
            MiniDiffTag::Context => (None, "  ", p.text_dim),
        };
        if let Some(fill) = bg {
            frame.rect_clipped(row, 0.0, fill, well);
        }
        let full = format!("{prefix}{code}");
        let shown = truncate_end(frame, &full, app.fonts.ui_small, text_w);
        let base = row.y + (row.h + app.fonts.ui_small * 0.72) / 2.0;
        frame.text(mono, (well.x + 10.0, base), &shown, fg, well);
        ly += MINI_DIFF_LINE_H;
    }
    if truncated {
        let foot = Rect::new(well.x + 10.0, ly + 1.0, text_w, 16.0);
        ui_text_small(frame, app, foot.x, foot, "查看完整 Diff 对比 ›", p.text_dim, well);
    }
    app.hits.agent.push(well.intersect(clip), diff_hit);
    if flush {
        well.bottom()
    } else {
        well.bottom() + 5.0
    }
}
