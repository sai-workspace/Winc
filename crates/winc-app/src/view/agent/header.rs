//! Agent 面板顶部控制栏绘制（与 Winc 顶栏/终端栏 `BAR_HEIGHT` 高度一致）：
//! - 严格避让左上角收起状态下的侧栏开关按钮与右上角 Windows/Linux 窗口控制按钮；
//! - 胶囊型会话切换器配真实矢量下拉箭头，右侧分组图标按钮配统一分隔细线与校准图标尺寸。

use cpui_render::{Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{BAR_HEIGHT, BUTTON_SMALL, RADIUS_ROW};
use crate::view::{center, draw_button, draw_toggle, ellipsize, ui_text};

/// Agent 面板顶栏高度（逻辑像素，对齐 Winc 标准顶栏 `BAR_HEIGHT`）。
pub(super) const AGENT_HEADER_H: f32 = BAR_HEIGHT;

/// 绘制 Agent 面板顶栏并返回底部纵坐标。
pub(super) fn draw_header(app: &mut App, frame: &mut Frame<'_>, panel: Rect) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let h = AGENT_HEADER_H;
    let bar = Rect::new(panel.x, panel.y, panel.w, h);
    let hover = match app.pointer.hover {
        Hover::Agent(hit) => Some(hit),
        _ => None,
    };

    // 1. 避让左侧悬停侧栏开关与右侧系统窗口按钮
    let mut left_x = bar.x + 12.0;
    if app.layout.sidebar_button.w > 0.0
        && app.layout.sidebar_button.y < bar.bottom()
        && app.layout.sidebar_button.right() > bar.x
    {
        left_x = left_x.max(app.layout.sidebar_button.right() + 6.0);
    }

    let mut right_edge = bar.right() - 10.0;
    if app.layout.controls.w > 0.0
        && app.layout.controls.y < bar.bottom()
        && app.layout.controls.x < bar.right()
        && app.layout.controls.right() > bar.x
    {
        right_edge = right_edge.min(app.layout.controls.x - 8.0);
    }

    let cy = bar.y + h / 2.0;
    let btn_y = (cy - BUTTON_SMALL / 2.0).round();
    let step = BUTTON_SMALL + 3.0;
    let mut cursor_right = right_edge;

    // 2. 面板级视口动作组（关闭 / 最大化 / 自动跟随）
    let close_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if close_rect.x > left_x + 74.0 {
        draw_button(
            frame,
            p,
            close_rect,
            bar,
            hover == Some(AgentHit::HeaderClose),
            false,
        );
        icons::close(frame, center(close_rect), 8.5, p.text_muted, bar);
        app.hits.agent.push(close_rect, AgentHit::HeaderClose);
        cursor_right = close_rect.x - 3.0;
    }

    let max_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if max_rect.x > left_x + 74.0 {
        draw_toggle(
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
    if follow_rect.x > left_x + 96.0 {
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
        cursor_right = follow_rect.x - 6.0;
    }

    // 工具组分隔细线
    if cursor_right - step > left_x + 118.0 {
        let sep = Rect::new(cursor_right, bar.y + 10.0, 1.0, h - 20.0);
        frame.rect(sep, p.separator);
        cursor_right -= 6.0;
    }

    // 3. 高阶会话工具组（审查 / 目标 / 分支树 / 连接向导 / 新建）
    let optional_tools = [
        (AgentHit::HeaderInspector, false),
        (AgentHit::HeaderGoal, app.agent.current_goal.is_some()),
        (AgentHit::HeaderTree, false),
        (AgentHit::HeaderConnect, false),
    ];
    for (hit, active) in optional_tools {
        if cursor_right - step < left_x + 114.0 {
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

    if cursor_right - step >= left_x + 70.0 {
        let new_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
        draw_button(
            frame,
            p,
            new_rect,
            bar,
            hover == Some(AgentHit::HeaderNewThread),
            false,
        );
        icons::plus(frame, center(new_rect), 10.0, p.text_muted, bar);
        app.hits.agent.push(new_rect, AgentHit::HeaderNewThread);
        cursor_right = new_rect.x - 6.0;
    }

    // 4. 左侧会话切换胶囊按钮（柔色圆角描边 + 状态光点 + 矢量下拉箭头；滑入动画窄帧安全避让）
    let avail_pill_w = cursor_right - left_x;
    if avail_pill_w >= 36.0 {
        let title_raw = app
            .agent
            .transcript
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("新对话线程");
        let text_measured = cpui_render::Font::ui(app.fonts.ui);
        let min_pill_w = 86.0_f32.min(avail_pill_w);
        let pill_w = (frame.measure(text_measured, title_raw) + 42.0).clamp(min_pill_w, avail_pill_w);
        let pill = Rect::new(left_x, btn_y, pill_w, BUTTON_SMALL);
        let pill_hovered = hover == Some(AgentHit::HeaderThreadSwitcher);
        let pill_fill = if pill_hovered { p.hover } else { p.group_bg };
        ui::draw_bordered_card(frame, pill, RADIUS_ROW, p.separator, pill_fill, bar);

        let dot_color = if app.agent.permission.is_some() || app.agent.elicitation.is_some() {
            p.warning
        } else if app.agent.busy {
            p.accent
        } else {
            p.git_added
        };
        agent_icons::status_dot(frame, (pill.x + 12.0, cy), 3.0, dot_color, pill);

        let text_x = pill.x + 21.0;
        let max_title_w = (pill.right() - 20.0 - text_x).max(0.0);
        if max_title_w >= 8.0 {
            let title = ellipsize(frame, title_raw, app.fonts.ui, max_title_w);
            ui_text(frame, app, text_x, pill, &title, p.text, pill);
        }
        icons::chevron(
            frame,
            (pill.right() - 10.0, cy + 0.5),
            6.5,
            Direction::Down,
            p.text_dim,
            pill,
        );
        app.hits.agent.push(pill, AgentHit::HeaderThreadSwitcher);
    }

    let line = Rect::new(panel.x, bar.bottom() - 1.0, panel.w, 1.0);
    frame.rect(line, p.separator);
    bar.bottom()
}
