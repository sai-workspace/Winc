//! 【Winc Agent】【历史会话删除回归测试】覆盖：
//! 1. 侧栏历史冷会话右键菜单提供删除项，已打开标签菜单不提供删除项；
//! 2. /sessions 选择器仅对未激活历史行渲染删除按钮，点击后进入确认框；
//! 3. 会话选择器支持勾选多条冷历史并发起批量确认；
//! 4. 活跃会话拒绝删除并提示，冷会话删除后移除本地文件与内存缓存并给出结果提示。

use std::fs;
use std::path::{Path, PathBuf};

use winc_agent::acp::SessionSummary;

use super::*;
use crate::app::agent::context_menu::{AgentMenuCommand, AgentMenuTarget};
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};

/// 创建测试专用唯一临时目录。
fn test_temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "winc-agent-del-{tag}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

/// 在临时会话根目录写入一份最小可解析的内置会话 JSONL 文件。
fn write_builtin_session(root: &Path, session_id: &str) -> PathBuf {
    let bucket = root.join("test-bucket");
    fs::create_dir_all(&bucket).expect("create bucket");
    let path = bucket.join(format!("{session_id}.jsonl"));
    let header = format!(
        r#"{{"type":"session","version":3,"id":"{session_id}","timestamp":"2026-01-01T00:00:00Z","cwd":"/tmp"}}"#
    );
    fs::write(&path, format!("{header}\n")).expect("write session");
    path
}

/// 构造指定后端的历史会话摘要。
fn summary(session_id: &str, title: &str, backend: &str) -> SessionSummary {
    SessionSummary {
        session_id: session_id.to_owned(),
        cwd: "/tmp".to_owned(),
        title: title.to_owned(),
        updated_at: "2026-01-01T00:00:00Z".to_owned(),
        backend: backend.to_owned(),
        parent_session_id: None,
    }
}

/// 构造打开 Agent 最大化面板的测试应用。
fn build_delete_app(name: &str) -> App {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.relayout();
    app
}

/// 展开 /sessions 选择器中被折叠的「更多历史会话」条目。
fn expand_session_picker_history(app: &mut App) {
    let pos = match &app.agent.modal {
        Some(AgentModal::Picker(picker)) => picker
            .filtered_indices()
            .iter()
            .position(|&orig| {
                picker.items[orig].id == crate::app::agent::modals::SESSION_PICKER_MORE_ID
            })
            .expect("collapsed session picker should contain more history row"),
        _ => panic!("expected session picker modal"),
    };
    app.handle_agent_hit_click(AgentHit::PickerItem(pos), 0.0, 0.0);
    assert!(
        matches!(&app.agent.modal, Some(AgentModal::Picker(picker)) if picker.session_more_expanded),
        "clicking more history row should expand the picker"
    );
}

#[test]
fn thread_row_menu_exposes_delete_only_for_inactive_history_rows() {
    let mut app = build_delete_app("agent-v32-row-menu-delete");
    app.agent.recent_sessions = vec![summary("sid-cold", "Cold Session", "builtin")];
    app.agent.transcript.session_id = Some("sid-active".into());

    let rows = app.agent_thread_rows();
    let cold_idx = rows
        .iter()
        .position(|row| row.tab_key.is_none() && row.session_id == "sid-cold")
        .expect("cold history row");
    let active_idx = rows
        .iter()
        .position(|row| row.tab_key.is_some() && row.session_id == "sid-active")
        .expect("active row");

    let cold_menu = app.build_agent_context_menu(&AgentMenuTarget::ThreadRow { row_idx: cold_idx });
    assert!(
        cold_menu.iter().any(|entry| matches!(
            entry,
            MenuEntry::Item(MenuCommand::Agent(AgentMenuCommand::DeleteSession), true)
        )),
        "cold history row menu must expose DeleteSession"
    );
    let active_menu = app.build_agent_context_menu(&AgentMenuTarget::ThreadRow {
        row_idx: active_idx,
    });
    assert!(
        !active_menu.iter().any(|entry| matches!(
            entry,
            MenuEntry::Item(MenuCommand::Agent(AgentMenuCommand::DeleteSession), _)
        )),
        "active tab menu must not expose DeleteSession"
    );
    assert!(
        cold_menu.iter().any(|entry| matches!(
            entry,
            MenuEntry::Item(MenuCommand::Agent(AgentMenuCommand::SelectSession), true)
        )),
        "cold history row menu must expose SelectSession"
    );
    assert_eq!(
        AgentMenuCommand::DeleteSession.label(),
        winc_i18n::t!("agent-menu-delete-session")
    );
}

/// 【Winc Agent】【侧栏多选回归】验证侧栏冷历史会话多选态、操作条与批量删除确认入口。
///
/// 参数:
/// - 无。
///
/// 返回:
/// - 无返回值。
#[test]
fn sidebar_cold_history_rows_support_multiselect_and_batch_delete() {
    let mut app = build_delete_app("agent-v32-sidebar-multiselect");
    app.agent.recent_sessions = vec![
        summary("sid-cold-1", "Cold One", "builtin"),
        summary("sid-cold-2", "Cold Two", "builtin"),
    ];
    app.agent.transcript.session_id = Some("sid-active".into());
    paint(&mut app);

    let cold_indices: Vec<usize> = app
        .agent_thread_rows()
        .iter()
        .enumerate()
        .filter(|(_, row)| row.session_id == "sid-cold-1" || row.session_id == "sid-cold-2")
        .map(|(idx, _)| idx)
        .collect();
    assert_eq!(cold_indices.len(), 2, "both cold sessions should be listed");
    for idx in cold_indices {
        app.toggle_sidebar_session_selection_at_row(idx);
    }
    assert_eq!(app.agent.sidebar_selected_sessions.len(), 2);

    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::SidebarDeleteSelected).is_some(),
        "selection bar must expose batch delete action"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::SidebarClearSelection).is_some(),
        "selection bar must expose cancel action"
    );
    app.handle_agent_hit_click(AgentHit::SidebarDeleteSelected, 0.0, 0.0);
    assert!(
        app.overlays.alert.is_some(),
        "sidebar batch delete must ask for confirmation"
    );
    app.handle_agent_hit_click(AgentHit::SidebarClearSelection, 0.0, 0.0);
    assert!(app.agent.sidebar_selected_sessions.is_empty());
}

#[test]
fn session_picker_renders_delete_only_for_history_rows_and_click_confirms() {
    let mut app = build_delete_app("agent-v32-picker-delete");
    app.agent.recent_sessions = vec![
        summary("sid-active", "Active Session", "builtin"),
        summary("sid-cold", "Cold Session", "builtin"),
    ];
    app.agent.transcript.session_id = Some("sid-active".into());
    app.open_agent_picker(AgentPickerKind::Session);
    expand_session_picker_history(&mut app);
    paint(&mut app);

    let del_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerItemDelete(1))
        .expect("cold history row must expose delete button");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::PickerItemDelete(0))
            .is_none(),
        "active tab row must not expose delete button"
    );
    let del_pt = (del_rect.x + del_rect.w / 2.0, del_rect.y + del_rect.h / 2.0);
    assert_eq!(
        app.hits.agent.hit_at(del_pt.0, del_pt.1),
        Some(AgentHit::PickerItemDelete(1)),
        "delete button must win hit test over the whole row"
    );
    click(&mut app, del_pt);
    assert!(
        app.overlays.alert.is_some(),
        "clicking picker delete button must open confirmation alert"
    );
    assert!(
        app.agent
            .recent_sessions
            .iter()
            .any(|s| s.session_id == "sid-cold"),
        "session must remain until confirmation is accepted"
    );
}

/// 【Winc Agent】【会话批量删除回归】验证会话选择器多选冷历史并显示批量确认按钮。
///
/// 参数:
/// - 无。
///
/// 返回:
/// - 无返回值。
#[test]
fn session_picker_multiselects_cold_history_and_opens_batch_confirmation() {
    let mut app = build_delete_app("agent-v32-picker-batch-delete");
    app.agent.recent_sessions = vec![
        summary("sid-active", "Active Session", "builtin"),
        summary("sid-cold-1", "Cold Session One", "builtin"),
        summary("sid-cold-2", "Cold Session Two", "builtin"),
    ];
    app.agent.transcript.session_id = Some("sid-active".into());
    app.open_agent_picker(AgentPickerKind::Session);
    expand_session_picker_history(&mut app);
    paint(&mut app);

    for session_id in ["sid-cold-1", "sid-cold-2"] {
        let row = match &app.agent.modal {
            Some(AgentModal::Picker(picker)) => picker
                .filtered_indices()
                .iter()
                .position(|&index| picker.items[index].id == format!("builtin|{session_id}"))
                .expect("cold history row should be in the picker"),
            _ => unreachable!(),
        };
        let checkbox = AgentHit::PickerItemSelect(row);
        let rect = app
            .hits
            .agent
            .hit_rect(checkbox)
            .expect("cold history row should expose a checkbox");
        app.handle_agent_hit_click(
            checkbox,
            rect.x + rect.w / 2.0,
            rect.y + rect.h / 2.0,
        );
        paint(&mut app);
    }

    let Some(AgentModal::Picker(picker)) = &app.agent.modal else {
        unreachable!()
    };
    assert_eq!(picker.selected_session_ids.len(), 2);
    for hit in [AgentHit::PickerSessionTree, AgentHit::PickerUsage] {
        assert!(app.hits.agent.hit_rect(hit).is_none());
    }
    assert!(picker.selected_session_ids.contains("builtin|sid-cold-1"));
    assert!(picker.selected_session_ids.contains("builtin|sid-cold-2"));

    let bulk = AgentHit::PickerDeleteSelected;
    let rect = app
        .hits
        .agent
        .hit_rect(bulk)
        .expect("selected sessions should expose a batch delete action");
    app.handle_agent_hit_click(bulk, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    assert!(app.overlays.alert.is_some(), "batch delete should ask for confirmation");
    assert_eq!(app.agent.recent_sessions.len(), 3, "confirmation must precede deletion");
}

#[test]
fn active_session_delete_is_rejected_and_cold_delete_removes_file_and_cache() {
    let mut app = build_delete_app("agent-v32-delete-exec");
    app.agent.recent_sessions = vec![summary("sid-active", "Active Session", "builtin")];
    app.agent.transcript.session_id = Some("sid-active".into());
    app.confirm_delete_agent_session("builtin", "sid-active", "Active Session");
    assert!(app.overlays.alert.is_none());
    assert_eq!(
        app.status.message.as_deref(),
        Some(winc_i18n::t!("agent-session-delete-active-blocked"))
    );

    let root = test_temp_dir("exec");
    let file = write_builtin_session(&root, "sid-cold");
    let cold = summary("sid-cold", "Cold Session", "builtin");
    app.agent.recent_sessions = vec![cold.clone()];
    app.agent.discovered_disk_sessions = vec![cold.clone()];
    app.agent
        .host_sessions_by_backend
        .insert("builtin".into(), vec![cold.clone()]);

    app.delete_agent_session_with_sessions_dir("builtin", "sid-cold", "Cold Session", Some(&root));
    assert!(!file.exists(), "cold session file must be removed");
    assert!(app.agent.recent_sessions.is_empty());
    assert!(app.agent.discovered_disk_sessions.is_empty());
    assert!(
        app.agent
            .host_sessions_by_backend
            .get("builtin")
            .is_none_or(Vec::is_empty)
    );
    let message = app.status.message.as_deref().unwrap_or_default();
    assert!(
        message.contains("Cold Session"),
        "success flash should mention deleted title, got: {message}"
    );
    let _ = fs::remove_dir_all(&root);
}
