//! Agent 工作区专用轻量矢量图标与状态几何绘制。
//!
//! 全模块禁止使用 Emoji，全部采用与 Winc 一致的 `cpui_render` 细线矢量路径与圆角色块。

use cpui_render::{Color, Frame, Rect, Stroke};

/// 通用线性图标笔宽（逻辑像素）。
const STROKE: f32 = 1.3;

/// 绘制发送箭头的上指线框图标（Enter / Send 按钮）。
pub(super) fn send_arrow(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx, cy + 4.5, cx, cy - 4.5),
        Stroke::Line(cx - 3.5, cy - 1.0, cx, cy - 4.5),
        Stroke::Line(cx + 3.5, cy - 1.0, cx, cy - 4.5),
    ];
    frame.stroke(&strokes, STROKE + 0.2, color, clip);
}

/// 绘制实心圆角停止方块（Stop 回合按钮）。
pub(super) fn stop_square(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let rect = Rect::new(center.0 - 4.0, center.1 - 4.0, 8.0, 8.0);
    frame.rect_clipped(rect, 2.0, color, clip);
}

/// 绘制极简会话分支树图标（`/tree` 入口）。
pub(super) fn branch_tree(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 3.5, cy - 4.5, cx - 3.5, cy + 4.5),
        Stroke::Line(cx - 3.5, cy, cx + 3.0, cy),
        Stroke::Line(cx + 3.0, cy, cx + 3.0, cy - 3.5),
        Stroke::Line(cx - 3.5, cy + 3.5, cx + 2.5, cy + 3.5),
    ];
    frame.stroke(&strokes, STROKE, color, clip);
}

/// 绘制同心圆环靶标图标（`/goal` 长程目标入口）。
pub(super) fn goal_target(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let outer = Stroke::Arc(cx, cy, 5.2, -std::f32::consts::PI, std::f32::consts::PI);
    frame.stroke(&[outer], STROKE, color, clip);
    let dot = Rect::new(cx - 2.0, cy - 2.0, 4.0, 4.0);
    frame.rect_clipped(dot, 2.0, color, clip);
}

/// 绘制简约眼睛/窗口洞察图标（`/system-prompt` 审查入口）。
pub(super) fn inspector_eye(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 5.5, cy, cx - 2.0, cy - 3.5),
        Stroke::Line(cx - 2.0, cy - 3.5, cx + 2.0, cy - 3.5),
        Stroke::Line(cx + 2.0, cy - 3.5, cx + 5.5, cy),
        Stroke::Line(cx + 5.5, cy, cx + 2.0, cy + 3.5),
        Stroke::Line(cx + 2.0, cy + 3.5, cx - 2.0, cy + 3.5),
        Stroke::Line(cx - 2.0, cy + 3.5, cx - 5.5, cy),
    ];
    frame.stroke(&strokes, STROKE, color, clip);
    let dot = Rect::new(cx - 1.6, cy - 1.6, 3.2, 3.2);
    frame.rect_clipped(dot, 1.6, color, clip);
}

/// 绘制简约接口插头图标（`/connect` 供应商向导入口）。
pub(super) fn plug_connect(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 4.0, cy + 4.0, cx - 1.2, cy + 1.2),
        Stroke::Line(cx + 1.2, cy - 1.2, cx + 4.0, cy - 4.0),
        Stroke::Line(cx - 2.5, cy - 0.5, cx + 0.5, cy - 3.5),
        Stroke::Line(cx - 0.5, cy + 2.5, cx + 2.5, cy - 0.5),
    ];
    frame.stroke(&strokes, STROKE, color, clip);
}

/// 绘制自动滚到底部指示图标（Auto-follow 开关）。
pub(super) fn follow_bottom(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx, cy - 4.5, cx, cy + 2.0),
        Stroke::Line(cx - 3.0, cy - 1.0, cx, cy + 2.0),
        Stroke::Line(cx + 3.0, cy - 1.0, cx, cy + 2.0),
        Stroke::Line(cx - 4.0, cy + 4.5, cx + 4.0, cy + 4.5),
    ];
    frame.stroke(&strokes, STROKE, color, clip);
}

/// 绘制小圆点状态指示器（带柔和光晕外环）。
pub(super) fn status_dot(frame: &mut Frame<'_>, center: (f32, f32), radius: f32, color: Color, clip: Rect) {
    let halo_r = radius + 2.0;
    let halo = Rect::new(center.0 - halo_r, center.1 - halo_r, halo_r * 2.0, halo_r * 2.0);
    frame.rect_clipped(halo, halo_r, color.alpha(color.a * 0.22), clip);
    let d = radius * 2.0;
    let rect = Rect::new(center.0 - radius, center.1 - radius, d, d);
    frame.rect_clipped(rect, radius, color, clip);
}
