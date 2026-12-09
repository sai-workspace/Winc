//! 【Winc Agent】【用户气泡富文本与引用胶囊渲染】
//! 专职负责将解析后的上下文附件胶囊与内联 `@file` / `#skill` / `[LSP 诊断]` / `[图片 #N]`
//! 按精确像素度量排版并绘制在用户消息气泡内（输入台侧能力位于 `composer_rich.rs`）。

use cpui_render::{Font, Frame, Rect};
use unicode_segmentation::UnicodeSegmentation;

use super::entry_rows::USER_LINE_H;
use super::ui;
use super::user_rich_cache::{
    USER_ATTACH_COLLAPSED_ROWS, USER_BUBBLE_COLLAPSE_THRESHOLD, USER_BUBBLE_COLLAPSED_ROWS,
    USER_BUBBLE_MAX_EXPANDED_ROWS, USER_FOLD_BAR_GAP, USER_FOLD_BAR_H, draw_user_fold_footer,
    estimate_remaining_visual_lines,
};
use super::user_rich_chips::{
    draw_diagnostics_chip, draw_file_chip, draw_more_attach_chip, draw_skill_chip,
};
pub(super) use super::user_rich_chips::skill_tint_color;
use super::user_rich_parse::{
    InlineToken, UserAttachmentChip, UserAttachmentKind, parse_user_message, tokenize_user_line,
};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::view::{truncate_end, ui_text, ui_text_small};

/// 含内联胶囊的富文本行高（逻辑像素）。
const RICH_LINE_H: f32 = 23.0;
/// 内联语义胶囊高度（逻辑像素）。
const INLINE_CHIP_H: f32 = 20.0;
/// 顶部附件胶囊高度与行列间距（逻辑像素）。
const ATTACH_CHIP_H: f32 = 21.0;
const ATTACH_GAP_X: f32 = 6.0;
const ATTACH_GAP_Y: f32 = 5.0;

/// 排版后的顶部附件胶囊几何。
struct LaidAttachmentChip {
    x: f32,
    y: f32,
    w: f32,
    chip: UserAttachmentChip,
}

/// 排版后的单行内联元素（纯文本片段或语义胶囊）。
enum FlowItem {
    Text {
        x: f32,
        text: String,
    },
    FileChip {
        x: f32,
        w: f32,
        display_name: String,
        line_suffix: Option<String>,
        path: String,
        line_no: Option<usize>,
    },
    SkillChip {
        x: f32,
        w: f32,
        name: String,
    },
    DiagnosticsChip {
        x: f32,
        w: f32,
        label: String,
    },
    ImageChipRef {
        x: f32,
        w: f32,
        label: String,
        index: usize,
    },
}

/// 排版后的单条视觉流式行。
pub(super) struct FlowRow {
    pub(super) h: f32,
    items: Vec<FlowItem>,
}

/// 折叠态顶部附件胶囊超出 2 行后在末尾追加的 `+N 项` 提示胶囊几何。
struct MoreAttachBadge {
    x: f32,
    y: f32,
    w: f32,
    count: usize,
}

/// 用户气泡富文本区完整排版结果（测量与绘制严格共用，避免 1px 误差）。
pub(super) struct RichUserLayout {
    attachments: Vec<LaidAttachmentChip>,
    more_attach: Option<MoreAttachBadge>,
    attach_h: f32,
    pub(super) rows: Vec<FlowRow>,
    pub(super) max_w: f32,
    pub(super) total_h: f32,
    pub(super) has_content: bool,
    pub(super) collapsible: bool,
    pub(super) collapsed: bool,
    pub(super) capped_at_max: bool,
    pub(super) total_rows_est: usize,
    pub(super) hidden_attachments: usize,
}

/// 测算单枚内联胶囊所需逻辑宽度（含左侧 SVG 图标占位、标签与可选行号后缀）。
fn measure_chip_width(
    app: &App,
    frame: &mut Frame<'_>,
    has_icon: bool,
    primary: &str,
    secondary: Option<&str>,
    max_w: f32,
) -> f32 {
    let font = Font::ui(app.fonts.ui_small);
    let icon_part = if has_icon { 16.0 } else { 0.0 };
    let primary_w = frame.measure(font, primary);
    let secondary_w = secondary.map_or(0.0, |s| frame.measure(font, s));
    let raw = 7.0 + icon_part + primary_w + secondary_w + 7.0;
    raw.min(max_w).max(28.0)
}

/// 对用户消息原文执行一次精确流式排版（含早停折叠、顶部附件超 2 行收敛与 400 行展开上限）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `raw_text`: `Entry.text` 原始字符串
/// - `image_count`: 当前用户气泡附带的图片数量
/// - `inner_max`: 气泡内可用最大逻辑宽度
/// - `expanded`: 是否处于用户主动展开全文态
///
/// 返回:
/// - 供测量与绘制共用的 [`RichUserLayout`]
pub(super) fn layout_user_bubble_content(
    app: &App,
    frame: &mut Frame<'_>,
    raw_text: &str,
    image_count: usize,
    inner_max: f32,
    expanded: bool,
) -> RichUserLayout {
    let parsed = parse_user_message(raw_text);
    let mut max_w = 0.0_f32;

    // 1. 排版顶部结构化附件胶囊条（折叠态超过 2 行时在末尾收拢为 `+N 项` 胶囊）
    let mut attachments: Vec<LaidAttachmentChip> = Vec::with_capacity(parsed.attachments.len());
    let mut more_attach: Option<MoreAttachBadge> = None;
    let mut attach_h = 0.0_f32;
    let mut attach_total_rows = 0usize;
    let mut hidden_attachments = 0usize;
    if !parsed.attachments.is_empty() {
        let total_chips = parsed.attachments.len();
        let mut cx = 0.0_f32;
        let mut cy = 0.0_f32;
        let mut row_idx = 0usize;
        for (idx, chip) in parsed.attachments.into_iter().enumerate() {
            let cw = measure_chip_width(
                app,
                frame,
                true,
                &chip.label,
                chip.line_suffix.as_deref(),
                inner_max,
            );
            if cx > 0.0 && cx + cw > inner_max {
                cx = 0.0;
                cy += ATTACH_CHIP_H + ATTACH_GAP_Y;
                row_idx += 1;
            }
            attach_total_rows = attach_total_rows.max(row_idx + 1);
            if !expanded && row_idx >= USER_ATTACH_COLLAPSED_ROWS {
                let mut hidden = total_chips - idx;
                let last_y = (USER_ATTACH_COLLAPSED_ROWS - 1) as f32 * (ATTACH_CHIP_H + ATTACH_GAP_Y);
                let mut badge_x = attachments
                    .iter()
                    .rev()
                    .take_while(|a| (a.y - last_y).abs() < 0.5)
                    .next()
                    .map_or(0.0, |a| a.x + a.w + ATTACH_GAP_X);
                loop {
                    let lbl = format!("+{hidden} 项");
                    let bw = measure_chip_width(app, frame, false, &lbl, None, inner_max);
                    if badge_x == 0.0 || badge_x + bw <= inner_max {
                        max_w = max_w.max(badge_x + bw);
                        more_attach = Some(MoreAttachBadge {
                            x: badge_x,
                            y: last_y,
                            w: bw,
                            count: hidden,
                        });
                        break;
                    }
                    if let Some(popped) = attachments.last()
                        && (popped.y - last_y).abs() < 0.5
                    {
                        attachments.pop();
                        hidden += 1;
                        badge_x = attachments
                            .iter()
                            .rev()
                            .take_while(|a| (a.y - last_y).abs() < 0.5)
                            .next()
                            .map_or(0.0, |a| a.x + a.w + ATTACH_GAP_X);
                    } else {
                        max_w = max_w.max(bw);
                        more_attach = Some(MoreAttachBadge {
                            x: 0.0,
                            y: last_y,
                            w: bw,
                            count: hidden,
                        });
                        break;
                    }
                }
                hidden_attachments = hidden;
                cy = last_y;
                break;
            }
            max_w = max_w.max(cx + cw);
            attachments.push(LaidAttachmentChip {
                x: cx,
                y: cy,
                w: cw,
                chip,
            });
            cx += cw + ATTACH_GAP_X;
        }
        attach_h = cy + ATTACH_CHIP_H;
    }

    // 2. 逐段排版正文中的普通文本与内联语义胶囊（达到探测上限立即早停，避免大段粘贴拖慢帧率）
    let probe_limit = if expanded {
        USER_BUBBLE_MAX_EXPANDED_ROWS + 1
    } else {
        USER_BUBBLE_COLLAPSE_THRESHOLD + 1
    };
    let mut rows: Vec<FlowRow> = Vec::new();
    let ui_font = Font::ui(app.fonts.ui);
    let has_body = !parsed.body.trim().is_empty();
    let mut remaining_est = 0usize;

    if has_body {
        let paragraphs: Vec<&str> = parsed.body.split('\n').collect();
        for (para_idx, raw_para) in paragraphs.iter().enumerate() {
            if rows.len() >= probe_limit {
                remaining_est =
                    estimate_remaining_visual_lines(&paragraphs[para_idx..], inner_max, app.fonts.ui);
                break;
            }
            if raw_para.is_empty() {
                rows.push(FlowRow {
                    h: USER_LINE_H,
                    items: Vec::new(),
                });
                continue;
            }
            let tokens = tokenize_user_line(raw_para, image_count);
            let mut cur_items: Vec<FlowItem> = Vec::new();
            let mut cur_x = 0.0_f32;
            let mut cur_has_chip = false;

            let flush_row = |rows: &mut Vec<FlowRow>,
                             items: &mut Vec<FlowItem>,
                             x: &mut f32,
                             has_chip: &mut bool,
                             max_w: &mut f32| {
                *max_w = max_w.max(*x);
                let h = if *has_chip { RICH_LINE_H } else { USER_LINE_H };
                rows.push(FlowRow {
                    h,
                    items: std::mem::take(items),
                });
                *x = 0.0;
                *has_chip = false;
            };

            let mut stopped_mid_para = false;
            for tok in tokens {
                if rows.len() >= probe_limit {
                    stopped_mid_para = true;
                    break;
                }
                match tok {
                    InlineToken::Text(seg) => {
                        let mut chunk = String::new();
                        let mut chunk_w = 0.0_f32;
                        for (g_off, g) in seg.grapheme_indices(true) {
                            let gw = frame.measure(ui_font, g);
                            if cur_x + chunk_w + gw > inner_max && (cur_x > 0.0 || !chunk.is_empty()) {
                                if !chunk.is_empty() {
                                    cur_items.push(FlowItem::Text {
                                        x: cur_x,
                                        text: std::mem::take(&mut chunk),
                                    });
                                    cur_x += chunk_w;
                                    chunk_w = 0.0;
                                }
                                flush_row(
                                    &mut rows,
                                    &mut cur_items,
                                    &mut cur_x,
                                    &mut cur_has_chip,
                                    &mut max_w,
                                );
                                if rows.len() >= probe_limit {
                                    let tail = &seg[g_off..];
                                    remaining_est = estimate_remaining_visual_lines(
                                        &[tail],
                                        inner_max,
                                        app.fonts.ui,
                                    ) + estimate_remaining_visual_lines(
                                        &paragraphs[para_idx + 1..],
                                        inner_max,
                                        app.fonts.ui,
                                    );
                                    stopped_mid_para = true;
                                    break;
                                }
                                // 换行后跳过行首纯空白，保持右对齐气泡左边干净
                                if g.chars().all(char::is_whitespace) {
                                    continue;
                                }
                            }
                            chunk.push_str(g);
                            chunk_w += gw;
                        }
                        if stopped_mid_para {
                            break;
                        }
                        if !chunk.is_empty() {
                            cur_items.push(FlowItem::Text {
                                x: cur_x,
                                text: chunk,
                            });
                            cur_x += chunk_w;
                        }
                    }
                    InlineToken::File {
                        display_name,
                        line_suffix,
                        path,
                        line_no,
                    } => {
                        let cw = measure_chip_width(
                            app,
                            frame,
                            true,
                            &display_name,
                            line_suffix.as_deref(),
                            inner_max,
                        );
                        if cur_x > 0.0 && cur_x + cw + 2.0 > inner_max {
                            flush_row(
                                &mut rows,
                                &mut cur_items,
                                &mut cur_x,
                                &mut cur_has_chip,
                                &mut max_w,
                            );
                        }
                        let x = if cur_x > 0.0 { cur_x + 1.0 } else { 0.0 };
                        cur_items.push(FlowItem::FileChip {
                            x,
                            w: cw,
                            display_name,
                            line_suffix,
                            path,
                            line_no,
                        });
                        cur_x = x + cw + 1.0;
                        cur_has_chip = true;
                    }
                    InlineToken::Skill { name } => {
                        let cw = measure_chip_width(app, frame, true, &name, None, inner_max);
                        if cur_x > 0.0 && cur_x + cw + 2.0 > inner_max {
                            flush_row(
                                &mut rows,
                                &mut cur_items,
                                &mut cur_x,
                                &mut cur_has_chip,
                                &mut max_w,
                            );
                        }
                        let x = if cur_x > 0.0 { cur_x + 1.0 } else { 0.0 };
                        cur_items.push(FlowItem::SkillChip { x, w: cw, name });
                        cur_x = x + cw + 1.0;
                        cur_has_chip = true;
                    }
                    InlineToken::Diagnostics { label } => {
                        let cw = measure_chip_width(app, frame, true, &label, None, inner_max);
                        if cur_x > 0.0 && cur_x + cw + 2.0 > inner_max {
                            flush_row(
                                &mut rows,
                                &mut cur_items,
                                &mut cur_x,
                                &mut cur_has_chip,
                                &mut max_w,
                            );
                        }
                        let x = if cur_x > 0.0 { cur_x + 1.0 } else { 0.0 };
                        cur_items.push(FlowItem::DiagnosticsChip { x, w: cw, label });
                        cur_x = x + cw + 1.0;
                        cur_has_chip = true;
                    }
                    InlineToken::ImageRef { label, index } => {
                        let cw = measure_chip_width(app, frame, false, &label, None, inner_max);
                        if cur_x > 0.0 && cur_x + cw + 2.0 > inner_max {
                            flush_row(
                                &mut rows,
                                &mut cur_items,
                                &mut cur_x,
                                &mut cur_has_chip,
                                &mut max_w,
                            );
                        }
                        let x = if cur_x > 0.0 { cur_x + 1.0 } else { 0.0 };
                        cur_items.push(FlowItem::ImageChipRef {
                            x,
                            w: cw,
                            label,
                            index,
                        });
                        cur_x = x + cw + 1.0;
                        cur_has_chip = true;
                    }
                }
            }

            if stopped_mid_para {
                if remaining_est == 0 && para_idx + 1 < paragraphs.len() {
                    remaining_est = estimate_remaining_visual_lines(
                        &paragraphs[para_idx + 1..],
                        inner_max,
                        app.fonts.ui,
                    );
                }
                break;
            }

            if !cur_items.is_empty() || rows.is_empty() {
                flush_row(
                    &mut rows,
                    &mut cur_items,
                    &mut cur_x,
                    &mut cur_has_chip,
                    &mut max_w,
                );
            }
        }
    }

    // 3. 判定折叠、展开与 400 行安全截断状态
    let total_rows_est = rows.len() + remaining_est;
    let mut collapsible = attach_total_rows > USER_ATTACH_COLLAPSED_ROWS || hidden_attachments > 0;
    let mut collapsed = !expanded && hidden_attachments > 0;
    let mut capped_at_max = false;

    if !expanded && rows.len() > USER_BUBBLE_COLLAPSE_THRESHOLD {
        rows.truncate(USER_BUBBLE_COLLAPSED_ROWS);
        collapsible = true;
        collapsed = true;
    } else if expanded && rows.len() > USER_BUBBLE_MAX_EXPANDED_ROWS {
        rows.truncate(USER_BUBBLE_MAX_EXPANDED_ROWS);
        collapsible = true;
        capped_at_max = true;
    } else if rows.len() > USER_BUBBLE_COLLAPSE_THRESHOLD {
        collapsible = true;
    }

    if collapsible {
        // 确保折叠底栏的「展开全部（共 N 行）」不会在极窄气泡内被过早截断
        max_w = max_w.max(148.0_f32.min(inner_max));
    }

    let body_h: f32 = rows.iter().map(|r| r.h).sum();
    let gap = if attach_h > 0.0 && body_h > 0.0 {
        7.0
    } else {
        0.0
    };
    let fold_h = if collapsible {
        USER_FOLD_BAR_GAP + USER_FOLD_BAR_H
    } else {
        0.0
    };
    let has_content = !attachments.is_empty() || !rows.is_empty();
    let total_h = attach_h + gap + body_h + fold_h;

    RichUserLayout {
        attachments,
        more_attach,
        attach_h,
        rows,
        max_w: max_w.min(inner_max),
        total_h,
        has_content,
        collapsible,
        collapsed,
        capped_at_max,
        total_rows_est,
        hidden_attachments,
    }
}

/// 在用户气泡内容区 `(origin_x, origin_y)` 绘制完整的附件胶囊条与富文本行，返回绘制后的底部 `y`。
///
/// 参数:
/// - `app`: 应用状态（用于写入文件点击热区与读取悬停状态）
/// - `frame`: 当前渲染帧
/// - `entry_id`: 当前用户条目 ID
/// - `layout`: 已排版好的 [`RichUserLayout`]
/// - `origin_x`: 气泡正文左边界
/// - `origin_y`: 气泡正文起点 `y`
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 内容区底部 `y` 坐标
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_rich_user_content(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    layout: &RichUserLayout,
    origin_x: f32,
    origin_y: f32,
    inner_w: f32,
    clip: Rect,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let bubble_bg = ui::user_bubble_surface(p);
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let mut y = origin_y;

    // 1. 绘制顶部结构化附件胶囊（跳过视口外胶囊，文件/选区点击可在主编辑器直达对应行）
    if !layout.attachments.is_empty() {
        if y + layout.attach_h >= clip.y && y <= clip.bottom() {
            for item in &layout.attachments {
                let rect = Rect::new(
                    (origin_x + item.x).round(),
                    (y + item.y).round(),
                    item.w,
                    ATTACH_CHIP_H,
                );
                if rect.bottom() < clip.y || rect.y > clip.bottom() {
                    continue;
                }
                match item.chip.kind {
                    UserAttachmentKind::Selection | UserAttachmentKind::File => {
                        let path = item
                            .chip
                            .open_path
                            .as_deref()
                            .unwrap_or(&item.chip.label);
                        draw_file_chip(
                            app,
                            frame,
                            rect,
                            bubble_bg,
                            &item.chip.label,
                            item.chip.line_suffix.as_deref(),
                            path,
                            item.chip.open_line,
                            hover,
                            clip,
                        );
                    }
                    UserAttachmentKind::Diagnostics => {
                        draw_diagnostics_chip(app, frame, rect, bubble_bg, &item.chip.label, clip);
                    }
                }
            }
            if let Some(more) = &layout.more_attach {
                let mr = Rect::new(
                    (origin_x + more.x).round(),
                    (y + more.y).round(),
                    more.w,
                    ATTACH_CHIP_H,
                );
                if mr.bottom() >= clip.y && mr.y <= clip.bottom() {
                    draw_more_attach_chip(app, frame, mr, more.count, entry_id, hover, clip);
                }
            }
        }
        y += layout.attach_h;
        if !layout.rows.is_empty() {
            y += 7.0;
        }
    }

    // 2. 逐行绘制可见视口内的普通文字与内联语义胶囊（跳过视口外长消息行）
    for row in &layout.rows {
        if y + row.h < clip.y || y > clip.bottom() {
            y += row.h;
            continue;
        }
        let row_rect = Rect::new(origin_x, y, layout.max_w.max(24.0), row.h);
        for item in &row.items {
            match item {
                FlowItem::Text { x, text } => {
                    ui_text(frame, app, origin_x + *x, row_rect, text, p.text, clip);
                }
                FlowItem::FileChip {
                    x,
                    w,
                    display_name,
                    line_suffix,
                    path,
                    line_no,
                } => {
                    let cy_top = (y + (row.h - INLINE_CHIP_H) / 2.0).round();
                    let rect = Rect::new((origin_x + *x).round(), cy_top, *w, INLINE_CHIP_H);
                    draw_file_chip(
                        app,
                        frame,
                        rect,
                        bubble_bg,
                        display_name,
                        line_suffix.as_deref(),
                        path,
                        *line_no,
                        hover,
                        clip,
                    );
                }
                FlowItem::SkillChip { x, w, name } => {
                    let cy_top = (y + (row.h - INLINE_CHIP_H) / 2.0).round();
                    let rect = Rect::new((origin_x + *x).round(), cy_top, *w, INLINE_CHIP_H);
                    draw_skill_chip(app, frame, rect, bubble_bg, name, clip);
                }
                FlowItem::DiagnosticsChip { x, w, label } => {
                    let cy_top = (y + (row.h - INLINE_CHIP_H) / 2.0).round();
                    let rect = Rect::new((origin_x + *x).round(), cy_top, *w, INLINE_CHIP_H);
                    draw_diagnostics_chip(app, frame, rect, bubble_bg, label, clip);
                }
                FlowItem::ImageChipRef { x, w, label, index } => {
                    let cy_top = (y + (row.h - INLINE_CHIP_H) / 2.0).round();
                    let rect = Rect::new((origin_x + *x).round(), cy_top, *w, INLINE_CHIP_H);
                    let hit = AgentHit::UserImageOpen(entry_id, *index);
                    let hov = hover == Some(hit);
                    ui::draw_bordered_card(
                        frame,
                        rect,
                        6.0,
                        if hov { p.accent } else { ui::hairline(p) },
                        ui::elevated_surface(p),
                        clip,
                    );
                    let shown = truncate_end(frame, label, app.fonts.ui_small, (rect.w - 12.0).max(16.0));
                    ui_text_small(
                        frame,
                        app,
                        rect.x + 6.0,
                        rect,
                        &shown,
                        if hov { p.text } else { p.text_muted },
                        rect.intersect(clip),
                    );
                    app.hits.agent.push(rect.intersect(clip), hit);
                }
            }
        }
        y += row.h;
    }

    draw_user_fold_footer(
        app,
        frame,
        entry_id,
        layout,
        origin_x,
        y,
        inner_w,
        bubble_bg,
        clip,
    )
}
