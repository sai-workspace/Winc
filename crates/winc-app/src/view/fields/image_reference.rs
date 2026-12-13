//! 【Winc 输入框】【图片引用】让图标、编号与正文使用同一套宽度。

use super::*;
use cpui_render::Stroke;

/// 【Winc 输入框】【图片引用】按 frame 和 app 的小号字体测量 label，返回含图标的标签宽度。
pub(super) fn width(frame: &mut Frame<'_>, app: &App, label: &str) -> f32 {
    frame
        .measure(Font::ui(app.fonts.ui_small), label.trim_matches(['[', ']']))
        .ceil()
        + 23.0
}

/// 【Winc 输入框】【图片引用】在 frame 的 span 内按 app 字体和 ink 绘制 label，裁剪到 clip，无返回值。
pub(super) fn draw(
    frame: &mut Frame<'_>,
    app: &App,
    span: Rect,
    label: &str,
    ink: Color,
    clip: Rect,
) {
    let x = span.x + 5.0;
    let y = span.y + span.h / 2.0 - 4.0;
    let clip = span.intersect(clip);
    frame.stroke(
        &[
            Stroke::Line(x, y, x + 10.0, y),
            Stroke::Line(x + 10.0, y, x + 10.0, y + 8.0),
            Stroke::Line(x + 10.0, y + 8.0, x, y + 8.0),
            Stroke::Line(x, y + 8.0, x, y),
            Stroke::Line(x + 1.0, y + 7.0, x + 6.0, y + 3.0),
            Stroke::Line(x + 6.0, y + 3.0, x + 9.0, y + 6.0),
        ],
        1.0,
        ink,
        clip,
    );
    frame.rect_clipped(Rect::new(x + 1.7, y + 1.7, 1.9, 1.9), 1.0, ink, clip);
    ui_text_small(
        frame,
        app,
        span.x + 19.0,
        span,
        label.trim_matches(['[', ']']),
        ink,
        clip,
    );
}
