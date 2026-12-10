//! 【Winc Agent】【代理提问问答卡片】对接 `winc_agent::transcript::QuestionRecord`：
//! - 12px 细描边圆角卡，顶栏展示问号矢量标、首题摘要、状态胶囊（等待回答 / 已回答 / 已取消）与折叠箭头；
//! - 展开后以极淡 1px 分隔线逐题呈现题干与用户选中/填写结果，历史恢复会话自动通过 `from_tool_fallback` 还原明细。

use cpui_render::{Color, Frame, Rect};
use winc_agent::transcript::{QuestionAnswer, QuestionRecord};

use super::{ToolViewArgs, is_tool_open};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::markdown::wrap_text_lines;
use crate::view::agent::ui;
use crate::view::{truncate_end, ui_text_small};

/// 问答卡片顶栏高度（逻辑像素）。
const QUESTION_HEADER_H: f32 = 34.0;
/// 卡片内最多直接展示的题目条数。
const MAX_QUESTION_ITEMS: usize = 6;

/// 解析当前工具条目对应的结构化问答记录（优先实时记录，其次历史回放兜底）。
fn resolve_record(app: &App, args: &ToolViewArgs<'_>) -> Option<QuestionRecord> {
    app.agent
        .transcript
        .question_record(args.entry_id)
        .cloned()
        .or_else(|| {
            QuestionRecord::from_tool_fallback(args.title, args.status, args.raw_input, args.output)
        })
}

/// 代理提问卡片聚合状态语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuestionCardStatus {
    Pending,
    Cancelled,
    Failed,
    Unanswered,
    Answered,
}

/// 综合问答记录与工具状态计算卡片语义状态，避免取消或未答条目误标为「已回答」。
fn classify_question_status(
    record: Option<&QuestionRecord>,
    tool_status: &str,
) -> QuestionCardStatus {
    let low = tool_status.trim().to_ascii_lowercase();
    let is_pending = record.is_some_and(|r| r.pending)
        || (record.is_none() && matches!(low.as_str(), "in_progress" | "pending" | "running"));
    if is_pending {
        return QuestionCardStatus::Pending;
    }
    let is_cancelled = record.is_some_and(|r| r.cancelled)
        || matches!(low.as_str(), "cancelled" | "canceled");
    if is_cancelled {
        return QuestionCardStatus::Cancelled;
    }
    if matches!(low.as_str(), "failed" | "error") {
        return QuestionCardStatus::Failed;
    }
    if let Some(r) = record {
        let has_raw = r.raw_output.as_deref().is_some_and(|s| !s.trim().is_empty());
        let has_any_answer = r.items.iter().any(|it| match &it.answer {
            QuestionAnswer::Selected(v) => !v.is_empty(),
            QuestionAnswer::Text(t) => !t.trim().is_empty(),
            QuestionAnswer::Boolean(_) => true,
            QuestionAnswer::Pending | QuestionAnswer::Cancelled | QuestionAnswer::Unanswered => {
                false
            }
        });
        if !r.items.is_empty() && !has_any_answer && !has_raw {
            return QuestionCardStatus::Unanswered;
        }
    }
    QuestionCardStatus::Answered
}

/// 计算单题回答状态点着色（已回答绿、等待黄、取消/未答中性灰）。
fn answer_dot_color(p: &Palette, ans: &QuestionAnswer) -> Color {
    match ans {
        QuestionAnswer::Pending => p.warning,
        QuestionAnswer::Cancelled | QuestionAnswer::Unanswered => p.text_dim,
        QuestionAnswer::Selected(v) if v.is_empty() => p.text_dim,
        QuestionAnswer::Text(t) if t.trim().is_empty() => p.text_dim,
        QuestionAnswer::Selected(_) | QuestionAnswer::Text(_) | QuestionAnswer::Boolean(_) => {
            p.git_added
        }
    }
}

/// 生成卡片顶栏标题：展开态不重复正文题干，仅呈现语义分类或独立背景说明；折叠态展示首题摘要。
fn header_title_for_card(
    record: Option<&QuestionRecord>,
    fallback_title: &str,
    is_open: bool,
) -> String {
    if let Some(rec) = record {
        let count = rec.items.len();
        if is_open {
            let top_msg = rec.message.trim();
            let first_q = rec.items.first().map(|i| i.question.trim()).unwrap_or("");
            if !top_msg.is_empty() && top_msg != first_q {
                return top_msg.to_owned();
            }
            if count > 1 {
                return format!("代理提问 · {count} 个问题");
            }
            return "代理提问".to_owned();
        }
        if count > 1 {
            let first = rec.items[0].question.trim();
            if !first.is_empty() {
                return format!("{count} 个问题 · {first}");
            }
            return format!("{count} 个问题");
        }
        let summary = rec.summary_title();
        if !summary.trim().is_empty() {
            return summary;
        }
    }
    let clean = fallback_title.trim();
    if clean.is_empty()
        || clean.starts_with("向用户提问")
        || matches!(
            clean.to_ascii_lowercase().as_str(),
            "ask_user" | "ask_question" | "askuserquestion" | "ask_user_question"
        )
    {
        "代理提问".to_owned()
    } else {
        clean.to_owned()
    }
}

/// 将单题回答枚举格式化为简洁可读文案与语义着色。
fn format_answer(p: &Palette, ans: &QuestionAnswer) -> (String, Color) {
    match ans {
        QuestionAnswer::Pending => ("等待用户回复…".to_owned(), p.warning),
        QuestionAnswer::Cancelled => ("已取消".to_owned(), p.text_dim),
        QuestionAnswer::Unanswered => ("未作答".to_owned(), p.text_dim),
        QuestionAnswer::Selected(vals) => {
            if vals.is_empty() {
                ("未作答".to_owned(), p.text_dim)
            } else {
                (vals.join(" / "), p.text)
            }
        }
        QuestionAnswer::Text(t) => {
            if t.trim().is_empty() {
                ("未作答".to_owned(), p.text_dim)
            } else {
                (t.trim().to_owned(), p.text)
            }
        }
        QuestionAnswer::Boolean(b) => (if *b { "是" } else { "否" }.to_owned(), p.text),
    }
}

/// 为顶部吸顶折叠标题栏提供代理提问卡片精简标题与状态胶囊。
pub(super) fn sticky_summary(app: &App, args: &ToolViewArgs<'_>) -> (String, Option<String>) {
    let record = resolve_record(app, args);
    let status = match classify_question_status(record.as_ref(), args.status) {
        QuestionCardStatus::Pending => "等待回答",
        QuestionCardStatus::Cancelled => "已取消",
        QuestionCardStatus::Failed => "提问失败",
        QuestionCardStatus::Unanswered => "未作答",
        QuestionCardStatus::Answered => "已回答",
    };
    let title = header_title_for_card(record.as_ref(), args.title, false);
    (title, Some(status.to_owned()))
}

/// 估算代理提问卡片的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    content_w: f32,
) -> f32 {
    if !is_tool_open(app, args) {
        return QUESTION_HEADER_H + 2.0;
    }
    let Some(rec) = resolve_record(app, args) else {
        return QUESTION_HEADER_H + 2.0;
    };
    let inner_w = (content_w - 28.0).max(60.0);
    let mut h = QUESTION_HEADER_H;
    if !rec.items.is_empty() {
        for (idx, item) in rec.items.iter().take(MAX_QUESTION_ITEMS).enumerate() {
            let q_prefix = if rec.items.len() > 1 {
                format!("{}. {}", idx + 1, item.question)
            } else {
                item.question.clone()
            };
            let q_lines = wrap_text_lines(frame, &q_prefix, app.fonts.ui_small, inner_w)
                .len()
                .clamp(1, 2);
            let (ans_txt, _) = format_answer(&app.palette, &item.answer);
            let a_lines = wrap_text_lines(frame, &ans_txt, app.fonts.ui_small, inner_w - 10.0)
                .len()
                .clamp(1, 2);
            h += 12.0 + q_lines as f32 * 16.5 + a_lines as f32 * 16.5;
        }
        if rec.items.len() > MAX_QUESTION_ITEMS {
            h += 22.0;
        }
    } else if let Some(raw) = rec.raw_output.as_deref()
        && !raw.trim().is_empty()
    {
        let lines = wrap_text_lines(frame, raw.trim(), app.fonts.ui_small, inner_w)
            .len()
            .clamp(1, 6);
        h += 14.0 + lines as f32 * 16.5;
    }
    h + 6.0
}

/// 绘制 Synara 风格结构化代理提问与回答卡片。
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
    let hit = AgentHit::ToolToggle(args.entry_id);
    let is_open = is_tool_open(app, args);
    let record = resolve_record(app, args);

    let card_status = classify_question_status(record.as_ref(), args.status);
    let border = if card_status == QuestionCardStatus::Pending {
        p.warning.alpha(0.36)
    } else if card_status == QuestionCardStatus::Failed {
        p.error.alpha(0.36)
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

    // 1. 卡片顶栏：问号图标 + 语义标题（展开不重复正文题干）+ 状态胶囊 + 折叠箭头
    let head = Rect::new(
        rect.x + 1.0,
        rect.y + 1.0,
        (rect.w - 2.0).max(0.0),
        QUESTION_HEADER_H - 1.0,
    );
    let head_hov = hover == Some(hit);
    if head_hov {
        frame.rect_clipped(head.inset(2.0, 2.0), RADIUS_ROW, p.hover, clip);
    }
    let hcy = head.y + head.h / 2.0;
    let icon_col = match card_status {
        QuestionCardStatus::Pending => p.warning,
        QuestionCardStatus::Failed => p.error,
        QuestionCardStatus::Cancelled | QuestionCardStatus::Unanswered => p.text_dim,
        QuestionCardStatus::Answered => p.accent,
    };
    agent_icons::question_mark(frame, (head.x + 14.0, hcy), icon_col, clip);

    let chevron_x = head.right() - 12.0;
    icons::chevron(
        frame,
        (chevron_x, hcy),
        5.0,
        if is_open {
            Direction::Down
        } else {
            Direction::Right
        },
        if head_hov { p.text } else { p.text_dim },
        clip,
    );

    let (status_lbl, status_bg, status_fg) = match card_status {
        QuestionCardStatus::Pending => (
            "等待回答",
            ui::tinted_surface(ui::elevated_surface(p), p.warning, 0.14),
            p.warning,
        ),
        QuestionCardStatus::Cancelled => ("已取消", ui::soft_surface(p), p.text_dim),
        QuestionCardStatus::Failed => (
            "提问失败",
            ui::tinted_surface(ui::elevated_surface(p), p.error, 0.14),
            p.error,
        ),
        QuestionCardStatus::Unanswered => ("未作答", ui::soft_surface(p), p.text_dim),
        QuestionCardStatus::Answered => (
            "已回答",
            ui::tinted_surface(ui::elevated_surface(p), p.git_added, 0.12),
            p.git_added,
        ),
    };
    let bw = ui::measure_pill_w(app, frame, status_lbl);
    let badge_x = chevron_x - 10.0 - bw;
    ui::draw_pill_badge(
        app,
        frame,
        badge_x,
        hcy,
        status_lbl,
        status_bg,
        None,
        status_fg,
        clip,
    );

    let title_str = header_title_for_card(record.as_ref(), args.title, is_open);
    let text_x = head.x + 27.0;
    let title_txt = truncate_end(
        frame,
        &title_str,
        app.fonts.ui_small,
        (badge_x - 10.0 - text_x).max(20.0),
    );
    ui_text_small(frame, app, text_x, head, &title_txt, p.text, clip);
    app.hits.agent.push(head.intersect(clip), hit);

    // 2. 展开后逐题展示题干与回答结果
    let Some(rec) = record else {
        return;
    };
    if !is_open {
        return;
    }

    let inner_w = (rect.w - 28.0).max(60.0);
    let mut y = rect.y + QUESTION_HEADER_H;
    if !rec.items.is_empty() {
        for (idx, item) in rec.items.iter().take(MAX_QUESTION_ITEMS).enumerate() {
            frame.rect_clipped(
                Rect::new(rect.x + 1.0, y, (rect.w - 2.0).max(0.0), 1.0),
                0.0,
                ui::soft_divider(p),
                clip,
            );
            y += 6.0;
            let q_prefix = if rec.items.len() > 1 {
                format!("{}. {}", idx + 1, item.question)
            } else {
                item.question.clone()
            };
            let q_lines = wrap_text_lines(frame, &q_prefix, app.fonts.ui_small, inner_w);
            for line in q_lines.iter().take(2) {
                let row = Rect::new(rect.x + 14.0, y, inner_w, 16.5);
                if row.bottom() >= clip.y && row.y <= clip.bottom() {
                    ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
                }
                y += 16.5;
            }
            let (ans_txt, ans_col) = format_answer(p, &item.answer);
            let a_lines = wrap_text_lines(frame, &ans_txt, app.fonts.ui_small, inner_w - 10.0);
            for (li, line) in a_lines.iter().take(2).enumerate() {
                let row = Rect::new(rect.x + 24.0, y, (inner_w - 10.0).max(20.0), 16.5);
                if row.bottom() >= clip.y && row.y <= clip.bottom() {
                    if li == 0 {
                        agent_icons::status_dot(
                            frame,
                            (rect.x + 16.5, row.y + row.h / 2.0),
                            2.0,
                            answer_dot_color(p, &item.answer),
                            clip,
                        );
                    }
                    ui_text_small(frame, app, row.x, row, line, ans_col, clip);
                }
                y += 16.5;
            }
            y += 6.0;
        }
        if rec.items.len() > MAX_QUESTION_ITEMS {
            frame.rect_clipped(
                Rect::new(rect.x + 1.0, y, (rect.w - 2.0).max(0.0), 1.0),
                0.0,
                ui::soft_divider(p),
                clip,
            );
            let more = format!("还有 {} 项提问细则", rec.items.len() - MAX_QUESTION_ITEMS);
            let row = Rect::new(rect.x + 14.0, y + 2.0, inner_w, 19.0);
            ui_text_small(frame, app, row.x, row, &more, p.text_dim, clip);
        }
    } else if let Some(raw) = rec.raw_output.as_deref()
        && !raw.trim().is_empty()
    {
        frame.rect_clipped(
            Rect::new(rect.x + 1.0, y, (rect.w - 2.0).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
        y += 6.0;
        let lines = wrap_text_lines(frame, raw.trim(), app.fonts.ui_small, inner_w);
        for line in lines.iter().take(6) {
            let row = Rect::new(rect.x + 14.0, y, inner_w, 16.5);
            ui_text_small(frame, app, row.x, row, line, p.text_muted, clip);
            y += 16.5;
        }
    }
}

#[cfg(test)]
mod tests {
    use winc_agent::transcript::QuestionRecordItem;

    use super::*;

    #[test]
    fn expanded_header_never_duplicates_question_body() {
        let single = QuestionRecord {
            message: String::new(),
            url: None,
            pending: false,
            cancelled: true,
            items: vec![QuestionRecordItem {
                question: "你说的「收回监控」具体指哪一项？".into(),
                description: String::new(),
                options: vec!["保持现状".into()],
                answer: QuestionAnswer::Cancelled,
            }],
            raw_output: None,
        };
        assert_eq!(header_title_for_card(Some(&single), "ask_user", true), "代理提问");
        assert_eq!(
            header_title_for_card(Some(&single), "ask_user", false),
            "你说的「收回监控」具体指哪一项？"
        );
        assert_eq!(
            classify_question_status(Some(&single), "failed"),
            QuestionCardStatus::Cancelled
        );

        let multi = QuestionRecord {
            message: String::new(),
            url: None,
            pending: false,
            cancelled: false,
            items: vec![
                QuestionRecordItem {
                    question: "问题一".into(),
                    description: String::new(),
                    options: Vec::new(),
                    answer: QuestionAnswer::Unanswered,
                },
                QuestionRecordItem {
                    question: "问题二".into(),
                    description: String::new(),
                    options: Vec::new(),
                    answer: QuestionAnswer::Unanswered,
                },
            ],
            raw_output: None,
        };
        assert_eq!(
            header_title_for_card(Some(&multi), "ask_user", true),
            "代理提问 · 2 个问题"
        );
        assert_eq!(
            classify_question_status(Some(&multi), "completed"),
            QuestionCardStatus::Unanswered
        );
    }
}
