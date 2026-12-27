//! 【Winc Agent】【用量趋势】根据时段绘制输入和输出堆叠柱，悬停或点击后显示对应精确用量。

use winc_agent::usage_stats::{compact, grouped};

use super::{
    AgentHit, Align, App, Font, Frame, Hover, Palette, Rect, Report, UsageAction, label, ui,
};

/// 【Winc Agent】【绘制趋势】按主题 p 在 frame 的 area 绘制 report，用 selected 保留所选柱，向 app 登记 clip 内热区，无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    area: Rect,
    report: &Report,
    selected: Option<usize>,
    clip: Rect,
) {
    if area.y >= clip.bottom() || area.bottom() <= clip.y {
        return;
    }
    let active = match app.pointer.hover {
        Hover::Agent(AgentHit::Usage(UsageAction::Bucket(i))) => Some(i),
        _ => selected,
    };
    let buckets = &report.series;
    let peak = buckets.iter().map(|b| b.totals.tokens()).max().unwrap_or(0);
    let surface = ui::tinted_surface(p.popup_bg, p.text, 0.025);
    let input = ui::tinted_surface(surface, p.accent, if p.dark { 0.42 } else { 0.34 });
    let output = p.accent;
    ui::draw_bordered_card(frame, area, 10.0, ui::hairline(p), surface, clip);
    let inner = area.inset(14.0, 9.0);
    let font = Font::ui(11.5);
    // 1. 选中时用完整数字替换峰值提示，窄屏独占一行
    let selected_bucket = active.and_then(|i| buckets.get(i));
    let compact_head = inner.w < 510.0 && selected_bucket.is_some();
    if !compact_head {
        for (i, (color, text)) in [(input, "输入"), (output, "输出")].into_iter().enumerate() {
            let x = inner.x + i as f32 * 54.0;
            frame.rect_clipped(Rect::new(x, inner.y + 6.0, 9.0, 9.0), 2.0, color, clip);
            label(
                frame,
                Rect::new(x + 14.0, inner.y, 38.0, 21.0),
                text,
                font,
                p.text_muted,
                Align::Left,
                clip,
            );
        }
    }
    let detail = if let Some(b) = selected_bucket {
        let v = b.totals;
        if inner.w < 360.0 {
            format!(
                "{}   入 {}  出 {}",
                b.label,
                grouped(v.input),
                grouped(v.output)
            )
        } else {
            format!(
                "{}    输入 {}    输出 {}    {} 次",
                b.range,
                grouped(v.input),
                grouped(v.output),
                v.calls
            )
        }
    } else {
        format!("峰值  {}", compact(peak))
    };
    let left = if compact_head {
        inner.x
    } else {
        inner.x + 105.0
    };
    label(
        frame,
        Rect::new(left, inner.y, inner.right() - left, 21.0),
        &detail,
        font,
        if selected_bucket.is_some() {
            p.text
        } else {
            p.text_muted
        },
        Align::Right,
        clip,
    );
    // 2. 所有柱共用相同纵轴，零用量保持空白；空时段也可悬停读取
    let plot = Rect::new(inner.x, inner.y + 28.0, inner.w, inner.h - 50.0);
    let slot = plot.w / buckets.len() as f32;
    let bar_w = (slot - (slot * 0.16).clamp(1.5, 6.0)).clamp(1.0, 52.0);
    let scale = plot.h / peak.max(1) as f32;
    for (idx, b) in buckets.iter().enumerate() {
        let x = plot.x + idx as f32 * slot;
        let hit = Rect::new(x, plot.y, slot, plot.h);
        let visible = hit.intersect(clip);
        if visible.h > 0.0 && visible.w > 0.0 {
            app.hits
                .agent
                .push(visible, AgentHit::Usage(UsageAction::Bucket(idx)));
        }
        let highlight = active == Some(idx);
        if highlight {
            frame.rect_clipped(hit, 3.0, ui::tinted_surface(surface, p.accent, 0.11), clip);
        }
        let v = b.totals;
        if v.tokens() == 0 {
            continue;
        }
        let height = (v.tokens() as f32 * scale).clamp(1.0, plot.h);
        let top = plot.bottom() - height;
        let out = if v.output == 0 {
            0.0
        } else {
            (v.output as f32 * scale).max(1.0).min(height)
        };
        let bx = x + (slot - bar_w) / 2.0;
        let color = if highlight {
            ui::tinted_surface(input, p.accent, 0.32)
        } else {
            input
        };
        if height > out {
            frame.rect_clipped(
                Rect::new(bx, top + out, bar_w, height - out),
                0.0,
                color,
                clip,
            );
        }
        if out > 0.0 {
            frame.rect_clipped(Rect::new(bx, top, bar_w, out), 0.0, output, clip);
        }
    }
    frame.rect_clipped(
        Rect::new(plot.x, plot.bottom(), plot.w, 1.0),
        0.0,
        ui::soft_divider(p),
        clip,
    );
    // 3. 限制横轴标记密度，保留首尾日期
    let n = buckets
        .len()
        .min((inner.w / 79.0).floor().clamp(2.0, 7.0) as usize);
    for k in 0..n {
        let i = k * (buckets.len() - 1) / (n - 1).max(1);
        let x = (plot.x + (i as f32 + 0.5) * slot - 21.0).clamp(plot.x, plot.right() - 42.0);
        label(
            frame,
            Rect::new(x, plot.bottom() + 4.0, 42.0, 18.0),
            &buckets[i].label,
            Font::ui(10.5),
            p.text_muted,
            Align::Center,
            clip,
        );
    }
}
