//! 【宿主桥接】【AgentHost 单元测试】覆盖惰性启动、多后端并发保活、事件路由与统一 WorkerRuntime 注入。

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::mpsc as tokio_mpsc;

use crate::acp::backend::{BackendHandle, resolve_acp_spec};
use crate::acp::{AcpCommand, AcpEvent};
use crate::kernel::BuiltinLaunchConfig;

use super::{AgentHost, AgentHostEvent, ManagedBackend};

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
            handle: BackendHandle::dummy_for_test(tx_builtin),
        },
    );
    host.backends.insert(
        "codex".into(),
        ManagedBackend {
            spec: resolve_acp_spec(Some("codex"), "builtin"),
            epoch: 2,
            handle: BackendHandle::dummy_for_test(tx_codex),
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
        .ensure_backend("/tmp".into(), Some("builtin"), BuiltinLaunchConfig::default())
        .expect("reuse builtin");
    assert_eq!(ep, 1);
    assert!(spec.is_builtin);
    assert!(!newly_started);
    assert!(host.is_backend_started("codex"));
}
