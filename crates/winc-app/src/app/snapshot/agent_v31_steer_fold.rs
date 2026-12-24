//! 【Winc Agent】【并发插话折叠】验证并发插话前分段即使以中间助手正文结尾也会收起，
//! 且同一回合包含多条在途提示词时必须等全部 `PromptFinished` 后再闭合回合。

use winc_agent::acp::AcpEvent;

use super::*;
use crate::app::agent::AgentHit;

/// 构造离屏最大化 Agent 应用实例。
fn build_steer_fold_app(name: &str) -> App {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("steer-fold-session".into());
    app.relayout();
    app
}

#[test]
fn steer_pre_segment_with_interim_prose_folds_and_waits_all_prompt_finished() {
    let mut app = build_steer_fold_app("agent-v31-steer-fold");
    app.agent.transcript.push_user("先分析实现".into(), Vec::new());
    app.agent.busy = true;
    app.agent.in_flight_prompts.push_back(101);
    app.agent.in_flight_prompts.push_back(102);
    app.agent.transcript.begin_turn();
    app.agent
        .transcript
        .append_thought("检查现有逻辑");
    app.agent.transcript.upsert_tool(
        "steer-t1".into(),
        Some("read_file".into()),
        Some("读取 lib.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        None,
        Some("fn lib() {}".into()),
        Vec::new(),
    );
    app.agent.transcript.append_assistant("先看到一半，继续确认测试。");
    let interim_id = app.agent.transcript.entries.last().unwrap().id;
    app.agent
        .transcript
        .push_steer_user("顺便检查测试".into(), Vec::new());
    let steer_id = app.agent.transcript.entries.last().unwrap().id;
    app.agent.transcript.append_thought("运行测试验证");
    app.agent.transcript.upsert_tool(
        "steer-t2".into(),
        Some("run_command".into()),
        Some("cargo test".into()),
        Some("execute".into()),
        Some("completed".into()),
        None,
        Some("ok".into()),
        Vec::new(),
    );
    app.agent.transcript.append_assistant("最终结论：全部检查通过。");
    let final_id = app.agent.transcript.entries.last().unwrap().id;

    // 1. 并发插话前整段（含末尾中间助手正文）应作为工作过程收起
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(interim_id))
            .is_some(),
        "插话前的中间正文与工具过程应折叠到 interim 锚点"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(final_id))
            .is_none(),
        "插话后回合仍在进行中，不能提前折叠最终答复前过程"
    );
    assert!(
        app.agent
            .transcript
            .entries
            .iter()
            .any(|entry| entry.id == steer_id && entry.text == "顺便检查测试"),
        "插话用户消息必须保留在时间线中"
    );

    // 2. 首条并发请求结束时尚有第二条在途，不能提前闭合回合
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 101,
            stop_reason: "end_turn".into(),
            usage: None,
        },
    );
    assert!(app.agent.busy, "仍有在途插话请求时应保持 busy");
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(final_id))
            .is_none(),
        "首条 PromptFinished 不得提前结束整轮并折叠后段过程"
    );

    // 3. 全部在途请求结束后才闭合回合并折叠最终答复前的后段过程
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 102,
            stop_reason: "end_turn".into(),
            usage: None,
        },
    );
    assert!(!app.agent.busy, "全部在途请求结束后应退出 busy");
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(final_id))
            .is_some(),
        "全部请求结束后应折叠最终答复前的工作过程"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(interim_id))
            .is_some(),
        "插话前折叠条在整轮结束后应继续保留"
    );

    // 4. 点击插话前折叠条可原地展开，保持后段折叠态不变
    app.agent.fold_state.toggle_turn_work(interim_id);
    assert!(app.agent.fold_state.is_turn_work_expanded(interim_id));
    assert!(!app.agent.fold_state.is_turn_work_expanded(final_id));
}
