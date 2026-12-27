//! 【Winc Agent】【轻量矢量图标】工作区专用矢量路径与状态几何绘制。
//!
//! 全模块禁止使用 Emoji，全部采用与 Winc 一致的 `cpui_render` 细线矢量路径与圆角色块。

use cpui_render::{Color, Frame, Rect, Stroke};

/// 通用线性图标笔宽（逻辑像素）。
const STROKE: f32 = 1.3;

/// 【Winc Agent】【Bot 入口】在 frame 的 center 绘制带天线的圆角轮廓，使用 color 和 clip，无返回值。
pub(super) fn bot(frame: &mut Frame<'_>, (x, y): (f32, f32), color: Color, clip: Rect) {
    let face = Rect::new(x - 5.5, y - 3.0, 11.0, 8.5);
    frame.stroke(&Stroke::rounded_rect(face, 2.5), 1.25, color, clip);
    frame.stroke(
        &[
            Stroke::Line(x, y - 5.5, x, y - 3.0),
            Stroke::Line(x - 2.0, y + 0.5, x - 2.0, y + 2.0),
            Stroke::Line(x + 2.0, y + 0.5, x + 2.0, y + 2.0),
        ],
        STROKE,
        color,
        clip,
    );
}

/// 绘制发送箭头的上指线框图标（圆形发送键）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn send_arrow(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx, cy + 4.5, cx, cy - 4.5),
        Stroke::Line(cx - 3.5, cy - 1.0, cx, cy - 4.5),
        Stroke::Line(cx + 3.5, cy - 1.0, cx, cy - 4.5),
    ];
    frame.stroke(&strokes, STROKE + 0.25, color, clip);
}

/// 绘制向下回底箭头图标（悬浮圆形回到底部按钮）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn arrow_down(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx, cy - 4.2, cx, cy + 4.2),
        Stroke::Line(cx - 3.2, cy + 1.0, cx, cy + 4.2),
        Stroke::Line(cx + 3.2, cy + 1.0, cx, cy + 4.2),
    ];
    frame.stroke(&strokes, STROKE + 0.1, color, clip);
}

/// 绘制实心圆角停止方块（停止运行回合按钮）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 填充颜色
/// - `clip`: 裁剪区域
pub(super) fn stop_square(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let rect = Rect::new(center.0 - 4.0, center.1 - 4.0, 8.0, 8.0);
    frame.rect_clipped(rect, 2.0, color, clip);
}

/// 绘制轻量化斜向铅笔编辑图标（用于历史用户消息气泡旁编辑入口）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn pencil_edit(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        // 笔身斜向主框与尖端
        Stroke::Line(cx - 4.2, cy + 4.2, cx - 3.6, cy + 1.2),
        Stroke::Line(cx - 3.6, cy + 1.2, cx + 1.8, cy - 4.2),
        Stroke::Line(cx + 1.8, cy - 4.2, cx + 4.2, cy - 1.8),
        Stroke::Line(cx + 4.2, cy - 1.8, cx - 1.2, cy + 3.6),
        Stroke::Line(cx - 1.2, cy + 3.6, cx - 4.2, cy + 4.2),
        // 笔帽细横杠
        Stroke::Line(cx + 0.4, cy - 2.8, cx + 2.8, cy - 0.4),
    ];
    frame.stroke(&strokes, 1.15, color, clip);
}

/// 绘制新建对话编辑框图标（参考 Synara 侧栏顶部 New thread 图标）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn compose_square(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 4.5, cy - 4.5, cx + 0.5, cy - 4.5),
        Stroke::Line(cx - 4.5, cy - 4.5, cx - 4.5, cy + 4.5),
        Stroke::Line(cx - 4.5, cy + 4.5, cx + 4.5, cy + 4.5),
        Stroke::Line(cx + 4.5, cy + 4.5, cx + 4.5, cy - 0.5),
        Stroke::Line(cx - 0.5, cy + 0.5, cx + 4.8, cy - 4.8),
    ];
    frame.stroke(&strokes, STROKE - 0.1, color, clip);
}

/// 【Winc Agent】【权限图标】在 frame 的 center 处按 color 绘制盾牌，elevated 时添加感叹号，限制在 clip 内，无返回值。
pub(super) fn shield_mode(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    elevated: bool,
    color: Color,
    clip: Rect,
) {
    let (x, y) = center;
    let shield = [
        Stroke::Line(x, y - 5.5, x + 4.7, y - 3.6),
        Stroke::Line(x + 4.7, y - 3.6, x + 4.3, y + 1.5),
        Stroke::Line(x + 4.3, y + 1.5, x + 2.8, y + 3.8),
        Stroke::Line(x + 2.8, y + 3.8, x, y + 5.6),
        Stroke::Line(x, y + 5.6, x - 2.8, y + 3.8),
        Stroke::Line(x - 2.8, y + 3.8, x - 4.3, y + 1.5),
        Stroke::Line(x - 4.3, y + 1.5, x - 4.7, y - 3.6),
        Stroke::Line(x - 4.7, y - 3.6, x, y - 5.5),
    ];
    frame.stroke(&shield, 1.15, color, clip);
    if elevated {
        frame.stroke(&[Stroke::Line(x, y - 2.5, x, y + 0.4), Stroke::Line(x, y + 2.1, x, y + 2.4)], STROKE, color, clip);
    }
}

/// 绘制文件增删 diff 汇总图标（参考 Synara Edited files 卡片左标）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn file_diff_mark(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 4.0, cy - 5.0, cx + 1.5, cy - 5.0),
        Stroke::Line(cx + 1.5, cy - 5.0, cx + 4.0, cy - 2.5),
        Stroke::Line(cx + 4.0, cy - 2.5, cx + 4.0, cy + 5.0),
        Stroke::Line(cx + 4.0, cy + 5.0, cx - 4.0, cy + 5.0),
        Stroke::Line(cx - 4.0, cy + 5.0, cx - 4.0, cy - 5.0),
        Stroke::Line(cx - 1.6, cy - 0.5, cx + 1.6, cy - 0.5),
        Stroke::Line(cx, cy - 2.1, cx, cy + 1.1),
        Stroke::Line(cx - 1.6, cy + 2.8, cx + 1.6, cy + 2.8),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制斜杠命令图标（补全浮窗命令项前缀）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn slash_mark(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [Stroke::Line(cx - 2.5, cy + 4.5, cx + 2.5, cy - 4.5)];
    frame.stroke(&strokes, STROKE, color, clip);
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

/// 绘制简约接口插头图标（`/connect` 供应商向导入口与 MCP 工具卡片）。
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

/// 绘制小圆点状态指示器（带柔和光晕外环）。
pub(super) fn status_dot(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    radius: f32,
    color: Color,
    clip: Rect,
) {
    let halo_r = radius + 2.0;
    let halo = Rect::new(
        center.0 - halo_r,
        center.1 - halo_r,
        halo_r * 2.0,
        halo_r * 2.0,
    );
    frame.rect_clipped(halo, halo_r, color.alpha(color.a * 0.22), clip);
    let d = radius * 2.0;
    let rect = Rect::new(center.0 - radius, center.1 - radius, d, d);
    frame.rect_clipped(rect, radius, color, clip);
}

/// 绘制网络/网页地球图标（`web_fetch` / `web_search` 工具卡）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn globe(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let r = 4.6;
    let strokes = [
        Stroke::Arc(cx, cy, r, -std::f32::consts::PI, std::f32::consts::PI),
        Stroke::Line(cx - r, cy, cx + r, cy),
        Stroke::Line(cx, cy - r, cx, cy + r),
        Stroke::Line(cx - 2.3, cy - 3.9, cx - 2.3, cy + 3.9),
        Stroke::Line(cx + 2.3, cy - 3.9, cx + 2.3, cy + 3.9),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制精简垃圾桶图标（`delete_file` 删除工具卡）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn trash(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 4.4, cy - 3.2, cx + 4.4, cy - 3.2),
        Stroke::Line(cx - 1.8, cy - 4.8, cx + 1.8, cy - 4.8),
        Stroke::Line(cx - 3.2, cy - 3.2, cx - 2.8, cy + 4.5),
        Stroke::Line(cx + 3.2, cy - 3.2, cx + 2.8, cy + 4.5),
        Stroke::Line(cx - 2.8, cy + 4.5, cx + 2.8, cy + 4.5),
        Stroke::Line(cx - 1.0, cy - 1.2, cx - 1.0, cy + 2.6),
        Stroke::Line(cx + 1.0, cy - 1.2, cx + 1.0, cy + 2.6),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制移动/重命名右向箭头图标（`move_file` 工具卡）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn move_arrow(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 4.5, cy - 3.0, cx - 4.5, cy + 3.0),
        Stroke::Line(cx - 2.0, cy, cx + 4.5, cy),
        Stroke::Line(cx + 1.5, cy - 3.0, cx + 4.5, cy),
        Stroke::Line(cx + 1.5, cy + 3.0, cx + 4.5, cy),
    ];
    frame.stroke(&strokes, STROKE - 0.1, color, clip);
}

/// 绘制子代理/工作流协同节点图标（`subagent` / `swarm` / `run_workflow` 工具卡）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn subagent_nodes(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Arc(cx, cy - 3.4, 1.8, -std::f32::consts::PI, std::f32::consts::PI),
        Stroke::Arc(
            cx - 3.4,
            cy + 3.2,
            1.6,
            -std::f32::consts::PI,
            std::f32::consts::PI,
        ),
        Stroke::Arc(
            cx + 3.4,
            cy + 3.2,
            1.6,
            -std::f32::consts::PI,
            std::f32::consts::PI,
        ),
        Stroke::Line(cx, cy - 1.6, cx, cy + 0.4),
        Stroke::Line(cx - 3.4, cy + 0.4, cx + 3.4, cy + 0.4),
        Stroke::Line(cx - 3.4, cy + 0.4, cx - 3.4, cy + 1.6),
        Stroke::Line(cx + 3.4, cy + 0.4, cx + 3.4, cy + 1.6),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制代理提问圆环问号图标（`ask_question` 问答卡）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn question_mark(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Arc(cx, cy, 4.8, -std::f32::consts::PI, std::f32::consts::PI),
        Stroke::Line(cx - 1.2, cy - 1.6, cx - 0.2, cy - 2.4),
        Stroke::Line(cx - 0.2, cy - 2.4, cx + 1.2, cy - 1.8),
        Stroke::Line(cx + 1.2, cy - 1.8, cx + 1.2, cy - 0.6),
        Stroke::Line(cx + 1.2, cy - 0.6, cx, cy + 0.4),
        Stroke::Line(cx, cy + 0.4, cx, cy + 1.2),
        Stroke::Line(cx, cy + 2.3, cx, cy + 2.7),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制技能书页图标（`skill` 工具卡）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn book_skill(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx, cy - 3.8, cx, cy + 4.2),
        Stroke::Line(cx - 4.6, cy - 3.2, cx, cy - 3.8),
        Stroke::Line(cx + 4.6, cy - 3.2, cx, cy - 3.8),
        Stroke::Line(cx - 4.6, cy - 3.2, cx - 4.6, cy + 3.6),
        Stroke::Line(cx + 4.6, cy - 3.2, cx + 4.6, cy + 3.6),
        Stroke::Line(cx - 4.6, cy + 3.6, cx, cy + 4.2),
        Stroke::Line(cx + 4.6, cy + 3.6, cx, cy + 4.2),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制 Jev 审计/能力护栏盾标（`jev_audit` / `jev_route` / `request_capability`）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn shield_audit(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx, cy - 4.8, cx + 4.2, cy - 3.1),
        Stroke::Line(cx + 4.2, cy - 3.1, cx + 3.6, cy + 1.2),
        Stroke::Line(cx + 3.6, cy + 1.2, cx, cy + 4.8),
        Stroke::Line(cx, cy + 4.8, cx - 3.6, cy + 1.2),
        Stroke::Line(cx - 3.6, cy + 1.2, cx - 4.2, cy - 3.1),
        Stroke::Line(cx - 4.2, cy - 3.1, cx, cy - 4.8),
        Stroke::Line(cx - 1.6, cy + 0.1, cx - 0.3, cy + 1.4),
        Stroke::Line(cx - 0.3, cy + 1.4, cx + 2.0, cy - 1.2),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制极简文件夹线框图标（项目目录与侧栏 Projects 分组）。
pub(super) fn folder_outline(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        Stroke::Line(cx - 4.8, cy - 3.6, cx - 1.2, cy - 3.6),
        Stroke::Line(cx - 1.2, cy - 3.6, cx + 0.2, cy - 2.2),
        Stroke::Line(cx + 0.2, cy - 2.2, cx + 4.8, cy - 2.2),
        Stroke::Line(cx + 4.8, cy - 2.2, cx + 4.8, cy + 3.6),
        Stroke::Line(cx + 4.8, cy + 3.6, cx - 4.8, cy + 3.6),
        Stroke::Line(cx - 4.8, cy + 3.6, cx - 4.8, cy - 3.6),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制三档阶梯信号条图标（思考推理强度指示，参考 Synara 输入台右下角）。
pub(super) fn effort_bars(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    level: u8,
    active_col: Color,
    muted_col: Color,
    clip: Rect,
) {
    let (cx, cy) = center;
    let bars = [
        (cx - 3.2, 3.2_f32, level >= 1),
        (cx, 5.4_f32, level >= 2),
        (cx + 3.2, 7.6_f32, level >= 3),
    ];
    for (bx, h, on) in bars {
        let col = if on { active_col } else { muted_col };
        let r = Rect::new(bx - 0.9, cy + 3.8 - h, 1.8, h);
        frame.rect_clipped(r, 0.9, col, clip);
    }
}

/// 绘制左右停靠位置切换图标（外框 + 指示目标停靠侧的窄竖栏）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心坐标
/// - `dock_left`: 当前是否停靠在左侧（绘制反侧高亮指示可切换目标）
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn dock_side(
    frame: &mut Frame<'_>,
    center: (f32, f32),
    dock_left: bool,
    color: Color,
    clip: Rect,
) {
    let (cx, cy) = center;
    let w = 5.4_f32;
    let h = 4.2_f32;
    let div_x = if dock_left { cx + 1.4 } else { cx - 1.4 };
    let strokes = [
        Stroke::Line(cx - w, cy - h, cx + w, cy - h),
        Stroke::Line(cx + w, cy - h, cx + w, cy + h),
        Stroke::Line(cx + w, cy + h, cx - w, cy + h),
        Stroke::Line(cx - w, cy + h, cx - w, cy - h),
        Stroke::Line(div_x, cy - h, div_x, cy + h),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
    let fill_r = if dock_left {
        Rect::new(div_x + 0.6, cy - h + 0.7, (cx + w) - div_x - 1.3, h * 2.0 - 1.4)
    } else {
        Rect::new(cx - w + 0.7, cy - h + 0.7, div_x - (cx - w) - 1.3, h * 2.0 - 1.4)
    };
    frame.rect_clipped(fill_r, 0.6, color.alpha(0.35), clip);
}

/// 绘制恢复显示欢迎/编辑面板的折角文档图标（与左右停靠切换图标视觉区分清晰）。
pub(super) fn editor_pane(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let w = 4.2_f32;
    let h = 5.0_f32;
    let fold = 2.6_f32;
    let strokes = [
        // 文档外轮廓与右上角折页
        Stroke::Line(cx - w, cy - h, cx + w - fold, cy - h),
        Stroke::Line(cx + w - fold, cy - h, cx + w, cy - h + fold),
        Stroke::Line(cx + w, cy - h + fold, cx + w, cy + h),
        Stroke::Line(cx + w, cy + h, cx - w, cy + h),
        Stroke::Line(cx - w, cy + h, cx - w, cy - h),
        Stroke::Line(cx + w - fold, cy - h, cx + w - fold, cy - h + fold),
        Stroke::Line(cx + w - fold, cy - h + fold, cx + w, cy - h + fold),
        // 正文横线
        Stroke::Line(cx - 2.2, cy - 0.2, cx + 2.2, cy - 0.2),
        Stroke::Line(cx - 2.2, cy + 2.3, cx + 1.4, cy + 2.3),
    ];
    frame.stroke(&strokes, STROKE - 0.15, color, clip);
}

/// 绘制回合完成统计前缀双层小方标（对应 `▣`，避免系统字体缺失时渲染为占位方框）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条与实心内块颜色
/// - `clip`: 裁剪区域
pub(super) fn turn_done_box(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let outer = [
        Stroke::Line(cx - 4.0, cy - 4.0, cx + 4.0, cy - 4.0),
        Stroke::Line(cx + 4.0, cy - 4.0, cx + 4.0, cy + 4.0),
        Stroke::Line(cx + 4.0, cy + 4.0, cx - 4.0, cy + 4.0),
        Stroke::Line(cx - 4.0, cy + 4.0, cx - 4.0, cy - 4.0),
    ];
    frame.stroke(&outer, 1.0, color, clip);
    frame.rect_clipped(Rect::new(cx - 1.75, cy - 1.75, 3.5, 3.5), 0.5, color, clip);
}

/// 绘制 Treemap 占比区块视图切换图标（左竖大块 + 右上/右下双小块）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 填充颜色
/// - `clip`: 裁剪区域
pub(super) fn treemap_view(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let left = Rect::new(cx - 5.0, cy - 4.5, 4.4, 9.0);
    let top_right = Rect::new(cx + 0.8, cy - 4.5, 4.2, 4.2);
    let bot_right = Rect::new(cx + 0.8, cy + 0.8, 4.2, 3.7);
    frame.rect_clipped(left, 1.2, color, clip);
    frame.rect_clipped(top_right, 1.2, color, clip);
    frame.rect_clipped(bot_right, 1.2, color, clip);
}

/// 绘制 3×3 单元网格视图切换图标（对应上下文窗口点阵模式按钮）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 填充颜色
/// - `clip`: 裁剪区域
pub(super) fn waffle_grid(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let size = 2.4_f32;
    let step = 3.5_f32;
    let start_x = cx - step - size * 0.5;
    let start_y = cy - step - size * 0.5;
    for row in 0..3 {
        for col in 0..3 {
            let r = Rect::new(
                start_x + col as f32 * step,
                start_y + row as f32 * step,
                size,
                size,
            );
            frame.rect_clipped(r, 0.7, color, clip);
        }
    }
}

/// 绘制 Code Mode 持久 JS 沙箱矢量图标（圆角框内含 `< >` 尖括号，无 Emoji）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn code_sandbox(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        // 外框
        Stroke::Line(cx - 5.0, cy - 4.4, cx + 5.0, cy - 4.4),
        Stroke::Line(cx + 5.0, cy - 4.4, cx + 5.0, cy + 4.4),
        Stroke::Line(cx + 5.0, cy + 4.4, cx - 5.0, cy + 4.4),
        Stroke::Line(cx - 5.0, cy + 4.4, cx - 5.0, cy - 4.4),
        // 左尖括号 `<`
        Stroke::Line(cx - 1.2, cy - 2.1, cx - 3.0, cy),
        Stroke::Line(cx - 3.0, cy, cx - 1.2, cy + 2.1),
        // 右尖括号 `>`
        Stroke::Line(cx + 1.2, cy - 2.1, cx + 3.0, cy),
        Stroke::Line(cx + 3.0, cy, cx + 1.2, cy + 2.1),
    ];
    frame.stroke(&strokes, 1.15, color, clip);
}

/// 绘制右上角外链跳转矢量图标（方框缺口 + 右上指斜箭头，用于网络搜索结果链接悬停提示）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标中心点
/// - `color`: 线条颜色
/// - `clip`: 裁剪区域
pub(super) fn external_link(frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
    let (cx, cy) = center;
    let strokes = [
        // 左侧与底侧开放方框
        Stroke::Line(cx - 0.6, cy - 3.6, cx - 3.8, cy - 3.6),
        Stroke::Line(cx - 3.8, cy - 3.6, cx - 3.8, cy + 3.8),
        Stroke::Line(cx - 3.8, cy + 3.8, cx + 3.6, cy + 3.8),
        Stroke::Line(cx + 3.6, cy + 3.8, cx + 3.6, cy + 0.6),
        // 右上外指斜箭头
        Stroke::Line(cx - 0.6, cy + 0.6, cx + 3.8, cy - 3.8),
        Stroke::Line(cx + 0.8, cy - 3.8, cx + 3.8, cy - 3.8),
        Stroke::Line(cx + 3.8, cy - 3.8, cx + 3.8, cy - 0.8),
    ];
    frame.stroke(&strokes, 1.15, color, clip);
}

/// 【Winc Agent】【统计图标】以 (x,y) 为中心，在 frame 内用 color 绘制三列柱图，限制在 clip 中，无返回值。
pub(super) fn usage_chart(frame: &mut Frame<'_>, (x, y): (f32, f32), color: Color, clip: Rect) {
    for (dx, height) in [(-5.0, 7.0), (0.0, 13.0), (5.0, 10.0)] {
        let bar = Rect::new(
            (x + dx - 1.5).round(),
            (y + 6.0 - height).round(),
            3.0,
            height,
        );
        frame.rect_clipped(bar, 1.0, color, clip);
    }
}
