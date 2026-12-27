//! 【上下文压缩】【桌面分割线】沿用当前主题，在时间线正文列居中标记压缩位置。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::ui;
use crate::app::App;
use crate::view::{truncate_end, ui_text_small};

pub(super) const ROW_HEIGHT: f32 = 22.0;

/// 【上下文压缩】【绘制分割线】按 app 的主题和字号在 frame 的 rect 内绘制一行，限制在 clip 内，无返回值。
pub(super) fn draw(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    // 1. 按实际字体宽度居中，窄窗口给两侧横线保留空间
    let clip = rect.intersect(clip);
    let label = truncate_end(
        frame,
        t!("agent-context-compacted"),
        app.fonts.ui_small,
        (rect.w - 32.0).max(0.0),
    );
    let width = frame.measure(Font::ui(app.fonts.ui_small), &label);
    let x = (rect.x + (rect.w - width) / 2.0).round();
    let y = (rect.y + rect.h / 2.0).round();

    // 2. 使用与过程折叠条一致的细线，不登记点击区域
    let color = ui::soft_divider(&app.palette);
    for (left, right) in [(rect.x, x - 10.0), (x + width + 10.0, rect.right())] {
        if right > left {
            frame.rect_clipped(Rect::new(left, y, right - left, 1.0), 0.0, color, clip);
        }
    }
    ui_text_small(frame, app, x, rect, &label, app.palette.text_muted, clip);
}
