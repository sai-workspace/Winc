//! `/goal` 长程自治目标设置、预算调控与启停状态管理弹窗。

use cpui_render::{Frame, Rect};
use winc_agent::acp::ThreadGoalStatus;

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_check_option, field_box, ui_text_small,
};

#[allow(clippy::too_many_arguments)]
fn draw_goal_field_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    y: f32,
    lbl: &str,
    ph: &str,
    tf: &mut crate::field::TextField,
    idx: usize,
    focused_field: usize,
) -> f32 {
    let p = std::sync::Arc::clone(&app.palette);
    ui_text_small(frame, app, body.x, Rect::new(body.x, y, body.w, 18.0), lbl, p.text_muted, body);
    let r = Rect::new(body.x, y + 19.0, body.w, 28.0);
    let is_focus = app.focus == Focus::AgentModal && focused_field == idx;
    field_box(app, frame, r, p.popup_bg, is_focus, false);
    let caret = draw_bar_field(app, frame, r.inset(8.0, 0.0), tf, ph, is_focus);
    if is_focus {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(r, AgentHit::GoalField(idx as u8));
    r.bottom() + 8.0
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "长程自治目标控制台 (/goal)");
    let p = std::sync::Arc::clone(&app.palette);
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let body = Rect::new(
        card.x + 16.0,
        top_y,
        (card.w - 32.0).max(120.0),
        (card.bottom() - top_y - 14.0).max(80.0),
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    let has_goal = app.agent.current_goal.is_some();
    let goal_status = app.agent.current_goal.as_ref().map(|g| g.status);

    if let AgentModal::Goal(g) = &mut modal {
        let mut y = body.y;
        let ff = g.focused_field;
        y = draw_goal_field_row(
            app,
            frame,
            body,
            y,
            "自治目标描述 (Objective)",
            "例如：重构鉴权模块并确保全部集成测试通过",
            &mut g.objective,
            0,
            ff,
        );
        y = draw_goal_field_row(
            app,
            frame,
            body,
            y,
            "Token 预算上限（可选，留空不限制）",
            "如 500000",
            &mut g.token_budget,
            1,
            ff,
        );
        y = draw_goal_field_row(
            app,
            frame,
            body,
            y,
            "连续自动轮次上限（可选）",
            "如 12",
            &mut g.max_turns,
            2,
            ff,
        );

        let toggle_r = Rect::new(body.x, y + 2.0, 220.0, 26.0);
        let _ = draw_check_option(app, frame, toggle_r, "空闲时自动延续下一推进轮次", g.auto_continue);
        app.hits.agent.push(toggle_r, AgentHit::GoalAutoToggle);

        if let Some(goal) = &app.agent.current_goal {
            let status_txt = format!(
                "当前状态: {} · 已消耗 {} tokens / {}s",
                goal.status.display_label(),
                goal.tokens_used,
                goal.time_used_seconds
            );
            ui_text_small(
                frame,
                app,
                body.x,
                Rect::new(body.x, toggle_r.bottom() + 6.0, body.w, 18.0),
                &status_txt,
                p.accent,
                body,
            );
        }
    }
    app.agent.modal = Some(modal);

    // 底部按钮行
    let foot_y = body.bottom() - 28.0;
    let start_r = Rect::new(body.right() - 106.0, foot_y, 106.0, 28.0);
    let start_lbl = if has_goal { "更新目标" } else { "设定并启动" };
    draw_action_button(
        app,
        frame,
        start_r,
        start_lbl,
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::GoalStart),
    );
    app.hits.agent.push(start_r, AgentHit::GoalStart);

    if has_goal {
        let clear_r = Rect::new(body.x, foot_y, 88.0, 28.0);
        draw_action_button(
            app,
            frame,
            clear_r,
            "终止目标",
            ButtonRole::Destructive,
            true,
            hover == Some(AgentHit::GoalStop),
        );
        app.hits.agent.push(clear_r, AgentHit::GoalStop);

        let toggle_r = Rect::new(clear_r.right() + 8.0, foot_y, 88.0, 28.0);
        if goal_status == Some(ThreadGoalStatus::Paused) {
            draw_action_button(
                app,
                frame,
                toggle_r,
                "恢复运行",
                ButtonRole::Normal,
                true,
                hover == Some(AgentHit::GoalResume),
            );
            app.hits.agent.push(toggle_r, AgentHit::GoalResume);
        } else {
            draw_action_button(
                app,
                frame,
                toggle_r,
                "暂停",
                ButtonRole::Normal,
                true,
                hover == Some(AgentHit::GoalPause),
            );
            app.hits.agent.push(toggle_r, AgentHit::GoalPause);
        }
    }
}
