//! 【Winc Agent】【用量统计】使用统一弹窗、主题、滚动条和命中区域绘制本地用量。

mod cards;
mod chart;

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::usage_stats::{Period, Report, Totals};
use winc_theme::{Palette, SCROLLBAR_THUMB};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::usage_stats::{UsageAction, UsagePanel};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{center, draw_button, truncate_end};

/// 【Winc Agent】【绘制统计】将 app 当前用量窗口绘入 frame 的 card 内，登记控件区域，无返回值。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let title = if card.w >= 420.0 {
        "用量统计   ·   本机内置会话"
    } else {
        "用量统计"
    };
    let top = draw_modal_header(app, frame, card, title);
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Usage(panel) = &mut modal {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = palette.as_ref();
        // 1. 固定筛选和刷新控件，滚动只影响下方统计内容
        let refresh = Rect::new(card.right() - 76.0, card.y + 13.0, 26.0, 26.0);
        let action = AgentHit::Usage(UsageAction::Refresh);
        let hover = app.pointer.hover == Hover::Agent(action);
        draw_button(frame, p, refresh, card, hover, false);
        icons::refresh(
            frame,
            center(refresh),
            if hover { p.text } else { p.text_muted },
            card,
        );
        app.hits.agent.push(refresh, action);
        let inner = Rect::new(
            card.x + 18.0,
            top,
            card.w - 36.0,
            card.bottom() - top - 14.0,
        );
        let report = panel
            .loader
            .snapshot
            .as_ref()
            .map(|s| s.report(panel.period));
        let body = controls(app, frame, p, inner, panel, report.map(|r| r.totals));
        if let Some(report) = report.filter(|r| r.totals.calls > 0) {
            // 2. 保留滚动位置，切换时间范围和调整窗口后重新约束偏移
            let layout = Layout::new(body, report);
            panel.viewport = body.h;
            panel.max_scroll = (layout.height - body.h).max(0.0);
            panel.scroll = panel.scroll.clamp(0.0, panel.max_scroll);
            let mut y = body.y - panel.scroll.round();
            let mut region = |height| {
                let rect = Rect::new(body.x, y, body.w, height);
                y += height + 10.0;
                rect
            };
            frame.within(body, |frame| {
                cards::providers(
                    frame,
                    p,
                    region(layout.provider_h),
                    report,
                    layout.provider_cols,
                    body,
                );
                cards::metrics(frame, p, region(layout.metrics_h), report.totals, body);
                chart::draw(
                    app,
                    frame,
                    p,
                    region(layout.chart_h),
                    report,
                    panel.selected,
                    body,
                );
                cards::models(frame, p, region(layout.table_h), report, body);
            });
            let track = Rect::new(body.right() + 5.0, body.y, SCROLLBAR_THUMB, body.h);
            draw_modal_scrollbar(
                app,
                frame,
                track,
                panel.scroll,
                layout.height,
                body.h,
                30.0,
                card,
            );
        } else {
            panel.max_scroll = 0.0;
            panel.scroll = 0.0;
            let (message, hint) = if panel.loader.failed {
                ("读取会话失败", "请检查本机会话目录的读取权限，然后刷新")
            } else if report.is_none() {
                ("正在读取本机会话…", "")
            } else {
                (
                    "所选时段暂无用量",
                    "仅统计本机内置会话中已记录用量的模型请求",
                )
            };
            let middle = body.y + body.h * 0.43;
            label(
                frame,
                Rect::new(body.x, middle - 14.0, body.w, 22.0),
                message,
                Font::ui(14.0).bold(),
                p.text,
                Align::Center,
                body,
            );
            label(
                frame,
                Rect::new(body.x, middle + 11.0, body.w, 22.0),
                hint,
                Font::ui(12.0),
                p.text_muted,
                Align::Center,
                body,
            );
        }
    }
    app.agent.modal = Some(modal);
}

/// 【Winc Agent】【时间筛选】在 area 中按 panel 和 totals 绘制切换器与费用，用 p 着色并登记 app 热区，返回剩余内容区域。
fn controls(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    area: Rect,
    panel: &UsagePanel,
    totals: Option<Totals>,
) -> Rect {
    let seg = Rect::new(area.x, area.y, 224.0_f32.min(area.w), 28.0);
    let surface = ui::neutral_selected(p, p.popup_bg);
    frame.rect_clipped(seg, 7.0, surface, area);
    let width = (seg.w - 4.0) / 4.0;
    for (i, (period, name)) in Period::OPTIONS
        .into_iter()
        .zip(["今天", "7 天", "30 天", "全部"])
        .enumerate()
    {
        let rect = Rect::new(seg.x + 2.0 + i as f32 * width, seg.y + 2.0, width, 24.0);
        let action = AgentHit::Usage(UsageAction::Period(period));
        let active = period == panel.period;
        if active {
            frame.rect_clipped(rect, 5.5, p.popup_bg, area);
        } else if app.pointer.hover == Hover::Agent(action) {
            frame.rect_clipped(rect, 5.5, p.hover, area);
        }
        label(
            frame,
            rect,
            name,
            Font::ui(12.5),
            if active { p.text } else { p.text_muted },
            Align::Center,
            area,
        );
        app.hits.agent.push(rect, action);
    }
    let mut notes = Vec::new();
    if panel.loader.loading() && totals.is_some() {
        notes.push("刷新中…".into());
    }
    if panel.loader.failed && totals.is_some() {
        notes.push("刷新失败".into());
    }
    if let Some(data) = &panel.loader.snapshot
        && data.skipped > 0
    {
        notes.push(format!("跳过 {} 条异常记录", data.skipped));
    }
    let price = match totals {
        Some(v) if v.priced > 0 => {
            if v.calls > v.priced {
                notes.push(format!("{} 次未计价", v.calls - v.priced));
            }
            format!("估算费用  {}", v.cost())
        }
        Some(v) if v.calls > 0 => "暂无计价记录".to_string(),
        _ => String::new(),
    };
    let note = notes.join(" · ");
    let font = Font::ui(13.0).bold();
    let small = Font::ui(11.5);
    let cost_w = frame.measure(font, &price).ceil() + 3.0;
    let wrap = area.w < seg.w + 26.0 + cost_w + frame.measure(small, &note);
    let mut y = seg.bottom();
    let mut x = seg.right() + 12.0;
    if wrap {
        x = area.x;
        y += 26.0;
    }
    label(
        frame,
        Rect::new(x, y - 27.0, area.right() - cost_w - x - 10.0, 26.0),
        &note,
        small,
        p.text_muted,
        Align::Right,
        area,
    );
    label(
        frame,
        Rect::new(area.right() - cost_w, y - 27.0, cost_w, 26.0),
        &price,
        font,
        p.text,
        Align::Right,
        area,
    );
    let top = y + 12.0;
    Rect::new(area.x, top, area.w, (area.bottom() - top).max(1.0))
}

struct Layout {
    provider_cols: usize,
    provider_h: f32,
    metrics_h: f32,
    chart_h: f32,
    table_h: f32,
    height: f32,
}

impl Layout {
    /// 【Winc Agent】【响应式布局】按可用区域 body 和报表 report 返回各区块高度与供应商列数。
    fn new(body: Rect, report: &Report) -> Self {
        let provider_cols = report
            .providers
            .len()
            .min(((body.w + 10.0) / 205.0).floor().clamp(1.0, 3.0) as usize);
        let provider_h = report.providers.len().div_ceil(provider_cols) as f32 * 70.0 - 8.0;
        let metrics_h = if body.w >= 620.0 { 84.0 } else { 156.0 };
        let table_h = 29.0 + report.models.len() as f32 * cards::row_height(body.w);
        let fixed = provider_h + metrics_h + table_h + 30.0;
        let chart_h = (body.h - fixed).clamp(138.0, 186.0);
        Self {
            provider_cols,
            provider_h,
            metrics_h,
            chart_h,
            table_h,
            height: fixed + chart_h,
        }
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
    let mut shown;
    let content = if width > rect.w {
        shown = truncate_end(frame, text, 12.0, rect.w);
        if frame.measure(font, &shown) > rect.w {
            shown = truncate_end(frame, text, 14.0, rect.w);
        }
        shown.as_ref()
    } else {
        text
    };
    frame.text(
        font,
        (x.round(), base),
        content,
        color,
        rect.intersect(clip),
    );
}
