//! 【Winc Agent】【历史会话删除回归测试】覆盖：
//! 1. 侧栏历史冷会话右键菜单提供删除项，已打开标签菜单不提供删除项；
//! 2. /sessions 选择器仅对未激活历史行渲染删除按钮，点击后进入确认框；
//! 3. 活跃会话拒绝删除并提示，冷会话删除后移除本地文件与内存缓存并给出结果提示。

use std::fs;
use std::path::{Path, PathBuf};

use winc_agent::acp::SessionSummary;

use super::*;
use crate::app::agent::context_menu::{AgentMenuCommand, AgentMenuTarget};
use crate::app::agent::{AgentHit, AgentPickerKind};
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
    assert_eq!(
        AgentMenuCommand::DeleteSession.label(),
        winc_i18n::t!("agent-menu-delete-session")
    );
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
