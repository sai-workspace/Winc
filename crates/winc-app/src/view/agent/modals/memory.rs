//! 【Winc Agent】【`/memory` 跨会话记忆管理 GUI 浮层】
//! 提供紧凑克制的左右双栏主从视图（零 Emoji、无左侧尖角描边、全交互控件带悬停反馈）：
//! 1. 顶部统计与控制条：展示项目/全局记忆条数、压缩后自动提炼实时开关、`全部 | 项目 | 全局` 分段器、BM25 搜索栏与「新建」主按钮；
//! 2. 左侧列表栏：展示带 `[项目]` / `[全局]` 徽章的记忆条目，支持滚轮与原生滚动条；
//! 3. 右侧详情/编辑栏：支持只读全文滚动预览、内联删除二次确认条，以及新建/编辑/改名/跨作用域迁移双字段表单。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::kernel::tools::memory_scope::MemoryScope;

use super::memory_detail::{draw_memory_editor_pane, draw_memory_preview_pane};
use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::memory_panel::{
    MemoryFocusField, MemoryModalHit, MemoryModalState, MemoryScopeFilter,
};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::theme::{Palette, SCROLLBAR_THUMB};
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text_small};

/// 左侧列表单行高度（逻辑像素）。
const MEM_ROW_H: f32 = 44.0;

/// 返回项目/全局作用域在当前深浅主题下的柔和强调色。
pub(super) fn scope_accent(p: &Palette, scope: MemoryScope) -> Color {
    match scope {
        MemoryScope::Project => p.accent,
        MemoryScope::Global => {
            if p.dark {
                Color::hex(0x4ADE80)
            } else {
                Color::hex(0x16A34A)
            }
        }
    }
}

/// 绘制 `/memory` 跨会话记忆管理交互浮层。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "跨会话记忆管理 (/memory)");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(220.0),
        (card.bottom() - top_y - 14.0).max(160.0),
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::Memory(st) = &mut modal {
        let modal_focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);

        // 1. 顶部统计与「压缩后自动提炼」实时开关行
        let top_row = Rect::new(body.x, body.y, body.w, 24.0);
        draw_top_stats_and_distill_bar(app, frame, p, st, top_row, hover, body);

        // 2. 第二行：作用域三态分段器 + BM25 搜索框 + 新建按钮
        let tool_row = Rect::new(body.x, top_row.bottom() + 8.0, body.w, 28.0);
        draw_filter_and_search_bar(app, frame, p, st, tool_row, hover, modal_focused, body);

        // 3. 测算主分栏与底部状态栏区域
        let note_h = if st.status_note.is_some() { 20.0 } else { 0.0 };
        let split_top = tool_row.bottom() + 10.0;
        let split_h = (body.bottom() - note_h - if note_h > 0.0 { 4.0 } else { 0.0 } - split_top)
            .max(120.0);
        let left_w = (body.w * 0.34).clamp(180.0, 246.0);
        let gap = 10.0;
        let left_rect = Rect::new(body.x, split_top, left_w, split_h);
        let right_rect = Rect::new(
            left_rect.right() + gap,
            split_top,
            (body.w - left_w - gap).max(180.0),
            split_h,
        );
        st.list_area = left_rect;
        st.detail_area = right_rect;

        // 4. 左侧：双作用域记忆列表与原生滚动条
        draw_memory_list_pane(app, frame, p, st, left_rect, hover, body);

        // 5. 右侧：编辑/新建表单 或 只读预览与增删操作栏
        if st.editor.is_some() {
            draw_memory_editor_pane(app, frame, p, st, right_rect, hover, modal_focused, body);
        } else {
            draw_memory_preview_pane(app, frame, p, st, right_rect, hover, body);
        }

        // 6. 底部状态提示行
        if let Some((note, is_err)) = &st.status_note {
            let nr = Rect::new(body.x, body.bottom() - 18.0, body.w, 18.0);
            let shown = truncate_end(frame, note, app.fonts.ui_small, nr.w);
            let col = if *is_err { p.error } else { p.text_muted };
            ui_text_small(frame, app, nr.x, nr, &shown, col, body);
        }
    }

    app.agent.modal = Some(modal);
}

/// 绘制顶部项目/全局计数胶囊、自动提炼开关与刷新按钮。
fn draw_top_stats_and_distill_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    st: &MemoryModalState,
    row: Rect,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let (proj_cnt, glob_cnt) = st.scope_counts();
    let cy = row.y + row.h / 2.0;
    let mut sx = row.x;

    let proj_lbl = match st.project_label() {
        Some(lbl) => format!("项目({lbl}) {proj_cnt}"),
        None => format!("项目 {proj_cnt}"),
    };
    for (lbl, scope) in [
        (proj_lbl, MemoryScope::Project),
        (format!("全局 {glob_cnt}"), MemoryScope::Global),
    ] {
        let accent = scope_accent(p, scope);
        let bg = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.18 } else { 0.10 });
        let bd = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.38 } else { 0.26 });
        let right = ui::draw_pill_badge(app, frame, sx, cy, &lbl, bg, Some(bd), accent, clip);
        sx = right + 6.0;
    }

    // 右侧：刷新芯片 + 压缩后自动提炼开关芯片
    let font = Font::ui(app.fonts.ui_small);
    let reload_lbl = "刷新";
    let reload_w = (frame.measure(font, reload_lbl) + 14.0).round();
    let reload_r = Rect::new(row.right() - reload_w, row.y + 1.0, reload_w, 22.0);
    let reload_hit = AgentHit::Memory(MemoryModalHit::Reload);
    let reload_hov = hover == Some(reload_hit);
    ui::draw_bordered_card(
        frame,
        reload_r,
        5.0,
        if reload_hov {
            p.accent.alpha(0.75)
        } else {
            ui::soft_divider(p)
        },
        if reload_hov {
            ui::hover_over(ui::elevated_surface(p), p)
        } else {
            ui::elevated_surface(p)
        },
        clip,
    );
    ui_text_small(
        frame,
        app,
        reload_r.x + 7.0,
        reload_r,
        reload_lbl,
        if reload_hov { p.text } else { p.text_muted },
        reload_r,
    );
    app.hits.agent.push(reload_r, reload_hit);

    let distill_on = st.distill_config.auto_distill_on_compaction;
    let distill_lbl = if distill_on {
        "压缩自动提炼：开"
    } else {
        "压缩自动提炼：关"
    };
    let distill_w = (frame.measure(font, distill_lbl) + 16.0).round();
    let distill_r = Rect::new(reload_r.x - distill_w - 6.0, row.y + 1.0, distill_w, 22.0);
    if distill_r.x > sx + 4.0 {
        let distill_hit = AgentHit::Memory(MemoryModalHit::ToggleAutoDistill);
        let distill_hov = hover == Some(distill_hit);
        let accent = if distill_on { p.accent } else { p.text_dim };
        let bg = if distill_on {
            let base = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.22 } else { 0.12 });
            if distill_hov {
                ui::hover_over(base, p)
            } else {
                base
            }
        } else if distill_hov {
            ui::hover_over(ui::elevated_surface(p), p)
        } else {
            ui::elevated_surface(p)
        };
        let bd = if distill_hov {
            p.accent.alpha(0.8)
        } else if distill_on {
            ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.50 } else { 0.36 })
        } else {
            ui::soft_divider(p)
        };
        ui::draw_bordered_card(frame, distill_r, 5.0, bd, bg, clip);
        ui_text_small(
            frame,
            app,
            distill_r.x + 8.0,
            distill_r,
            distill_lbl,
            if distill_on || distill_hov {
                p.text
            } else {
                p.text_muted
            },
            distill_r,
        );
        app.hits.agent.push(distill_r, distill_hit);
    }
}

/// 绘制作用域三态分段器、BM25 搜索栏与「+ 新建」按钮。
#[allow(clippy::too_many_arguments)]
fn draw_filter_and_search_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    st: &mut MemoryModalState,
    row: Rect,
    hover: Option<AgentHit>,
    modal_focused: bool,
    clip: Rect,
) {
    // 1. 左侧：全部 | 项目 | 全局 三态分段器
    let seg_r = Rect::new(row.x, row.y, 152.0, row.h);
    ui::draw_bordered_card(frame, seg_r, 6.0, ui::soft_divider(p), ui::soft_surface(p), clip);
    let seg_w = (seg_r.w - 4.0) / 3.0;
    let font = Font::ui(app.fonts.ui_small);
    let m = frame.metrics(font);
    for (slot, (lbl, flt)) in [
        ("全部", MemoryScopeFilter::All),
        ("项目", MemoryScopeFilter::Project),
        ("全局", MemoryScopeFilter::Global),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::new(
            seg_r.x + 2.0 + slot as f32 * seg_w,
            seg_r.y + 2.0,
            seg_w,
            seg_r.h - 4.0,
        );
        let hit = AgentHit::Memory(MemoryModalHit::ScopeFilter(slot as u8));
        let active = st.scope_filter == flt;
        let hov = hover == Some(hit);
        if active {
            let bg = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.24 } else { 0.14 });
            let bd = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.55 } else { 0.40 });
            ui::draw_bordered_card(frame, r, 4.5, bd, bg, clip);
        } else if hov {
            frame.rect_clipped(r, 4.5, p.hover, clip);
        }
        let lw = frame.measure(font, lbl);
        let tx = (r.x + (r.w - lw) / 2.0).max(r.x + 2.0);
        let ty = r.y + (r.h - m.ascent - m.descent) / 2.0 + m.ascent;
        let col = if active || hov { p.text } else { p.text_dim };
        frame.text(font, (tx, ty), lbl, col, r.intersect(clip));
        app.hits.agent.push(r.intersect(clip), hit);
    }

    // 2. 右侧：+ 新建主按钮
    let new_w = ui::action_button_w(app, frame, "+ 新建", 76.0);
    let new_r = Rect::new(row.right() - new_w, row.y, new_w, row.h);
    let new_hit = AgentHit::Memory(MemoryModalHit::NewMemory);
    draw_action_button(
        app,
        frame,
        new_r,
        "+ 新建",
        ButtonRole::Primary,
        true,
        hover == Some(new_hit),
    );
    app.hits.agent.push(new_r, new_hit);

    // 3. 中间：BM25 搜索框
    let search_x = seg_r.right() + 8.0;
    let search_w = (new_r.x - search_x - 8.0).max(80.0);
    let search_box = Rect::new(search_x, row.y, search_w, row.h);
    let search_focus = modal_focused && st.focused == MemoryFocusField::Search;
    ui::draw_bordered_card(
        frame,
        search_box,
        6.0,
        if search_focus {
            p.accent
        } else {
            ui::hairline(p)
        },
        ui::composer_surface(p),
        clip,
    );
    let caret = draw_bar_field(
        app,
        frame,
        search_box.inset(8.0, 0.0),
        &mut st.filter,
        "搜索记忆名称或正文 (BM25)...",
        search_focus,
    );
    if search_focus {
        app.ime.cursor = caret;
    }
    app.hits
        .agent
        .push(search_box, AgentHit::Memory(MemoryModalHit::SearchField));
}

/// 绘制左侧双作用域记忆列表栏与原生滚动条。
fn draw_memory_list_pane(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    st: &mut MemoryModalState,
    rect: Rect,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    ui::draw_bordered_card(frame, rect, 8.0, ui::soft_divider(p), ui::soft_surface(p), clip);
    let inner = rect.inset(6.0, 6.0);
    let indices = st.filtered_indices();
    if indices.is_empty() {
        let empty_r = Rect::new(inner.x + 6.0, inner.y + 8.0, inner.w - 12.0, 20.0);
        let msg = truncate_end(frame, "暂无匹配记忆，点击右上角「+ 新建」", app.fonts.ui_small, empty_r.w);
        ui_text_small(frame, app, empty_r.x, empty_r, &msg, p.text_dim, inner);
        return;
    }

    let content_h = indices.len() as f32 * MEM_ROW_H;
    let max_scroll = (content_h - inner.h).max(0.0);
    st.list_scroll = st.list_scroll.clamp(0.0, max_scroll);
    let sb_reserve = if max_scroll > 0.5 {
        SCROLLBAR_THUMB + 6.0
    } else {
        0.0
    };
    let row_w = (inner.w - sb_reserve).max(80.0);
    let title_font = Font::ui(app.fonts.ui_small);

    for (vis_idx, &raw_idx) in indices.iter().enumerate() {
        let ry = inner.y + vis_idx as f32 * MEM_ROW_H - st.list_scroll;
        if ry + MEM_ROW_H < inner.y || ry > inner.bottom() {
            continue;
        }
        let item = &st.memories[raw_idx];
        let row_r = Rect::new(inner.x, ry, row_w, MEM_ROW_H - 3.0);
        let row_clip = row_r.intersect(inner);
        let hit = AgentHit::Memory(MemoryModalHit::SelectItem(vis_idx));
        let selected = vis_idx == st.selected && st.editor.is_none();
        let hov = hover == Some(hit);

        if selected {
            let bg = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.22 } else { 0.11 });
            let bd = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.46 } else { 0.32 });
            ui::draw_bordered_card(frame, row_r, 6.0, bd, bg, inner);
        } else if hov {
            frame.rect_clipped(row_r, 6.0, p.hover, inner);
        }

        // 第一行：[项目/全局] 徽章 + 记忆名称
        let line1 = Rect::new(row_r.x + 8.0, row_r.y + 4.0, row_r.w - 16.0, 18.0);
        let accent = scope_accent(p, item.scope);
        let bg = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.20 } else { 0.11 });
        let after_pill = ui::draw_pill_badge(
            app,
            frame,
            line1.x,
            line1.y + line1.h / 2.0,
            item.scope.label_zh(),
            bg,
            None,
            accent,
            row_clip,
        );
        let name_w = (line1.right() - after_pill - 6.0).max(20.0);
        let shown_name = truncate_end(frame, &item.name, app.fonts.ui_small, name_w);
        let m = frame.metrics(title_font);
        let ny = line1.y + (line1.h - m.ascent - m.descent) / 2.0 + m.ascent;
        frame.text(
            title_font,
            (after_pill + 6.0, ny),
            &shown_name,
            if selected || hov { p.text } else { p.text_muted },
            row_clip,
        );

        // 第二行：摘要截断预览
        let line2 = Rect::new(row_r.x + 8.0, row_r.y + 22.0, row_r.w - 16.0, 16.0);
        let shown_sum = truncate_end(frame, &item.summary, app.fonts.ui_small, line2.w);
        ui_text_small(frame, app, line2.x, line2, &shown_sum, p.text_dim, row_clip);

        app.hits.agent.push(row_clip, hit);
    }

    if max_scroll > 0.5 {
        let track = Rect::new(
            rect.right() - SCROLLBAR_THUMB - 4.0,
            inner.y,
            SCROLLBAR_THUMB,
            inner.h,
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            st.list_scroll,
            content_h,
            inner.h,
            MEM_ROW_H,
            rect,
        );
    }
}
