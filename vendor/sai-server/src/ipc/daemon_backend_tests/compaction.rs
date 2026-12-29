//! 【上下文压缩】【跨端回放】验证 Winc 宿主经本机网关向原生客户端转发分割线。

use super::*;
use crate::ipc::host_bridge_client::HostBridgeClient;
use sai_core::acp::CompactionReport;

/// 【上下文压缩】【消息顺序】从 rx 读取 sid 的时间线事件并核对两种压缩标记的位置，无返回值。
async fn check_boundary(rx: &mut mpsc::UnboundedReceiver<AcpEvent>, sid: &str) {
    for expected in [Some("before"), None, Some("between"), None, Some("after")] {
        let AcpEvent::Update { session_id, update } = rx.recv().await.unwrap() else {
            panic!("预期收到会话时间线更新");
        };
        assert_eq!(session_id, sid);
        match update {
            SessionUpdate::AgentMessageChunk(text) => assert_eq!(Some(text.as_str()), expected),
            SessionUpdate::ContextCompacted => assert_eq!(None, expected),
            _ => panic!("非预期更新 {update:?}"),
        }
    }
}

/// 【上下文压缩】【宿主镜像】通过两个本机连接对比实时更新和重新附着后的快照，无参数和返回值。
#[tokio::test]
async fn context_compaction_reaches_attached_clients_and_survives_reattach() {
    let root = temp_test_dir("host-compact");
    let (server, client) = start_test_server(&root, Arc::new(FixedRepliesLlm::new(vec![]))).await;
    let sid = "host-compact";
    let cwd = root.to_string_lossy().into_owned();
    server
        .hub()
        .upsert_host_session("host", "winc", sid, "builtin", &cwd, "", false, None, None);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let backend = spawn_daemon_backend(client, tx);
    let attach = || {
        backend.send(AcpCommand::LoadSession {
            session_id: sid.into(),
            cwd: cwd.clone(),
        })
    };
    let (host, _commands) =
        HostBridgeClient::spawn("winc", Some(root.join("remote-state/server.lock")));
    tokio::time::timeout(Duration::from_secs(5), async {
        // 1. 【上下文压缩】【实时接收】桌面端依次写入普通标记和带摘要的本地结果
        attach();
        assert!(matches!(
            rx.recv().await,
            Some(AcpEvent::Initialized { .. })
        ));
        assert!(matches!(
            rx.recv().await,
            Some(AcpEvent::SessionReady { .. })
        ));
        for update in [
            SessionUpdate::AgentMessageChunk("before".into()),
            SessionUpdate::ContextCompacted,
            SessionUpdate::AgentMessageChunk("between".into()),
            SessionUpdate::CompactionReport(CompactionReport::Summary("仅本地可见".into())),
            SessionUpdate::AgentMessageChunk("after".into()),
        ] {
            host.mirror_acp_event(
                sid,
                "builtin",
                &cwd,
                &AcpEvent::Update {
                    session_id: sid.into(),
                    update,
                },
            );
        }
        check_boundary(&mut rx, sid).await;

        // 2. 【上下文压缩】【重新连接】从网关快照恢复两个标记，不转发本地摘要
        attach();
        check_boundary(&mut rx, sid).await;
        assert!(matches!(
            rx.recv().await,
            Some(AcpEvent::SessionReady { .. })
        ));
    })
    .await
    .expect("等待宿主压缩事件超时");
    host.shutdown();
    backend.shutdown().await;
    server.shutdown().await;
    let _ = std::fs::remove_dir_all(root);
}
