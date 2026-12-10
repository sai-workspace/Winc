//! 【Winc Agent】【首次打开面板零阻塞与事件流优先级回归测试】覆盖：
//! 1. `open_agent` 首次打开不阻塞等待磁盘全量扫描，立即完成布局与 `code_mode_loaded` 初始化；
//! 2. `handle_discovered_disk_sessions` 与 `AcpEvent::SessionsListed` 均走纯内存合并，不重复读盘；
//! 3. `AcpEvent::Initialized` 对内置内核优先发送 `NewSession` 且不排入阻塞内核循环的 `ListSessions`；
//!    对外部 ACP 后端则严格先发 `NewSession` 再发 `ListSessions`。

use std::sync::Arc;
use std::time::Instant;

use winc_agent::AgentHost;
use winc_agent::acp::{AcpCommand, AcpEvent, SessionSummary};

use super::*;

#[test]
fn open_agent_returns_fast_and_merges_async_discovered_sessions_in_memory() {
    let dir = sample_folder("agent-v23-startup-fast");
    let mut app = app_with(&dir, false);
    app.agent.open = false;

    // 1. 首次打开 Agent 面板：后端与多后端历史发现均走后台线程，UI 主线程不阻塞
    let t0 = Instant::now();
    app.open_agent();
    let elapsed_ms = t0.elapsed().as_millis();
    assert!(app.agent.open, "open_agent 应立即打开面板");
    assert!(
        app.agent.code_mode_loaded,
        "首次打开应单次完成 Code Mode 缓存初始化"
    );
    assert!(
        elapsed_ms < 500,
        "首次 open_agent 不应阻塞在同步磁盘全量扫描或 TLS 初始化，实际耗时={elapsed_ms}ms"
    );

    // 2. 接收后台异步扫描回传的 DiscoveredSessions 与在线后端 SessionsListed 纯内存去重合并
    app.handle_discovered_disk_sessions(vec![
        SessionSummary {
            session_id: "disk-1".into(),
            cwd: dir.to_string_lossy().into_owned(),
            title: "来自后台扫描的内置会话".into(),
            updated_at: "2026-12-09T08:00:00Z".into(),
            backend: "builtin".into(),
            parent_session_id: None,
        },
        SessionSummary {
            session_id: "disk-claude".into(),
            cwd: dir.to_string_lossy().into_owned(),
            title: "Claude 历史会话".into(),
            updated_at: "2026-12-09T09:00:00Z".into(),
            backend: "claude".into(),
            parent_session_id: None,
        },
    ]);
    assert_eq!(app.agent.recent_sessions.len(), 2);
    assert_eq!(app.agent.recent_sessions[0].session_id, "disk-claude");
    assert!(
        app.agent.last_disk_session_scan.is_some(),
        "完成后应记录冷却时间戳用于建连期去抖"
    );

    app.handle_agent_acp_event(
        "codex",
        AcpEvent::SessionsListed(vec![SessionSummary {
            session_id: "live-codex".into(),
            cwd: dir.to_string_lossy().into_owned(),
            title: "Codex 在线会话".into(),
            updated_at: "2026-12-09T10:00:00Z".into(),
            backend: "codex".into(),
            parent_session_id: None,
        }]),
    );
    assert_eq!(app.agent.recent_sessions.len(), 3);
    assert_eq!(app.agent.recent_sessions[0].session_id, "live-codex");
    assert!(app.agent.recent_sessions.iter().any(|s| s.session_id == "disk-1"));

    // 3. 验证首帧绘制与多帧重绘（含 claude 条目）零异常且保持高速
    app.agent.maximized = true;
    app.agent.motion = None;
    let p0 = Instant::now();
    for _ in 0..4 {
        paint(&mut app);
    }
    let paint_ms = p0.elapsed().as_millis();
    assert!(
        paint_ms < 800,
        "包含多后端与 Claude 会话的侧栏连续重绘应零读盘零 PATH 扫描，实际={paint_ms}ms"
    );

    if let Some(host) = app.agent.host.as_mut() {
        host.shutdown();
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn initialized_prioritizes_new_session_and_skips_blocking_builtin_list_sessions() {
    let dir = sample_folder("agent-v23-init-order");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.connecting = true;

    let mut host = AgentHost::new(Arc::new(|| {}));
    let rx_builtin = host.inject_recording_backend("builtin");
    let rx_codex = host.inject_recording_backend("codex");
    app.agent.host = Some(host);

    // 1. builtin 握手完成：直接下发 NewSession，绝不排入阻塞内核循环的 ListSessions
    app.agent.active_backend = "builtin".into();
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Initialized {
            agent_name: "sai-kernel".into(),
            agent_version: "0.1.0".into(),
        },
    );
    let mut builtin_cmds = Vec::new();
    while let Ok(cmd) = rx_builtin.try_recv() {
        builtin_cmds.push(cmd);
    }
    assert_eq!(
        builtin_cmds.len(),
        1,
        "builtin Initialized 应仅下发 NewSession，实际={builtin_cmds:?}"
    );
    assert!(matches!(builtin_cmds[0], AcpCommand::NewSession { .. }));

    // 2. 外部 ACP 后端（codex）握手完成：严格先发 NewSession 再发 ListSessions
    app.agent.active_backend = "codex".into();
    app.agent.connecting = true;
    app.agent.transcript.session_id = None;
    app.handle_agent_acp_event(
        "codex",
        AcpEvent::Initialized {
            agent_name: "codex-acp".into(),
            agent_version: "1.0.0".into(),
        },
    );
    let mut codex_cmds = Vec::new();
    while let Ok(cmd) = rx_codex.try_recv() {
        codex_cmds.push(cmd);
    }
    assert_eq!(
        codex_cmds.len(),
        2,
        "外部 ACP Initialized 应先后发送 NewSession 与 ListSessions，实际={codex_cmds:?}"
    );
    assert!(matches!(codex_cmds[0], AcpCommand::NewSession { .. }));
    assert!(matches!(codex_cmds[1], AcpCommand::ListSessions { .. }));

    let _ = std::fs::remove_dir_all(dir);
}
