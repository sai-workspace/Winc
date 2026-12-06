//! 【Winc Agent】【TUI 风格单条读取与检索工具卡片】参考 `agy-tui/src/ui/rows/read_preview.rs`：
//! 独立承担单条读取、搜索、查找与目录浏览工具的折叠单行与展开源码/结果预览卡片绘制，
//! 供时间线单条调用及 `read_group` 展开子项共同复用。

use cpui_render::{Color, Font, Frame, Rect};

use super::read_parse::{
    ExploreKind, classify_explore_kind, compact_entry_target, compact_parent_dir, explore_verb,
    extract_read_path, extract_requested_read_range, is_status_failed, is_status_running,
    parse_read_preview, read_header_range_badge, search_result_badge,
};
use super::{ToolViewArgs, is_tool_open};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::markdown::wrap_font_lines;
use crate::view::agent::tool_card::{
    MAX_EXPANDED_CONSOLE_LINES, draw_tool_images, measure_tool_images_height,
    shorten_workspace_in_text,
};
use crate::view::agent::ui;
use crate::view::{center, draw_button, truncate_end, ui_text_small};

/// 展开态源码/检索预览默认展示行数（点击底部按钮可展开至完整内容）。
const INITIAL_PREVIEW_LINES: usize = 16;
/// 源码/检索等宽预览单行行高（逻辑像素）。
const PREVIEW_LINE_H: f32 = 16.5;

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

/// 绘制单条读取/搜索/查找/目录项（折叠为 TUI 风格静谧行，展开升级为带行号槽的 12px 圆角卡）。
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
    let has_output = !args.output.trim().is_empty();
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
    let raw_path = extract_read_path(args.title, args.raw_input);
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

    let open_hit = if exp_kind == ExploreKind::Read
        && let Some(path) = raw_path.as_deref()
    {
        let (start_line, _) = extract_requested_read_range(args.raw_input);
        let idx = app.hits.agent.file_targets.len();
        app.hits.agent.file_targets.push((path.to_owned(), start_line));
        Some(AgentHit::ToolOpenFile(idx))
    } else {
        None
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
    let open_reserve = if open_hit.is_some() { 24.0 } else { 0.0 };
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
    let hovered = hover == Some(hit) || open_hit.is_some_and(|oh| hover == Some(oh));
    if hovered {
        frame.rect_clipped(
            if has_body { head.inset(2.0, 2.0) } else { head },
            RADIUS_ROW,
            p.hover,
            clip,
        );
    }

    // 2. 左侧语义矢量图标（读取=文件、检索/查找=放大镜、目录=文件夹；失败标红）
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

    // 3. 右侧控件：折叠箭头 + 可选「在编辑器打开」按钮 + 行号区间/结果数胶囊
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
            p.text_dim,
            clip,
        );
        right_edge -= 12.0;
    }
    if let Some(oh) = open_hit
        && (hovered || has_body)
        && right_edge - 20.0 > ix + 56.0
    {
        let open_r = Rect::new(right_edge - 18.0, cy - 9.0, 18.0, 18.0);
        let oh_hov = hover == Some(oh);
        draw_button(frame, p, open_r, clip, oh_hov, false);
        icons::open_file(
            frame,
            center(open_r),
            if oh_hov { p.accent } else { p.text_dim },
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

    // 4. 分离权重渲染动词（`读取` / `搜索`）、中点与目标名/父目录提示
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
    let target_col = if is_failed {
        p.error
    } else if has_body || hovered {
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

    // 头部左侧除打开文件按钮外的区域统一触发折叠/展开预览
    let toggle_w = (head.w - if open_hit.is_some() && (hovered || has_body) { 30.0 } else { 0.0 })
        .max(24.0);
    app.hits
        .agent
        .push(Rect::new(head.x, head.y, toggle_w, head.h).intersect(clip), hit);

    if !has_body {
        return;
    }

    // 5. 绘制展开后的等宽带行号源码井或结构化搜索结果井 + 内联图片
    let mut y = head.bottom() + 4.0;
    if is_open && has_output {
        y = draw_preview_well(app, frame, args, exp_kind, rect, y, clip);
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

/// 估算展开态等宽源码/检索预览井的逻辑高度。
fn measure_preview_well_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    exp_kind: ExploreKind,
    content_w: f32,
) -> f32 {
    if args.output.trim().is_empty() {
        return 0.0;
    }
    let full_open = app.agent.expanded_full_outputs.contains(&args.entry_id);
    let cap = if full_open {
        MAX_EXPANDED_CONSOLE_LINES
    } else {
        INITIAL_PREVIEW_LINES
    };
    if exp_kind == ExploreKind::Read
        && let Some(preview) = parse_read_preview(args.output, args.raw_input)
    {
        let shown = preview.lines.len().min(cap);
        let notice_rows = preview.notices.len().min(2);
        let toggle_h = if preview.lines.len() > INITIAL_PREVIEW_LINES {
            22.0
        } else {
            0.0
        };
        return (shown + notice_rows) as f32 * PREVIEW_LINE_H + toggle_h + 18.0;
    }

    let inner_w = (content_w - 36.0).max(60.0);
    let lines = wrap_font_lines(frame, args.output.trim(), Font::mono(app.fonts.ui_small), inner_w);
    let shown = lines.len().min(cap);
    let toggle_h = if lines.len() > INITIAL_PREVIEW_LINES {
        22.0
    } else {
        0.0
    };
    shown as f32 * PREVIEW_LINE_H + toggle_h + 18.0
}

/// 在展开态卡片中绘制等宽源码行号槽或检索结果井，支持一键展开/收起全部行。
fn draw_preview_well(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    exp_kind: ExploreKind,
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
    let full_open = app.agent.expanded_full_outputs.contains(&args.entry_id);
    let cap = if full_open {
        MAX_EXPANDED_CONSOLE_LINES
    } else {
        INITIAL_PREVIEW_LINES
    };
    let mono = Font::mono(app.fonts.ui_small);

    if exp_kind == ExploreKind::Read
        && let Some(preview) = parse_read_preview(args.output, args.raw_input)
    {
        let total = preview.lines.len();
        let shown = total.min(cap);
        let notices = preview.notices.iter().take(2).collect::<Vec<_>>();
        let has_toggle = total > INITIAL_PREVIEW_LINES;
        let well_h =
            (shown + notices.len()) as f32 * PREVIEW_LINE_H + if has_toggle { 22.0 } else { 0.0 } + 12.0;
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
        if has_toggle {
            draw_expand_footer(app, frame, p, args.entry_id, full_open, total, well, cy, hover, clip);
        }
        return well.bottom() + 6.0;
    }

    // 非读取类工具（grep / find / ls）：高亮 `path:line` 前缀并支持完整展开
    let inner_w = (rect.w - 36.0).max(40.0);
    let lines = wrap_font_lines(frame, args.output.trim(), mono, inner_w);
    let total = lines.len();
    let shown = total.min(cap);
    let has_toggle = total > INITIAL_PREVIEW_LINES;
    let well_h = shown as f32 * PREVIEW_LINE_H + if has_toggle { 22.0 } else { 0.0 } + 12.0;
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
    if has_toggle {
        draw_expand_footer(app, frame, p, args.entry_id, full_open, total, well, cy, hover, clip);
    }
    well.bottom() + 6.0
}

/// 绘制预览井底部「展开全部 N 行 / 收起」可点击切换条。
#[allow(clippy::too_many_arguments)]
fn draw_expand_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    entry_id: u64,
    full_open: bool,
    total: usize,
    well: Rect,
    cy: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let exp_hit = AgentHit::ToolOutputExpand(entry_id);
    let exp_hov = hover == Some(exp_hit);
    let foot = Rect::new(well.x + 6.0, cy + 2.0, (well.w - 12.0).max(24.0), 20.0);
    if exp_hov {
        frame.rect_clipped(foot, RADIUS_ROW, p.hover, clip);
    }
    let hint = if full_open {
        format!("收起预览（共 {total} 行）")
    } else {
        format!("展开全部 {total} 行（当前仅展示前 {INITIAL_PREVIEW_LINES} 行）")
    };
    let hint_w = frame.measure(Font::ui(app.fonts.ui_small), &hint);
    let ink = if exp_hov { p.accent } else { p.text_muted };
    let shown = truncate_end(frame, &hint, app.fonts.ui_small, (foot.w - 22.0).max(20.0));
    ui_text_small(frame, app, foot.x + 4.0, foot, &shown, ink, clip);
    let chev_x = (foot.x + 4.0 + hint_w + 9.0).min(foot.right() - 8.0);
    icons::chevron(
        frame,
        (chev_x, foot.y + foot.h / 2.0),
        4.6,
        if full_open {
            Direction::Up
        } else {
            Direction::Down
        },
        ink,
        clip,
    );
    app.hits.agent.push(foot.intersect(clip), exp_hit);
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
