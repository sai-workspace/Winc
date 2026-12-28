//! 【上下文压缩】【桌面进度回归】通过真实 ACP 事件入口驱动离屏渲染。

use super::*;
use winc_agent::acp::{CompactionProgress as Progress, SessionUpdate};
use winc_agent::transcript::EntryKind;

/// 【上下文压缩】【创建会话】用 name 和 dark 构造独立标签，返回离屏应用与临时工作区。
fn session(name: &str, dark: bool) -> (App, PathBuf) {
    let (mut app, dir) = build_turn_work_app(name, dark);
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("active".into());
    app.agent.busy = true;
    app.agent.in_flight_prompts.push_back(51);
    app.agent
        .transcript
        .push_user("请整理项目中的测试并继续验证。".into(), Vec::new());
    app.agent.transcript.begin_turn();
    (app, dir)
}

/// 【上下文压缩】【模拟事件】将 update 发送至 app 的 sid 会话，不返回结果。
fn send(app: &mut App, sid: &str, update: SessionUpdate) {
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: sid.into(),
            update,
        },
    );
}

/// 【上下文压缩】【构造进度】用 id 和 progress 返回内核对应的实时更新。
fn progress(id: u64, progress: Progress) -> SessionUpdate {
    SessionUpdate::CompactionProgress { id, progress }
}

/// 【上下文压缩】【切换重试】首段到达前保留上一版预览，不把候选写成助手消息，无参数和返回值。
#[test]
fn compaction_preview_retries_and_manual_reply_is_not_duplicated() {
    let (mut app, dir) = session("compact-manual-progress", true);
    app.frame.renderer = Some(offscreen(&app, (600.0, 820.0), SCALE));
    app.relayout();
    send(&mut app, "active", progress(1, Progress::Started));
    assert_eq!(app.agent.transcript.compaction_preview(), Some(""));
    shoot_work(&mut app, "compact-waiting");
    send(
        &mut app,
        "active",
        progress(1, Progress::Text("候选摘要第一段".into())),
    );
    send(&mut app, "active", progress(2, Progress::Started));
    send(&mut app, "active", progress(1, Progress::Finished));
    assert!(app.agent.transcript.compaction_retrying());
    assert_eq!(
        app.agent.transcript.compaction_preview(),
        Some("候选摘要第一段")
    );
    shoot_work(&mut app, "compact-retrying");
    send(
        &mut app,
        "active",
        progress(2, Progress::Text("保留构建结果".into())),
    );
    send(
        &mut app,
        "active",
        progress(2, Progress::Text("，继续验证。".into())),
    );
    assert_eq!(
        app.agent.transcript.compaction_preview(),
        Some("保留构建结果，继续验证。")
    );
    assert_eq!(app.agent.transcript.entries.len(), 1);
    assert!(!app.agent.transcript.compaction_retrying());
    assert!(app.agent.transcript.turn_first_token.is_none());
    send(&mut app, "active", SessionUpdate::ContextCompacted);
    send(&mut app, "active", progress(2, Progress::ManualCommitted));
    assert!(app.agent.transcript.compaction_preview().is_some());
    let reply = "上下文已压缩\n\n保留构建结果，继续验证。";
    send(
        &mut app,
        "active",
        SessionUpdate::AgentMessageChunk(reply.into()),
    );
    assert!(app.agent.transcript.compaction_preview().is_none());
    shoot_work(&mut app, "compact-receipt");
    let entries = &app.agent.transcript.entries;
    assert_eq!(entries.len(), 3);
    assert!(matches!(entries[1].kind, EntryKind::ContextCompacted));
    assert!(entries[1].text.is_empty());
    assert_eq!(entries[2].text, reply);
    let _ = std::fs::remove_dir_all(dir);
}

/// 【上下文压缩】【标签归属】验证前后台隔离、旧增量失效和断开清理，无参数和返回值。
#[test]
fn compaction_stays_in_session_across_tab_changes_and_cancellation() {
    let (mut app, dir) = session("compact-progress-tabs", false);
    for sid in ["", "unrelated"] {
        send(&mut app, sid, progress(101, Progress::Started));
    }
    app.agent.connecting = true;
    send(&mut app, "active", progress(100, Progress::Started));
    app.agent.connecting = false;
    assert!(app.agent.transcript.compaction_preview().is_none());
    let parked = app.agent.active_tab_key.clone();
    send(&mut app, "active", progress(1, Progress::Started));
    assert!(app.park_foreground_thread());
    app.agent.active_tab_key = app.alloc_agent_tab_key();
    app.agent.transcript.session_id = Some("other".into());
    send(
        &mut app,
        "active",
        progress(1, Progress::Text("only in background".into())),
    );
    assert_eq!(
        app.agent.parallel_sessions[&parked]
            .transcript
            .compaction_preview(),
        Some("only in background")
    );
    assert!(app.agent.transcript.compaction_preview().is_none());
    send(&mut app, "other", progress(2, Progress::Started));
    send(&mut app, "other", progress(2, Progress::Finished));
    send(
        &mut app,
        "other",
        progress(2, Progress::Text("late".into())),
    );
    assert!(app.agent.transcript.compaction_preview().is_none());
    app.activate_agent_tab_by_key(&parked);
    assert_eq!(
        app.agent.transcript.compaction_preview(),
        Some("only in background")
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 51,
            stop_reason: "cancelled".into(),
            usage: None,
        },
    );
    assert!(app.agent.transcript.compaction_preview().is_none());
    send(&mut app, "active", progress(3, Progress::Started));
    send(&mut app, "other", progress(4, Progress::Started));
    app.handle_agent_acp_event("builtin", AcpEvent::Disconnected("已断开".into()));
    assert!(app.agent.transcript.compaction_preview().is_none());
    assert!(
        app.agent
            .parallel_sessions
            .values()
            .all(|s| s.transcript.compaction_preview().is_none())
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 【上下文压缩】【自动提交】检查预览行数、滚动、提交后展开与再次收起，验证不新增助手消息，无参数和返回值。
#[test]
fn compaction_stream_has_bounded_height_and_a_single_expandable_summary() {
    let (mut app, dir) = session("compact-auto-progress", false);
    app.agent.auto_follow = true;
    app.frame.renderer = Some(offscreen(&app, (810.0, 520.0), SCALE));
    app.relayout();
    app.agent
        .transcript
        .append_thought(&"核对已有的构建结果。\n".repeat(40));
    // 1. 【上下文压缩】【实时增量】正文增长到四行后只更新末尾，不能挤占整个会话视口
    send(&mut app, "active", progress(1, Progress::Started));
    paint(&mut app);
    let waiting = app.agent.timeline_max_scroll;
    send(
        &mut app,
        "active",
        progress(
            1,
            Progress::Text("构建已完成，正在整理验证结果。\n".repeat(8)),
        ),
    );
    paint(&mut app);
    let preview = app.agent.timeline_max_scroll;
    assert!(preview >= waiting && preview - waiting < 115.0);
    send(
        &mut app,
        "active",
        progress(1, Progress::Text("校验通过。\n".repeat(200))),
    );
    send(
        &mut app,
        "active",
        progress(
            1,
            Progress::Text("保留本轮测试结论，接下来检查窗口布局。".into()),
        ),
    );
    shoot_work(&mut app, "compact-streaming");
    assert_eq!(app.agent.timeline_max_scroll, preview);
    assert_eq!(app.agent.timeline_scroll, preview);
    // 2. 【上下文压缩】【提交交接】只有分割线保存最终正文，迟到的候选不会替换已提交内容
    send(&mut app, "active", SessionUpdate::ContextCompacted);
    let body = "测试通过。\n检查窗口布局并验证多语言显示。";
    send(
        &mut app,
        "active",
        progress(1, Progress::Committed(body.into())),
    );
    send(
        &mut app,
        "active",
        progress(1, Progress::Text("迟到的增量".into())),
    );
    assert!(app.agent.transcript.compaction_preview().is_none());
    let boundary = app.agent.transcript.entries.last().unwrap();
    let id = boundary.id;
    assert!(matches!(boundary.kind, EntryKind::ContextCompacted));
    assert_eq!(boundary.text, body);
    assert!(
        !app.agent
            .transcript
            .entries
            .iter()
            .any(|e| matches!(e.kind, EntryKind::Assistant { .. }))
    );
    paint(&mut app);
    let button = AgentHit::CompactionToggle(id);
    assert!(app.hits.agent.hit_rect(button).is_some());
    assert_eq!(app.agent.transcript.compaction_expanded(id), Some(false));
    app.handle_agent_hit_click(button, 0.0, 0.0);
    shoot_work(&mut app, "compact-expanded");
    assert_eq!(app.agent.transcript.compaction_expanded(id), Some(true));
    app.handle_agent_hit_click(button, 0.0, 0.0);
    assert_eq!(app.agent.transcript.compaction_expanded(id), Some(false));
    assert!(app.agent.busy);
    let _ = std::fs::remove_dir_all(dir);
}
