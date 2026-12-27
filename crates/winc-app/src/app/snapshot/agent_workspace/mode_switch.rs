//! 【Winc Agent】【模式入口】验证底部状态栏和标签右键菜单不占用会话标签宽度。

use super::*;
use crate::app::agent::AgentModal;
use crate::app::agent::context_menu::AgentMenuCommand;
use crate::app::agent::personal_panel::{PersonalHubModalState, PersonalHubTab};

/// 【Winc Agent】【状态栏入口】检查 app 的模式开关和相邻按钮，返回模式开关的点击区域。
fn status_rect(app: &App) -> Rect {
    let item = StatusItem::WorkspaceMode;
    let bar = app.layout.status;
    let rect = app
        .hits
        .status
        .iter()
        .find(|(_, i)| *i == item)
        .expect("状态栏应显示目标模式")
        .0;
    assert!(rect.x >= bar.x && rect.right() <= bar.right());
    assert!(rect.y >= bar.y && rect.bottom() <= bar.bottom());
    for (other, id) in &app.hits.status {
        if *id != item {
            assert!(other.right() <= rect.x || other.x >= rect.right());
        }
    }
    if let Some(editor) = app
        .hits
        .agent
        .hit_rect(AgentHit::Workspace(Action::ToggleEditor))
    {
        assert!(editor.x >= bar.x && editor.right() <= rect.x);
    }
    let hover = app.hover_at(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    assert_eq!(hover, Hover::Status(item));
    assert!(hover.has_tooltip());
    rect
}

/// 【Winc Agent】【点击切换】在 app 的状态栏按下并松开鼠标，检查只切换一次，无返回值。
pub(super) fn click_status(app: &mut App) {
    let rect = status_rect(app);
    let was_agent = app.agent_workspace_mode();
    app.on_mouse_move(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    assert_eq!(app.agent_workspace_mode(), was_agent);
    app.on_mouse_up(MouseButton::Left);
    paint(app);
    assert_ne!(app.agent_workspace_mode(), was_agent);
}

/// 【Winc Agent】【窄栏切换】无参数，检查窄停靠栏的可用宽度、编辑器开关和模式往返，无返回值。
#[test]
fn status_switch_preserves_docked_tabs_and_fits_small_windows() {
    let dir = sample_folder("mode-status-tabs");
    let mut app = app_with(&dir.join("short.rs"), true);
    app.agent.open = true;
    app.agent.width = 320.0;
    app.agent.transcript.session_id = Some("local".into());
    app.switch_agent_backend_tab_offline("codex", None, None);
    app.agent.transcript.session_id = Some("external".into());
    app.agent.transcript.title = Some("核对并行任务的日志".into());
    app.agent.composer.set_text("保留输入");
    paint(&mut app);
    // 1. 【Winc Agent】【停靠布局】标签一直排到下拉箭头、新建和停靠按钮旁边
    let strip = app.hits.agent.agent_tab_strip;
    let dock = app.hits.agent.hit_rect(AgentHit::HeaderDockSide).unwrap();
    let new = app.hits.agent.hit_rect(AgentHit::HeaderNewThread).unwrap();
    assert!(strip.w > 190.0);
    assert!((dock.x - new.right() - 4.0).abs() < 0.5);
    assert!((app.layout.agent.right() - dock.right() - 12.0).abs() < 0.5);
    let wide = status_rect(&app);
    shoot_if_asked(&mut app, "mode-dock");
    // 2. 【Winc Agent】【双向切换】侧栏收起时仍能恢复原停靠布局和活动会话
    click_status(&mut app);
    app.toggle_sidebar();
    paint(&mut app);
    assert_eq!(app.layout.agent_navigation.w, 0.0);
    assert_eq!(status_rect(&app).right(), wide.right());
    click_status(&mut app);
    assert!(app.agent.open && app.agent.host.is_none());
    assert_eq!(app.active_agent_backend_id(), "codex");
    assert_eq!(app.agent_open_tabs().len(), 2);
    assert_eq!(app.agent.composer.text(), "保留输入");
    assert_eq!(app.hits.agent.agent_tab_strip.w, strip.w);
    // 3. 【Winc Agent】【窄窗口】切换按钮收起文字，对话和编辑区都能返回 IDE
    click_status(&mut app);
    app.frame.renderer = Some(offscreen(&app, (244.0, 420.0), SCALE));
    paint(&mut app);
    assert!(status_rect(&app).w < wide.w);
    shoot_if_asked(&mut app, "mode-compact");
    activate(&mut app, Action::ToggleEditor);
    assert!(app.agent_workspace_mode() && app.layout.editor.w > 0.0);
    click_status(&mut app);
    assert!(!app.agent.open && app.layout.editor.w > 0.0);
    assert!(status_rect(&app).w < wide.w);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【右键切换】无参数，隐藏状态栏后从会话标题和非活动标签切换，保持当前对话，无返回值。
#[test]
fn title_and_tab_menus_switch_modes_with_hidden_status() {
    let dir = sample_folder("mode-menu-hidden-status");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.status_bar = Some(false);
    app.agent.open = true;
    app.agent.transcript.session_id = Some("first".into());
    for (target, to_agent) in [
        (AgentHit::HeaderThreadSwitcher, true),
        (AgentHit::AgentTab(0), false),
    ] {
        if !to_agent {
            app.switch_agent_backend_tab_offline("codex", None, None);
            app.agent.transcript.session_id = Some("second".into());
        }
        paint(&mut app);
        assert!(
            !app.hits
                .status
                .iter()
                .any(|(_, i)| *i == StatusItem::WorkspaceMode)
        );
        let sid = app.agent.transcript.session_id.clone();
        let rect = app.hits.agent.hit_rect(target).unwrap();
        right_click(&mut app, (rect.x + 12.0, rect.y + rect.h / 2.0));
        let cmd = MenuCommand::Agent(AgentMenuCommand::SwitchMode { to_agent });
        assert!(menu_commands(&app).contains(&(cmd, true)));
        if to_agent {
            shoot_if_asked(&mut app, "mode-title-menu");
        }
        app.run_menu_command(cmd);
        assert_eq!(app.agent_workspace_mode(), to_agent);
        assert_eq!(app.agent.transcript.session_id, sid);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【工作区导航】无参数，验证禁用入口、关闭导航页面和恢复 IDE 的行为，无返回值。
#[test]
fn mode_switch_respects_disabled_entry_and_leaves_navigation_pages() {
    let dir = sample_folder("mode-status-page");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.agent_enabled = Some(false);
    paint(&mut app);
    assert!(
        !app.hits
            .status
            .iter()
            .any(|(_, i)| *i == StatusItem::WorkspaceMode)
    );
    app.agent.open = true;
    app.set_agent_workspace_mode(true);
    let mut hub =
        PersonalHubModalState::load_with_root(dir.join("state"), PersonalHubTab::Settings);
    hub.page = true;
    app.agent.modal = Some(AgentModal::PersonalHub(Box::new(hub)));
    paint(&mut app);
    assert!(app.hub_page().is_some());
    click_status(&mut app);
    assert!(app.agent.modal.is_none());
    assert!(app.agent.open && app.layout.editor.w > 0.0);
    std::fs::remove_dir_all(dir).unwrap();
}
