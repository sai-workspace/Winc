//! `/goal` 长程自治目标设置、预算进度可视化与启停控制弹窗。

use cpui_render::{Frame, Rect};
use winc_agent::acp::ThreadGoalStatus;

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, field_box, ui_text_small,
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
    ui_text_small(
        frame,
        app,
        body.x,
        Rect::new(body.x, y, body.w, 17.0),
        lbl,
        p.text_muted,
        body,
    );
    let r = Rect::new(body.x, y + 18.0, body.w, 28.0);
    let is_focus = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && focused_field == idx;
    field_box(app, frame, r, p.popup_bg, is_focus, false);
    let caret = draw_bar_field(app, frame, r.inset(8.0, 0.0), tf, ph, is_focus);
    if is_focus {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(r, AgentHit::GoalField(idx as u8));
    r.bottom() + 10.0
}

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "长程自治目标控制台 (/goal)");
    let p = std::sync::Arc::clone(&app.palette);
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(120.0),
        (card.bottom() - top_y - 16.0).max(80.0),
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
            "目标描述 (Objective)",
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
            "Token 预算上限（可选，留空表示不限制）",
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

        let toggle_r = Rect::new(body.x, y, 224.0, 28.0);
        draw_button(
            frame,
            &p,
            toggle_r,
            body,
            hover == Some(AgentHit::GoalAutoToggle),
            false,
        );
        icons::checkbox(
            frame,
            (toggle_r.x + 10.0, toggle_r.y + 14.0),
            g.auto_continue.then_some(true),
            p.accent,
            p.text_dim.alpha(0.65),
            p.text_on_accent,
            toggle_r,
        );
        ui_text_small(
            frame,
            app,
            toggle_r.x + 22.0,
            toggle_r,
            "空闲时自动延续下一推进轮次",
            p.text,
            toggle_r,
        );
        app.hits.agent.push(toggle_r, AgentHit::GoalAutoToggle);

        if let Some(goal) = &app.agent.current_goal {
            let status_card = Rect::new(body.x, toggle_r.bottom() + 8.0, body.w, 42.0);
            ui::draw_bordered_card(
                frame,
                status_card,
                ui::RADIUS_SURFACE - 2.0,
                ui::hairline(&p),
                ui::soft_surface(&p),
                body,
            );
            let scy = status_card.y + 13.0;
            let bx = ui::draw_pill_badge(
                app,
                frame,
                status_card.x + 10.0,
                scy,
                goal.status.display_label(),
                ui::elevated_surface(&p),
                Some(ui::soft_divider(&p)),
                p.accent,
                status_card,
            );
            let txt = format!(
                "已消耗 {} tokens · {}s",
                goal.tokens_used, goal.time_used_seconds
            );
            ui_text_small(
                frame,
                app,
                bx + 8.0,
                Rect::new(bx + 8.0, status_card.y + 4.0, (status_card.right() - bx - 16.0).max(20.0), 18.0),
                &txt,
                p.text_muted,
                status_card,
            );
            if let Some(budget) = goal.token_budget.filter(|&b| b > 0) {
                let frac = (goal.tokens_used as f32 / budget as f32).clamp(0.0, 1.0);
                let fill = if frac >= 0.85 { p.warning } else { p.accent };
                let bar = Rect::new(status_card.x + 10.0, status_card.bottom() - 10.0, status_card.w - 20.0, 4.0);
                ui::draw_progress_bar(frame, bar, frac, ui::hairline(&p), fill, status_card);
            }
        }
    }
    app.agent.modal = Some(modal);

    let foot_y = body.bottom() - 30.0;
    let start_lbl = if has_goal { "更新目标" } else { "设定并启动" };
    let toggle_lbl = if goal_status == Some(ThreadGoalStatus::Paused) {
        "恢复运行"
    } else {
        "暂停"
    };
    let foot_nat = if has_goal {
        vec![
            ui::action_button_w(app, frame, "终止目标", 84.0),
            ui::action_button_w(app, frame, toggle_lbl, 72.0),
            ui::action_button_w(app, frame, start_lbl, 96.0),
        ]
    } else {
        vec![ui::action_button_w(app, frame, start_lbl, 104.0)]
    };
    let foot_ws = ui::fit_inline_button_widths(&foot_nat, body.w, 8.0, false);
    let start_w = *foot_ws.last().unwrap_or(&110.0);
    let start_r = Rect::new(body.right() - start_w, foot_y, start_w, 30.0);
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
        let clear_r = Rect::new(body.x, foot_y, foot_ws[0], 30.0);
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

        let toggle_r = Rect::new(clear_r.right() + 8.0, foot_y, foot_ws[1], 30.0);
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
