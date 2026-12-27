//! 【上下文压缩】【常驻会话】验证桌面端的实时通知与断开重连快照。

use super::*;
use crate::hub::session::LiveSessionState;

/// 【上下文压缩】【常驻回放】实时事件与序列化快照均保留分割线，旧版提示仍走原路径，无参数和返回值。
#[test]
fn context_compaction_round_trips_live_and_reconnected_sessions() {
    let sid = "compaction";
    let new_session = || LiveSessionState::new(sid.into(), "builtin".into(), String::new(), false);
    let mut live = new_session();
    let mut events = live.subscribe();
    let updates = [
        SessionUpdate::AgentMessageChunk("before".into()),
        SessionUpdate::ContextCompacted,
        SessionUpdate::AgentMessageChunk("after".into()),
    ];
    // 1. 【上下文压缩】【实时事件】分割线在两段正文之间单独传递
    for update in &updates {
        live.apply_acp_event(&AcpEvent::Update {
            session_id: sid.into(),
            update: update.clone(),
        });
    }
    assert!(matches!(
        events.try_recv(),
        Ok(ServerSessionEvent::AgentMessageChunk { .. })
    ));
    let event = serde_json::to_value(events.try_recv().unwrap()).unwrap();
    assert_eq!(event, serde_json::json!({"type": "context_compacted"}));
    assert!(matches!(
        events.try_recv(),
        Ok(ServerSessionEvent::AgentMessageChunk { .. })
    ));

    // 2. 【上下文压缩】【重连快照】运行中快照与磁盘回放一致，旧版快照不含标记时按普通提示处理
    let current = serde_json::to_value(live.to_snapshot().timeline).unwrap();
    let mut restored = new_session();
    restored.hydrate_updates(&updates);
    let mut snapshot = serde_json::to_value(restored.to_snapshot()).unwrap();
    assert_eq!(snapshot["timeline"], current);
    snapshot["timeline"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({
            "kind": "notice", "id": 100, "text": "legacy", "is_error": false
        }));
    let (tx, mut rx) = mpsc::unbounded_channel();
    emit_snapshot_as_acp(
        sid,
        serde_json::from_value(snapshot).unwrap(),
        true,
        &Default::default(),
        &tx,
    );
    assert!(
        matches!(rx.try_recv(), Ok(AcpEvent::Update { update: SessionUpdate::AgentMessageChunk(text), .. }) if text == "before")
    );
    assert!(matches!(
        rx.try_recv(),
        Ok(AcpEvent::Update {
            update: SessionUpdate::ContextCompacted,
            ..
        })
    ));
    assert!(
        matches!(rx.try_recv(), Ok(AcpEvent::Update { update: SessionUpdate::AgentMessageChunk(text), .. }) if text == "after")
    );
    assert!(
        matches!(rx.try_recv(), Ok(AcpEvent::Update { update: SessionUpdate::AgentMessageChunk(text), .. }) if text.contains("legacy"))
    );
}
