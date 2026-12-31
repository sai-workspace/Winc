//! 【Winc Agent】【目标面板】展示执行进度、目标草稿与独立的会话持续模式。

use cpui_render::{Frame, Rect};
use winc_agent::kernel::goal::display;

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{AgentFocus, App, Focus, Hover};
use crate::field::TextField;
use crate::icons;
use crate::view::agent::goal_status as status;
use crate::view::{draw_bar_field, draw_button, draw_ui_area, field_box, wrap_area_field};

/// 【Winc Agent】【目标输入】在 app 的 frame 中按 r、idx 和焦点 focused 绘制 field，正文支持多行和输入法。
fn input(
    app: &mut App,
    frame: &mut Frame<'_>,
    r: Rect,
    field: &mut TextField,
    idx: u8,
    focused: usize,
) {
    let active = app.focus == Focus::Agent(AgentFocus::Modal) && focused == idx as usize;
    field_box(app, frame, r, app.palette.popup_bg, active, false);
    let inner = r.inset(8.0, 0.0);
    let caret = if idx == 0 {
        let area = inner.inset(0.0, 4.0);
        let wrap = wrap_area_field(app, frame, area.w, field, active);
        draw_ui_area(
            app,
            frame,
            area,
            field,
            wrap,
            "描述要实现的结果与验收条件",
            active,
        )
    } else {
        let hint = if idx == 1 { "例如 500k" } else { "例如 12" };
        draw_bar_field(app, frame, inner, field, hint, active)
    };
    if active {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(r, AgentHit::GoalField(idx));
}

/// 【Winc Agent】【开关】按 app 的主题在 frame 的 r 内绘制 checked 状态和 label，命中区域绑定 hit。
fn checkbox(
    app: &mut App,
    frame: &mut Frame<'_>,
    r: Rect,
    hit: AgentHit,
    label: &str,
    checked: bool,
) {
    let p = &*app.palette;
    draw_button(
        frame,
        p,
        r,
        r,
        app.pointer.hover == Hover::Agent(hit),
        false,
    );
    icons::checkbox(
        frame,
        (r.x + 9.0, r.y + r.h * 0.5),
        checked.then_some(true),
        p.accent,
        p.text_dim.alpha(0.65),
        p.text_on_accent,
        r,
    );
    status::line(
        app,
        frame,
        Rect::new(r.x + 21.0, r.y, r.w - 21.0, r.h),
        label,
        p.text,
    );
    app.hits.agent.push(r, hit);
}

/// 【Winc Agent】【替换确认】在 app 的 frame 上对照现有目标和 next，操作限制在 body 内，默认保留原目标。
fn confirm(app: &mut App, frame: &mut Frame<'_>, body: Rect, next: &str) {
    let p = &*app.palette;
    let Some(old) = &app.agent.current_goal else {
        return;
    };
    let row = |y| Rect::new(body.x, body.y + y, body.w, 21.0);
    status::line(
        app,
        frame,
        row(0.0),
        "替换后将停止原目标，新目标单独统计用量。",
        p.warning,
    );
    let room = ((body.h - 105.0) * 0.5).floor();
    for (i, (label, text)) in [("当前目标", old.objective.as_str()), ("新目标", next)]
        .into_iter()
        .enumerate()
    {
        let y = 28.0 + i as f32 * (room + 20.0);
        status::line(app, frame, row(y), label, p.text_muted);
        let text: String = text.chars().take(512).collect();
        let lines =
            crate::view::agent::markdown::wrap_text_lines(frame, &text, app.fonts.ui_small, body.w);
        for (n, line) in lines.iter().take((room / 20.0) as usize).enumerate() {
            status::line(app, frame, row(y + 20.0 + n as f32 * 20.0), line, p.text);
        }
    }
    status::actions(
        app,
        frame,
        Rect::new(body.x, body.bottom() - 28.0, body.w, 28.0),
        &[
            (AgentHit::GoalConfirm, "确认替换"),
            (AgentHit::GoalBack, "返回编辑"),
        ],
    );
}

/// 【Winc Agent】【目标面板】在 app 当前 frame 的 card 中绘制表单，矮窗口优先保留输入和操作区域。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let Some(AgentModal::Goal(g)) = &app.agent.modal else {
        return;
    };
    let stale = !g.matches(&app.agent);
    let title = if stale {
        "目标已变更"
    } else if g.confirming {
        "替换未完成的目标？"
    } else if g.replace {
        "新建目标"
    } else {
        "管理目标"
    };
    let top = draw_modal_header(app, frame, card, title);
    let body = Rect::new(
        card.x + 18.0,
        top,
        card.w - 36.0,
        card.bottom() - top - 12.0,
    );
    let p = app.palette.clone();
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    let AgentModal::Goal(g) = &mut modal else {
        unreachable!()
    };
    if g.confirming && !stale {
        confirm(app, frame, body, g.objective.text());
        app.agent.modal = Some(modal);
        return;
    }

    // 1. 【Winc Agent】【目标进度】编辑时显示当前进度，计费快照不改写输入
    let row = |y, h| Rect::new(body.x, y, body.w, h);
    let mut y = body.y;
    let roomy = body.h >= if g.replace { 235.0 } else { 295.0 };
    let goal = app
        .agent
        .current_goal
        .as_ref()
        .filter(|_| !g.replace && !stale);
    let current = goal.map(|v| v.status);
    if stale {
        status::line(
            app,
            frame,
            row(y, 20.0),
            "目标已变更，请重新打开面板",
            p.warning,
        );
        y += 24.0;
    } else if let Some(goal) = goal
        && body.h >= 195.0
    {
        let h = if roomy && goal.token_budget.is_some() {
            32.0
        } else {
            20.0
        };
        status::summary(app, frame, row(y, h), goal);
        y += h + 5.0;
        if roomy {
            status::line(
                app,
                frame,
                row(y, 19.0),
                &status::rounds(goal),
                p.text_muted,
            );
            status::line(
                app,
                frame,
                row(y + 19.0, 19.0),
                display::hint(goal, false),
                p.text_muted,
            );
            y += 46.0;
        }
    }

    // 2. 【Winc Agent】【草稿输入】预留底部操作行，剩余高度分配给可滚动正文
    let foot = row(body.bottom() - 28.0, 28.0);
    let option_y = foot.y - if roomy { 54.0 } else { 30.0 };
    let fields_y = option_y - 54.0;
    if fields_y - y >= 57.0 {
        status::line(
            app,
            frame,
            row(y, 18.0),
            "目标描述 · Shift+Enter 换行",
            p.text_muted,
        );
        y += 20.0;
    }
    let height = (fields_y - y - 6.0).max(28.0);
    input(
        app,
        frame,
        row(y, height),
        &mut g.objective,
        0,
        g.focused_field,
    );
    let half = (body.w - 12.0) * 0.5;
    let narrow = body.w < 345.0;
    let labels = if narrow {
        ["Token 预算", "连续轮次上限"]
    } else {
        ["Token 预算 · 可选", "连续自动轮次上限 · 可选"]
    };
    for (idx, field) in [&mut g.token_budget, &mut g.max_turns]
        .into_iter()
        .enumerate()
    {
        let x = body.x + idx as f32 * (half + 12.0);
        status::line(
            app,
            frame,
            Rect::new(x, fields_y, half, 18.0),
            labels[idx],
            p.text_muted,
        );
        input(
            app,
            frame,
            Rect::new(x, fields_y + 20.0, half, 28.0),
            field,
            idx as u8 + 1,
            g.focused_field,
        );
    }

    // 3. 【Winc Agent】【持续模式】新目标是否立即执行与本会话后续任务的默认行为分开控制
    if !stale {
        if g.replace {
            checkbox(
                app,
                frame,
                Rect::new(body.x, option_y, half, 24.0),
                AgentHit::GoalAutoToggle,
                "立即开始",
                g.auto_continue,
            );
        }
        let x = if g.replace {
            body.x + half + 12.0
        } else {
            body.x
        };
        checkbox(
            app,
            frame,
            Rect::new(x, option_y, half, 24.0),
            AgentHit::GoalPersistent,
            "会话持续模式",
            status::persistent_on(app),
        );
        if roomy {
            status::line(
                app,
                frame,
                row(option_y + 24.0, 19.0),
                "持续模式为后续普通任务自动建立目标。关闭不会停止当前目标。",
                p.text_muted,
            );
        }
    }
    let mut buttons = Vec::new();
    if stale {
        buttons.push((AgentHit::ModalClose, "关闭"));
    } else {
        if let Some(s) = current {
            buttons.push((AgentHit::GoalStop, "清除"));
            buttons.extend(status::toggle(s));
            buttons.push((AgentHit::GoalNew, "新建"));
        }
        let label = if current.is_some_and(|s| s.is_terminal()) {
            "更新并继续"
        } else if !g.replace {
            "保存"
        } else if app
            .agent
            .current_goal
            .as_ref()
            .is_some_and(|g| g.status != winc_agent::acp::ThreadGoalStatus::Complete)
        {
            "下一步"
        } else if g.auto_continue {
            "开始"
        } else {
            "保存为暂停"
        };
        buttons.push((AgentHit::GoalStart, label));
    }
    status::actions(app, frame, foot, &buttons);
    app.agent.modal = Some(modal);
}
