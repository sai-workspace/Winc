//! 【Winc Agent】【TUI 风格编辑工具单行与展开 Diff 卡片】参考 `agy-tui/src/ui/rows/tool.rs`：
//! - 默认收起态呈现紧凑去盒化单行：`✓ 编辑 · rows.rs  view/agent  ·  +12 -4 ›`（多文件展示 `✓ 编辑 · rows.rs 等 3 个文件 · +25 -8 ›`），
//!   不提前铺开大块改动文件列表；
//! - 点击单行原地展开为 12px 圆角卡片，展示带绿 `+` / 红 `-` 着色的内联 Diff 预览，点击任意差异区可直达原生并排 `DiffView`。

use cpui_render::{Font, Frame, Rect};
use winc_agent::acp::ToolDiff;
use winc_agent::transcript::ToolLabelStyle;

use super::read_parse::{compact_parent_dir, file_basename, is_status_failed, is_status_running};
use super::{ToolViewArgs, is_tool_open};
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

/// 收起态单行编辑条目高度（逻辑像素，对齐探索与读取单行节奏）。
const COLLAPSED_ROW_H: f32 = 26.0;
/// 展开态顶栏高度（逻辑像素）。
const EXPANDED_HEADER_H: f32 = 30.0;
/// 多文件展开态单行文件头高度（逻辑像素）。
const MULTI_FILE_ROW_H: f32 = 26.0;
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

/// 计算单份内联小 Diff 块逻辑高度（无实质改动行时返回 `0.0`）。
fn mini_diff_box_height(diff: &ToolDiff, max_lines: usize, flush: bool) -> f32 {
    let (lines, truncated) = build_mini_diff(diff, max_lines);
    if lines.is_empty() {
        return 0.0;
    }
    let extra = if flush { 9.0 } else { 15.0 };
    lines.len() as f32 * MINI_DIFF_LINE_H + if truncated { 18.0 } else { 0.0 } + extra
}

/// 为顶部吸顶折叠标题栏提供编辑工具精简标题与总增删统计胶囊。
pub(super) fn sticky_summary(app: &App, args: &ToolViewArgs<'_>) -> (String, Option<String>) {
    let style = app.agent.prefs.tool_labels;
    let verb = edit_verb(args.name, args.status, style);
    let title = if args.diffs.len() == 1 {
        let rel = ui::display_rel_path(app, &args.diffs[0].path);
        format!("{verb} · {rel}")
    } else {
        format!("{verb} · {} 个文件", args.diffs.len())
    };
    let (add, rem) = ui::sum_diff_stats(args.diffs);
    let badge = (add > 0 || rem > 0).then(|| format!("+{add} -{rem}"));
    (title, badge)
}

/// 估算编辑工具卡片（收起态单行 / 展开态 Diff 卡片）占用的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let img_h = measure_tool_images_height(app, args.entry_id, args.images, args.image_collapsed);
    if !is_open && img_h <= 0.0 {
        return COLLAPSED_ROW_H;
    }
    let mut h = EXPANDED_HEADER_H;
    if is_open {
        if args.diffs.len() == 1 {
            h += mini_diff_box_height(&args.diffs[0], 16, true);
        } else {
            let shown_files = args.diffs.len().min(6);
            h += shown_files as f32 * MULTI_FILE_ROW_H;
            for diff in args.diffs.iter().take(4) {
                h += mini_diff_box_height(diff, 8, false);
            }
            if args.diffs.len() > 6 {
                h += 24.0;
            }
        }
        if !is_trivial_edit_output(args.output, is_status_failed(args.status)) {
            h += measure_console_output_height(app, frame, args.entry_id, args.output, true, content_w);
        }
    }
    h + img_h + 4.0
}

/// 绘制编辑工具卡片：默认收起为 TUI 风格单行，点击后展开查看内联 Diff 与原生对比跳转。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
) {
    let is_open = is_tool_open(app, args);
    let has_images = !args.images.is_empty() && !args.image_collapsed;
    if !is_open && !has_images {
        draw_collapsed_tui_line(app, frame, args, rect, clip);
        return;
    }
    draw_expanded_diff_card(app, frame, args, is_open, rect, clip);
}

/// 绘制 TUI 风格单行编辑条目：`✓ 编辑 · rows.rs  view/agent  ·  +12 -4 ›`（点击展开看 Diff）。
fn draw_collapsed_tui_line(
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
    let hovered = hover == Some(hit);
    let is_failed = is_status_failed(args.status);
    let is_running = is_status_running(args.status);

    let style = app.agent.prefs.tool_labels;
    let verb = edit_verb(args.name, args.status, style);
    let (target_label, parent_hint) = format_collapsed_target(app, args.diffs, style);
    let (tot_add, tot_rem) = ui::sum_diff_stats(args.diffs);
    let show_stats = (tot_add > 0 || tot_rem > 0) && !is_failed;

    let font = Font::ui(app.fonts.ui_small);
    let verb_w = frame.measure(font, verb);
    let dot_w = frame.measure(font, " · ");
    let target_w = frame.measure(font, &target_label);
    let parent_w = parent_hint
        .as_deref()
        .map_or(0.0, |d| frame.measure(font, d) + 8.0);
    let stats_w = if show_stats {
        let a_str = format!("+{tot_add}");
        let r_str = format!("-{tot_rem}");
        frame.measure(font, &a_str) + frame.measure(font, &r_str) + 18.0
    } else {
        0.0
    };
    let head_w = (24.0 + verb_w + dot_w + target_w + parent_w + stats_w + 20.0).min(rect.w);
    let head = Rect::new(rect.x, rect.y, head_w, COLLAPSED_ROW_H);
    if hovered {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;

    // 1. 左侧状态标（成功绿勾 / 失败红叉 / 运行态轻蓝点）
    if is_failed {
        icons::error(frame, (head.x + 10.0, cy), p.error, clip);
    } else if is_running {
        agent_icons::status_dot(frame, (head.x + 10.0, cy), 2.8, p.accent, clip);
    } else {
        icons::done(frame, (head.x + 10.0, cy), p.git_added, clip);
    }

    // 2. 右侧折叠箭头与 `+N -M` 增删统计
    let chevron_x = head.right() - 8.0;
    icons::chevron(frame, (chevron_x, cy + 0.5), 4.8, Direction::Right, p.text_dim, clip);
    let mut right_edge = chevron_x - 10.0;
    if show_stats {
        right_edge = ui::draw_diff_counts_right(app, frame, right_edge, head, tot_add, tot_rem, clip);
        right_edge -= 8.0;
    }

    // 3. 分离动词权重、中点、目标文件名与可选父目录提示
    let mut cx = head.x + 22.0;
    let verb_col = if is_failed {
        p.error
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    ui_text_small(frame, app, cx, head, verb, verb_col, clip);
    cx += verb_w;
    ui_text_small(frame, app, cx, head, " · ", p.text_dim.alpha(0.7), clip);
    cx += dot_w;

    let target_budget = (right_edge - cx).max(20.0);
    let shown_target = truncate_end(frame, &target_label, app.fonts.ui_small, target_budget);
    let target_col = if is_failed {
        p.error
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    ui_text_small(frame, app, cx, head, &shown_target, target_col, clip);
    cx += frame.measure(font, &shown_target);

    if let Some(parent) = parent_hint.as_deref() {
        let rem = right_edge - cx - 8.0;
        if rem >= 32.0 {
            let shown_parent = truncate_end(frame, parent, app.fonts.ui_small, rem);
            ui_text_small(
                frame,
                app,
                cx + 8.0,
                head,
                &shown_parent,
                p.text_dim.alpha(0.68),
                clip,
            );
        }
    }

    app.hits.agent.push(head.intersect(clip), hit);
}

/// 绘制展开态编辑工具卡片（含内联着色小 Diff 预览与点击打开原生并排 `DiffView`）。
fn draw_expanded_diff_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    is_open: bool,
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
    let is_failed = is_status_failed(args.status);
    let is_running = is_status_running(args.status);
    let style = app.agent.prefs.tool_labels;

    // 1. 12px 细描边圆角卡片容器
    ui::draw_bordered_card(
        frame,
        rect,
        ui::RADIUS_SURFACE,
        if is_failed {
            p.error.alpha(0.34)
        } else {
            ui::hairline(p)
        },
        ui::elevated_surface(p),
        clip,
    );

    let head = Rect::new(
        rect.x + 1.0,
        rect.y + 1.0,
        (rect.w - 2.0).max(0.0),
        EXPANDED_HEADER_H - 1.0,
    );
    let hcy = head.y + head.h / 2.0;
    let (tot_add, tot_rem) = ui::sum_diff_stats(args.diffs);

    // 2. 顶部栏：仅路径文本本身响应点击打开 DiffView，顶部其余空白与折叠箭头点击收起卡片
    let mut y = if args.diffs.len() == 1 {
        let diff = &args.diffs[0];
        let path_diff_idx = app.hits.agent.tool_diffs.len();
        app.hits.agent.tool_diffs.push(diff.clone());
        let path_diff_hit = AgentHit::ToolDiffOpen(path_diff_idx);

        let path_hov = hover == Some(path_diff_hit);
        let head_hov = hover == Some(hit);
        if head_hov {
            frame.rect_clipped(head.inset(2.0, 2.0), RADIUS_ROW, p.hover, clip);
        }

        let chevron_x = head.right() - 12.0;
        icons::chevron(
            frame,
            (chevron_x, hcy),
            4.8,
            Direction::Down,
            if head_hov { p.text } else { p.text_dim },
            clip,
        );
        let counts_left =
            ui::draw_diff_counts_right(app, frame, chevron_x - 10.0, head, tot_add, tot_rem, clip);

        if is_failed {
            icons::error(frame, (head.x + 12.0, hcy), p.error, clip);
        } else if is_running {
            agent_icons::status_dot(frame, (head.x + 12.0, hcy), 2.8, p.accent, clip);
        } else {
            icons::done(frame, (head.x + 12.0, hcy), p.git_added, clip);
        }

        let verb = edit_verb(args.name, args.status, style);
        let font = Font::ui(app.fonts.ui_small);
        let verb_w = frame.measure(font, verb);
        let dot_w = frame.measure(font, " · ");
        let mut cx = head.x + 24.0;
        ui_text_small(frame, app, cx, head, verb, p.text, clip);
        cx += verb_w;
        ui_text_small(frame, app, cx, head, " · ", p.text_dim.alpha(0.7), clip);
        cx += dot_w;

        let rel = ui::display_rel_path(app, &diff.path);
        let path_txt = ellipsize(
            frame,
            &rel,
            app.fonts.ui_small,
            (counts_left - 10.0 - cx).max(16.0),
        );
        let path_w = frame.measure(font, &path_txt);
        ui_text_small(
            frame,
            app,
            cx,
            head,
            &path_txt,
            if path_hov { p.accent } else { p.text_muted },
            clip,
        );
        let link_r = Rect::new(cx, head.y + 3.0, path_w.max(12.0), head.h - 6.0);
        if path_hov {
            let line_y = (head.y + (head.h + app.fonts.ui_small * 0.72) / 2.0 + 2.0).round();
            frame.rect_clipped(
                Rect::new(cx, line_y, path_w, 1.0),
                0.0,
                p.accent.alpha(0.75),
                clip,
            );
        }

        // 先注册整行折叠热区，再覆盖注册路径文本热区，确保仅路径区域打开差异对比
        app.hits.agent.push(head.intersect(clip), hit);
        app.hits.agent.push(link_r.intersect(clip), path_diff_hit);

        let mut cy = rect.y + EXPANDED_HEADER_H;
        if is_open {
            let box_diff_idx = app.hits.agent.tool_diffs.len();
            app.hits.agent.tool_diffs.push(diff.clone());
            let box_diff_hit = AgentHit::ToolDiffOpen(box_diff_idx);
            cy = draw_mini_diff_box(app, frame, diff, 16, rect, cy, box_diff_hit, true, clip);
        }
        cy
    } else {
        let head_hov = hover == Some(hit);
        if head_hov {
            frame.rect_clipped(head.inset(2.0, 2.0), RADIUS_ROW, p.hover, clip);
        }
        if is_failed {
            icons::error(frame, (head.x + 12.0, hcy), p.error, clip);
        } else if is_running {
            agent_icons::status_dot(frame, (head.x + 12.0, hcy), 2.8, p.accent, clip);
        } else {
            icons::done(frame, (head.x + 12.0, hcy), p.git_added, clip);
        }
        let chevron_x = head.right() - 12.0;
        icons::chevron(
            frame,
            (chevron_x, hcy),
            4.8,
            Direction::Down,
            if head_hov { p.text } else { p.text_dim },
            clip,
        );
        let counts_left =
            ui::draw_diff_counts_right(app, frame, chevron_x - 10.0, head, tot_add, tot_rem, clip);
        let verb = edit_verb(args.name, args.status, style);
        let heading = format!("{verb} · {} 个文件", args.diffs.len());
        let txt = truncate_end(
            frame,
            &heading,
            app.fonts.ui_small,
            (counts_left - 10.0 - (head.x + 24.0)).max(20.0),
        );
        ui_text_small(frame, app, head.x + 24.0, head, &txt, p.text, clip);
        app.hits.agent.push(head.intersect(clip), hit);

        let mut cy = rect.y + EXPANDED_HEADER_H;
        if is_open {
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
                    MULTI_FILE_ROW_H - 2.0,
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
                cy += MULTI_FILE_ROW_H;

                if file_i < 4 {
                    cy = draw_mini_diff_box(app, frame, diff, 8, rect, cy, diff_hit, false, clip);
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
                let more_txt = format!("还有 {} 个文件（最终回复末尾可查看完整改动列表）", args.diffs.len() - 6);
                let shown = truncate_end(frame, &more_txt, app.fonts.ui_small, more_row.w);
                ui_text_small(frame, app, more_row.x, more_row, &shown, p.text_dim, clip);
                cy += 24.0;
            }
        }
        cy
    };

    // 3. 仅在失败或包含非平凡输出时展示控制台框（忽略常规 `ok`/`success` 回执）
    y += 2.0;
    if !is_trivial_edit_output(args.output, is_failed) {
        y = draw_console_output(app, frame, args.entry_id, args.output, is_open, rect, y, clip);
    }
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

/// 判断编辑工具返回文本是否为无需额外框体展示的常规成功回执。
fn is_trivial_edit_output(output: &str, is_failed: bool) -> bool {
    if is_failed {
        return false;
    }
    let t = output.trim().to_ascii_lowercase();
    t.is_empty() || matches!(t.as_str(), "ok" | "done" | "success" | "applied" | "updated" | "written")
}

/// 按工具名与语言风格返回编辑类动词（对齐 TUI `tool_labels.rs`）。
fn edit_verb(name: &str, status: &str, style: ToolLabelStyle) -> &'static str {
    let n = name.trim().to_ascii_lowercase();
    let running = is_status_running(status);
    let is_write = matches!(n.as_str(), "write_file" | "write" | "create_file");
    let is_patch = matches!(n.as_str(), "apply_patch" | "patch");
    match (style, running, is_write, is_patch) {
        (ToolLabelStyle::Semantic, true, true, _) => "Writing",
        (ToolLabelStyle::Semantic, false, true, _) => "Wrote",
        (ToolLabelStyle::Semantic, true, _, true) => "Patching",
        (ToolLabelStyle::Semantic, false, _, true) => "Patched",
        (ToolLabelStyle::Semantic, true, _, _) => "Editing",
        (ToolLabelStyle::Semantic, false, _, _) => "Edited",
        (_, true, true, _) => "正在写入",
        (_, false, true, _) => "写入",
        (_, true, _, true) => "正在补丁",
        (_, false, _, true) => "补丁",
        (_, true, _, _) => "正在编辑",
        (_, false, _, _) => "编辑",
    }
}

/// 为收起态单行编辑条目生成目标名称与可选父目录提示。
fn format_collapsed_target(
    app: &App,
    diffs: &[ToolDiff],
    style: ToolLabelStyle,
) -> (String, Option<String>) {
    if diffs.len() == 1 {
        let rel = ui::display_rel_path(app, &diffs[0].path);
        let base = file_basename(&rel);
        let parent = compact_parent_dir(&rel);
        let name = if base.is_empty() { rel } else { base };
        return (name, parent);
    }
    let first = diffs
        .first()
        .map(|d| file_basename(&ui::display_rel_path(app, &d.path)))
        .filter(|s| !s.is_empty());
    let label = match (style, first) {
        (ToolLabelStyle::Semantic, Some(f)) => format!("{f} +{} files", diffs.len() - 1),
        (ToolLabelStyle::Semantic, None) => format!("{} files", diffs.len()),
        (_, Some(f)) => format!("{f} 等 {} 个文件", diffs.len()),
        (_, None) => format!("{} 个文件", diffs.len()),
    };
    (label, None)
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
    let hovered = matches!(app.pointer.hover, Hover::Agent(h) if h == diff_hit);
    let pad_v = if flush { 4.0 } else { 5.0 };
    let box_h =
        lines.len() as f32 * MINI_DIFF_LINE_H + if truncated { 18.0 } else { 0.0 } + pad_v * 2.0;
    let surface = if hovered {
        ui::hover_over(ui::soft_surface(p), p)
    } else {
        ui::soft_surface(p)
    };
    let well = if flush {
        frame.rect_clipped(
            Rect::new(rect.x + 1.0, y, (rect.w - 2.0).max(0.0), 1.0),
            0.0,
            if hovered {
                ui::hairline(p)
            } else {
                ui::soft_divider(p)
            },
            clip,
        );
        let w = Rect::new(rect.x + 1.0, y + 1.0, (rect.w - 2.0).max(20.0), box_h);
        frame.rect_clipped(w, ui::RADIUS_SURFACE - 2.0, surface, clip);
        w
    } else {
        let w = Rect::new(rect.x + 10.0, y + 1.0, (rect.w - 20.0).max(30.0), box_h);
        ui::draw_bordered_card(
            frame,
            w,
            RADIUS_ROW + 2.0,
            if hovered {
                p.accent.alpha(0.42)
            } else {
                ui::soft_divider(p)
            },
            surface,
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
        ui_text_small(
            frame,
            app,
            foot.x,
            foot,
            "查看完整 Diff 对比 ›",
            if hovered { p.accent } else { p.text_dim },
            well,
        );
    }
    app.hits.agent.push(well.intersect(clip), diff_hit);
    if flush {
        well.bottom()
    } else {
        well.bottom() + 5.0
    }
}
