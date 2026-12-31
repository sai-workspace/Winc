//! 【Winc Agent】【右上角 Worker HUD 与详情/审批/合并浮卡回归测试】覆盖：
//! 1. 统一 `WorkerRuntime` 托管的异构 Worker 收拢在右上角 Worker HUD，不污染顶部主标签栏；
//! 2. 点击 HUD 胶囊展开浮窗，清晰列出各 Worker 后端徽标、状态与待审批高亮；
//! 3. 点击条目弹出紧凑详情浮卡，待审批 Worker 在派发会话中显示问答，在详情页显示停止按钮，带 Worktree 已完成 Worker 渲染合并/Squash/关闭按钮；
//! 4. 亮/暗双主题离屏渲染验证。

use serde_json::json;
use winc_agent::acp::{PermissionOption, PermissionRequest};
use winc_agent::{
    WorkerDetailSnapshot, WorkerPermissionPolicy, WorkerRuntimeEvent, WorkerSummary,
    WorkerTranscriptLine,
};

use super::*;
use crate::app::agent::{AgentHit, AgentModal};

fn sample_workers() -> Vec<WorkerDetailSnapshot> {
    let w1 = WorkerDetailSnapshot {
        config_options: vec![],
        summary: WorkerSummary {
            worker_id: "w-1".into(),
            name: "audit-codex".into(),
            status: "waiting_permission".into(),
            acp: "codex".into(),
            acp_cmd: "codex-acp".into(),
            model: "gpt-5.3-codex".into(),
            cwd: "/tmp/demo".into(),
            parent_session_id: "sess-main".into(),
            session_id: Some("sid-w1".into()),
            permission: WorkerPermissionPolicy::Ask,
            oneshot: false,
            depth: 1,
            turns_completed: 0,
            role: Some("reviewer".into()),
            group: Some("audit".into()),
            scope: None,
            worktree_branch: None,
            worktree_path: None,
            timeout_secs: Some(300),
            duration_ms: Some(4200),
            tool_calls_count: 2,
            changed_files: Vec::new(),
            diff_stat: None,
            exit_reason: None,
            artifact_path: None,
            progress: Some("1/3 核对检查结果".into()),
            last_reply: None,
            last_error: None,
        },
        busy: true,
        pending_permission: Some(PermissionRequest {
            rpc_id: json!(42),
            session_id: "sid-w1".into(),
            tool_call_id: "tc-1".into(),
            title: "bash: cargo check".into(),
            kind: "execute".into(),
            raw_input: Some(json!({"command": "cargo check"})),
            options: vec![
                PermissionOption {
                    option_id: "allow_once".into(),
                    name: "允许一次".into(),
                    kind: "allow_once".into(),
                },
                PermissionOption {
                    option_id: "allow_always".into(),
                    name: "始终允许".into(),
                    kind: "allow_always".into(),
                },
            ],
            audit_escalation: None,
        }),
        recent_lines: vec![
            WorkerTranscriptLine {
                kind: "user".into(),
                title: "任务指令".into(),
                text: "检查核心模块的边界错误与并发风险".into(),
                status: None,
            },
            WorkerTranscriptLine {
                kind: "tool".into(),
                title: "bash: cargo check".into(),
                text: "等待人工放行命令执行".into(),
                status: Some("running".into()),
            },
        ],
        transcript: std::sync::Arc::new(winc_agent::Transcript::new()),
    };

    let w2 = WorkerDetailSnapshot {
        config_options: vec![],
        summary: WorkerSummary {
            worker_id: "w-2".into(),
            name: "coder-fix".into(),
            status: "completed".into(),
            acp: "builtin".into(),
            acp_cmd: "builtin".into(),
            model: "deepseek-v4.1".into(),
            cwd: "/tmp/wt/w-2".into(),
            parent_session_id: "sess-main".into(),
            session_id: Some("sid-w2".into()),
            permission: WorkerPermissionPolicy::Ask,
            oneshot: true,
            depth: 1,
            turns_completed: 1,
            role: Some("coder".into()),
            group: Some("audit".into()),
            scope: None,
            worktree_branch: Some("agy-worker/w-2-coder-fix-1001".into()),
            worktree_path: Some("/tmp/wt/w-2".into()),
            timeout_secs: Some(600),
            duration_ms: Some(12800),
            tool_calls_count: 5,
            changed_files: vec!["src/lib.rs".into(), "src/worker.rs".into()],
            diff_stat: Some("2 files changed, 48 insertions(+), 6 deletions(-)".into()),
            exit_reason: Some("completed".into()),
            artifact_path: None,
            progress: Some("3/3".into()),
            last_reply: Some("已完成隔离 Worktree 改动并通过单元测试。".into()),
            last_error: None,
        },
        busy: false,
        pending_permission: None,
        recent_lines: vec![WorkerTranscriptLine {
            kind: "assistant".into(),
            title: "回复".into(),
            text: "已完成隔离 Worktree 改动并通过单元测试。".into(),
            status: None,
        }],
        transcript: std::sync::Arc::new(winc_agent::Transcript::new()),
    };
    vec![w1, w2]
}

#[test]
fn worker_hud_and_detail_modal_cover_approval_and_worktree_merge() {
    let dir = sample_folder("agent-v12-worker-hud");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("sess-main".into());
    app.agent.transcript.push_user("派发两个异构 Worker 并行审查与修复".into(), Vec::new());

    let tabs_before = app.agent_open_tabs().len();
    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(sample_workers()));
    assert_eq!(
        app.agent_open_tabs().len(),
        tabs_before,
        "托管 Worker 应仅收拢在右上角 HUD，不应污染顶部主标签栏"
    );

    // 1. 渲染主画面并点击右上角 Worker HUD 胶囊展开浮窗
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::ElicitationOption(0)).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::ElicitationCustomInput).is_none());
    let hud_chip = app
        .hits
        .agent
        .hit_rect(AgentHit::PinnedHudTab(2))
        .expect("右上角应绘制 Worker HUD 胶囊");
    click(
        &mut app,
        (hud_chip.x + hud_chip.w / 2.0, hud_chip.y + hud_chip.h / 2.0),
    );
    paint(&mut app);

    shoot_if_asked(&mut app, "worker-hud-progress");
    let with_progress = app.hits.agent.pinned_hud_card.unwrap().h;
    for worker in &mut app.agent.managed_workers {
        worker.summary.progress = None;
    }
    paint(&mut app);
    assert!(app.hits.agent.pinned_hud_card.unwrap().h < with_progress);
    app.agent.managed_workers = sample_workers();
    paint(&mut app);

    let row0 = app
        .hits
        .agent
        .hit_rect(AgentHit::WorkerDetailOpen(0))
        .expect("HUD 展开浮窗应列出第 0 个托管 Worker");
    assert!(
        app.hits.agent.hit_rect(AgentHit::WorkerDetailOpen(1)).is_some(),
        "HUD 展开浮窗应列出第 1 个托管 Worker"
    );

    // 2. 点击第 0 项打开待审批 Worker 详情卡，验证停止按钮可见
    click(&mut app, (row0.x + row0.w / 2.0, row0.y + row0.h / 2.0));
    shoot_if_asked(&mut app, "worker-detail-progress");
    assert!(matches!(app.agent.modal, Some(AgentModal::WorkerDetail(_))));
    assert!(app.hits.agent.hit_rect(AgentHit::WorkerCancel).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::WorkerClose).is_some());

    // 3. 切换打开第 1 项（已完成且带 Worktree），验证合并/Squash/关闭按钮渲染并校验暗色主题
    app.open_agent_worker_detail(1);
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::WorkerMerge(false)).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::WorkerMerge(true)).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::WorkerClose).is_some());

    let mut dark_app = app_with(&dir, true);
    dark_app.agent.open = true;
    dark_app.agent.activated = true;
    dark_app.agent.maximized = true;
    dark_app.agent.motion = None;
    dark_app.agent.grow = None;
    dark_app.agent.transcript.session_id = Some("sess-main".into());
    dark_app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(sample_workers()));
    paint(&mut dark_app);
    assert!(dark_app.hits.agent.hit_rect(AgentHit::ElicitationOption(0)).is_some());
}

/// 【Winc Agent】【休眠目标】无参数，验证仅休眠时预留唤醒说明，暂停和终止入口保持可用。
#[test]
fn sleeping_goal_shows_wake_context_without_losing_controls() {
    use winc_agent::acp::{ThreadGoal, ThreadGoalStatus};

    let dir = sample_folder("agent-goal-wake");
    let mut app = app_with(&dir, true);
    app.agent.open = true;
    app.agent.maximized = true;
    app.agent.activated = true;
    app.agent.transcript.session_id = Some("sess-main".into());
    app.agent.transcript.push_user("跟进构建结果".into(), Vec::new());
    app.agent.current_goal = Some(ThreadGoal {
        goal_id: "follow-build".into(),
        continuation: Default::default(),
        objective: "等待持续集成完成后检查构建报告".into(),
        status: ThreadGoalStatus::Sleeping,
        token_budget: Some(20_000),
        tokens_used: 4300,
        time_used_seconds: 25,
        created_at: 0,
        updated_at: 0,
        wake_at: Some(1_800_000_000_000),
        wake_reason: Some("等待下一次构建结果".into()),
    });
    app.agent.pinned_hud_tab = Some(3);
    shoot_if_asked(&mut app, "sleeping-goal");
    let sleeping = app.hits.agent.pinned_hud_card.unwrap();
    for hit in [AgentHit::GoalResume, AgentHit::GoalStop] {
        let r = app.hits.agent.hit_rect(hit).unwrap();
        assert!(r.bottom() <= sleeping.bottom());
    }
    app.agent.current_goal.as_mut().unwrap().status = ThreadGoalStatus::Active;
    paint(&mut app);
    assert!(app.hits.agent.pinned_hud_card.unwrap().h < sleeping.h);
}

#[test]
fn worker_management_calls_do_not_pollute_hud_and_synced_worker_opens_child_view() {
    let dir = sample_folder("agent-v12-worker-filter-and-child");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend = "daemon".into();
    app.agent.transcript.session_id = Some("bot_sai-bot-01".into());
    app.agent.transcript.push_user("核对 worker 状态并打开会话".into(), Vec::new());

    // 1. 模拟 Bot 频繁调用非 spawn 的 worker 控制工具：绝不得污染 SubagentTracker 或右上角 HUD
    for (idx, (title, args)) in [
        ("worker sessions", serde_json::json!({"action": "sessions"})),
        ("worker attach", serde_json::json!({"action": "attach", "session_id": "agy-1"})),
        ("worker status wa-1", serde_json::json!({"action": "status", "target": "wa-1"})),
        ("worker send wa-1", serde_json::json!({"action": "send", "target": "wa-1", "prompt": "继续"})),
    ]
    .into_iter()
    .enumerate()
    {
        let cid = format!("call-mgmt-{idx}");
        app.agent.transcript.upsert_tool(
            cid.clone(),
            Some("worker".into()),
            Some(title.into()),
            Some("other".into()),
            Some("completed".into()),
            Some(args),
            Some("ok".into()),
            Vec::new(),
        );
        if let Some(snap) = app.agent.transcript.tool_snapshot(&cid) {
            app.agent.subagents.update(snap);
        }
    }
    assert!(
        app.agent.subagents.agents.is_empty(),
        "非 spawn 的 worker 控制工具不应出现在子代理列表中"
    );

    // 2. 注入真实的 worker spawn 工具卡，随后由守护进程同步带完整 Transcript 的已完成 Worker 快照
    app.agent.transcript.upsert_tool(
        "call-spawn-2".into(),
        Some("worker".into()),
        Some("worker spawn context-takeover-finder".into()),
        Some("other".into()),
        Some("completed".into()),
        Some(serde_json::json!({"action": "spawn", "name": "context-takeover-finder", "acp": "agy"})),
        Some("已启动 Worker `context-takeover-finder` (w-2) [agy]".into()),
        Vec::new(),
    );
    if let Some(snap) = app.agent.transcript.tool_snapshot("call-spawn-2") {
        app.agent.subagents.update(snap);
    }

    let mut worker_tr = winc_agent::Transcript::new();
    worker_tr.push_user("查找实验开关位置".into(), Vec::new());
    worker_tr.append_assistant("开关位于 `experimental.self_managed_context`。");
    worker_tr.mark_loaded_turns_finished();
    let mut done_worker = sample_workers().remove(1);
    done_worker.summary.worker_id = "w-2".into();
    done_worker.summary.name = "context-takeover-finder".into();
    done_worker.summary.status = "idle".into();
    done_worker.busy = false;
    done_worker.transcript = std::sync::Arc::new(worker_tr);

    app.handle_agent_worker_event(WorkerRuntimeEvent::SnapshotsChanged(vec![done_worker]));
    assert_eq!(
        app.agent.subagents.agents[0].phase,
        winc_agent::subagent::Phase::Completed,
        "权威快照到达后，spawn 记录状态必须同步收敛为 Completed"
    );

    // 3. 切入托管 Worker 完整对话视图并完成一帧原生时间线渲染
    app.open_child_view_for_worker_idx(0);
    assert!(app.agent.child_view.is_some());
    paint(&mut app);
}

#[path = "bot_child_tabs.rs"]
mod bot_child_tabs;
