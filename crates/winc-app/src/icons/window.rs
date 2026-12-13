//! 窗口、面板与菜单的线条图标。

use super::*;

/// 窗框类图标（侧栏开关、终端面板、分栏等）的外形宽度（逻辑像素）。
pub(super) const FRAME: f32 = SIDEBAR_WIDTH - 1.5;

/// 返回窗框类图标取整后的中心：外框的边线落在固定的像素位置上，左右、上下的留白对称。
fn frame_center((cx, cy): (f32, f32)) -> (f32, f32) {
    let half = SIDEBAR_WIDTH / 2.0;
    ((cx - half).round() + half, (cy - 7.0).round() + 7.0)
}

/// 绘制侧栏开关图标，16×14：线条风格，一个圆角窗框，左侧一道短竖线表示侧栏。
///
/// `open` 为 `true`（侧栏显示）时竖线自上而下贯通，把窗框分成左右两栏；为 `false` 时竖线只剩中
/// 间一段。
///
/// 高度取 14 逻辑像素，与窗口按钮、`files`、`search` 图标的高度一致；该值为偶数，坐标取整后
/// 正好以 `cy` 为中心。
pub fn sidebar(frame: &mut Frame<'_>, center: (f32, f32), open: bool, color: Color, clip: Rect) {
    let icon = if open {
        Icon::Sidebar
    } else {
        Icon::SidebarCollapsed
    };
    let center = frame_center(center);
    draw(frame, icon, center, FRAME, STROKE, color, clip);
}

/// 绘制「在对话框中打开」图标，约 13×11，与侧栏标题行上的「刷新」「全部折叠」等同高、同笔宽、
/// 同样只用线条：一个圆角窗口，正中浮着一张小卡片，表示浮在窗口上的对话框。与 [`panel`]（窗口
/// 底部隔出一条，表示放到底部面板）是一对。
pub fn float_window(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (icon, extent) = (Icon::FloatingWindow, 13.0);
    draw(frame, icon, center, extent, RING_STROKE, color, clip);
}

/// 绘制终端面板位置按钮的图标：与侧栏开关尺寸相同的圆角框；`right` 为 `true` 时在右侧隔出一
/// 栏，否则在下方隔出一条。
///
/// 调用方传入的是切换后的位置，图标表示按下后终端面板将放置的位置。
pub fn panel(frame: &mut Frame<'_>, center: (f32, f32), right: bool, color: Color, clip: Rect) {
    let icon = if right {
        Icon::PanelRight
    } else {
        Icon::PanelBottom
    };
    let center = frame_center(center);
    draw(frame, icon, center, FRAME, STROKE, color, clip);
}

/// 绘制「移到编辑器标签」图标：与 [`panel`] 相同的圆角框和隔出的面板，一个箭头从面板的分隔线
/// 指向框中其余的部分，表示终端从面板移到编辑区。`right` 为 `true` 时面板在右侧，箭头朝左；
/// 否则面板在下方，箭头朝上。
pub fn to_editor(frame: &mut Frame<'_>, center: (f32, f32), right: bool, color: Color, clip: Rect) {
    let icon = if right {
        Icon::PanelRightToEditor
    } else {
        Icon::PanelBottomToEditor
    };
    let center = frame_center(center);
    draw(frame, icon, center, FRAME, STROKE, color, clip);
}

/// 绘制「分栏」图标：与侧栏开关尺寸相同的圆角框，中央一道竖线分成左右两半（左侧为代码，右侧
/// 为预览）。
pub fn split(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let icon = Icon::SplitView;
    let center = frame_center(center);
    draw(frame, icon, center, FRAME, STROKE, color, clip);
}

/// 绘制「单栏」图标：与 [`split`] 尺寸相同的圆角框，中间一道横线分成上下两半（上面是改之前，
/// 下面是改之后）。
pub fn single_column(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let icon = Icon::SingleColumn;
    let center = frame_center(center);
    draw(frame, icon, center, FRAME, STROKE, color, clip);
}

/// 按缩放倍数 `k` 绘制分栏图标，用于出现与消失的动画：`rows` 为真时是上下分栏（与
/// [`single_column`] 同一图形），否则是 [`split`]。
///
/// 线宽不变，坐标不取整；`k` 不小于 1 时绘制原尺寸图标。
pub fn split_scaled(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    k: f32,
    rows: bool,
    color: Color,
    clip: Rect,
) {
    if k >= 1.0 {
        let draw_full = if rows { single_column } else { split };
        return draw_full(frame, center, color, clip);
    }
    let icon = if rows {
        Icon::SingleColumn
    } else {
        Icon::SplitView
    };
    draw(frame, icon, center, FRAME * k, STROKE, color, clip);
}

/// 绘制菜单项中的线条图标 `icon`：外形和笔宽与终端图标相同。
pub fn menu(frame: &mut Frame<'_>, icon: LineIcon, center: (f32, f32), color: Color, clip: Rect) {
    let (center, size) = (frame_center(center), grid(FRAME));
    let scale = frame.scale();
    let strokes = match icon {
        LineIcon::Set(icon) => shape(&icon.shapes(), Some(icon), center, size, 0.0, STROKE, scale),
        LineIcon::Own(own) => shape(own.shapes(), None, center, size, 0.0, STROKE, scale),
    };
    frame.stroke(strokes.as_slice(), STROKE, color, clip);
}

/// 绘制终端图标：与侧栏开关尺寸相同的圆角框，内部为提示符 `>_`。
pub fn terminal(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let icon = Icon::Terminal;
    let center = frame_center(center);
    draw(frame, icon, center, FRAME, STROKE, color, clip);
}

/// 绘制连接远端主机的图标：与终端图标同宽的上下两个圆角机箱，各有一道短线表示指示灯。
///
/// 用于状态栏，位于终端图标的左边，线宽和外框的宽度与它一致。
pub fn remote(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let icon = Icon::Server;
    let center = frame_center(center);
    draw(frame, icon, center, FRAME, STROKE, color, clip);
}
