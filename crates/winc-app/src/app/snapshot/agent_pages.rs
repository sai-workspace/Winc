//! 【Winc Agent】【页面回归】用隔离档案验证工作区实际点击与数据持久化。

use super::*;
use crate::app::agent::{
    AgentFocus, AgentHit, AgentModal,
    personal_panel::{
        HubAction as A, HubField as F, PersonalHit as H, PersonalHubModalState as State,
        PersonalHubTab as Tab, PlanAction as P, SessionFilter, SettingKey,
    },
    workspace_mode::WorkspaceAction as W,
};
use crate::layout::Setting;
use winc_agent::kernel::personal::{BotConfig, BotStore};

/// 【Winc Agent】【页面测试】按名称 name 创建隔离窗口，dark 指定暗色，返回窗口和仓储。
fn fixture(name: &str, dark: bool) -> (App, BotStore) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("short.rs"), dark);
    app.frame.renderer = Some(offscreen(&app, (1540.0, 950.0), SCALE));
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.connecting = false;
    app.agent.transcript.title = Some("检查构建结果".into());
    app.agent.transcript.session_id = Some("build".into());
    app.agent.composer.set_text("保留这份草稿");
    app.set_agent_workspace_mode(true);
    let root = dir.join("personal-state");
    let mut st = State::load_with_root(root.clone(), Tab::Bots);
    for (id, name) in [("daily", "工作简报"), ("review", "代码审查")] {
        let cfg = BotConfig::new_safe(id, name, "协助开发").unwrap();
        st.scheduler.bots.create_bot(cfg, "助手", "记录").unwrap();
    }
    st.scheduler
        .enqueue_look_around_suggestion(
            "daily",
            "工作简报",
            "构建结果有两条警告",
            "查看昨天的构建记录并整理警告",
            None,
        )
        .unwrap();
    st.refresh();
    st.page = true;
    app.agent.modal = Some(AgentModal::PersonalHub(Box::new(st)));
    app.focus = Focus::Agent(AgentFocus::Modal);
    app.relayout();
    paint(&mut app);
    (app, BotStore::new(root.join("bots")))
}

/// 【Winc Agent】【页面测试】在 app 中点击 hit 中心并重绘，无返回值。
fn press(app: &mut App, hit: AgentHit) {
    let r = app
        .hits
        .agent
        .hit_rect(hit)
        .unwrap_or_else(|| panic!("missing {hit:?}"));
    click(app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
    paint(app);
}

/// 【Winc Agent】【页面测试】返回 app 的当前功能页可变状态。
fn state(app: &mut App) -> &mut State {
    match app.agent.modal.as_mut() {
        Some(AgentModal::PersonalHub(st)) => st,
        _ => panic!("missing workspace page"),
    }
}

/// 【Winc Agent】【计划测试】无参数，验证管理、审批、定时和删除持久化，无返回值。
#[test]
fn manage_bots_inbox_and_plans() {
    let (mut app, store) = fixture("agent-page-forms", false);
    let tap = |app: &mut App, h| press(app, AgentHit::Personal(h));
    tap(&mut app, H::Action(A::Expand(0)));
    assert_eq!(state(&mut app).expanded, Some(0));
    shoot_if_asked(&mut app, "pages-bots");
    use winc_agent::kernel::personal::BotPermissionMode as Mode;
    tap(&mut app, H::SetBotMode(0, Mode::FullAccess));
    let mode = || {
        store
            .load_bot("daily")
            .unwrap()
            .unwrap()
            .config
            .permission_mode
    };
    assert_eq!(mode(), Mode::Ask);
    tap(&mut app, H::SetBotMode(0, Mode::FullAccess));
    assert_eq!(mode(), Mode::FullAccess);
    tap(&mut app, H::SetBotMode(0, Mode::AcceptEdits));
    assert_eq!(mode(), Mode::AcceptEdits);
    tap(&mut app, H::Action(A::Rename(0)));
    state(&mut app)
        .active_field_mut()
        .unwrap()
        .set_text("每日简报");
    tap(&mut app, H::Action(A::SaveName));
    assert_eq!(
        store.load_bot("daily").unwrap().unwrap().config.name,
        "每日简报"
    );
    tap(&mut app, H::SelectTab(1));
    tap(&mut app, H::Action(A::Expand(0)));
    shoot_if_asked(&mut app, "pages-inbox");
    tap(&mut app, H::ApproveInbox(0));
    assert!(state(&mut app).inbox.is_empty());
    tap(&mut app, H::SelectTab(2));
    tap(&mut app, H::Plan(P::New));
    for (field, value) in [
        (F::Title, "早间检查"),
        (F::Prompt, "总结昨天的构建结果"),
        (F::Time, "25:30"),
    ] {
        tap(&mut app, H::Action(A::Field(field)));
        state(&mut app).active_field_mut().unwrap().set_text(value);
    }
    tap(&mut app, H::Plan(P::Save));
    let tasks = || store.load_bot("daily").unwrap().unwrap().config.automations;
    assert!(tasks().is_empty());
    assert!(state(&mut app).status_note.as_ref().unwrap().1);
    state(&mut app).draft.time.set_text("08:30");
    tap(&mut app, H::Plan(P::Weekdays(true)));
    shoot_if_asked(&mut app, "pages-edit");
    tap(&mut app, H::Plan(P::Save));
    assert_eq!(tasks()[0].title, "早间检查");
    shoot_if_asked(&mut app, "pages-schedule");
    tap(&mut app, H::Plan(P::Edit(0, 0)));
    state(&mut app).draft.title.set_text("每日构建");
    tap(&mut app, H::Plan(P::Save));
    assert_eq!(tasks()[0].title, "每日构建");
    for enabled in [false, true] {
        tap(&mut app, H::Plan(P::Toggle(0, 0)));
        assert_eq!(tasks()[0].enabled, enabled);
    }
    tap(&mut app, H::Plan(P::Remove(0, 0)));
    assert_eq!(tasks().len(), 1);
    tap(&mut app, H::Plan(P::Remove(0, 0)));
    assert!(tasks().is_empty());
}

/// 【Winc Agent】【导航测试】无参数，验证跨页导航、设置、对话筛选和草稿保留，无返回值。
#[test]
fn use_rail_and_return_to_draft() {
    let (mut app, _) = fixture("agent-page-rail", true);
    press(&mut app, AgentHit::Workspace(W::Settings));
    assert_eq!(app.hub_page(), Some(Tab::Settings));
    let key = Setting::AgentSubmitWithEnter;
    let old = app.switch_on(key);
    press(
        &mut app,
        AgentHit::Personal(H::Action(A::Setting(SettingKey(key)))),
    );
    assert_ne!(old, app.switch_on(key));
    shoot_if_asked(&mut app, "pages-settings");
    app.frame.renderer = Some(offscreen(&app, (1150.0, 530.0), SCALE));
    app.relayout();
    paint(&mut app);
    assert!((1.0..=10.0).contains(&app.hits.agent.modal_scrollbar_track.w));
    press(
        &mut app,
        AgentHit::Personal(H::Action(A::Setting(SettingKey(key)))),
    );
    assert_eq!(old, app.switch_on(key));
    app.frame.renderer = Some(offscreen(&app, (1540.0, 950.0), SCALE));
    app.relayout();
    paint(&mut app);
    press(&mut app, AgentHit::Workspace(W::Filters));
    assert_eq!(app.hub_page(), Some(Tab::Sessions));
    press(
        &mut app,
        AgentHit::Personal(H::Action(A::Filter(SessionFilter::Open))),
    );
    assert_eq!(state(&mut app).filter, SessionFilter::Open);
    shoot_if_asked(&mut app, "pages-sessions");
    app.frame.renderer = Some(offscreen(&app, (390.0, 700.0), SCALE));
    app.relayout();
    paint(&mut app);
    shoot_if_asked(&mut app, "pages-narrow");
    press(&mut app, AgentHit::Personal(H::Close));
    assert!(app.hub_page().is_none());
    assert_eq!(app.agent.composer.text(), "保留这份草稿");
}
