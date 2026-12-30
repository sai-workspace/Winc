//! 【Winc Agent】【子会话标签】通过真实命中区域验证 Bot 下的子会话导航。

use super::*;
use crate::app::agent::subagent_view::ChildViewHit;

/// 【Winc Agent】【验证点击】根据 name 创建附带一份守护进程 Worker 快照的 Bot 应用并返回
fn bot_with_worker(name: &str) -> App {
    use crate::app::agent::daemon_bots::SidebarBotEntry;
    let dir = sample_folder(name);
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend = "daemon".into();
    app.agent.active_bot = Some(("alpha".into(), "Alpha".into()));
    app.agent.transcript.session_id = Some("bot_alpha".into());
    app.agent
        .transcript
        .push_user("核对工作进度".into(), Vec::new());
    app.agent.sidebar_bots = vec![SidebarBotEntry {
        bot_id: "alpha".into(),
        name: "Alpha".into(),
        online: true,
        active_workers: 1,
    }];
    let mut worker = sample_workers().remove(1);
    worker.summary.parent_session_id = "bot_alpha".into();
    worker.summary.status = "running".into();
    worker.summary.oneshot = false;
    worker.busy = true;
    let tr = std::sync::Arc::make_mut(&mut worker.transcript);
    tr.session_id = worker.summary.session_id.clone();
    tr.push_user("子任务".into(), Vec::new());
    tr.append_assistant("## 子任务结论\n\n**通过**\n\n```rust\nfn verify() {}\n```");
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(vec![worker]));
    app.relayout();
    paint(&mut app);
    app
}

/// 【Winc Agent】【验证点击】检查应用 app 中 hit 的中心命中目标，单击后重绘
fn click_hit(app: &mut App, hit: AgentHit) {
    let r = app.hits.agent.hit_rect(hit).expect("命中区域");
    let point = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert_eq!(app.hits.agent.hit_at(point.0, point.1), Some(hit));
    click(app, point);
    paint(app);
}

/// 【Winc Agent】【标签导航】验证点击侧栏、切回主会话、再次激活与关闭时的会话隔离
#[test]
fn sidebar_opens_one_child_tab_and_preserves_parent() {
    let mut app = bot_with_worker("bot-child-nav");
    let parent = app.agent.active_tab_key.clone();
    app.agent.composer.set_text("未发送的草稿");
    app.agent
        .recent_sessions
        .push(winc_agent::acp::SessionSummary {
            session_id: "sid-w2".into(),
            backend: app.agent.managed_workers[0].summary.acp.clone(),
            cwd: "/other".into(),
            title: "子任务历史".into(),
            parent_session_id: Some("bot_alpha".into()),
            updated_at: String::new(),
        });
    paint(&mut app);

    // 1. 【Winc Agent】【子会话入口】同一条运行中会话只出现一次，选择后不发起普通会话加载
    let rows = app.agent_thread_rows();
    assert_eq!(rows.iter().filter(|r| r.session_id == "sid-w2").count(), 1);
    let idx = rows.iter().position(|r| r.session_id == "sid-w2").unwrap();
    click_hit(&mut app, AgentHit::ThreadSelect(idx));
    let tabs = app.agent_open_tabs();
    assert_eq!(tabs.len(), 2);
    assert!(tabs[1].is_active && tabs[1].title.starts_with("子会话"));
    assert!(!tabs[0].is_active);
    assert_eq!(app.agent.active_tab_key, parent);
    assert_eq!(
        app.agent.transcript.session_id.as_deref(),
        Some("bot_alpha")
    );
    assert!(app.agent.pending_resume.is_none());
    assert!(app.hits.agent.composer_card.is_some());
    assert!(app.agent.composer.text().is_empty());
    assert!(app.hits.agent.hit_rect(AgentHit::ComposerStop).is_none());
    app.agent.composer.set_text("子会话草稿");
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ChildView(ChildViewHit::SendToWorker))
            .is_some()
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ChildView(ChildViewHit::Back))
            .is_some()
    );
    let (code_id, _) = app
        .hits
        .agent
        .code_blocks
        .iter()
        .find(|(_, text)| text.trim() == "fn verify() {}")
        .expect("子会话中的 Markdown 代码块应渲染为可复制的代码卡片");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::CodeCopy(*code_id))
            .is_some()
    );
    app.with_child_view_timeline(|app| {
        assert_eq!(app.agent.transcript.session_id.as_deref(), Some("sid-w2"));
        assert!(
            app.agent
                .transcript
                .entries
                .iter()
                .any(|e| e.text.contains("**通过**"))
        );
    });

    // 2. 【Winc Agent】【返回与关闭】反复切换保留子视图独立状态，关闭不停止 Worker
    app.agent
        .child_view
        .as_mut()
        .unwrap()
        .expanded_tools
        .insert(71);
    click_hit(&mut app, AgentHit::ThreadSelect(0));
    assert!(app.agent.child_view.is_none());
    assert!(app.hits.agent.code_blocks.is_empty());
    assert_eq!(app.agent.composer.text(), "未发送的草稿");
    click_hit(&mut app, AgentHit::AgentTab(1));
    assert_eq!(app.agent.composer.text(), "子会话草稿");
    assert!(
        app.agent
            .child_view
            .as_ref()
            .unwrap()
            .expanded_tools
            .contains(&71)
    );
    click_hit(&mut app, AgentHit::ThreadSelect(idx));
    assert_eq!(app.agent_open_tabs().len(), 2);
    click_hit(&mut app, AgentHit::AgentTabClose(1));
    assert_eq!(app.agent_open_tabs().len(), 1);
    assert!(app.agent.child_view.is_none());
    assert!(app.agent.managed_workers[0].busy);
    assert_eq!(app.agent.composer.text(), "未发送的草稿");
}

/// 【Winc Agent】【浮窗导航】验证名称直达子标签，详情仍可访问，移除 Worker 后返回主会话
#[test]
fn bot_worker_name_opens_tab_and_details_remain_available() {
    let mut app = bot_with_worker("bot-worker-name");
    click_hit(&mut app, AgentHit::PinnedHudTab(2));
    let title = AgentHit::ChildView(ChildViewHit::OpenWorker(0));
    let detail = AgentHit::WorkerDetailOpen(0);
    assert!(app.hits.agent.hit_rect(title).unwrap().w > app.hits.agent.hit_rect(detail).unwrap().w);
    click_hit(&mut app, title);
    assert!(app.agent.child_view.is_some());
    click_hit(&mut app, AgentHit::AgentTab(0));
    click_hit(&mut app, AgentHit::PinnedHudTab(2));
    click_hit(&mut app, detail);
    assert!(matches!(app.agent.modal, Some(AgentModal::WorkerDetail(_))));
    click_hit(&mut app, title);
    assert_eq!(app.agent_open_tabs().len(), 2);
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(Vec::new()));
    assert!(app.agent.child_view.is_none());
    assert_eq!(app.agent_open_tabs().len(), 1);
}

/// 【Winc Agent】【多标签切换】验证 Worker 列表重新排序后仍可按标识切换，主标签之间独立驻留
#[test]
fn child_tabs_follow_the_parent_and_stable_worker_id() {
    let mut app = bot_with_worker("bot-child-scope");
    let mut workers = app.agent.managed_workers.clone();
    let mut second = sample_workers().remove(0);
    second.summary.parent_session_id = "bot_alpha".into();
    workers.push(second);
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(workers.clone()));
    app.open_child_view_for_worker_idx(0);
    app.open_child_view_for_worker_idx(1);
    assert_eq!(app.agent_open_tabs().len(), 3);
    workers.reverse();
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(workers));
    paint(&mut app);
    click_hit(&mut app, AgentHit::AgentTab(1));
    app.with_child_view_timeline(|a| {
        assert_eq!(a.agent.transcript.session_id.as_deref(), Some("sid-w2"))
    });
    let parent = app.agent.active_tab_key.clone();
    app.switch_agent_backend_tab_offline("builtin", Some("new-thread".into()), None);
    assert!(app.agent.child_view.is_none());
    assert!(app.agent_open_tabs().iter().all(|t| !t.is_child()));
    app.activate_agent_tab_by_key(&parent);
    let tabs = app.agent_open_tabs();
    assert_eq!(tabs.iter().filter(|t| t.is_child()).count(), 2);
    let idx = tabs.iter().position(|t| t.session_id == "sid-w2").unwrap();
    app.activate_agent_tab_at(idx);
    assert!(app.agent.child_view.is_some());
}

/// 【Winc Agent】【归档子会话】仅将当前 Bot 的内置历史记录识别为可单独查看的子会话
#[test]
fn archived_child_rows_respect_bot_ownership() {
    let mut app = bot_with_worker("bot-child-archive");
    for owner in ["bot_alpha", "bot_beta"] {
        app.agent
            .recent_sessions
            .push(winc_agent::acp::SessionSummary {
                session_id: format!("archive-{owner}"),
                backend: "builtin".into(),
                cwd: "/other".into(),
                title: "历史任务".into(),
                parent_session_id: Some(owner.into()),
                updated_at: String::new(),
            });
    }
    let rows = app.agent_thread_rows();
    let mine = rows
        .iter()
        .find(|r| r.session_id == "archive-bot_alpha")
        .unwrap();
    assert!(mine.is_child() && mine.title.starts_with("子会话"));
    assert!(
        !rows
            .iter()
            .find(|r| r.session_id == "archive-bot_beta")
            .unwrap()
            .is_child()
    );
}

/// 【Winc Agent】【验证投递】点击发送、回车和即时引导都不能向主会话发送指令，失败时保留子标签草稿
#[test]
fn child_send_does_not_fall_back_to_parent() {
    let mut app = bot_with_worker("child-send");
    app.agent.busy = true;
    let count = app.agent.transcript.entries.len();
    app.agent.composer.set_text("父会话草稿");
    app.open_child_view_for_worker_idx(0);
    app.agent.composer.set_text("/new 仅交给 Worker");
    app.on_agent_composer_changed();
    paint(&mut app);
    assert_eq!(app.interactive_child_worker().unwrap().worker_id, "w-2");
    assert!(app.agent.completion_menu.is_none());
    assert!(app.hits.agent.hit_rect(AgentHit::ComposerSubmit).is_none());
    click_hit(&mut app, AgentHit::ChildView(ChildViewHit::SendToWorker));
    assert!(app.agent.toast.as_ref().is_some_and(|(_, error, _)| *error));
    app.agent_steer_now();
    app.agent_composer_enter(!app.agent.submit_with_enter(&app.config));
    assert_eq!(app.agent.composer.text(), "/new 仅交给 Worker");
    assert_eq!(app.agent.transcript.entries.len(), count);
    assert!(app.agent.prompt_queue.is_empty());
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(Vec::new()));
    assert_eq!(app.agent.composer.text(), "父会话草稿");
    assert!(app.agent.busy);
}

/// 【Winc Agent】【验证回执】回执到达时，主会话与已修改的草稿均不受影响
#[test]
fn worker_ack_follows_parked_draft() {
    let mut app = bot_with_worker("child-ack");
    app.agent.composer.set_text("父会话草稿");
    app.open_child_view_for_worker_idx(0);
    app.agent.composer.set_text("草稿");
    app.track_child_send(1, "草稿".into());
    app.agent.composer.set_text("新草稿");
    app.finish_child_send(1, true, "成功".into());
    assert_eq!(app.agent.composer.text(), "新草稿");
    app.track_child_send(2, "新草稿".into());
    app.exit_child_agent_view();
    app.finish_child_send(2, true, "成功".into());
    assert_eq!(app.agent.composer.text(), "父会话草稿");
    app.open_child_view_for_worker_idx(0);
    assert!(app.agent.composer.text().is_empty());
    let mut workers = app.agent.managed_workers.clone();
    workers[0].summary.oneshot = true;
    workers[0].summary.status = "completed".into();
    workers[0].busy = false;
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(workers));
    paint(&mut app);
    assert!(app.hits.agent.composer_card.is_none());
    assert!(app.interactive_child_worker().is_none());
}

/// 【Winc Agent】【等待入口】无参数，验证等待行标题直接进入子会话，右侧仍可展开，无返回值
#[test]
fn worker_wait_title_opens_child_tab() {
    use winc_agent::transcript::{Entry, EntryKind};

    let mut app = bot_with_worker("bot-worker-wait");
    app.agent.transcript.entries.push(Entry {
        id: 72,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "wait-2".into(),
            name: "worker".into(),
            title: "worker wait w-2".into(),
            kind: "other".into(),
            status: "in_progress".into(),
            raw_input: Some(json!({"action": "wait", "target": "w-2"})),
            output: String::new(),
            diffs: Vec::new(),
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    paint(&mut app);
    let title = AgentHit::ChildView(ChildViewHit::OpenSubagent(72));
    let row = app.hits.agent.hit_rect(AgentHit::ToolToggle(72)).unwrap();
    assert!(row.w > app.hits.agent.hit_rect(title).unwrap().w);
    click_hit(&mut app, title);
    assert!(app.agent.child_view.is_some());
    assert!(app.agent.modal.is_none());
}

/// 【Winc Agent】【工具回放】向 tr 追加完整回合，返回工具和回复的条目标识
fn tool_turn(tr: &mut winc_agent::transcript::Transcript) -> (u64, u64) {
    tr.push_user("检查分支".into(), Vec::new());
    tr.begin_turn();
    let tool = tr.upsert_tool(
        "git-status".into(),
        Some("Bash".into()),
        Some("git status --short".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "command": "git status --short" })),
        Some(" M src/main.rs".into()),
        Vec::new(),
    );
    tr.append_assistant("发现一项改动。");
    let answer = tr.entries.last().unwrap().id;
    tr.finish_turn("test", "end_turn", None);
    (tool, answer)
}

/// 【Winc Agent】【工具交互】验证父子会话均保留工具入口，手动收起互不影响
#[test]
fn bot_and_worker_show_completed_tools_and_keep_independent_folds() {
    let mut app = bot_with_worker("bot-tool-turn");
    let (tool, answer) = tool_turn(&mut app.agent.transcript);
    paint(&mut app);
    click_hit(&mut app, AgentHit::ToolToggle(tool));
    click_hit(&mut app, AgentHit::TurnWorkToggle(answer));
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ToolToggle(tool))
            .is_none()
    );

    let worker = &mut app.agent.managed_workers[0];
    worker.busy = false;
    let (child_tool, child_answer) = tool_turn(std::sync::Arc::make_mut(&mut worker.transcript));
    app.open_child_view_for_worker_idx(0);
    paint(&mut app);
    click_hit(&mut app, AgentHit::ToolToggle(child_tool));
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(&mut app, "worker-tool-detail");
    }
    click_hit(&mut app, AgentHit::TurnWorkToggle(child_answer));
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ToolToggle(child_tool))
            .is_none()
    );
    click_hit(&mut app, AgentHit::ChildView(ChildViewHit::Back));
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ToolToggle(tool))
            .is_none()
    );
    click_hit(&mut app, AgentHit::TurnWorkToggle(answer));
    click_hit(&mut app, AgentHit::ToolToggle(tool));
}

/// 【Winc Agent】【跨端审批】验证主聊天只关闭匹配的卡片，迟到回执不影响新请求
#[test]
fn bot_review_resolved_elsewhere_closes_only_matching_request() {
    use winc_agent::acp::{AcpEvent, PermissionRequest};
    let mut app = bot_with_worker("remote-approval");
    let request = PermissionRequest {
        rpc_id: "bot_review_ny-current".into(),
        session_id: "bot_alpha".into(),
        tool_call_id: "worker-call".into(),
        title: "Worker".into(),
        kind: "execute".into(),
        raw_input: None,
        options: vec![],
        audit_escalation: None,
    };
    app.handle_agent_acp_event("daemon", AcpEvent::PermissionRequested(request));
    for (session, key, open) in [
        ("bot_beta", "bot_review_ny-current", true),
        ("bot_alpha", "bot_review_ny-old", true),
        ("bot_alpha", "bot_review_ny-current", false),
    ] {
        app.handle_agent_acp_event(
            "daemon",
            AcpEvent::PermissionResolved {
                session_id: session.into(),
                rpc_id: key.into(),
            },
        );
        assert_eq!(app.agent.permission.is_some(), open);
        assert_eq!(
            app.agent
                .elicitation
                .as_ref()
                .is_some_and(|e| e.is_review()),
            open
        );
    }
}

/// 【子代理】【审批回执】无参数，验证问答选择按原编号返回，未选中不能提交，取消不放行，无返回值
#[test]
fn daemon_review_uses_existing_question_controls() {
    use winc_agent::acp::{AcpCommand, AcpEvent};
    let mut app = bot_with_worker("worker-approval-reply");
    let mut host = winc_agent::AgentHost::new(std::sync::Arc::new(|| {}));
    let rx = host.inject_recording_backend("daemon");
    app.agent.host = Some(host);
    let mut req = sample_workers().remove(0).pending_permission.unwrap();
    req.session_id = "bot_alpha".into();
    req.title = "子会话 · audit (w-1)".into();
    req.options[1] = PermissionOption {
        option_id: "reject_once".into(),
        kind: "reject_once".into(),
        name: "拒绝".into(),
    };
    req.options.reverse();
    for (i, choice) in [Some(1), Some(0), None].into_iter().enumerate() {
        req.rpc_id = json!(format!("bot_review_ny-{i}"));
        app.handle_agent_acp_event("daemon", AcpEvent::PermissionRequested(req.clone()));
        paint(&mut app);
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::PermissionOption(0))
                .is_none()
        );
        let question = app.agent.elicitation.as_ref().unwrap();
        assert!(
            question
                .current_field()
                .unwrap()
                .title
                .contains("cargo check")
        );
        assert!(question.selections[0].is_empty());
        app.submit_agent_elicitation(true);
        assert!(rx.try_recv().is_err());
        if let Some(index) = choice {
            click_hit(&mut app, AgentHit::ElicitationOption(index));
            click_hit(&mut app, AgentHit::ElicitationSubmit);
        } else {
            click_hit(&mut app, AgentHit::ElicitationCancel);
        }
        let AcpCommand::AnswerPermission { rpc_id, option_id } = rx.try_recv().unwrap() else {
            panic!("审批必须使用原权限回执");
        };
        assert_eq!(rpc_id, req.rpc_id);
        assert_eq!(option_id, choice.map(|i| req.options[i].option_id.clone()));
        assert!(app.agent.elicitation.is_none() && app.agent.permission.is_none());
    }
}

/// 【子代理】【会话隔离】无参数，验证后台派发、快照重排、并发审批与撤回不会串到其他会话，无返回值
#[test]
fn local_review_follows_parent_and_preserves_answers() {
    use crate::app::agent::sessions::ThreadSlot;
    let mut app = app_with(&sample_folder("worker-approval-parent"), false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("other".into());
    let mut transcript = winc_agent::Transcript::new();
    transcript.session_id = Some("sess-main".into());
    let slot = ThreadSlot::for_test("builtin", transcript, true);
    app.agent.parallel_sessions.insert("parked".into(), slot);

    // 1. 【子代理】【并行审批】两个子代理使用相同的请求编号
    let mut workers = sample_workers();
    let mut second = workers[0].pending_permission.clone().unwrap();
    second.session_id = workers[1].summary.session_id.clone().unwrap();
    workers[1].pending_permission = Some(second);
    workers[1].summary.parent_session_id = "sess-main".into();
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(workers.clone()));
    assert!(app.agent.elicitation.is_none());
    assert!(app.agent.parallel_sessions["parked"].elicitation.is_some());
    app.activate_agent_tab_by_key("parked");
    app.elicitation_toggle_option(1);
    workers.reverse();
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(workers.clone()));
    let el = app.agent.elicitation.as_ref().unwrap();
    assert!(el.current_field().unwrap().title.contains("w-1"));
    assert!(el.selections[0].contains(&1));
    app.clear_agent_elicitation_if_matches(None);
    assert!(app.agent.elicitation.is_some());

    // 2. 【子代理】【撤销请求】切换到下一项时不能复用前一项的同意选项
    workers.pop();
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(workers));
    let el = app.agent.elicitation.as_ref().unwrap();
    assert!(el.current_field().unwrap().title.contains("w-2"));
    assert!(el.selections[0].is_empty());
    app.open_child_view_for_worker_idx(0);
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ElicitationOption(1))
            .is_some()
    );
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(vec![]));
    assert!(app.agent.elicitation.is_none());
}

/// 【子代理】【问答共存】无参数，检查审批不会覆盖普通提问和输入草稿，提交后恢复待审批操作，无返回值
#[test]
fn pending_review_waits_for_normal_question() {
    use winc_agent::acp::{AcpEvent, ElicitationField, ElicitationFieldKind, ElicitationRequest};
    let mut app = bot_with_worker("worker-approval-draft");
    app.open_agent_elicitation(ElicitationRequest {
        rpc_id: json!(23),
        session_id: "bot_alpha".into(),
        mode: "form".into(),
        elicitation_id: "question".into(),
        message: String::new(),
        url: None,
        fields: vec![ElicitationField {
            key: "text".into(),
            title: "选择目录".into(),
            description: String::new(),
            required: true,
            kind: ElicitationFieldKind::Text {
                default: String::new(),
            },
            other_key: None,
            other_title: String::new(),
        }],
    });
    app.agent.elicitation.as_mut().unwrap().custom_inputs[0].set_text("已有草稿");
    let mut req = sample_workers().remove(0).pending_permission.unwrap();
    req.session_id = "bot_alpha".into();
    req.rpc_id = json!("bot_review_ny-wait");
    app.handle_agent_acp_event("daemon", AcpEvent::PermissionRequested(req));
    let el = app.agent.elicitation.as_ref().unwrap();
    assert!(!el.is_review());
    assert_eq!(el.custom_inputs[0].text(), "已有草稿");
    app.submit_agent_elicitation(true);
    let el = app.agent.elicitation.as_ref().unwrap();
    assert!(el.is_review());
    assert_eq!(el.req.rpc_id, json!("bot_review_ny-wait"));
}

/// 【共享服务】【跨端裁决】验证后台同名子任务与普通提问按会话、请求分别撤销，不改变前台选择。
#[test]
fn shared_snapshots_and_decisions_follow_their_parent() {
    use crate::app::agent::sessions::ThreadSlot;
    use winc_agent::acp::{AcpEvent, ElicitationRequest};
    let mut app = app_with(&sample_folder("shared-review-parent"), false);
    app.agent.host = Some(winc_agent::AgentHost::new(std::sync::Arc::new(|| {})));
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("front".into());
    let mut transcript = winc_agent::Transcript::new();
    transcript.session_id = Some("back".into());
    let slot = ThreadSlot::for_test("builtin", transcript, true);
    app.agent.parallel_sessions.insert("parked".into(), slot);
    // 1. 两组快照刻意共用短编号与请求编号
    for id in ["front", "back"] {
        let mut worker = sample_workers().remove(0);
        worker.summary.parent_session_id = id.into();
        app.handle_agent_worker_snapshots("builtin", id.into(), vec![worker]);
    }
    assert!(app.agent.parallel_sessions["parked"].elicitation.is_some());
    app.elicitation_toggle_option(1);
    app.handle_agent_worker_snapshots("builtin", "back".into(), vec![]);
    assert!(app.agent.parallel_sessions["parked"].elicitation.is_none());
    assert!(app.agent.elicitation.as_ref().unwrap().selections[0].contains(&1));
    assert_eq!(
        app.agent.managed_workers[0].summary.parent_session_id,
        "front"
    );
    // 2. 他端回复时，迟到的旧回执与同编号其他会话均不能关闭当前表单
    for id in ["front", "back"] {
        app.handle_agent_acp_event(
            "builtin",
            AcpEvent::ElicitationRequested(ElicitationRequest {
                rpc_id: json!(77),
                session_id: id.into(),
                mode: "form".into(),
                elicitation_id: "ask".into(),
                message: String::new(),
                url: None,
                fields: vec![],
            }),
        );
    }
    let resolved = |id: &str, rpc| AcpEvent::PermissionResolved {
        session_id: id.into(),
        rpc_id: json!(rpc),
    };
    assert!(app.agent.parallel_sessions["parked"].elicitation.is_some());
    app.handle_agent_acp_event("builtin", resolved("back", 77));
    assert!(app.agent.parallel_sessions["parked"].elicitation.is_none());
    app.handle_agent_acp_event("builtin", resolved("front", 76));
    assert!(!app.agent.elicitation.as_ref().unwrap().is_review());
    app.handle_agent_acp_event("builtin", resolved("front", 77));
    assert!(app.agent.elicitation.as_ref().unwrap().is_review());
}
