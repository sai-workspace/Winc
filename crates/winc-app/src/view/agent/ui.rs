//! Agent 工作区共享桌面视觉基元（对齐 Winc 原生克制美学与 Cursor / Codex 桌面端层次）。
//!
//! 设计约束：
//! - 默认采用色调层次（surface contrast）与留白划分结构，避免层层套边框造成视觉拥堵；
//! - 仅对真正浮起的容器（输入台、代码块、授权抽屉、弹窗与浮条）施以极细 1px 描边与轻柔投影；
//! - 严禁 Emoji 与左侧异色尖角描边。

use std::time::{SystemTime, UNIX_EPOCH};

use cpui_render::{Color, Font, Frame, Rect};

use crate::app::App;
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::workspace::panel::over;
use crate::view::{truncate_end, ui_text_small};

/// 绘制 1px 极细描边圆角表面（先画外框再向内缩进 1 逻辑像素填底，边缘锐利不虚化）。
pub(super) fn draw_bordered_card(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: f32,
    border: Color,
    fill: Color,
    clip: Rect,
) {
    if rect.w <= 2.0 || rect.h <= 2.0 {
        return;
    }
    frame.rect_clipped(rect, radius, border, clip);
    frame.rect_clipped(rect.inset(1.0, 1.0), (radius - 1.0).max(0.0), fill, clip);
}

/// 绘制带克制投影与 1px 细描边的浮起卡片（用于输入台、浮层与 Toast）。
pub(super) fn draw_elevated_card(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: f32,
    border: Color,
    fill: Color,
    shadow: Color,
    clip: Rect,
) {
    if rect.w <= 4.0 || rect.h <= 4.0 {
        return;
    }
    let covered = frame.covered(rect, radius);
    frame.within(clip, |frame| {
        frame.shadow(rect, radius, 10.0, 2.0, shadow, Some(covered));
    });
    draw_bordered_card(frame, rect, radius, border, fill, clip);
}

/// 生成柔和浮起层底色（深色下微提亮，浅色下保持纯净白纸底色）。
pub(super) fn elevated_surface(p: &Palette) -> Color {
    if p.dark {
        over(p.editor_bg, p.popup_bg.alpha(0.72))
    } else {
        p.popup_bg
    }
}

/// 生成输入台与次级卡片的柔色表面（直接合成主题原生 `group_bg`，保留原校准透明度）。
pub(super) fn soft_surface(p: &Palette) -> Color {
    over(p.editor_bg, p.group_bg)
}

/// 生成极淡细描边色（复用主题原校准 `separator`，避免覆盖原 alpha 造成深黑硬边）。
pub(super) fn hairline(p: &Palette) -> Color {
    p.separator
}

/// 生成带微弱强调色或状态色染色的表面填充色。
pub(super) fn tinted_surface(base: Color, tint: Color, strength: f32) -> Color {
    over(base, tint.alpha(strength))
}

/// 绘制紧凑圆角微胶囊（返回右边缘横坐标），默认无边框，仅在显式传入时绘制细边。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pill_badge(
    app: &App,
    frame: &mut Frame<'_>,
    x: f32,
    cy: f32,
    text: &str,
    bg: Color,
    border: Option<Color>,
    ink: Color,
    clip: Rect,
) -> f32 {
    let w = (frame.measure(Font::ui(app.fonts.ui_small), text) + 12.0).max(20.0);
    let h = 18.0;
    let r = Rect::new(x, (cy - h / 2.0).round(), w, h);
    if let Some(edge) = border {
        draw_bordered_card(frame, r, h / 2.0, edge, bg, clip);
    } else {
        frame.rect_clipped(r, h / 2.0, bg, clip);
    }
    ui_text_small(frame, app, r.x + 6.0, r, text, ink, clip);
    r.right()
}

/// 测量微胶囊宽度（逻辑像素）。
pub(super) fn measure_pill_w(app: &App, frame: &mut Frame<'_>, text: &str) -> f32 {
    (frame.measure(Font::ui(app.fonts.ui_small), text) + 12.0).max(20.0)
}

/// 绘制极细圆角进度条（用于上下文容量占比与 Goal 预算消耗）。
pub(super) fn draw_progress_bar(
    frame: &mut Frame<'_>,
    rect: Rect,
    fraction: f32,
    track: Color,
    fill: Color,
    clip: Rect,
) {
    let radius = rect.h / 2.0;
    frame.rect_clipped(rect, radius, track, clip);
    let f = fraction.clamp(0.0, 1.0);
    if f > 0.0 {
        let fw = (rect.w * f).max(rect.h.min(rect.w));
        let bar = Rect::new(rect.x, rect.y, fw, rect.h);
        frame.rect_clipped(bar, radius, fill, clip);
    }
}

/// 绘制柔和节段小标题（用于线程列表分组与弹窗表单分组）。
pub(super) fn draw_section_label(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    title: &str,
    clip: Rect,
) {
    let p = &*app.palette;
    let label = truncate_end(frame, title, app.fonts.ui_small, rect.w);
    ui_text_small(frame, app, rect.x, rect, &label, p.text_dim, clip);
}

/// 绘制迷你快捷键键帽提示（右对齐于 `right_edge`，采用无重描边柔色底）。
pub(super) fn draw_keycap_pill(
    app: &App,
    frame: &mut Frame<'_>,
    right_edge: f32,
    cy: f32,
    key_text: &str,
    clip: Rect,
) -> f32 {
    let p = &*app.palette;
    let w = frame.measure(Font::ui(app.fonts.ui_small), key_text) + 10.0;
    let h = 17.0;
    let r = Rect::new(right_edge - w, (cy - h / 2.0).round(), w, h);
    frame.rect_clipped(r, RADIUS_ROW - 2.0, p.group_bg, clip);
    ui_text_small(frame, app, r.x + 5.0, r, key_text, p.text_dim, clip);
    r.x
}

/// 将 ISO-8601 UTC 时间字符串（如 `2026-12-06T05:13:15.437Z`）格式化为易读的相对时间或短日期。
pub(super) fn format_short_timestamp(raw: &str) -> String {
    let s = raw.trim();
    let Some((year, month, day, hour, minute, second)) = parse_iso_utc(s) else {
        return s.to_owned();
    };
    let ts_secs = civil_to_unix_secs(year, month, day, hour, minute, second);
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(ts_secs, |d| d.as_secs() as i64);
    let diff = now_secs - ts_secs;
    if (0..60).contains(&diff) {
        return "刚刚".to_owned();
    }
    if (60..3600).contains(&diff) {
        return format!("{} 分钟前", diff / 60);
    }
    if (3600..86400).contains(&diff) {
        return format!("{} 小时前", diff / 3600);
    }
    if (86400..172_800).contains(&diff) {
        return "昨天".to_owned();
    }
    if (172_800..604_800).contains(&diff) {
        return format!("{} 天前", diff / 86400);
    }
    format!("{month:02}-{day:02}")
}

fn parse_iso_utc(s: &str) -> Option<(i32, u32, u32, u32, u32, u32)> {
    let bytes = s.as_bytes();
    if bytes.len() < 19 || bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return None;
    }
    let y: i32 = s.get(0..4)?.parse().ok()?;
    let m: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..10)?.parse().ok()?;
    let hh: u32 = s.get(11..13)?.parse().ok()?;
    let mm: u32 = s.get(14..16)?.parse().ok()?;
    let ss: u32 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    Some((y, m, d, hh, mm, ss))
}

fn civil_to_unix_secs(year: i32, month: u32, day: u32, hour: u32, min: u32, sec: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    days * 86_400 + i64::from(hour) * 3600 + i64::from(min) * 60 + i64::from(sec)
}
