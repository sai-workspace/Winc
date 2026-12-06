//! Agent 面板极简顶栏（对齐 Winc 原生 `BAR_HEIGHT` 与 Cursor / Codex 克制顶栏设计）：
//! - 左侧无重边框会话标题（悬停才显现柔色背景），窄停靠下也保留充足标题阅读空间；
//! - 右侧收敛为「新建 / 宽屏双栏 / 关闭」3 枚静谧主动作，仅在宽屏双栏下按需展开高阶工具图标；
//! - 严格避让左上角收起侧栏按钮与右上角 Windows / Linux 系统窗口按钮，滑入动画窄帧零越界。

use cpui_render::{Font, Frame, Rect};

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

    // 1. 避让左侧悬停侧栏开关与右侧系统窗口控制按钮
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

    // 2. 右侧 3 枚静谧核心按钮：关闭 / 宽屏双栏切换 / 新建对话
    let close_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if close_rect.x > left_x + 48.0 {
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
    if max_rect.x > left_x + 76.0 {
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

    let new_rect = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
    if new_rect.x > left_x + 104.0 {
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

    // 3. 仅在宽屏工作区（剩余宽度充裕时）静默展开高阶工具图标，窄侧栏保持极致干净
    if cursor_right - left_x >= 480.0 {
        let sep = Rect::new(cursor_right, bar.y + 11.0, 1.0, h - 22.0);
        frame.rect(sep, ui::hairline(p));
        cursor_right -= 6.0;

        let wide_tools = [
            (AgentHit::HeaderInspector, false),
            (AgentHit::HeaderGoal, app.agent.current_goal.is_some()),
            (AgentHit::HeaderTree, false),
            (AgentHit::HeaderConnect, false),
        ];
        for (hit, active) in wide_tools {
            if cursor_right - step < left_x + 180.0 {
                break;
            }
            let r = Rect::new(cursor_right - BUTTON_SMALL, btn_y, BUTTON_SMALL, BUTTON_SMALL);
            draw_toggle(frame, p, r, bar, hover == Some(hit), active);
            let color = if active { p.accent } else { p.text_dim };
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
        cursor_right -= 4.0;
    }

    // 4. 左侧无框静谧会话标题切换器（悬停才浮现柔色圆角背景，绝不把标题挤成「新…程」）
    let avail_w = cursor_right - left_x;
    if avail_w >= 44.0 {
        let title_raw = app
            .agent
            .transcript
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("新对话");
        let show_status_dot = app.agent.busy
            || app.agent.permission.is_some()
            || app.agent.elicitation.is_some();
        let lead = if show_status_dot { 18.0 } else { 6.0 };
        let measured = frame.measure(Font::ui(app.fonts.ui), title_raw) + lead + 22.0;
        let min_w = 56.0_f32.min(avail_w);
        let pill_w = measured.clamp(min_w, avail_w);
        let pill = Rect::new(left_x - 4.0, btn_y, pill_w, BUTTON_SMALL);

        if hover == Some(AgentHit::HeaderThreadSwitcher) {
            frame.rect_clipped(pill, RADIUS_ROW, p.hover, bar);
        }

        if show_status_dot {
            let dot_color = if app.agent.permission.is_some() || app.agent.elicitation.is_some() {
                p.warning
            } else {
                p.accent
            };
            agent_icons::status_dot(frame, (pill.x + 10.0, cy), 2.8, dot_color, pill);
        }

        let text_x = pill.x + lead;
        let max_title_w = (pill.right() - 18.0 - text_x).max(0.0);
        if max_title_w >= 8.0 {
            let title = ellipsize(frame, title_raw, app.fonts.ui, max_title_w);
            ui_text(frame, app, text_x, pill, &title, p.text, pill);
        }
        icons::chevron(
            frame,
            (pill.right() - 9.0, cy + 0.5),
            6.0,
            Direction::Down,
            p.text_dim,
            pill,
        );
        app.hits.agent.push(pill, AgentHit::HeaderThreadSwitcher);
    }

    let line = Rect::new(panel.x, bar.bottom() - 1.0, panel.w, 1.0);
    frame.rect(line, ui::hairline(p));
    bar.bottom()
}
