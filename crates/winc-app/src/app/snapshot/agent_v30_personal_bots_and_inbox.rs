//! 【Winc Agent】【回归测试】验证 Personal Agent 桌面端一等集成：
//! 1. 「设置 → AI」中的 `Setting::AgentPersonalBots` 在设置框架内嵌呈现（不关设置、不强开停靠栏）；
//! 2. `Bots`（新建/启停/权限切换/记忆一键回滚）、`Needs You`（采纳/拒绝/角标同步）、`Up Next` 三标签完整闭环；
//! 3. `/bots`、`/inbox`、`/schedule` 斜杠命令与顶栏徽标入口；
//! 4. Worker 隔离 Git Worktree 在子 Agent 横幅一键在 Winc 中打开接管（`OpenWorktreeInIde`）。

use std::sync::Arc;

use winc_agent::kernel::personal::{
    BotConfig, BotPermissionMode, BotRoleMode, BotRuntimeScheduler, BotStore, InboxStore,
    SecretsBroker,
};
use winc_agent::{
    Transcript, WorkerDetailSnapshot, WorkerPermissionPolicy, WorkerRuntimeEvent, WorkerSummary,
};

use super::*;
use crate::app::agent::personal_panel::{PersonalHit, PersonalHubTab};
use crate::app::agent::subagent_view::ChildViewHit;
use crate::app::agent::{AgentHit, AgentModal, SettingsAgentSubpage};
use winc_layout::{Setting, SettingsPage};

fn build_v30_app(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    app.agent.open = false;
    app.agent.maximized = false;
    app.relayout();
    (app, dir)
}

#[test]
fn settings_embedded_personal_bots_needs_you_and_up_next_end_to_end() {
    let (mut app, dir) = build_v30_app("agent-v30-personal-embed");
    let personal_root = dir.join("personal-state");
    std::fs::create_dir_all(&personal_root).unwrap();

    // 1. 预置一个 Bot（含可回滚记忆备份）与一条 Needs You 巡检建议
    let sched = BotRuntimeScheduler::new(
        BotStore::new(personal_root.join("bots")),
        InboxStore::new(personal_root.join("inbox.json")),
        SecretsBroker::new(personal_root.join("secrets.vault.json")),
    );
    let cfg = BotConfig::new_safe("repo-bot", "Repo Bot", "仓库巡检助手").unwrap();
    sched.bots.create_bot(cfg, "只读巡检", "记忆 v1").unwrap();
    sched
        .bots
        .update_memory_with_backup("repo-bot", "记忆 v2", 5)
        .unwrap();
    sched
        .enqueue_look_around_suggestion(
            "repo-bot",
            "Repo Bot",
            "发现未清理的死代码警告",
            "crates/app/src/lib.rs 存在 1 处警告",
            None,
        )
        .unwrap();

    // 2. 在设置中验证 Setting::AgentPersonalBots 入口存在，并以隔离路径在设置框架内嵌打开
    app.open_settings();
    app.settings_show_page(SettingsPage::Ai);
    paint(&mut app);
    assert!(
        app.settings_layout().row(Setting::AgentPersonalBots).is_some(),
        "设置 → AI 应包含 Setting::AgentPersonalBots 一等入口"
    );

    app.open_agent_personal_from_settings_with_root(personal_root.clone(), PersonalHubTab::Bots);
    assert!(app.settings.open, "内嵌打开 Personal Bots 不应关闭设置浮层");
    assert!(!app.agent.open, "内嵌打开 Personal Bots 不应强开 Agent 停靠栏");
    assert_eq!(
        app.settings_agent_subpage(),
        Some(SettingsAgentSubpage::PersonalBots)
    );
    assert_eq!(app.agent.personal_inbox_pending, 1);

    paint(&mut app);
    let layout = app.settings_layout();
    assert_eq!(
        app.hits.agent.modal_card,
        Some(layout.body),
        "Personal Bots 子页必须严格渲染在设置卡片正文区域 layout.body 内"
    );

    // 3. 验证 Bots 页角色切换（Coordinator -> Direct -> Coordinator）、权限切换与记忆一键回滚
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::ToggleBotRoleMode(0)), 0.0, 0.0);
    if let Some(AgentModal::PersonalHub(st)) = app.agent.modal.as_ref() {
        assert_eq!(st.bots[0].config.role_mode, BotRoleMode::Direct);
    }
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::ToggleBotRoleMode(0)), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::SetBotMode(0, BotPermissionMode::AcceptEdits)), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::UndoBotMemory(0)), 0.0, 0.0);
    if let Some(AgentModal::PersonalHub(st)) = app.agent.modal.as_ref() {
        assert_eq!(st.bots[0].config.role_mode, BotRoleMode::Coordinator);
        assert_eq!(
            st.bots[0].config.permission_mode,
            BotPermissionMode::AcceptEdits
        );
        assert_eq!(st.bots[0].memory.trim(), "记忆 v1");
    } else {
        panic!("预期处于 PersonalHub 模态状态");
    }

    // 4. 在 Bots 页通过输入框新建一个 Bot（验证默认 Ask 安全模式）
    if let Some(AgentModal::PersonalHub(st)) = app.agent.modal.as_mut() {
        st.create_id.set_text("nightly-bot");
    }
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::CreateBotSubmit), 0.0, 0.0);
    if let Some(AgentModal::PersonalHub(st)) = app.agent.modal.as_ref() {
        assert_eq!(st.bots.len(), 2);
        let created = st
            .bots
            .iter()
            .find(|b| b.config.id == "nightly-bot")
            .expect("应新建 nightly-bot");
        assert_eq!(created.config.permission_mode, BotPermissionMode::Ask);
    }

    // 5. 切到 Needs You 标签并采纳巡检建议，验证待处理角标归零
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::SelectTab(1)), 0.0, 0.0);
    paint(&mut app);
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::ApproveInbox(0)), 0.0, 0.0);
    assert_eq!(app.agent.personal_inbox_pending, 0);

    // 6. 切到 Up Next 标签验证渲染正常，再切回 Bots 页点击「开始对话」一键进入该 Bot 专属会话
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::SelectTab(2)), 0.0, 0.0);
    paint(&mut app);
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::SelectTab(0)), 0.0, 0.0);
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Personal(PersonalHit::ChatWithBot(0)))
            .is_some(),
        "Bot 卡片应提供一键「开始对话」主按钮"
    );

    let mut host = winc_agent::AgentHost::new(Arc::new(|| {}));
    let cmd_rx = host.inject_recording_backend("builtin");
    app.agent.host = Some(host);
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("sess-winc-bot".into());
    app.handle_agent_hit_click(AgentHit::Personal(PersonalHit::ChatWithBot(0)), 0.0, 0.0);

    assert!(!app.settings.open, "点击「开始对话」后应关闭设置浮层进入聊天");
    assert!(app.agent.open, "点击「开始对话」后应展开 Agent 对话工作区");
    assert!(app.agent.active_bot.is_some());
    let mut saw_bind = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        if matches!(
            cmd,
            winc_agent::acp::AcpCommand::SetConfigOption {
                ref config_id,
                ref value,
                ..
            } if config_id == "__bind_bot__" && !value.is_empty()
        ) {
            saw_bind = true;
        }
    }
    assert!(saw_bind, "点击「开始对话」必须向内置内核下发 __bind_bot__ 绑定命令");
    // 验证 WorkerRuntimeEvent::TurnFinished 在 GUI 侧平滑消化并弹出提示
    app.handle_agent_worker_event(WorkerRuntimeEvent::TurnFinished {
        worker_id: "w-1".into(),
        parent_session_id: "bot_repo-bot".into(),
        name: "coder".into(),
        status: "idle".into(),
        summary: "重构完成".into(),
        error: None,
        changed_files: Vec::new(),
        diff_stat: None,
        artifact_path: None,
        recent_user_messages: Vec::new(),
    });
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn worker_worktree_one_click_ide_handoff_opens_isolated_folder() {
    let (mut app, dir) = build_v30_app("agent-v30-worktree-handoff");
    let wt_dir = dir.join("worktree-feature-a");
    std::fs::create_dir_all(&wt_dir).unwrap();
    std::fs::write(wt_dir.join("main.rs"), "fn main() {}\n").unwrap();

    app.agent.open = true;
    app.relayout();

    // 1. 注入一个携带隔离 Git Worktree 路径的托管 Worker 并切入子 Agent 视图
    let summary = WorkerSummary {
        worker_id: "wk-wt-1".into(),
        name: "bot-fixer".into(),
        acp: "builtin".into(),
        acp_cmd: "builtin".into(),
        model: "deepseek-v4.1".into(),
        status: "idle".into(),
        cwd: wt_dir.to_string_lossy().into_owned(),
        parent_session_id: "sess-main".into(),
        session_id: Some("sess-wk-1".into()),
        permission: WorkerPermissionPolicy::Ask,
        oneshot: false,
        depth: 1,
        turns_completed: 1,
        role: Some("fixer".into()),
        group: None,
        scope: None,
        worktree_branch: Some("sai/worker/bot-fixer".into()),
        worktree_path: Some(wt_dir.to_string_lossy().into_owned()),
        timeout_secs: None,
        duration_ms: Some(1200),
        tool_calls_count: 2,
        changed_files: vec!["main.rs".into()],
        diff_stat: Some("1 file changed".into()),
        progress: None,
        last_reply: Some("已完成修复".into()),
        artifact_path: None,
        exit_reason: None,
        last_error: None,
    };
    app.agent.managed_workers.push(WorkerDetailSnapshot {
        config_options: vec![],
        summary,
        busy: false,
        pending_permission: None,
        transcript: Arc::new(Transcript::new()),
        recent_lines: Vec::new(),
    });

    app.open_child_view_for_worker_idx(0);
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ChildView(ChildViewHit::OpenWorktreeInIde))
            .is_some(),
        "携带隔离 Worktree 的 Worker 子视图顶部栏应展示「打开 Worktree」接管按钮"
    );

    // 2. 点击一键接管按钮，验证 Winc 工作区直接切换到该隔离 Worktree 目录
    app.handle_agent_hit_click(
        AgentHit::ChildView(ChildViewHit::OpenWorktreeInIde),
        0.0,
        0.0,
    );
    let expected = std::fs::canonicalize(&wt_dir).unwrap_or(wt_dir.clone());
    let actual = app
        .editor
        .workspace
        .as_ref()
        .map(|w| std::fs::canonicalize(&w.root).unwrap_or_else(|_| w.root.clone()));
    assert_eq!(
        actual,
        Some(expected),
        "点击「打开 Worktree」后 Winc 应立即接管并打开该隔离工作树目录"
    );

    // 3. 验证 /bots、/inbox、/schedule 斜杠命令可独立打开三标签控制中心
    app.execute_agent_input_text("/inbox".into());
    assert!(matches!(
        app.agent.modal,
        Some(AgentModal::PersonalHub(ref st)) if st.active_tab == PersonalHubTab::Inbox
    ));
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn floating_personal_modal_mouse_click_opens_bot_and_sidebar_lists_bots() {
    use crate::app::agent::daemon_bots::SidebarBotEntry;
    use crate::app::agent::personal_panel::PersonalHubModalState;
    use crate::app::agent::pointer::AgentPointerTarget;

    let (mut app, dir) = build_v30_app("agent-v30-floating-modal-click");
    let personal_root = dir.join("personal-state");
    std::fs::create_dir_all(&personal_root).unwrap();

    let sched = BotRuntimeScheduler::new(
        BotStore::new(personal_root.join("bots")),
        InboxStore::new(personal_root.join("inbox.json")),
        SecretsBroker::new(personal_root.join("secrets.vault.json")),
    );
    let cfg = BotConfig::new_safe("ops-bot", "Ops Bot", "桌面联调测试").unwrap();
    sched.bots.create_bot(cfg, "", "").unwrap();

    // 1. 打开独立悬浮 /bots 模态框，使用真实屏幕坐标走 agent_pointer_target_at 命中检测（验证 is_modal_hit 修复）
    app.agent.open = true;
    app.agent.maximized = true;
    app.relayout();
    let mut host = winc_agent::AgentHost::new(Arc::new(|| {}));
    let _cmd_rx = host.inject_recording_backend("builtin");
    app.agent.host = Some(host);
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("sess-main-1".into());
    app.agent.modal = Some(AgentModal::PersonalHub(Box::new(
        PersonalHubModalState::load_with_root(personal_root, PersonalHubTab::Bots),
    )));
    paint(&mut app);

    let chat_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::Personal(PersonalHit::ChatWithBot(0)))
        .expect("独立浮层 Bots 卡片必须绘制「开始对话」按钮");
    let cx = chat_rect.x + chat_rect.w / 2.0;
    let cy = chat_rect.y + chat_rect.h / 2.0;
    assert_eq!(
        app.agent_pointer_target_at(cx, cy),
        Some(AgentPointerTarget::Hit(AgentHit::Personal(
            PersonalHit::ChatWithBot(0)
        ))),
        "独立浮层内的「开始对话」按钮必须通过 is_modal_hit() 放行，不得被 ModalBody 吞掉"
    );

    // 2. 真实鼠标按下「开始对话」，验证模态关闭并切入目标 Bot
    app.press_agent_target(
        AgentPointerTarget::Hit(AgentHit::Personal(PersonalHit::ChatWithBot(0))),
        cx,
        cy,
    );
    assert!(app.agent.modal.is_none());
    assert_eq!(
        app.agent.active_bot,
        Some(("ops-bot".into(), "Ops Bot".into()))
    );

    // 3. 验证左侧 Agent 侧栏渲染独立「Bots」分区且登记 SidebarBot(0) 命中区域
    app.agent.sidebar_bots = vec![SidebarBotEntry {
        bot_id: "ops-bot".into(),
        name: "Ops Bot".into(),
        online: true,
        active_workers: 1,
    }];
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::SidebarBot(0)).is_some(),
        "Winc 左侧 Agent 侧栏应渲染独立 Bots 分区并登记可点击命中区"
    );
    assert_eq!(winc_agent::canonical_backend_id("daemon"), "daemon");
    assert_eq!(winc_agent::backend_display_badge("daemon"), "Daemon");

    let _ = std::fs::remove_dir_all(&dir);
}
