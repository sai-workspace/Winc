//! 【Winc Agent】【五项体验修复离线视觉与行为回归测试】覆盖：
//! 1. `worked 22s` 折叠条严格左对齐正文主列；
//! 2. 「已改动的文件」仅锚定在已完成回合的最后一条最终答复正文之后，绝不出现在中间叙述或流式进行中；
//! 3. 右上角悬浮 HUD 与窄栏顶栏完整适配内置 `Goal`、内置 `Worker`（子代理 + 后台任务 + 并行标签）；
//! 4. `/tree` 具备真实矢量连接线拓扑，且 `SessionTreeNavigated` 完整回放目标分支而非空白；
//! 5. 上下文窗口紧贴锚定在输入台正上方且所有细项按 Magpie 算法严丝合缝校准至 `used_tokens`。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;
use winc_agent::acp::{
    AcpEvent, SessionTreeNavigated, SessionTreeNode, SessionTreeNodeKind, SessionTreeSnapshot,
    SessionUpdate, SystemPromptSnapshot, ThreadGoal, ThreadGoalStatus, ToolDefinitionSnapshot,
    ToolDiff, TurnUsage,
};

use super::*;
use crate::app::agent::context_window::{ContextCategory, ContextViewMode};
use crate::app::agent::sessions::ThreadSlot;
use crate::app::agent::{AgentHit, AgentModal};

/// 构造离屏 Agent 应用实例（可指定是否最大化与深浅主题）。
fn build_v6_app(name: &str, dark: bool, maximized: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = maximized;
    app.agent.motion = None;
    app.agent.grow = None;
    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 快照，否则执行完整渲染校验。
fn shoot_v6(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn fix1_and_fix2_worked_bar_left_aligned_and_changed_files_only_on_final_reply() {
    let (mut app, dir) = build_v6_app("agent-v6-work-and-changes", false, true);
    app.agent.transcript.session_id = Some("v6-fix12".into());
    app.agent.transcript.title = Some("验证左对齐与改动文件锚点".into());

    // 1. 回合中途：用户 -> 编辑工具 -> 中间叙述 -> 后续执行工具（绝不能在中间叙述后挂改动文件卡）
    app.agent
        .transcript
        .push_user("请修改布局并跑一下测试".into(), Vec::new());
    app.agent.busy = true;
    app.agent.transcript.begin_turn();
    app.agent.transcript.turn_started = Some(Instant::now() - Duration::from_secs(22));
    app.agent.transcript.upsert_tool(
        "ed-mid".into(),
        Some("edit_file".into()),
        Some("edit_file src/view/header.rs".into()),
        Some("edit".into()),
        Some("completed".into()),
        Some(json!({ "path": "src/view/header.rs" })),
        Some("Updated header.rs".into()),
        vec![ToolDiff {
            path: "src/view/header.rs".into(),
            old_text: "const W: f32 = 120.0;".into(),
            new_text: "const W: f32 = 180.0;".into(),
        }],
    );
    app.agent
        .transcript
        .append_assistant("已改好 header.rs，接下来运行测试核验。");
    let mid_asst_id = app.agent.transcript.entries.last().unwrap().id;
    app.agent.transcript.upsert_tool(
        "bash-mid".into(),
        Some("bash".into()),
        Some("cargo test".into()),
        Some("execute".into()),
        Some("in_progress".into()),
        Some(json!({ "command": "cargo test" })),
        Some("running 12 tests...".into()),
        Vec::new(),
    );
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnChangesToggle(mid_asst_id))
            .is_none(),
        "中间叙述后面还有后续工具且回合未完成时，绝不能提前展示已改动文件列表"
    );

    // 2. 工具结束并输出最后正文但仍未 `finish_turn`（流式输出中）：仍不应提前挂出已改动文件卡
    app.agent.transcript.upsert_tool(
        "bash-mid".into(),
        Some("bash".into()),
        Some("cargo test".into()),
        Some("execute".into()),
        Some("completed".into()),
        None,
        Some("test result: ok. 12 passed".into()),
        Vec::new(),
    );
    app.agent
        .transcript
        .append_assistant("全部 12 项测试均已通过，改动已收尾。");
    let final_asst_id = app.agent.transcript.entries.last().unwrap().id;
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnChangesToggle(mid_asst_id))
            .is_none(),
        "非最后一条正文永远不挂改动文件列表"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnChangesToggle(final_asst_id))
            .is_none(),
        "最终答复仍在流式进行、尚未 finish_turn 时不应提前出现改动文件列表"
    );

    // 3. 回合正式完成后：改动文件仅挂在最终答复后，且 `worked 22s` 紧贴主阅读列左侧（非居中）
    app.agent.busy = false;
    app.agent
        .transcript
        .finish_turn("Gemini 4 Pro", "end_turn", None);
    shoot_v6(&mut app, "agent-v6-worked-left-light");

    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnChangesToggle(mid_asst_id))
            .is_none(),
        "完成后中间叙述仍不得挂出改动文件卡"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnChangesToggle(final_asst_id))
            .is_some(),
        "回合正式完成后应在最终答复后展示已改动文件汇总卡"
    );
    let toggle_r = app
        .hits
        .agent
        .hit_rect(AgentHit::TurnWorkToggle(final_asst_id))
        .expect("应渲染 worked 22s 折叠条");
    let final_box = app
        .hits
        .agent
        .assistant_boxes
        .iter()
        .find(|b| b.entry_id == final_asst_id)
        .expect("最终正文应有可拖选文本盒");
    assert!(
        (toggle_r.x - final_box.rect.x).abs() <= 16.0,
        "worked 折叠条应与正文左沿齐平（toggle.x={}, body.x={}）",
        toggle_r.x,
        final_box.rect.x
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fix3_top_right_hud_adapts_builtin_goal_and_workers_and_docked_header_buttons() {
    let (mut app, dir) = build_v6_app("agent-v6-hud-goal-worker", false, true);
    app.agent.transcript.session_id = Some("v6-fix3".into());
    app.agent.transcript.title = Some("长程自治目标与并行 Worker".into());
    app.agent
        .transcript
        .push_user("并行跑构建分析并追踪长程目标".into(), Vec::new());
    app.agent
        .transcript
        .append_assistant("已启动后台 Worker 与长程目标监控。");

    // 1. 注入内置长程 Goal，并通过真实 ACP 事件路由注册内置后台命令、Worker 子代理与运行中的并行 Worker 标签
    app.agent.current_goal = Some(ThreadGoal {
        goal_id: "goal-01".into(),
        continuation: Default::default(),
        objective: "重构渲染管线并确保全部 6 个 crate 零警告通过".into(),
        status: ThreadGoalStatus::Active,
        token_budget: Some(500_000),
        tokens_used: 142_000,
        time_used_seconds: 95,
        created_at: 1_700_000_000,
        updated_at: 1_700_000_095,
        wake_at: None,
        wake_reason: None,
    });
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "v6-fix3".into(),
            update: SessionUpdate::ToolCall {
                call_id: "bg-cargo-1".into(),
                name: "bash".into(),
                title: "cargo clippy --workspace".into(),
                kind: "execute".into(),
                status: "in_progress".into(),
                raw_input: Some(json!({ "command": "cargo clippy --workspace", "background": true })),
                output: None,
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    let bg_entry = app.agent.transcript.entries.last().unwrap().id;
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "v6-fix3".into(),
            update: SessionUpdate::ToolCall {
                call_id: "sub-worker-1".into(),
                name: "spawn_worker".into(),
                title: "worker: 审查上下文窗口计算精度".into(),
                kind: "other".into(),
                status: "in_progress".into(),
                raw_input: Some(json!({ "role": "Context Auditor", "prompt": "verify magpie calibration" })),
                output: None,
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    let worker_entry = app.agent.transcript.entries.last().unwrap().id;
    let mut bg_tr = winc_agent::Transcript::new();
    bg_tr.session_id = Some("worker-tab-2".into());
    bg_tr.title = Some("Worker: Codex 代码审查".into());
    app.agent.tab_order.push("tab-worker-2".into());
    app.agent.parallel_sessions.insert(
        "tab-worker-2".into(),
        ThreadSlot::for_test("codex", bg_tr, true),
    );
    paint(&mut app);

    // 2. 验证右上角悬浮 HUD 同时出现 Goal (tab=3) 与 Worker (tab=2) 胶囊，并展开 Goal 浮窗截图
    let goal_chip = app
        .hits
        .agent
        .hit_rect(AgentHit::PinnedHudTab(3))
        .expect("有内置 Goal 时右上角悬浮 HUD 应展示 Goal 胶囊");
    let worker_chip = app
        .hits
        .agent
        .hit_rect(AgentHit::PinnedHudTab(2))
        .expect("有内置 Worker/后台任务/并行标签时右上角应展示 Worker 胶囊");

    app.handle_agent_hit_click(
        AgentHit::PinnedHudTab(3),
        goal_chip.x + goal_chip.w / 2.0,
        goal_chip.y + goal_chip.h / 2.0,
    );
    shoot_v6(&mut app, "agent-v6-hud-goal-light");
    assert!(
        app.hits.agent.hit_rect(AgentHit::GoalPause).is_some(),
        "Goal 展开浮窗应提供内置暂停按钮"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::GoalStop).is_some(),
        "Goal 展开浮窗应提供内置终止按钮"
    );

    // 3. 切换展开 Worker 浮窗，校验同时列出子代理、后台任务与可点击切换的并行 Worker 标签
    app.handle_agent_hit_click(
        AgentHit::PinnedHudTab(2),
        worker_chip.x + worker_chip.w / 2.0,
        worker_chip.y + worker_chip.h / 2.0,
    );
    shoot_v6(&mut app, "agent-v6-hud-worker-light");
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolToggle(worker_entry)).is_some(),
        "Worker 浮窗应包含运行中的内置 Worker 子代理条目"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolToggle(bg_entry)).is_some(),
        "Worker 浮窗应包含运行中的内置后台任务条目"
    );

    // 4. 【Winc Agent】【窄栏停靠】Goal 保留在悬浮 HUD，会话工具仅在下拉菜单内显示
    app.agent.maximized = false;
    app.agent.width = 440.0;
    app.agent.pinned_hud_tab = None;
    app.relayout();
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::HeaderGoal).is_none(),
        "Goal 仅保留在悬浮 HUD，顶栏与侧栏不应再渲染独立 Goal 入口"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::PinnedHudTab(3)).is_some(),
        "440px 停靠窄栏右上角悬浮 HUD 仍应保留 Goal 胶囊"
    );
    let tools = [AgentHit::PickerSessionTree, AgentHit::PickerUsage];
    for hit in tools {
        assert!(app.hits.agent.hit_rect(hit).is_none());
    }
    let r = app
        .hits
        .agent
        .hit_rect(AgentHit::HeaderThreadSwitcher)
        .unwrap();
    click(&mut app, (r.x + 8.0, r.y + r.h / 2.0));
    paint(&mut app);
    for hit in tools {
        assert!(app.hits.agent.hit_rect(hit).is_some());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fix4_tree_visual_branches_and_navigation_replays_updates_without_blank() {
    let (mut app, dir) = build_v6_app("agent-v6-tree-branched", false, true);
    app.agent.transcript.session_id = Some("sess-tree-v6".into());

    // 1. 构造含真实双分支分叉点与连续工具折叠组的分支树快照
    let snap = SessionTreeSnapshot {
        session_id: "sess-tree-v6".into(),
        session_title: "探索两种渲染方案".into(),
        cwd: dir.to_string_lossy().into_owned(),
        active_leaf_id: Some("a-end".into()),
        total_entries: 7,
        branch_count: 2,
        nodes: vec![
            SessionTreeNode {
                id: "root".into(),
                short_id: "root".into(),
                parent_id: None,
                depth: 0,
                kind: SessionTreeNodeKind::Root,
                has_tool_calls: false,
                timestamp: String::new(),
                summary: "探索两种渲染方案".into(),
                detail_markdown: String::new(),
                user_text: None,
                is_active_leaf: false,
                on_active_path: true,
                child_count: 1,
            },
            SessionTreeNode {
                id: "u1".into(),
                short_id: "u1".into(),
                parent_id: Some("root".into()),
                depth: 1,
                kind: SessionTreeNodeKind::User,
                has_tool_calls: false,
                timestamp: "23:10".into(),
                summary: "请分别评估 Treemap 与 Waffle 网格方案".into(),
                detail_markdown: "请分别评估 Treemap 与 Waffle 网格方案".into(),
                user_text: Some("请分别评估 Treemap 与 Waffle 网格方案".into()),
                is_active_leaf: false,
                on_active_path: true,
                child_count: 2,
            },
            SessionTreeNode {
                id: "b1-asst".into(),
                short_id: "b1a".into(),
                parent_id: Some("u1".into()),
                depth: 2,
                kind: SessionTreeNodeKind::Assistant,
                has_tool_calls: false,
                timestamp: "23:11".into(),
                summary: "方案 B：仅保留 400 格单元网格并隐藏图例".into(),
                detail_markdown: "方案 B 详细说明".into(),
                user_text: None,
                is_active_leaf: false,
                on_active_path: false,
                child_count: 1,
            },
            SessionTreeNode {
                id: "b1-end".into(),
                short_id: "b1end".into(),
                parent_id: Some("b1-asst".into()),
                depth: 3,
                kind: SessionTreeNodeKind::TurnMetrics,
                has_tool_calls: false,
                timestamp: "23:12".into(),
                summary: "回合统计 · test-model".into(),
                detail_markdown: String::new(),
                user_text: None,
                is_active_leaf: false,
                on_active_path: false,
                child_count: 0,
            },
            SessionTreeNode {
                id: "t1".into(),
                short_id: "t1".into(),
                parent_id: Some("u1".into()),
                depth: 2,
                kind: SessionTreeNodeKind::ToolResult,
                has_tool_calls: false,
                timestamp: "23:13".into(),
                summary: "read_file magpie/context.js".into(),
                detail_markdown: String::new(),
                user_text: None,
                is_active_leaf: false,
                on_active_path: true,
                child_count: 1,
            },
            SessionTreeNode {
                id: "t2".into(),
                short_id: "t2".into(),
                parent_id: Some("t1".into()),
                depth: 3,
                kind: SessionTreeNodeKind::ToolResult,
                has_tool_calls: false,
                timestamp: "23:13".into(),
                summary: "read_file magpie/prompt.go".into(),
                detail_markdown: String::new(),
                user_text: None,
                is_active_leaf: false,
                on_active_path: true,
                child_count: 1,
            },
            SessionTreeNode {
                id: "a-final".into(),
                short_id: "afinal".into(),
                parent_id: Some("t2".into()),
                depth: 4,
                kind: SessionTreeNodeKind::Assistant,
                has_tool_calls: false,
                timestamp: "23:14".into(),
                summary: "方案 A：完整对齐 Magpie 双视图与等比校准".into(),
                detail_markdown: "方案 A 已验证".into(),
                user_text: None,
                is_active_leaf: false,
                on_active_path: true,
                child_count: 1,
            },
            SessionTreeNode {
                id: "a-end".into(),
                short_id: "aend".into(),
                parent_id: Some("a-final".into()),
                depth: 5,
                kind: SessionTreeNodeKind::TurnMetrics,
                has_tool_calls: false,
                timestamp: "23:14".into(),
                summary: "回合统计 · test-model".into(),
                detail_markdown: String::new(),
                user_text: None,
                is_active_leaf: true,
                on_active_path: true,
                child_count: 0,
            },
        ],
    };

    // 【Winc Agent】【会话树】同时连接两个模拟后端，验证只向当前会话发送一次请求
    let mut host = winc_agent::AgentHost::new(std::sync::Arc::new(|| {}));
    let builtin = host.inject_recording_backend("builtin");
    let codex = host.inject_recording_backend("codex");
    app.agent.host = Some(host);
    paint(&mut app);
    for target in [AgentHit::HeaderThreadSwitcher, AgentHit::PickerSessionTree] {
        let r = app.hits.agent.hit_rect(target).unwrap();
        click(&mut app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
        paint(&mut app);
    }
    assert!(app.agent.modal.is_none());
    assert!(matches!(
        builtin.try_recv(),
        Ok(winc_agent::acp::AcpCommand::InspectSessionTree { session_id })
            if session_id == snap.session_id
    ));
    assert!(builtin.try_recv().is_err() && codex.try_recv().is_err());
    app.handle_agent_acp_event("builtin", AcpEvent::SessionTreeSnapshot(snap));
    match app.agent.modal.as_ref() {
        Some(AgentModal::Tree(tree)) => {
            let rows = tree.display_rows();
            assert_eq!(tree.selected_node_id().as_deref(), Some("a-end"));
            assert!(
                rows.iter().any(|r| r.topo().branch_children == 2),
                "分支树拓扑应准确标出 2 路分叉点"
            );
            assert!(
                rows.iter().any(|r| r.topo().ancestor_continues.contains(&true)),
                "存在兄弟分支时子行应携带竖向延续连接线标记"
            );
        }
        _ => panic!("收到 SessionTreeLoaded 后应打开分支树视图"),
    }
    shoot_v6(&mut app, "agent-v6-tree-branched-light");

    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_v6(&mut app, "agent-v6-tree-branched-dark");

    // 2. 【会话树】【选择节点】点击起点和非当前分支的终点，确认工具折叠不改变导航目标
    for (row, expected) in [(0, "root"), (3, "b1-end")] {
        let r = app.hits.agent.hit_rect(AgentHit::TreeItem(row)).unwrap();
        click(&mut app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
        paint(&mut app);
        let Some(AgentModal::Tree(tree)) = &app.agent.modal else {
            panic!("单击节点应保留会话树和预览");
        };
        assert_eq!(tree.selected_node_id().as_deref(), Some(expected));
    }

    // 3. 派发 `SessionTreeNavigated` 并附带真实回放事件，校验切换节点后内容完整载入绝不空白
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionTreeNavigated(SessionTreeNavigated {
            session_id: "sess-tree-v6".into(),
            target_leaf_id: Some("b1-end".into()),
            updates: vec![
                SessionUpdate::UserMessageChunk {
                    sent_at_ms: None,
                    text: "请分别评估 Treemap 与 Waffle 网格方案".into(),
                    images: Vec::new(),
                },
                SessionUpdate::ToolCall {
                    call_id: "nav-t1".into(),
                    name: "read_file".into(),
                    title: "read_file src/context.rs".into(),
                    kind: "read".into(),
                    status: "completed".into(),
                    raw_input: Some(json!({ "path": "src/context.rs" })),
                    output: Some("pub struct ContextWindowSnapshot {}".into()),
                    diffs: Vec::new(),
                    images: Vec::new(),
                },
                SessionUpdate::AgentMessageChunk(
                    "方案 B：仅保留 400 格单元网格并隐藏图例".into(),
                ),
            ],
            used_tokens: 14_200,
            context_window: 200_000,
            current_mode: "accept-edits".into(),
            model_name: Some("Next".into()),
            config_options: vec![winc_agent::acp::ConfigOption {
                id: "model".into(),
                name: "Model".into(),
                category: "model".into(),
                current_value: "local/next".into(),
                options: vec![winc_agent::acp::ConfigChoice {
                    value: "local/next".into(),
                    name: "Next".into(),
                    description: String::new(),
                }],
            }],
        }),
    );

    assert!(
        app.agent.modal.is_none(),
        "分支切换完成后应关闭 /tree 弹窗回到对话流"
    );
    assert_eq!(
        app.agent.transcript.entries.len(),
        3,
        "切换分支节点后必须完整回放全部用户/工具/助手消息，不能变空白"
    );
    assert_eq!(app.agent.transcript.context_used, 14_200);
    assert_eq!(app.agent.transcript.context_window, 200_000);
    assert_eq!(app.agent.current_mode, "accept-edits");
    assert_eq!(app.current_agent_model_raw_id(), "local/next");
    assert_eq!(app.current_agent_composer_model_label(), "Next");
    assert_eq!(app.agent.fallback_model_name, "Next");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fix5_context_window_anchored_above_composer_and_magpie_calibrated_math() {
    let (mut app, dir) = build_v6_app("agent-v6-context-anchored", false, true);
    app.agent.transcript.session_id = Some("sess-ctx-v6".into());
    app.agent.transcript.title = Some("Magpie 口径校准验证".into());

    // 1. 注入带 `<available_skills>`、`runtime_contexts` 与 MCP/namespace 工具的真实快照
    app.agent.last_system_prompt = Some(SystemPromptSnapshot {
        session_id: "sess-ctx-v6".into(),
        model_label: "workbuddy/deepseek-v4.1-flash".into(),
        api_protocol: "openai-responses".into(),
        execution_mode: "default".into(),
        tool_mode: "direct".into(),
        cwd: dir.to_string_lossy().into_owned(),
        frozen: true,
        instruction_file: None,
        system_prompt: format!(
            "{}\n<available_skills>\n{}\n</available_skills>\n{}",
            "You are a disciplined software engineer. ".repeat(60),
            "- fast-context: semantic code search\n- code-review: two-axis review\n".repeat(25),
            "Follow all workspace rules strictly. ".repeat(30),
        ),
        system_prompt_tokens: 2_800,
        direct_tools_tokens: 4_200,
        runtime_contexts: vec!["<runtime-context>branch=feat/winc-agent, dirty=5 files</runtime-context>".repeat(8)],
        direct_tools: vec![
            ToolDefinitionSnapshot {
                name: "mcp__t3_code__search".into(),
                namespace: "mcp".into(),
                description: "search code".into(),
                parameters_json: "{}".into(),
                estimated_tokens: 2_600,
                direct: true,
                unlocked: true,
            },
            ToolDefinitionSnapshot {
                name: "mcp__t3_code__outline".into(),
                namespace: "mcp".into(),
                description: "outline".into(),
                parameters_json: "{}".into(),
                estimated_tokens: 1_100,
                direct: true,
                unlocked: true,
            },
            ToolDefinitionSnapshot {
                name: "read_file".into(),
                namespace: "fs".into(),
                description: "read local file".into(),
                parameters_json: "{}".into(),
                estimated_tokens: 500,
                direct: true,
                unlocked: true,
            },
        ],
        deferred_tools: Vec::new(),
        skills_summary: "2 skills".into(),
    });

    app.agent
        .transcript
        .push_user("请核对上下文窗口的锚定与细分统计".into(), Vec::new());
    app.agent.transcript.upsert_tool(
        "r-hdr".into(),
        Some("read_file".into()),
        Some("read_file crates/winc-app/src/view/header.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        Some(json!({ "path": "crates/winc-app/src/view/header.rs" })),
        Some("pub fn draw_header() { /* header rendering implementation */ }\n".repeat(45)),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "b-test".into(),
        Some("bash".into()),
        Some("cargo test".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(json!({ "command": "cargo test" })),
        Some("running 38 tests ... test result: ok.\n".repeat(30)),
        Vec::new(),
    );
    app.agent
        .transcript
        .append_assistant(&"已核对完 Magpie 七分类口径并完成所有项等比校准。".repeat(20));

    app.agent.transcript.context_used = 42_000;
    app.agent.transcript.context_window = 200_000;
    for used in [14_000, 26_500, 42_000] {
        app.agent.transcript.record_context_usage(used, 1_048_576);
    }
    app.agent.context_requests = 8;
    app.agent.last_turn_usage = Some(TurnUsage {
        input_tokens: 1_500,
        output_tokens: 600,
        thought_tokens: 0,
        cached_read_tokens: 40_500,
        total_tokens: 42_600,
    });

    // 先绘制一帧记录 `composer_card` 几何，再打开上下文窗口
    paint(&mut app);
    let composer_r = app
        .hits
        .agent
        .composer_card
        .expect("绘制后应记录输入台卡片位置");
    app.open_agent_context_window();
    shoot_v6(&mut app, "agent-v6-context-anchored-light");

    // 2. 校验紧贴输入台正上方（绝不垂直居中、绝不遮挡输入框）
    let card_r = app
        .hits
        .agent
        .modal_card
        .expect("上下文浮层应有有效绘制矩形");
    assert!(
        card_r.bottom() <= composer_r.y,
        "上下文浮层底边（{}）不得侵入输入台顶边（{}）",
        card_r.bottom(),
        composer_r.y
    );
    assert!(
        composer_r.y - card_r.bottom() <= 16.0,
        "上下文浮层应紧贴输入台正上方（间距={}px）",
        composer_r.y - card_r.bottom()
    );

    // 3. 校验 Magpie 七大分类全量存在且逐 Token 严丝合缝校准至 42_000
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        let snap = &ctx.snapshot;
        let item_sum: u64 = snap.items.iter().map(|i| i.tokens).sum();
        let cat_sum: u64 = ContextCategory::ALL
            .iter()
            .map(|&c| snap.category_tokens(c))
            .sum();
        assert_eq!(item_sum, 42_000, "所有明细项之和必须逐 Token 等于 used_tokens");
        assert_eq!(cat_sum, 42_000, "七大分类之和必须逐 Token 等于 used_tokens");
        for cat in ContextCategory::ALL {
            assert!(
                snap.category_tokens(cat) > 0,
                "分类 {:?} 应有非零 Token 分布",
                cat
            );
        }
        assert!(
            snap.items
                .iter()
                .any(|i| i.category == ContextCategory::Files && i.name.contains("header.rs")),
            "「文件」分类应逐路径列出已读取的文件"
        );
        assert!(snap.cache_known);
        assert_eq!(snap.health_status(), ("健康", 0));
    } else {
        panic!("上下文窗口应保持打开");
    }

    // 4. 切换 400 格单元网格并输出截图
    app.handle_agent_hit_click(AgentHit::ContextViewMode(true), 0.0, 0.0);
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert_eq!(ctx.view_mode, ContextViewMode::Grid);
    }
    shoot_v6(&mut app, "agent-v6-context-grid400-light");

    let _ = std::fs::remove_dir_all(&dir);
}
