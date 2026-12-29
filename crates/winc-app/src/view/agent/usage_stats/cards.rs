//! 【Winc Agent】【用量总览】用同一组指标展示全期合计并选择趋势图口径。

use super::*;

/// 【Winc Agent】【总览高度】按可用宽度 width 返回四列、双列或单列的总高度。
pub(super) fn height(width: f32) -> f32 {
    let rows = 4 / columns(width);
    rows as f32 * 94.0 - 8.0
}

/// 【Winc Agent】【总览列数】按正文宽度 width 返回每行最多展示的指标数。
fn columns(width: f32) -> usize {
    if width >= 656.0 {
        4
    } else if width >= 260.0 {
        2
    } else {
        1
    }
}

/// 【Winc Agent】【用量总览】按合计值 v、趋势 trend 和计数格式 format 在 frame 的 area 内绘制指标，向 app 登记 clip 内的热区，无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    v: Totals,
    trend: Trend,
    format: TokenFormat,
    clip: Rect,
) {
    if area.bottom() <= clip.y {
        return;
    }
    let palette = app.palette.clone();
    let p = &*palette;
    let cols = columns(area.w);
    let step = (area.w + 8.0) / cols as f32;
    // 1. 【Winc Agent】【计价说明】费用仅覆盖存在价格的请求，缓存与推理不重复累加到总量
    let pricing = if v.priced == 0 {
        t!("agent-usage-no-price").to_owned()
    } else if v.priced < v.calls {
        t!("agent-usage-unpriced", count = grouped(v.calls - v.priced))
    } else {
        t!("agent-usage-priced", count = grouped(v.priced))
    };
    let tokens = format.formatter(true);
    let input = format!("{} {}", t!("agent-usage-input"), tokens(v.input));
    let output = format!("{} {}", t!("agent-usage-output"), tokens(v.output));
    let pair = format!("{input}   {output}");
    let pad = if step - 8.0 < 162.0 { 9.0 } else { 13.0 };
    let content_w = step - 8.0 - 2.0 * pad;
    let caption = Font::ui(11.5);
    let stacked = frame.measure(caption, &pair) > content_w;
    let metrics = [
        (
            Trend::Tokens,
            t!("agent-usage-tokens"),
            tokens(v.tokens()),
            if stacked { input } else { pair },
        ),
        (
            Trend::Calls,
            t!("agent-usage-calls"),
            grouped(v.calls),
            t!(
                "agent-usage-average",
                count = tokens(v.tokens().div_ceil(v.calls))
            ),
        ),
        (
            Trend::Cache,
            t!("agent-usage-cache"),
            tokens(v.read.saturating_add(v.write)),
            format!("{}  {}", t!("agent-usage-hit"), v.hit_rate()),
        ),
        (Trend::Cost, t!("agent-usage-cost"), v.cost(), pricing),
    ];
    // 2. 【Winc Agent】【趋势切换】选中项使用主题强调色，鼠标悬停只影响当前指标背景
    for (i, (metric, name, value, detail)) in metrics.into_iter().enumerate() {
        let rect = Rect::new(
            area.x + (i % cols) as f32 * step,
            area.y + (i / cols) as f32 * 94.0,
            step - 8.0,
            86.0,
        );
        let active = trend == metric;
        let hovered = hit(app, UsageAction::Trend(metric), rect, clip);
        let surface = ui::elevated_surface(p);
        let fill = if active {
            ui::tinted_surface(surface, p.accent, if p.dark { 0.10 } else { 0.044 })
        } else if hovered {
            ui::hover_over(surface, p)
        } else {
            surface
        };
        let line = if active {
            ui::tinted_surface(surface, p.accent, 0.60)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(frame, rect, 9.0, line, fill, clip);
        let row = |dy, h| Rect::new(rect.x + pad, rect.y + dy, content_w, h);
        let lift = if stacked && i < cols { 5.0 } else { 0.0 };
        let ink = if active { p.accent } else { p.text_muted };
        label(
            frame,
            row(8.0 - lift * 0.6, 18.0),
            name,
            Font::ui(12.0),
            ink,
            Align::Left,
            clip,
        );
        let font = Font::ui(19.0).bold();
        let number = if frame.measure(font, &value) > content_w {
            Font::ui(15.0).bold()
        } else {
            font
        };
        label(
            frame,
            row(26.0 - lift, 29.0),
            &value,
            number,
            p.text,
            Align::Left,
            clip,
        );
        // 3. 【Winc Agent】【窄栏读数】输入和输出放不下时分行排版，保持同一行卡片的总量对齐
        let split = stacked && metric == Trend::Tokens;
        label(
            frame,
            if split {
                row(49.0, 15.0)
            } else {
                row(57.0, 19.0)
            },
            &detail,
            caption,
            p.text_muted,
            Align::Left,
            clip,
        );
        if split {
            label(
                frame,
                row(64.0, 15.0),
                &output,
                caption,
                p.text_muted,
                Align::Left,
                clip,
            );
        }
    }
}
