//! 【Winc Agent】【/btw 旁路追问与子 Agent 工作视图切换回归测试】覆盖：
//! 1. 主回合忙碌时通过输入框与即时引导路径提交 `/btw <问题>`：不污染主会话 Transcript、不入队、不打断主回合，
//!    流式接收思考与回答并在关闭浮卡时精准下发 `CancelBtw`；
//! 2. 托管 Worker 具备实时 `Transcript`：从 Worker 详情浮卡与右上角 HUD 胶囊均可切入完整原生子时间线视图，
//!    子视图内部折叠态与主会话完全隔离，支持多 Worker 互切与一键返回主会话；
//! 3. 具备本地可读 `agy` 日志的子代理工具卡片展示「工作视图」按钮并可切入完整渲染视图，
//!    不具备本地日志且未关联托管 Worker 的远端不透明子代理绝不显示切换入口。

use std::sync::Arc;

use serde_json::json;
use winc_agent::acp::{AcpCommand, AcpEvent, TurnUsage};
use winc_agent::{
    AgentHost, Transcript, WorkerDetailSnapshot, WorkerPermissionPolicy, WorkerRuntimeEvent,
    WorkerSummary, WorkerTranscriptLine,
};

use super::*;
use crate::app::agent::btw_panel::BtwHit;
use crate::app::agent::subagent_view::ChildViewHit;
use crate::app::agent::{AgentHit, AgentModal};

/// 构造包含完整对话、思考与工具调用的托管 Worker 快照用于子视图原生渲染测试。
fn rich_worker_snapshot(worker_id: &str, name: &str, busy: bool) -> WorkerDetailSnapshot {
    let mut tr = Transcript::new();
    tr.session_id = Some(format!("sid-{worker_id}"));
    tr.push_user(format!("执行子任务：{name}"), Vec::new());
    tr.append_thought(&format!("分析 {name} 的边界与实现路径"));
    tr.upsert_tool(
        format!("tc-{worker_id}-1"),
        Some("bash".into()),
        Some("cargo test -p sai-core".into()),
        Some("execute".into()),
        Some(if busy { "running".into() } else { "completed".into() }),
        Some(json!({"command": "cargo test -p sai-core"})),
        Some("test result: ok. 200 passed; 0 failed".into()),
        Vec::new(),
    );
    tr.append_assistant(&format!("### {name} 结论\n\n子代理已完成校验，未发现回归。"));

    WorkerDetailSnapshot {
        config_options: vec![],
        summary: WorkerSummary {
            worker_id: worker_id.into(),
            name: name.into(),
            status: if busy { "running".into() } else { "completed".into() },
            acp: "builtin".into(),
            acp_cmd: "builtin".into(),
            model: "deepseek-v4.1".into(),
            cwd: "/tmp/demo".into(),
            parent_session_id: "sess-main".into(),
            session_id: Some(format!("sid-{worker_id}")),
            permission: WorkerPermissionPolicy::Ask,
            oneshot: false,
            depth: 1,
            turns_completed: 1,
            role: Some("verifier".into()),
            group: None,
            scope: None,
            worktree_branch: None,
            worktree_path: None,
            timeout_secs: Some(300),
            duration_ms: Some(3100),
            tool_calls_count: 1,
            changed_files: Vec::new(),
            diff_stat: None,
            exit_reason: None,
            artifact_path: None,
            progress: None,
            last_reply: Some("子代理已完成校验".into()),
            last_error: None,
        },
        busy,
        pending_permission: None,
        recent_lines: vec![WorkerTranscriptLine {
            kind: "assistant".into(),
            title: "回复".into(),
            text: "子代理已完成校验".into(),
            status: None,
        }],
        transcript: Arc::new(tr),
    }
}

#[test]
fn btw_side_question_works_during_busy_turn_without_polluting_main_session() {
    let dir = sample_folder("agent-v24-btw");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("sess-main".into());
    app.agent
        .transcript
        .push_user("主任务：持续重构模块".into(), Vec::new());
    app.agent.busy = true;

    let mut host = AgentHost::new(Arc::new(|| {}));
    let rx = host.inject_recording_backend("builtin");
    app.agent.host = Some(host);

    let entries_before = app.agent.transcript.entries.len();

    // 1. 主回合忙碌期间点击发送（走 agent_steer_now）提交 `/btw`：不得入队或污染主会话
    app.agent.composer.set_text("/btw 为什么需要冻结系统提示词？");
    app.agent_steer_now();
    assert_eq!(
        app.agent.transcript.entries.len(),
        entries_before,
        "/btw 不应向主会话写入用户气泡"
    );
    assert!(app.agent.prompt_queue.is_empty(), "/btw 不应进入主会话排队队列");
    assert!(app.agent.busy, "/btw 不应改变主回合运行状态");
    assert!(matches!(app.agent.modal, Some(AgentModal::Btw(_))));

    let first_cmd = rx.try_recv().expect("应向内核下发 AskBtw 指令");
    let btw_id = match first_cmd {
        AcpCommand::AskBtw {
            btw_id,
            session_id,
            question,
        } => {
            assert_eq!(session_id, "sess-main");
            assert_eq!(question, "为什么需要冻结系统提示词？");
            btw_id
        }
        other => panic!("期望 AskBtw，实际收到 {other:?}"),
    };

    // 2. 流式接收思考与回答增量，并渲染验证思考展开开关与复制按钮
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::BtwDelta {
            btw_id,
            session_id: "sess-main".into(),
            text: "思考前缀缓存复用".into(),
            is_thought: true,
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::BtwDelta {
            btw_id,
            session_id: "sess-main".into(),
            text: "冻结后可最大化复用服务端 KV Prefix Cache。".into(),
            is_thought: false,
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::BtwFinished {
            btw_id,
            session_id: "sess-main".into(),
            usage: Some(TurnUsage {
                input_tokens: 1200,
                output_tokens: 48,
                thought_tokens: 16,
                total_tokens: 1248,
                cached_read_tokens: 1024,
            }),
            error: None,
            cancelled: false,
        },
    );
    paint(&mut app);

    let th_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::Btw(BtwHit::ToggleThought))
        .expect("/btw 浮卡应绘制可点击思考展开行");
    assert!(
        app.hits.agent.hit_rect(AgentHit::Btw(BtwHit::Copy)).is_some(),
        "/btw 收到回答后应绘制复制按钮"
    );
    click(&mut app, (th_btn.x + 12.0, th_btn.y + th_btn.h / 2.0));
    paint(&mut app);
    if let Some(AgentModal::Btw(st)) = &app.agent.modal {
        assert!(st.show_thought, "点击思考折叠行后应展开思考正文");
        assert!(!st.running);
    } else {
        panic!("期望仍处于 Btw 浮卡");
    }

    // 3. 在浮卡内发起第二次在途追问并直接关闭浮卡：应发送 CancelBtw 且绝不发送主回合 Cancel
    if let Some(AgentModal::Btw(st)) = &mut app.agent.modal {
        st.input.set_text("再简要举例");
    }
    app.submit_agent_btw_input();
    let second_id = match rx.try_recv().expect("第二次提问应下发 AskBtw") {
        AcpCommand::AskBtw { btw_id, .. } => btw_id,
        other => panic!("期望 AskBtw，实际收到 {other:?}"),
    };
    assert!(app.close_agent_modal());
    let cancel_cmd = rx.try_recv().expect("关闭运行中的 /btw 浮卡应下发 CancelBtw");
    assert!(
        matches!(
            cancel_cmd,
            AcpCommand::CancelBtw { btw_id, ref session_id }
                if btw_id == second_id && session_id == "sess-main"
        ),
        "关闭 /btw 应精准取消该 btw_id 而非主回合，实际={cancel_cmd:?}"
    );
    assert!(rx.try_recv().is_err(), "不应产生多余的主回合取消命令");
    assert!(app.agent.busy, "主回合运行态应保持完全不受影响");
}

#[test]
fn child_agent_view_switches_conditionally_for_workers_and_local_subagents() {
    let dir = sample_folder("agent-v24-child-view");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("sess-main".into());
    app.agent
        .transcript
        .push_user("主会话问题：派发研究与校验子代理".into(), Vec::new());

    // 1. 准备本地 agy 子代理可读日志目录与一条真实 transcript.jsonl
    let brain_root = dir.join("agy-brain");
    let local_cid = "local-sub-1";
    let log_dir = brain_root
        .join(local_cid)
        .join(".system_generated")
        .join("logs");
    std::fs::create_dir_all(&log_dir).unwrap();
    let jsonl = concat!(
        r#"{"type":"USER_INPUT","content":"检查本地配置文件"}"#, "\n",
        r#"{"type":"PLANNER_RESPONSE","thought":"定位目标文件","tool_calls":[{"id":"c1","name":"read_file","args":{"Path":"Cargo.toml"}}]}"#, "\n",
        r#"{"type":"TOOL_RESULT","tool_call_id":"c1","name":"read_file","status":"DONE","content":"[workspace]"}"#, "\n",
        r#"{"type":"PLANNER_RESPONSE","status":"DONE","content":"已核对 Cargo.toml 工作区成员。"}"#, "\n"
    );
    std::fs::write(log_dir.join("transcript.jsonl"), jsonl).unwrap();
    app.agent.subagents.enable_local(brain_root);

    // 2. 在主时间线插入两条子代理调用：一条具备本地可读日志，一条为无日志远端不透明子代理
    let local_eid = app.agent.transcript.upsert_tool(
        "sub-local".into(),
        Some("invoke_subagent".into()),
        Some("本地研究子代理".into()),
        Some("subagent".into()),
        Some("completed".into()),
        Some(json!({"Role": "Codebase Researcher", "TypeName": "research"})),
        Some(format!(r#"{{"conversationId":"{local_cid}"}}"#)),
        Vec::new(),
    );
    if let Some(snap) = app.agent.transcript.tool_snapshot("sub-local") {
        app.agent.subagents.update(snap);
    }

    let opaque_eid = app.agent.transcript.upsert_tool(
        "sub-opaque".into(),
        Some("invoke_subagent".into()),
        Some("远端不透明子代理".into()),
        Some("subagent".into()),
        Some("completed".into()),
        Some(json!({"Role": "Remote Worker", "TypeName": "remote"})),
        Some(r#"{"conversationId":"remote-missing-log-99"}"#.into()),
        Vec::new(),
    );
    if let Some(snap) = app.agent.transcript.tool_snapshot("sub-opaque") {
        app.agent.subagents.update(snap);
    }

    // 3. 注入两个带完整 Transcript 的托管 Worker
    let w1 = rich_worker_snapshot("w-1", "verifier-a", true);
    let w2 = rich_worker_snapshot("w-2", "verifier-b", false);
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(vec![w1, w2]));

    // 4. 验证条件显示：本地可读子代理有「工作视图」按钮，不透明远端无此按钮
    assert!(app.can_open_subagent_view(local_eid));
    assert!(!app.can_open_subagent_view(opaque_eid));
    paint(&mut app);
    let local_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::ChildView(ChildViewHit::OpenSubagent(local_eid)))
        .expect("具备本地可读日志的子代理工具卡片应渲染工作视图按钮");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ChildView(ChildViewHit::OpenSubagent(opaque_eid)))
            .is_none(),
        "不具备本地日志且无托管 Worker 的远端不透明子代理不应渲染切换按钮"
    );

    // 5. 点击本地子代理「工作视图」按钮切入子时间线渲染，确认父会话零污染
    let parent_entries = app.agent.transcript.entries.len();
    click(&mut app, (local_btn.x + local_btn.w / 2.0, local_btn.y + local_btn.h / 2.0));
    paint(&mut app);
    assert!(app.agent.child_view.is_some(), "点击后应切入本地子代理工作视图");
    assert_eq!(app.agent.transcript.entries.len(), parent_entries);
    assert!(
        app.hits.agent.hit_rect(AgentHit::ChildView(ChildViewHit::Back)).is_some(),
        "子视图横幅应提供返回主会话按钮"
    );

    assert!(app.hits.agent.composer_card.is_none());
    assert!(app.interactive_child_worker().is_none());
    assert!(
        app.agent_drop_target(app.layout.agent.x + 100.0, app.layout.agent.bottom() - 40.0)
            .is_none(),
        "只读本地子代理视图不应接受拖放"
    );

    // 6. 在顶部切换条一键切到托管 Worker 0，验证子视图工具折叠态独立于主会话
    let w0_chip = app
        .hits
        .agent
        .hit_rect(AgentHit::ChildView(ChildViewHit::OpenWorker(0)))
        .expect("多子 Agent 时顶部切换条应展示 Worker 0 快捷切换项");
    click(&mut app, (w0_chip.x + w0_chip.w / 2.0, w0_chip.y + w0_chip.h / 2.0));
    paint(&mut app);
    assert!(app.hits.agent.composer_card.is_some());
    assert_eq!(app.interactive_child_worker().unwrap().worker_id, "w-1");
    let worker_card = app.hits.agent.composer_card.unwrap();
    let wc = (
        worker_card.x + worker_card.w / 2.0,
        worker_card.y + worker_card.h / 2.0,
    );
    assert_eq!(
        app.drop_zone(wc.0, wc.1),
        crate::app::DropZone::Agent(crate::app::agent::AgentDropTarget::Composer)
    );
    let worker_png = dir.join("worker_shot.png");
    write_png(
        &worker_png,
        &Snapshot {
            pixels: vec![0x00EA580C; 16],
            width: 4,
            height: 4,
        },
    )
    .unwrap();
    app.drop_file_at(&worker_png, wc.0, wc.1);
    assert!(
        app.agent.attached_images.is_empty(),
        "可交互 Worker 子视图仅支持文本，不应挂载图片附件"
    );
    assert!(
        app.agent.composer.text().contains("@worker_shot.png "),
        "可交互 Worker 子视图拖入图片应自动降级为路径引用：{:?}",
        app.agent.composer.text()
    );
    let child_tool_id = app.agent.managed_workers[0]
        .transcript
        .entries
        .iter()
        .find(|e| matches!(e.kind, winc_agent::transcript::EntryKind::Tool { .. }))
        .unwrap()
        .id;
    app.handle_agent_hit_click(AgentHit::ToolToggle(child_tool_id), 0.0, 0.0);
    assert!(
        !app.agent.expanded_tools.contains(&child_tool_id),
        "子视图内折叠/展开工具不得污染主会话 expanded_tools"
    );
    assert!(
        app.agent
            .child_view
            .as_ref()
            .unwrap()
            .expanded_tools
            .contains(&child_tool_id),
        "子视图应独立维护自身的 expanded_tools"
    );

    // 7. 点击返回主会话按钮恢复主对话视图
    let back_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::ChildView(ChildViewHit::Back))
        .expect("返回主会话按钮应可见");
    click(&mut app, (back_btn.x + back_btn.w / 2.0, back_btn.y + back_btn.h / 2.0));
    paint(&mut app);
    assert!(app.agent.child_view.is_none(), "点击返回后应退出子 Agent 视图");
    assert_eq!(app.agent.transcript.entries.len(), parent_entries);

    // 8. 从 Worker 详情浮卡也可点击「工作视图」切入托管 Worker 视图
    app.open_agent_worker_detail(1);
    paint(&mut app);
    let detail_view_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::ChildView(ChildViewHit::OpenWorker(1)))
        .expect("Worker 详情浮卡底部应提供工作视图切换按钮");
    click(
        &mut app,
        (
            detail_view_btn.x + detail_view_btn.w / 2.0,
            detail_view_btn.y + detail_view_btn.h / 2.0,
        ),
    );
    paint(&mut app);
    assert!(app.agent.modal.is_none(), "切入子视图后应自动关闭 Worker 详情浮卡");
    assert!(app.agent.child_view.is_some(), "从 Worker 详情卡应成功切入子视图");
}
