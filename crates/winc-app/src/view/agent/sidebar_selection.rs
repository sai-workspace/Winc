//! 【Winc Agent】【侧栏多选】固定显示已选数量和批量操作，窄栏保留数字和图标。

use super::ui;
use crate::app::App;
use crate::app::agent::AgentHit;
use crate::icons;
use crate::view::{center, draw_button, ui_text_small};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;
use winc_theme::{BUTTON, BUTTON_SMALL, RADIUS_TAB};

/// 【Winc Agent】【多选操作】在 frame 的 area 内从 `top_y` 起按 surface、hover 绘制 app 多选栏，返回下方内容起点。
pub(super) fn draw_selection_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    top_y: f32,
    surface: Color,
    hover: Option<AgentHit>,
) -> f32 {
    let count = app.sidebar_selected_session_count();
    if count == 0 || area.bottom() - top_y < BUTTON + 40.0 {
        return top_y;
    }
    let p = &*app.palette;
    let bar = Rect::new(area.x + 10.0, top_y, area.w - 20.0, BUTTON);
    frame.rect_clipped(
        bar,
        RADIUS_TAB,
        ui::tinted_surface(surface, p.accent, 0.09),
        area,
    );
    let font = Font::ui(app.fonts.ui_small);
    let count_label = t!("agent-session-selected-count", count = count);
    let count_w = frame.measure(font, &count_label);
    let actions = [
        (
            AgentHit::SidebarClearSelection,
            t!("agent-session-cancel-selection"),
        ),
        (
            AgentHit::SidebarDeleteSelected,
            t!("agent-session-delete-selected"),
        ),
    ];
    // 1. 【Winc Agent】【多选布局】两个操作同步收起文字，保证已选数量与操作范围不重叠
    let widths = actions.map(|(_, text)| frame.measure(font, text).ceil() + 14.0);
    let full = widths.iter().sum::<f32>() + count_w + 18.0 <= bar.w;
    let mut right = bar.right() - 2.0;
    for ((hit, text), width) in actions.into_iter().zip(widths) {
        let w = if full { width } else { BUTTON_SMALL };
        let r = Rect::new(right - w, bar.y + 2.0, w, BUTTON_SMALL);
        let hot = hover == Some(hit);
        let delete = hit == AgentHit::SidebarDeleteSelected;
        let ink = if delete {
            p.error
        } else if hot {
            p.text
        } else {
            p.text_muted
        };
        draw_button(frame, p, r, bar, hot, false);
        if full {
            ui_text_small(frame, app, r.x + 7.0, r, text, ink, r);
        } else if delete {
            icons::trash(frame, center(r), ink, r);
        } else {
            icons::close(frame, center(r), 7.5, ink, r);
        }
        app.hits.agent.push(r, hit);
        right = r.x - 2.0;
    }
    // 2. 【Winc Agent】【多选数量】空间不足时只显示数字，保留最右侧操作区域
    let room = Rect::new(bar.x + 8.0, bar.y, (right - bar.x - 10.0).max(0.0), bar.h);
    let text = if count_w > room.w {
        count.to_string()
    } else {
        count_label
    };
    ui_text_small(frame, app, room.x, bar, &text, p.text, room);
    bar.bottom() + 6.0
}
