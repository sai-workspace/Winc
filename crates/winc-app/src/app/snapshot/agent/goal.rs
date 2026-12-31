//! 【Winc Agent】【目标回归】通过真实会话更新与离屏绘制检查面板、浮层和后台标签。

use super::*;
use winc_agent::acp::{GoalContinuation, SessionUpdate, ThreadGoal, ThreadGoalStatus as Status};
use winc_agent::kernel::goal::persistent;

/// 【Winc Agent】【测试目标】按 status 返回带精确预算和累计轮次的测试快照。
fn goal(status: Status) -> ThreadGoal {
    ThreadGoal {
        goal_id: "goal-1".into(),
        objective: "修复工作区测试，并复核构建产物\n保留原有命令行兼容性".into(),
        status,
        token_budget: Some(500_021),
        tokens_used: 124_000,
        time_used_seconds: 254,
        created_at: 0,
        updated_at: 0,
        wake_at: None,
        wake_reason: None,
        continuation: GoalContinuation {
            round: 14,
            run_turns: 4,
            max_turns: Some(4),
        },
    }
}

/// 【Winc Agent】【测试事件】向 app 指定的会话 id 投递 update，经过前后台事件分发。
fn update(app: &mut App, id: &str, update: SessionUpdate) {
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: id.into(),
            update,
        },
    );
}

/// 【Winc Agent】【持续模式】构造当前会话开启持续模式的配置更新。
fn enabled() -> SessionUpdate {
    SessionUpdate::ConfigOptions(vec![ConfigOption {
        id: persistent::CONFIG_ID.into(),
        name: "Persistent".into(),
        category: persistent::CONFIG_ID.into(),
        current_value: "on".into(),
        options: vec![],
    }])
}

/// 【Winc Agent】【离屏交互】检查 app 中 hit 热区存在并点击中心位置。
fn click(app: &mut App, hit: AgentHit) {
    let rect = app
        .hits
        .agent
        .hit_rect(hit)
        .unwrap_or_else(|| panic!("缺少热区 {hit:?}"));
    app.handle_agent_hit_click(hit, rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
}

/// 【Winc Agent】【目标编辑】核对表单精度、暂停保存、显式替换及过期草稿保护。
#[test]
fn goal_form_preserves_status_and_requires_explicit_replacement() {
    let dir = sample_folder("agent-goal-form");
    let mut app = app_with(&dir, false);
    open_agent_for_test(&mut app);
    app.agent.transcript.session_id = Some("a".into());
    update(&mut app, "a", enabled());
    paint(&mut app);
    click(&mut app, AgentHit::PinnedHudTab(3));
    shoot_if_asked(&mut app, "goal-create");
    click(&mut app, AgentHit::GoalAutoToggle);
    let Some(AgentModal::Goal(form)) = &mut app.agent.modal else {
        panic!()
    };
    assert!(!form.auto_continue);
    form.objective.set_text("新任务");
    form.token_budget.set_text("2m");
    form.max_turns.set_text("0");
    assert!(form.draft().is_err());
    form.max_turns.set_text("8");
    let draft = form.draft().unwrap();
    assert_eq!(draft.status, Status::Paused);
    assert_eq!(draft.token_budget, Some(2_000_000));
    assert_eq!(draft.max_turns, Some(8));
    form.token_budget.set_text("invalid");
    assert!(form.draft().is_err());
    app.close_agent_modal();

    // 1. 【Winc Agent】【编辑】精确预算、多行原文及暂停状态不随计费刷新丢失
    update(
        &mut app,
        "a",
        SessionUpdate::GoalUpdated(Some(goal(Status::Paused))),
    );
    app.execute_agent_input_text("/goal edit".into());
    shoot_if_asked(&mut app, "goal-edit");
    let card = app.hits.agent.modal_card.unwrap();
    for hit in [
        AgentHit::GoalField(0),
        AgentHit::GoalField(1),
        AgentHit::GoalField(2),
        AgentHit::GoalResume,
        AgentHit::GoalNew,
        AgentHit::GoalStart,
        AgentHit::GoalPersistent,
    ] {
        let r = app.hits.agent.hit_rect(hit).unwrap();
        assert!(
            r.x >= card.x
                && r.y >= card.y
                && r.right() <= card.right()
                && r.bottom() <= card.bottom()
        );
    }
    let Some(AgentModal::Goal(form)) = &mut app.agent.modal else {
        panic!()
    };
    let draft = form.draft().unwrap();
    assert_eq!(draft.status, Status::Paused);
    assert_eq!(draft.token_budget, Some(500_021));
    assert_eq!(draft.max_turns, Some(4));
    assert_eq!(draft.objective, goal(Status::Paused).objective);
    assert!(!draft.replace);
    form.objective.set_text("修改后的目标");
    update(
        &mut app,
        "a",
        SessionUpdate::GoalUpdated(Some(goal(Status::Paused))),
    );
    assert_eq!(
        app.agent_modal_focused_field_mut().unwrap().text(),
        "修改后的目标"
    );

    // 2. 【Winc Agent】【替换】旧目标保留到显式确认；切换目标后不得提交旧表单
    app.close_agent_modal();
    app.execute_agent_input_text("/goal --budget 500k --max-turns 9 执行下一项检查".into());
    shoot_if_asked(&mut app, "goal-replace");
    assert!(app.agent_modal_focused_field_mut().is_none());
    assert!(app.hits.agent.hit_rect(AgentHit::GoalConfirm).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::GoalStart).is_none());
    click(&mut app, AgentHit::GoalBack);
    paint(&mut app);
    click(&mut app, AgentHit::GoalStart);
    let mut other = goal(Status::Paused);
    other.goal_id = "other".into();
    update(&mut app, "a", SessionUpdate::GoalUpdated(Some(other)));
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::GoalConfirm).is_none());
    assert!(app.hits.agent.hit_rect(AgentHit::GoalStop).is_none());
    assert_eq!(app.agent.current_goal.as_ref().unwrap().goal_id, "other");
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【状态浮层】窄停靠栏逐态检查快捷操作及有效热区。
#[test]
fn goal_narrow_hud_only_exposes_valid_actions() {
    let dir = sample_folder("agent-goal-hud");
    let mut app = app_with(&dir.join("short.rs"), true);
    open_agent_for_test(&mut app);
    app.agent.width = 300.0;
    app.relayout();
    assert!((app.layout.agent.w - 300.0).abs() < 2.0);
    app.agent.transcript.session_id = Some("a".into());
    app.agent.transcript.push_user("检查项目".into(), vec![]);
    update(&mut app, "a", enabled());
    for state in [
        Status::Blocked,
        Status::UsageLimited,
        Status::Paused,
        Status::Sleeping,
        Status::Active,
        Status::Complete,
        Status::BudgetLimited,
    ] {
        update(&mut app, "a", SessionUpdate::GoalUpdated(Some(goal(state))));
        app.agent.pinned_hud_tab = Some(3);
        if state == Status::Paused {
            shoot_if_asked(&mut app, "goal-narrow");
        } else {
            paint(&mut app);
        }
        let card = app.hits.agent.pinned_hud_card.unwrap();
        assert!(app.hits.agent.timeline_rect.w <= 302.0);
        assert!(card.right() <= app.hits.agent.timeline_rect.right());
        for (hit, visible) in [
            (AgentHit::GoalPause, state == Status::Active),
            (
                AgentHit::GoalResume,
                !state.is_active() && !state.is_terminal(),
            ),
            (AgentHit::GoalStop, true),
            (AgentHit::HeaderGoal, true),
        ] {
            let r = app.hits.agent.hit_rect(hit);
            assert_eq!(r.is_some(), visible, "{state:?} {hit:?}");
            if let Some(r) = r {
                assert!(r.x >= card.x && r.right() <= card.right() && r.bottom() <= card.bottom());
            }
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【标签切换】后台状态、配置和实时耗时的观察基线只属于对应会话。
#[test]
fn goal_parked_snapshot_does_not_leak_across_sessions() {
    let dir = sample_folder("agent-goal-tabs");
    let mut app = app_with(&dir, false);
    open_agent_for_test(&mut app);
    app.agent.transcript.session_id = Some("a".into());
    let key = app.agent.active_tab_key.clone();
    assert!(app.park_foreground_thread());
    app.agent.transcript.session_id = Some("b".into());
    let before = app.agent.goal_observed;
    update(&mut app, "a", enabled());
    update(
        &mut app,
        "a",
        SessionUpdate::GoalUpdated(Some(goal(Status::Blocked))),
    );
    assert!(app.agent.current_goal.is_none());
    assert_eq!(app.agent.goal_observed, before);
    assert!(!persistent::enabled(&app.agent.config_options));
    let slot = app.agent.parallel_sessions.remove(&key).unwrap();
    let observed = slot.goal_observed;
    app.restore_tab_slot(key, slot);
    assert_eq!(app.agent.goal_observed, observed);
    assert!(persistent::enabled(&app.agent.config_options));
    assert_eq!(
        app.agent.current_goal.as_ref().unwrap().status,
        Status::Blocked
    );
    std::fs::remove_dir_all(dir).unwrap();
}
