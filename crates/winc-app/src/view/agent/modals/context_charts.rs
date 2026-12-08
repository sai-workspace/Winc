//! 【Winc Agent】【上下文窗口图表组件】负责七大语义分类配色（对齐 Magpie `PARTS`）、
//! 双层 Squarified Treemap 占比地图、45 度斜线纹理「剩余空间」区块、400 格单元网格模式
//! 以及底行分类图例与视图切换器。

use cpui_render::{Color, Font, Frame, Rect, Stroke};

use crate::app::agent::context_detail::ContextDetailHit;
use crate::app::agent::context_treemap::magpie_used_width_fraction;
use crate::app::agent::context_window::{
    ContextCategory, ContextViewMode, ContextWindowModalState, build_treemap_tiles,
    build_waffle_cells, format_ctx_tokens,
};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::theme::Palette;
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::truncate_end;

/// 悬停在 Treemap 区块或网格分类上时生成的即时浮层详卡数据（由 `context_window::draw` 在最顶层绘制）。
#[derive(Clone, Debug)]
pub(super) struct HoveredChartCallout {
    /// 悬停目标的锚定矩形（窗口逻辑坐标）
    pub(super) anchor: Rect,
    /// 所属上下文分类（用于同步高亮图例与明细行）
    pub(super) category: ContextCategory,
    /// 对应 `snapshot.items` 下标（细粒度单条目区块存在，汇总区块为 `None`）
    pub(super) item_index: Option<usize>,
    /// 完整未截断的区块标题
    pub(super) label: String,
    /// 占用 Token 数
    pub(super) tokens: u64,
    /// 占总上下文窗口百分比（0.0..=100.0）
    pub(super) share_pct: f64,
}

/// 单个上下文语义分类在当前深浅主题下的整套视觉色板。
#[derive(Clone, Copy)]
pub(super) struct CategoryStyle {
    /// 图例小方块、进度条与高亮强调主色
    pub(super) accent: Color,
    /// Treemap 区块柔和填充底色
    pub(super) tile_bg: Color,
    /// Treemap 区块常态描边色
    pub(super) tile_border: Color,
    /// Treemap 区块悬停/聚焦描边色
    pub(super) tile_border_hot: Color,
    /// Treemap 区块内主标题文字色
    pub(super) tile_title: Color,
    /// Treemap 区块内副标题文字色
    pub(super) tile_sub: Color,
}

/// 按语义分类与深浅主题生成高可读、克制对比度的配色组。
///
/// 参数:
/// - `p`: 当前主题调色板
/// - `surface`: 外层浮卡底色
/// - `cat`: 六大上下文分类之一
///
/// 返回:
/// - 完整的 `CategoryStyle` 配色组
pub(super) fn category_style(p: &Palette, surface: Color, cat: ContextCategory) -> CategoryStyle {
    let (accent, light_title) = match cat {
        ContextCategory::SystemPrompt => (
            if p.dark { Color::hex(0xA78BFA) } else { Color::hex(0x8B5CF6) },
            Color::hex(0x6D28D9),
        ),
        ContextCategory::Tools => (
            if p.dark { Color::hex(0x22D3EE) } else { Color::hex(0x0891B2) },
            Color::hex(0x0E7490),
        ),
        ContextCategory::Skills => (
            if p.dark { Color::hex(0x94A3B8) } else { Color::hex(0x64748B) },
            Color::hex(0x475569),
        ),
        ContextCategory::Memory => (
            if p.dark { Color::hex(0xFBBF24) } else { Color::hex(0xD97706) },
            Color::hex(0xB45309),
        ),
        ContextCategory::Files => (
            if p.dark { Color::hex(0x4ADE80) } else { Color::hex(0x16A34A) },
            Color::hex(0x15803D),
        ),
        ContextCategory::ToolResults => (
            if p.dark { Color::hex(0xFB923C) } else { Color::hex(0xEA580C) },
            Color::hex(0xC2410C),
        ),
        ContextCategory::Conversation => (
            if p.dark { Color::hex(0x60A5FA) } else { Color::hex(0x2563EB) },
            Color::hex(0x1D4ED8),
        ),
    };

    let bg_alpha = if p.dark { 0.16 } else { 0.10 };
    let border_alpha = if p.dark { 0.34 } else { 0.28 };
    let hot_alpha = if p.dark { 0.72 } else { 0.68 };
    let title_col = if p.dark { accent } else { light_title };
    let sub_col = title_col.alpha(if p.dark { 0.78 } else { 0.74 });

    CategoryStyle {
        accent,
        tile_bg: ui::tinted_surface(surface, accent, bg_alpha),
        tile_border: ui::tinted_surface(surface, accent, border_alpha),
        tile_border_hot: ui::tinted_surface(surface, accent, hot_alpha),
        tile_title: title_col,
        tile_sub: sub_col,
    }
}

/// 绘制主上下文可视化容器（Treemap 模式含 45 度斜线剩余空间，Grid 模式绘制 20×6 单元网格）。
///
/// 参数:
/// - `app`: 应用状态（用于记录区块命中与悬停提示）
/// - `frame`: 当前渲染帧
/// - `ctx`: 上下文窗口浮层状态
/// - `area`: 图表外框矩形
/// - `surface`: 所在浮卡表面底色
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 若鼠标当前正悬停于某个图表区块或网格分类，返回供顶层绘制的 [`HoveredChartCallout`]
pub(super) fn draw_context_visualization(
    app: &mut App,
    frame: &mut Frame<'_>,
    ctx: &ContextWindowModalState,
    area: Rect,
    surface: Color,
    clip: Rect,
) -> Option<HoveredChartCallout> {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 1. Treemap 模式直接平铺圆角区块与右侧剩余空间（与外栏左右齐平，避免双层嵌套框）；网格模式保留浅描边画布框
    match ctx.view_mode {
        ContextViewMode::Treemap => {
            if area.w < 24.0 || area.h < 24.0 {
                return None;
            }
            draw_treemap_body(app, frame, p, ctx, area, surface, hover, clip)
        }
        ContextViewMode::Grid => {
            ui::draw_bordered_card(frame, area, 8.0, ui::soft_divider(p), surface, clip);
            let inner = area.inset(5.0, 5.0);
            if inner.w < 24.0 || inner.h < 24.0 {
                return None;
            }
            draw_waffle_grid_body(app, frame, p, ctx, inner, surface, hover, clip)
        }
    }
}

/// 在可视化容器内绘制双层 Squarified Treemap（左侧已用区块 + 右侧斜线纹理剩余空间）。
#[allow(clippy::too_many_arguments)]
fn draw_treemap_body(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    inner: Rect,
    surface: Color,
    hover: Option<AgentHit>,
    clip: Rect,
) -> Option<HoveredChartCallout> {
    let snap = &ctx.snapshot;
    let raw_ratio = snap.used_ratio();
    let free_tokens = snap.free_tokens();
    let gap = 5.0_f32;
    let mut callout: Option<HoveredChartCallout> = None;

    // 1. 对齐 Magpie `tilesOf` 非线性宽度映射 `share^0.35`，低占比时保留清晰可读区域
    let used_frac = if snap.used_tokens == 0 || snap.items.is_empty() {
        0.0
    } else if free_tokens == 0 {
        1.0
    } else {
        magpie_used_width_fraction(snap.used_tokens, snap.window_tokens, inner.w - gap)
    };

    let (used_rect, free_rect) = if used_frac <= 0.001 {
        (Rect::new(inner.x, inner.y, 0.0, inner.h), inner)
    } else if used_frac >= 0.999 {
        (inner, Rect::new(inner.right(), inner.y, 0.0, inner.h))
    } else {
        let max_uw = (inner.w - gap - 36.0).max(36.0);
        let uw = ((inner.w - gap) * used_frac).round().clamp(36.0, max_uw);
        let fw = (inner.w - gap - uw).max(0.0);
        (
            Rect::new(inner.x, inner.y, uw, inner.h),
            Rect::new(inner.x + uw + gap, inner.y, fw, inner.h),
        )
    };

    // 2. 绘制左侧所有已用分类 Treemap 区块：支持直接悬停提亮/柔光抬升、邻块柔化及明细行/图例反向联动
    if used_rect.w >= 12.0 {
        let tiles = build_treemap_tiles(&snap.items, used_rect);
        let title_font = Font::ui(11.0).bold();
        let sub_font = Font::ui(10.0);
        let title_m = frame.metrics(title_font);
        let sub_m = frame.metrics(sub_font);

        let hovered_tile_idx = match hover {
            Some(AgentHit::ContextTile(idx)) => Some(idx),
            _ => None,
        };
        let hovered_row_idx = match hover {
            Some(AgentHit::ContextRow(idx)) => Some(idx),
            _ => None,
        };
        let hovered_cat = match hover {
            Some(AgentHit::ContextDetail(ContextDetailHit::OpenCategory(cat))) => Some(cat),
            _ => None,
        };
        let any_spotlight =
            hovered_tile_idx.is_some() || hovered_row_idx.is_some() || hovered_cat.is_some();

        for tile in tiles {
            let tr = tile.rect.inset(1.5, 1.5);
            if tr.w < 3.0 || tr.h < 3.0 {
                continue;
            }
            let tile_idx = app.hits.agent.context_tile_tips.len();
            let hit = AgentHit::ContextTile(tile_idx);
            let is_direct_hov = hovered_tile_idx == Some(tile_idx);
            let is_linked_hov = hovered_row_idx.is_some_and(|ri| {
                tile.item_index == Some(ri)
                    || (tile.item_index.is_none()
                        && snap.items.get(ri).is_some_and(|it| it.category == tile.category))
            }) || hovered_cat == Some(tile.category);
            let is_hov = is_direct_hov || is_linked_hov;
            let filter_dimmed = ctx.filter.is_some_and(|want| want != tile.category);
            let hover_dimmed = any_spotlight && !is_hov;
            let dimmed = filter_dimmed || hover_dimmed;
            let st = category_style(p, surface, tile.category);

            let bg = if is_hov {
                ui::tinted_surface(surface, st.accent, if p.dark { 0.30 } else { 0.21 })
            } else if dimmed {
                ui::tinted_surface(surface, st.accent, if p.dark { 0.075 } else { 0.05 })
            } else {
                st.tile_bg
            };
            let border = if is_hov {
                st.accent
            } else if ctx.filter == Some(tile.category) {
                st.tile_border_hot
            } else if dimmed {
                ui::soft_divider(p)
            } else {
                st.tile_border
            };

            let radius = 6.0_f32.min(tr.w * 0.45).min(tr.h * 0.45);
            let draw_clip = inner.intersect(clip);
            if is_hov && tr.w > 6.0 && tr.h > 6.0 {
                let covered = frame.covered(tr, radius);
                let glow = st.accent.alpha(if p.dark { 0.32 } else { 0.20 });
                frame.within(clip, |frame| {
                    frame.shadow(tr, radius, 8.0, 1.5, glow, Some(covered));
                });
            }
            ui::draw_bordered_card(frame, tr, radius, border, bg, draw_clip);

            let pad_x = 7.0;
            let pad_y = 6.0;
            let text_w = tr.w - pad_x * 2.0;
            let tile_clip = tr.inset(1.0, 1.0).intersect(clip);
            if text_w >= 26.0 && tr.h >= 22.0 {
                let t_col = if is_hov {
                    if p.dark { p.text } else { st.tile_title }
                } else if dimmed {
                    st.tile_title.alpha(0.52)
                } else {
                    st.tile_title
                };
                let shown = truncate_end(frame, &tile.label, 11.0, text_w);
                let baseline1 = tr.y + pad_y + title_m.ascent;
                frame.text(title_font, (tr.x + pad_x, baseline1), &shown, t_col, tile_clip);

                if tr.h >= 38.0 {
                    let sub_raw = format!(
                        "{} · {}",
                        format_ctx_tokens(tile.tokens),
                        tile.category.label()
                    );
                    let sub_shown = truncate_end(frame, &sub_raw, 10.0, text_w);
                    let s_col = if is_hov {
                        st.tile_title.alpha(0.92)
                    } else if dimmed {
                        st.tile_sub.alpha(0.46)
                    } else {
                        st.tile_sub
                    };
                    let baseline2 = baseline1 + title_m.descent + 3.0 + sub_m.ascent;
                    frame.text(sub_font, (tr.x + pad_x, baseline2), &sub_shown, s_col, tile_clip);
                }
            }

            let pct = if snap.window_tokens > 0 {
                (tile.tokens as f64 / snap.window_tokens as f64) * 100.0
            } else {
                0.0
            };
            if is_direct_hov {
                callout = Some(HoveredChartCallout {
                    anchor: tr,
                    category: tile.category,
                    item_index: tile.item_index,
                    label: tile.label.clone(),
                    tokens: tile.tokens,
                    share_pct: pct,
                });
            }
            let tip = format!(
                "{} · {} tokens（{}，占总窗口 {:.2}%）· 点击查看详细内容",
                tile.label,
                format_ctx_tokens(tile.tokens),
                tile.category.label(),
                pct
            );
            app.hits
                .agent
                .context_tile_tips
                .push((tile.category.filter_slot(), tile.item_index, tip));
            app.hits.agent.push(tr.intersect(clip), hit);
        }
    }

    // 3. 绘制右侧「剩余空间」区块与 45 度细斜线底纹
    if free_rect.w >= 24.0 && free_rect.h >= 16.0 {
        let free_clip = free_rect.intersect(clip);
        let free_bg = if p.dark {
            ui::tinted_surface(surface, p.text, 0.025)
        } else {
            ui::tinted_surface(surface, p.frame_bg, 0.35)
        };
        ui::draw_bordered_card(frame, free_rect, 6.0, ui::soft_divider(p), free_bg, free_clip);

        // 45 度对角斜线纹理（严格裁剪在圆角内缩区内部）
        let hatch_clip = free_rect.inset(2.0, 2.0).intersect(clip);
        let hatch_col = p.text.alpha(if p.dark { 0.065 } else { 0.055 });
        let step = 9.0_f32;
        let span = free_rect.w + free_rect.h;
        let mut strokes = Vec::with_capacity((span / step) as usize + 2);
        let mut d = -free_rect.h;
        while d < free_rect.w + free_rect.h {
            let x0 = free_rect.x + d;
            let y0 = free_rect.bottom();
            let x1 = x0 + free_rect.h;
            let y1 = free_rect.y;
            strokes.push(Stroke::Line(x0, y0, x1, y1));
            d += step;
        }
        frame.stroke(&strokes, 1.0, hatch_col, hatch_clip);

        // 左上角清晰文字说明（加极浅半透明底垫确保与斜线无干扰）
        let free_pct = ((1.0 - raw_ratio) * 100.0).clamp(0.0, 100.0).round() as u32;
        let lbl_font = Font::ui(11.0);
        let sub_font = Font::ui(10.0);
        let lbl_m = frame.metrics(lbl_font);
        let sub_m = frame.metrics(sub_font);
        let sub_txt = format!("{} · {free_pct}%", format_ctx_tokens(free_tokens));
        let badge_w = frame
            .measure(lbl_font, "剩余空间")
            .max(frame.measure(sub_font, &sub_txt))
            + 12.0;
        let badge_r = Rect::new(
            free_rect.x + 6.0,
            free_rect.y + 5.0,
            badge_w.min(free_rect.w - 12.0),
            32.0,
        );
        frame.rect_clipped(badge_r, 4.0, free_bg.alpha(0.82), hatch_clip);
        let b1 = badge_r.y + 4.0 + lbl_m.ascent;
        frame.text(lbl_font, (badge_r.x + 4.0, b1), "剩余空间", p.text_muted, hatch_clip);
        let b2 = b1 + lbl_m.descent + 2.5 + sub_m.ascent;
        frame.text(sub_font, (badge_r.x + 4.0, b2), &sub_txt, p.text_dim, hatch_clip);
    }

    callout
}

/// 在可视化容器内绘制 Magpie 400 格单元网格（宽屏 50×8、紧凑 40×10 / 25×16，每格代表 1/400 窗口；点击色块可查看该分类全文）。
#[allow(clippy::too_many_arguments)]
fn draw_waffle_grid_body(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    inner: Rect,
    surface: Color,
    hover: Option<AgentHit>,
    clip: Rect,
) -> Option<HoveredChartCallout> {
    // 1. 调用 Magpie 最大余数法生成精确 400 格语义分类归属
    let cell_cats = build_waffle_cells(&ctx.snapshot);
    let (cols, rows) = if inner.w > 480.0 {
        (50usize, 8usize)
    } else if inner.h >= inner.w * 0.48 {
        (25usize, 16usize)
    } else {
        (40usize, 10usize)
    };

    // 2. 均匀居中排布 400 枚圆角方格，严格对齐 Magpie `gap: 2px; border-radius: 2px`，并按行合并同类色块注册点击钻取
    let gap = 2.0_f32;
    let pad = 4.0_f32;
    let avail_w = (inner.w - pad * 2.0).max(20.0);
    let avail_h = (inner.h - pad * 2.0).max(20.0);
    let cell_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(2.0);
    let cell_h = ((avail_h - gap * (rows as f32 - 1.0)) / rows as f32).max(2.0);
    let cell_s = cell_w.min(cell_h).min(18.0);
    let grid_w = cell_s * cols as f32 + gap * (cols as f32 - 1.0);
    let grid_h = cell_s * rows as f32 + gap * (rows as f32 - 1.0);
    let start_x = inner.x + (inner.w - grid_w) / 2.0;
    let start_y = inner.y + (inner.h - grid_h) / 2.0;
    let free_col = if p.dark {
        p.text.alpha(0.09)
    } else {
        p.text.alpha(0.08)
    };
    let radius = (cell_s * 0.22).clamp(1.2, 2.5);
    let hovered_cat = match hover {
        Some(AgentHit::ContextDetail(ContextDetailHit::OpenCategory(c))) => Some(c),
        _ => None,
    };

    for row in 0..rows {
        let mut run_cat: Option<ContextCategory> = None;
        let mut run_start_col = 0usize;
        for col in 0..cols {
            let idx = row * cols + col;
            let Some(&cell_cat) = cell_cats.get(idx) else {
                continue;
            };
            let r = Rect::new(
                start_x + col as f32 * (cell_s + gap),
                start_y + row as f32 * (cell_s + gap),
                cell_s,
                cell_s,
            );
            let col_fill = match cell_cat {
                Some(cat) => {
                    let st = category_style(p, surface, cat);
                    if hovered_cat.is_some_and(|want| want != cat)
                        || ctx.filter.is_some_and(|want| want != cat)
                    {
                        st.accent.alpha(0.18)
                    } else {
                        st.accent
                    }
                }
                None => free_col,
            };
            frame.rect_clipped(r, radius, col_fill, clip);

            if cell_cat != run_cat {
                if let Some(prev_cat) = run_cat {
                    let span_cols = col - run_start_col;
                    let run_r = Rect::new(
                        start_x + run_start_col as f32 * (cell_s + gap),
                        r.y,
                        span_cols as f32 * (cell_s + gap) - gap,
                        cell_s,
                    );
                    app.hits.agent.push(
                        run_r.intersect(clip),
                        AgentHit::ContextDetail(ContextDetailHit::OpenCategory(prev_cat)),
                    );
                }
                run_cat = cell_cat;
                run_start_col = col;
            }
        }
        if let Some(prev_cat) = run_cat {
            let span_cols = cols - run_start_col;
            let run_r = Rect::new(
                start_x + run_start_col as f32 * (cell_s + gap),
                start_y + row as f32 * (cell_s + gap),
                span_cols as f32 * (cell_s + gap) - gap,
                cell_s,
            );
            app.hits.agent.push(
                run_r.intersect(clip),
                AgentHit::ContextDetail(ContextDetailHit::OpenCategory(prev_cat)),
            );
        }
    }

    // 悬停在网格分类色块上时回传即时浮层详卡（锚定于图表底部中央偏左）
    let cat = hovered_cat?;
    let tokens = ctx.snapshot.category_tokens(cat);
    if tokens == 0 {
        return None;
    }
    let share_pct = if ctx.snapshot.window_tokens > 0 {
        (tokens as f64 / ctx.snapshot.window_tokens as f64) * 100.0
    } else {
        0.0
    };
    Some(HoveredChartCallout {
        anchor: Rect::new(inner.x + inner.w * 0.25, inner.y, inner.w * 0.5, inner.h),
        category: cat,
        item_index: None,
        label: cat.label().to_owned(),
        tokens,
        share_pct,
    })
}

/// 在上下文浮层最顶层绘制 0ms 即时响应的图表悬停详情浮卡（完整名称、分类、精确 Token 与窗口占比）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `p`: 当前主题调色板
/// - `callout`: 悬停区块元信息
/// - `surface`: 外层浮卡表面色
/// - `bounds`: 上下文弹窗主体外框（用于防越界钳位与裁剪）
pub(super) fn draw_chart_hover_callout(
    frame: &mut Frame<'_>,
    p: &Palette,
    callout: &HoveredChartCallout,
    surface: Color,
    bounds: Rect,
) {
    let st = category_style(p, surface, callout.category);
    let title_font = Font::ui(11.5).bold();
    let sub_font = Font::ui(10.5);
    let tm = frame.metrics(title_font);
    let sm = frame.metrics(sub_font);

    let tok_str = format!("{} tokens", format_ctx_tokens(callout.tokens));
    let sub_left = format!(
        "{} · 占总窗口 {:.2}%",
        callout.category.label(),
        callout.share_pct
    );
    let sub_right = "点击查看详情";

    let max_pop_w = (bounds.w - 28.0).clamp(180.0, 340.0);
    let tok_w = frame.measure(title_font, &tok_str);
    let title_max = (max_pop_w - tok_w - 36.0).max(60.0);
    let shown_title = truncate_end(frame, &callout.label, 11.5, title_max);
    let title_w = frame.measure(title_font, &shown_title);
    let row1_w = 10.0 + 6.0 + title_w + 14.0 + tok_w;
    let row2_w = frame.measure(sub_font, &sub_left) + 14.0 + frame.measure(sub_font, sub_right);
    let pop_w = (row1_w.max(row2_w) + 20.0).clamp(196.0, max_pop_w);
    let pop_h = 44.0_f32;

    // 优先紧贴目标区块下方展开，底部空间不足时自动翻至区块上方并钳位在弹窗水平边界内
    let ideal_x = callout.anchor.x + (callout.anchor.w - pop_w) * 0.5;
    let pop_x = ideal_x
        .clamp(bounds.x + 12.0, (bounds.right() - pop_w - 12.0).max(bounds.x + 12.0))
        .round();
    let below_y = callout.anchor.bottom() + 6.0;
    let pop_y = if below_y + pop_h <= bounds.bottom() - 10.0 {
        below_y.round()
    } else {
        (callout.anchor.y - pop_h - 6.0).max(bounds.y + 8.0).round()
    };

    let pop_r = Rect::new(pop_x, pop_y, pop_w, pop_h);
    let pop_bg = ui::elevated_surface(p);
    let shadow = p.shadow.alpha(if p.dark { 0.48 } else { 0.24 });
    ui::draw_elevated_card(frame, pop_r, 7.0, st.tile_border_hot, pop_bg, shadow, bounds);

    // 1. 首行：7×7 分类圆角色标 + 完整标题 + 右对齐精确 Token 数
    let r1_y = pop_r.y + 7.0;
    let r1_base = r1_y + tm.ascent;
    let dot_y = r1_y + (tm.ascent + tm.descent - 7.0) * 0.5;
    frame.rect_clipped(Rect::new(pop_r.x + 10.0, dot_y, 7.0, 7.0), 2.0, st.accent, pop_r);
    frame.text(title_font, (pop_r.x + 22.0, r1_base), &shown_title, p.text, pop_r);
    frame.text(
        title_font,
        (pop_r.right() - 10.0 - tok_w, r1_base),
        &tok_str,
        st.tile_title,
        pop_r,
    );

    // 2. 次行：分类名与窗口占比 + 右侧操作提示
    let r2_base = r1_base + tm.descent + 5.0 + sm.ascent;
    frame.text(sub_font, (pop_r.x + 10.0, r2_base), &sub_left, p.text_dim, pop_r);
    let sr_w = frame.measure(sub_font, sub_right);
    frame.text(
        sub_font,
        (pop_r.right() - 10.0 - sr_w, r2_base),
        sub_right,
        p.text_dim.alpha(0.85),
        pop_r,
    );
}

/// 绘制图表下方的一行分类图例（支持点击筛选）以及右对齐 `[Treemap | Grid]` 视图切换胶囊。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `ctx`: 上下文窗口浮层状态
/// - `row`: 图例整行区域
/// - `surface`: 外层浮卡底色
/// - `clip`: 裁剪区域
pub(super) fn draw_legend_and_view_toggle(
    app: &mut App,
    frame: &mut Frame<'_>,
    ctx: &ContextWindowModalState,
    row: Rect,
    surface: Color,
    linked_cat: Option<ContextCategory>,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 1. 右侧 `[Treemap | Grid]` 双模式切换胶囊
    let seg_w = 50.0;
    let seg_h = 24.0;
    let seg_r = Rect::new(
        row.right() - seg_w,
        row.y + (row.h - seg_h) / 2.0,
        seg_w,
        seg_h,
    );
    ui::draw_bordered_card(frame, seg_r, 6.0, ui::soft_divider(p), ui::soft_surface(p), clip);

    let btn_w = (seg_w - 6.0) / 2.0;
    let btn_h = seg_h - 4.0;
    let r_tree = Rect::new(seg_r.x + 2.0, seg_r.y + 2.0, btn_w, btn_h);
    let r_grid = Rect::new(r_tree.right() + 2.0, seg_r.y + 2.0, btn_w, btn_h);

    let is_grid = ctx.view_mode == ContextViewMode::Grid;
    for (r, active, hit, draw_grid) in [
        (r_tree, !is_grid, AgentHit::ContextViewMode(false), false),
        (r_grid, is_grid, AgentHit::ContextViewMode(true), true),
    ] {
        let hov = hover == Some(hit);
        if active {
            ui::draw_bordered_card(frame, r, 4.5, ui::soft_divider(p), surface, clip);
        } else if hov {
            frame.rect_clipped(r, 4.5, p.hover, clip);
        }
        let icon_col = if active { p.text } else { p.text_dim };
        let center = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        if draw_grid {
            agent_icons::waffle_grid(frame, center, icon_col, clip);
        } else {
            agent_icons::treemap_view(frame, center, icon_col, clip);
        }
        app.hits.agent.push(r.intersect(clip), hit);
    }

    // 2. 左侧非零分类图例 + 剩余空间（对齐 Magpie 省略零 Token 分类，紧凑间距确保七分类与剩余空间同行可见）
    let font = Font::ui(10.5);
    let m = frame.metrics(font);
    let baseline = row.y + (row.h - m.ascent - m.descent) / 2.0 + m.ascent;
    let cy = row.y + row.h / 2.0;
    let max_x = seg_r.x - 8.0;
    let mut cx = row.x;

    for cat in ContextCategory::ALL {
        let tok = ctx.snapshot.category_tokens(cat);
        if tok == 0 {
            continue;
        }
        let tok_s = format_ctx_tokens(tok);
        let lbl = cat.label();
        let lbl_w = frame.measure(font, lbl);
        let tok_w = frame.measure(font, &tok_s);
        let item_w = 6.5 + 4.0 + lbl_w + 3.0 + tok_w;
        if cx + item_w > max_x {
            break;
        }
        let hit = AgentHit::ContextDetail(ContextDetailHit::OpenCategory(cat));
        let active = ctx.filter == Some(cat);
        let hov = hover == Some(hit);
        let linked = linked_cat == Some(cat);
        let st = category_style(p, surface, cat);
        let hit_r = Rect::new(cx - 2.5, row.y + 3.0, item_w + 5.0, row.h - 6.0);
        if linked {
            frame.rect_clipped(
                hit_r,
                4.0,
                ui::tinted_surface(surface, st.accent, if p.dark { 0.20 } else { 0.12 }),
                clip,
            );
        } else if active || hov {
            frame.rect_clipped(hit_r, 4.0, p.hover, clip);
        }

        frame.rect_clipped(Rect::new(cx, cy - 3.25, 6.5, 6.5), 1.6, st.accent, clip);
        let l_col = if active || linked { p.text } else { p.text_muted };
        frame.text(font, (cx + 10.5, baseline), lbl, l_col, clip);
        frame.text(font, (cx + 10.5 + lbl_w + 3.0, baseline), &tok_s, p.text_dim, clip);
        app.hits.agent.push(hit_r.intersect(clip), hit);
        cx += item_w + 9.0;
    }

    // 末尾追加「剩余空间」图例
    let free_s = format_ctx_tokens(ctx.snapshot.free_tokens());
    let free_lbl = "剩余空间";
    let free_lbl_w = frame.measure(font, free_lbl);
    let free_tok_w = frame.measure(font, &free_s);
    let free_item_w = 6.5 + 4.0 + free_lbl_w + 3.0 + free_tok_w;
    if cx + free_item_w <= max_x {
        let sw = Rect::new(cx, cy - 3.25, 6.5, 6.5);
        ui::draw_bordered_card(frame, sw, 1.6, ui::hairline(p), ui::soft_surface(p), clip);
        frame.text(font, (cx + 10.5, baseline), free_lbl, p.text_muted, clip);
        frame.text(
            font,
            (cx + 10.5 + free_lbl_w + 3.0, baseline),
            &free_s,
            p.text_dim,
            clip,
        );
    }
}
