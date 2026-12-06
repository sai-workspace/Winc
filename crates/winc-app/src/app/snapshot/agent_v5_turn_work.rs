//! 【Winc Agent】【最终答复前置工作折叠 (`worked 22s`) 回归测试】覆盖：
//! 1. 回合流式执行期间不折叠，思考、探索组、工具与中间说明实时可见；
//! 2. 回合完成最终答复后，最后一次正文前的全部条目默认收起至 `worked 22s` 折叠条，
//!    最终正文与末尾「改动文件列表」保持可见；
//! 3. 点击 `worked 22s` 可原地展开全部前置内容，再次点击恢复收起；
//! 4. 纯文本直答回合不出现空折叠条，且历史恢复会话（`LoadSession`）同样支持自动收起。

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
    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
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
