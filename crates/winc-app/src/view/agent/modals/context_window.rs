//! 【Winc Agent】【上下文窗口总览面板】完整复刻上下文窗口可视化页：
//! - 顶栏：左侧「上下文窗口 ▾」，右侧后端徽标 + 模型名 + 绿色「已计数」胶囊 + 关闭按钮；
//! - 双指标 KPI 行：左侧「已用上下文（含健康状态胶囊与余量说明）」，右侧「提示词缓存命中率（含绿条与缓存/新增明细）」；
//! - 中部可视化区：调用 `context_charts` 绘制 Treemap / 网格视图与六分类图例；
//! - 明细区「内容」：分段分类筛选条 + 可滚动占比行（色标 / 名称 / `×N` / 标签胶囊 / 比例条 / Token 数）+「显示全部 N 项」；
//! - 底栏「本会话」：会话元信息路径与面积填充折线增长趋势图。

use cpui_render::{Color, Font, Frame, Rect, Stroke};

use super::context_charts::{
    HoveredChartCallout, category_style, draw_chart_hover_callout, draw_context_visualization,
    draw_legend_and_view_toggle,
};
use super::draw_modal_scrollbar;
use crate::app::agent::context_window::{
    ContextCategory, ContextWindowModalState, format_ctx_tokens,
};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::{Palette, SCROLLBAR_THUMB};
use crate::view::agent::ui;
use crate::view::{center, draw_button, truncate_end};

/// 折叠状态下「内容」明细列表默认展示的顶部行数。
const DEFAULT_VISIBLE_ROWS: usize = 8;
/// 单条明细行高度（逻辑像素）。
const ROW_H: f32 = 23.0;

/// 绘制上下文窗口（`/context`）交互可视化浮层。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 居中浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Context(ctx) = &mut modal {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        if ctx.detail.is_some() {
            super::context_detail::draw(app, frame, p, ctx, card);
            app.agent.modal = Some(modal);
            return;
        }
        let surface = p.popup_bg;
        let inner_x = card.x + 20.0;
        let inner_w = (card.w - 40.0).max(200.0);

        // 1. 顶部标题栏（上下文窗口 ▾ | 后端 › 模型 | ● 已计数 | ×）
        let header_r = Rect::new(inner_x, card.y + 10.0, inner_w, 28.0);
        draw_context_header(app, frame, p, ctx, header_r, surface, card);

        // 2. 双栏 KPI 核心指标区（已用上下文 / 提示词缓存）
        let kpi_r = Rect::new(inner_x, header_r.bottom() + 8.0, inner_w, 80.0);
        draw_kpi_row(frame, p, ctx, kpi_r, surface, card);

        // 3. 中部上下文分布图（Treemap / 400 格单元网格）与下方分类图例 + 视图切换器
        let chart_h = (card.h * 0.245).clamp(96.0, 158.0).round();
        let chart_r = Rect::new(inner_x, kpi_r.bottom() + 8.0, inner_w, chart_h);
        let hover_callout = draw_context_visualization(app, frame, ctx, chart_r, surface, card);

        let legend_r = Rect::new(inner_x, chart_r.bottom() + 8.0, inner_w, 26.0);
        draw_legend_and_view_toggle(
            app,
            frame,
            ctx,
            legend_r,
            surface,
            hover_callout.as_ref().map(|c| c.category),
            card,
        );

        // 4. 中部分隔线
        let div1_y = legend_r.bottom() + 8.0;
        frame.rect_clipped(
            Rect::new(inner_x, div1_y, inner_w, 1.0),
            0.0,
            ui::soft_divider(p),
            card,
        );

        // 5. 底部「本会话」趋势区锚定在卡片底端，中间剩余高度全部分配给「内容」明细表
        let footer_h = 52.0;
        let footer_r = Rect::new(inner_x, card.bottom() - footer_h - 10.0, inner_w, footer_h);
        let content_top = div1_y + 10.0;
        let content_h = (footer_r.y - 6.0 - content_top).max(60.0);
        let content_r = Rect::new(inner_x, content_top, inner_w, content_h);

        draw_breakdown_section(
            app,
            frame,
            p,
            ctx,
            content_r,
            surface,
            hover_callout.as_ref(),
            card,
        );
        draw_session_footer(frame, p, ctx, footer_r, surface, card);

        // 6. 顶层即时悬停详情浮卡（在明细列表与图例之上绘制，确保零遮挡）
        if let Some(callout) = hover_callout.as_ref() {
            draw_chart_hover_callout(frame, p, callout, surface, card);
        }
    }
    app.agent.modal = Some(modal);
}

/// 绘制顶部标题栏：左「上下文窗口 ▾」，右后端圆标 + `backend › model` + `[● 已计数]` + 关闭键。
fn draw_context_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    rect: Rect,
    surface: Color,
    clip: Rect,
) {
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (mx, my) = app.mouse_position();
    let snap = &ctx.snapshot;
    let cy = rect.y + rect.h / 2.0;

    // 1. 左侧标题「上下文窗口」+ 下拉折叠小箭头（点击收起浮层，按坐标隔离与右侧关闭键悬停态）
    let title_font = Font::ui(13.5).bold();
    let tm = frame.metrics(title_font);
    let title_base = cy + (tm.ascent - tm.descent) / 2.0;
    let title = "上下文窗口";
    let title_w = frame.measure(title_font, title);
    let collapse_r = Rect::new(rect.x - 4.0, rect.y + 2.0, title_w + 24.0, rect.h - 4.0);
    let title_hov = hover == Some(AgentHit::ModalClose) && collapse_r.contains(mx, my);
    draw_button(frame, p, collapse_r, clip, title_hov, false);
    frame.text(title_font, (rect.x, title_base), title, p.text, clip);
    icons::chevron(
        frame,
        (rect.x + title_w + 10.0, cy + 0.5),
        6.5,
        icons::Direction::Down,
        if title_hov { p.text } else { p.text_dim },
        clip,
    );
    app.hits.agent.push(collapse_r.intersect(clip), AgentHit::ModalClose);

    // 2. 右侧关闭按钮
    let close_r = Rect::new(rect.right() - 24.0, cy - 12.0, 24.0, 24.0);
    let close_hov = hover == Some(AgentHit::ModalClose) && close_r.contains(mx, my);
    draw_button(frame, p, close_r, clip, close_hov, false);
    icons::close(
        frame,
        center(close_r),
        7.5,
        if close_hov { p.text } else { p.text_dim },
        clip,
    );
    app.hits.agent.push(close_r.intersect(clip), AgentHit::ModalClose);

    // 3. 绿色「● 已计数」或中性「● 估算」状态胶囊
    let status_font = Font::ui(11.0);
    let sm = frame.metrics(status_font);
    let status_base = cy + (sm.ascent - sm.descent) / 2.0;
    let status_lbl = if snap.counted { "已计数" } else { "估算" };
    let status_dot_col = if snap.counted {
        if p.dark { Color::hex(0x4ADE80) } else { Color::hex(0x16A34A) }
    } else {
        p.text_dim
    };
    let status_bg = if snap.counted {
        ui::tinted_surface(surface, status_dot_col, if p.dark { 0.16 } else { 0.11 })
    } else {
        ui::soft_surface(p)
    };
    let status_border = if snap.counted {
        ui::tinted_surface(surface, status_dot_col, if p.dark { 0.34 } else { 0.28 })
    } else {
        ui::soft_divider(p)
    };
    let pill_w = frame.measure(status_font, status_lbl) + 24.0;
    let pill_r = Rect::new(close_r.x - 8.0 - pill_w, cy - 11.0, pill_w, 22.0);
    ui::draw_bordered_card(frame, pill_r, 11.0, status_border, status_bg, clip);
    frame.rect_clipped(
        Rect::new(pill_r.x + 8.0, cy - 2.5, 5.0, 5.0),
        2.5,
        status_dot_col,
        clip,
    );
    frame.text(
        status_font,
        (pill_r.x + 17.0, status_base),
        status_lbl,
        if snap.counted { status_dot_col } else { p.text_muted },
        clip,
    );

    // 4. 胶囊左侧的后端圆标 + `backend › model`
    let meta_font = Font::ui(11.5);
    let mm = frame.metrics(meta_font);
    let meta_base = cy + (mm.ascent - mm.descent) / 2.0;
    let avail_meta = (pill_r.x - 14.0 - (collapse_r.right() + 12.0)).max(0.0);
    if avail_meta > 60.0 {
        let model_shown = truncate_end(frame, &snap.model_label, 11.5, avail_meta * 0.65);
        let model_w = frame.measure(meta_font, &model_shown);
        let sep_w = frame.measure(meta_font, " › ");
        let back_w = frame.measure(meta_font, &snap.backend_label);
        let total_w = 10.0 + 5.0 + back_w + sep_w + model_w;
        if total_w <= avail_meta {
            let start_x = pill_r.x - 12.0 - total_w;
            let (_, dot_col) = ui::backend_badge_colors(p, surface, &snap.backend_id);
            let emblem_col = if snap.backend_id == "codex" {
                Color::hex(0x6366F1)
            } else {
                dot_col
            };
            frame.rect_clipped(Rect::new(start_x, cy - 5.0, 10.0, 10.0), 5.0, emblem_col, clip);
            frame.rect_clipped(
                Rect::new(start_x + 3.0, cy - 2.0, 4.0, 4.0),
                2.0,
                surface,
                clip,
            );
            frame.text(
                meta_font,
                (start_x + 15.0, meta_base),
                &snap.backend_label,
                p.text,
                clip,
            );
            frame.text(
                meta_font,
                (start_x + 15.0 + back_w, meta_base),
                " › ",
                p.text_dim,
                clip,
            );
            frame.text(
                meta_font,
                (start_x + 15.0 + back_w + sep_w, meta_base),
                &model_shown,
                p.text_dim,
                clip,
            );
        }
    }
}

/// 绘制顶部双列 KPI 摘要卡片（左：已用上下文 + 健康胶囊；右：提示词缓存命中 + 绿进度条）。
fn draw_kpi_row(
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    rect: Rect,
    surface: Color,
    clip: Rect,
) {
    let snap = &ctx.snapshot;
    let gap = 28.0_f32;
    let left_w = ((rect.w - gap) * 0.58).round();
    let right_x = rect.x + left_w + gap;
    let right_w = (rect.right() - right_x).max(100.0);

    let label_font = Font::ui(11.5);
    let big_font = Font::ui(24.0).bold();
    let unit_font = Font::ui(12.5);
    let sub_font = Font::ui(11.0);
    let lm = frame.metrics(label_font);
    let bm = frame.metrics(big_font);
    let sm = frame.metrics(sub_font);

    // 1. 左栏：已用上下文 + 健康状态胶囊（对齐 Magpie `<75% / <90%` 阈值与余量步长估算）
    let l_base1 = rect.y + 3.0 + lm.ascent;
    frame.text(label_font, (rect.x, l_base1), "已用上下文", p.text_muted, clip);
    let lbl_w = frame.measure(label_font, "已用上下文");
    let (health_lbl, level) = snap.health_status();
    let health_col = match level {
        2 => p.error,
        1 => p.warning,
        _ => if p.dark { Color::hex(0x4ADE80) } else { Color::hex(0x16A34A) },
    };
    let pill_font = Font::ui(10.5);
    let pm = frame.metrics(pill_font);
    let hp_w = frame.measure(pill_font, health_lbl) + 12.0;
    let hp_r = Rect::new(rect.x + lbl_w + 7.0, rect.y + 1.0, hp_w, 17.0);
    frame.rect_clipped(
        hp_r,
        8.5,
        ui::tinted_surface(surface, health_col, if p.dark { 0.18 } else { 0.12 }),
        clip,
    );
    frame.text(
        pill_font,
        (hp_r.x + 6.0, hp_r.y + (hp_r.h - pm.ascent - pm.descent) / 2.0 + pm.ascent),
        health_lbl,
        health_col,
        clip,
    );

    let used_str = format_ctx_tokens(snap.used_tokens);
    let win_str = format!(" / {} token", format_ctx_tokens(snap.window_tokens));
    let l_base2 = rect.y + 22.0 + bm.ascent;
    frame.text(big_font, (rect.x, l_base2), &used_str, p.text, clip);
    let used_w = frame.measure(big_font, &used_str);
    frame.text(unit_font, (rect.x + used_w + 2.0, l_base2), &win_str, p.text_dim, clip);

    let left_sub = snap.used_subtitle();
    let l_base3 = rect.y + 53.0 + sm.ascent;
    frame.text(sub_font, (rect.x, l_base3), &left_sub, p.text_dim, clip);

    // 2. 右栏：提示词缓存命中率（无模型缓存统计时按 Magpie 规范显示 `—` 并隐藏进度条占位）
    frame.text(label_font, (right_x, l_base1), "提示词缓存", p.text_muted, clip);
    let bar_r = Rect::new(right_x, rect.y + 53.0, right_w, 4.5);
    let r_base3 = bar_r.bottom() + 6.0 + sm.ascent;

    if snap.cache_known {
        let hit_pct = snap.cache_hit_percent();
        let pct_str = if hit_pct > 0.0 {
            format!("{hit_pct:.2}%")
        } else {
            "0%".to_owned()
        };
        frame.text(big_font, (right_x, l_base2), &pct_str, p.text, clip);
        let pct_w = frame.measure(big_font, &pct_str);
        frame.text(unit_font, (right_x + pct_w + 5.0, l_base2), "命中", p.text_dim, clip);

        let green = if p.dark { Color::hex(0x22C55E) } else { Color::hex(0x16A34A) };
        ui::draw_progress_bar(
            frame,
            bar_r,
            (hit_pct / 100.0) as f32,
            ui::soft_surface(p),
            green,
            clip,
        );

        let right_sub = format!(
            "{} 来自缓存 · {} 新增",
            format_ctx_tokens(snap.cached_tokens),
            format_ctx_tokens(snap.fresh_tokens)
        );
        frame.text(sub_font, (right_x, r_base3), &right_sub, p.text_dim, clip);
    } else {
        frame.text(big_font, (right_x, l_base2), "—", p.text_dim, clip);
        frame.text(sub_font, (right_x, r_base3), "等待模型返回缓存统计", p.text_dim, clip);
    }
}

/// 绘制「内容」分类筛选条与可滚动上下文明细列表（支持默认前 8 项折叠、完整展开滚动及图表悬停联动高亮）。
#[allow(clippy::too_many_arguments)]
fn draw_breakdown_section(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &mut ContextWindowModalState,
    rect: Rect,
    surface: Color,
    linked_callout: Option<&HoveredChartCallout>,
    clip: Rect,
) {
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 1. 头部：左侧「内容」，右侧分段筛选胶囊条
    let bar_h = 26.0;
    let bar_r = Rect::new(rect.x, rect.y, rect.w, bar_h);
    let title_font = Font::ui(12.0);
    let tm = frame.metrics(title_font);
    let title_base = bar_r.y + (bar_h - tm.ascent - tm.descent) / 2.0 + tm.ascent;
    frame.text(title_font, (bar_r.x, title_base), "内容", p.text_muted, clip);
    let content_lbl_w = frame.measure(title_font, "内容");

    let filter_font = Font::ui(11.0);
    let fm = frame.metrics(filter_font);
    let pad_each = if bar_r.w < 500.0 { 10.0 } else { 14.0 };
    let mut tabs: Vec<(u8, &'static str, f32)> = Vec::with_capacity(8);
    tabs.push((0, "全部", frame.measure(filter_font, "全部") + pad_each));
    for cat in ContextCategory::ALL {
        if ctx.snapshot.category_tokens(cat) == 0 && ctx.filter != Some(cat) {
            continue;
        }
        let lbl = cat.label();
        tabs.push((cat.filter_slot(), lbl, frame.measure(filter_font, lbl) + pad_each));
    }
    let total_tabs_w: f32 = tabs.iter().map(|t| t.2).sum::<f32>() + 6.0;
    let avail_tabs = (bar_r.w - 44.0).max(80.0);
    let seg_r = if total_tabs_w <= avail_tabs {
        Rect::new(bar_r.right() - total_tabs_w, bar_r.y, total_tabs_w, bar_h)
    } else {
        Rect::new(bar_r.x, bar_r.bottom() + 4.0, total_tabs_w.min(bar_r.w), bar_h)
    };
    let hint_x = bar_r.x + content_lbl_w + 8.0;
    let hint_font = Font::ui(10.5);
    let hint_txt = "点击任意项查看全文";
    if seg_r.y > bar_r.y || seg_r.x - hint_x > frame.measure(hint_font, hint_txt) + 12.0 {
        let hm = frame.metrics(hint_font);
        let h_base = bar_r.y + (bar_h - hm.ascent - hm.descent) / 2.0 + hm.ascent;
        frame.text(hint_font, (hint_x, h_base), hint_txt, p.text_dim, clip);
    }
    ui::draw_bordered_card(frame, seg_r, 7.0, ui::soft_divider(p), ui::soft_surface(p), clip);
    let mut tx = seg_r.x + 3.0;
    let active_slot = ctx.filter.map_or(0, ContextCategory::filter_slot);
    for (slot, lbl, tw) in tabs {
        if tx + tw > seg_r.right() - 2.0 {
            break;
        }
        let tr = Rect::new(tx, seg_r.y + 3.0, tw, bar_h - 6.0);
        let hit = AgentHit::ContextFilter(slot);
        let active = active_slot == slot;
        let hov = hover == Some(hit);
        if active {
            ui::draw_bordered_card(frame, tr, 5.0, ui::soft_divider(p), surface, clip);
        } else if hov {
            frame.rect_clipped(tr, 5.0, p.hover, clip);
        }
        let base = tr.y + (tr.h - fm.ascent - fm.descent) / 2.0 + fm.ascent;
        let lx = tr.x + (tr.w - frame.measure(filter_font, lbl)) / 2.0;
        frame.text(
            filter_font,
            (lx, base),
            lbl,
            if active { p.text } else { p.text_dim },
            clip,
        );
        app.hits.agent.push(tr.intersect(clip), hit);
        tx += tw;
    }

    // 2. 计算当前筛选集合、可见行数与滚动钳位
    let list_top = seg_r.bottom() + 6.0;
    let list_r = Rect::new(rect.x, list_top, rect.w, (rect.bottom() - list_top).max(24.0));
    let filtered = ctx.filtered_indices();
    let max_tokens = ctx
        .snapshot
        .items
        .iter()
        .map(|i| i.tokens)
        .max()
        .unwrap_or(1)
        .max(1);

    let has_toggle = filtered.len() > DEFAULT_VISIBLE_ROWS;
    let visible_count = if ctx.show_all {
        filtered.len()
    } else {
        filtered.len().min(DEFAULT_VISIBLE_ROWS)
    };
    let toggle_h = if has_toggle { 24.0 } else { 0.0 };
    let content_h = visible_count as f32 * ROW_H + toggle_h;
    let max_scroll = (content_h - list_r.h).max(0.0);
    ctx.scroll = ctx.scroll.clamp(0.0, max_scroll);
    let has_sb = max_scroll > 0.5;
    let row_w = if has_sb {
        list_r.w - SCROLLBAR_THUMB - 8.0
    } else {
        list_r.w
    };

    // 3. 绘制明细行（空态时给出温和提示）
    let list_clip = list_r.intersect(clip);
    let name_font = Font::ui(12.0);
    let num_font = Font::ui(11.5);
    let tag_font = Font::ui(10.0);
    let nm = frame.metrics(name_font);
    let num_m = frame.metrics(num_font);
    let tag_m = frame.metrics(tag_font);

    if filtered.is_empty() {
        let base = list_r.y + 18.0 + nm.ascent;
        frame.text(name_font, (list_r.x, base), "当前分类暂无上下文占用记录", p.text_dim, list_clip);
        return;
    }

    let tok_col_w = 48.0_f32;
    let bar_col_w = 68.0_f32;
    let mut y = list_r.y - ctx.scroll;

    for &idx in filtered.iter().take(visible_count) {
        let row_r = Rect::new(list_r.x, y, row_w, ROW_H);
        y += ROW_H;
        if row_r.bottom() < list_clip.y || row_r.y > list_clip.bottom() {
            continue;
        }
        let item = &ctx.snapshot.items[idx];
        let st = category_style(p, surface, item.category);
        let cy = row_r.y + row_r.h / 2.0;
        let row_hit = AgentHit::ContextRow(idx);
        let is_direct_hov = hover == Some(row_hit);
        let is_linked_hov = linked_callout.is_some_and(|c| match c.item_index {
            Some(target_idx) => target_idx == idx,
            None => c.category == item.category,
        });
        let is_hov = is_direct_hov || is_linked_hov;
        if is_direct_hov {
            frame.rect_clipped(
                Rect::new(row_r.x - 4.0, row_r.y + 1.0, row_r.w + 8.0, row_r.h - 2.0),
                5.0,
                p.hover,
                list_clip,
            );
        } else if is_linked_hov {
            frame.rect_clipped(
                Rect::new(row_r.x - 4.0, row_r.y + 1.0, row_r.w + 8.0, row_r.h - 2.0),
                5.0,
                ui::tinted_surface(surface, st.accent, if p.dark { 0.16 } else { 0.10 }),
                list_clip,
            );
        }

        // 左侧 6×6 分类圆角色标
        frame.rect_clipped(Rect::new(row_r.x, cy - 3.0, 6.0, 6.0), 1.6, st.accent, list_clip);

        // 最右侧下钻小箭头 + Token 数值 + 68px 比例胶囊条
        icons::chevron(
            frame,
            (row_r.right() - 5.0, cy),
            4.8,
            icons::Direction::Right,
            if is_hov { p.text_muted } else { p.text_dim.alpha(0.55) },
            list_clip,
        );
        let right_anchor = row_r.right() - 14.0;
        let tok_s = format_ctx_tokens(item.tokens);
        let tok_w = frame.measure(num_font, &tok_s);
        let tok_x = right_anchor - tok_w;
        let num_base = cy + (num_m.ascent - num_m.descent) / 2.0;
        frame.text(
            num_font,
            (tok_x, num_base),
            &tok_s,
            if is_hov { p.text } else { p.text_muted },
            list_clip,
        );

        let bar_x = right_anchor - tok_col_w - bar_col_w;
        let bar_r = Rect::new(bar_x, cy - 2.0, bar_col_w, 4.0);
        let frac = (item.tokens as f32 / max_tokens as f32).clamp(0.04, 1.0);
        ui::draw_progress_bar(frame, bar_r, frac, ui::soft_surface(p), st.accent, list_clip);

        // 比例条左侧：可选标签胶囊（MCP / skills / namespace）与聚合次数 `×N`
        let mut meta_right = bar_x - 10.0;
        if let Some(tag) = item.tag.as_deref()
            && !tag.is_empty()
        {
            let tw = frame.measure(tag_font, tag) + 10.0;
            let tr = Rect::new(meta_right - tw, cy - 8.5, tw, 17.0);
            ui::draw_bordered_card(
                frame,
                tr,
                4.0,
                ui::soft_divider(p),
                ui::soft_surface(p),
                list_clip,
            );
            let t_base = tr.y + (tr.h - tag_m.ascent - tag_m.descent) / 2.0 + tag_m.ascent;
            frame.text(tag_font, (tr.x + 5.0, t_base), tag, p.text_dim, list_clip);
            meta_right = tr.x - 6.0;
        }
        if item.count > 1 {
            let cnt_s = format!("×{}", item.count);
            let cw = frame.measure(tag_font, &cnt_s);
            let c_base = cy + (tag_m.ascent - tag_m.descent) / 2.0;
            frame.text(tag_font, (meta_right - cw, c_base), &cnt_s, p.text_dim, list_clip);
            meta_right -= cw + 8.0;
        }

        // 左侧条目名称：对齐 Magpie `itemLabel`，文件与记忆路径拆分「文件名(主色) + 父目录(柔灰)」
        let name_x = row_r.x + 14.0;
        let name_max = (meta_right - name_x - 6.0).max(40.0);
        let name_base = cy + (nm.ascent - nm.descent) / 2.0;
        let split_path = matches!(item.category, ContextCategory::Files | ContextCategory::Memory)
            .then(|| item.name.rfind('/'))
            .flatten()
            .filter(|&at| at > 0 && at + 1 < item.name.len());
        if let Some(at) = split_path {
            let dir_part = &item.name[..=at];
            let base_part = &item.name[at + 1..];
            let shown_base = truncate_end(frame, base_part, 12.0, name_max);
            frame.text(name_font, (name_x, name_base), &shown_base, p.text, list_clip);
            let bw = frame.measure(name_font, &shown_base);
            let dir_avail = name_max - bw - 6.0;
            if dir_avail > 24.0 {
                let shown_dir = truncate_end(frame, dir_part, 11.0, dir_avail);
                let dir_font = Font::ui(11.0);
                let dm = frame.metrics(dir_font);
                let dir_base = cy + (dm.ascent - dm.descent) / 2.0;
                frame.text(dir_font, (name_x + bw + 6.0, dir_base), &shown_dir, p.text_dim, list_clip);
            }
        } else {
            let shown_name = truncate_end(frame, &item.name, 12.0, name_max);
            frame.text(name_font, (name_x, name_base), &shown_name, p.text, list_clip);
        }
        app.hits.agent.push(row_r.intersect(list_clip), row_hit);
    }

    // 4. 底部「显示全部 N 项 / 收起部分项」交互链接行
    if has_toggle {
        let toggle_r = Rect::new(list_r.x, y, row_w, toggle_h);
        if toggle_r.bottom() >= list_clip.y && toggle_r.y <= list_clip.bottom() {
            let lbl = if ctx.show_all {
                "收起至前 8 项".to_owned()
            } else {
                format!("显示全部 {} 项", filtered.len())
            };
            let hit = AgentHit::ContextExpandAll;
            let hov = hover == Some(hit);
            let lw = frame.measure(num_font, &lbl);
            let link_r = Rect::new(toggle_r.x, toggle_r.y + 2.0, lw + 12.0, 20.0);
            if hov {
                frame.rect_clipped(link_r, 4.0, p.hover, list_clip);
            }
            let base = link_r.y + (link_r.h - num_m.ascent - num_m.descent) / 2.0 + num_m.ascent;
            frame.text(
                num_font,
                (link_r.x + 2.0, base),
                &lbl,
                if hov { p.text } else { p.text_muted },
                list_clip,
            );
            app.hits.agent.push(link_r.intersect(list_clip), hit);
        }
    }

    // 5. 右侧原生圆角滚动条
    if has_sb {
        let track = Rect::new(
            list_r.right() - SCROLLBAR_THUMB,
            list_r.y,
            SCROLLBAR_THUMB,
            list_r.h,
        );
        draw_modal_scrollbar(app, frame, track, ctx.scroll, content_h, list_r.h, ROW_H, clip);
    }
}

/// 绘制底栏会话路径元信息与「本会话」蓝色面积折线增长趋势图。
fn draw_session_footer(
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    rect: Rect,
    surface: Color,
    clip: Rect,
) {
    let snap = &ctx.snapshot;
    frame.rect_clipped(Rect::new(rect.x, rect.y, rect.w, 1.0), 0.0, ui::soft_divider(p), clip);

    let font = Font::ui(11.0);
    let m = frame.metrics(font);

    // 1. 第一行：`Codex › Greeting › #1796417339271`（左）与 `4 轮`（右）
    let row1_y = rect.y + 8.0;
    let base1 = row1_y + m.ascent;
    let turns_s = format!("{} 轮", snap.turn_count);
    let turns_w = frame.measure(font, &turns_s);
    frame.text(font, (rect.right() - turns_w, base1), &turns_s, p.text_dim, clip);

    let crumb_raw = format!(
        "{} › {} › #{}",
        snap.backend_label, snap.session_title, snap.session_short_id
    );
    let crumb_shown = truncate_end(frame, &crumb_raw, 11.0, (rect.w - turns_w - 16.0).max(60.0));
    frame.text(font, (rect.x, base1), &crumb_shown, p.text_dim, clip);

    // 2. 第二行：左「本会话」，中面积折线趋势图，右「N 个请求」
    let row2_y = rect.y + 30.0;
    let row2_h = (rect.bottom() - row2_y).max(18.0);
    let base2 = row2_y + (row2_h - m.ascent - m.descent) / 2.0 + m.ascent;
    frame.text(font, (rect.x, base2), "本会话", p.text_dim, clip);

    let req_s = format!("{} 个请求", snap.request_count);
    let req_w = frame.measure(font, &req_s);
    frame.text(font, (rect.right() - req_w, base2), &req_s, p.text_dim, clip);

    let spark_x = rect.x + frame.measure(font, "本会话") + 14.0;
    let spark_right = rect.right() - req_w - 16.0;
    let spark_w = spark_right - spark_x;
    if spark_w < 30.0 {
        return;
    }
    let spark_r = Rect::new(spark_x, row2_y + 2.0, spark_w, row2_h - 4.0);
    let line_col = if p.dark { Color::hex(0x60A5FA) } else { Color::hex(0x2563EB) };
    let area_col = line_col.alpha(if p.dark { 0.16 } else { 0.11 });

    // 构建至少 2 个趋势点以平滑渲染基线/曲线
    let mut pts_val = snap.history_points.clone();
    if pts_val.is_empty() {
        pts_val.push(snap.used_tokens);
        pts_val.push(snap.used_tokens);
    } else if pts_val.len() == 1 {
        pts_val.push(pts_val[0]);
    }
    let max_v = pts_val.iter().copied().max().unwrap_or(1).max(1) as f32;
    let n = pts_val.len();
    let pad_top = 3.0_f32;
    let usable_h = (spark_r.h - pad_top - 2.0).max(4.0);

    let mut coords: Vec<(f32, f32)> = Vec::with_capacity(n);
    for (i, &val) in pts_val.iter().enumerate() {
        let fx = if n <= 1 {
            1.0
        } else {
            i as f32 / (n - 1) as f32
        };
        let fy = (val as f32 / max_v).clamp(0.05, 1.0);
        let px = spark_r.x + fx * (spark_r.w - 4.0);
        let py = spark_r.bottom() - 1.0 - fy * usable_h;
        coords.push((px, py));
    }

    // 面积填充多边形
    let mut poly = Vec::with_capacity(coords.len() + 2);
    poly.push((coords[0].0, spark_r.bottom()));
    poly.extend_from_slice(&coords);
    poly.push((coords[coords.len() - 1].0, spark_r.bottom()));
    frame.polygon(&poly, area_col, clip);

    // 折线本体
    let mut strokes = Vec::with_capacity(coords.len());
    for pair in coords.windows(2) {
        strokes.push(Stroke::Line(pair[0].0, pair[0].1, pair[1].0, pair[1].1));
    }
    frame.stroke(&strokes, 1.5, line_col, clip);

    // 末端空心蓝环标记点
    if let Some(&(ex, ey)) = coords.last() {
        frame.rect_clipped(Rect::new(ex - 2.6, ey - 2.6, 5.2, 5.2), 2.6, surface, clip);
        let ring = Stroke::Arc(ex, ey, 2.8, -std::f32::consts::PI, std::f32::consts::PI);
        frame.stroke(&[ring], 1.5, line_col, clip);
    }
}
