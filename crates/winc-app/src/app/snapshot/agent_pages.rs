//! 【Winc Agent】【页面回归】用隔离档案验证工作区实际点击与数据持久化。

mod schedule;

use super::*;
use crate::app::agent::{
    AgentFocus, AgentHit, AgentModal,
    personal_panel::{
        HubAction as A, HubField as F, PersonalHit as H, PersonalHubModalState as State,
        PersonalHubTab as Tab, PlanAction as P, Preference as R, Section as S, SettingKey, Switch,
    },
    workspace_mode::WorkspaceAction as W,
};
use winc_agent::kernel::personal::{BotConfig, BotStore};
use winc_layout::Setting;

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
    tap(&mut app, H::Profile(R::Open(S::Permission)));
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
    assert_eq!(mode(), Mode::Ask);
    preference(&mut app, R::ConfirmFull);
    assert_eq!(mode(), Mode::FullAccess);
    tap(&mut app, H::SetBotMode(0, Mode::AcceptEdits));
    assert_eq!(mode(), Mode::AcceptEdits);
    tap(&mut app, H::Profile(R::Back));
    tap(&mut app, H::Profile(R::Open(S::Identity)));
    state(&mut app)
        .active_field_mut()
        .unwrap()
        .set_text("每日简报");
    tap(&mut app, H::Profile(R::Save));
    assert_eq!(
        store.load_bot("daily").unwrap().unwrap().config.name,
        "每日简报"
    );
    tap(&mut app, H::Profile(R::Back));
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

/// 【Winc Agent】【导航测试】无参数，验证跨页导航、设置、用量和草稿保留，无返回值。
#[test]
fn use_rail_and_return_to_draft() {
    let (mut app, _) = fixture("agent-page-rail", true);
    press(&mut app, AgentHit::Workspace(W::Settings));
    assert_eq!(app.hub_page(), Some(Tab::Settings));
    let context = Setting::AgentAutoAttachActive;
    let toggle = AgentHit::Personal(H::Action(A::Setting(SettingKey(context))));
    assert!(app.switch_on(context));
    press(&mut app, toggle);
    assert_eq!(app.config.agent_auto_attach_active, Some(false));
    press(&mut app, toggle);
    assert!(app.switch_on(context));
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
    press(&mut app, AgentHit::Workspace(W::Usage));
    assert!(app.agent.workspace_ui.usage.is_some());
    assert!(app.agent.modal.is_none() && app.hits.agent.modal_card.is_none());
    press(&mut app, AgentHit::Workspace(W::Settings));
    assert!(app.agent.workspace_ui.usage.is_none());
    assert_eq!(app.hub_page(), Some(Tab::Settings));
    app.frame.renderer = Some(offscreen(&app, (390.0, 700.0), SCALE));
    app.relayout();
    paint(&mut app);
    shoot_if_asked(&mut app, "pages-narrow");
    press(&mut app, AgentHit::Personal(H::Close));
    assert!(app.hub_page().is_none());
    assert_eq!(app.agent.composer.text(), "保留这份草稿");
}

/// 【Winc Agent】【设置回归】在 app 中按实际位置执行操作 step，返回页面渲染结果为空。
fn preference(app: &mut App, step: R) {
    press(app, AgentHit::Personal(H::Profile(step)));
}

/// 【Winc Agent】【设置回归】无参数，检查独立档案、滚动、技能和通知配置，无返回值。
#[test]
fn profile_notes_projects_and_delivery_are_per_bot() {
    let (mut app, store) = fixture("bot-archive", false);
    app.frame.renderer = Some(offscreen(&app, (1590.0, 1250.0), SCALE));
    app.relayout();
    paint(&mut app);
    press(&mut app, AgentHit::Personal(H::Action(A::Expand(0))));
    shoot_if_asked(&mut app, "bot-settings-light");
    let read = || store.load_bot("daily").unwrap().unwrap();
    let act = |app: &mut App, r| preference(app, r);
    act(&mut app, R::Open(S::Model));
    state(&mut app).profile.models = vec!["local/fast".into(), "local/reasoning".into()];
    paint(&mut app);
    act(&mut app, R::ChooseModel(Some(1)));
    assert_eq!(read().config.model.as_deref(), Some("local/reasoning"));
    assert!(state(&mut app).profile.focus.is_none());
    shoot_if_asked(&mut app, "bot-startup-model");
    act(&mut app, R::ChooseModel(None));
    assert_eq!(read().config.model, None);
    act(&mut app, R::Back);
    act(&mut app, R::Open(S::Inactivity));
    act(&mut app, R::Days(14));
    assert_eq!(read().config.preferences.inactive_days, 14);
    act(&mut app, R::Open(S::Projects));
    state(&mut app)
        .profile
        .first
        .set_text("/missing-test-folder-winc");
    act(&mut app, R::Save);
    assert!(state(&mut app).status_note.as_ref().unwrap().1);
    let dir = store.root().parent().unwrap();
    state(&mut app)
        .profile
        .first
        .set_text(dir.to_str().unwrap());
    act(&mut app, R::Save);
    assert_eq!(
        read().config.workspaces,
        [winc_config::files::canonicalize(dir).unwrap()]
    );
    act(&mut app, R::Open(S::Memory));
    state(&mut app).profile.first.set_text("第一行\n第二行");
    act(&mut app, R::Save);
    assert_eq!(read().memory, "第一行\n第二行");
    act(&mut app, R::Open(S::Memory));
    press(&mut app, AgentHit::Personal(H::Action(A::ConfirmMemory(0))));
    press(&mut app, AgentHit::Personal(H::UndoBotMemory(0)));
    assert_eq!(state(&mut app).profile.section, S::Home);
    act(&mut app, R::Open(S::Memory));
    assert_eq!(state(&mut app).profile.first.text(), "记录");
    act(&mut app, R::Back);
    act(&mut app, R::Open(S::Skills));
    act(&mut app, R::NewSkill);
    state(&mut app).profile.second.set_text("daily-summary");
    state(&mut app).profile.first.set_text("记录项目进展");
    act(&mut app, R::Save);
    assert_eq!(
        store.skill_names("daily").unwrap(),
        vec!["daily-summary.md"]
    );
    act(&mut app, R::Skill(0));
    assert_eq!(state(&mut app).profile.first.text(), "记录项目进展");
    act(&mut app, R::Back);
    act(&mut app, R::Back);
    act(&mut app, R::Open(S::Tools));
    act(&mut app, R::Tool("bash"));
    assert!(read().config.coordinator_self_deny.is_empty());
    shoot_if_asked(&mut app, "bot-settings-tools");
    act(&mut app, R::Save);
    assert!(
        read()
            .config
            .coordinator_self_deny
            .contains(&"bash".to_owned())
    );
    act(&mut app, R::Open(S::Tools));
    act(&mut app, R::DefaultTools);
    act(&mut app, R::Save);
    assert!(read().config.coordinator_self_deny.is_empty());
    act(&mut app, R::Open(S::Ask));
    state(&mut app).profile.first.set_text("visitor1\nvisitor2");
    act(&mut app, R::Save);
    assert!(read().config.allows_requester("visitor2", false));
    act(&mut app, R::Open(S::Share));
    act(&mut app, R::Toggle(Switch::Sharing));
    assert!(!read().config.allows_requester("visitor2", false));
    act(&mut app, R::Back);
    act(&mut app, R::Open(S::Connectors));
    act(&mut app, R::Toggle(Switch::Wechat));
    act(&mut app, R::Back);
    act(&mut app, R::Toggle(Switch::Muted));
    assert!(read().config.preferences.notifications.muted);
    assert!(!read().config.preferences.wechat_enabled);
    let other = store.load_bot("review").unwrap().unwrap();
    assert_eq!(other.config.preferences, Default::default());
    assert_eq!(other.memory, "记录");
    shoot_if_asked(&mut app, "bot-settings-filled");
    act(&mut app, R::Open(S::Archive));
    assert!(read().config.enabled);
    assert!(state(&mut app).profile.focus.is_none());
    act(&mut app, R::Archive);
    assert!(store.load_bot("daily").unwrap().is_none());
    assert!(store.load_bot("review").unwrap().is_some());
}

/// 【Winc Agent】【窄屏回归】无参数，验证长笔记和设置列表分开滚动，不丢失外部更新，无返回值。
#[test]
fn profile_scroll_and_stale_note() {
    let (mut app, store) = fixture("bot-dark", true);
    store.save_soul("daily", &"一行内容\n".repeat(90)).unwrap();
    press(&mut app, AgentHit::Personal(H::Action(A::Expand(0))));
    shoot_if_asked(&mut app, "bot-settings-dark");
    app.frame.renderer = Some(offscreen(&app, (390.0, 710.0), SCALE));
    app.relayout();
    paint(&mut app);
    shoot_if_asked(&mut app, "bot-settings-small");
    preference(&mut app, R::Open(S::Soul));
    let area = state(&mut app).profile.first.view.area;
    assert!(app.wheel_agent_modal_core((area.x + 12.0, area.y + 14.0), -100.0, false));
    paint(&mut app);
    assert!(state(&mut app).profile.first.view.scroll > 0.0);
    assert_eq!(state(&mut app).scroll, 0.0);
    shoot_if_asked(&mut app, "bot-settings-soul");
    store.save_soul("daily", "来自其他窗口").unwrap();
    state(&mut app).profile.first.set_text("覆盖");
    preference(&mut app, R::Save);
    assert_eq!(
        store.load_bot("daily").unwrap().unwrap().soul,
        "来自其他窗口"
    );
    assert!(state(&mut app).status_note.as_ref().unwrap().1);
    preference(&mut app, R::Back);
    assert!(app.wheel_agent_modal_core((122.0, 205.0), -850.0, false));
    paint(&mut app);
    shoot_if_asked(&mut app, "bot-settings-small-bottom");
    preference(&mut app, R::Toggle(Switch::Errors));
    assert!(
        !store
            .load_bot("daily")
            .unwrap()
            .unwrap()
            .config
            .preferences
            .notifications
            .errors
    );
}
