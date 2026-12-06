//! 【Winc Agent】【桌面视图入口】同时承载右侧停靠分栏与宽屏双栏（左线程栏 + 右主对话区）两种桌面布局模式。

pub(crate) mod composer;
pub(crate) mod drawers;
pub(crate) mod header;
pub(crate) mod icons;
pub(crate) mod markdown;
pub(crate) mod modals;
pub(crate) mod pinned;
pub(crate) mod rows;
pub(crate) mod sidebar;
pub(crate) mod timeline;
pub(crate) mod tool_card;
pub(crate) mod tool_cards;
pub(crate) mod tooltip;
pub(crate) mod ui;

use cpui_render::{Font, Frame, Rect};

use crate::app::App;
use crate::app::agent::AGENT_MAXIMIZED_RAIL_W;
use crate::view::{truncate_end, ui_text_small};

/// 绘制右侧 Agent 停靠分栏（含可拖动分隔条与双栏/单栏自适应内容区）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
pub(in crate::view) fn draw_dock(app: &mut App, frame: &mut Frame<'_>) {
    let panel = app.layout.agent;
    if panel.w <= 1.0 || panel.h <= 1.0 {
        return;
    }

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    // 1. 绘制停靠面板与编辑器之间的可拖动分隔线及激活把手
    let divider = app.layout.agent_divider;
    if divider.w > 0.0 && divider.h > 0.0 {
        let active = app.agent_divider_active();
        let div_color = if active { p.accent } else { p.border };
        frame.rect(divider, div_color);
        if active {
            let grip_h = 32.0f32.min(divider.h * 0.3);
            let grip = Rect::new(
                divider.x - 1.0,
                divider.y + (divider.h - grip_h) / 2.0,
                3.0,
                grip_h,
            );
            frame.rounded(grip, 1.5, p.accent);
        }
    }

    frame.surface(panel, p.editor_bg);

    frame.within(panel, |frame| {
        // 2. 宽屏双栏工作区模式：左侧线程栏采用静谧异色表面 + 1px 清晰边界缝线（参考 Synara 布局层次）
        let dual_column = app.agent.maximized && panel.w >= 620.0;
        let main_area = if dual_column {
            let rail_w = AGENT_MAXIMIZED_RAIL_W.min((panel.w * 0.26).max(216.0));
            let rail = Rect::new(panel.x, panel.y, rail_w, panel.h);
            frame.surface(rail, ui::sidebar_surface(p));
            sidebar::draw_thread_rail(app, frame, rail, false);
            let sep = Rect::new(rail.right(), panel.y, 1.0, panel.h);
            frame.rect(sep, p.border);
            Rect::new(
                sep.right(),
                panel.y,
                (panel.right() - sep.right()).max(140.0),
                panel.h,
            )
        } else {
            panel
        };

        app.hits.agent.main_area = main_area;

        // 3. 右侧主工作区垂直排布：顶栏 -> 置顶摘要条 -> 居中时间线 -> 交互抽屉 -> 排队条 -> 悬浮输入台
        let header_bottom = header::draw_header(app, frame, main_area);
        let pinned_h = pinned::measure_pinned_height(app);
        let pinned_rect = Rect::new(
            main_area.x,
            header_bottom,
            main_area.w,
            pinned_h.min((main_area.bottom() - header_bottom).max(0.0)),
        );
        pinned::draw_pinned_strips(app, frame, pinned_rect);
        let pinned_bottom = pinned_rect.bottom();

        let composer_h = composer::measure_composer_height(app, frame, main_area.w);
        let queue_h = timeline::measure_queue_height(app);
        let drawer_h = drawers::measure_drawer_height(app, frame, main_area.w);
        let min_timeline = 48.0;
        let avail_below = (main_area.bottom() - pinned_bottom - min_timeline).max(0.0);
        let comp_h = composer_h.min((main_area.bottom() - pinned_bottom).max(0.0));
        let q_h = queue_h.min((avail_below - comp_h).max(0.0));
        let draw_h = drawer_h.min((avail_below - comp_h - q_h).max(0.0));

        let composer_rect = Rect::new(
            main_area.x,
            (main_area.bottom() - comp_h).max(pinned_bottom),
            main_area.w,
            comp_h,
        );
        let queue_rect = Rect::new(
            main_area.x,
            (composer_rect.y - q_h).max(pinned_bottom),
            main_area.w,
            q_h,
        );
        let drawer_rect = Rect::new(
            main_area.x,
            (queue_rect.y - draw_h).max(pinned_bottom),
            main_area.w,
            draw_h,
        );

        let timeline_bottom = if drawer_rect.h > 1.0 {
            drawer_rect.y
        } else if queue_rect.h > 1.0 {
            queue_rect.y
        } else {
            composer_rect.y
        };
        let timeline_rect = Rect::new(
            main_area.x,
            pinned_bottom,
            main_area.w,
            (timeline_bottom - pinned_bottom).max(0.0),
        );

        timeline::draw_timeline(app, frame, timeline_rect);
        drawers::draw_drawer(app, frame, drawer_rect);
        timeline::draw_queue_strip(app, frame, queue_rect);
        composer::draw_composer(app, frame, composer_rect);
        composer::draw_completion_popup(app, frame, main_area, composer_rect);

        // 4. 悬浮微提示 Toast（胶囊圆角 + 柔和投影 + 1px 细描边，自动避让抽屉/排队条与圆形回底键）
        if let Some((msg, is_error, at)) = app.agent.toast.as_ref()
            && at.elapsed().as_secs_f32() < 4.0
        {
            let has_jump_btn = !app.agent.auto_follow && app.agent.timeline_max_scroll > 12.0;
            let anchor_y = timeline_rect.bottom() - if has_jump_btn { 36.0 } else { 0.0 };
            draw_panel_toast(app, frame, main_area, anchor_y, msg, *is_error);
        }
    });
}

/// 在输入台正上方绘制柔和胶囊 Toast 反馈。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 主工作区矩形
/// - `above_y`: 悬浮定位基准纵坐标
/// - `msg`: 提示文案
/// - `is_error`: 是否为错误状态
fn draw_panel_toast(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    above_y: f32,
    msg: &str,
    is_error: bool,
) {
    let p = &*app.palette;
    let max_w = (area.w - 40.0).clamp(120.0, 420.0);
    let label = truncate_end(frame, msg, app.fonts.ui_small, max_w - 30.0);
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &label) + 30.0;
    let w = tw.min(max_w);
    let h = 28.0;
    let r = Rect::new(
        (area.x + (area.w - w) / 2.0).round(),
        (above_y - 38.0).max(area.y + 44.0).round(),
        w,
        h,
    );
    let (border, bg, ink) = if is_error {
        (
            p.error.alpha(0.40),
            ui::tinted_surface(p.popup_bg, p.error, 0.08),
            p.error,
        )
    } else {
        (ui::hairline(p), ui::elevated_surface(p), p.text)
    };
    ui::draw_elevated_card(frame, r, h / 2.0, border, bg, p.shadow, area);
    let dot_col = if is_error { p.error } else { p.git_added };
    icons::status_dot(frame, (r.x + 12.0, r.y + r.h / 2.0), 2.8, dot_col, r);
    ui_text_small(frame, app, r.x + 21.0, r, &label, ink, r);
}
