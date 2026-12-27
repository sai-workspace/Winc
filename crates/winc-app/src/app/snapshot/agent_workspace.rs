//! 【Winc Agent】【工作区测试】验证模式切换、会话保持和 Bot 事项隔离。

mod mode_switch;

use super::*;
use crate::app::agent::{
    AgentHit,
    bot_overview::{BotDetails, BotOverview, BotSection},
    daemon_bots::SidebarBotEntry,
    workspace_mode::WorkspaceAction as Action,
};
use winc_agent::kernel::personal::{
    BotConfig, BotRuntimeScheduler, BotStore, InboxStore, SecretsBroker, items,
};

/// 【Winc Agent】【点击操作】在 app 中点击 action 的实际位置并完成重绘，无返回值。
fn activate(app: &mut App, action: Action) {
    let rect = app
        .hits
        .agent
        .hit_rect(AgentHit::Workspace(action))
        .unwrap_or_else(|| panic!("missing {action:?}"));
    click(app, (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    paint(app);
}

/// 【Winc Agent】【模式切换】无参数，检查 IDE 文件、草稿、文件树及模式偏好可恢复，无返回值。
#[test]
fn ide_round_trip_preserves_draft_and_sidebar() {
    let dir = sample_folder("workspace-layout");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.width = 410.0;
    app.agent.composer.set_text("待发送的草稿");
    app.agent.transcript.session_id = Some("session-abc".into());
    app.agent.transcript.title = Some("检查构建结果".into());
    app.agent
        .transcript
        .push_user("看看最近一次构建的结果".into(), Vec::new());
    app.relayout();
    paint(&mut app);
    let original = app.layout.sidebar;
    let editor = app.editor.active().unwrap().id;
    mode_switch::click_status(&mut app);
    assert!(app.agent_workspace_mode() && app.state.agent_maximized && app.state.agent_open);
    assert!(app.layout.sidebar.right() > 0.0 && app.layout.editor.w == 0.0);
    assert_eq!(app.panels.sidebar.view, winc_layout::SidebarView::Files);
    assert!(app.layout.agent_navigation.w > 0.0);
    assert!(app.layout.agent_navigation.right() <= app.layout.agent.x);
    assert!(app.layout.agent.right() <= app.layout.sidebar.x);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Workspace(Action::Inbox))
            .is_some()
    );
    shoot_if_asked(&mut app, "agent-workspace");
    app.toggle_sidebar();
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::SidebarFilterInput)
            .is_none()
    );
    app.toggle_sidebar();
    paint(&mut app);
    let mut restored = blank_app(false);
    restored.state = app.state.clone();
    restored.restore_agent_for_window();
    assert!(restored.agent_workspace_mode());
    activate(&mut app, Action::SwitchMode);
    assert!(!app.state.agent_maximized && !app.agent_workspace_mode());
    assert_eq!(app.agent.composer.text(), "待发送的草稿");
    assert_eq!(app.editor.active().unwrap().id, editor);
    assert_eq!(app.layout.sidebar.w, original.w);
    assert_eq!(app.layout.sidebar.x, original.x);
    assert!(app.layout.editor.w > 0.0);
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【Bot 切换】无参数，从隔离的 Bot 仓库读取事项并检查主页、收起与切换，无返回值。
#[test]
fn bot_has_one_chat_and_its_own_items() {
    let dir = sample_folder("bot-layout");
    let store = BotStore::new(dir.join("bots"));
    let secrets = SecretsBroker::new(dir.join("vault.json"));
    let mut app = blank_app(true);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.active_backend = "daemon".into();
    app.agent.transcript.title = Some("Bot: Scout".into());
    app.agent.transcript.session_id = Some("bot_scout".into());
    app.agent.active_bot = Some(("scout".into(), "Scout".into()));
    for (id, name) in [("scout", "Scout"), ("review", "Review"), ("docs", "Docs")] {
        store
            .create_bot(BotConfig::new_workspace(id, name, "").unwrap(), "", "")
            .unwrap();
        app.agent.sidebar_bots.push(SidebarBotEntry {
            bot_id: id.into(),
            name: name.into(),
            online: id != "docs",
            active_workers: usize::from(id == "scout"),
        });
    }
    for title in ["复查移动端布局", "整理本周构建记录", "跟进 Windows 测试"] {
        items::save(
            &store,
            "scout",
            items::Edit::Add {
                title: title.into(),
                description: "检查各窗口下的交互".into(),
                done_means: String::new(),
            },
            None,
            &secrets,
        )
        .unwrap();
    }
    app.set_agent_workspace_mode(true);
    let mut data = BotOverview::read(&store, "scout").unwrap();
    data[0].status = items::Status::InProgress;
    data[2].status = items::Status::Done;
    let id = data[0].id;
    app.agent.workspace_ui.overview.items = data;
    let scheduler = BotRuntimeScheduler::new(
        store.clone(),
        InboxStore::new(dir.join("inbox.json")),
        secrets,
    );
    app.agent.workspace_ui.overview.details = BotDetails::read(&scheduler, "scout");
    assert!(!app.agent.workspace_ui.overview.details.profile.is_empty());
    app.agent
        .transcript
        .push_user("帮我复查一下移动端的布局。".into(), Vec::new());
    shoot_if_asked(&mut app, "bot-workspace");
    assert!(app.hits.agent.overview_width > 250.0);
    assert!(
        app.agent_thread_rows()
            .iter()
            .all(|r| r.session_id != "bot_scout")
    );
    for section in [BotSection::Schedule, BotSection::Inbox, BotSection::Items] {
        activate(&mut app, Action::Section(section));
        assert_eq!(app.agent.workspace_ui.overview.section, section);
        assert_eq!(
            app.hits
                .agent
                .hit_rect(AgentHit::Workspace(Action::Item(id)))
                .is_some(),
            section == BotSection::Items
        );
    }
    activate(&mut app, Action::Item(id));
    assert_eq!(app.agent.workspace_ui.overview.selected, Some(id));
    activate(&mut app, Action::ToggleOverview);
    assert_eq!(app.hits.agent.overview_width, 0.0);
    activate(&mut app, Action::ToggleOverview);
    assert!(app.hits.agent.overview_width > 0.0);
    // 1. 【Winc Agent】【窄屏布局】导航和事项按需占满窗口，关闭后仍可继续原聊天
    app.frame.renderer = Some(offscreen(&app, (500.0, 620.0), SCALE));
    app.relayout();
    paint(&mut app);
    assert!(app.hits.agent.composer_card.is_none());
    activate(&mut app, Action::ToggleOverview);
    assert!(app.hits.agent.composer_card.is_some());
    let button = app.layout.sidebar_button;
    click(
        &mut app,
        (button.x + button.w / 2.0, button.y + button.h / 2.0),
    );
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::SidebarBot(0)).is_some());
    app.agent.sidebar_filter.set_text("review");
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::SidebarBot(0)).is_none());
    assert!(app.hits.agent.hit_rect(AgentHit::SidebarBot(1)).is_some());
    app.toggle_sidebar();
    paint(&mut app);
    assert!(app.hits.agent.composer_card.is_some());
    // 2. 【Winc Agent】【数据隔离】切换 Bot 时立即移除旧事项
    app.agent.active_bot = Some(("review".into(), "Review".into()));
    app.sync_agent_worker_scope();
    paint(&mut app);
    assert_eq!(
        app.agent.workspace_ui.overview.owner.as_deref(),
        Some("review")
    );
    assert!(app.agent.workspace_ui.overview.items.is_empty());
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Workspace(Action::Item(id)))
            .is_none()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【窄屏恢复】无参数，验证无停靠面板的 IDE 能直接进入工作区并完整恢复，无返回值。
#[test]
fn narrow_ide_opens_workspace_and_restores_editor() {
    let dir = sample_folder("agent-mode-narrow-ide");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.frame.renderer = Some(offscreen(&app, (540.0, 620.0), SCALE));
    app.config.agent_enabled = None;
    app.relayout();
    paint(&mut app);
    let initial = app.layout.editor.w;
    assert!(!app.agent.open);
    mode_switch::click_status(&mut app);
    assert!(app.agent_workspace_mode());
    assert!(app.hits.agent.composer_card.is_some());
    mode_switch::click_status(&mut app);
    assert!(!app.agent.open);
    assert_eq!(app.layout.editor.w, initial);
    assert!(app.layout.editor.w > 0.0);
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【工具侧栏】在 app 中点击 view 对应的原生页签，检查实际视图，无返回值。
fn select_tool(app: &mut App, view: winc_layout::SidebarView) {
    let (r, _) = app
        .sidebar_tabs()
        .into_iter()
        .find(|(_, tab)| *tab == view)
        .unwrap();
    click(app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
    paint(app);
    assert_eq!(app.panels.sidebar.view, view);
    assert!(app.agent_workspace_mode());
}

/// 【Winc Agent】【工作区工具】无参数，验证导航、编辑器、搜索和终端共用同一个工作区，无返回值。
#[test]
fn workspace_tools_keep_chat_and_file_accessible() {
    use winc_layout::SidebarView;
    let dir = sample_folder("agent-files");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.set_sidebar(false);
    app.agent.composer.set_text("检查当前文件");
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    select_tool(&mut app, SidebarView::Search);
    assert_eq!(app.focus, Focus::GlobalQuery);
    assert!(app.panel_parts().query.y >= app.layout.sidebar_header.bottom());
    shoot_if_asked(&mut app, "agent-search");
    select_tool(&mut app, SidebarView::Files);
    let row = tree_row_center(&app, row_of(&app, "short.rs"));
    click(&mut app, row);
    shoot_if_asked(&mut app, "agent-files");
    assert!(app.layout.editor.w > 0.0 && app.layout.agent.w > 0.0);
    assert!(app.layout.agent.right() <= app.layout.editor.x);
    assert!(app.layout.editor.right() <= app.layout.sidebar.x);
    assert!(app.hits.agent.hit_rect(AgentHit::HeaderDockSide).is_none());
    let ide_width = app.state.agent_width;
    let divider = app.layout.agent_divider;
    let chat = app.layout.agent.w;
    app.drag_agent_divider(divider.x - 26.0, divider.x, chat);
    assert!(app.layout.agent.w < chat);
    assert_eq!(app.state.agent_width, ide_width);
    assert!(!app.agent.dock_left);
    assert!(
        app.editor
            .active()
            .unwrap()
            .path
            .as_ref()
            .unwrap()
            .ends_with("short.rs")
    );
    activate(&mut app, Action::ToggleEditor);
    assert_eq!(app.layout.editor.w, 0.0);
    click(&mut app, row);
    paint(&mut app);
    assert!(app.layout.editor.w > 0.0);
    activate(&mut app, Action::Conversations);
    #[cfg(unix)]
    {
        let _term = terminal::show_terminal(&mut app, "winc $ cargo check");
        shoot_if_asked(&mut app, "agent-terminal");
        assert!(app.layout.terminal.h > 0.0 && app.layout.agent.bottom() <= app.layout.terminal.y);
        assert!(
            app.hits
                .status_buttons
                .iter()
                .any(|(_, action)| *action == winc_keymap::Action::ToggleTerminalPanel)
        );
    }
    assert_eq!(app.agent.composer.text(), "检查当前文件");
    app.frame.renderer = Some(offscreen(&app, (520.0, 720.0), SCALE));
    app.relayout();
    paint(&mut app);
    activate(&mut app, Action::ToggleEditor);
    assert!(app.layout.editor.w > 0.0 && app.layout.agent.w == 0.0);
    activate(&mut app, Action::ToggleEditor);
    assert!(app.layout.agent.w > 0.0 && app.hits.agent.composer_card.is_some());
    app.show_files();
    paint(&mut app);
    assert!(app.panels.sidebar.visible);
    app.set_agent_workspace_mode(false);
    assert!(!app.sidebar_open());
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【版本管理】无参数，在测试仓库检查原生提交视图和日志面板不遮挡对话，无返回值。
#[cfg(unix)]
#[test]
fn git_commit_and_history_fit_agent_workspace() {
    let dir = search_folder("agent-git-tools");
    if !git::make_repo(&dir) {
        return;
    }
    let mut app = app_with(&dir, true);
    app.settings_toggle(Setting::GitModule);
    if git::git_unusable(&app) {
        return;
    }
    app.config.git_log_placement = Some(winc_config::LogPlacement::Panel);
    app.git.panel.docked = true;
    app.git_refresh();
    app.agent.open = true;
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    select_tool(&mut app, winc_layout::SidebarView::Commit);
    let (pill, _) = *app
        .hits
        .status_buttons
        .iter()
        .find(|(_, action)| *action == winc_keymap::Action::GitShowLog)
        .unwrap();
    click(&mut app, (pill.x + 4.0, pill.y + pill.h / 2.0));
    shoot_if_asked(&mut app, "agent-git");
    assert!(app.layout.git_panel.h > 0.0);
    assert!(app.layout.agent.bottom() <= app.layout.git_panel.y);
    assert!(app.layout.sidebar.bottom() <= app.layout.git_panel.y);
    assert!(app.hits.agent.composer_card.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【三栏布局】无参数，验证参考尺寸下工具栏独立开关与输入框居中，无返回值。
#[test]
fn both_sides_are_independent() {
    let dir = sample_folder("agent-columns");
    let mut app = app_with(&dir, false);
    app.frame.renderer = Some(offscreen(&app, (2000.0, 1228.0), SCALE));
    app.agent.open = true;
    app.agent.active_backend = "codex".into();
    app.agent.transcript.session_id = Some("test-chat".into());
    app.agent.transcript.title = Some("Project".into());
    app.agent.fallback_model_name = "gpt-5.3-codex".into();
    app.agent.sidebar_bots.push(SidebarBotEntry {
        bot_id: "studio".into(),
        name: "Studio".into(),
        online: true,
        active_workers: 0,
    });
    app.set_agent_workspace_mode(true);
    shoot_if_asked(&mut app, "three-columns");
    let rail = app.layout.agent_navigation;
    let tool = app.layout.sidebar;
    assert!(rail.w > 300.0 && tool.w > 300.0);
    let card = app.hits.agent.composer_card.unwrap();
    assert!((card.x + card.w / 2.0 - 1000.0).abs() < 5.0);
    assert!(app.hits.agent.hit_rect(AgentHit::SidebarBot(0)).is_some());
    activate(&mut app, Action::ToggleTools);
    assert!(app.layout.sidebar.right() <= 0.0);
    assert_eq!(app.layout.agent_navigation.w, rail.w);
    activate(&mut app, Action::ToggleTools);
    assert_eq!(app.layout.sidebar.x, tool.x);
    // 1. 【Winc Agent】【工具宽度】左拖右栏时扩大工具区，导航位置保持不变
    let edge = app.layout.splitter;
    let start = edge.x + edge.w / 2.0;
    app.on_mouse_move(start, 180.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(start - 64.0, 180.0);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(app.layout.sidebar.w, tool.w + 64.0);
    assert_eq!(app.layout.agent_navigation.w, rail.w);
    app.toggle_sidebar();
    paint(&mut app);
    assert_eq!(app.layout.agent_navigation.w, 0.0);
    assert_eq!(app.layout.sidebar.x, tool.x - 64.0);
    app.frame.renderer = Some(offscreen(&app, (520.0, 700.0), SCALE));
    app.relayout();
    paint(&mut app);
    assert_eq!(app.layout.sidebar.w, 520.0);
    activate(&mut app, Action::ToggleTools);
    assert!(app.hits.agent.composer_card.is_some());
    activate(&mut app, Action::ToggleTools);
    assert_eq!(app.layout.sidebar.w, 520.0);
    activate(&mut app, Action::ToggleTools);
    app.toggle_sidebar();
    shoot_if_asked(&mut app, "navigation-narrow");
    assert!(app.hits.agent.hit_rect(AgentHit::SidebarBot(0)).is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【会话仓库】验证历史会话、标签切换和返回 IDE 时右栏始终对应当前目录
#[cfg(unix)]
#[test]
fn git_panel_follows_agent_session_directory() {
    let ide = search_folder("agent-git-ide");
    let project = search_folder("agent-git-project");
    let empty = sample_folder("agent-git-empty");
    if !git::make_repo(&ide) || !git::make_repo(&project) {
        return;
    }
    std::fs::write(project.join("agent-only.txt"), "change").unwrap();
    let mut app = app_with(&ide, false);
    app.agent.open = true;
    app.set_agent_workspace_mode(true);

    // 1. 从历史会话的子目录打开右侧 Git，保留 IDE 的目录
    app.switch_agent_backend_tab_offline(
        "builtin",
        Some("project".into()),
        Some(project.join("src").to_string_lossy().into_owned()),
    );
    app.agent.transcript.session_id = Some("project".into());
    let tab = app.agent.active_tab_key.clone();
    paint(&mut app);
    activate(&mut app, Action::GitTab);
    assert_eq!(app.editor.root(), Some(ide.as_path()));
    assert_eq!(app.git.root.as_ref(), Some(&project));
    assert!(app.commit_shown());
    assert!(app.git.status.as_ref().is_some_and(|status| {
        status.entries.iter().any(|entry| entry.path.ends_with("agent-only.txt"))
    }));

    // 2. 面板保持打开，切换到非仓库目录，再切回原会话
    app.switch_agent_backend_tab_offline(
        "builtin",
        Some("empty".into()),
        Some(empty.to_string_lossy().into_owned()),
    );
    paint(&mut app);
    app.poll_git();
    assert!(app.git.root.is_none() && app.git.repositories.is_empty());
    assert!(app.commit_shown());
    assert_eq!(app.repository_input_path("."), Some(empty.clone()));
    app.activate_agent_tab_by_key(&tab);
    paint(&mut app);
    assert_eq!(app.git.root.as_ref(), Some(&project));
    assert!(app.commit_shown());

    // 3. 返回 IDE 后只显示原来的仓库
    app.set_agent_workspace_mode(false);
    paint(&mut app);
    assert_eq!(app.git.root.as_ref(), Some(&ide));
    assert_eq!(app.git.repositories, std::slice::from_ref(&ide));
    for dir in [ide, project, empty] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// 【Winc Agent】【恢复仓库】验证后台发现的 IDE 子仓库和提交草稿随模式切换恢复
#[cfg(unix)]
#[test]
fn agent_git_restores_nested_ide_repository_and_draft() {
    let ide = sample_folder("agent-git-nested-ide");
    let project = search_folder("agent-git-independent");
    let selected = ide.join("projects/b");
    for path in [ide.join("projects/a"), selected.clone(), project.clone()] {
        std::fs::create_dir_all(path.join("src")).unwrap();
        std::fs::write(path.join("src/main.rs"), "fn main() { }\n").unwrap();
        if !git::make_repo(&path) {
            return;
        }
    }
    // 1. 第二层仓库仅由后台扫描发现，选择第二个仓库并写入草稿
    let mut app = app_with(&ide, false);
    app.config.repository_scan_depth = Some(2);
    app.settings_toggle(Setting::GitModule);
    app.poll_git();
    assert_eq!(app.git.repositories.len(), 2);
    app.git_switch_repository(1);
    assert_eq!(app.git.root.as_ref(), Some(&selected));
    app.git.commit.message.set_text("IDE 草稿");

    // 2. 停靠模式沿用 IDE，进入 Agent 模式后切换到独立仓库
    app.agent.open = true;
    app.switch_agent_workspace(project.clone());
    paint(&mut app);
    assert_eq!(app.git.root.as_ref(), Some(&selected));
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    select_tool(&mut app, winc_layout::SidebarView::Commit);
    assert_eq!(app.git.repositories, std::slice::from_ref(&project));
    assert_eq!(app.git.root.as_ref(), Some(&project));
    assert!(app.git.commit.message.text().is_empty());
    app.git.commit.message.set_text("Agent 草稿");

    // 3. 后台扫描结束后恢复原仓库，两个项目的草稿各自保留
    app.set_agent_workspace_mode(false);
    app.poll_git();
    assert_eq!(app.git.root.as_ref(), Some(&selected));
    assert_eq!(app.git.commit.message.text(), "IDE 草稿");
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    assert_eq!(app.git.root.as_ref(), Some(&project));
    assert_eq!(app.git.commit.message.text(), "Agent 草稿");
    for dir in [ide, project] {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// 【Winc Agent】【多仓库】无参数，从默认关闭的 Git 入口打开三个子仓库并切换，检查两侧导航互不替换，无返回值。
#[cfg(unix)]
#[test]
fn git_entry_opens_clean_sibling_repositories() {
    use crate::app::CommitTarget;
    let dir = sample_folder("agent-parent");
    for name in ["Winc", "sai", "sai-mobile"] {
        let path = dir.join(name);
        std::fs::create_dir_all(path.join("src")).unwrap();
        std::fs::write(path.join("src/main.rs"), "fn main() { }\n").unwrap();
        if !git::make_repo(&path) {
            return;
        }
        git::git_in(&path, &["restore", "src/main.rs"]);
        git::git_in(
            &path,
            &[
                "branch",
                "-m",
                "feat/interactive-worker-gui-with-long-branch-name",
            ],
        );
        git::git_in(&path, &["branch", "baseline"]);
        git::git_in(&path, &["branch", "--set-upstream-to=baseline"]);
        git::git_in(
            &path,
            &["commit", "--allow-empty", "-qm", "test: advance branch"],
        );
        std::fs::remove_file(path.join("src/new.rs")).unwrap();
    }
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    assert!(!app.git_enabled());
    activate(&mut app, Action::GitTab);
    assert!(app.git_enabled());
    if git::git_unusable(&app) {
        return;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    loop {
        app.poll_git();
        paint(&mut app);
        if app
            .hits
            .commit
            .iter()
            .filter(|(_, target)| {
                matches!(
                    target,
                    CommitTarget::CurrentBranch | CommitTarget::OtherBranch(_)
                )
            })
            .count()
            == 3
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "missing repository rows: {:?}, hits: {:?}",
            app.git.repositories,
            app.hits.commit
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(app.commit_shown());
    assert_eq!(app.quiet_repositories(), (0, true));
    shoot_if_asked(&mut app, "agent-sibling-repositories");
    activate(&mut app, Action::GitScope);
    assert!(!app.commit_shows_others());
    assert!(
        app.hits
            .commit
            .iter()
            .all(|(_, target)| !matches!(target, CommitTarget::OtherRepository(_)))
    );
    activate(&mut app, Action::GitScope);
    assert!(app.commit_shows_others());
    for (branch, target) in &app.hits.commit {
        if matches!(
            target,
            CommitTarget::CurrentBranch | CommitTarget::OtherBranch(_)
        ) {
            assert!(branch.right() <= app.layout.sidebar.right() - 24.0);
        }
    }
    let (row, _) = *app
        .hits
        .commit
        .iter()
        .find(|(_, target)| *target == CommitTarget::OtherRepository(1))
        .unwrap();
    let target = app.git.repositories[1].clone();
    click(&mut app, (row.x + 36.0, row.y + row.h * 0.5));
    paint(&mut app);
    assert_eq!(app.git.root.as_ref(), Some(&target));
    activate(&mut app, Action::ToggleTools);
    assert!(!app.commit_shown());
    activate(&mut app, Action::ToggleTools);
    assert!(app.commit_shown());
    assert!(app.layout.agent_navigation.w > 0.0 && app.hits.agent.composer_card.is_some());
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【状态标识】无参数，验证空闲标签回收前缀空间，状态点和 Bot 入口保留点击区域，无返回值。
#[test]
fn session_icons_keep_state_and_navigation_distinct() {
    for (dark, width) in [(false, 1450.0), (true, 930.0)] {
        let mut app = blank_app(dark);
        app.frame.renderer = Some(offscreen(&app, (width, 760.0), SCALE));
        app.agent.open = true;
        app.agent.activated = true;
        app.agent.connecting = false;
        app.agent.transcript.title = Some("项目结构与构建".into());
        app.agent.transcript.session_id = Some("active".into());
        app.agent.fallback_model_name = "workbuddy/hy4flash-free (opus)".into();
        app.set_agent_workspace_mode(true);
        paint(&mut app);
        let switcher = |app: &App| {
            app.hits
                .agent
                .hit_rect(AgentHit::HeaderThreadSwitcher)
                .unwrap()
        };
        let idle = switcher(&app);
        let theme = if dark { "dark" } else { "light" };
        shoot_if_asked(&mut app, &format!("icons-{theme}"));
        app.agent.busy = true;
        paint(&mut app);
        let working = switcher(&app);
        assert_eq!(working.x, idle.x);
        assert!(working.w > idle.w);
        shoot_if_asked(&mut app, &format!("icons-busy-{theme}"));
        app.agent.busy = false;
        paint(&mut app);
        assert_eq!(switcher(&app).w, idle.w);
        for action in [
            Action::Conversations,
            Action::ManageBots,
            Action::Schedule,
            Action::Filters,
        ] {
            let hit = AgentHit::Workspace(action);
            let r = app.hits.agent.hit_rect(hit).unwrap();
            assert_eq!(
                app.hits.agent.hit_at(r.x + r.w / 2.0, r.y + r.h / 2.0),
                Some(hit)
            );
        }
    }
}
