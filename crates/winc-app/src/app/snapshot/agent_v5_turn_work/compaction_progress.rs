//! 【上下文压缩】【桌面进度回归】通过真实 ACP 事件入口驱动离屏渲染。

use super::*;
use winc_agent::acp::{CompactionProgress as Progress, CompactionReport, SessionUpdate};
use winc_agent::transcript::EntryKind;
use winc_i18n::t;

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

/// 【上下文压缩】【同帧提交】首帧前收到全部更新时，摘要正文也应在标题与下一条消息之间可见，无参数及返回值。
#[test]
fn compaction_batch_keeps_a_readable_summary_before_the_next_message() {
    let (mut app, dir) = session("compact-batch", false);
    send(&mut app, "active", progress(1, Progress::Started));
    send(&mut app, "active", SessionUpdate::ContextCompacted);
    let body = "构建通过，保留配置修改。\n正在检查移动端布局。";
    send(
        &mut app,
        "active",
        progress(1, Progress::Committed(body.into())),
    );
    let id = app.agent.transcript.entries.last().unwrap().id;
    app.agent
        .transcript
        .push_user("继续检查".into(), Vec::new());
    let next = app.agent.transcript.entries.last().unwrap().id;
    shoot_work(&mut app, "compact-batch");
    let button = AgentHit::CompactionToggle { id, expand: false };
    let header = app.hits.agent.hit_rect(button).unwrap();
    let following = app.hits.agent.hit_rect(AgentHit::UserBubble(next)).unwrap();
    let space = following.y - header.bottom();
    assert!(space >= 36.0, "摘要只有分割线，标题下方仅留 {space} 像素");
    click(&mut app, (header.x + 30.0, header.y + header.h / 2.0));
    paint(&mut app);
    let collapsed = app.hits.agent.hit_rect(AgentHit::UserBubble(next)).unwrap();
    assert!(following.y - collapsed.y >= 36.0);
    assert_eq!(app.agent.transcript.compaction_expanded(id), Some(false));
    let _ = std::fs::remove_dir_all(dir);
}

/// 【上下文压缩】【历史回放】从内核回放已保存的检查点，应能查看原摘要且不显示引擎补充内容，无参数及返回值。
#[test]
fn compaction_replay_restores_the_summary_without_internal_sections() {
    use winc_agent::kernel::session::{SessionEntryKind, SessionTree, compaction_prompt};

    let (mut app, dir) = build_turn_work_app("compact-replay", true);
    app.agent.active_backend = "builtin".into();
    let mut tree = SessionTree::new(dir.to_string_lossy().into_owned(), None);
    let body = "## 1. 目标与核心约束\n保留已验证的构建结果。";
    tree.append(SessionEntryKind::Compaction {
        summary: compaction_prompt::compile_v2_checkpoint(
            body,
            &[("u".into(), "原始用户消息".into())],
            &["工具记录".into()],
            None,
            &[],
            true,
        ),
        first_kept_entry_id: None,
        tokens_before: 8192,
        read_files: Vec::new(),
        modified_files: Vec::new(),
        incremental: false,
        archived_from_id: None,
        archived_to_id: None,
        is_snip: false,
    });
    app.agent.connecting = true;
    app.agent.pending_resume = Some("active".into());
    let launch = app.agent_launch_config();
    for update in tree.replay_updates_with_compaction(launch.compaction_reports) {
        send(&mut app, "active", update);
    }
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionReady {
            session_id: "active".into(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: None,
            current_model_name: None,
            tier: None,
            is_load: true,
        },
    );
    assert_eq!(app.agent.transcript.session_id.as_deref(), Some("active"));
    shoot_work(&mut app, "compact-replay");
    let entry = app.agent.transcript.entries.last().unwrap();
    assert!(matches!(entry.kind, EntryKind::ContextCompacted));
    assert_eq!(entry.text, body);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::CompactionToggle {
                id: entry.id,
                expand: false
            })
            .is_some()
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// 【上下文压缩】【非模型压缩】窄窗口显示实际处理数量，未记录的统计不显示，无参数和返回值。
#[test]
fn compaction_reports_show_tool_image_and_snip_details_in_a_narrow_window() {
    let (mut app, dir) = session("compact-results", true);
    app.frame.renderer = Some(offscreen(&app, (340.0, 820.0), SCALE));
    app.relayout();
    // 1. 【上下文压缩】【微压缩】分别验证只折叠工具、只移除图片及混合操作
    let tools = t!("agent-compaction-tools", count = 2);
    let images = t!("agent-compaction-images", count = 1);
    let saved = t!("agent-compaction-saved", count = "12,345");
    for (folded_tools, image_entries, tokens_saved, expected) in [
        (2, 0, 0, tools.clone()),
        (0, 1, 0, images.clone()),
        (2, 1, 12345, format!("{tools} · {images} · {saved}")),
    ] {
        let report = CompactionReport::Micro {
            folded_tools,
            image_entries,
            tokens_saved,
        };
        send(&mut app, "active", SessionUpdate::CompactionReport(report));
        assert_eq!(app.agent.transcript.entries.last().unwrap().text, expected);
    }
    // 2. 【上下文压缩】【紧急裁剪】保留说明，裁剪前用量未知时不得冒充节省量
    for (tokens_before, expected) in [
        (8200, t!("agent-compaction-snip-before", count = "8,200")),
        (0, t!("agent-compaction-snip").to_owned()),
    ] {
        let report = CompactionReport::Snip { tokens_before };
        send(&mut app, "active", SessionUpdate::CompactionReport(report));
        assert_eq!(app.agent.transcript.entries.last().unwrap().text, expected);
    }
    shoot_work(&mut app, "compact-results");
    assert_eq!(app.agent.transcript.entries.len(), 6);
    assert!(app.agent.transcript.compaction_preview().is_none());
    let mut prev_bottom = None;
    for entry in &app.agent.transcript.entries[1..] {
        assert!(matches!(entry.kind, EntryKind::ContextCompacted));
        assert!(app.agent.transcript.compaction_pending(entry.id));
        let head = [false, true]
            .into_iter()
            .find_map(|expand| {
                app.hits.agent.hit_rect(AgentHit::CompactionToggle {
                    id: entry.id,
                    expand,
                })
            })
            .unwrap();
        if let Some(bottom) = prev_bottom {
            assert!(head.y - bottom >= 18.0);
        }
        prev_bottom = Some(head.bottom());
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 【上下文压缩】【结果归属】拒绝无主及跨会话结果，切回后台标签后直接显示相应正文，无参数和返回值。
#[test]
fn compaction_report_follows_the_parked_session() {
    let (mut app, dir) = session("compact-parked-report", false);
    let report = SessionUpdate::CompactionReport(CompactionReport::Summary("已核对配置".into()));
    for sid in ["", "unrelated"] {
        send(&mut app, sid, report.clone());
    }
    assert_eq!(app.agent.transcript.entries.len(), 1);
    let parked = app.agent.active_tab_key.clone();
    assert!(app.park_foreground_thread());
    app.agent.active_tab_key = app.alloc_agent_tab_key();
    app.agent.transcript.session_id = Some("other".into());
    send(&mut app, "active", report);
    assert!(app.agent.transcript.entries.is_empty());
    app.activate_agent_tab_by_key(&parked);
    paint(&mut app);
    let entry = app.agent.transcript.entries.last().unwrap();
    assert_eq!(entry.text, "已核对配置");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::CompactionToggle {
                id: entry.id,
                expand: false
            })
            .is_some()
    );
    let _ = std::fs::remove_dir_all(dir);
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
    // 2. 【上下文压缩】【提交交接】仅压缩记录保存最终正文，迟到的候选不会替换已提交内容
    send(&mut app, "active", SessionUpdate::ContextCompacted);
    let body = format!(
        "## 1. 构建结果\n测试通过。\n## 2. 后续工作\n{}",
        "检查窗口布局并验证多语言显示。\n".repeat(40)
    );
    send(
        &mut app,
        "active",
        progress(1, Progress::Committed(body.clone())),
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
    // 3. 【上下文压缩】【预览交互】首帧能看到预览，展开全文后保留阅读位置，再次点击收起
    shoot_work(&mut app, "compact-preview");
    let button = AgentHit::CompactionToggle { id, expand: true };
    let head = app.hits.agent.hit_rect(button).unwrap();
    assert!(app.agent.transcript.compaction_pending(id));
    assert!(app.agent.timeline_max_scroll < 120.0);
    click(&mut app, (head.x + 30.0, head.y + head.h / 2.0));
    shoot_work(&mut app, "compact-expanded");
    assert_eq!(app.agent.transcript.compaction_expanded(id), Some(true));
    assert!(!app.agent.transcript.compaction_pending(id));
    assert!(app.agent.timeline_max_scroll > 400.0);
    let close = app
        .hits
        .agent
        .hit_rect(AgentHit::CompactionToggle { id, expand: false })
        .unwrap();
    assert_eq!(head.y, close.y);
    assert!(!app.agent.auto_follow);
    click(&mut app, (close.x + 30.0, close.y + close.h / 2.0));
    shoot_work(&mut app, "compact-collapsed");
    assert_eq!(app.agent.transcript.compaction_expanded(id), Some(false));
    assert!(app.hits.agent.hit_rect(button).is_some());
    assert!(app.agent.timeline_max_scroll < 120.0);
    assert!(app.agent.auto_follow);
    assert!(app.agent.busy);
    let _ = std::fs::remove_dir_all(dir);
}
