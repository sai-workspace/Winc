//! 【宿主桥接】【AgentHost 单元测试】覆盖惰性启动、多后端并发保活、事件路由与统一 WorkerRuntime 注入。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::mpsc as tokio_mpsc;

use crate::acp::backend::{BackendHandle, resolve_acp_spec};
use crate::acp::{AcpCommand, AcpEvent};
use crate::kernel::BuiltinLaunchConfig;

use super::{AgentHost, AgentHostEvent, BackendDriver, ManagedBackend};

#[test]
fn host_starts_lazily_and_initializes_builtin_session_with_worker_runtime() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = wakes.clone();
    let mut host = AgentHost::new(Arc::new(move || {
        wakes_cb.fetch_add(1, Ordering::SeqCst);
    }));
    assert!(!host.is_started());
    assert!(host.drain().is_empty());
    assert!(host.worker_snapshots().is_empty());

    let ws = std::env::temp_dir().join(format!("winc-agent-host-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&ws);
    let launch = BuiltinLaunchConfig {
        ephemeral: true,
        ..BuiltinLaunchConfig::default()
    };
    let (epoch, resolved) = host
        .start_backend(ws.to_string_lossy().into_owned(), Some("builtin"), launch)
        .expect("should start builtin backend");
    assert_eq!(epoch, 1);
    assert!(resolved.is_builtin);
    assert!(host.is_started());
    assert!(host.is_backend_started("builtin"));
    assert!(host.worker_runtime.is_some());

    // 等待 Initialized 事件唤醒
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut saw_init = false;
    while std::time::Instant::now() < deadline {
        for ev in host.drain() {
            if let AgentHostEvent::Acp {
                backend,
                event: AcpEvent::Initialized { .. },
                ..
            } = ev
                && backend == "builtin"
            {
                saw_init = true;
            }
        }
        if saw_init {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        saw_init,
        "AgentHost should receive Initialized from builtin kernel"
    );
    assert!(wakes.load(Ordering::SeqCst) > 0);

    host.shutdown();
    let _ = std::fs::remove_dir_all(&ws);
}

#[test]
fn host_pool_keeps_multiple_backends_alive_and_routes_concurrent_events() {
    let mut host = AgentHost::new(Arc::new(|| {}));
    let (tx_builtin, mut rx_builtin) = tokio_mpsc::unbounded_channel();
    let (tx_codex, mut rx_codex) = tokio_mpsc::unbounded_channel();

    // 1. 同时注入 builtin 与 codex 两个在线后端实例
    host.backends.insert(
        "builtin".into(),
        ManagedBackend {
            spec: resolve_acp_spec(Some("builtin"), "builtin"),
            epoch: 1,
            driver: BackendDriver::Direct(BackendHandle::dummy_for_test(tx_builtin)),
            shared: false,
            binding: None,
        },
    );
    host.backends.insert(
        "codex".into(),
        ManagedBackend {
            spec: resolve_acp_spec(Some("codex"), "builtin"),
            epoch: 2,
            driver: BackendDriver::Direct(BackendHandle::dummy_for_test(tx_codex)),
            shared: false,
            binding: None,
        },
    );
    host.next_epoch = 2;

    // 2. 切换前台到 codex 后，builtin 与 codex 均保持在线且命令分别路由到对应句柄
    assert!(host.set_active_backend("codex"));
    assert_eq!(host.active_backend(), "codex");
    assert!(!host.is_builtin());
    assert!(host.is_backend_started("builtin"));
    assert!(host.is_backend_started("codex"));

    host.send(AcpCommand::NewSession {
        cwd: "/tmp/codex".into(),
    });
    assert!(host.send_to(
        "builtin",
        AcpCommand::NewSession {
            cwd: "/tmp/builtin".into(),
        }
    ));
    assert!(matches!(
        rx_codex.try_recv(),
        Ok(AcpCommand::NewSession { cwd }) if cwd == "/tmp/codex"
    ));
    assert!(matches!(
        rx_builtin.try_recv(),
        Ok(AcpCommand::NewSession { cwd }) if cwd == "/tmp/builtin"
    ));

    // 3. 排出事件时保留非当前激活后端（builtin）的有效代际事件，仅淘汰过时代际
    let _ = host.tx.send(AgentHostEvent::Acp {
        backend: "builtin".into(),
        epoch: 1,
        event: AcpEvent::Error("from builtin".into()),
    });
    let _ = host.tx.send(AgentHostEvent::Acp {
        backend: "codex".into(),
        epoch: 2,
        event: AcpEvent::Error("from codex".into()),
    });
    let _ = host.tx.send(AgentHostEvent::Acp {
        backend: "codex".into(),
        epoch: 99,
        event: AcpEvent::Error("stale".into()),
    });
    let drained = host.drain();
    assert_eq!(
        drained.len(),
        2,
        "both builtin and codex active epochs must survive drain"
    );
    assert!(drained.iter().any(|e| matches!(
        e,
        AgentHostEvent::Acp { backend, event: AcpEvent::Error(m), .. }
            if backend == "builtin" && m == "from builtin"
    )));
    assert!(drained.iter().any(|e| matches!(
        e,
        AgentHostEvent::Acp { backend, event: AcpEvent::Error(m), .. }
            if backend == "codex" && m == "from codex"
    )));

    // 4. ensure_backend 对已在线同规格后端直接复用且返回 newly_started == false
    let (ep, spec, newly_started) = host
        .ensure_backend(
            "/tmp".into(),
            Some("builtin"),
            BuiltinLaunchConfig::default(),
        )
        .expect("reuse builtin");
    assert_eq!(ep, 1);
    assert!(spec.is_builtin);
    assert!(!newly_started);
    assert!(host.is_backend_started("codex"));
}

/// 【共享服务】【订阅代次】只登记当前订阅的会话；旧事件、缺少连接的快照和跨 Bot 操作不能取得控制权。
#[test]
fn stale_backend_events_cannot_bind_shared_workers() {
    let mut host = AgentHost::new(Arc::new(|| {}));
    let _rx = host.inject_recording_backend("builtin");
    let epoch = {
        let entry = host.backends.get_mut("builtin").unwrap();
        entry.binding = Some(Arc::default());
        entry.epoch
    };
    for (epoch, id) in [(epoch + 1, "stale"), (epoch, "live")] {
        host.tx
            .send(AgentHostEvent::Acp {
                backend: "builtin".into(),
                epoch,
                event: AcpEvent::SessionReady {
                    session_id: id.into(),
                    config_options: vec![],
                    modes: vec![],
                    current_mode: None,
                    current_model_name: None,
                    tier: None,
                    is_load: true,
                },
            })
            .unwrap();
    }
    assert_eq!(host.drain().len(), 1);
    assert!(!host.is_shared_session("stale"));
    assert!(host.is_shared_session("live"));
    host.daemon_workers.active_bot_id = Some("alice".into());
    for parent in ["live", "bot_bob", "unknown"] {
        assert!(
            host.dispatch_worker_action(
                Some(parent.into()),
                "w-1".into(),
                crate::WorkerRpcRequest::Cancel {
                    target: "w-1".into()
                },
                None
            )
            .is_err()
        );
    }
}

#[test]
fn canonical_backend_id_and_merge_are_fast_and_consistent() {
    use crate::acp::SessionSummary;
    use crate::{backend_display_badge, canonical_backend_id, merge_backend_sessions};

    assert_eq!(canonical_backend_id(""), "builtin");
    assert_eq!(canonical_backend_id("sai-kernel"), "builtin");
    assert_eq!(canonical_backend_id("antigravity"), "agy");
    assert_eq!(canonical_backend_id("codex-acp"), "codex");
    assert_eq!(canonical_backend_id("claude-code-acp"), "claude");
    assert_eq!(canonical_backend_id("my-custom-acp"), "my-custom-acp");
    assert_eq!(canonical_backend_id("/usr/bin/codex-acp --stdio"), "codex");
    assert_eq!(backend_display_badge("builtin"), "内置");
    assert_eq!(backend_display_badge("claude-agent-acp"), "Claude");

    let live = vec![SessionSummary {
        session_id: "s-new".into(),
        cwd: "/tmp/a".into(),
        title: String::new(),
        updated_at: "2026-12-09T10:00:00Z".into(),
        backend: String::new(),
        parent_session_id: None,
    }];
    let disk = vec![
        SessionSummary {
            session_id: "s-new".into(),
            cwd: "/tmp/a".into(),
            title: "从磁盘补齐的标题".into(),
            updated_at: "2026-12-09T09:00:00Z".into(),
            backend: "claude-code-acp".into(),
            parent_session_id: None,
        },
        SessionSummary {
            session_id: "s-old".into(),
            cwd: "/tmp/b".into(),
            title: "旧会话".into(),
            updated_at: "2026-12-08T08:00:00Z".into(),
            backend: "builtin".into(),
            parent_session_id: None,
        },
    ];
    let merged = merge_backend_sessions(&live, "claude", disk);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].session_id, "s-new");
    assert_eq!(merged[0].backend, "claude");
    assert_eq!(merged[0].title, "从磁盘补齐的标题");
    assert_eq!(merged[1].session_id, "s-old");
}

#[test]
fn fast_builtin_session_scanner_handles_large_files_tail_rename_and_limit() {
    use crate::scan_builtin_sessions_fast;

    let root = std::env::temp_dir().join(format!("winc-fast-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let bucket = root.join("--tmp-perf--");
    std::fs::create_dir_all(&bucket).unwrap();

    // 1. 构造含 2 MiB 巨型工具输出行与尾部 `/rename` session_info 的大文件，验证跳过中间巨行且读出尾部新标题
    let huge_padding = "x".repeat(2 * 1024 * 1024);
    let big_file = bucket.join("big_session.jsonl");
    let big_content = format!(
        "{{\"type\":\"session\",\"version\":3,\"id\":\"sai-big\",\"timestamp\":\"2026-12-09T01:00:00Z\",\"cwd\":\"/tmp/perf\"}}\n\
         {{\"id\":\"e1\",\"parentId\":null,\"timestamp\":\"2026-12-09T01:00:01Z\",\"type\":\"message\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"<runtime-context date=\\\"2026-12-09\\\" />\"}}],\"timestamp\":1}}}}\n\
         {{\"id\":\"e2\",\"parentId\":\"e1\",\"timestamp\":\"2026-12-09T01:00:02Z\",\"type\":\"message\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"text\",\"text\":\"初始用户提问标题\"}}],\"timestamp\":2}}}}\n\
         {{\"id\":\"e3\",\"parentId\":\"e2\",\"timestamp\":\"2026-12-09T01:00:03Z\",\"type\":\"message\",\"message\":{{\"role\":\"toolResult\",\"toolCallId\":\"c1\",\"toolName\":\"exec\",\"content\":[{{\"type\":\"text\",\"text\":\"{huge_padding}\"}}],\"isError\":false,\"timestamp\":3}}}}\n\
         {{\"id\":\"e4\",\"parentId\":\"e3\",\"timestamp\":\"2026-12-09T01:00:04Z\",\"type\":\"session_info\",\"title\":\"重命名后的精准标题\"}}\n"
    );
    std::fs::write(&big_file, big_content).unwrap();

    // 2. 构造普通小会话验证自动忽略内部上下文并提取首条真实用户提问
    let small_file = bucket.join("small_session.jsonl");
    std::fs::write(
        &small_file,
        "{\"type\":\"session\",\"version\":3,\"id\":\"sai-small\",\"timestamp\":\"2026-12-09T01:00:00Z\",\"cwd\":\"/tmp/perf\"}\n\
         {\"id\":\"e1\",\"parentId\":null,\"timestamp\":\"2026-12-09T01:00:01Z\",\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"排查冷启动慢问题\"}],\"timestamp\":1}}\n",
    )
    .unwrap();

    let t0 = std::time::Instant::now();
    let list = scan_builtin_sessions_fast(&root, 10);
    let elapsed_ms = t0.elapsed().as_millis();
    assert!(
        elapsed_ms < 200,
        "头尾截取扫描 2 MiB 会话应在毫秒级完成，实际={elapsed_ms}ms"
    );
    assert_eq!(list.len(), 2);
    let big_entry = list.iter().find(|s| s.session_id == "sai-big").unwrap();
    assert_eq!(big_entry.title, "重命名后的精准标题");
    assert_eq!(big_entry.cwd, "/tmp/perf");
    let small_entry = list.iter().find(|s| s.session_id == "sai-small").unwrap();
    assert_eq!(small_entry.title, "排查冷启动慢问题");

    // 3. 验证异步发现接口在后台完成并通过 wake 唤醒宿主
    let wakes = Arc::new(AtomicUsize::new(0));
    let wakes_cb = wakes.clone();
    let host = AgentHost::new(Arc::new(move || {
        wakes_cb.fetch_add(1, Ordering::SeqCst);
    }));
    assert!(
        host.discover_sessions_async(Some(root.clone()), 10)
            .unwrap()
    );

    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let mut got_discovered = false;
    while std::time::Instant::now() < deadline {
        for ev in host.drain() {
            if let AgentHostEvent::DiscoveredSessions(items) = ev {
                assert!(items.iter().any(|s| s.session_id == "sai-big"));
                got_discovered = true;
            }
        }
        if got_discovered {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        got_discovered,
        "discover_sessions_async 应回传 DiscoveredSessions"
    );
    assert!(wakes.load(Ordering::SeqCst) > 0);

    let _ = std::fs::remove_dir_all(&root);
}

/// 【宿主桥接】【验证追加指令】模拟本地多轮会话，核对目标、指令原文和回执编号
#[test]
fn send_worker_keeps_target_and_reports_acceptance() {
    use crate::{WorkerRpcRequest, WorkerRpcResponse, WorkerRuntimeHandle};
    use sai_core::WorkerRuntimeConfig;

    // 1. 【宿主桥接】【模拟后端】每次收到指令时记录目标会话和文本，直接结束本轮
    let root = std::env::temp_dir().join(format!("winc-worker-send-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let (seen, prompts) = std::sync::mpsc::channel();
    let config = WorkerRuntimeConfig {
        runs_root: Some(root.join("runs")),
        backend_factory: Some(Arc::new(move |_, _, _, _, events| {
            let (tx, mut rx) = tokio_mpsc::unbounded_channel();
            let seen = seen.clone();
            tokio::spawn(async move {
                let _ = events.send(AcpEvent::Initialized {
                    agent_name: "mock".into(),
                    agent_version: "1".into(),
                });
                while let Some(command) = rx.recv().await {
                    match command {
                        AcpCommand::NewSession { .. } => {
                            let _ = events.send(AcpEvent::SessionReady {
                                session_id: "child".into(),
                                config_options: vec![],
                                modes: vec![],
                                current_mode: None,
                                current_model_name: None,
                                tier: None,
                                is_load: false,
                            });
                        }
                        AcpCommand::Prompt {
                            session_id,
                            prompt_id,
                            text,
                            ..
                        } => {
                            let _ = seen.send((session_id, text));
                            let _ = events.send(AcpEvent::PromptFinished {
                                prompt_id,
                                stop_reason: "end_turn".into(),
                                usage: None,
                            });
                        }
                        AcpCommand::Shutdown => break,
                        _ => {}
                    }
                }
            });
            Ok(BackendHandle::from_channel(tx))
        })),
        ..Default::default()
    };
    let rt = super::runtime().unwrap();
    let wr = rt.block_on(async { WorkerRuntimeHandle::spawn(config) });
    let mut host = AgentHost::new(Arc::new(|| {}));
    host.worker_runtime = Some(wr.clone());
    let response = rt.block_on(wr.dispatch_rpc(WorkerRpcRequest::Spawn {
        cwd: root.to_string_lossy().into_owned(),
        acp: Some("builtin".into()),
        model: None,
        effort: None,
        mode: None,
        name: None,
        role: None,
        group: None,
        prompt: Some("首轮".into()),
        permission: None,
        readonly: true,
        scope: None,
        timeout_secs: Some(5),
        worktree: false,
        oneshot: false,
        wait: true,
        parent_session_id: Some("parent".into()),
        depth: 0,
    }));
    let WorkerRpcResponse::Ok {
        worker: Some(worker),
        ..
    } = response
    else {
        panic!("无法启动模拟 Worker");
    };
    let timeout = Duration::from_secs(2);
    prompts.recv_timeout(timeout).unwrap();

    // 2. 【宿主桥接】【发送复查】错误归属必须拒绝，正确目标只能接收一次
    let id = worker.worker_id;
    assert!(
        host.send_worker("other", id.clone(), "错误归属".into())
            .is_err()
    );
    let send_id = host
        .send_worker("parent", id.clone(), "追加\n说明".into())
        .unwrap();
    assert_eq!(
        prompts.recv_timeout(timeout).unwrap(),
        ("child".into(), "追加\n说明".into())
    );
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if host.drain().iter().any(|event| {
            matches!(event,
                AgentHostEvent::WorkerActionResult { worker_id, send_id: Some(seq), ok: true, .. }
                    if worker_id == &id && *seq == send_id
            )
        }) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "未收到发送回执");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(prompts.try_recv().is_err());
    host.shutdown();
    let _ = std::fs::remove_dir_all(root);
}
