//! 【Winc Agent】【会话菜单回归】检查下拉入口的布局、后端可用性和弹窗切换。

use super::*;
use crate::app::AgentFocus;

/// 【Winc Agent】【菜单点击】按 app 当前帧的命中区域点击 hit 并重绘，无返回值。
fn press(app: &mut App, hit: AgentHit) {
    let rect = app
        .hits
        .agent
        .hit_rect(hit)
        .unwrap_or_else(|| panic!("缺少 {hit:?}"));
    let point = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    assert_eq!(app.hits.agent.hit_at(point.0, point.1), Some(hit));
    click(app, point);
    paint(app);
}

/// 【Winc Agent】【菜单布局】检查 app 在显示或隐藏会话树 tree 时的工具、搜索框和卡片边界，无返回值。
fn check_menu(app: &App, tree: bool) {
    let hits = &app.hits.agent;
    let card = hits.modal_card.unwrap();
    let search = hits.hit_rect(AgentHit::PickerSearchField).unwrap();
    let usage = hits.hit_rect(AgentHit::PickerUsage).unwrap();
    let branch = hits.hit_rect(AgentHit::PickerSessionTree);
    assert_eq!(branch.is_some(), tree);
    if let Some(rect) = branch {
        assert!(rect.right() <= usage.x);
    }
    for hit in [AgentHit::PickerSessionTree, AgentHit::PickerUsage] {
        if let Some(r) = hits.hit_rect(hit) {
            assert!(hit.is_modal_hit() && hit.has_tooltip() && hit.is_pointer());
            assert!(r.x >= card.x && r.right() <= card.right());
            assert!(r.y >= card.y && r.bottom() <= search.y);
        }
    }
}

/// 【Winc Agent】【多标签】无参数，验证统计入口沿用当前后端，切回内置标签后可访问会话树，无返回值。
#[test]
fn session_actions_follow_the_active_tab_without_starting_a_backend() {
    let dir = sample_folder("session-actions-tabs");
    let mut app = app_with(&dir.join("short.rs"), true);
    open_agent_for_test(&mut app);
    app.agent.transcript.session_id = Some("local".into());
    app.agent.transcript.title = Some("检查构建日志".into());
    app.switch_agent_backend_tab_offline("codex", None, None);
    app.agent.transcript.title = Some("整理调试记录".into());
    app.agent.transcript.session_id = Some("external".into());
    app.agent.connecting = false;
    app.agent.width = 320.0;
    app.relayout();
    paint(&mut app);
    // 1. 【Winc Agent】【打开统计】窄停靠栏的下拉箭头保留，打开菜单不重连 ACP
    let strip = app.hits.agent.agent_tab_strip;
    let active = app.hits.agent.hit_rect(AgentHit::AgentTab(1)).unwrap();
    assert!(active.w >= 44.0 && active.w <= strip.w);
    // 两个标签都应能完整滚入视口，最大偏移不超过一个视口加标签间距
    assert!(app.agent.agent_tabs_max_scroll <= strip.w + winc_theme::TAB_GAP + 0.5);
    assert_eq!(app.active_agent_backend_id(), "codex");
    press(&mut app, AgentHit::HeaderThreadSwitcher);
    assert_eq!(app.active_agent_backend_id(), "codex");
    check_menu(&app, false);
    shoot_if_asked(&mut app, "session-menu-acp");
    press(&mut app, AgentHit::PickerUsage);
    assert!(app.agent.modal.is_none() && app.hits.agent.modal_card.is_none());
    assert!(app.agent.workspace_ui.usage.is_some());
    assert!(!app.agent_workspace_mode() && app.layout.editor.w > 0.0);
    assert!(app.agent.host.is_none());
    press(
        &mut app,
        AgentHit::Usage(crate::app::agent::usage_stats::UsageAction::Back),
    );
    assert!(app.agent.workspace_ui.usage.is_none());
    assert_eq!(app.active_agent_backend_id(), "codex");
    // 2. 【Winc Agent】【切换标签】按实际标签切回内置会话，搜索无结果时仍能使用会话工具
    app.agent.width = 540.0;
    app.relayout();
    paint(&mut app);
    press(&mut app, AgentHit::AgentTab(0));
    assert!(app.active_agent_is_builtin());
    press(&mut app, AgentHit::HeaderThreadSwitcher);
    check_menu(&app, true);
    if let Some(AgentModal::Picker(picker)) = &mut app.agent.modal {
        picker.filter.set_text("没有匹配的历史");
    }
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::PickerItem(0)).is_none());
    check_menu(&app, true);
    press(&mut app, AgentHit::PickerSessionTree);
    assert!(app.agent.modal.is_none());
    assert_eq!(app.agent.transcript.session_id.as_deref(), Some("local"));
    let (message, error, _) = app
        .agent
        .toast
        .as_ref()
        .expect("离线时显示会话树不可用的原因");
    assert!(*error && message.contains("未连接"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【窄窗口】无参数，验证会话树沿用命令的空会话提示并保留草稿，无返回值。
#[test]
fn session_actions_keep_the_composer_and_tree_feedback_in_a_small_window() {
    let dir = sample_folder("session-actions-small");
    let mut app = app_with(&dir, false);
    open_agent_for_test(&mut app);
    app.frame.renderer = Some(offscreen(&app, (244.0, 420.0), SCALE));
    app.agent.composer.set_text("未发送的草稿");
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    app.execute_agent_input_text("/sessions".into());
    paint(&mut app);
    check_menu(&app, true);
    shoot_if_asked(&mut app, "session-menu-small");
    press(&mut app, AgentHit::PickerSessionTree);
    assert!(app.agent.modal.is_none());
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Composer));
    assert_eq!(app.agent.composer.text(), "未发送的草稿");
    let (message, error, _) = app.agent.toast.take().expect("需要无会话提示");
    assert!(error);
    app.execute_agent_input_text("/tree".into());
    assert_eq!(app.agent.toast.as_ref().unwrap().0, message);
    std::fs::remove_dir_all(dir).unwrap();
}
