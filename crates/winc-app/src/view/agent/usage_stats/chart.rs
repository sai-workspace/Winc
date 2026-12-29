//! 【Winc Agent】【用量趋势】按本地时段绘制堆叠柱，支持临时预览和点击固定明细。

use super::*;

/// 【Winc Agent】【图表高度】按可视区域 body 返回包含图例、日期和明细的总高度。
pub(super) fn height(body: Rect) -> f32 {
    let detail = if body.w < 526.0 { 23.0 } else { 0.0 };
    (body.h * 0.34).clamp(205.0, 260.0) + detail
}

/// 【Winc Agent】【趋势图】按 page 的指标和计数格式 format 在 frame 的 area 中绘制 report，仅向 app 登记 clip 内的柱位，无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    report: &Report,
    page: &UsagePage,
    format: TokenFormat,
    clip: Rect,
) {
    if area.y >= clip.bottom() || area.bottom() <= clip.y || area.w < 100.0 {
        return;
    }
    let palette = app.palette.clone();
    let p = &*palette;
    let trend = page.trend;
    let buckets = &report.series;
    let active = match app.pointer.hover {
        Hover::Agent(AgentHit::Usage(UsageAction::Bucket(i))) => Some(i),
        _ => page.selected,
    };
    let surface = ui::elevated_surface(p);
    let color = ui::tinted_surface(surface, p.accent, if p.dark { 0.52 } else { 0.39 });
    ui::draw_bordered_card(frame, area, 10.0, ui::hairline(p), surface, clip);
    let inner = area.inset(if area.w < 360.0 { 10.0 } else { 15.0 }, 9.0);
    let head = Rect::new(inner.x, inner.y, inner.w, 23.0);
    legend(frame, p, head, trend, color, clip);
    // 1. 【Winc Agent】【峰值】未计价与零值分开，峰值和柱高始终使用同一口径
    let peak = buckets
        .iter()
        .filter_map(|b| {
            let (a, b2) = trend.parts(b.totals)?;
            Some((a + b2, b))
        })
        .max_by(|(a, _), (b, _)| a.total_cmp(b));
    let Some((max, peak)) = peak else {
        label(
            frame,
            inner,
            t!("agent-usage-no-price"),
            Font::ui(12.5),
            p.text_muted,
            Align::Center,
            clip,
        );
        return;
    };
    let short = area.w < 526.0;
    let footer = if short { 54.0 } else { 31.0 };
    let y = head.bottom() + 11.0;
    let plot = Rect::new(inner.x, y, inner.w, inner.bottom() - y - 27.0 - footer);
    for level in [0.0, 0.5, 1.0] {
        let line_y = (plot.y + plot.h * level).round();
        frame.rect_clipped(
            Rect::new(plot.x, line_y, plot.w, 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
    }
    // 2. 【Winc Agent】【绘制柱图】空时段也能查看数值，图例颜色与两段数据一一对应
    let slot = plot.w / buckets.len() as f32;
    let width = (slot * 0.73).clamp(1.0, 46.0);
    for (i, bucket) in buckets.iter().enumerate() {
        let x = plot.x + i as f32 * slot;
        let target = Rect::new(x, plot.y, slot, plot.h);
        hit(app, UsageAction::Bucket(i), target, clip);
        if active == Some(i) {
            frame.rect_clipped(
                target,
                3.0,
                ui::tinted_surface(surface, p.accent, 0.11),
                clip,
            );
        }
        let Some((a, b)) = trend.parts(bucket.totals) else {
            continue;
        };
        if a + b == 0.0 {
            continue;
        }
        let h = (((a + b) / max) as f32 * plot.h).clamp(1.0, plot.h);
        let second = if b == 0.0 {
            0.0
        } else {
            ((b / max) as f32 * plot.h).clamp(1.0, h)
        };
        let bar = Rect::new(x + (slot - width) / 2.0, plot.bottom() - h, width, h);
        let fill = if matches!(trend, Trend::Calls | Trend::Cost) {
            p.accent
        } else {
            color
        };
        frame.rect_clipped(bar, 0.0, fill, clip);
        if second > 0.0 {
            frame.rect_clipped(Rect::new(bar.x, bar.y, width, second), 0.0, p.accent, clip);
        }
    }
    // 3. 【Winc Agent】【日期和读数】优先展示悬停时段，其次为固定时段，未选择时展示峰值
    let ticks = buckets
        .len()
        .min((plot.w / 68.0).floor().clamp(2.0, 8.0) as usize);
    for k in 0..ticks {
        let i = k * (buckets.len() - 1) / (ticks - 1).max(1);
        let x = (plot.x + (i as f32 + 0.5) * slot - 21.0).clamp(plot.x, plot.right() - 42.0);
        label(
            frame,
            Rect::new(x, plot.bottom() + 4.0, 42.0, 18.0),
            &buckets[i].label,
            Font::ui(11.0),
            p.text_muted,
            Align::Center,
            clip,
        );
    }
    let focus = active.and_then(|i| buckets.get(i));
    let bucket = focus.unwrap_or(peak);
    let range = if focus.is_none() && max > 0.0 {
        format!("{}  ·  {}", t!("agent-usage-peak"), bucket.range)
    } else {
        bucket.range.clone()
    };
    let info = Rect::new(inner.x, inner.bottom() - footer, inner.w, footer);
    frame.rect_clipped(
        Rect::new(info.x, info.y, info.w, 1.0),
        0.0,
        ui::soft_divider(p),
        clip,
    );
    let row = Rect::new(info.x, info.y + 6.0, info.w, 23.0);
    let font = Font::ui(11.5);
    let range_w = frame.measure(font, &range).ceil().min(info.w);
    label(frame, row, &range, font, p.text_muted, Align::Left, clip);
    let detail = if short {
        Rect::new(row.x, row.bottom(), row.w, row.h)
    } else {
        Rect::new(row.x + range_w + 10.0, row.y, row.w - range_w - 10.0, row.h)
    };
    let value = reading(trend, bucket.totals, detail.w, format);
    label(
        frame,
        detail,
        &value,
        font,
        p.text,
        if short { Align::Left } else { Align::Right },
        clip,
    );
}

/// 【Winc Agent】【趋势图例】在 frame 的 head 内以主题 p、第一段色 first 绘制 trend 的类型，裁剪至 clip，无返回值。
fn legend(frame: &mut Frame<'_>, p: &Palette, head: Rect, trend: Trend, first: Color, clip: Rect) {
    let keys = match trend {
        Trend::Tokens => [
            (first, t!("agent-usage-input")),
            (p.accent, t!("agent-usage-output")),
        ],
        Trend::Cache => [
            (first, t!("agent-usage-read")),
            (p.accent, t!("agent-usage-write")),
        ],
        Trend::Calls => [(p.accent, t!("agent-usage-calls")), (p.accent, "")],
        Trend::Cost => [(p.accent, t!("agent-usage-cost")), (p.accent, "")],
    };
    let font = Font::ui(11.5);
    let mut right = head.right();
    for (color, name) in keys.into_iter().rev() {
        if name.is_empty() {
            continue;
        }
        let width = frame.measure(font, name).ceil();
        let rect = Rect::new(right - width, head.y, width, head.h);
        frame.rect_clipped(
            Rect::new(rect.x - 13.0, head.y + 7.0, 8.0, 8.0),
            2.0,
            color,
            clip,
        );
        label(frame, rect, name, font, p.text_muted, Align::Right, clip);
        right = rect.x - 28.0;
    }
    let text = t!("agent-usage-trend");
    if frame.measure(Font::ui(13.0).bold(), text) <= right - head.x {
        label(
            frame,
            head,
            text,
            Font::ui(13.0).bold(),
            p.text,
            Align::Left,
            clip,
        );
    }
}

/// 【Winc Agent】【趋势读数】按指标 trend、时段合计 v、可用宽度 width 和计数格式 format 返回当前时段的详细读数。
fn reading(trend: Trend, v: Totals, width: f32, format: TokenFormat) -> String {
    let short = width < 300.0;
    let count = if short { compact } else { grouped };
    let tokens = format.formatter(short);
    match trend {
        Trend::Tokens => {
            let mut text = format!(
                "{} {}    {} {}",
                t!("agent-usage-input"),
                tokens(v.input),
                t!("agent-usage-output"),
                tokens(v.output)
            );
            if width > 420.0 {
                text.push_str(&format!(
                    "    {} {}",
                    t!("agent-usage-calls"),
                    count(v.calls)
                ));
            }
            text
        }
        Trend::Cache => {
            let (read, write) = if width < 250.0 {
                (t!("agent-usage-read-short"), t!("agent-usage-write-short"))
            } else {
                (t!("agent-usage-read"), t!("agent-usage-write"))
            };
            format!(
                "{read} {}   {write} {}   {}",
                tokens(v.read),
                tokens(v.write),
                v.hit_rate()
            )
        }
        Trend::Calls => format!(
            "{} {}    {} Token",
            t!("agent-usage-calls"),
            count(v.calls),
            tokens(v.tokens())
        ),
        Trend::Cost if v.priced == 0 => t!("agent-usage-no-price").to_owned(),
        Trend::Cost => format!(
            "{}    {}  {} / {}",
            v.cost(),
            t!("agent-usage-coverage"),
            count(v.priced),
            count(v.calls)
        ),
    }
}
