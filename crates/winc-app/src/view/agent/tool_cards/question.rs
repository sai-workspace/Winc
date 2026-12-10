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
    let (is_pending, is_cancelled) = match record.as_ref() {
        Some(r) => (r.pending, r.cancelled),
        None => {
            let low = args.status.trim().to_ascii_lowercase();
            (
                matches!(low.as_str(), "in_progress" | "pending" | "running"),
                matches!(low.as_str(), "cancelled" | "canceled"),
            )
        }
    };
    let status = if is_pending {
        "等待回答"
    } else if is_cancelled {
        "已取消"
    } else {
        "已回答"
    };
    let title = record
        .as_ref()
        .map(QuestionRecord::summary_title)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if args.title.trim().is_empty() {
                "向用户确认".to_owned()
            } else {
                args.title.trim().to_owned()
            }
        });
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

    let (is_pending, is_cancelled) = match record.as_ref() {
        Some(r) => (r.pending, r.cancelled),
        None => {
            let low = args.status.trim().to_ascii_lowercase();
            (
                matches!(low.as_str(), "in_progress" | "pending" | "running"),
                matches!(low.as_str(), "cancelled" | "canceled"),
            )
        }
    };
    let border = if is_pending {
        p.warning.alpha(0.36)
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

    // 1. 卡片顶栏：问号图标 + 首题标题 + 状态胶囊 + 折叠箭头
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
    let icon_col = if is_pending {
        p.warning
    } else if is_cancelled {
        p.text_dim
    } else {
        p.accent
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

    let (status_lbl, status_bg, status_fg) = if is_pending {
        (
            "等待回答",
            ui::tinted_surface(ui::elevated_surface(p), p.warning, 0.14),
            p.warning,
        )
    } else if is_cancelled {
        ("已取消", ui::soft_surface(p), p.text_dim)
    } else {
        (
            "已回答",
            ui::tinted_surface(ui::elevated_surface(p), p.git_added, 0.12),
            p.git_added,
        )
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

    let title_str = record
        .as_ref()
        .map(QuestionRecord::summary_title)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if args.title.trim().is_empty() {
                "向用户确认".to_owned()
            } else {
                args.title.trim().to_owned()
            }
        });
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
                            if matches!(item.answer, QuestionAnswer::Pending) {
                                p.warning
                            } else {
                                p.git_added
                            },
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
