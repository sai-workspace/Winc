//! 【Winc Agent】【自动化回归】用真实点击检查计划编辑、运行确认以及审批与执行回执之间的边界。

use super::*;
use crate::app::agent::{
    bot_overview::BotDetails,
    personal_panel::{Frequency, ReviewAction as Review, RunAction as Run},
};
use serde_json::json;
use std::time::{Duration, Instant, SystemTime};
use winc_agent::kernel::{
    personal::{
        AutomationKind, BotPreflightOutcome, GrantScope, InboxResolutionKind as Decision,
        NeedsYouStatus, ScheduleSpec,
    },
    tools::write::WriteTool,
};

/// 【Winc Agent】【实际点击】在 app 中按页面命中区点击 action 并重绘，无返回值。
fn tap(app: &mut App, action: H) {
    press(app, AgentHit::Personal(action));
}

/// 【Winc Agent】【隔离项目】根据 name 和 dark 创建窗口与两个本地项目，返回窗口和关闭维护任务的隔离档案仓储。
fn workspace(name: &str, dark: bool) -> (App, BotStore) {
    let (mut app, store) = fixture(name, dark);
    let dir = store.root().parent().unwrap().parent().unwrap();
    let mut cfg = store.load_bot("daily").unwrap().unwrap().config;
    cfg.memory_upkeep.enabled = false;
    cfg.look_around.enabled = false;
    cfg.workspaces = ["app", "release-2027-integration-and-smoke-tests"]
        .into_iter()
        .map(|name| {
            let path = dir.join(name);
            std::fs::create_dir_all(&path).unwrap();
            winc_agent::paths::canonicalize_clean(&path).unwrap()
        })
        .collect();
    store.save_config(&mut cfg).unwrap();
    tap(&mut app, H::SelectTab(2));
    (app, store)
}

/// 【Winc Agent】【周期编辑】无参数，验证间隔与单次日期的错误提示、保存和重新编辑，返回空。
#[test]
fn edit_interval_and_once_without_starting_a_job() {
    let (mut app, store) = workspace("schedule-periods", true);
    let plans = || store.load_bot("daily").unwrap().unwrap().config.automations;
    tap(&mut app, H::Plan(P::New));
    state(&mut app).draft.title.set_text("构建结果检查");
    state(&mut app).draft.prompt.set_text("汇总测试报告");
    tap(&mut app, H::Plan(P::Interval));
    tap(&mut app, H::Action(A::Field(F::Time)));
    state(&mut app).active_field_mut().unwrap().set_text("4");
    tap(&mut app, H::Plan(P::Save));
    assert!(state(&mut app).status_note.as_ref().unwrap().1);
    assert!(plans().is_empty());
    state(&mut app).draft.time.set_text("25");
    tap(&mut app, H::Plan(P::CatchUp));
    tap(&mut app, H::Plan(P::Save));
    let original = plans().remove(0);
    assert_eq!(
        original.schedule,
        ScheduleSpec::IntervalMinutes { minutes: 25 }
    );
    assert!(!original.catch_up_on_wake);
    tap(&mut app, H::Plan(P::Edit(0, 0)));
    assert_eq!(state(&mut app).draft.frequency, Frequency::Interval);
    assert_eq!(state(&mut app).draft.time.text(), "25");
    tap(&mut app, H::Plan(P::Once));
    state(&mut app).draft.time.set_text("2032-02-30 10:30");
    tap(&mut app, H::Plan(P::Save));
    assert_eq!(plans().as_slice(), std::slice::from_ref(&original));
    assert!(state(&mut app).status_note.as_ref().unwrap().1);
    state(&mut app).draft.time.set_text("2032-02-29 10:30");
    tap(&mut app, H::Plan(P::Save));
    let updated = plans().remove(0);
    assert_eq!(updated.id, original.id);
    assert_eq!(
        updated.schedule,
        ScheduleSpec::WakeAt {
            at: "2032-02-29T10:30:00Z".parse().unwrap()
        }
    );
    tap(&mut app, H::Plan(P::Edit(0, 0)));
    assert_eq!(state(&mut app).draft.frequency, Frequency::Once);
    shoot_if_asked(&mut app, "schedule-once");
    tap(&mut app, H::Plan(P::Save));
    assert_eq!(plans(), [updated]);
    assert!(app.agent.schedule_jobs.is_empty());
}

/// 【Winc Agent】【本地事件】接收 app 的真实后台事件，直到值守启动或单轮结束，watch 为期望状态，无返回值。
fn wait_for_job(app: &mut App, watch: bool) {
    let limit = Instant::now() + Duration::from_secs(8);
    loop {
        app.poll_agent();
        let note = state(app).status_note.clone();
        assert!(!matches!(&note, Some((_, true))), "{note:?}");
        if watch && note.is_some_and(|(message, _)| message.contains("值守中"))
            || !watch && app.agent.schedule_jobs.is_empty()
        {
            paint(app);
            return;
        }
        assert!(Instant::now() < limit, "窗口未收到执行器状态");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// 【Winc Agent】【运行确认】无参数，用无到期任务的档案验证选择、取消、值守、停止和单轮检查，返回空。
#[test]
fn start_only_after_confirmation_and_stop_after_navigation() {
    let (mut app, store) = workspace("schedule-run", false);
    let cfg = store.load_bot("daily").unwrap().unwrap().config;
    assert!(
        !state(&mut app)
            .up_next
            .iter()
            .any(|row| row.bot_id == cfg.id)
    );
    tap(&mut app, H::Run(Run::Setup(0)));
    let form = state(&mut app).run_form.as_ref().unwrap();
    assert_eq!(form.choices, cfg.workspaces);
    assert!(!form.watch);
    tap(&mut app, H::Run(Run::Directory(1)));
    tap(&mut app, H::Run(Run::Watch(true)));
    shoot_if_asked(&mut app, "schedule-confirm");
    assert!(app.agent.schedule_jobs.is_empty());
    tap(&mut app, H::Run(Run::Back));
    assert!(state(&mut app).run_form.is_none());
    assert!(app.agent.schedule_jobs.is_empty());
    tap(&mut app, H::Run(Run::Setup(0)));
    tap(&mut app, H::Run(Run::Directory(1)));
    tap(&mut app, H::Run(Run::Watch(true)));
    app.frame.renderer = Some(offscreen(&app, (390.0, 650.0), SCALE));
    paint(&mut app);
    shoot_if_asked(&mut app, "schedule-narrow");
    assert!(app.wheel_agent_modal_core((125.0, 245.0), -1100.0, false));
    paint(&mut app);
    paint(&mut app);
    shoot_if_asked(&mut app, "schedule-narrow-confirm");
    tap(&mut app, H::Run(Run::Start));
    assert_eq!(app.agent.schedule_jobs["daily"].cwd, cfg.workspaces[1]);
    wait_for_job(&mut app, true);
    tap(&mut app, H::SelectTab(1));
    assert!(app.agent.schedule_jobs["daily"].watch);
    tap(&mut app, H::SelectTab(2));
    shoot_if_asked(&mut app, "schedule-watching");
    tap(&mut app, H::Run(Run::Stop(0)));
    wait_for_job(&mut app, false);
    app.frame.renderer = Some(offscreen(&app, (1540.0, 950.0), SCALE));
    paint(&mut app);
    tap(&mut app, H::Run(Run::Setup(0)));
    tap(&mut app, H::Run(Run::Start));
    assert!(!app.agent.schedule_jobs["daily"].watch);
    wait_for_job(&mut app, false);
    assert!(state(&mut app).reports.is_empty());
}

/// 【Winc Agent】【生成申请】通过 app 的真实权限守卫为 path 申请写入，routine 区分后台与交互任务，返回审批编号。
fn request(app: &mut App, path: &str, routine: bool) -> String {
    let scheduler = &state(app).scheduler;
    let bot = scheduler.bots.load_bot("daily").unwrap().unwrap();
    let mut guard = scheduler.build_guard_for_run(
        &bot,
        AutomationKind::Routine,
        routine.then(|| {
            bot.config
                .automations
                .first()
                .map_or_else(|| "build".into(), |plan| plan.id.clone())
        }),
        routine,
    );
    guard.task_key = "build-1".into();
    let result = guard.preflight_tool(
        "build-1",
        &WriteTool,
        &json!({"path": path, "content": "测试通过"}),
    );
    let BotPreflightOutcome::QueuedToInbox { item_id, .. } = result else {
        panic!("{result:?}")
    };
    item_id
}

/// 【Winc Agent】【回执导航】无参数，用脚本模型和实际写入验证申请、审批和最终交付，返回空。
#[test]
fn a_review_is_not_a_completed_receipt() {
    let (mut app, store) = workspace("schedule-receipt", true);
    // 1. 【Winc Agent】【测试权限】默认协调器禁用写入，仅在这份隔离档案允许编辑，后台写入仍须单次审批
    let mut config = store.load_bot("daily").unwrap().unwrap().config;
    config.permission_mode = winc_agent::kernel::personal::BotPermissionMode::AcceptEdits;
    store.save_config(&mut config).unwrap();
    tap(&mut app, H::Refresh);
    // 2. 【Winc Agent】【离线申请】在第二个目录执行真实计划，脚本模型即使回复完成也必须等待审批
    tap(&mut app, H::Plan(P::New));
    state(&mut app).draft.title.set_text("生成构建简报");
    state(&mut app)
        .draft
        .prompt
        .set_text("汇总本次构建结果并写入日报");
    tap(&mut app, H::Plan(P::Once));
    state(&mut app).draft.time.set_text("2025-01-02 09:00");
    tap(&mut app, H::Plan(P::Save));
    let cfg = store.load_bot("daily").unwrap().unwrap().config;
    let target = cfg.workspaces[1].join("report.txt");
    assert!(state(&mut app).reports.is_empty());
    tap(&mut app, H::Run(Run::Setup(0)));
    tap(&mut app, H::Run(Run::Directory(1)));
    tap(&mut app, H::Run(Run::Start));
    wait_for_job(&mut app, false);
    let st = state(&mut app);
    assert_eq!(st.reports.len(), 1);
    let id = st.inbox[st.reports[0].pending_index(&st.inbox).unwrap()]
        .id
        .clone();
    assert_eq!(
        st.reports[0].run.approval_directory(),
        Some(cfg.workspaces[1].as_path())
    );
    assert!(!target.exists());
    // 3. 【Winc Agent】【回执导航】同一计划另有较新的申请，也只能打开本批回执中指定的编号
    let other = request(&mut app, "other.txt", true);
    tap(&mut app, H::Run(Run::Reports(true)));
    let st = state(&mut app);
    assert_eq!(st.inbox[0].id, other);
    assert_eq!(st.reports[0].status(&st.inbox), "等待审批");
    assert_eq!(BotDetails::read(&st.scheduler, "daily").schedule.len(), 1);
    tap(&mut app, H::Run(Run::Expand(0)));
    assert_eq!(state(&mut app).report_open, Some(0));
    shoot_if_asked(&mut app, "schedule-receipts");
    tap(&mut app, H::Run(Run::Review(0)));
    assert_eq!(app.hub_page(), Some(Tab::Inbox));
    assert_eq!(state(&mut app).inbox[0].id, id);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Personal(H::Review(Review::Task(0))))
            .is_none()
    );
    let inbox = state(&mut app).scheduler.inbox.clone();
    let item = || inbox.get(&id).unwrap().unwrap();
    tap(&mut app, H::ApproveInbox(0));
    assert_eq!(item().status, NeedsYouStatus::Pending);
    shoot_if_asked(&mut app, "schedule-approval");
    tap(&mut app, H::Action(A::Cancel));
    assert_eq!(item().status, NeedsYouStatus::Pending);
    tap(&mut app, H::ApproveInbox(0));
    tap(&mut app, H::Review(Review::Confirm(0)));
    assert_eq!(item().resolution.unwrap().kind, Decision::ApproveOnce);
    assert!(!target.exists());
    tap(&mut app, H::SelectTab(2));
    tap(&mut app, H::Run(Run::Reports(true)));
    let st = state(&mut app);
    assert_eq!(st.reports[0].status(&st.inbox), "等待结算");
    assert!(
        BotDetails::read(&st.scheduler, "daily").schedule[0]
            .0
            .contains("等待结算")
    );
    // 4. 【Winc Agent】【恢复回执】批准后不执行，使用原目录再次确认后才写入，并保持其他申请未处理
    assert!(app.agent.schedule_jobs.is_empty());
    tap(&mut app, H::Run(Run::Setup(0)));
    let form = state(&mut app).run_form.as_ref().unwrap();
    assert_eq!(form.choices.as_slice(), &cfg.workspaces[1..]);
    shoot_if_asked(&mut app, "schedule-resume");
    tap(&mut app, H::Run(Run::Start));
    wait_for_job(&mut app, false);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "日报");
    assert!(!cfg.workspaces[0].join("report.txt").exists());
    assert_eq!(
        inbox.get(&other).unwrap().unwrap().status,
        NeedsYouStatus::Pending
    );
    let st = state(&mut app);
    assert_eq!(st.reports[0].status(&st.inbox), "已完成");
    assert!(
        BotDetails::read(&st.scheduler, "daily").schedule[0]
            .0
            .contains("已完成")
    );
    tap(&mut app, H::Run(Run::Expand(0)));
    shoot_if_asked(&mut app, "schedule-done");
}

/// 【Winc Agent】【审批竞争】无参数，验证授权范围、跨窗口裁决、过期申请和拒绝路径，返回空。
#[test]
fn scoped_review_rechecks_the_original_item() {
    let (mut app, _) = workspace("schedule-scopes", false);
    let inbox = state(&mut app).scheduler.inbox.clone();
    for (i, review) in [Review::Task(0), Review::Minutes(0)]
        .into_iter()
        .enumerate()
    {
        let id = request(&mut app, &format!("task-{i}.txt"), false);
        tap(&mut app, H::SelectTab(1));
        tap(&mut app, H::Action(A::Expand(0)));
        tap(&mut app, H::Review(review));
        tap(&mut app, H::Review(Review::Confirm(0)));
        let decision = inbox.get(&id).unwrap().unwrap().resolution.unwrap().kind;
        match decision {
            Decision::ApproveScoped {
                scope: GrantScope::Session { session_id },
            } if i == 0 => assert_eq!(session_id, "build-1"),
            Decision::ApproveScoped {
                scope: GrantScope::TimeBounded { expires_at },
            } if i == 1 => {
                let left = SystemTime::from(expires_at)
                    .duration_since(SystemTime::now())
                    .unwrap();
                assert!((840..=900).contains(&left.as_secs()));
            }
            _ => panic!("错误的授权范围：{decision:?}"),
        }
    }
    let other = request(&mut app, "busy.txt", false);
    tap(&mut app, H::Refresh);
    tap(&mut app, H::Action(A::Expand(0)));
    tap(&mut app, H::ApproveInbox(0));
    inbox
        .resolve(&other, Decision::Deny { reason: None }, "other")
        .unwrap();
    tap(&mut app, H::Review(Review::Confirm(0)));
    assert!(state(&mut app).status_note.as_ref().unwrap().1);
    assert_eq!(
        inbox
            .get(&other)
            .unwrap()
            .unwrap()
            .resolution
            .unwrap()
            .resolved_by,
        "other"
    );
    let expired = request(&mut app, "expired.txt", true);
    tap(&mut app, H::Refresh);
    tap(&mut app, H::Action(A::Expand(0)));
    tap(&mut app, H::ApproveInbox(0));
    let expiry = inbox.get(&expired).unwrap().unwrap().expires_at.unwrap();
    inbox.list_pending(None, expiry).unwrap();
    tap(&mut app, H::Review(Review::Confirm(0)));
    assert_eq!(
        inbox.get(&expired).unwrap().unwrap().status,
        NeedsYouStatus::Expired
    );
    let deny = request(&mut app, "denied.txt", true);
    tap(&mut app, H::Refresh);
    tap(&mut app, H::Action(A::Expand(0)));
    tap(&mut app, H::DenyInbox(0));
    assert_eq!(
        inbox.get(&deny).unwrap().unwrap().resolution.unwrap().kind,
        Decision::Deny { reason: None }
    );
}
