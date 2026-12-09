//! 【Winc Agent】【`/memory` 右侧详情预览与内联编辑栏】
//! 专职负责 `/memory` 弹窗右侧栏的只读全文预览、内联删除二次确认条，以及新建/编辑/跨作用域迁移双字段表单。

use cpui_render::{Font, Frame, Rect};
use winc_agent::kernel::tools::memory_scope::MemoryScope;

use super::draw_modal_scrollbar;
use super::memory::scope_accent;
use crate::app::agent::AgentHit;
use crate::app::agent::memory_panel::{MemoryFocusField, MemoryModalHit, MemoryModalState};
use crate::app::App;
use crate::theme::{Palette, SCROLLBAR_THUMB};
use crate::view::agent::ui;
use crate::view::{
    AREA_LINE, ButtonRole, draw_action_button, draw_area_field, draw_bar_field, truncate_end,
    ui_text_small, wrap_area_field,
};

/// 预览正文单行高度（逻辑像素）。
const PREVIEW_LINE_H: f32 = 18.0;

/// 绘制右侧只读记忆详情预览、操作按钮与内联删除二次确认条。
pub(super) fn draw_memory_preview_pane(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    st: &mut MemoryModalState,
    rect: Rect,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    ui::draw_bordered_card(frame, rect, 8.0, ui::soft_divider(p), ui::soft_surface(p), clip);
    let inner = rect.inset(12.0, 10.0);

    let Some(item) = st.selected_item().cloned() else {
        let msg_r = Rect::new(inner.x, inner.y + 12.0, inner.w, 22.0);
        ui_text_small(
            frame,
            app,
            msg_r.x,
            msg_r,
            "选择左侧记忆查看全文，或点击「+ 新建」沉淀项目/全局记忆",
            p.text_dim,
            inner,
        );
        return;
    };

    // 1. 顶部元信息与右侧操作按钮（编辑 / 复制路径 / 删除）
    let head_r = Rect::new(inner.x, inner.y, inner.w, 26.0);
    let btn_ws = ui::fit_inline_button_widths(
        &[
            ui::action_button_w(app, frame, "编辑", 54.0),
            ui::action_button_w(app, frame, "路径", 54.0),
            ui::action_button_w(app, frame, "删除", 54.0),
        ],
        (inner.w * 0.55).max(140.0),
        6.0,
        false,
    );
    let del_r = Rect::new(head_r.right() - btn_ws[2], head_r.y, btn_ws[2], 24.0);
    let copy_r = Rect::new(del_r.x - btn_ws[1] - 6.0, head_r.y, btn_ws[1], 24.0);
    let edit_r = Rect::new(copy_r.x - btn_ws[0] - 6.0, head_r.y, btn_ws[0], 24.0);

    for (r, lbl, role, act) in [
        (edit_r, "编辑", ButtonRole::Normal, MemoryModalHit::EditSelected),
        (copy_r, "路径", ButtonRole::Normal, MemoryModalHit::CopyPath),
        (del_r, "删除", ButtonRole::Destructive, MemoryModalHit::RequestDelete),
    ] {
        let hit = AgentHit::Memory(act);
        draw_action_button(app, frame, r, lbl, role, true, hover == Some(hit));
        app.hits.agent.push(r, hit);
    }

    let accent = scope_accent(p, item.scope);
    let badge_bg = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.20 } else { 0.11 });
    let after_badge = ui::draw_pill_badge(
        app,
        frame,
        head_r.x,
        head_r.y + 12.0,
        item.scope.label_zh(),
        badge_bg,
        None,
        accent,
        inner,
    );
    let title_w = (edit_r.x - after_badge - 10.0).max(40.0);
    let shown_title = truncate_end(frame, &item.name, app.fonts.ui_small, title_w);
    ui_text_small(
        frame,
        app,
        after_badge + 6.0,
        head_r,
        &shown_title,
        p.text,
        Rect::new(after_badge + 6.0, head_r.y, title_w, head_r.h),
    );

    // 2. 路径与更新时间副行
    let meta_r = Rect::new(inner.x, head_r.bottom() + 2.0, inner.w, 16.0);
    let meta_text = format!("{} · {}", item.updated_at, item.path.display());
    let shown_meta = truncate_end(frame, &meta_text, app.fonts.ui_small, meta_r.w);
    ui_text_small(frame, app, meta_r.x, meta_r, &shown_meta, p.text_dim, inner);

    // 3. 若触发删除确认，绘制内联确认条（禁止原生对话框）
    let mut body_top = meta_r.bottom() + 8.0;
    if let Some((del_scope, del_name)) = st.confirm_delete.clone() {
        let bar = Rect::new(inner.x, body_top, inner.w, 34.0);
        let warn_bg = ui::tinted_surface(p.popup_bg, p.error, if p.dark { 0.22 } else { 0.10 });
        let warn_bd = ui::tinted_surface(p.popup_bg, p.error, if p.dark { 0.55 } else { 0.36 });
        ui::draw_bordered_card(frame, bar, 6.0, warn_bd, warn_bg, inner);
        let ok_w = ui::action_button_w(app, frame, "确认删除", 76.0);
        let no_w = ui::action_button_w(app, frame, "取消", 54.0);
        let ok_r = Rect::new(bar.right() - ok_w - 6.0, bar.y + 5.0, ok_w, 24.0);
        let no_r = Rect::new(ok_r.x - no_w - 6.0, bar.y + 5.0, no_w, 24.0);
        let ok_hit = AgentHit::Memory(MemoryModalHit::ConfirmDelete);
        let no_hit = AgentHit::Memory(MemoryModalHit::CancelDelete);
        draw_action_button(
            app,
            frame,
            ok_r,
            "确认删除",
            ButtonRole::Destructive,
            true,
            hover == Some(ok_hit),
        );
        draw_action_button(
            app,
            frame,
            no_r,
            "取消",
            ButtonRole::Normal,
            true,
            hover == Some(no_hit),
        );
        app.hits.agent.push(ok_r, ok_hit);
        app.hits.agent.push(no_r, no_hit);
        let q_w = (no_r.x - bar.x - 14.0).max(40.0);
        let prompt = format!("确认删除[{}]记忆「{del_name}」？", del_scope.label_zh());
        let shown_q = truncate_end(frame, &prompt, app.fonts.ui_small, q_w);
        ui_text_small(frame, app, bar.x + 8.0, bar, &shown_q, p.error, bar);
        body_top = bar.bottom() + 8.0;
    }

    // 4. 分割线与只读滚动正文容器
    frame.rect_clipped(
        Rect::new(inner.x, body_top - 4.0, inner.w, 1.0),
        0.0,
        ui::soft_divider(p),
        inner,
    );
    let view_r = Rect::new(
        inner.x,
        body_top + 2.0,
        inner.w,
        (inner.bottom() - body_top - 2.0).max(40.0),
    );
    let sb_reserve = SCROLLBAR_THUMB + 6.0;
    let text_w = (view_r.w - sb_reserve).max(80.0);
    let font = Font::ui(app.fonts.ui_small);
    let wrapped = wrap_preview_lines(frame, font, &st.preview_body, text_w);
    let content_h = (wrapped.len().max(1) as f32) * PREVIEW_LINE_H;
    let max_scroll = (content_h - view_r.h).max(0.0);
    st.preview_scroll = st.preview_scroll.clamp(0.0, max_scroll);
    let m = frame.metrics(font);

    if st.preview_body.trim().is_empty() {
        ui_text_small(
            frame,
            app,
            view_r.x,
            Rect::new(view_r.x, view_r.y, text_w, PREVIEW_LINE_H),
            "（该记忆正文为空，点击「编辑」补充内容）",
            p.text_dim,
            view_r,
        );
    } else {
        for (idx, line) in wrapped.iter().enumerate() {
            let ly = view_r.y + idx as f32 * PREVIEW_LINE_H - st.preview_scroll;
            if ly + PREVIEW_LINE_H < view_r.y || ly > view_r.bottom() {
                continue;
            }
            let col = if line.starts_with('#') {
                p.text
            } else if line.starts_with("<!--") {
                p.text_dim
            } else {
                p.text_muted
            };
            let ty = ly + (PREVIEW_LINE_H - m.ascent - m.descent) / 2.0 + m.ascent;
            frame.text(font, (view_r.x, ty), line, col, view_r);
        }
    }

    if max_scroll > 0.5 {
        let track = Rect::new(
            view_r.right() - SCROLLBAR_THUMB,
            view_r.y,
            SCROLLBAR_THUMB,
            view_r.h,
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            st.preview_scroll,
            content_h,
            view_r.h,
            PREVIEW_LINE_H,
            view_r,
        );
    }
}

/// 绘制右侧新建/编辑记忆表单（作用域二态切换、名称单行框、正文多行框、保存/取消底栏）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_memory_editor_pane(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    st: &mut MemoryModalState,
    rect: Rect,
    hover: Option<AgentHit>,
    modal_focused: bool,
    clip: Rect,
) {
    ui::draw_bordered_card(frame, rect, 8.0, ui::soft_divider(p), ui::soft_surface(p), clip);
    let inner = rect.inset(12.0, 10.0);
    let focused_field = st.focused;

    let Some(ed) = st.editor.as_mut() else {
        return;
    };

    // 1. 表单标题行 + 目标作用域二态分段器（项目 | 全局）
    let head_r = Rect::new(inner.x, inner.y, inner.w, 24.0);
    let heading = if ed.creating {
        "新建跨会话记忆"
    } else {
        "编辑跨会话记忆"
    };
    ui_text_small(frame, app, head_r.x, head_r, heading, p.text, inner);

    let seg_r = Rect::new(head_r.right() - 116.0, head_r.y, 116.0, 24.0);
    ui::draw_bordered_card(frame, seg_r, 6.0, ui::soft_divider(p), ui::composer_surface(p), inner);
    let seg_w = (seg_r.w - 4.0) / 2.0;
    let font = Font::ui(app.fonts.ui_small);
    let m = frame.metrics(font);
    for (slot, (lbl, scope)) in [
        ("项目", MemoryScope::Project),
        ("全局", MemoryScope::Global),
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
        let hit = AgentHit::Memory(MemoryModalHit::EditorScope(slot as u8));
        let active = ed.scope == scope;
        let hov = hover == Some(hit);
        let accent = scope_accent(p, scope);
        if active {
            let bg = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.24 } else { 0.14 });
            let bd = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.55 } else { 0.40 });
            ui::draw_bordered_card(frame, r, 4.5, bd, bg, inner);
        } else if hov {
            frame.rect_clipped(r, 4.5, p.hover, inner);
        }
        let lw = frame.measure(font, lbl);
        let tx = (r.x + (r.w - lw) / 2.0).max(r.x + 2.0);
        let ty = r.y + (r.h - m.ascent - m.descent) / 2.0 + m.ascent;
        frame.text(
            font,
            (tx, ty),
            lbl,
            if active || hov { p.text } else { p.text_dim },
            r.intersect(inner),
        );
        app.hits.agent.push(r.intersect(inner), hit);
    }

    // 2. 名称输入框（单行）
    let name_lbl_r = Rect::new(inner.x, head_r.bottom() + 8.0, inner.w, 16.0);
    ui_text_small(
        frame,
        app,
        name_lbl_r.x,
        name_lbl_r,
        "记忆名称（字母、数字、汉字、-、_）",
        p.text_muted,
        inner,
    );
    let name_box = Rect::new(inner.x, name_lbl_r.bottom() + 4.0, inner.w, 28.0);
    let name_focus = modal_focused && focused_field == MemoryFocusField::EditorName;
    ui::draw_bordered_card(
        frame,
        name_box,
        6.0,
        if name_focus { p.accent } else { ui::hairline(p) },
        ui::composer_surface(p),
        inner,
    );
    let name_caret = draw_bar_field(
        app,
        frame,
        name_box.inset(8.0, 0.0),
        &mut ed.name,
        "例如 build-guide 或 user-preferences",
        name_focus,
    );
    if name_focus {
        app.ime.cursor = name_caret;
    }
    app.hits
        .agent
        .push(name_box, AgentHit::Memory(MemoryModalHit::EditorNameField));

    // 3. 正文多行编辑框（占据中间剩余空间）
    let footer_h = 34.0;
    let footer_y = inner.bottom() - footer_h;
    let body_lbl_r = Rect::new(inner.x, name_box.bottom() + 8.0, inner.w, 16.0);
    ui_text_small(
        frame,
        app,
        body_lbl_r.x,
        body_lbl_r,
        "记忆正文（Markdown · Tab 切栏 · Ctrl/Cmd+S 保存）",
        p.text_muted,
        inner,
    );
    let editor_box = Rect::new(
        inner.x,
        body_lbl_r.bottom() + 4.0,
        inner.w,
        (footer_y - 8.0 - (body_lbl_r.bottom() + 4.0)).max(64.0),
    );
    let body_focus = modal_focused && focused_field == MemoryFocusField::EditorBody;
    ui::draw_bordered_card(
        frame,
        editor_box,
        6.0,
        if body_focus { p.accent } else { ui::hairline(p) },
        ui::composer_surface(p),
        inner,
    );
    let sb_reserve = SCROLLBAR_THUMB + 6.0;
    let text_area = Rect::new(
        editor_box.x + 8.0,
        editor_box.y + 6.0,
        (editor_box.w - 16.0 - sb_reserve).max(60.0),
        (editor_box.h - 12.0).max(AREA_LINE),
    );
    let wrap = wrap_area_field(app, frame, text_area.w, &mut ed.body, body_focus);
    let content_px = wrap.lines().max(1) as f32 * AREA_LINE;
    let body_caret = draw_area_field(
        app,
        frame,
        text_area,
        &mut ed.body,
        wrap,
        "输入值得跨会话长期沉淀的事实、约定或偏好...",
        body_focus,
    );
    if body_focus {
        app.ime.cursor = body_caret;
    }
    let sb_track = Rect::new(
        editor_box.right() - SCROLLBAR_THUMB - 4.0,
        editor_box.y + 5.0,
        SCROLLBAR_THUMB,
        (editor_box.h - 10.0).max(20.0),
    );
    draw_modal_scrollbar(
        app,
        frame,
        sb_track,
        ed.body.view.scroll,
        content_px,
        text_area.h,
        AREA_LINE,
        editor_box,
    );
    app.hits.agent.push(
        Rect::new(
            editor_box.x,
            editor_box.y,
            (editor_box.w - sb_reserve).max(40.0),
            editor_box.h,
        ),
        AgentHit::Memory(MemoryModalHit::EditorBodyField),
    );

    // 4. 底部操作按钮：取消 + 保存记忆
    let save_w = ui::action_button_w(app, frame, "保存记忆", 84.0);
    let cancel_w = ui::action_button_w(app, frame, "取消", 62.0);
    let save_r = Rect::new(inner.right() - save_w, footer_y + 4.0, save_w, 28.0);
    let cancel_r = Rect::new(save_r.x - cancel_w - 8.0, footer_y + 4.0, cancel_w, 28.0);
    let save_hit = AgentHit::Memory(MemoryModalHit::SaveEditor);
    let cancel_hit = AgentHit::Memory(MemoryModalHit::CancelEditor);
    draw_action_button(
        app,
        frame,
        save_r,
        "保存记忆",
        ButtonRole::Primary,
        true,
        hover == Some(save_hit),
    );
    draw_action_button(
        app,
        frame,
        cancel_r,
        "取消",
        ButtonRole::Normal,
        true,
        hover == Some(cancel_hit),
    );
    app.hits.agent.push(save_r, save_hit);
    app.hits.agent.push(cancel_r, cancel_hit);
}

/// 将预览正文按像素宽度单遍 O(L) 拆分为视觉行（使用 `frame.advances` 替代 O(L^2) 逐字克隆测量）。
fn wrap_preview_lines(frame: &mut Frame<'_>, font: Font, text: &str, max_w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars_buf: Vec<char> = Vec::new();
    for raw_line in text.lines() {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }
        chars_buf.clear();
        chars_buf.extend(raw_line.chars());
        let advances = frame.advances(font, &chars_buf);
        let mut cur = String::new();
        let mut cur_w = 0.0_f32;
        for (idx, &ch) in chars_buf.iter().enumerate() {
            let cw = advances.get(idx).copied().unwrap_or(0.0);
            if !cur.is_empty() && cur_w + cw > max_w {
                out.push(std::mem::take(&mut cur));
                cur_w = 0.0;
            }
            cur.push(ch);
            cur_w += cw;
        }
        out.push(cur);
    }
    out
}
