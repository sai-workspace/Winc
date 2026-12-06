//! Agent 工作区共享桌面视觉基元（对齐 Winc / Cursor / Codex 桌面端细节规范）。
//!
//! 统一提供柔和投影浮卡、1px 细描边圆角表面、微胶囊标签、紧凑进度条与键帽提示，
//! 严禁在界面中出现 Emoji 或左侧异色尖角描边。

use cpui_render::{Color, Font, Frame, Rect};

use crate::app::App;
use crate::theme::RADIUS_ROW;
use crate::view::workspace::panel::over;
use crate::view::{truncate_end, ui_text_small};

/// 绘制 1px 细描边圆角卡片：先画描边色外框，再向内缩进 1 逻辑像素填充内底色，边缘锐利不虚化。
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

/// 绘制带柔和投影与 1px 描边的浮起卡片（用于悬浮输入区、引导卡与抽屉容器）。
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
        frame.shadow(rect, radius, 12.0, 3.0, shadow, Some(covered));
    });
    draw_bordered_card(frame, rect, radius, border, fill, clip);
}

/// 生成贴近卡片底色的柔和提升层底色，避免深浅两套主题下出现突兀色块。
pub(super) fn elevated_surface(p: &crate::theme::Palette) -> Color {
    if p.dark {
        over(p.editor_bg, p.popup_bg.alpha(0.65))
    } else {
        p.popup_bg
    }
}

/// 生成带微弱强调色或状态色染色的胶囊填充底色。
pub(super) fn tinted_surface(base: Color, tint: Color, strength: f32) -> Color {
    over(base, tint.alpha(strength))
}

/// 绘制圆角胶囊徽标（返回绘制完成的右边缘横坐标），支持左侧附带描边轮廓。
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

/// 测量徽标宽度（逻辑像素）。
pub(super) fn measure_pill_w(app: &App, frame: &mut Frame<'_>, text: &str) -> f32 {
    (frame.measure(Font::ui(app.fonts.ui_small), text) + 12.0).max(20.0)
}

/// 绘制胶囊形状横向进度条（用于上下文占用比与 Goal 预算消耗）。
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

/// 绘制精炼小写/柔和节段标题行（用于线程列表分区标题与弹窗分组小标题）。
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

/// 绘制迷你快捷键键帽提示胶囊（如 `Enter` / `Esc`），右对齐于 `right_edge`。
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
    draw_bordered_card(frame, r, RADIUS_ROW - 2.0, p.separator, p.group_bg, clip);
    ui_text_small(frame, app, r.x + 5.0, r, key_text, p.text_muted, clip);
    r.x
}
