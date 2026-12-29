//! 【Winc Agent】【用量统计】在对话区域排版工作区页面，固定时间选择器，独立滚动报表正文。

mod breakdown;
mod cards;
mod chart;
mod header;
mod token_count;

use cpui_render::{Color, Font, Frame, Rect};
use token_count::TokenFormat;
use winc_agent::usage_stats::{Period, Report, Totals, compact, grouped};
use winc_config::TokenUnit;
use winc_i18n::t;
use winc_theme::{Palette, SCROLLBAR_THUMB};

use super::{markdown::wrap_text_lines, timeline, ui};
use crate::app::agent::AgentHit;
use crate::app::agent::usage_stats::{GroupBy, Trend, UsageAction, UsagePage};
use crate::app::{App, Hover};
use crate::icons;
use crate::view::{center, draw_button, truncate_end};

/// 【Winc Agent】【绘制页面】在 app 主区域 area 将 page 绘入 frame，同步滚动范围和热区，无返回值。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, area: Rect, page: &mut UsagePage) {
    let palette = app.palette.clone();
    let p = &*palette;
    let padding = if area.w < 520.0 { 12.0 } else { 26.0 };
    let width = (area.w - 2.0 * padding).clamp(1.0, 960.0);
    let top = area.y + if area.h < 420.0 { 32.0 } else { 40.0 };
    let column = Rect::new(
        (area.x + (area.w - width) / 2.0).round(),
        top,
        width,
        (area.bottom() - top - 8.0).max(0.0),
    );
    if column.w < 76.0 || column.h < 26.0 {
        return;
    }
    // 1. 【Winc Agent】【页面布局】确保刷新和返回按钮始终可用，空数据时也能切换时间范围
    let report = page
        .loader
        .snapshot
        .as_ref()
        .map(|data| data.report(page.period));
    let format = TokenFormat::new(winc_i18n::locale(), app.config.agent_usage_unit);
    let body = header::draw(app, frame, column, page, report, format.unit);
    page.viewport = body.h;
    let Some(report) = report.filter(|report| report.totals.calls > 0) else {
        page.scroll = 0.0;
        page.max_scroll = 0.0;
        header::empty(frame, p, body, page);
        return;
    };
    if body.h < 1.0 {
        return;
    }
    // 2. 【Winc Agent】【页面布局】按分组及展开行计算总高度，缩放窗口或更换分组后约束偏移
    let metrics_h = cards::height(body.w);
    let chart_h = chart::height(body);
    let table = breakdown::Layout::new(frame, body.w, page, report, format);
    let before_table = metrics_h + 14.0 + chart_h + 16.0;
    let total = before_table + table.height();
    page.max_scroll = (total - body.h).max(0.0);
    if page.reveal_row {
        if let Some((start, end)) = table.expanded_bounds() {
            let bottom = (before_table + end - body.h).min(before_table + start);
            page.scroll = page.scroll.max(bottom);
        }
        page.reveal_row = false;
    }
    page.scroll = page.scroll.clamp(0.0, page.max_scroll);
    let y = body.y - page.scroll.round();
    let metrics = Rect::new(body.x, y, body.w, metrics_h);
    let graph = Rect::new(body.x, metrics.bottom() + 14.0, body.w, chart_h);
    let rows = Rect::new(body.x, y + before_table, body.w, table.height());
    frame.within(body, |frame| {
        cards::draw(app, frame, metrics, report.totals, page.trend, format, body);
        chart::draw(app, frame, graph, report, page, format, body);
        table.draw(app, frame, rows, report, page, body);
    });
    // 3. 【Winc Agent】【页面滚动】复用主区滚动条，保留时间线和子会话原来的阅读位置
    if page.max_scroll > 0.5 && body.h > 24.0 {
        let track = Rect::new(
            area.right() - SCROLLBAR_THUMB - 3.0,
            body.y,
            SCROLLBAR_THUMB,
            body.h,
        );
        timeline::draw_scrollbar(app, frame, track, page.scroll, total, area);
    }
}

/// 【Winc Agent】【页面热区】在 app 中只登记 rect 与 clip 相交的可见部分，返回 action 是否悬停。
fn hit(app: &mut App, action: UsageAction, rect: Rect, clip: Rect) -> bool {
    let r = rect.intersect(clip);
    if r.w <= 0.0 || r.h <= 0.0 {
        return false;
    }
    let target = AgentHit::Usage(action);
    app.hits.agent.push(r, target);
    app.pointer.hover == Hover::Agent(target)
}

/// 【Winc Agent】【分段按钮】在 app 的 area 内按 options 绘制选项和当前值 active，限制在 frame 的 clip 中，无返回值。
fn segments(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    options: &[(UsageAction, &str)],
    active: UsageAction,
    clip: Rect,
) {
    let palette = app.palette.clone();
    let p = &*palette;
    frame.rect_clipped(area, 7.0, ui::neutral_selected(p, p.editor_bg), clip);
    let step = (area.w - 4.0) / options.len() as f32;
    for (i, &(action, text)) in options.iter().enumerate() {
        let rect = Rect::new(
            area.x + 2.0 + i as f32 * step,
            area.y + 2.0,
            step,
            area.h - 4.0,
        );
        let hovered = hit(app, action, rect, clip);
        let chosen = active == action;
        if chosen || hovered {
            frame.rect_clipped(rect, 5.5, if chosen { p.popup_bg } else { p.hover }, clip);
        }
        label(
            frame,
            rect,
            text,
            Font::ui(12.0),
            if chosen { p.text } else { p.text_muted },
            Align::Center,
            clip,
        );
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
    Right,
}

/// 【Winc Agent】【单行文本】在 frame 的 rect 内按 font、color 和 align 排版 text，限制在 clip 内，无返回值。
fn label(
    frame: &mut Frame<'_>,
    rect: Rect,
    text: &str,
    font: Font,
    color: Color,
    align: Align,
    clip: Rect,
) {
    if text.is_empty() || rect.w <= 1.0 || rect.bottom() <= clip.y || rect.y >= clip.bottom() {
        return;
    }
    let width = frame.measure(font, text);
    let metrics = frame.metrics(font);
    let base = rect.y + (rect.h + metrics.ascent - metrics.descent) / 2.0;
    let room = (rect.w - width).max(0.0);
    let x = rect.x
        + match align {
            Align::Left => 0.0,
            Align::Right => room,
            Align::Center => room / 2.0,
        };
    let content = truncate_end(frame, text, font.size, rect.w);
    frame.text(
        font,
        (x.round(), base),
        &content,
        color,
        rect.intersect(clip),
    );
}
