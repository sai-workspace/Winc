//! 【Winc Agent】【/btw 旁路追问浮卡视图】在 Agent 工作区局部锚定浮卡中实时渲染旁路问题、
//! 可折叠思考摘要、流式回答与内联追问输入框，支持独立滚动、复制与中止，零干扰主对话流。

use cpui_render::{Frame, Rect};
use winc_agent::transcript::format_short;

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::btw_panel::BtwHit;
use crate::app::agent::{AgentFocus, AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::markdown::wrap_text_lines;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, field_box, truncate_end, ui_text_small,
};

/// 回答流中的单条排版行样式分类。
enum BtwRowStyle {
    Heading,
    Body,
    Code,
    Dim,
    Error,
}

/// 绘制 `/btw` 旁路追问浮卡。
///
/// 参数:
/// - `app`: 应用全局状态
/// - `frame`: 当前渲染帧
/// - `card`: 锚定后的浮卡矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let Some(snap) = (match &app.agent.modal {
        Some(AgentModal::Btw(st)) => Some((
            st.question.clone(),
            st.thought.clone(),
            st.answer.clone(),
            st.running,
            st.error.clone(),
            st.usage.clone(),
            st.scroll,
            st.auto_follow,
            st.show_thought,
            st.status_note.clone(),
        )),
        _ => None,
    }) else {
        return;
    };
    let (question, thought, answer, running, error, usage, init_scroll, auto_follow, show_thought, status_note) =
        snap;

    let top_y = draw_modal_header(app, frame, card, "旁路追问 (/btw)");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(180.0),
        (card.bottom() - top_y - 14.0).max(120.0),
    );

    // 1. 顶栏状态与语义说明胶囊（运行态 / 用量与缓存命中 / 零污染主上下文）
    let mut cx = body.x;
    let (st_lbl, st_col) = if running {
        ("旁路生成中", p.accent)
    } else if error.is_some() {
        ("请求异常", p.error)
    } else if usage.is_some() {
        ("已完成", p.git_added)
    } else {
        ("待提问", p.text_muted)
    };
    cx = ui::draw_pill_badge(
        app,
        frame,
        cx,
        body.y + 10.0,
        st_lbl,
        ui::tinted_surface(p.popup_bg, st_col, 0.14),
        Some(st_col.alpha(0.32)),
        st_col,
        body,
    ) + 6.0;
    cx = ui::draw_pill_badge(
        app,
        frame,
        cx,
        body.y + 10.0,
        "不写入主会话 · 不中断主回合",
        ui::soft_surface(p),
        Some(ui::soft_divider(p)),
        p.text_dim,
        body,
    ) + 6.0;
    if let Some(u) = &usage {
        let tok_lbl = if u.cached_read_tokens > 0 {
            format!(
                "{} tok · 缓存 {}",
                format_short(u.total_tokens),
                format_short(u.cached_read_tokens)
            )
        } else {
            format!("{} tok", format_short(u.total_tokens))
        };
        let pw = ui::measure_pill_w(app, frame, &tok_lbl);
        if cx + pw <= body.right() {
            let _ = ui::draw_pill_badge(
                app,
                frame,
                cx,
                body.y + 10.0,
                &tok_lbl,
                ui::soft_surface(p),
                Some(ui::soft_divider(p)),
                p.text_muted,
                body,
            );
        }
    }
    let mut y = body.y + 26.0;

    // 2. 当前提问回显卡片（至多 3 行紧凑折行）
    if !question.trim().is_empty() {
        let q_lines = wrap_text_lines(frame, question.trim(), app.fonts.ui_small, (body.w - 34.0).max(80.0));
        let shown_q = q_lines.len().clamp(1, 3);
        let q_h = shown_q as f32 * 17.0 + 12.0;
        let q_r = Rect::new(body.x, y, body.w, q_h);
        ui::draw_bordered_card(
            frame,
            q_r,
            RADIUS_ROW + 2.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            body,
        );
        ui_text_small(
            frame,
            app,
            q_r.x + 10.0,
            Rect::new(q_r.x + 10.0, q_r.y + 6.0, 18.0, 17.0),
            "Q",
            p.accent,
            q_r,
        );
        for (idx, line) in q_lines.iter().take(3).enumerate() {
            let lr = Rect::new(q_r.x + 26.0, q_r.y + 6.0 + idx as f32 * 17.0, q_r.w - 36.0, 17.0);
            ui_text_small(frame, app, lr.x, lr, line, p.text, q_r);
        }
        y = q_r.bottom() + 8.0;
    }

    // 3. 底部输入与操作栏预留区
    let note_h = if status_note.is_some() { 19.0 } else { 0.0 };
    let footer_h = 34.0 + note_h;
    let stream_r = Rect::new(
        body.x,
        y,
        body.w,
        (body.bottom() - y - footer_h - 8.0).max(80.0),
    );
    ui::draw_bordered_card(
        frame,
        stream_r,
        RADIUS_ROW + 2.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        body,
    );

    // 4. 组装并绘制可滚动的思考折叠区 + 流式 Markdown 回答区
    let text_w = (stream_r.w - 24.0 - SCROLLBAR_THUMB).max(80.0);
    let inner = Rect::new(
        stream_r.x + 10.0,
        stream_r.y + 6.0,
        text_w,
        (stream_r.h - 12.0).max(20.0),
    );
    let mut rows: Vec<(String, BtwRowStyle, bool)> = Vec::new();
    let has_thought = !thought.trim().is_empty();
    if has_thought {
        rows.push((
            if show_thought {
                "思考过程（点击收起）".into()
            } else {
                "思考过程（点击展开）".into()
            },
            BtwRowStyle::Dim,
            true,
        ));
        if show_thought {
            for raw_line in thought.lines() {
                for seg in wrap_text_lines(frame, raw_line, app.fonts.ui_small, text_w - 10.0).iter() {
                    rows.push((format!("  {seg}"), BtwRowStyle::Dim, false));
                }
            }
            rows.push((String::new(), BtwRowStyle::Dim, false));
        }
    }

    if !answer.trim().is_empty() {
        let mut in_code = false;
        for raw_line in answer.lines() {
            let t = raw_line.trim();
            if t.starts_with("```") {
                in_code = !in_code;
                continue;
            }
            if t.is_empty() {
                rows.push((String::new(), BtwRowStyle::Body, false));
                continue;
            }
            if in_code {
                for seg in wrap_text_lines(frame, raw_line, app.fonts.ui_small, (text_w - 14.0).max(60.0)).iter() {
                    rows.push((format!("  {seg}"), BtwRowStyle::Code, false));
                }
            } else if let Some(h) = t.strip_prefix("### ").or_else(|| t.strip_prefix("## ")).or_else(|| t.strip_prefix("# ")) {
                for seg in wrap_text_lines(frame, h.trim(), app.fonts.ui_small, text_w).iter() {
                    rows.push((seg.clone(), BtwRowStyle::Heading, false));
                }
            } else {
                for seg in wrap_text_lines(frame, raw_line, app.fonts.ui_small, text_w).iter() {
                    rows.push((seg.clone(), BtwRowStyle::Body, false));
                }
            }
        }
    } else if running {
        rows.push((
            "正在基于当前会话上下文与缓存前缀生成旁路回答…".into(),
            BtwRowStyle::Dim,
            false,
        ));
    } else if question.trim().is_empty() {
        rows.push((
            "在下方输入任意旁路问题（如解释某段逻辑、复盘刚才的改动）。".into(),
            BtwRowStyle::Dim,
            false,
        ));
        rows.push((
            "该提问仅读取当前上下文，不会写入主对话历史，也不会打断运行中的任务。".into(),
            BtwRowStyle::Dim,
            false,
        ));
    }

    if let Some(err) = &error {
        if !rows.is_empty() {
            rows.push((String::new(), BtwRowStyle::Dim, false));
        }
        for seg in wrap_text_lines(frame, err, app.fonts.ui_small, text_w).iter() {
            rows.push((seg.clone(), BtwRowStyle::Error, false));
        }
    }

    let line_h = 18.0_f32;
    let content_h = rows.len() as f32 * line_h + 12.0;
    let max_scroll = (content_h - stream_r.h).max(0.0);
    let clamped_scroll = if auto_follow {
        max_scroll
    } else {
        init_scroll.clamp(0.0, max_scroll)
    };
    if let Some(AgentModal::Btw(st)) = &mut app.agent.modal {
        st.scroll = clamped_scroll;
        st.max_scroll = max_scroll;
    }

    let mut ly = inner.y - clamped_scroll;
    for (line, style, is_thought_toggle) in &rows {
        let row_r = Rect::new(inner.x, ly, inner.w, line_h);
        if row_r.bottom() >= inner.y && row_r.y <= inner.bottom() {
            if *is_thought_toggle {
                let th_hit = AgentHit::Btw(BtwHit::ToggleThought);
                let hov = hover == Some(th_hit);
                if hov {
                    frame.rect_clipped(row_r, RADIUS_ROW, p.hover, inner);
                }
                let cy = row_r.y + row_r.h / 2.0;
                icons::chevron(
                    frame,
                    (row_r.x + 6.0, cy),
                    4.5,
                    if show_thought {
                        Direction::Down
                    } else {
                        Direction::Right
                    },
                    if hov { p.text } else { p.text_dim },
                    inner,
                );
                ui_text_small(
                    frame,
                    app,
                    row_r.x + 16.0,
                    row_r,
                    line,
                    if hov { p.text } else { p.text_dim },
                    inner,
                );
                app.hits.agent.push(row_r.intersect(inner), th_hit);
            } else {
                match style {
                    BtwRowStyle::Code => {
                        frame.rect_clipped(row_r, 3.0, ui::elevated_surface(p), inner);
                        ui_text_small(frame, app, row_r.x + 4.0, row_r, line, p.accent, inner);
                    }
                    BtwRowStyle::Heading => {
                        ui_text_small(frame, app, row_r.x, row_r, line, p.accent, inner);
                    }
                    BtwRowStyle::Body => {
                        ui_text_small(frame, app, row_r.x, row_r, line, p.text, inner);
                    }
                    BtwRowStyle::Dim => {
                        if running && answer.trim().is_empty() {
                            ui::draw_shimmer_text(
                                app,
                                frame,
                                row_r.x,
                                row_r,
                                line,
                                p.text_dim,
                                p.text,
                                inner,
                            );
                        } else {
                            ui_text_small(frame, app, row_r.x, row_r, line, p.text_dim, inner);
                        }
                    }
                    BtwRowStyle::Error => {
                        ui_text_small(frame, app, row_r.x, row_r, line, p.error, inner);
                    }
                }
            }
        }
        ly += line_h;
    }

    let sb_track = Rect::new(
        stream_r.right() - SCROLLBAR_THUMB - 4.0,
        stream_r.y + 4.0,
        SCROLLBAR_THUMB,
        (stream_r.h - 8.0).max(0.0),
    );
    draw_modal_scrollbar(
        app,
        frame,
        sb_track,
        clamped_scroll,
        content_h,
        stream_r.h,
        line_h,
        stream_r,
    );

    // 5. 操作结果反馈条（若有）
    let mut foot_y = stream_r.bottom() + 8.0;
    if let Some((note, is_err)) = &status_note {
        let shown = truncate_end(frame, note, app.fonts.ui_small, body.w);
        ui_text_small(
            frame,
            app,
            body.x,
            Rect::new(body.x, foot_y, body.w, 16.0),
            &shown,
            if *is_err { p.error } else { p.git_added },
            body,
        );
        foot_y += 19.0;
    }

    // 6. 底部内联追问输入框与快捷按钮（复制 / 中止或提问）
    let btn_h = 28.0;
    let gap = 6.0;
    let has_answer = !answer.trim().is_empty();
    let copy_w = if has_answer {
        ui::action_button_w(app, frame, "复制", 54.0)
    } else {
        0.0
    };
    let primary_lbl = if running { "中止" } else { "提问" };
    let primary_w = ui::action_button_w(app, frame, primary_lbl, 58.0);
    let right_reserved = primary_w + if has_answer { copy_w + gap } else { 0.0 } + gap;
    let inp_w = (body.w - right_reserved).max(110.0);
    let inp_r = Rect::new(body.x, foot_y, inp_w, btn_h);

    let field_focused = app.focus == Focus::Agent(AgentFocus::Modal);
    let placeholder = "输入旁路问题（不污染主历史），Enter 提问…";
    field_box(app, frame, inp_r, p.popup_bg, field_focused, false);
    if let Some(mut modal) = app.agent.modal.take() {
        if let AgentModal::Btw(st) = &mut modal {
            let caret = draw_bar_field(
                app,
                frame,
                inp_r.inset(8.0, 0.0),
                &mut st.input,
                placeholder,
                field_focused,
            );
            if field_focused {
                app.ime.cursor = caret;
            }
        }
        app.agent.modal = Some(modal);
    }
    app.hits.agent.push(inp_r, AgentHit::Btw(BtwHit::Input));

    let primary_r = Rect::new(body.right() - primary_w, foot_y, primary_w, btn_h);
    let primary_hit = if running {
        AgentHit::Btw(BtwHit::Stop)
    } else {
        AgentHit::Btw(BtwHit::Submit)
    };
    draw_action_button(
        app,
        frame,
        primary_r,
        primary_lbl,
        if running {
            ButtonRole::Destructive
        } else {
            ButtonRole::Primary
        },
        true,
        hover == Some(primary_hit),
    );
    app.hits.agent.push(primary_r, primary_hit);

    if has_answer {
        let copy_r = Rect::new(primary_r.x - gap - copy_w, foot_y, copy_w, btn_h);
        let copy_hit = AgentHit::Btw(BtwHit::Copy);
        draw_action_button(
            app,
            frame,
            copy_r,
            "复制",
            ButtonRole::Normal,
            true,
            hover == Some(copy_hit),
        );
        app.hits.agent.push(copy_r, copy_hit);
    }
}
