//! Agent 面板顶部控制栏绘制：
//! - 严格避让左上角收起状态下的侧栏开关按钮与右上角 Windows/Linux 窗口控制按钮；
//! - 提供会话切换胶囊、+新建、/tree、/connect、/goal、/system-prompt、自动跟随与最大化/收起操作。

use cpui_render::{Frame, Rect};

use super::icons as agent_icons;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::BUTTON_SMALL;
use crate::view::{center, draw_button, draw_toggle, ellipsize, ui_text, ui_text_small};

/// Agent 面板顶栏高度（逻辑像素）。
pub(super) const AGENT_HEADER_H: f32 = 34.0;

/// 绘制 Agent 面板顶栏并返回底部纵坐标。
pub(super) fn draw_header(app: &mut App, frame: &mut Frame<'_>, panel: Rect) -> f32 {
    let p = &*app.palette;
    let h = AGENT_HEADER_H;
    let bar = Rect::new(panel.x, panel.y, panel.w, h);
    let hover = match app.pointer.hover {
        Hover::Agent(hit) => Some(hit),
        _ => None,
    };

    // 1. 计算左右可安全排布控件的区间，避免与窗口按钮或悬停侧栏开关重叠
    let mut left_x = bar.x + 10.0;
    if app.layout.sidebar_button.w > 0.0
        && app.layout.sidebar_button.y < bar.bottom()
        && app.layout.sidebar_button.right() > bar.x
    {
        left_x = left_x.max(app.layout.sidebar_button.right() + 6.0);
    }

    let mut right_edge = bar.right() - 8.0;
    if app.layout.controls.w > 0.0
        && app.layout.controls.y < bar.bottom()
        && app.layout.controls.x < bar.right()
        && app.layout.controls.right() > bar.x
    {
        right_edge = right_edge.min(app.layout.controls.x - 6.0);
    }

    // 2. 右侧功能按钮群（从右向左依次排布，保证收窄时至少保留关键开关与线程胶囊）
    let cy = bar.y + h / 2.0;
    let btn_y = (cy - BUTTON_SMALL / 2.0).round();
    let step = BUTTON_SMALL + 3.0;
    let mut cursor_right = right_edge;

    let close_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if close_rect.x > left_x + 70.0 {
        draw_button(
            frame,
            p,
            close_rect,
            bar,
            hover == Some(AgentHit::HeaderClose),
            false,
        );
        icons::close(frame, center(close_rect), 1.0, p.text_muted, bar);
        app.hits.agent.push(close_rect, AgentHit::HeaderClose);
        cursor_right = close_rect.x - 3.0;
    }

    let max_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if max_rect.x > left_x + 70.0 {
        draw_button(
            frame,
            p,
            max_rect,
            bar,
            hover == Some(AgentHit::HeaderMaximize),
            app.agent.maximized,
        );
        let icon_color = if app.agent.maximized { p.accent } else { p.text_muted };
        if app.agent.maximized {
            icons::shrink(frame, center(max_rect), icon_color, bar);
        } else {
            icons::expand(frame, center(max_rect), icon_color, bar);
        }
        app.hits.agent.push(max_rect, AgentHit::HeaderMaximize);
        cursor_right = max_rect.x - 3.0;
    }

    let follow_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if follow_rect.x > left_x + 90.0 {
        draw_toggle(
            frame,
            p,
            follow_rect,
            bar,
            hover == Some(AgentHit::HeaderAutoFollow),
            app.agent.auto_follow,
        );
        let fc = if app.agent.auto_follow { p.accent } else { p.text_muted };
        agent_icons::follow_bottom(frame, center(follow_rect), fc, bar);
        app.hits.agent.push(follow_rect, AgentHit::HeaderAutoFollow);
        cursor_right = follow_rect.x - 3.0;
    }

    // 工具型快捷键组：按宽度富裕程度渐进展示
    let optional_tools = [
        (AgentHit::HeaderInspector, false, false),
        (AgentHit::HeaderGoal, app.agent.current_goal.is_some(), false),
        (AgentHit::HeaderTree, false, false),
        (AgentHit::HeaderConnect, false, app.agent.host.as_ref().is_none_or(|_| false)),
    ];
    for (hit, active, _highlight) in optional_tools {
        if cursor_right - step < left_x + 110.0 {
            break;
        }
        let r = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
        draw_toggle(frame, p, r, bar, hover == Some(hit), active);
        let color = if active { p.accent } else { p.text_muted };
        match hit {
            AgentHit::HeaderInspector => agent_icons::inspector_eye(frame, center(r), color, bar),
            AgentHit::HeaderGoal => agent_icons::goal_target(frame, center(r), color, bar),
            AgentHit::HeaderTree => agent_icons::branch_tree(frame, center(r), color, bar),
            AgentHit::HeaderConnect => agent_icons::plug_connect(frame, center(r), color, bar),
            _ => {}
        }
        app.hits.agent.push(r, hit);
        cursor_right -= step;
    }

    // + 新建对话按钮
    if cursor_right - step >= left_x + 68.0 {
        let new_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
        draw_button(
            frame,
            p,
            new_rect,
            bar,
            hover == Some(AgentHit::HeaderNewThread),
            false,
        );
        icons::plus(frame, center(new_rect), 11.0, p.text_muted, bar);
        app.hits.agent.push(new_rect, AgentHit::HeaderNewThread);
        cursor_right = new_rect.x - 4.0;
    }

    // 3. 左侧会话标题与下拉切换胶囊
    let avail_w = (cursor_right - left_x).max(40.0);
    let title_raw = app
        .agent
        .transcript
        .title
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("新对话");
    let switch_rect = Rect::new(left_x, btn_y, avail_w, BUTTON_SMALL);
    draw_button(
        frame,
        p,
        switch_rect,
        bar,
        hover == Some(AgentHit::HeaderThreadSwitcher),
        false,
    );

    let icon_cx = left_x + 10.0;
    let dot_color = if app.agent.permission.is_some() || app.agent.elicitation.is_some() {
        p.warning
    } else if app.agent.busy {
        p.accent
    } else {
        p.git_added
    };
    agent_icons::status_dot(frame, (icon_cx, cy), 3.0, dot_color, switch_rect);

    let text_x = left_x + 19.0;
    let max_title_w = (switch_rect.right() - 22.0 - text_x).max(16.0);
    let title = ellipsize(frame, title_raw, app.fonts.ui, max_title_w);
    let end_x = ui_text(frame, app, text_x, switch_rect, &title, p.text, switch_rect);
    if end_x + 14.0 <= switch_rect.right() {
        let chev = Rect::new(end_x + 4.0, btn_y, 12.0, BUTTON_SMALL);
        ui_text_small(frame, app, chev.x, chev, "v", p.text_dim, switch_rect);
    }
    app.hits
        .agent
        .push(switch_rect, AgentHit::HeaderThreadSwitcher);

    // 底部分隔细线
    let line = Rect::new(panel.x, bar.bottom() - 1.0, panel.w, 1.0);
    frame.rect(line, p.border);
    bar.bottom()
}
