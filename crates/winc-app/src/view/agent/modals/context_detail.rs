//! 【Winc Agent】【上下文窗口详情内容阅读视图】参考 Magpie `ctxtext.js`：
//! - 顶栏提供 `[← 返回]`、分类色标、标题面包屑、Token 统计、`[复制全部]` 与关闭按钮；
//! - 次级信息栏展示内容来源说明，并在适用时提供 `[查看全部{分类} · N]` 与 `[全部展开 / 收起]`；
//! - 主体可滚动视口编排单项直显、多片段手风琴与分类聚合列表，卡片细节由同级 `context_detail_cards` 承接。

use cpui_render::{Color, Font, Frame, Rect};

use super::context_charts::category_style;
use super::context_detail_cards::{
    ACCORDION_HEAD_H, CODE_LINE_H, LaidPiece, StickyAccordionHead, draw_category_item_card,
    draw_piece_accordion_card, draw_piece_block, draw_sticky_accordion_bar, layout_piece,
};
use super::draw_modal_scrollbar;
use crate::app::agent::context_detail::{
    ContextDetailHit, ContextDetailScope, ContextDetailState, category_item_indices,
};
use crate::app::agent::context_window::{
    ContextCategory, ContextWindowModalState, format_ctx_tokens,
};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::{Palette, SCROLLBAR_THUMB};
use crate::view::agent::ui;
use crate::view::{center, draw_button, truncate_end};

/// 绘制上下文窗口钻取详情视图。
///
/// 参数:
/// - `app`: 应用状态（用于记录命中区与滚动条）
/// - `frame`: 当前渲染帧
/// - `p`: 当前主题调色板
/// - `ctx`: 上下文窗口浮层状态（须满足 `ctx.detail.is_some()`）
/// - `card`: 锚定浮卡外框矩形
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &mut ContextWindowModalState,
    card: Rect,
) {
    let Some(mut detail) = ctx.detail.take() else {
        return;
    };
    let surface = p.popup_bg;
    let inner_x = card.x + 20.0;
    let inner_w = (card.w - 40.0).max(200.0);
    let cat = detail.category(&ctx.snapshot);

    // 1. 顶部栏：`[← 返回]` + 分类色标 + 标题 + Token 统计 + `[复制全部]` + 关闭键
    let header_r = Rect::new(inner_x, card.y + 10.0, inner_w, 28.0);
    draw_detail_header(app, frame, p, ctx, &detail, cat, header_r, surface, card);

    let div_y = header_r.bottom() + 8.0;
    frame.rect_clipped(
        Rect::new(inner_x, div_y, inner_w, 1.0),
        0.0,
        ui::soft_divider(p),
        card,
    );

    // 2. 次级信息与快捷操作条（来源说明 + `[查看全部{分类}]` + `[全部展开 / 收起]`）
    let sub_r = Rect::new(inner_x, div_y + 6.0, inner_w, 24.0);
    draw_sub_toolbar(app, frame, p, ctx, &detail, cat, sub_r, card);

    // 3. 主体可滚动内容阅读视口
    let vp_top = sub_r.bottom() + 8.0;
    let viewport = Rect::new(
        inner_x,
        vp_top,
        inner_w,
        (card.bottom() - vp_top - 12.0).max(60.0),
    );
    draw_detail_viewport(app, frame, p, ctx, &mut detail, cat, viewport, surface, card);

    ctx.detail = Some(detail);
}

/// 绘制详情页顶部导航栏（返回按钮、分类色点、面包屑标题、Token 总量、复制全文与关闭）。
#[allow(clippy::too_many_arguments)]
fn draw_detail_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    detail: &ContextDetailState,
    cat: ContextCategory,
    rect: Rect,
    surface: Color,
    clip: Rect,
) {
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let cy = rect.y + rect.h / 2.0;

    // 1. 左侧 `[← 返回]` 按钮
    let back_w = 60.0;
    let back_r = Rect::new(rect.x, cy - 12.0, back_w, 24.0);
    let back_hit = AgentHit::ContextDetail(ContextDetailHit::Back);
    let back_hov = hover == Some(back_hit);
    draw_button(frame, p, back_r, clip, back_hov, false);
    icons::chevron(
        frame,
        (back_r.x + 13.0, cy),
        6.0,
        icons::Direction::Left,
        if back_hov { p.text } else { p.text_muted },
        back_r,
    );
    let btn_font = Font::ui(11.5);
    let bm = frame.metrics(btn_font);
    let btn_base = cy + (bm.ascent - bm.descent) / 2.0;
    frame.text(
        btn_font,
        (back_r.x + 22.0, btn_base),
        "返回",
        if back_hov { p.text } else { p.text_muted },
        back_r,
    );
    app.hits.agent.push(back_r.intersect(clip), back_hit);

    // 2. 右侧关闭按钮与 `[复制全部]` 按钮
    let close_r = Rect::new(rect.right() - 24.0, cy - 12.0, 24.0, 24.0);
    draw_button(
        frame,
        p,
        close_r,
        clip,
        hover == Some(AgentHit::ModalClose),
        false,
    );
    icons::close(frame, center(close_r), 7.5, p.text_dim, clip);
    app.hits.agent.push(close_r.intersect(clip), AgentHit::ModalClose);

    let copy_w = 76.0;
    let copy_r = Rect::new(close_r.x - 8.0 - copy_w, cy - 12.0, copy_w, 24.0);
    let copy_hit = AgentHit::ContextDetail(ContextDetailHit::CopyAll);
    let copy_hov = hover == Some(copy_hit);
    draw_button(frame, p, copy_r, clip, copy_hov, false);
    icons::copy(
        frame,
        (copy_r.x + 12.0, cy),
        if copy_hov { p.text } else { p.text_dim },
        copy_r,
    );
    frame.text(
        btn_font,
        (copy_r.x + 22.0, btn_base),
        "复制全部",
        if copy_hov { p.text } else { p.text_muted },
        copy_r,
    );
    app.hits.agent.push(copy_r.intersect(clip), copy_hit);

    // 3. 右侧 Token 总量统计
    let (title_text, total_tokens) = match detail.scope {
        ContextDetailScope::Item(idx) => {
            if let Some(it) = ctx.snapshot.items.get(idx) {
                let title = if it.count > 1 {
                    format!("{} · {} (×{})", cat.label(), it.name, it.count)
                } else {
                    format!("{} · {}", cat.label(), it.name)
                };
                (title, it.tokens)
            } else {
                (cat.label().to_owned(), 0)
            }
        }
        ContextDetailScope::Category(c) => {
            let cnt = category_item_indices(&ctx.snapshot, c).len();
            (format!("{}（共 {cnt} 项）", c.label()), ctx.snapshot.category_tokens(c))
        }
    };

    let tok_s = format!("{} tokens", format_ctx_tokens(total_tokens));
    let tok_font = Font::ui(11.0);
    let tm = frame.metrics(tok_font);
    let tok_w = frame.measure(tok_font, &tok_s);
    let tok_x = copy_r.x - 10.0 - tok_w;
    let tok_base = cy + (tm.ascent - tm.descent) / 2.0;
    frame.text(tok_font, (tok_x, tok_base), &tok_s, p.text_dim, clip);

    // 4. 分类色标 + 面包屑主标题
    let st = category_style(p, surface, cat);
    let dot_x = back_r.right() + 12.0;
    frame.rect_clipped(Rect::new(dot_x, cy - 4.0, 8.0, 8.0), 2.2, st.accent, clip);
    let title_x = dot_x + 14.0;
    let title_max_w = (tok_x - 10.0 - title_x).max(60.0);
    let title_font = Font::ui(13.0).bold();
    let title_m = frame.metrics(title_font);
    let title_base = cy + (title_m.ascent - title_m.descent) / 2.0;
    let title_shown = truncate_end(frame, &title_text, 13.0, title_max_w);
    frame.text(title_font, (title_x, title_base), &title_shown, p.text, clip);
}

/// 绘制来源提示与右侧操作按钮（「查看全部{分类} · N」与「全部展开 / 收起」）。
#[allow(clippy::too_many_arguments)]
fn draw_sub_toolbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    detail: &ContextDetailState,
    cat: ContextCategory,
    rect: Rect,
    clip: Rect,
) {
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let font = Font::ui(11.0);
    let fm = frame.metrics(font);
    let cy = rect.y + rect.h / 2.0;
    let base = cy + (fm.ascent - fm.descent) / 2.0;
    let mut right_edge = rect.right();

    // 1. 多折叠条目时提供「全部展开 / 全部收起」切换键
    let accordion_count = match detail.scope {
        ContextDetailScope::Item(idx) => ctx
            .snapshot
            .items
            .get(idx)
            .map_or(0, |it| if it.pieces.len() > 1 { it.pieces.len() } else { 0 }),
        ContextDetailScope::Category(c) => category_item_indices(&ctx.snapshot, c).len(),
    };
    if accordion_count > 1 {
        let all_open = detail.expanded.len() >= accordion_count;
        let lbl = if all_open { "全部收起" } else { "全部展开" };
        let w = frame.measure(font, lbl) + 16.0;
        let btn_r = Rect::new(right_edge - w, cy - 11.0, w, 22.0);
        let hit = AgentHit::ContextDetail(ContextDetailHit::ToggleExpandAll);
        let hov = hover == Some(hit);
        draw_button(frame, p, btn_r, clip, hov, false);
        frame.text(
            font,
            (btn_r.x + 8.0, base),
            lbl,
            if hov { p.text } else { p.text_muted },
            btn_r,
        );
        app.hits.agent.push(btn_r.intersect(clip), hit);
        right_edge = btn_r.x - 6.0;
    }

    // 2. 单项模式下若同分类存在多项，提供 Magpie 同款「查看全部{分类} · N」按钮
    if matches!(detail.scope, ContextDetailScope::Item(_)) {
        let cat_cnt = category_item_indices(&ctx.snapshot, cat).len();
        if cat_cnt > 1 {
            let lbl = format!("查看全部{} · {cat_cnt}", cat.label());
            let w = frame.measure(font, &lbl) + 16.0;
            let btn_r = Rect::new(right_edge - w, cy - 11.0, w, 22.0);
            let hit = AgentHit::ContextDetail(ContextDetailHit::ShowCategoryAll);
            let hov = hover == Some(hit);
            draw_button(frame, p, btn_r, clip, hov, false);
            frame.text(
                font,
                (btn_r.x + 8.0, base),
                &lbl,
                if hov { p.text } else { p.text_muted },
                btn_r,
            );
            app.hits.agent.push(btn_r.intersect(clip), hit);
            right_edge = btn_r.x - 8.0;
        }
    }

    // 3. 左侧内容来源说明文案
    let note = match cat {
        ContextCategory::SystemPrompt
        | ContextCategory::Tools
        | ContextCategory::Skills
        | ContextCategory::Memory => ctx.snapshot.prompt_provenance.as_str(),
        ContextCategory::Files | ContextCategory::ToolResults | ContextCategory::Conversation => {
            "来自当前会话对话流与附件快照（点击片段右上角可单独复制完整内容）"
        }
    };
    let avail = (right_edge - rect.x - 8.0).max(40.0);
    let shown = truncate_end(frame, note, 11.0, avail);
    frame.text(font, (rect.x, base), &shown, p.text_dim, clip);
}

/// 详情视口中触发手风琴吸顶标题栏的最小展开卡片高度（逻辑像素）。
const MIN_MODAL_STICKY_CARD_H: f32 = 180.0;

/// 布局并绘制详情页可滚动主体视口（兼容单项直显、多片段手风琴与分类聚合手风琴三种模式）。
#[allow(clippy::too_many_arguments)]
fn draw_detail_viewport(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    detail: &mut ContextDetailState,
    cat: ContextCategory,
    viewport: Rect,
    surface: Color,
    card_clip: Rect,
) {
    detail.sticky_anchor_scroll = None;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let mono = Font::mono(11.5);
    let content_w = (viewport.w - SCROLLBAR_THUMB - 10.0).max(120.0);
    let st = category_style(p, surface, cat);

    match detail.scope {
        ContextDetailScope::Item(item_idx) => {
            let Some(item) = ctx.snapshot.items.get(item_idx) else {
                draw_empty_note(frame, p, viewport, "未找到对应的上下文条目", viewport);
                return;
            };
            if item.pieces.is_empty() {
                draw_empty_note(
                    frame,
                    p,
                    viewport,
                    "该条目暂无可展示的原始正文内容（可能来自仅上报汇总计数的外部会话）",
                    viewport,
                );
                return;
            }

            // 1. 单片段条目直接完整展示；多片段条目使用手风琴折叠卡片（适配多工具组与多消息回合）
            if item.pieces.len() == 1 {
                let mut laid = layout_piece(
                    frame,
                    mono,
                    item_idx,
                    0,
                    &item.pieces[0],
                    detail,
                    viewport.w - 20.0,
                );
                let overflow = laid.body_h + 6.0 > viewport.h;
                let draw_w = if overflow {
                    laid = layout_piece(
                        frame,
                        mono,
                        item_idx,
                        0,
                        &item.pieces[0],
                        detail,
                        content_w - 20.0,
                    );
                    content_w
                } else {
                    viewport.w
                };
                // 顶栏已展示精确总量，单片段头栏不重复展示同值 Token
                laid.tokens = 0;
                let total_h = laid.body_h + 6.0;
                let max_scroll = (total_h - viewport.h).max(0.0);
                detail.scroll = detail.scroll.clamp(0.0, max_scroll);
                let y0 = viewport.y - detail.scroll;
                draw_piece_block(
                    app,
                    frame,
                    p,
                    &laid,
                    Rect::new(viewport.x, y0, draw_w, laid.body_h),
                    st.accent,
                    st.tile_title,
                    surface,
                    hover,
                    viewport,
                );
                if max_scroll > 0.5 {
                    draw_vp_scrollbar(app, frame, viewport, detail.scroll, total_h, card_clip);
                }
            } else {
                let mut cards: Vec<(usize, Option<LaidPiece>, f32)> =
                    Vec::with_capacity(item.pieces.len());
                let mut total_h = 0.0_f32;
                let gap = 6.0_f32;
                for (p_idx, pc) in item.pieces.iter().enumerate() {
                    let is_open = detail.expanded.contains(&p_idx);
                    if is_open {
                        let laid = layout_piece(
                            frame,
                            mono,
                            item_idx,
                            p_idx,
                            pc,
                            detail,
                            content_w - 36.0,
                        );
                        let code_h = laid.lines.len().max(1) as f32 * CODE_LINE_H + 14.0;
                        let more_h = if laid.remaining_chars > 0 { 28.0 } else { 0.0 };
                        let card_h = ACCORDION_HEAD_H + 4.0 + code_h + more_h + 8.0;
                        total_h += card_h + gap;
                        cards.push((p_idx, Some(laid), card_h));
                    } else {
                        total_h += ACCORDION_HEAD_H + gap;
                        cards.push((p_idx, None, ACCORDION_HEAD_H));
                    }
                }

                let max_scroll = (total_h - viewport.h).max(0.0);
                detail.scroll = detail.scroll.clamp(0.0, max_scroll);
                let mut y = viewport.y - detail.scroll;
                let mut content_top = 0.0_f32;
                let mut sticky_candidate: Option<(usize, f32, f32)> = None;

                for (p_idx, laid_opt, card_h) in &cards {
                    let card_r = Rect::new(viewport.x, y, content_w, *card_h);
                    let cur_top = content_top;
                    y += *card_h + gap;
                    content_top += *card_h + gap;
                    if card_r.bottom() < viewport.y || card_r.y > viewport.bottom() {
                        continue;
                    }
                    let pc = &item.pieces[*p_idx];
                    let is_open = laid_opt.is_some();
                    draw_piece_accordion_card(
                        app,
                        frame,
                        p,
                        item_idx,
                        *p_idx,
                        pc,
                        laid_opt.as_ref(),
                        card_r,
                        is_open,
                        st.accent,
                        st.tile_title,
                        surface,
                        hover,
                        viewport,
                    );
                    if is_open
                        && *card_h >= MIN_MODAL_STICKY_CARD_H
                        && card_r.y < viewport.y - 1.0
                        && card_r.bottom() > viewport.y + 14.0
                    {
                        sticky_candidate = Some((*p_idx, cur_top, card_r.bottom()));
                    }
                }
                if let Some((p_idx, anchor_top, card_bottom)) = sticky_candidate {
                    let pc = &item.pieces[p_idx];
                    let title = if pc.name.is_empty() {
                        pc.role.label()
                    } else {
                        pc.name.as_str()
                    };
                    let sticky_y = viewport.y.min(card_bottom - ACCORDION_HEAD_H - 4.0).round();
                    let sticky_r = Rect::new(viewport.x, sticky_y, content_w, ACCORDION_HEAD_H);
                    let head = StickyAccordionHead {
                        entry_idx: p_idx,
                        role: Some(pc.role),
                        title,
                        token_text: (pc.tokens > 0).then(|| format!("~{}", format_ctx_tokens(pc.tokens))),
                        copy_target: Some((item_idx, p_idx)),
                        accent: st.accent,
                        surface,
                    };
                    draw_sticky_accordion_bar(app, frame, p, &head, sticky_r, hover, viewport);
                    detail.sticky_anchor_scroll = Some(anchor_top);
                }
                if max_scroll > 0.5 {
                    draw_vp_scrollbar(app, frame, viewport, detail.scroll, total_h, card_clip);
                }
            }
        }
        ContextDetailScope::Category(c) => {
            let cat_indices = category_item_indices(&ctx.snapshot, c);
            if cat_indices.is_empty() {
                draw_empty_note(frame, p, viewport, "当前分类暂无可查看内容", viewport);
                return;
            }
            let gap = 6.0_f32;
            let mut rows: Vec<(usize, usize, Vec<LaidPiece>, f32)> =
                Vec::with_capacity(cat_indices.len());
            let mut total_h = 0.0_f32;

            for (pos, &item_idx) in cat_indices.iter().enumerate() {
                let item = &ctx.snapshot.items[item_idx];
                let is_open = detail.expanded.contains(&pos);
                if is_open {
                    let mut laid_list = Vec::with_capacity(item.pieces.len());
                    let mut inner_h = 0.0_f32;
                    if item.pieces.is_empty() {
                        inner_h = 26.0;
                    } else {
                        for (p_idx, pc) in item.pieces.iter().enumerate() {
                            let lp = layout_piece(
                                frame,
                                mono,
                                item_idx,
                                p_idx,
                                pc,
                                detail,
                                content_w - 38.0,
                            );
                            inner_h += lp.body_h + 8.0;
                            laid_list.push(lp);
                        }
                    }
                    let card_h = ACCORDION_HEAD_H + 4.0 + inner_h + 6.0;
                    total_h += card_h + gap;
                    rows.push((pos, item_idx, laid_list, card_h));
                } else {
                    total_h += ACCORDION_HEAD_H + gap;
                    rows.push((pos, item_idx, Vec::new(), ACCORDION_HEAD_H));
                }
            }

            let max_scroll = (total_h - viewport.h).max(0.0);
            detail.scroll = detail.scroll.clamp(0.0, max_scroll);
            let mut y = viewport.y - detail.scroll;
            let mut content_top = 0.0_f32;
            let mut sticky_candidate: Option<(usize, usize, f32, f32)> = None;

            for (pos, item_idx, laid_list, card_h) in &rows {
                let card_r = Rect::new(viewport.x, y, content_w, *card_h);
                let cur_top = content_top;
                y += *card_h + gap;
                content_top += *card_h + gap;
                if card_r.bottom() < viewport.y || card_r.y > viewport.bottom() {
                    continue;
                }
                let item = &ctx.snapshot.items[*item_idx];
                let is_open = detail.expanded.contains(pos);
                draw_category_item_card(
                    app,
                    frame,
                    p,
                    *pos,
                    *item_idx,
                    item,
                    laid_list,
                    card_r,
                    is_open,
                    st.accent,
                    st.tile_title,
                    surface,
                    hover,
                    viewport,
                );
                if is_open
                    && *card_h >= MIN_MODAL_STICKY_CARD_H
                    && card_r.y < viewport.y - 1.0
                    && card_r.bottom() > viewport.y + 14.0
                {
                    sticky_candidate = Some((*pos, *item_idx, cur_top, card_r.bottom()));
                }
            }
            if let Some((pos, item_idx, anchor_top, card_bottom)) = sticky_candidate {
                let item = &ctx.snapshot.items[item_idx];
                let sticky_y = viewport.y.min(card_bottom - ACCORDION_HEAD_H - 4.0).round();
                let sticky_r = Rect::new(viewport.x, sticky_y, content_w, ACCORDION_HEAD_H);
                let head = StickyAccordionHead {
                    entry_idx: pos,
                    role: None,
                    title: &item.name,
                    token_text: Some(format_ctx_tokens(item.tokens)),
                    copy_target: None,
                    accent: st.accent,
                    surface,
                };
                draw_sticky_accordion_bar(app, frame, p, &head, sticky_r, hover, viewport);
                detail.sticky_anchor_scroll = Some(anchor_top);
            }
            if max_scroll > 0.5 {
                draw_vp_scrollbar(app, frame, viewport, detail.scroll, total_h, card_clip);
            }
        }
    }
}

/// 绘制空内容提示文案。
fn draw_empty_note(frame: &mut Frame<'_>, p: &Palette, viewport: Rect, msg: &str, clip: Rect) {
    let f = Font::ui(12.0);
    let m = frame.metrics(f);
    frame.text(
        f,
        (viewport.x + 2.0, viewport.y + 18.0 + m.ascent),
        msg,
        p.text_dim,
        clip,
    );
}

/// 在详情视口右侧绘制统一圆角滚动条。
fn draw_vp_scrollbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    viewport: Rect,
    scroll: f32,
    total_h: f32,
    clip: Rect,
) {
    let track = Rect::new(
        viewport.right() - SCROLLBAR_THUMB,
        viewport.y,
        SCROLLBAR_THUMB,
        viewport.h,
    );
    draw_modal_scrollbar(app, frame, track, scroll, total_h, viewport.h, 0.0, clip);
}
