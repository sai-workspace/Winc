//! 【Winc Agent】【TUI 风格单条读取与检索工具卡片】参考 `agy-tui/src/ui/rows/read_preview.rs` 与 `fold.rs`：
//! - 单行收起态与展开态均支持**直接点击文件路径文本**在 Winc 编辑区对应行号打开（悬停高亮下划线）；
//! - 展开态提供 TUI 风格三档渐进操作条：少量预览（16 行）、增量展开（+40 行）、全部展开、查看完整本地文件与收起，
//!   同时供时间线独立卡片及 `read_group` 展开子项复用。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::transcript::ToolLabelStyle;

use super::read_parse::{
    ExploreKind, build_read_preview_with_full_file, classify_explore_kind, compact_entry_target,
    compact_parent_dir, explore_verb, extract_read_path, extract_requested_read_range,
    is_status_failed, is_status_running, read_header_range_badge, search_result_badge,
};
use super::{ToolViewArgs, is_tool_open};
use crate::app::agent::AgentHit;
use crate::app::agent::fold_state::{INITIAL_READ_PREVIEW_LINES, READ_REVEAL_STEP};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::markdown::wrap_font_lines;
use crate::view::agent::tool_card::{
    draw_tool_images, measure_tool_images_height, shorten_workspace_in_text,
};
use crate::view::agent::ui;
use crate::view::{center, draw_button, truncate_end, ui_text_small};

/// 源码/检索等宽预览单行行高（逻辑像素）。
const PREVIEW_LINE_H: f32 = 16.5;
/// TUI 底部渐进操作条高度（逻辑像素）。
const ACTION_BAR_H: f32 = 22.0;

/// 估算独立读取/搜索/查找/目录工具卡片的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    measure_item_height(app, frame, args, content_w, false)
}

/// 绘制独立读取/搜索/查找/目录工具卡片。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
) {
    draw_item(app, frame, args, rect, clip, false);
}

/// 估算单条读取/搜索/查找/目录项的逻辑高度（同时支持独立卡片与探索组子项）。
pub(super) fn measure_item_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
    nested: bool,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let exp_kind = classify_explore_kind(args.name, args.kind);
    let body_h = if is_open {
        measure_preview_well_height(app, frame, args, exp_kind, content_w)
    } else {
        0.0
    };
    let img_h = measure_tool_images_height(app, args.entry_id, args.images, args.image_collapsed);
    if body_h > 0.0 || img_h > 0.0 {
        30.0 + body_h + img_h + 6.0
    } else if nested {
        24.0
    } else {
        26.0
    }
}

/// 绘制单条读取/搜索/查找/目录项：路径文本可直接点击在编辑器打开，其余区域切换展开与收起。
pub(super) fn draw_item(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
    nested: bool,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let exp_kind = classify_explore_kind(args.name, args.kind);
    let is_open = is_tool_open(app, args);
    let raw_path = extract_read_path(args.title, args.raw_input);
    let has_output = !args.output.trim().is_empty()
        || (exp_kind == ExploreKind::Read
            && app.agent.fold_state.is_full_file(args.entry_id)
            && raw_path.is_some());
    let has_images = !args.images.is_empty() && !args.image_collapsed;
    let has_body = (is_open && has_output) || has_images;
    let is_failed = is_status_failed(args.status);
    let is_running = is_status_running(args.status);
    let hit = AgentHit::ToolToggle(args.entry_id);

    // 1. 展开带预览或含内联图像时采用 12px 细描边圆角表面
    if has_body {
        let border = if is_failed {
            p.error.alpha(0.34)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(
            frame,
            rect,
            ui::RADIUS_SURFACE,
            border,
            ui::elevated_surface(p),
            clip,
        );
    }

    let style = app.agent.prefs.tool_labels;
    let verb = explore_verb(exp_kind, args.status, style);
    let rel_path = raw_path
        .as_deref()
        .map(|rp| shorten_workspace_in_text(app, rp));
    let target_label = if has_body
        && exp_kind == ExploreKind::Read
        && let Some(rp) = rel_path.as_deref()
    {
        rp.to_owned()
    } else {
        compact_entry_target(app, exp_kind, args.name, args.title, args.raw_input)
    };
    let parent_hint = if !has_body && exp_kind == ExploreKind::Read {
        rel_path.as_deref().and_then(compact_parent_dir)
    } else {
        None
    };

    let meta_badge = if !is_failed {
        if exp_kind == ExploreKind::Read {
            read_header_range_badge(args.output, args.raw_input)
        } else {
            search_result_badge(args.output, exp_kind, style)
        }
    } else {
        None
    };

    let (path_open_hit, icon_open_hit) = if exp_kind == ExploreKind::Read
        && let Some(path) = raw_path.as_deref()
    {
        let (start_line, _) = extract_requested_read_range(args.raw_input);
        let idx = app.hits.agent.file_targets.len();
        app.hits.agent.file_targets.push((path.to_owned(), start_line));
        app.hits.agent.file_targets.push((path.to_owned(), start_line));
        (Some(AgentHit::ToolOpenFile(idx)), Some(AgentHit::ToolOpenFile(idx + 1)))
    } else {
        (None, None)
    };

    let font = Font::ui(app.fonts.ui_small);
    let verb_w = frame.measure(font, verb);
    let dot_w = frame.measure(font, " · ");
    let target_w = frame.measure(font, &target_label);
    let parent_w = parent_hint
        .as_deref()
        .map_or(0.0, |d| frame.measure(font, d) + 8.0);
    let badge_w = meta_badge
        .as_deref()
        .map_or(0.0, |b| ui::measure_pill_w(app, frame, b) + 8.0);
    let open_reserve = if icon_open_hit.is_some() { 24.0 } else { 0.0 };
    let head_h = if has_body {
        30.0
    } else if nested {
        24.0
    } else {
        26.0
    };
    let head_w = if has_body {
        rect.w
    } else {
        (26.0 + verb_w + dot_w + target_w + parent_w + badge_w + open_reserve + 22.0).min(rect.w)
    };
    let head = Rect::new(rect.x, rect.y, head_w, head_h);
    let path_hovered = path_open_hit.is_some_and(|h| hover == Some(h));
    let icon_hovered = icon_open_hit.is_some_and(|h| hover == Some(h));
    let hovered = hover == Some(hit) || path_hovered || icon_hovered;
    if hovered {
        frame.rect_clipped(
            if has_body { head.inset(2.0, 2.0) } else { head },
            RADIUS_ROW,
            p.hover,
            clip,
        );
    }

    // 2. 先注册整行展开/收起热区（后续压入的路径文本与打开按钮优先级更高，避免误触折叠）
    app.hits.agent.push(head.intersect(clip), hit);

    // 3. 左侧语义矢量图标
    let cy = head.y + head.h / 2.0;
    let ix = if has_body { head.x + 13.0 } else { head.x + 10.0 };
    let icon_col = if is_failed {
        p.error
    } else if is_running {
        p.accent
    } else if hovered || has_body {
        p.text_muted
    } else {
        p.text_dim
    };
    draw_explore_icon(frame, exp_kind, (ix, cy), icon_col, clip);

    // 4. 右侧折叠箭头 + 快捷打开文件图标 + 行号区间/结果数胶囊
    let mut right_edge = head.right() - 10.0;
    if has_output || has_images {
        icons::chevron(
            frame,
            (right_edge, cy),
            4.8,
            if is_open {
                Direction::Down
            } else {
                Direction::Right
            },
            if hovered { p.text } else { p.text_dim },
            clip,
        );
        right_edge -= 12.0;
    }
    if let Some(oh) = icon_open_hit
        && (hovered || has_body)
        && right_edge - 20.0 > ix + 56.0
    {
        let open_r = Rect::new(right_edge - 18.0, cy - 9.0, 18.0, 18.0);
        draw_button(frame, p, open_r, clip, icon_hovered, false);
        icons::open_file(
            frame,
            center(open_r),
            if icon_hovered { p.accent } else { p.text_dim },
            clip,
        );
        app.hits.agent.push(open_r.intersect(clip), oh);
        right_edge = open_r.x - 5.0;
    }
    if let Some(badge) = meta_badge.as_deref() {
        let bw = ui::measure_pill_w(app, frame, badge);
        if right_edge - bw > ix + 56.0 {
            ui::draw_pill_badge(
                app,
                frame,
                right_edge - bw,
                cy,
                badge,
                ui::soft_surface(p),
                None,
                p.text_dim,
                clip,
            );
            right_edge = right_edge - bw - 7.0;
        }
    }

    // 5. 分离动词权重与可直达编辑器的路径链接文本（悬停高亮主题强调色并绘制细下划线）
    let mut cx = ix + 13.0;
    let verb_col = if is_failed {
        p.error
    } else if has_body || hovered {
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
    let shown_target_w = frame.measure(font, &shown_target);
    let target_col = if is_failed {
        p.error
    } else if path_hovered {
        p.accent
    } else if has_body || hovered {
        p.text
    } else {
        p.text_muted
    };
    ui_text_small(frame, app, cx, head, &shown_target, target_col, clip);
    if let Some(oh) = path_open_hit {
        let link_r = Rect::new(cx, head.y + 2.0, shown_target_w.max(12.0), head.h - 4.0);
        if path_hovered {
            let line_y = (head.y + (head.h + app.fonts.ui_small * 0.72) / 2.0 + 2.0).round();
            frame.rect_clipped(
                Rect::new(cx, line_y, shown_target_w, 1.0),
                0.0,
                p.accent.alpha(0.75),
                clip,
            );
        }
        app.hits.agent.push(link_r.intersect(clip), oh);
    }
    cx += shown_target_w;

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

    if !has_body {
        return;
    }

    // 6. 绘制展开态带行号源码井 / 检索匹配井与 TUI 三档操作条 + 内联图片
    let mut y = head.bottom() + 4.0;
    if is_open && has_output {
        y = draw_preview_well(app, frame, args, exp_kind, raw_path.as_deref(), rect, y, clip);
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

/// 估算展开态等宽源码/检索预览井与 TUI 底部操作条的逻辑高度。
fn measure_preview_well_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    exp_kind: ExploreKind,
    content_w: f32,
) -> f32 {
    let raw_path = extract_read_path(args.title, args.raw_input);
    let legacy_full = app.agent.expanded_full_outputs.contains(&args.entry_id);
    let full_file = app.agent.fold_state.is_full_file(args.entry_id);
    let limit = app.agent.fold_state.effective_limit(args.entry_id, legacy_full);

    if exp_kind == ExploreKind::Read
        && let Some((preview, _)) =
            build_read_preview_with_full_file(args.output, raw_path.as_deref(), args.raw_input, full_file)
    {
        let shown = preview.lines.len().min(limit);
        let notice_rows = preview.notices.len().min(2);
        return (shown + notice_rows) as f32 * PREVIEW_LINE_H + ACTION_BAR_H + 18.0;
    }

    if args.output.trim().is_empty() {
        return 0.0;
    }
    let inner_w = (content_w - 36.0).max(60.0);
    let lines = wrap_font_lines(frame, args.output.trim(), Font::mono(app.fonts.ui_small), inner_w);
    let shown = lines.len().min(limit);
    shown as f32 * PREVIEW_LINE_H + ACTION_BAR_H + 18.0
}

/// 在展开态卡片中绘制等宽源码行号槽或检索结果井，并在底部附带 TUI 风格渐进展开/收起操作条。
#[allow(clippy::too_many_arguments)]
fn draw_preview_well(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    exp_kind: ExploreKind,
    raw_path: Option<&str>,
    rect: Rect,
    y: f32,
    clip: Rect,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let legacy_full = app.agent.expanded_full_outputs.contains(&args.entry_id);
    let full_file = app.agent.fold_state.is_full_file(args.entry_id);
    let limit = app.agent.fold_state.effective_limit(args.entry_id, legacy_full);
    let mono = Font::mono(app.fonts.ui_small);

    if exp_kind == ExploreKind::Read
        && let Some((preview, can_view_full)) =
            build_read_preview_with_full_file(args.output, raw_path, args.raw_input, full_file)
    {
        let total = preview.lines.len();
        let shown = total.min(limit);
        let notices = preview.notices.iter().take(2).collect::<Vec<_>>();
        let well_h = (shown + notices.len()) as f32 * PREVIEW_LINE_H + ACTION_BAR_H + 12.0;
        let well = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(40.0), well_h);
        ui::draw_bordered_card(
            frame,
            well,
            RADIUS_ROW + 2.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            clip,
        );

        let max_no = preview
            .lines
            .iter()
            .take(shown)
            .map(|l| l.line_no)
            .max()
            .unwrap_or(1);
        let gutter_w = (frame.measure(mono, &format!("{max_no}")) + 14.0).clamp(32.0, 56.0);
        let sep_x = well.x + gutter_w;
        let code_x = sep_x + 8.0;
        let code_w = (well.right() - code_x - 8.0).max(24.0);
        let gutter_h = shown as f32 * PREVIEW_LINE_H;
        frame.rect_clipped(
            Rect::new(sep_x, well.y + 5.0, 1.0, gutter_h),
            0.0,
            ui::soft_divider(p),
            clip,
        );

        let mut cy = well.y + 6.0;
        for line in preview.lines.iter().take(shown) {
            let row = Rect::new(well.x, cy, well.w, PREVIEW_LINE_H);
            let baseline = row.y + (row.h + app.fonts.ui_small * 0.72) / 2.0;
            let no_str = line.line_no.to_string();
            let no_w = frame.measure(mono, &no_str);
            frame.text(
                mono,
                (sep_x - 6.0 - no_w, baseline),
                &no_str,
                p.text_dim.alpha(0.75),
                clip,
            );
            let shown_code = truncate_mono(frame, &line.text, mono, code_w);
            frame.text(mono, (code_x, baseline), &shown_code, p.text_muted, clip);
            cy += PREVIEW_LINE_H;
        }
        for notice in notices {
            let row = Rect::new(well.x + 8.0, cy, (well.w - 16.0).max(24.0), PREVIEW_LINE_H);
            ui_text_small(frame, app, row.x, row, notice, p.text_dim, clip);
            cy += PREVIEW_LINE_H;
        }
        draw_tui_fold_bar(
            app,
            frame,
            p,
            args.entry_id,
            shown,
            total,
            can_view_full,
            full_file,
            well,
            cy,
            hover,
            clip,
        );
        return well.bottom() + 6.0;
    }

    // 非读取类工具（grep / find / ls）：高亮 `path:line` 前缀并提供同款三档操作条
    let inner_w = (rect.w - 36.0).max(40.0);
    let lines = wrap_font_lines(frame, args.output.trim(), mono, inner_w);
    let total = lines.len();
    let shown = total.min(limit);
    let well_h = shown as f32 * PREVIEW_LINE_H + ACTION_BAR_H + 12.0;
    let well = Rect::new(rect.x + 10.0, y, (rect.w - 20.0).max(40.0), well_h);
    ui::draw_bordered_card(
        frame,
        well,
        RADIUS_ROW + 2.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        clip,
    );

    let mut cy = well.y + 6.0;
    for line in lines.iter().take(shown) {
        let row = Rect::new(well.x + 8.0, cy, inner_w, PREVIEW_LINE_H);
        let baseline = row.y + (row.h + app.fonts.ui_small * 0.72) / 2.0;
        let shortened = shorten_workspace_in_text(app, line);
        if let Some((loc, rest)) = split_match_location(&shortened) {
            let loc_w = frame.measure(mono, loc);
            frame.text(mono, (row.x, baseline), loc, p.accent.alpha(0.88), clip);
            frame.text(mono, (row.x + loc_w, baseline), rest, p.text_muted, clip);
        } else {
            frame.text(mono, (row.x, baseline), &shortened, p.text_muted, clip);
        }
        cy += PREVIEW_LINE_H;
    }
    draw_tui_fold_bar(
        app,
        frame,
        p,
        args.entry_id,
        shown,
        total,
        false,
        false,
        well,
        cy,
        hover,
        clip,
    );
    well.bottom() + 6.0
}

/// 绘制借鉴 `agy-tui/src/ui/rows/fold.rs` 的多按钮行内操作条：
/// 支持「展开 +40 行（少量增量）」「全部展开」「少量展开（前 16 行）」「查看完整文件」与「收起」。
#[allow(clippy::too_many_arguments)]
fn draw_tui_fold_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    entry_id: u64,
    shown: usize,
    total: usize,
    can_view_full: bool,
    is_full_file: bool,
    well: Rect,
    cy: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let style = app.agent.prefs.tool_labels;
    let is_en = style == ToolLabelStyle::Semantic;
    let bar = Rect::new(well.x + 6.0, cy + 2.0, (well.w - 12.0).max(24.0), 20.0);
    let font = Font::ui(app.fonts.ui_small);
    let mut cx = bar.x + 2.0;
    let mut has_prev = false;

    // 1. 若仍有省略行：先展示静谧省略计数 + 「展开 +40 行」与「全部展开」
    let omitted = total.saturating_sub(shown);
    if omitted > 0 {
        let prefix = if is_en {
            format!("{omitted} more lines")
        } else {
            format!("已省略 {omitted} 行")
        };
        let pw = frame.measure(font, &prefix);
        if cx + pw <= bar.right() {
            ui_text_small(frame, app, cx, bar, &prefix, p.text_dim, clip);
            cx += pw;
            has_prev = true;
        }
        if omitted > READ_REVEAL_STEP {
            let step_lbl = if is_en {
                format!("Show +{READ_REVEAL_STEP}")
            } else {
                format!("展开 +{READ_REVEAL_STEP} 行")
            };
            cx = draw_fold_action_link(
                app,
                frame,
                p,
                bar,
                cx,
                has_prev,
                &step_lbl,
                AgentHit::ToolOutputStep(entry_id),
                hover,
                clip,
            );
            has_prev = true;
        }
        let all_lbl = if is_en {
            format!("Show all ({total})")
        } else {
            format!("全部展开（共 {total} 行）")
        };
        cx = draw_fold_action_link(
            app,
            frame,
            p,
            bar,
            cx,
            has_prev,
            &all_lbl,
            AgentHit::ToolOutputExpand(entry_id),
            hover,
            clip,
        );
        has_prev = true;
    } else if total > INITIAL_READ_PREVIEW_LINES || is_full_file {
        // 2. 已展开较多或全文时，提供一键退回「少量展开（前 16 行）」
        let compact_lbl = if is_en {
            format!("Compact ({INITIAL_READ_PREVIEW_LINES} lines)")
        } else {
            format!("少量展开（前 {INITIAL_READ_PREVIEW_LINES} 行）")
        };
        cx = draw_fold_action_link(
            app,
            frame,
            p,
            bar,
            cx,
            has_prev,
            &compact_lbl,
            AgentHit::ToolOutputPreview(entry_id),
            hover,
            clip,
        );
        has_prev = true;
    }

    // 3. 局部读取且本地完整文件存在更多行时，提供「查看完整文件」
    if can_view_full {
        let full_lbl = if is_en { "Full file" } else { "查看完整文件" };
        cx = draw_fold_action_link(
            app,
            frame,
            p,
            bar,
            cx,
            has_prev,
            full_lbl,
            AgentHit::ToolReadFullFile(entry_id),
            hover,
            clip,
        );
        has_prev = true;
    }

    // 4. 末尾固定提供「收起」按钮
    let collapse_lbl = if is_en { "Collapse" } else { "收起" };
    let _ = draw_fold_action_link(
        app,
        frame,
        p,
        bar,
        cx,
        has_prev,
        collapse_lbl,
        AgentHit::ToolCollapse(entry_id),
        hover,
        clip,
    );
}

/// 在操作条内绘制单个可点击行内文字按钮及前导 ` · ` 分隔符，返回新的右边界横坐标。
#[allow(clippy::too_many_arguments)]
fn draw_fold_action_link(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    bar: Rect,
    mut cx: f32,
    leading_sep: bool,
    label: &str,
    hit: AgentHit,
    hover: Option<AgentHit>,
    clip: Rect,
) -> f32 {
    let font = Font::ui(app.fonts.ui_small);
    let sep = if leading_sep { " · " } else { "" };
    let sep_w = if leading_sep {
        frame.measure(font, sep)
    } else {
        0.0
    };
    let lw = frame.measure(font, label);
    if cx + sep_w + lw > bar.right() + 2.0 {
        return cx;
    }
    if leading_sep {
        ui_text_small(frame, app, cx, bar, sep, p.text_dim.alpha(0.65), clip);
        cx += sep_w;
    }
    let btn_r = Rect::new(cx - 2.0, bar.y, lw + 4.0, bar.h);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(btn_r, 4.0, p.hover, clip);
    }
    let ink = if hovered { p.accent } else { p.text_muted };
    ui_text_small(frame, app, cx, bar, label, ink, clip);
    app.hits.agent.push(btn_r.intersect(clip), hit);
    cx + lw
}

/// 按细分探索类型绘制对应极简矢量图标。
fn draw_explore_icon(
    frame: &mut Frame<'_>,
    kind: ExploreKind,
    pos: (f32, f32),
    color: Color,
    clip: Rect,
) {
    match kind {
        ExploreKind::Read => icons::files(frame, pos, 0.72, color, clip),
        ExploreKind::List => agent_icons::folder_outline(frame, pos, color, clip),
        ExploreKind::Search | ExploreKind::Find => icons::search(frame, pos, 0.78, color, clip),
    }
}

/// 按等宽字体裁剪超长源码行，避免越出右侧预览边界。
fn truncate_mono(frame: &mut Frame<'_>, text: &str, font: Font, max_w: f32) -> String {
    if frame.measure(font, text) <= max_w {
        return text.to_owned();
    }
    let ell_w = frame.measure(font, "…");
    let budget = (max_w - ell_w).max(0.0);
    let mut out = String::new();
    let mut w = 0.0;
    for ch in text.chars() {
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let cw = frame.measure(font, s);
        if w + cw > budget {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

/// 拆分 grep 输出中的 `path:line:` 前缀，以便着色区分文件定位与代码片段。
fn split_match_location(line: &str) -> Option<(&str, &str)> {
    let first_colon = line.find(':')?;
    let head = &line[..first_colon];
    if head.is_empty() || head.contains(' ') || !(head.contains('.') || head.contains('/')) {
        return None;
    }
    let after = &line[first_colon + 1..];
    let digits = after.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 {
        let end = first_colon + 1 + digits + usize::from(after.as_bytes().get(digits) == Some(&b':'));
        Some((&line[..end], &line[end..]))
    } else {
        Some((&line[..first_colon + 1], after))
    }
}
