//! 【Winc Agent】【用量明细】供应商卡片、四项关键指标及按模型分组的表格。

use winc_agent::usage_stats::{compact, grouped};

use super::{Align, Font, Frame, Palette, Rect, Report, Totals, label, ui};
use crate::view::agent::model_logo::draw_provider_cube_glyph;

/// 【Winc Agent】【供应商用量】在 frame 的 area 内按 cols 列展示 report 供应商用量，使用主题 p 并限制在 clip 内，无返回值。
pub(super) fn providers(
    frame: &mut Frame<'_>,
    p: &Palette,
    area: Rect,
    report: &Report,
    cols: usize,
    clip: Rect,
) {
    let step = (area.w + 8.0) / cols as f32;
    for (i, group) in report.providers.iter().enumerate() {
        let y = area.y + (i / cols) as f32 * 70.0;
        if y > clip.bottom() {
            break;
        }
        if y + 62.0 < clip.y {
            continue;
        }
        let r = Rect::new(area.x + (i % cols) as f32 * step, y, step - 8.0, 62.0);
        ui::draw_bordered_card(
            frame,
            r,
            9.0,
            ui::hairline(p),
            ui::tinted_surface(p.popup_bg, p.text, 0.025),
            clip,
        );
        let left = r.x + 12.0;
        let width = r.w - 24.0;
        draw_provider_cube_glyph(frame, (left + 6.0, r.y + 18.0), p.text_muted, clip);
        label(
            frame,
            Rect::new(left + 19.0, r.y + 7.0, width - 19.0, 22.0),
            &group.provider,
            Font::ui(13.0).bold(),
            p.text,
            Align::Left,
            clip,
        );
        let cost = group.totals.cost();
        let font = Font::ui(13.0).bold();
        let cost_w = frame.measure(font, &cost).ceil().min(width * 0.52) + 1.0;
        let summary = format!("{} Token", compact(group.totals.tokens()));
        label(
            frame,
            Rect::new(left, r.y + 32.0, width - cost_w - 6.0, 20.0),
            &summary,
            Font::ui(12.0),
            p.text_muted,
            Align::Left,
            clip,
        );
        label(
            frame,
            Rect::new(left + width - cost_w, r.y + 32.0, cost_w, 20.0),
            &cost,
            font,
            p.text,
            Align::Right,
            clip,
        );
    }
}

/// 【Winc Agent】【关键指标】在 frame 的 area 内绘制用量 v，按主题 p 和 clip 限制分栏及可见范围，无返回值。
pub(super) fn metrics(frame: &mut Frame<'_>, p: &Palette, area: Rect, v: Totals, clip: Rect) {
    let cols = if area.w >= 620.0 { 4 } else { 2 };
    let cell_w = area.w / cols as f32;
    let cell_h = area.h / (4 / cols) as f32;
    let space = if cell_w < 155.0 { 9.0 } else { 14.0 };
    let measures = [
        (
            compact(v.tokens()),
            "TOKEN",
            format!("输入 {} · 输出 {}", compact(v.input), compact(v.output)),
        ),
        (
            compact(v.read),
            "缓存读取",
            format!("命中率 {}", v.hit_rate()),
        ),
        (compact(v.reasoning), "推理", "计入输出".into()),
        (
            grouped(v.calls),
            "次调用",
            format!("缓存写入 {}", compact(v.write)),
        ),
    ];
    ui::draw_bordered_card(
        frame,
        area,
        10.0,
        ui::hairline(p),
        ui::tinted_surface(p.popup_bg, p.text, 0.025),
        clip,
    );
    for (i, (value, name, detail)) in measures.into_iter().enumerate() {
        let x = area.x + (i % cols) as f32 * cell_w;
        let y = area.y + (i / cols) as f32 * cell_h;
        if i % cols != 0 {
            frame.rect_clipped(
                Rect::new(x.round(), y + 1.0, 1.0, cell_h - 2.0),
                0.0,
                ui::soft_divider(p),
                clip,
            );
        }
        if i == cols {
            frame.rect_clipped(
                Rect::new(x + 1.0, y, area.w - 2.0, 1.0),
                0.0,
                ui::soft_divider(p),
                clip,
            );
        }
        let row = |dy, h| Rect::new(x + space, y + dy, cell_w - 2.0 * space, h);
        label(
            frame,
            row(8.0, 26.0),
            &value,
            Font::ui(19.5).bold(),
            p.text,
            Align::Left,
            clip,
        );
        label(
            frame,
            row(35.0, 17.0),
            name,
            Font::ui(11.5).bold(),
            p.text_muted,
            Align::Left,
            clip,
        );
        label(
            frame,
            row(53.0, 18.0),
            &detail,
            Font::ui(if cell_w < 165.0 { 10.5 } else { 11.5 }),
            p.text_muted,
            Align::Left,
            clip,
        );
    }
}

/// 【Winc Agent】【行高度】根据表格宽度 width 返回普通行或双行明细所需高度。
pub(super) fn row_height(width: f32) -> f32 {
    if width >= 560.0 { 30.0 } else { 46.0 }
}

/// 【Winc Agent】【模型明细】按主题 p 在 frame 的 area 中绘制 report，跳过 clip 外行，无返回值。
pub(super) fn models(frame: &mut Frame<'_>, p: &Palette, area: Rect, report: &Report, clip: Rect) {
    // 1. 窄窗将供应商放到第二行，并保留总 Token、调用与估算费用
    let wide = area.w >= 560.0;
    let columns: &[(&str, f32)] = if wide {
        &[
            ("模型 / 供应商", 0.32),
            ("调用", 0.1),
            ("输入", 0.15),
            ("输出", 0.13),
            ("缓存读取", 0.16),
            ("估算费用", 0.14),
        ]
    } else {
        &[
            ("模型", 0.4),
            ("调用", 0.14),
            ("Token", 0.21),
            ("估算", 0.25),
        ]
    };
    let row_h = row_height(area.w);
    let mut y = area.y;
    let mut x = area.x;
    for (i, (heading, frac)) in columns.iter().enumerate() {
        let w = area.w * frac;
        label(
            frame,
            Rect::new(x + 4.0, y, w - 8.0, 27.0),
            heading,
            Font::ui(11.5),
            p.text_muted,
            if i == 0 { Align::Left } else { Align::Right },
            clip,
        );
        x += w;
    }
    y += 28.0;
    frame.rect_clipped(
        Rect::new(area.x, y, area.w, 1.0),
        0.0,
        ui::soft_divider(p),
        clip,
    );
    // 2. 每列独立裁剪，防止长名称覆盖金额或调用次数
    for group in &report.models {
        if y >= clip.bottom() {
            break;
        }
        if y + row_h <= clip.y {
            y += row_h;
            continue;
        }
        let v = group.totals;
        let first = if wide {
            format!("{} / {}", group.model, group.provider)
        } else {
            group.model.clone()
        };
        let values = if wide {
            vec![
                first,
                grouped(v.calls),
                grouped(v.input),
                grouped(v.output),
                grouped(v.read),
                v.cost(),
            ]
        } else {
            vec![first, compact(v.calls), compact(v.tokens()), v.cost()]
        };
        x = area.x;
        for (i, ((_, frac), value)) in columns.iter().zip(values).enumerate() {
            let w = area.w * frac;
            let col = Rect::new(x + 4.0, y, w - 8.0, row_h);
            let font = Font::ui(12.0);
            if i == 0 {
                if wide {
                    label(frame, col, &value, font, p.text, Align::Left, clip);
                } else {
                    label(
                        frame,
                        Rect::new(col.x, y + 3.0, col.w, 21.0),
                        &value,
                        font,
                        p.text,
                        Align::Left,
                        clip,
                    );
                    label(
                        frame,
                        Rect::new(col.x, y + 23.0, col.w, 18.0),
                        &group.provider,
                        Font::ui(11.0),
                        p.text_muted,
                        Align::Left,
                        clip,
                    );
                }
            } else {
                let cell_font = if frame.measure(font, &value) > col.w {
                    Font::ui(10.5)
                } else {
                    font
                };
                label(frame, col, &value, cell_font, p.text, Align::Right, clip);
            }
            x += w;
        }
        y += row_h;
    }
}
