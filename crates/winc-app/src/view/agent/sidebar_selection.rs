//! 【Winc Agent】【侧栏多选工具条】在会话多选态下展示已选数量、批量删除与取消入口。

use cpui_render::{Color, Font, Frame, Rect};

use super::ui;
use crate::app::App;
use crate::app::agent::AgentHit;
use crate::view::ui_text_small;
use winc_i18n::t;
use winc_theme::RADIUS_ROW;

/// 多选工具条高度（逻辑像素）。
pub(super) const SELECTION_BAR_H: f32 = 28.0;

/// 绘制侧栏多选操作条，返回下方对话列表新的起始纵坐标。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 侧栏可用总矩形
/// - `top_y`: 工具条起始纵坐标
/// - `surface`: 当前侧栏底色
/// - `hover`: 当前悬停命中控件
///
/// 返回:
/// - 工具条底部留白后的列表起始纵坐标
pub(super) fn draw_selection_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    top_y: f32,
    surface: Color,
    hover: Option<AgentHit>,
) -> f32 {
    let count = app.sidebar_selected_session_count();
    if count == 0 || area.bottom() - top_y < SELECTION_BAR_H + 40.0 {
        return top_y;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let bar = Rect::new(
        area.x + 10.0,
        top_y,
        (area.w - 20.0).max(20.0),
        SELECTION_BAR_H,
    );
    // 1. 【Winc Agent】【侧栏多选】使用强调淡底标识当前处于批量管理态
    frame.rect_clipped(bar, RADIUS_ROW, ui::tinted_surface(surface, p.accent, 0.14), area);
    let cy = bar.y + bar.h / 2.0;
    let font = Font::ui(app.fonts.ui_small);

    // 2. 右侧先绘制「取消」，再绘制「删除」按钮并登记命中区域
    let btn_h = 20.0;
    let btn_y = (cy - btn_h / 2.0).round();
    let cancel_lbl = t!("agent-session-cancel-selection");
    let cancel_w = frame.measure(font, cancel_lbl) + 14.0;
    let cancel_r = Rect::new(bar.right() - 4.0 - cancel_w, btn_y, cancel_w, btn_h);
    let cancel_hov = hover == Some(AgentHit::SidebarClearSelection);
    if cancel_hov {
        frame.rect_clipped(cancel_r, RADIUS_ROW, p.hover, bar);
    }
    ui_text_small(
        frame,
        app,
        cancel_r.x + 7.0,
        cancel_r,
        cancel_lbl,
        if cancel_hov { p.text } else { p.text_dim },
        bar,
    );
    app.hits.agent.push(cancel_r, AgentHit::SidebarClearSelection);

    let del_lbl = t!("agent-session-delete-selected");
    let del_w = frame.measure(font, del_lbl) + 14.0;
    let del_r = Rect::new(cancel_r.x - 4.0 - del_w, btn_y, del_w, btn_h);
    let del_hov = hover == Some(AgentHit::SidebarDeleteSelected);
    let del_bg = ui::tinted_surface(surface, p.error, if del_hov { 0.24 } else { 0.10 });
    frame.rect_clipped(del_r, RADIUS_ROW, del_bg, bar);
    ui_text_small(
        frame,
        app,
        del_r.x + 7.0,
        del_r,
        del_lbl,
        p.error,
        bar,
    );
    app.hits.agent.push(del_r, AgentHit::SidebarDeleteSelected);

    // 3. 左侧剩余空间展示已选数量
    let count_lbl = t!("agent-session-selected-count", count = count);
    let count_room = Rect::new(
        bar.x + 10.0,
        bar.y,
        (del_r.x - bar.x - 16.0).max(10.0),
        bar.h,
    );
    ui_text_small(frame, app, bar.x + 10.0, bar, &count_lbl, p.text_dim, count_room);
    top_y + SELECTION_BAR_H + 6.0
}
