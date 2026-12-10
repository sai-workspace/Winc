//! 【Winc Agent】【专属网络搜索结果卡片】替代原始 JSON 控制台文本直出，面向内置 `web_search`
//! （`DeepSeek` 及第三方扩展供应商）与外部搜索工具提供清晰可扫描的桌面卡片体验：
//! - 折叠态保持 Synara 极简单行：`地球图标 + 联网搜索 · <查询词> + 结果数胶囊 ›`；
//! - 展开态升级为 12px 细描边圆角卡，呈现供应商与检索筛选条件胶囊、序号/可点击标题/来源域名/日期/双行摘要列表；
//! - 点击任意结果项直接调起系统默认浏览器打开对应网页（右键支持打开/复制链接/复制原始输出）；
//! - 超过 6 条结果默认收拢前 6 条并支持一键「展开全部」，报错或非 JSON 输出自动降级为控制台文本框不丢失信息。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::ToolLabelStyle;

use super::web_search_parse::{
    ParsedSearchResult, ParsedWebSearch, cached_parse_web_search, extract_search_filters,
    extract_search_query,
};
use super::{ToolViewArgs, draw_status_mark, is_tool_open, status_reserve};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::agent::icons as agent_icons;
use crate::view::agent::markdown::wrap_text_lines;
use crate::view::agent::tool_card::{
    draw_console_output, draw_tool_images, measure_console_output_height,
    measure_tool_images_height,
};
use crate::view::agent::ui;
use crate::view::{truncate_end, ui_text_small};

/// 折叠态单行高度与展开态顶栏高度（逻辑像素）。
const HEAD_H_COLLAPSED: f32 = 26.0;
const HEAD_H_EXPANDED: f32 = 30.0;
/// 可选筛选条件条高度（逻辑像素）。
const FILTER_ROW_H: f32 = 24.0;
/// 单条搜索结果内部各区高度常量（测量与绘制严格共用）。
const RESULT_PAD_Y: f32 = 7.0;
const RESULT_TITLE_H: f32 = 19.0;
const RESULT_SOURCE_H: f32 = 15.0;
const RESULT_SNIPPET_LINE_H: f32 = 16.0;
const RESULT_MAX_SNIPPET_LINES: usize = 2;
/// 展开态默认展示的结果条数上限，超出时提供底栏一键展开全部。
const INITIAL_VISIBLE_RESULTS: usize = 6;
/// 底部「展开全部 / 收起」操作行与空结果提示行高度。
const FOOTER_ROW_H: f32 = 24.0;
const EMPTY_BODY_H: f32 = 32.0;

/// 为顶部吸顶折叠标题栏提供网络搜索卡片的精简标题与结果数胶囊。
///
/// 参数:
/// - `app`: 应用状态
/// - `args`: 工具渲染参数
///
/// 返回:
/// - `(单行主标题, 可选结果数/状态胶囊)`
pub(super) fn sticky_summary(app: &App, args: &ToolViewArgs<'_>) -> (String, Option<String>) {
    let (is_failed, is_running) = status_flags(args.status);
    let parsed = (!is_failed)
        .then(|| cached_parse_web_search(args.entry_id, args.output))
        .flatten();
    let title = format_header_title(app, args, parsed.as_deref(), is_running);
    let badge = header_count_badge(parsed.as_deref(), is_failed, is_running);
    (title, badge)
}

/// 估算网络搜索卡片占用的逻辑高度（与 [`draw`] 像素级严格对齐）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `args`: 工具渲染参数
/// - `content_w`: 居中阅读列宽度
///
/// 返回:
/// - 卡片逻辑高度
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let img_h = measure_tool_images_height(app, args.entry_id, args.images, args.image_collapsed);
    if !is_open {
        return if img_h > 0.0 {
            HEAD_H_EXPANDED + img_h + 6.0
        } else {
            HEAD_H_COLLAPSED
        };
    }

    let (is_failed, _) = status_flags(args.status);
    let parsed = (!is_failed)
        .then(|| cached_parse_web_search(args.entry_id, args.output))
        .flatten();

    // 1. 解析为结构化搜索结果时按结果列表精确累加高度
    if let Some(data) = parsed.as_deref() {
        let mut h = HEAD_H_EXPANDED;
        if !extract_search_filters(args.raw_input).is_empty() {
            h += FILTER_ROW_H;
        }
        if data.results.is_empty() {
            h += EMPTY_BODY_H;
        } else {
            let show_all = app.agent.expanded_full_outputs.contains(&args.entry_id);
            let visible = if show_all {
                data.results.len()
            } else {
                data.results.len().min(INITIAL_VISIBLE_RESULTS)
            };
            let text_w = result_text_width(content_w);
            for item in data.results.iter().take(visible) {
                h += measure_result_row_height(app, frame, item, text_w);
            }
            if data.results.len() > INITIAL_VISIBLE_RESULTS {
                h += FOOTER_ROW_H;
            }
        }
        return h + img_h + 2.0;
    }

    // 2. 报错或非 JSON 文本回退为标准控制台输出框
    let out_h =
        measure_console_output_height(app, frame, args.entry_id, args.output, true, content_w);
    if out_h > 0.0 || img_h > 0.0 {
        HEAD_H_EXPANDED + out_h + img_h + 6.0
    } else {
        HEAD_H_COLLAPSED
    }
}

/// 绘制网络搜索工具行（折叠态）或结构化搜索结果卡片（展开态）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `args`: 工具渲染参数
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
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

    let (is_failed, is_running) = status_flags(args.status);
    let is_open = is_tool_open(app, args);
    let parsed = (!is_failed)
        .then(|| cached_parse_web_search(args.entry_id, args.output))
        .flatten();
    let has_images = !args.images.is_empty() && !args.image_collapsed;
    let has_body = (is_open && (parsed.is_some() || !args.output.trim().is_empty())) || has_images;

    // 1. 展开态绘制统一 12px 极细描边圆角卡片容器
    if has_body {
        let border = if is_failed {
            p.error.alpha(0.32)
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

    // 2. 绘制顶栏（地球矢量图标 + 干净检索词 + 可选供应商徽标 + 结果数胶囊 + 折叠箭头）
    let hit = AgentHit::ToolToggle(args.entry_id);
    let title_text = format_header_title(app, args, parsed.as_deref(), is_running);
    let count_badge = header_count_badge(parsed.as_deref(), is_failed, is_running);
    let provider_badge = has_body
        .then(|| header_provider_badge(parsed.as_deref()))
        .flatten();

    let count_w = count_badge
        .as_deref()
        .map_or(0.0, |b| ui::measure_pill_w(app, frame, b) + 8.0);
    let provider_w = provider_badge
        .as_deref()
        .map_or(0.0, |b| ui::measure_pill_w(app, frame, b) + 6.0);
    let text_w = frame.measure(Font::ui(app.fonts.ui_small), &title_text);
    let head_h = if has_body {
        HEAD_H_EXPANDED
    } else {
        HEAD_H_COLLAPSED
    };
    let head_w = if has_body {
        rect.w
    } else {
        (text_w + 48.0 + count_w + status_reserve(args.status)).min(rect.w)
    };
    let head = Rect::new(rect.x, rect.y, head_w, head_h);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(
            if has_body { head.inset(2.0, 2.0) } else { head },
            RADIUS_ROW,
            p.hover,
            clip,
        );
    }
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
    agent_icons::globe(frame, (ix, cy), icon_col, clip);

    let chevron_x = head.right() - 10.0;
    let mut right_edge = draw_status_mark(frame, p, args.status, chevron_x - 10.0, cy, clip);
    icons::chevron(
        frame,
        (chevron_x, cy),
        5.0,
        if is_open {
            Direction::Down
        } else {
            Direction::Right
        },
        if hovered { p.text } else { p.text_dim },
        clip,
    );

    if let Some(badge) = count_badge.as_deref() {
        let bw = ui::measure_pill_w(app, frame, badge);
        if right_edge - bw > ix + 52.0 {
            let (bg, fg) = if is_failed {
                (
                    ui::tinted_surface(ui::elevated_surface(p), p.error, 0.14),
                    p.error,
                )
            } else if is_running {
                (
                    ui::tinted_surface(ui::elevated_surface(p), p.accent, 0.12),
                    p.accent,
                )
            } else {
                (ui::soft_surface(p), p.text_dim)
            };
            ui::draw_pill_badge(app, frame, right_edge - bw, cy, badge, bg, None, fg, clip);
            right_edge = right_edge - bw - 6.0;
        }
    }

    if let Some(prov) = provider_badge.as_deref()
        && right_edge - provider_w > ix + 64.0
    {
        let pw = ui::measure_pill_w(app, frame, prov);
        ui::draw_pill_badge(
            app,
            frame,
            right_edge - pw,
            cy,
            prov,
            ui::soft_surface(p),
            None,
            p.text_dim,
            clip,
        );
        right_edge = right_edge - pw - 6.0;
    }

    let title_x = ix + 13.0;
    let max_title_w = (right_edge - title_x - 4.0).max(20.0);
    let shown_title = truncate_end(frame, &title_text, app.fonts.ui_small, max_title_w);
    let title_col = if has_body || hovered {
        p.text
    } else {
        p.text_muted
    };
    if is_running {
        ui::draw_shimmer_text(app, frame, title_x, head, &shown_title, p.text_dim, p.text, clip);
    } else {
        ui_text_small(frame, app, title_x, head, &shown_title, title_col, clip);
    }
    app.hits.agent.push(head.intersect(clip), hit);

    if !is_open {
        let _ = draw_tool_images(
            app,
            frame,
            args.entry_id,
            args.images,
            args.image_collapsed,
            rect,
            head.bottom() + 4.0,
            clip,
        );
        return;
    }

    // 3. 结构化搜索结果视图：可选筛选胶囊条 + 序号/标题/来源/日期/双行摘要列表 + 展开全部底栏
    let mut y = head.bottom();
    if let Some(data) = parsed.as_deref() {
        let filters = extract_search_filters(args.raw_input);
        if !filters.is_empty() {
            y = draw_filter_strip(app, frame, p, rect, y, &filters, clip);
        }
        if data.results.is_empty() {
            draw_divider(frame, p, rect, y, clip);
            let empty_r = Rect::new(rect.x + 12.0, y + 1.0, (rect.w - 24.0).max(40.0), EMPTY_BODY_H - 2.0);
            ui_text_small(
                frame,
                app,
                empty_r.x,
                empty_r,
                "未检索到匹配的公开网页结果",
                p.text_dim,
                clip,
            );
            y += EMPTY_BODY_H;
        } else {
            let show_all = app.agent.expanded_full_outputs.contains(&args.entry_id);
            let visible = if show_all {
                data.results.len()
            } else {
                data.results.len().min(INITIAL_VISIBLE_RESULTS)
            };
            let text_w = result_text_width(rect.w);
            for (idx, item) in data.results.iter().take(visible).enumerate() {
                let row_h = measure_result_row_height(app, frame, item, text_w);
                draw_divider(frame, p, rect, y, clip);
                let row_rect = Rect::new(rect.x, y, rect.w, row_h);
                if row_rect.bottom() >= clip.y && row_rect.y <= clip.bottom() {
                    draw_result_row(app, frame, p, idx + 1, item, row_rect, text_w, hover, clip);
                }
                y += row_h;
            }
            if data.results.len() > INITIAL_VISIBLE_RESULTS {
                draw_divider(frame, p, rect, y, clip);
                y = draw_expand_footer(
                    app,
                    frame,
                    p,
                    args.entry_id,
                    data.results.len(),
                    show_all,
                    rect,
                    y,
                    hover,
                    clip,
                );
            }
        }
        let _ = draw_tool_images(
            app,
            frame,
            args.entry_id,
            args.images,
            args.image_collapsed,
            rect,
            y + 2.0,
            clip,
        );
        return;
    }

    // 4. 报错或非结构化文本自动降级至控制台文本框，保证完整错误诊断可读
    let next_y = draw_console_output(
        app,
        frame,
        args.entry_id,
        args.output,
        true,
        rect,
        head.bottom() + 4.0,
        clip,
    );
    let _ = draw_tool_images(
        app,
        frame,
        args.entry_id,
        args.images,
        args.image_collapsed,
        rect,
        next_y,
        clip,
    );
}

/// 绘制顶栏下方的紧凑检索筛选条件胶囊条（仅在入参携带域名/语言/时间过滤时出现）。
fn draw_filter_strip(
    app: &App,
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    rect: Rect,
    y: f32,
    filters: &[String],
    clip: Rect,
) -> f32 {
    draw_divider(frame, p, rect, y, clip);
    let cy = y + FILTER_ROW_H / 2.0;
    let mut cx = rect.x + 12.0;
    let limit_x = rect.right() - 12.0;
    let bg = ui::soft_surface(p);
    for chip in filters {
        let w = ui::measure_pill_w(app, frame, chip);
        if cx + w > limit_x && cx > rect.x + 12.0 {
            break;
        }
        let avail = (limit_x - cx).max(24.0);
        let shown = truncate_end(frame, chip, app.fonts.ui_small, (avail - 12.0).max(12.0));
        cx = ui::draw_pill_badge(app, frame, cx, cy, &shown, bg, None, p.text_dim, clip) + 6.0;
    }
    y + FILTER_ROW_H
}

/// 绘制单条结构化网页搜索结果行（序号微标 + 可点击标题 + 可选日期/外链图标 + 来源域名 + 最多两行摘要）。
#[allow(clippy::too_many_arguments)]
fn draw_result_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    rank: usize,
    item: &ParsedSearchResult,
    row_rect: Rect,
    text_w: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let can_open = crate::system::openable_url(&item.url);
    let url_hit = if can_open {
        let idx = app.hits.agent.url_targets.len();
        app.hits.agent.url_targets.push(item.url.clone());
        Some(AgentHit::ToolOpenUrl(idx))
    } else {
        None
    };
    let row_hov = url_hit.is_some_and(|h| hover == Some(h));
    let hit_box = Rect::new(
        row_rect.x + 4.0,
        row_rect.y + 2.0,
        (row_rect.w - 8.0).max(20.0),
        (row_rect.h - 4.0).max(16.0),
    );
    if row_hov {
        frame.rect_clipped(hit_box, RADIUS_ROW, p.hover, clip);
    }

    // 1. 左侧紧凑序号微标（18×18 圆角柔色方块，悬停同步轻染强调色）
    let mut y = row_rect.y + RESULT_PAD_Y;
    let rank_r = Rect::new(row_rect.x + 10.0, (y + 0.5).round(), 18.0, 18.0);
    let rank_bg = if row_hov {
        ui::tinted_surface(ui::elevated_surface(p), p.accent, if p.dark { 0.20 } else { 0.11 })
    } else {
        ui::soft_surface(p)
    };
    let rank_fg = if row_hov { p.accent } else { p.text_dim };
    frame.rect_clipped(rank_r, 5.0, rank_bg, clip);
    let rank_str = rank.to_string();
    let rank_font = Font::ui(10.5);
    let rm = frame.metrics(rank_font);
    let rw = frame.measure(rank_font, &rank_str);
    let r_base = rank_r.y + (rank_r.h - rm.ascent - rm.descent) / 2.0 + rm.ascent;
    frame.text(
        rank_font,
        (rank_r.x + (rank_r.w - rw) / 2.0, r_base),
        &rank_str,
        rank_fg,
        rank_r.intersect(clip),
    );

    // 2. 第一行：结果标题 + 右侧可选日期与悬停外链箭头
    let text_x = row_rect.x + 34.0;
    let mut title_right = row_rect.right() - 10.0;
    let title_row = Rect::new(text_x, y, text_w, RESULT_TITLE_H);
    let tcy = title_row.y + title_row.h / 2.0;
    if can_open && row_hov {
        agent_icons::external_link(frame, (title_right - 6.0, tcy), p.accent, clip);
        title_right -= 18.0;
    }
    if let Some(date) = item.date.as_deref() {
        let df = Font::ui(10.5);
        let dm = frame.metrics(df);
        let dw = frame.measure(df, date);
        if title_right - dw > text_x + 72.0 {
            let d_base = tcy + (dm.ascent - dm.descent) / 2.0;
            frame.text(df, (title_right - dw, d_base), date, p.text_dim, clip);
            title_right -= dw + 10.0;
        }
    }
    let title_avail = (title_right - text_x).max(32.0);
    let title_font = Font::ui(app.fonts.ui_small);
    let shown_title = truncate_end(frame, &item.title, app.fonts.ui_small, title_avail);
    let title_ink = if row_hov { p.accent } else { p.text };
    ui_text_small(frame, app, text_x, title_row, &shown_title, title_ink, clip);
    if row_hov {
        let tw = frame.measure(title_font, &shown_title).min(title_avail);
        let under_y = (title_row.y + (title_row.h + app.fonts.ui_small * 0.72) / 2.0 + 1.5).round();
        frame.rect_clipped(
            Rect::new(text_x, under_y, tw, 1.0),
            0.0,
            p.accent.alpha(0.75),
            clip,
        );
    }
    y += RESULT_TITLE_H;

    // 3. 第二行：来源站点与精简网址路径
    if !item.source_line.is_empty() {
        let sf = Font::ui(10.5);
        let sm = frame.metrics(sf);
        let src_shown = truncate_end(frame, &item.source_line, 10.5, text_w);
        let s_col = if row_hov {
            p.accent.alpha(0.82)
        } else {
            p.text_dim
        };
        let s_base = y + (RESULT_SOURCE_H - sm.ascent - sm.descent) / 2.0 + sm.ascent;
        frame.text(sf, (text_x, s_base), &src_shown, s_col, clip);
        y += RESULT_SOURCE_H;
    }

    // 4. 第三/四行：清洗后的双行摘要（超出两行时于第二行末优雅省略）
    if !item.snippet.is_empty() {
        y += 2.0;
        let lines = wrap_text_lines(frame, &item.snippet, app.fonts.ui_small, text_w);
        let shown_n = lines.len().min(RESULT_MAX_SNIPPET_LINES);
        for (i, line) in lines.iter().take(shown_n).enumerate() {
            let line_r = Rect::new(text_x, y, text_w, RESULT_SNIPPET_LINE_H);
            if line_r.bottom() >= clip.y && line_r.y <= clip.bottom() {
                if i + 1 == RESULT_MAX_SNIPPET_LINES && lines.len() > RESULT_MAX_SNIPPET_LINES {
                    let with_ell = format!("{line}…");
                    let clipped = truncate_end(frame, &with_ell, app.fonts.ui_small, text_w);
                    ui_text_small(frame, app, text_x, line_r, &clipped, p.text_muted, clip);
                } else {
                    ui_text_small(frame, app, text_x, line_r, line, p.text_muted, clip);
                }
            }
            y += RESULT_SNIPPET_LINE_H;
        }
    }

    if let Some(hit) = url_hit {
        app.hits.agent.push(hit_box.intersect(clip), hit);
    }
}

/// 绘制底部「展开全部 N 条结果 / 收起至前 6 条」切换行。
#[allow(clippy::too_many_arguments)]
fn draw_expand_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    entry_id: u64,
    total_count: usize,
    show_all: bool,
    rect: Rect,
    y: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) -> f32 {
    let hit = AgentHit::ToolOutputExpand(entry_id);
    let hovered = hover == Some(hit);
    let foot = Rect::new(rect.x + 6.0, y + 2.0, (rect.w - 12.0).max(24.0), FOOTER_ROW_H - 4.0);
    if hovered {
        frame.rect_clipped(foot, RADIUS_ROW, p.hover, clip);
    }
    let label = if show_all {
        format!("收起至前 {INITIAL_VISIBLE_RESULTS} 条结果")
    } else {
        format!(
            "展开全部 {total_count} 条结果（其余 {} 条）",
            total_count.saturating_sub(INITIAL_VISIBLE_RESULTS)
        )
    };
    let ink = if hovered { p.accent } else { p.text_muted };
    let shown = truncate_end(frame, &label, app.fonts.ui_small, (foot.w - 26.0).max(24.0));
    let w = frame.measure(Font::ui(app.fonts.ui_small), &shown);
    ui_text_small(frame, app, foot.x + 6.0, foot, &shown, ink, clip);
    icons::chevron(
        frame,
        ((foot.x + 6.0 + w + 9.0).min(foot.right() - 8.0), foot.y + foot.h / 2.0 + 0.5),
        4.6,
        if show_all {
            Direction::Up
        } else {
            Direction::Down
        },
        ink,
        clip,
    );
    app.hits.agent.push(foot.intersect(clip), hit);
    y + FOOTER_ROW_H
}

/// 计算单条搜索结果行文本区可用宽度（扣除左侧序号槽与左右边距）。
fn result_text_width(card_w: f32) -> f32 {
    (card_w - 44.0).max(60.0)
}

/// 精确估算单条搜索结果行所需逻辑高度（与 [`draw_result_row`] 严格同源）。
fn measure_result_row_height(
    app: &App,
    frame: &mut Frame<'_>,
    item: &ParsedSearchResult,
    text_w: f32,
) -> f32 {
    let source_h = if item.source_line.is_empty() {
        0.0
    } else {
        RESULT_SOURCE_H
    };
    let snippet_h = if item.snippet.is_empty() {
        0.0
    } else {
        let lines = wrap_text_lines(frame, &item.snippet, app.fonts.ui_small, text_w);
        let n = lines.len().min(RESULT_MAX_SNIPPET_LINES);
        if n > 0 {
            2.0 + n as f32 * RESULT_SNIPPET_LINE_H
        } else {
            0.0
        }
    };
    RESULT_PAD_Y * 2.0 + RESULT_TITLE_H + source_h + snippet_h
}

/// 绘制卡片内部 1px 柔和横向分隔线。
fn draw_divider(
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    rect: Rect,
    y: f32,
    clip: Rect,
) {
    frame.rect_clipped(
        Rect::new(rect.x + 1.0, y.round(), (rect.w - 2.0).max(0.0), 1.0),
        0.0,
        ui::soft_divider(p),
        clip,
    );
}

/// 解析工具状态字符串为 `(是否失败, 是否运行中)`。
fn status_flags(status: &str) -> (bool, bool) {
    let low = status.trim().to_ascii_lowercase();
    let is_failed = matches!(low.as_str(), "failed" | "error");
    let is_running = matches!(low.as_str(), "in_progress" | "running" | "pending");
    (is_failed, is_running)
}

/// 生成面向用户阅读的紧凑搜索标题（如 `联网搜索 · DeepSeek V4`）。
fn format_header_title(
    app: &App,
    args: &ToolViewArgs<'_>,
    parsed: Option<&ParsedWebSearch>,
    is_running: bool,
) -> String {
    let query = extract_search_query(args, parsed);
    let verb = match (app.agent.prefs.tool_labels, is_running) {
        (ToolLabelStyle::Semantic, true) => "Searching web",
        (ToolLabelStyle::Semantic, false) => "Web Search",
        (_, true) => "正在联网搜索",
        (_, false) => "联网搜索",
    };
    if query.is_empty() {
        verb.to_owned()
    } else {
        format!("{verb} · {query}")
    }
}

/// 生成结果条数或状态徽标文案。
fn header_count_badge(
    parsed: Option<&ParsedWebSearch>,
    is_failed: bool,
    is_running: bool,
) -> Option<String> {
    if is_failed {
        return Some("失败".to_owned());
    }
    if is_running {
        return Some("联网中".to_owned());
    }
    if let Some(data) = parsed {
        if data.truncated && data.declared_count > data.results.len() {
            return Some(format!("{} / {} 条", data.results.len(), data.declared_count));
        }
        return Some(format!("{} 条结果", data.results.len()));
    }
    Some("网络检索".to_owned())
}

/// 生成展开态顶栏展示的搜索供应商标识（自动回退时附带 `回退` 提示）。
fn header_provider_badge(parsed: Option<&ParsedWebSearch>) -> Option<String> {
    let data = parsed?;
    let prov = data.provider.as_deref()?.trim();
    if prov.is_empty() {
        return None;
    }
    if data.fallback_used {
        Some(format!("{prov} · 回退"))
    } else {
        Some(prov.to_owned())
    }
}
