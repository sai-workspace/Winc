//! 【Winc Agent】【多行输入区滚动条、溢出渐隐与展开控件】
//! 专职承接底部对话输入台与历史消息就地编辑卡片共用的长内容视觉优化：
//! 1. 按面板高度自适应计算常态/展开态最大可见行数；
//! 2. 溢出时绘制极细圆角滚动条、顶部/底部柔和渐隐与不遮挡正文的右侧展开/收起图标按钮；
//! 3. 在底部工具栏空闲位展示紧凑行数微标（如 `24 行`）。

use cpui_render::{Color, Font, Frame, Rect};

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::layout::Scrollbar;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::{AREA_LINE, ui_text_small};

/// 多行输入台右侧预留给展开按钮与滚动条的窄轨道宽度（仅在内容溢出或展开态时生效）。
pub(super) const COMPOSER_RAIL_W: f32 = 24.0;
/// 历史消息就地编辑卡片右侧仅预留给细滚动条的窄轨道宽度。
pub(super) const HISTORY_SB_RESERVE: f32 = SCROLLBAR_THUMB + 6.0;

/// 依据 Agent 主工作区高度计算输入台常态与展开态最大可见行数。
///
/// 参数:
/// - `panel_h`: 主工作区可用高度（逻辑像素）
/// - `expanded`: 当前是否处于用户点击切换的临时展开态
///
/// 返回:
/// - `(常态最大行数, 当前生效最大行数)`
pub(super) fn composer_line_limits(panel_h: f32, expanded: bool) -> (usize, usize) {
    let default_cap = if panel_h > 1.0 {
        ((panel_h * 0.24) / AREA_LINE).floor().clamp(5.0, 8.0) as usize
    } else {
        5
    };
    let expanded_cap = if panel_h > 1.0 {
        ((panel_h * 0.48) / AREA_LINE).floor().clamp(10.0, 18.0) as usize
    } else {
        12
    };
    let active_cap = if expanded {
        expanded_cap.max(default_cap)
    } else {
        default_cap
    };
    (default_cap, active_cap)
}

/// 在多行文本区上下边缘叠加极淡背景渐隐（仅在存在上方/下方隐藏行时出现），提供柔和溢出提示。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `area`: 多行文本可视矩形
/// - `surface`: 输入卡片底色
/// - `scroll`: 当前纵向滚动像素偏移
/// - `max_scroll`: 最大可纵向滚动像素偏移
/// - `clip`: 裁剪区域
pub(super) fn draw_area_edge_fades(
    frame: &mut Frame<'_>,
    area: Rect,
    surface: Color,
    scroll: f32,
    max_scroll: f32,
    clip: Rect,
) {
    if max_scroll <= 0.5 || area.h < AREA_LINE * 1.5 {
        return;
    }
    let bands = [(0.0_f32, 2.0_f32, 0.72_f32), (2.0, 2.0, 0.38), (4.0, 2.0, 0.16)];
    if scroll > 1.0 {
        for (off, h, a) in bands {
            let r = Rect::new(area.x, area.y + off, area.w, h);
            frame.rect_clipped(r, 0.0, surface.alpha(a), clip);
        }
    }
    if scroll < max_scroll - 1.0 {
        for (off, h, a) in bands {
            let r = Rect::new(area.x, area.bottom() - off - h, area.w, h);
            frame.rect_clipped(r, 0.0, surface.alpha(a), clip);
        }
    }
}

/// 绘制多行输入区右侧极细圆角滚动条并返回 `(track, thumb, max_scroll)` 供命中与拖拽更新。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `track`: 滚动条轨道矩形
/// - `total_lines`: 折行后的总视觉行数
/// - `visible_h`: 文本可视区高度
/// - `scroll`: 当前滚动偏移
/// - `bar`: 对应的 [`Scrollbar`] 枚举标识
/// - `clip`: 裁剪矩形
///
/// 返回:
/// - `(轨道矩形, 滑块矩形, 最大纵向滚动像素)`；无溢出时返回空矩形与 `0.0`
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_area_scrollbar(
    app: &App,
    frame: &mut Frame<'_>,
    track: Rect,
    total_lines: usize,
    visible_h: f32,
    scroll: f32,
    bar: Scrollbar,
    clip: Rect,
) -> (Rect, Rect, f32) {
    let visible_lines = ((visible_h + 0.01) / AREA_LINE).floor().max(1.0) as usize;
    let max_scroll = total_lines.saturating_sub(visible_lines) as f32 * AREA_LINE;
    if max_scroll <= 0.5 || track.h < 12.0 {
        return (Rect::default(), Rect::default(), 0.0);
    }
    let p = &*app.palette;
    let total_px = total_lines as f32 * AREA_LINE;
    let thumb_h = ((visible_h / total_px) * track.h)
        .clamp(18.0_f32.min(track.h), track.h)
        .round();
    let travel = (track.h - thumb_h).max(0.0);
    let frac = (scroll / max_scroll).clamp(0.0, 1.0);
    let thumb_y = (track.y + travel * frac).round();
    let thumb = Rect::new(track.x.round(), thumb_y, SCROLLBAR_THUMB, thumb_h);
    let active = app.agent_input_scrollbar_active(bar);
    let col = if active { p.scrollbar_active } else { p.scrollbar };
    frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, col, clip);
    (track, thumb, max_scroll)
}

/// 在输入台右侧专用窄轨道内绘制「展开/收起输入高度」图标按钮与下方细滚动条，彻底避免遮挡正文。
///
/// 参数:
/// - `app`: 应用状态（写入按钮与滚动条命中热区）
/// - `frame`: 当前渲染帧
/// - `card`: 输入台内层卡片矩形
/// - `outer_clip`: 外部面板裁剪矩形
/// - `area`: 多行文本可视矩形
/// - `total_lines`: 折行总行数
/// - `default_cap`: 常态最大行数上限
/// - `surface`: 输入卡片背景色
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_composer_overflow_rail(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    outer_clip: Rect,
    area: Rect,
    total_lines: usize,
    default_cap: usize,
    surface: Color,
) {
    let show_rail = total_lines > default_cap || app.agent.composer_expanded;
    let visible_lines = ((area.h + 0.01) / AREA_LINE).floor().max(1.0) as usize;
    let max_scroll = total_lines.saturating_sub(visible_lines) as f32 * AREA_LINE;
    let scroll = app.agent.composer.view.scroll;

    // 1. 先绘制上下边缘柔和渐隐（仅在存在滚动余量时生效）
    draw_area_edge_fades(frame, area, surface, scroll, max_scroll, card);

    if !show_rail {
        return;
    }

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 2. 右侧轨道顶部 20×20 轻量展开/收起按钮（与下方主发送键共享同一竖直中轴线）
    let btn_size = 20.0;
    let send_center_x = card.right() - super::composer_toolbar::SEND_CENTER_INSET;
    let btn_x = (send_center_x - btn_size / 2.0).round();
    let btn_r = Rect::new(btn_x, area.y.round(), btn_size, btn_size);
    let hit = AgentHit::ComposerExpandToggle;
    let hov = hover == Some(hit);
    let expanded = app.agent.composer_expanded;
    if hov {
        frame.rect_clipped(btn_r, 6.0, p.hover, card);
    } else if expanded {
        frame.rect_clipped(btn_r, 6.0, ui::soft_surface(p), card);
    }
    let icon_col = if hov || expanded { p.text } else { p.text_dim };
    let cx = btn_r.x + btn_r.w / 2.0;
    let cy = btn_r.y + btn_r.h / 2.0;
    if expanded {
        // 收起态：上下尖角向中心收拢
        icons::chevron(frame, (cx, cy - 3.0), 4.2, Direction::Down, icon_col, btn_r);
        icons::chevron(frame, (cx, cy + 3.0), 4.2, Direction::Up, icon_col, btn_r);
    } else {
        // 展开态：上下尖角向外舒展
        icons::chevron(frame, (cx, cy - 3.0), 4.2, Direction::Up, icon_col, btn_r);
        icons::chevron(frame, (cx, cy + 3.0), 4.2, Direction::Down, icon_col, btn_r);
    }
    app.hits.agent.push(btn_r.intersect(outer_clip), hit);

    // 3. 按钮下方绘制极细圆角滚动条并登记拖拽热区
    let track_y = btn_r.bottom() + 4.0;
    let track_h = (area.bottom() - track_y - 1.0).max(0.0);
    let track_x = (btn_r.x + (btn_r.w - SCROLLBAR_THUMB) / 2.0).round();
    let track = Rect::new(track_x, track_y, SCROLLBAR_THUMB, track_h);
    let (sb_track, sb_thumb, sb_max) = draw_area_scrollbar(
        app,
        frame,
        track,
        total_lines,
        area.h,
        scroll,
        Scrollbar::AgentComposer,
        card,
    );
    app.hits.agent.composer_scrollbar_track = sb_track;
    app.hits.agent.composer_scrollbar_thumb = sb_thumb;
    app.hits.agent.composer_scroll_max = sb_max;
}

/// 在输入台底部工具栏空闲位绘制紧凑总行数微标（如 `24 行`，窄屏空间不足时自动隐去）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `left_x`: 工具栏左侧空闲起点
/// - `right_x`: 工具栏右侧空闲终点
/// - `tb`: 工具栏行矩形
/// - `total_lines`: 当前折行总行数
/// - `default_cap`: 常态最大行数上限
/// - `clip`: 裁剪区域
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_composer_line_badge(
    app: &App,
    frame: &mut Frame<'_>,
    left_x: f32,
    right_x: f32,
    tb: Rect,
    total_lines: usize,
    default_cap: usize,
    clip: Rect,
) {
    if total_lines <= default_cap {
        return;
    }
    let label = format!("{total_lines} 行");
    let w = frame.measure(Font::ui(app.fonts.ui_small), &label) + 6.0;
    if right_x - left_x < w + 8.0 {
        return;
    }
    let p = &*app.palette;
    let r = Rect::new(left_x + 2.0, tb.y + 2.0, w, 24.0);
    ui_text_small(frame, app, r.x, r, &label, p.text_dim, clip);
}
