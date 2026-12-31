//! 【Winc Agent】【最终答复前置工作折叠 (`worked 22s`) 回归测试】覆盖：
//! 1. 回合流式执行期间不折叠，思考、探索组、工具与中间说明实时可见；
//! 2. 回合完成最终答复后，最后一次正文前的全部条目默认收起至 `worked 22s` 折叠条，
//!    最终正文与末尾「改动文件列表」保持可见；
//! 3. 点击 `worked 22s` 可原地展开全部前置内容，再次点击恢复收起；
//! 4. 纯文本直答回合不出现空折叠条，且历史恢复会话（`LoadSession`）同样支持自动收起。

mod compaction;
mod compaction_progress;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use winc_agent::acp::{AcpEvent, ToolDiff, TurnUsage};

use super::*;
use crate::app::agent::AgentHit;

/// 构造离屏最大化 Agent 应用实例。
fn build_turn_work_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存截图，否则仅离屏绘制验证无异常。
fn shoot_work(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn finished_turn_collapses_pre_answer_work_into_worked_bar_and_toggles_cleanly() {
    let (mut app, dir) = build_turn_work_app("agent-v5-turn-work-light", false);
    app.agent.transcript.session_id = Some("work-fold-1".into());
    app.agent.transcript.title = Some("修复时间线折叠".into());

    // 1. 构造正在执行中的多步骤回合：思考 -> 连续探索 -> 中间叙述 -> 编辑工具 -> 最终正文
    app.agent.transcript.push_user(
        "请排查布局模块并修复窄屏下的标题裁切问题".into(),
        Vec::new(),
    );
    app.agent.busy = true;
    app.agent.transcript.begin_turn();
    app.agent.transcript.turn_started = Some(Instant::now() - Duration::from_secs(22));
    app.agent.transcript.turn_first_token = Some(Instant::now() - Duration::from_secs(20));

    app.agent
        .transcript
        .append_thought("先检索布局计算入口与标题截断函数，确认是否存在固定宽度写死。");
    let thought_id = app.agent.transcript.entries.last().unwrap().id;
    let r1 = app.agent.transcript.upsert_tool(
        "r1".into(),
        Some("read_file".into()),
        Some("read_file src/layout.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "path": "src/layout.rs" })),
        Some("pub fn compute_header() {}".into()),
        Vec::new(),
    );
    let _r2 = app.agent.transcript.upsert_tool(
        "r2".into(),
        Some("grep".into()),
        Some("grep truncate_end".into()),
        Some("search".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "pattern": "truncate_end" })),
        Some("src/view/header.rs:42".into()),
        Vec::new(),
    );
    app.agent
        .transcript
        .append_assistant("已定位到根因在顶栏宽度估算，下面直接应用最小修复并验证。");
    let edit_id = app.agent.transcript.upsert_tool(
        "ed1".into(),
        Some("edit_file".into()),
        Some("edit_file src/view/header.rs".into()),
        Some("edit".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "path": "src/view/header.rs" })),
        Some("Updated src/view/header.rs".into()),
        vec![ToolDiff {
            path: "src/view/header.rs".into(),
            old_text: "let max_w = 180.0;".into(),
            new_text: "let max_w = (rect.w - 96.0).max(80.0);".into(),
        }],
    );
    app.agent.transcript.append_assistant(
        "已完成窄屏标题裁切修复：\n\n1. 在 `src/view/header.rs` 中将标题最大宽度改为按实际容器剩余空间动态计算；\n2. 保留 80px 下限并完成离线渲染验证。",
    );
    let final_asst_id = app.agent.transcript.entries.last().unwrap().id;

    // 流式尚未结束时：不应折叠，前置探索组与编辑卡均直接可见
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(final_asst_id))
            .is_none(),
        "未完成答复前不应提前折叠前置工作过程"
    );
    assert!(app.hits.agent.hit_rect(AgentHit::ReadGroupToggle(r1)).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::ToolToggle(edit_id)).is_some());

    // 2. 完成最终答复：所有最终正文前的内容收起至 `worked 22s`，最终正文与改动汇总卡保留可见
    app.agent.busy = false;
    app.agent.transcript.finish_turn(
        "Gemini 4 Pro",
        "end_turn",
        Some(&TurnUsage {
            input_tokens: 1_200,
            output_tokens: 340,
            thought_tokens: 0,
            cached_read_tokens: 28_000,
            total_tokens: 29_540,
        }),
    );
    shoot_work(&mut app, "agent-v5-turn-work-collapsed-light");

    let toggle_r = app
        .hits
        .agent
        .hit_rect(AgentHit::TurnWorkToggle(final_asst_id))
        .expect("完成最终答复后应渲染 worked 22s 折叠条");
    assert!(
        app.hits.agent.hit_rect(AgentHit::ThoughtToggle(thought_id)).is_none(),
        "收起状态下前置思考条目应隐藏"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::ReadGroupToggle(r1)).is_none(),
        "收起状态下前置探索组应隐藏"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolToggle(edit_id)).is_none(),
        "收起状态下前置编辑工具应隐藏"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnChangesToggle(final_asst_id))
            .is_some(),
        "最终正文后的改动文件汇总卡应保持可见"
    );
    assert!(
        app.hits
            .agent
            .assistant_boxes
            .iter()
            .any(|b| b.entry_id == final_asst_id),
        "最终答复正文应保持可见且支持拖选"
    );

    // 3. 点击 `worked 22s` 展开，全部前置思考、探索组、中间叙述与编辑工具均应恢复可见
    app.handle_agent_hit_click(
        AgentHit::TurnWorkToggle(final_asst_id),
        toggle_r.x + toggle_r.w / 2.0,
        toggle_r.y + toggle_r.h / 2.0,
    );
    assert!(app.agent.fold_state.is_turn_work_expanded(final_asst_id));
    shoot_work(&mut app, "agent-v5-turn-work-expanded-light");

    assert!(app.hits.agent.hit_rect(AgentHit::ThoughtToggle(thought_id)).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::ReadGroupToggle(r1)).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::ToolToggle(edit_id)).is_some());

    // 4. 再次点击 `worked 22s` 恢复收起并输出暗色主题折叠快照
    app.handle_agent_hit_click(AgentHit::TurnWorkToggle(final_asst_id), 0.0, 0.0);
    assert!(!app.agent.fold_state.is_turn_work_expanded(final_asst_id));
    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_work(&mut app, "agent-v5-turn-work-collapsed-dark");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn direct_text_reply_has_no_worked_bar_and_loaded_session_folds_prior_work() {
    let (mut app, dir) = build_turn_work_app("agent-v5-turn-work-direct", false);

    // 1. 纯文本直答（无思考、无工具、无中间段落）不应展示空 `worked` 折叠条
    app.agent.transcript.push_user("你好".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant("你好，有什么可以协助？");
    app.agent
        .transcript
        .finish_turn("Gemini 4 Pro", "end_turn", None);
    let direct_id = app.agent.transcript.entries.last().unwrap().id;
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(direct_id))
            .is_none(),
        "纯文本直答不应渲染多余的 worked 折叠条"
    );

    // 2. 历史恢复会话（`SessionReady { is_load: true }`）中的工具回合自动收起
    app.agent.transcript.clear();
    app.agent.connecting = true;
    app.agent
        .transcript
        .push_user("恢复的历史问题".into(), Vec::new());
    let _tool_id = app.agent.transcript.upsert_tool(
        "hist-t1".into(),
        Some("read_file".into()),
        Some("read_file Cargo.toml".into()),
        Some("read".into()),
        Some("completed".into()),
        None,
        Some("[package]\nname = \"demo\"".into()),
        Vec::new(),
    );
    app.agent
        .transcript
        .append_assistant("已根据 Cargo.toml 完成说明。");
    let loaded_final_id = app.agent.transcript.entries.last().unwrap().id;

    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionReady {
            session_id: "loaded-hist-1".into(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: Some("default".into()),
            current_model_name: Some("Gemini 4 Pro".into()),
            tier: None,
            is_load: true,
        },
    );
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(loaded_final_id))
            .is_some(),
        "历史会话恢复完成后应自动将最终正文前的工作收起到 worked 条中"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_mode_goal_async_turn_settles_and_folds_exec_and_nested_tools_into_worked() {
    use winc_agent::acp::{SessionUpdate, ThreadGoal, ThreadGoalStatus};

    let (mut app, dir) = build_turn_work_app("agent-v5-codemode-worked", false);
    app.agent.transcript.session_id = Some("cm-goal-1".into());
    app.agent.transcript.title = Some("Code Mode Goal 折叠验证".into());

    // 1. 用户下发 `/goal` 指令并收到指令回执（prompt 1 结束，busy 变为 false）
    app.agent
        .transcript
        .push_user("/goal tooltest/agent-tool-full-sweep.md".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant("已启动长程目标。");
    app.agent
        .transcript
        .finish_turn("Gemini 4 Pro", "end_turn", None);
    app.agent.busy = false;
    app.agent.current_goal = Some(ThreadGoal {
        goal_id: "g-cm-1".into(),
        continuation: Default::default(),
        objective: "tooltest/agent-tool-full-sweep.md".into(),
        status: ThreadGoalStatus::Active,
        token_budget: None,
        tokens_used: 0,
        time_used_seconds: 12,
        created_at: 1_700_000_000,
        updated_at: 1_700_000_012,
        wake_at: None,
        wake_reason: None,
    });

    // 2. 内核发起无 PromptFinished 的自动续跑：思考 -> Code Mode exec -> 嵌套 bash / read
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::AgentThoughtChunk(
                "Reproduced. Now cleanup + verify + write report.".into(),
            ),
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::ToolCall {
                call_id: "exec-1".into(),
                name: "exec".into(),
                title: "exec: const s=load(\"audit2\"); const A=s.A;".into(),
                kind: "code_mode".into(),
                status: "in_progress".into(),
                raw_input: Some(serde_json::json!({
                    "code": "const s = load(\"audit2\");\nconst A = s.A;\nconst out = await tools.bash({ command: \"echo ABS=ok\" });\nconsole.log(out);"
                })),
                output: None,
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    let exec_entry_id = app.agent.transcript.entries.last().unwrap().id;
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::ToolCall {
                call_id: "exec-1__cm_1".into(),
                name: "bash".into(),
                title: "echo ABS=ok".into(),
                kind: "execute".into(),
                status: "completed".into(),
                raw_input: Some(serde_json::json!({ "command": "echo ABS=ok" })),
                output: Some("ABS=ok".into()),
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    let nested_bash_id = app.agent.transcript.entries.last().unwrap().id;
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::ToolCall {
                call_id: "exec-1__cm_2".into(),
                name: "read".into(),
                title: "manage_task list".into(),
                kind: "read".into(),
                status: "completed".into(),
                raw_input: Some(serde_json::json!({ "path": "manage_task list" })),
                output: Some("1\tno tasks".into()),
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    let nested_read_id = app.agent.transcript.entries.last().unwrap().id;

    // 模拟 exec 耗时 4s 返回终态后进入 3s 的模型首字等待期：绝不能提前结算拆分回合
    app.agent.async_turn_last_event = Some(Instant::now() - Duration::from_secs(4));
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::ToolCallUpdate {
                call_id: "exec-1".into(),
                name: None,
                title: None,
                kind: None,
                status: Some("completed".into()),
                raw_input: None,
                output: Some("ABS=ok".into()),
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    app.agent.async_turn_last_event = Some(Instant::now() - Duration::from_secs(3));
    let _ = app.tick_agent_async_turns(Instant::now());
    assert!(
        app.agent.async_turn_last_event.is_some(),
        "Code Mode 工具刚结束后等待模型首字输出期间不应过早收尾"
    );

    // 3. 模型输出最终总结并标记目标已完成，收到 Usage 静默 600ms 后自动收尾并折叠至 worked 条
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::AgentMessageChunk(
                "已完成全部工具扫描、清理与验证，报告已落盘。".into(),
            ),
        },
    );
    let final_asst_id = app.agent.transcript.entries.last().unwrap().id;
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::Usage {
                used: 32_000,
                size: 1_000_000,
            },
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "cm-goal-1".into(),
            update: SessionUpdate::GoalUpdated(Some(ThreadGoal {
                goal_id: "g-cm-1".into(),
                continuation: Default::default(),
                objective: "tooltest/agent-tool-full-sweep.md".into(),
                status: ThreadGoalStatus::Complete,
                token_budget: None,
                tokens_used: 32_000,
                time_used_seconds: 28,
                created_at: 1_700_000_000,
                updated_at: 1_700_000_028,
                wake_at: None,
                wake_reason: None,
            })),
        },
    );

    app.agent.transcript.turn_started = Some(Instant::now() - Duration::from_secs(28));
    app.agent.async_turn_last_event = Some(Instant::now() - Duration::from_millis(600));
    let _ = app.tick_agent_async_turns(Instant::now());
    assert!(
        app.agent.async_turn_last_event.is_none(),
        "收到 Usage 并静默超过 500ms 后应自动完成异步续答回合收尾"
    );

    shoot_work(&mut app, "agent-v5-codemode-worked-collapsed-light");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(final_asst_id))
            .is_some(),
        "Code Mode + /goal 异步续答完成后必须折叠进 worked 条"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolToggle(exec_entry_id)).is_none()
            && app.hits.agent.hit_rect(AgentHit::ToolToggle(nested_bash_id)).is_none()
            && app.hits.agent.hit_rect(AgentHit::ToolToggle(nested_read_id)).is_none(),
        "收起态下 Code Mode exec 与所有嵌套子工具必须隐藏在 worked 内"
    );

    // 4. 点击 worked 条原地展开，Code Mode 卡片与嵌套子工具恢复可见
    app.handle_agent_hit_click(AgentHit::TurnWorkToggle(final_asst_id), 0.0, 0.0);
    shoot_work(&mut app, "agent-v5-codemode-worked-expanded-light");
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolToggle(exec_entry_id)).is_some()
            && app.hits.agent.hit_rect(AgentHit::ToolToggle(nested_bash_id)).is_some()
            && app.hits.agent.hit_rect(AgentHit::ToolToggle(nested_read_id)).is_some(),
        "展开 worked 条后 Code Mode 卡片与嵌套工具应完整恢复可见"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn code_mode_tool_ending_and_trailing_tool_turns_fold_into_worked() {
    let (mut app, dir) = build_turn_work_app("agent-v5-codemode-tool-ending", false);

    // 1. 纯 Code Mode 工具结尾回合（无最终非空正文，仅正常 ▣ 结束行）：应自动收起至 worked 条
    app.agent
        .transcript
        .push_user("仅执行清理脚本".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.turn_started = Some(Instant::now() - Duration::from_secs(9));
    let exec_only_id = app.agent.transcript.upsert_tool(
        "cm-only".into(),
        Some("exec".into()),
        Some("exec: await tools.bash(...)".into()),
        Some("code_mode".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "code": "await tools.bash({ command: \"rm -rf tmp\" });" })),
        Some("done".into()),
        Vec::new(),
    );
    app.agent
        .transcript
        .finish_turn("Gemini 4 Pro", "end_turn", None);
    let done_only_id = app.agent.transcript.entries.last().unwrap().id;
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(done_only_id))
            .is_some(),
        "正常完成的纯 Code Mode 工具结尾回合应折叠至 worked 条"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolToggle(exec_only_id)).is_none(),
        "收起态下纯工具结尾回合的 Code Mode 卡片应隐藏"
    );

    // 2. 先输出说明正文、再运行 Code Mode 收尾工具的已完成回合：正文保持可见，尾部工具折叠进 worked 条
    app.agent.transcript.clear();
    app.agent
        .transcript
        .push_user("汇报并收尾".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent
        .transcript
        .append_assistant("已完成核心检查，正在执行最终清理脚本。");
    let prose_id = app.agent.transcript.entries.last().unwrap().id;
    let trailing_exec_id = app.agent.transcript.upsert_tool(
        "cm-tail".into(),
        Some("exec".into()),
        Some("exec: await tools.update_goal(...)".into()),
        Some("code_mode".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "code": "await tools.update_goal({ status: \"complete\" });" })),
        Some("ok".into()),
        Vec::new(),
    );
    app.agent
        .transcript
        .finish_turn("Gemini 4 Pro", "end_turn", None);
    let tail_done_id = app.agent.transcript.entries.last().unwrap().id;
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .assistant_boxes
            .iter()
            .any(|b| b.entry_id == prose_id),
        "正文内容应保持可见不被隐藏"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(tail_done_id))
            .is_some(),
        "正文之后的已完成 Code Mode 收尾工具应折叠进 worked 条"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ToolToggle(trailing_exec_id))
            .is_none(),
        "收起态下正文后的 Code Mode 收尾工具应隐藏"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn goal_turn_started_renders_chapter_badges_splits_worked_folds_and_opens_goal_modal() {
    use winc_agent::acp::{SessionUpdate, ThreadGoal, ThreadGoalStatus};

    let (mut app, dir) = build_turn_work_app("agent-v5-goal-turn-markers", false);
    app.agent.transcript.session_id = Some("goal-rounds-1".into());
    app.agent.transcript.title = Some("Goal 每轮起点标记验证".into());
    app.agent.current_goal = Some(ThreadGoal {
        goal_id: "g-rounds-1".into(),
        continuation: Default::default(),
        objective: "修复全量测试并验证构建".into(),
        status: ThreadGoalStatus::Active,
        token_budget: Some(200_000),
        tokens_used: 42_000,
        time_used_seconds: 84,
        created_at: 1_700_000_000,
        updated_at: 1_700_000_084,
        wake_at: None,
        wake_reason: None,
    });

    // 1. 推送第 1 轮 GoalTurnStarted + 思考 + 总结
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "goal-rounds-1".into(),
            update: SessionUpdate::GoalTurnStarted {
                round: 1,
                objective: "修复全量测试并验证构建".into(),
                tokens_used: 0,
                token_budget: Some(200_000),
                time_used_seconds: 0,
            },
        },
    );
    let r1_id = app.agent.transcript.entries.last().unwrap().id;
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "goal-rounds-1".into(),
            update: SessionUpdate::AgentThoughtChunk("检查第一轮失败用例".into()),
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "goal-rounds-1".into(),
            update: SessionUpdate::AgentMessageChunk("第 1 轮已完成初步修复。".into()),
        },
    );

    // 2. 紧接推送第 2 轮 GoalTurnStarted，验证第 1 轮自动结算并各自独立呈现章节胶囊
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "goal-rounds-1".into(),
            update: SessionUpdate::GoalTurnStarted {
                round: 2,
                objective: "修复全量测试并验证构建".into(),
                tokens_used: 42_000,
                token_budget: Some(200_000),
                time_used_seconds: 84,
            },
        },
    );
    let r2_id = app.agent.transcript.entries.last().unwrap().id;
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "goal-rounds-1".into(),
            update: SessionUpdate::AgentThoughtChunk("运行回归验证".into()),
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "goal-rounds-1".into(),
            update: SessionUpdate::AgentMessageChunk("第 2 轮正在验证中。".into()),
        },
    );

    paint(&mut app);
    let r1_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::GoalTurnBadge(r1_id))
        .expect("第 1 轮 Goal 章节胶囊应渲染并注册热区");
    let r2_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::GoalTurnBadge(r2_id))
        .expect("第 2 轮 Goal 章节胶囊应渲染并注册热区");
    assert!(
        r2_rect.y > r1_rect.bottom(),
        "第 2 轮 Goal 标记应位于第 1 轮下方: r1={r1_rect:?}, r2={r2_rect:?}"
    );
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(r, h)| matches!(h, AgentHit::TurnWorkToggle(_))
                && r.y >= r1_rect.bottom()
                && r.bottom() <= r2_rect.y + 4.0),
        "第 1 轮 worked 折叠条应夹在第 1 轮与第 2 轮 Goal 章节标记之间，且不得吞并章节标记"
    );

    // 3. 悬停与单击 Goal 章节胶囊可正常命中并打开 `/goal` 管理弹窗
    let cx = r2_rect.x + r2_rect.w / 2.0;
    let cy = r2_rect.y + r2_rect.h / 2.0;
    app.on_mouse_move(cx, cy);
    assert_eq!(app.pointer.hover, Hover::Agent(AgentHit::GoalTurnBadge(r2_id)));
    app.handle_agent_hit_click(AgentHit::GoalTurnBadge(r2_id), cx, cy);
    assert!(
        matches!(app.agent.modal, Some(crate::app::agent::AgentModal::Goal(_))),
        "点击 Goal 每轮章节胶囊应直接打开 /goal 管理弹窗"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
