//! 【Winc Agent】【上下文会话趋势底栏】绘制底栏会话路径、请求趋势曲线与悬停请求详情浮层。

use cpui_render::{Color, Font, Frame, Rect, Stroke};

use crate::app::agent::AgentHit;
use crate::app::agent::context_window::{
    ContextWindowModalState, history_point_label,
};
use crate::app::{App, Hover};
use crate::view::agent::ui;
use crate::view::truncate_end;
use winc_theme::Palette;

/// 悬停趋势请求点时生成的即时浮层数据（由 `context_window::draw` 在顶层绘制）。
#[derive(Clone, Debug)]
pub(super) struct HoveredHistoryCallout {
    /// 请求点在曲线上的锚定矩形
    pub(super) anchor: Rect,
    /// 请求下标（从零开始）
    pub(super) index: usize,
    /// 该请求使用的上下文 Token 数
    pub(super) used: u64,
    /// 该请求的上下文窗口上限
    pub(super) window: u64,
}

/// 绘制底栏会话路径元信息与「本会话」蓝色面积折线增长趋势图。
///
/// 参数:
/// - `app`: 应用状态（用于登记请求点命中区与读取悬停状态）
/// - `frame`: 当前渲染帧
/// - `p`: 当前主题调色板
/// - `ctx`: 上下文窗口浮层状态
/// - `rect`: 底栏矩形
/// - `surface`: 外层浮卡底色
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 鼠标悬停在某个请求点时返回对应的悬停浮层数据
pub(super) fn draw_session_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    ctx: &ContextWindowModalState,
    rect: Rect,
    surface: Color,
    clip: Rect,
) -> Option<HoveredHistoryCallout> {
    let snap = &ctx.snapshot;
    frame.rect_clipped(Rect::new(rect.x, rect.y, rect.w, 1.0), 0.0, ui::soft_divider(p), clip);

    let font = Font::ui(11.0);
    let m = frame.metrics(font);

    // 1. 第一行：`Codex › Greeting › #1796417339271`（左）与 `4 轮`（右）
    let row1_y = rect.y + 8.0;
    let base1 = row1_y + m.ascent;
    let turns_s = format!("{} 轮", snap.turn_count);
    let turns_w = frame.measure(font, &turns_s);
    frame.text(font, (rect.right() - turns_w, base1), &turns_s, p.text_dim, clip);

    let crumb_raw = format!(
        "{} › {} › #{}",
        snap.backend_label, snap.session_title, snap.session_short_id
    );
    let crumb_shown = truncate_end(frame, &crumb_raw, 11.0, (rect.w - turns_w - 16.0).max(60.0));
    frame.text(font, (rect.x, base1), &crumb_shown, p.text_dim, clip);

    // 2. 第二行：左「本会话」，中面积折线趋势图，右「N 个请求」
    let row2_y = rect.y + 30.0;
    let row2_h = (rect.bottom() - row2_y).max(18.0);
    let base2 = row2_y + (row2_h - m.ascent - m.descent) / 2.0 + m.ascent;
    frame.text(font, (rect.x, base2), "本会话", p.text_dim, clip);

    let req_s = format!("{} 个请求", snap.request_count);
    let req_w = frame.measure(font, &req_s);
    frame.text(font, (rect.right() - req_w, base2), &req_s, p.text_dim, clip);

    let spark_x = rect.x + frame.measure(font, "本会话") + 14.0;
    let spark_right = rect.right() - req_w - 16.0;
    let spark_w = spark_right - spark_x;
    if spark_w < 30.0 {
        return None;
    }
    let spark_r = Rect::new(spark_x, row2_y + 2.0, spark_w, row2_h - 4.0);
    let line_col = if p.dark { Color::hex(0x60A5FA) } else { Color::hex(0x2563EB) };
    let area_col = line_col.alpha(if p.dark { 0.16 } else { 0.11 });

    // 3. 构造绘制点：没有历史记录时用当前用量兜底，单点仍居中显示
    let real_count = snap.history_points.len();
    let mut points = snap.history_points.clone();
    if points.is_empty() {
        points.push(winc_agent::transcript::ContextHistoryPoint {
            window_tokens: snap.window_tokens,
            used_tokens: snap.used_tokens,
        });
    }
    let peak = points
        .iter()
        .map(|p| p.used_tokens)
        .max()
        .unwrap_or(1)
        .max(1);
    let window = points
        .iter()
        .rev()
        .map(|p| p.window_tokens)
        .find(|&w| w > 0)
        .unwrap_or(snap.window_tokens);
    let top = if window > 0 && peak * 5 > window * 3 {
        peak.max(window)
    } else {
        ((peak as f64) * 1.2).ceil() as u64
    }
    .max(1);
    let n = points.len();
    let pad_top = 3.0_f32;
    let usable_h = (spark_r.h - pad_top - 2.0).max(4.0);

    let mut coords: Vec<(f32, f32)> = Vec::with_capacity(n);
    for (i, point) in points.iter().enumerate() {
        let fx = if n <= 1 {
            0.5
        } else {
            i as f32 / (n - 1) as f32
        };
        let fy = (point.used_tokens as f32 / top as f32).clamp(0.02, 1.0);
        let px = spark_r.x + fx * (spark_r.w - 4.0);
        let py = spark_r.bottom() - 1.0 - fy * usable_h;
        coords.push((px, py));
    }

    // 4. 窗口参考虚线：接近窗口容量时帮助判断剩余空间
    if window > 0 && window <= top {
        let wy = spark_r.bottom() - 1.0 - (window as f32 / top as f32) * usable_h;
        let mut dashes = Vec::new();
        let mut x = spark_r.x;
        while x < spark_r.right() {
            dashes.push(Stroke::Line(x, wy, (x + 4.0).min(spark_r.right()), wy));
            x += 8.0;
        }
        frame.stroke(&dashes, 1.0, p.text_dim.alpha(0.45), clip);
    }

    // 面积填充多边形
    let mut poly = Vec::with_capacity(coords.len() + 2);
    poly.push((coords[0].0, spark_r.bottom()));
    poly.extend_from_slice(&coords);
    poly.push((coords[coords.len() - 1].0, spark_r.bottom()));
    frame.polygon(&poly, area_col, clip);

    // 折线本体
    let mut strokes = Vec::with_capacity(coords.len());
    for pair in coords.windows(2) {
        strokes.push(Stroke::Line(pair[0].0, pair[0].1, pair[1].0, pair[1].1));
    }
    frame.stroke(&strokes, 1.5, line_col, clip);

    // 5. 请求点命中区与悬停态检测：每个点覆盖一个纵向热区，便于鼠标扫过曲线
    let hovered = match app.pointer.hover {
        Hover::Agent(AgentHit::ContextHistoryPoint(index)) if index < real_count => Some(index),
        _ => None,
    };
    if real_count > 0 {
        let hit_w = (spark_r.w / real_count as f32).max(4.0);
        for i in 0..real_count {
            let px = coords.get(i).map_or(spark_r.x, |c| c.0);
            let hx = (px - hit_w * 0.5)
                .clamp(spark_r.x, (spark_r.right() - hit_w).max(spark_r.x));
            let hit_r = Rect::new(hx, spark_r.y, hit_w.min(spark_r.w), spark_r.h);
            app.hits
                .agent
                .push(hit_r.intersect(clip), AgentHit::ContextHistoryPoint(i));
        }
    }

    // 6. 末端空心蓝环标记点；悬停时在对应点绘制实心强调环
    if let Some(index) = hovered {
        if let Some(&(hx, hy)) = coords.get(index) {
            frame.rect_clipped(Rect::new(hx - 3.2, hy - 3.2, 6.4, 6.4), 3.2, surface, clip);
            let ring = Stroke::Arc(hx, hy, 3.4, -std::f32::consts::PI, std::f32::consts::PI);
            frame.stroke(&[ring], 1.8, line_col, clip);
        }
    } else if let Some(&(ex, ey)) = coords.last() {
        frame.rect_clipped(Rect::new(ex - 2.6, ey - 2.6, 5.2, 5.2), 2.6, surface, clip);
        let ring = Stroke::Arc(ex, ey, 2.8, -std::f32::consts::PI, std::f32::consts::PI);
        frame.stroke(&[ring], 1.5, line_col, clip);
    }

    hovered.and_then(|index| {
        let point = snap.history_points.get(index)?;
        let (px, py) = *coords.get(index)?;
        Some(HoveredHistoryCallout {
            anchor: Rect::new(px - 3.0, py - 3.0, 6.0, 6.0),
            index,
            used: point.used_tokens,
            window: if point.window_tokens > 0 {
                point.window_tokens
            } else {
                snap.window_tokens
            },
        })
    })
}

/// 绘制趋势请求点悬停浮层，显示该请求当时的使用量、窗口与占比。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `p`: 当前主题调色板
/// - `callout`: 悬停请求点信息
/// - `bounds`: 浮层卡片边界
///
/// 返回:
/// - 无返回值
pub(super) fn draw_history_hover_callout(
    frame: &mut Frame<'_>,
    p: &Palette,
    callout: &HoveredHistoryCallout,
    bounds: Rect,
) {
    let font = Font::ui(11.5);
    let m = frame.metrics(font);
    let label = history_point_label(callout.index, callout.used, callout.window);
    let text_w = frame.measure(font, &label);
    let pop_w = (text_w + 20.0).clamp(80.0, (bounds.w - 24.0).max(80.0));
    let pop_h = 28.0_f32;
    let pop_x = (callout.anchor.x + (callout.anchor.w - pop_w) * 0.5)
        .clamp(bounds.x + 10.0, (bounds.right() - pop_w - 10.0).max(bounds.x + 10.0))
        .round();
    let below = callout.anchor.bottom() + 6.0;
    let pop_y = if below + pop_h <= bounds.bottom() - 8.0 {
        below.round()
    } else {
        (callout.anchor.y - pop_h - 6.0).max(bounds.y + 8.0).round()
    };
    let pop_r = Rect::new(pop_x, pop_y, pop_w, pop_h);
    let shadow = p.shadow.alpha(if p.dark { 0.48 } else { 0.24 });
    ui::draw_elevated_card(
        frame,
        pop_r,
        7.0,
        ui::soft_divider(p),
        ui::elevated_surface(p),
        shadow,
        bounds,
    );
    let base = pop_r.y + (pop_r.h - m.ascent - m.descent) / 2.0 + m.ascent;
    let shown = truncate_end(frame, &label, 11.5, pop_r.w - 16.0);
    frame.text(font, (pop_r.x + 10.0, base), &shown, p.text, pop_r);
}
