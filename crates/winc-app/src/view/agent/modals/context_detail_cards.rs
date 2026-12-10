//! 【Winc Agent】【上下文窗口详情卡片与等宽正文绘制组件】负责片段文本预换行排版、
//! 手风琴折叠卡片（单工具 / 单次调用 / 分类聚合条目）、角色胶囊、等宽代码阅读框与「展开更多」按钮。

use std::sync::Arc;

use cpui_render::{Color, Font, Frame, Rect};

use crate::app::agent::context_detail::{
    ContextDetailHit, ContextDetailPiece, ContextDetailState, ContextPieceRole, slice_chars_prefix,
};
use crate::app::agent::context_window::{ContextBreakdownItem, format_ctx_tokens};
use crate::app::agent::AgentHit;
use crate::app::App;
use crate::icons;
use crate::theme::Palette;
use crate::view::agent::markdown::wrap_font_lines;
use crate::view::agent::ui;
use crate::view::{center, draw_button, truncate_end};

/// 等宽正文行高（逻辑像素）。
pub(super) const CODE_LINE_H: f32 = 17.5;
/// 手风琴卡片标题栏高度（逻辑像素）。
pub(super) const ACCORDION_HEAD_H: f32 = 30.0;
/// 单个内容片段头栏高度（逻辑像素）。
pub(super) const PIECE_HEAD_H: f32 = 22.0;

/// 预排版后的单个内容片段绘制块（单次换行测量，供总高度估算与裁剪内绘制共用）。
pub(super) struct LaidPiece {
    pub(super) item_idx: usize,
    pub(super) piece_idx: usize,
    pub(super) role: ContextPieceRole,
    pub(super) name: String,
    pub(super) meta: String,
    pub(super) tokens: u64,
    pub(super) lines: Arc<Vec<String>>,
    pub(super) remaining_chars: usize,
    /// 该片段内容区总高度（含头栏、等宽正文框与可选「展开更多」按钮）
    pub(super) body_h: f32,
}

/// 预排版单个片段文本并计算绘制所需高度。
///
/// 参数:
/// - `frame`: 当前渲染帧（用于测量等宽换行）
/// - `mono`: 等宽正文字体
/// - `item_idx`: 所属明细项下标
/// - `piece_idx`: 片段下标
/// - `piece`: 原始内容片段
/// - `detail`: 当前详情视图状态（查询渐进揭示上限）
/// - `code_inner_w`: 正文框内部可用宽度
///
/// 返回:
/// - 预排版完成的 `LaidPiece`
pub(super) fn layout_piece(
    frame: &mut Frame<'_>,
    mono: Font,
    item_idx: usize,
    piece_idx: usize,
    piece: &ContextDetailPiece,
    detail: &ContextDetailState,
    code_inner_w: f32,
) -> LaidPiece {
    let limit = detail.reveal_limit(item_idx, piece_idx);
    let (prefix, remaining_chars) = slice_chars_prefix(&piece.text, limit);
    let raw_lines = if prefix.is_empty() {
        Arc::new(vec!["（空内容）".to_owned()])
    } else {
        wrap_font_lines(frame, prefix, mono, code_inner_w.max(80.0))
    };
    let code_box_h = raw_lines.len().max(1) as f32 * CODE_LINE_H + 14.0;
    let more_h = if remaining_chars > 0 { 28.0 } else { 0.0 };
    let body_h = PIECE_HEAD_H + 4.0 + code_box_h + more_h;

    LaidPiece {
        item_idx,
        piece_idx,
        role: piece.role,
        name: piece.name.clone(),
        meta: piece.meta.clone(),
        tokens: piece.tokens,
        lines: raw_lines,
        remaining_chars,
        body_h,
    }
}

/// 在单项多片段模式下绘制单张可折叠片段卡片（例如某个工具定义与 Schema，或单次工具结果）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_piece_accordion_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    item_idx: usize,
    piece_idx: usize,
    piece: &ContextDetailPiece,
    laid: Option<&LaidPiece>,
    card_r: Rect,
    is_open: bool,
    accent: Color,
    heading_col: Color,
    surface: Color,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let toggle_hit = AgentHit::ContextDetail(ContextDetailHit::ToggleEntry(piece_idx));
    let copy_hit = AgentHit::ContextDetail(ContextDetailHit::CopyPiece(item_idx, piece_idx));
    let head_r = Rect::new(card_r.x, card_r.y, card_r.w, ACCORDION_HEAD_H);
    let head_hov = hover == Some(toggle_hit);

    let bg = if is_open {
        ui::tinted_surface(surface, p.text, if p.dark { 0.035 } else { 0.025 })
    } else if head_hov {
        ui::hover_over(surface, p)
    } else {
        surface
    };
    ui::draw_bordered_card(frame, card_r, 7.0, ui::soft_divider(p), bg, clip);

    if is_open && head_hov {
        frame.rect_clipped(head_r.inset(1.0, 1.0), 6.0, p.hover, clip);
    }

    let cy = head_r.y + head_r.h / 2.0;
    icons::chevron(
        frame,
        (head_r.x + 12.0, cy),
        5.5,
        if is_open {
            icons::Direction::Down
        } else {
            icons::Direction::Right
        },
        if head_hov { p.text } else { p.text_dim },
        clip,
    );

    // 1. 角色标签胶囊
    let role_col = role_tint(p, piece.role, accent);
    let mut cx =
        draw_role_pill(frame, p, piece.role.label(), head_r.x + 22.0, cy, role_col, surface, clip)
            + 8.0;

    // 2. 右侧复制按钮与 Token 估算
    let copy_r = Rect::new(head_r.right() - 28.0, cy - 10.0, 22.0, 20.0);
    let copy_hov = hover == Some(copy_hit);
    let mut right_edge = copy_r.x - 8.0;
    if piece.tokens > 0 {
        let tf = Font::ui(10.5);
        let tm = frame.metrics(tf);
        let ts = format!("~{}", format_ctx_tokens(piece.tokens));
        let tw = frame.measure(tf, &ts);
        let tb = cy + (tm.ascent - tm.descent) / 2.0;
        frame.text(tf, (right_edge - tw, tb), &ts, p.text_dim, clip);
        right_edge -= tw + 10.0;
    }

    // 3. 片段名称与附加元信息
    let name_font = Font::mono(11.5);
    let nm = frame.metrics(name_font);
    let n_base = cy + (nm.ascent - nm.descent) / 2.0;
    let display_name = if piece.name.is_empty() {
        piece.role.label()
    } else {
        piece.name.as_str()
    };
    let name_avail = (right_edge - cx).max(40.0);
    let shown_name = truncate_end(frame, display_name, 11.5, name_avail);
    frame.text(name_font, (cx, n_base), &shown_name, p.text, clip);
    cx += frame.measure(name_font, &shown_name) + 8.0;

    if !piece.meta.is_empty() && right_edge - cx > 48.0 {
        let mf = Font::ui(10.5);
        let mm = frame.metrics(mf);
        let mb = cy + (mm.ascent - mm.descent) / 2.0;
        let meta_shown = truncate_end(frame, &piece.meta, 10.5, right_edge - cx);
        frame.text(mf, (cx, mb), &meta_shown, p.text_dim, clip);
    }

    // 4. 先注册整行折叠命中，再注册右侧复制命中（后者优先级更高）
    app.hits.agent.push(head_r.intersect(clip), toggle_hit);
    if copy_hov {
        frame.rect_clipped(copy_r, 4.0, p.hover, clip);
    }
    icons::copy(
        frame,
        center(copy_r),
        if copy_hov { p.text } else { p.text_dim },
        clip,
    );
    app.hits.agent.push(copy_r.intersect(clip), copy_hit);

    // 5. 展开态绘制等宽正文框与可选「展开更多」按钮
    if let Some(lp) = laid {
        let box_x = card_r.x + 10.0;
        let box_w = (card_r.w - 20.0).max(80.0);
        let box_y = head_r.bottom() + 4.0;
        let code_h = lp.lines.len().max(1) as f32 * CODE_LINE_H + 14.0;
        draw_code_surface(
            frame,
            p,
            &lp.lines,
            Rect::new(box_x, box_y, box_w, code_h),
            heading_col,
            clip,
        );
        if lp.remaining_chars > 0 {
            draw_reveal_more_btn(
                app,
                frame,
                p,
                lp.item_idx,
                lp.piece_idx,
                lp.remaining_chars,
                box_x,
                box_y + code_h + 4.0,
                hover,
                clip,
            );
        }
    }
}

/// 在分类汇总模式下绘制单条 `ContextBreakdownItem` 手风琴卡片（展开后列出其全部内容片段）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_category_item_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    pos: usize,
    item_idx: usize,
    item: &ContextBreakdownItem,
    laid_list: &[LaidPiece],
    card_r: Rect,
    is_open: bool,
    accent: Color,
    heading_col: Color,
    surface: Color,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let toggle_hit = AgentHit::ContextDetail(ContextDetailHit::ToggleEntry(pos));
    let head_r = Rect::new(card_r.x, card_r.y, card_r.w, ACCORDION_HEAD_H);
    let head_hov = hover == Some(toggle_hit);

    let bg = if is_open {
        ui::tinted_surface(surface, p.text, if p.dark { 0.035 } else { 0.025 })
    } else if head_hov {
        ui::hover_over(surface, p)
    } else {
        surface
    };
    ui::draw_bordered_card(frame, card_r, 7.0, ui::soft_divider(p), bg, clip);
    if is_open && head_hov {
        frame.rect_clipped(head_r.inset(1.0, 1.0), 6.0, p.hover, clip);
    }

    let cy = head_r.y + head_r.h / 2.0;
    icons::chevron(
        frame,
        (head_r.x + 12.0, cy),
        5.5,
        if is_open {
            icons::Direction::Down
        } else {
            icons::Direction::Right
        },
        if head_hov { p.text } else { p.text_dim },
        clip,
    );
    frame.rect_clipped(Rect::new(head_r.x + 22.0, cy - 3.0, 6.0, 6.0), 1.6, accent, clip);

    let mut right_edge = head_r.right() - 10.0;
    let small_font = Font::ui(10.5);
    let sm = frame.metrics(small_font);
    let s_base = cy + (sm.ascent - sm.descent) / 2.0;

    // 1. 多片段聚合项提供右侧「逐项查看」快捷钻取入口
    let drill_rect = if item.pieces.len() > 1 {
        let lbl = "逐项查看 ›";
        let dw = frame.measure(small_font, lbl) + 12.0;
        let dr = Rect::new(right_edge - dw, cy - 10.0, dw, 20.0);
        right_edge = dr.x - 8.0;
        Some((dr, lbl))
    } else {
        None
    };

    let tok_s = format_ctx_tokens(item.tokens);
    let tw = frame.measure(small_font, &tok_s);
    frame.text(small_font, (right_edge - tw, s_base), &tok_s, p.text_muted, clip);
    right_edge -= tw + 10.0;

    if let Some(tag) = item.tag.as_deref()
        && !tag.is_empty()
    {
        let tag_w = frame.measure(small_font, tag) + 10.0;
        let tr = Rect::new(right_edge - tag_w, cy - 8.5, tag_w, 17.0);
        ui::draw_bordered_card(frame, tr, 4.0, ui::soft_divider(p), ui::soft_surface(p), clip);
        frame.text(small_font, (tr.x + 5.0, s_base), tag, p.text_dim, clip);
        right_edge = tr.x - 6.0;
    }
    if item.count > 1 {
        let cnt_s = format!("×{}", item.count);
        let cw = frame.measure(small_font, &cnt_s);
        frame.text(small_font, (right_edge - cw, s_base), &cnt_s, p.text_dim, clip);
        right_edge -= cw + 8.0;
    }

    let title_font = Font::ui(12.0).bold();
    let tm = frame.metrics(title_font);
    let t_base = cy + (tm.ascent - tm.descent) / 2.0;
    let name_x = head_r.x + 34.0;
    let shown = truncate_end(frame, &item.name, 12.0, (right_edge - name_x - 6.0).max(40.0));
    frame.text(title_font, (name_x, t_base), &shown, p.text, clip);

    app.hits.agent.push(head_r.intersect(clip), toggle_hit);
    if let Some((dr, lbl)) = drill_rect {
        let drill_hit = AgentHit::ContextRow(item_idx);
        let dhov = hover == Some(drill_hit);
        if dhov {
            frame.rect_clipped(dr, 4.0, p.hover, clip);
        }
        frame.text(
            small_font,
            (dr.x + 6.0, s_base),
            lbl,
            if dhov { p.text } else { p.accent },
            clip,
        );
        app.hits.agent.push(dr.intersect(clip), drill_hit);
    }

    // 2. 展开后逐个渲染内部内容片段
    if is_open {
        let mut py = head_r.bottom() + 4.0;
        let inner_x = card_r.x + 12.0;
        let inner_w = (card_r.w - 22.0).max(80.0);
        if laid_list.is_empty() {
            let nf = Font::ui(11.0);
            let nm = frame.metrics(nf);
            frame.text(
                nf,
                (inner_x, py + 4.0 + nm.ascent),
                "该条目暂无可展示的原始正文内容",
                p.text_dim,
                clip,
            );
        } else {
            for lp in laid_list {
                let pr = Rect::new(inner_x, py, inner_w, lp.body_h);
                if pr.bottom() >= clip.y && pr.y <= clip.bottom() {
                    draw_piece_block(
                        app,
                        frame,
                        p,
                        lp,
                        pr,
                        accent,
                        heading_col,
                        surface,
                        hover,
                        clip,
                    );
                }
                py += lp.body_h + 8.0;
            }
        }
    }
}

/// 绘制单个独立展开的内容片段（角色头栏 + 单段复制按钮 + 等宽正文框 + 可选「展开更多」）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_piece_block(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    lp: &LaidPiece,
    rect: Rect,
    accent: Color,
    heading_col: Color,
    surface: Color,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let head_r = Rect::new(rect.x, rect.y, rect.w, PIECE_HEAD_H);
    let cy = head_r.y + head_r.h / 2.0;
    let role_col = role_tint(p, lp.role, accent);
    let mut cx =
        draw_role_pill(frame, p, lp.role.label(), head_r.x, cy, role_col, surface, clip) + 8.0;

    // 1. 右侧单段复制按钮与 Token 数
    let copy_hit = AgentHit::ContextDetail(ContextDetailHit::CopyPiece(lp.item_idx, lp.piece_idx));
    let copy_hov = hover == Some(copy_hit);
    let copy_w = 50.0;
    let copy_r = Rect::new(head_r.right() - copy_w, cy - 10.0, copy_w, 20.0);
    if copy_hov {
        frame.rect_clipped(copy_r, 4.0, p.hover, clip);
    }
    icons::copy(
        frame,
        (copy_r.x + 9.0, cy),
        if copy_hov { p.text } else { p.text_dim },
        clip,
    );
    let small_f = Font::ui(10.5);
    let sm = frame.metrics(small_f);
    let s_base = cy + (sm.ascent - sm.descent) / 2.0;
    frame.text(
        small_f,
        (copy_r.x + 19.0, s_base),
        "复制",
        if copy_hov { p.text } else { p.text_muted },
        clip,
    );
    app.hits.agent.push(copy_r.intersect(clip), copy_hit);

    let mut right_edge = copy_r.x - 8.0;
    if lp.tokens > 0 {
        let ts = format!("~{} toks", format_ctx_tokens(lp.tokens));
        let tw = frame.measure(small_f, &ts);
        frame.text(small_f, (right_edge - tw, s_base), &ts, p.text_dim, clip);
        right_edge -= tw + 10.0;
    }

    if !lp.name.is_empty() && right_edge > cx + 24.0 {
        let nf = Font::mono(11.0);
        let nm = frame.metrics(nf);
        let nb = cy + (nm.ascent - nm.descent) / 2.0;
        let shown = truncate_end(frame, &lp.name, 11.0, right_edge - cx);
        frame.text(nf, (cx, nb), &shown, p.text_muted, clip);
        cx += frame.measure(nf, &shown) + 8.0;
    }
    if !lp.meta.is_empty() && right_edge > cx + 40.0 {
        let shown = truncate_end(frame, &lp.meta, 10.5, right_edge - cx);
        frame.text(small_f, (cx, s_base), &shown, p.text_dim, clip);
    }

    // 2. 等宽正文框与可选「展开更多」按钮
    let code_y = head_r.bottom() + 4.0;
    let code_h = lp.lines.len().max(1) as f32 * CODE_LINE_H + 14.0;
    draw_code_surface(
        frame,
        p,
        &lp.lines,
        Rect::new(rect.x, code_y, rect.w, code_h),
        heading_col,
        clip,
    );

    if lp.remaining_chars > 0 {
        draw_reveal_more_btn(
            app,
            frame,
            p,
            lp.item_idx,
            lp.piece_idx,
            lp.remaining_chars,
            rect.x,
            code_y + code_h + 4.0,
            hover,
            clip,
        );
    }
}

/// 绘制柔和等宽代码/提示词正文框（按行视口裁剪并高亮分节头、Markdown 标题与 Diff 行）。
fn draw_code_surface(
    frame: &mut Frame<'_>,
    p: &Palette,
    lines: &[String],
    rect: Rect,
    heading_col: Color,
    clip: Rect,
) {
    let vis = rect.intersect(clip);
    if vis.w <= 1.0 || vis.h <= 1.0 {
        return;
    }
    ui::draw_bordered_card(frame, rect, 6.0, ui::soft_divider(p), ui::soft_surface(p), clip);

    let mono = Font::mono(11.5);
    let m = frame.metrics(mono);
    let text_x = rect.x + 10.0;
    let inner_clip = rect.inset(4.0, 4.0).intersect(clip);
    let mut ly = rect.y + 7.0;

    for line in lines {
        if ly + CODE_LINE_H >= inner_clip.y && ly <= inner_clip.bottom() {
            let trimmed = line.trim_start();
            let col = if trimmed.starts_with("===") || trimmed.starts_with("##") {
                heading_col
            } else if trimmed.starts_with("+++ ") {
                p.git_added
            } else if trimmed.starts_with("--- ") {
                p.error
            } else if trimmed.starts_with('<') && trimmed.ends_with('>') {
                p.syntax_keyword
            } else {
                p.text
            };
            let base = ly + (CODE_LINE_H - m.ascent - m.descent) / 2.0 + m.ascent;
            frame.text(mono, (text_x, base), line, col, inner_clip);
        }
        ly += CODE_LINE_H;
    }
}

/// 绘制大文本渐进加载按钮（参考 Magpie `Show more · N characters left`）。
#[allow(clippy::too_many_arguments)]
fn draw_reveal_more_btn(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    item_idx: usize,
    piece_idx: usize,
    remaining_chars: usize,
    x: f32,
    y: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let lbl = format!("展开更多 · 剩余 {remaining_chars} 字符");
    let font = Font::ui(11.0);
    let fm = frame.metrics(font);
    let w = frame.measure(font, &lbl) + 18.0;
    let r = Rect::new(x, y, w, 22.0);
    if r.bottom() < clip.y || r.y > clip.bottom() {
        return;
    }
    let hit = AgentHit::ContextDetail(ContextDetailHit::RevealMore(item_idx, piece_idx));
    let hov = hover == Some(hit);
    draw_button(frame, p, r, clip, hov, false);
    let base = r.y + (r.h - fm.ascent - fm.descent) / 2.0 + fm.ascent;
    frame.text(
        font,
        (r.x + 9.0, base),
        &lbl,
        if hov { p.text } else { p.accent },
        clip,
    );
    app.hits.agent.push(r.intersect(clip), hit);
}

/// 绘制片段角色小胶囊并返回右边界横坐标。
#[allow(clippy::too_many_arguments)]
fn draw_role_pill(
    frame: &mut Frame<'_>,
    p: &Palette,
    label: &str,
    x: f32,
    cy: f32,
    tint: Color,
    surface: Color,
    clip: Rect,
) -> f32 {
    let font = Font::ui(10.0);
    let fm = frame.metrics(font);
    let w = frame.measure(font, label) + 10.0;
    let r = Rect::new(x, cy - 8.5, w, 17.0);
    let bg = ui::tinted_surface(surface, tint, if p.dark { 0.16 } else { 0.11 });
    let border = ui::tinted_surface(surface, tint, if p.dark { 0.34 } else { 0.24 });
    ui::draw_bordered_card(frame, r, 4.0, border, bg, clip);
    let base = r.y + (r.h - fm.ascent - fm.descent) / 2.0 + fm.ascent;
    frame.text(font, (r.x + 5.0, base), label, tint, clip);
    r.right()
}

/// 详情视口顶部吸顶手风琴标题栏的渲染描述（同时适配多片段模式与分类汇总模式）。
pub(super) struct StickyAccordionHead<'a> {
    /// 对应手风琴条目下标（用于 `ContextDetailHit::CollapseStickyEntry`）
    pub(super) entry_idx: usize,
    /// 可选片段角色胶囊（多片段模式传入，分类汇总模式为 `None`）
    pub(super) role: Option<ContextPieceRole>,
    /// 主标题文案
    pub(super) title: &'a str,
    /// 右侧可选 Token 统计文本
    pub(super) token_text: Option<String>,
    /// 可选单段复制目标 `(item_idx, piece_idx)`
    pub(super) copy_target: Option<(usize, usize)>,
    /// 当前分类强调色
    pub(super) accent: Color,
    /// 弹窗背景表面色
    pub(super) surface: Color,
}

/// 在 `/context` 详情滚动视口顶沿绘制超长展开手风琴卡片的吸顶标题栏（含一键「收起 ⌃」与可选复制键）。
///
/// 参数:
/// - `app`: 应用状态（用于写入命中区）
/// - `frame`: 当前渲染帧
/// - `p`: 当前主题调色板
/// - `head`: 吸顶标题栏内容描述
/// - `rect`: 吸顶条自身外框矩形（临近块底时自动向上推离）
/// - `hover`: 当前悬停的 Agent 命中枚举
/// - `clip`: 详情视口裁剪区域
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_sticky_accordion_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    head: &StickyAccordionHead<'_>,
    rect: Rect,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let vis = rect.intersect(clip);
    if vis.w <= 4.0 || vis.h <= 4.0 {
        return;
    }

    let collapse_hit = AgentHit::ContextDetail(ContextDetailHit::CollapseStickyEntry(head.entry_idx));
    let copy_hit = head
        .copy_target
        .map(|(item_idx, piece_idx)| AgentHit::ContextDetail(ContextDetailHit::CopyPiece(item_idx, piece_idx)));
    let copy_hov = copy_hit.is_some_and(|h| hover == Some(h));
    let bar_hov = hover == Some(collapse_hit);

    // 1. 底部 3 阶柔和渐隐带 + 克制浮起表面与 1px 细描边
    let fade_steps: [(f32, f32); 3] = if p.dark {
        [(0.0, 0.44), (2.0, 0.20), (4.0, 0.06)]
    } else {
        [(0.0, 0.54), (2.0, 0.24), (4.0, 0.08)]
    };
    for (dy, alpha) in fade_steps {
        let strip = Rect::new(rect.x, rect.bottom() + dy, rect.w, 2.0);
        frame.rect_clipped(strip, 0.0, head.surface.alpha(alpha), clip);
    }

    let base_bg = ui::elevated_surface(p);
    let bg = if bar_hov {
        ui::tinted_surface(base_bg, p.accent, if p.dark { 0.09 } else { 0.045 })
    } else {
        base_bg
    };
    let border = if bar_hov {
        ui::tinted_surface(bg, p.accent, if p.dark { 0.40 } else { 0.30 })
    } else {
        ui::hairline(p)
    };
    ui::draw_bordered_card(frame, rect, 7.0, border, bg, clip);

    let cy = rect.y + rect.h / 2.0;
    icons::chevron(
        frame,
        (rect.x + 12.0, cy),
        5.5,
        icons::Direction::Down,
        if bar_hov { p.text } else { p.text_dim },
        vis,
    );

    // 2. 左侧角色胶囊（多片段）或分类强调色点（分类汇总）
    let title_x = if let Some(role) = head.role {
        let role_col = role_tint(p, role, head.accent);
        draw_role_pill(frame, p, role.label(), rect.x + 22.0, cy, role_col, head.surface, vis) + 8.0
    } else {
        frame.rect_clipped(Rect::new(rect.x + 22.0, cy - 3.0, 6.0, 6.0), 1.6, head.accent, vis);
        rect.x + 34.0
    };

    // 3. 右侧可选复制按钮 + 「收起 ⌃」胶囊按钮 + 可选 Token 统计
    let mut right_edge = rect.right() - 8.0;
    let copy_rect = copy_hit.map(|hit| {
        let r = Rect::new(right_edge - 22.0, cy - 10.0, 22.0, 20.0);
        right_edge = r.x - 6.0;
        (r, hit)
    });

    let act_font = Font::ui(10.5);
    let am = frame.metrics(act_font);
    let act_lbl = "收起";
    let act_w = frame.measure(act_font, act_lbl) + 22.0;
    let act_r = Rect::new((right_edge - act_w).round(), (cy - 10.0).round(), act_w, 20.0);
    let (act_bg, act_border, act_ink) = if bar_hov {
        (
            ui::tinted_surface(bg, p.accent, if p.dark { 0.16 } else { 0.10 }),
            ui::tinted_surface(bg, p.accent, if p.dark { 0.36 } else { 0.26 }),
            p.accent,
        )
    } else {
        (ui::soft_surface(p), ui::soft_divider(p), p.text_muted)
    };
    ui::draw_bordered_card(frame, act_r, 5.0, act_border, act_bg, vis);
    let a_base = act_r.y + (act_r.h - am.ascent - am.descent) / 2.0 + am.ascent;
    frame.text(act_font, (act_r.x + 7.0, a_base), act_lbl, act_ink, act_r.intersect(vis));
    icons::chevron(
        frame,
        (act_r.right() - 8.0, cy + 0.5),
        4.2,
        icons::Direction::Up,
        act_ink,
        act_r.intersect(vis),
    );
    right_edge = act_r.x - 8.0;

    if let Some(tok_s) = head.token_text.as_deref()
        && !tok_s.is_empty()
    {
        let tf = Font::ui(10.5);
        let tm = frame.metrics(tf);
        let tw = frame.measure(tf, tok_s);
        if right_edge - tw > title_x + 48.0 {
            let tb = cy + (tm.ascent - tm.descent) / 2.0;
            frame.text(tf, (right_edge - tw, tb), tok_s, p.text_dim, vis);
            right_edge -= tw + 10.0;
        }
    }

    // 4. 中间主标题（截断防溢出）
    let title_font = if head.role.is_some() {
        Font::mono(11.5)
    } else {
        Font::ui(12.0).bold()
    };
    let tm = frame.metrics(title_font);
    let t_base = cy + (tm.ascent - tm.descent) / 2.0;
    let avail = (right_edge - title_x).max(32.0);
    let shown = truncate_end(frame, head.title, title_font.size, avail);
    frame.text(title_font, (title_x, t_base), &shown, p.text, vis);

    // 5. 先登记整条吸顶栏收起热区，再压入复制按钮热区（复制优先不误触收起）
    app.hits.agent.push(vis, collapse_hit);
    if let Some((cr, hit)) = copy_rect {
        if copy_hov {
            frame.rect_clipped(cr, 4.0, p.hover, vis);
        }
        icons::copy(frame, center(cr), if copy_hov { p.text } else { p.text_dim }, vis);
        app.hits.agent.push(cr.intersect(vis), hit);
    }
}

/// 按片段语义角色映射克制的主题强调色。
fn role_tint(p: &Palette, role: ContextPieceRole, cat_accent: Color) -> Color {
    match role {
        ContextPieceRole::User => if p.dark { Color::hex(0x60A5FA) } else { Color::hex(0x2563EB) },
        ContextPieceRole::Assistant => if p.dark { Color::hex(0x4ADE80) } else { Color::hex(0x16A34A) },
        ContextPieceRole::Thinking => if p.dark { Color::hex(0xA78BFA) } else { Color::hex(0x7C3AED) },
        ContextPieceRole::ToolCall => if p.dark { Color::hex(0x22D3EE) } else { Color::hex(0x0891B2) },
        ContextPieceRole::ToolResult => if p.dark { Color::hex(0xFB923C) } else { Color::hex(0xEA580C) },
        ContextPieceRole::Note => p.text_muted,
        _ => cat_accent,
    }
}
