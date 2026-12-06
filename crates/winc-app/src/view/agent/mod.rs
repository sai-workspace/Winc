//! Winc 桌面 AI Agent 视图子系统入口。
//!
//! 同时承载 Cursor 风格右侧停靠分栏与 Codex 风格宽屏双栏（左线程栏 + 右主对话区）两种桌面布局模式。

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

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::AGENT_MAXIMIZED_RAIL_W;
use crate::app::App;
use crate::theme::RADIUS_ROW;
use crate::view::{truncate_end, ui_text_small};

/// 绘制右侧 Agent 停靠分栏（含可拖动分隔条与双栏/单栏自适应内容区）。
pub(in crate::view) fn draw_dock(app: &mut App, frame: &mut Frame<'_>) {
    let panel = app.layout.agent;
    if panel.w <= 1.0 || panel.h <= 1.0 {
        return;
    }

    let p = &*app.palette;
    let divider = app.layout.agent_divider;
    if divider.w > 0.0 && divider.h > 0.0 {
        let div_color = if app.agent_divider_active() {
            p.accent
        } else {
            p.border
        };
        frame.rect(divider, div_color);
    }

    let bg = p.editor_bg;
    frame.surface(panel, bg);

    frame.within(panel, |frame| {
        // 1. Codex 桌面版宽屏最大化模式：宽屏（>= 620 逻辑像素）自动切分左侧并行线程导航栏
        let dual_column = app.agent.maximized && panel.w >= 620.0;
        let main_area = if dual_column {
            let rail_w = AGENT_MAXIMIZED_RAIL_W.min((panel.w * 0.28).max(196.0));
            let rail = Rect::new(panel.x, panel.y, rail_w, panel.h);
            sidebar::draw_thread_rail(app, frame, rail, false);
            let sep = Rect::new(rail.right(), panel.y, 1.0, panel.h);
            frame.rect(sep, app.palette.border);
            Rect::new(
                sep.right(),
                panel.y,
                (panel.right() - sep.right()).max(120.0),
                panel.h,
            )
        } else {
            panel
        };

        // 2. 右侧（或主区）自上而下依次排布：控制顶栏 -> 置顶条 -> 滚动时间线 -> 抽屉 -> 输入器
        let header_bottom = header::draw_header(app, frame, main_area);
        let pinned_bottom = pinned::draw_pinned_strips(app, frame, main_area, header_bottom);

        let composer_h = composer::measure_composer_height(app, frame, main_area.w);
        let drawer_h = drawers::measure_drawer_height(app, frame, main_area.w);
        let min_timeline = 48.0;
        let avail_below = (main_area.bottom() - pinned_bottom - min_timeline).max(0.0);
        let used_bottom = (composer_h + drawer_h).min(avail_below.max(composer_h));

        let composer_rect = Rect::new(
            main_area.x,
            (main_area.bottom() - composer_h).max(pinned_bottom),
            main_area.w,
            composer_h.min((main_area.bottom() - pinned_bottom).max(0.0)),
        );
        let drawer_rect = Rect::new(
            main_area.x,
            (composer_rect.y - drawer_h).max(pinned_bottom),
            main_area.w,
            (composer_rect.y - (composer_rect.y - drawer_h).max(pinned_bottom)).max(0.0),
        );
        let _ = used_bottom;

        let timeline_bottom = if drawer_rect.h > 1.0 {
            drawer_rect.y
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
        composer::draw_composer(app, frame, composer_rect);
        composer::draw_completion_popup(app, frame, main_area, composer_rect);

        // 3. 轻提示横幅（4 秒自动淡出，不遮挡操作区）
        if let Some((msg, is_error, at)) = app.agent.toast.as_ref()
            && at.elapsed().as_secs_f32() < 4.0
        {
            draw_panel_toast(app, frame, main_area, composer_rect.y, msg, *is_error);
        }
    });
}

fn draw_panel_toast(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    above_y: f32,
    msg: &str,
    is_error: bool,
) {
    let p = &*app.palette;
    let max_w = (area.w - 36.0).clamp(100.0, 420.0);
    let label = truncate_end(frame, msg, app.fonts.ui_small, max_w - 20.0);
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &label) + 22.0;
    let w = tw.min(max_w);
    let r = Rect::new(
        area.x + (area.w - w) / 2.0,
        (above_y - 34.0).max(area.y + 42.0),
        w,
        26.0,
    );
    let bg = if is_error {
        p.error.alpha(0.92)
    } else {
        p.popup_bg
    };
    let ink = if is_error { p.text_on_accent } else { p.text };
    frame.rect_clipped(r, RADIUS_ROW + 2.0, p.popup_border, area);
    frame.rect_clipped(r.inset(1.0, 1.0), RADIUS_ROW + 1.0, bg, area);
    ui_text_small(frame, app, r.x + 11.0, r, &label, ink, r);
}
