//! 【输入预测】【桌面回归】使用真实会话事件、编辑器和离屏渲染检查建议的生命周期。

use super::*;
use crate::app::AgentFocus;
use winc_agent::acp::SessionUpdate;
use winit::keyboard::ModifiersState;

const NEXT: &str = "请补充边界条件的测试";

/// 【输入预测】【准备对话】按 dark 选择主题，返回有一条在途请求的离线内置会话。
fn conversation(dark: bool) -> App {
    let mut app = blank_app(dark);
    open_agent_for_test(&mut app);
    app.agent.hide_welcome_editor = false;
    app.agent.fallback_model_name = "echo-chat".into();
    app.agent.connecting = false;
    app.agent.busy = true;
    app.agent.in_flight_prompts.push_back(7);
    app.agent.transcript.session_id = Some("here".into());
    app.agent.transcript.begin_turn();
    app.agent
        .transcript
        .push_user("帮我加上输入校验".into(), vec![]);
    app.agent
        .transcript
        .append_assistant("已完成输入校验，空字符串会被拒绝。");
    app
}

/// 【输入预测】【结束正文】给 app 的内置会话发送第七号请求的完成事件，无返回值。
fn finish(app: &mut App) {
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 7,
            stop_reason: "end_turn".into(),
            usage: None,
        },
    );
}

/// 【输入预测】【模拟结果】向 app 推送 backend 和 sid 对应的 id 号预测，无返回值。
fn predict(app: &mut App, backend: &str, sid: &str, id: u64) {
    app.handle_agent_acp_event(
        backend,
        AcpEvent::Update {
            session_id: sid.into(),
            update: SessionUpdate::InputPrediction {
                prompt_id: id,
                text: NEXT.into(),
            },
        },
    );
}

/// 【输入预测】【渲染与接受】无参数，验证空草稿显示、修饰键、输入法组字和插入点，不触发发送，无返回值。
#[test]
fn prediction_preview_is_separate_from_the_editable_draft() {
    for dark in [false, true] {
        let mut app = conversation(dark);
        finish(&mut app);
        let history = app.agent.transcript.entries.len();
        predict(&mut app, "builtin", "here", 7);
        assert_eq!(app.visible_agent_prediction(), Some(NEXT));
        app.agent.width = if dark { 320.0 } else { 486.0 };
        app.relayout();
        assert!((app.layout.agent.w - app.agent.width).abs() < 2.0);
        shoot_if_asked(
            &mut app,
            if dark {
                "predict-dark"
            } else {
                "predict-light"
            },
        );
        assert!(app.hits.agent.hit_rect(AgentHit::ComposerInput).is_some());
        assert!(app.agent.composer.text().is_empty());
        app.pointer.modifiers = ModifiersState::SHIFT;
        assert!(!app.accept_agent_prediction());
        app.pointer.modifiers = ModifiersState::empty();
        app.ime.field_preedit = "zh".into();
        assert!(app.visible_agent_prediction().is_none() && !app.accept_agent_prediction());
        app.ime.field_preedit.clear();
        assert!(app.accept_agent_prediction());
        assert_eq!(app.agent.composer.text(), NEXT);
        assert_eq!(app.agent.composer.caret(), NEXT.len());
        assert!(app.agent.transcript.input_prediction().is_none());
        assert!(!app.accept_agent_prediction());
        assert_eq!(app.agent.transcript.entries.len(), history);
        assert!(app.agent.in_flight_prompts.is_empty() && !app.agent.busy);
        app.agent.composer.insert("。");
        assert_eq!(app.agent.composer.text(), format!("{NEXT}。"));
    }
}

/// 【输入预测】【拒绝过期建议】无参数，检查来源、完成顺序、主动收起、编辑与斜杠补全，无返回值。
#[test]
fn prediction_cannot_reappear_after_escape_or_manual_input() {
    let mut app = conversation(false);
    predict(&mut app, "builtin", "here", 7);
    assert!(app.agent.transcript.input_prediction().is_none());
    finish(&mut app);
    for (backend, sid, id) in [
        ("codex", "here", 7),
        ("builtin", "", 7),
        ("builtin", "there", 7),
        ("builtin", "here", 6),
    ] {
        predict(&mut app, backend, sid, id);
        assert!(app.agent.transcript.input_prediction().is_none());
    }
    predict(&mut app, "builtin", "here", 7);
    assert!(app.dismiss_agent_prediction());
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Composer));
    predict(&mut app, "builtin", "here", 7);
    assert!(!app.accept_agent_prediction());
    let mut app = conversation(true);
    finish(&mut app);
    app.agent.composer.insert("/pred");
    app.on_agent_composer_changed();
    assert!(app.agent.completion_menu.is_some());
    assert!(!app.accept_agent_prediction());
    app.accept_agent_completion();
    assert_eq!(app.agent.composer.text().trim(), "/predict");
    app.agent.composer.set_text("");
    app.on_agent_composer_changed();
    predict(&mut app, "builtin", "here", 7);
    assert!(app.visible_agent_prediction().is_none());
}

/// 【输入预测】【附件保护】无参数，验证手动引用与正文优先，移除附件或清空草稿后不恢复迟到建议，无返回值。
#[test]
fn prediction_yields_to_attachments_and_existing_drafts() {
    let mut app = conversation(true);
    finish(&mut app);
    app.agent
        .attached_contexts
        .push(crate::app::agent::AttachedContext {
            label: "sample.rs".into(),
            line_range: None,
            body: "fn test() {}".into(),
            kind: crate::app::agent::ide_bridge::AttachedContextKind::File,
        });
    predict(&mut app, "builtin", "here", 7);
    assert!(!app.accept_agent_prediction());
    app.agent.attached_contexts.clear();
    assert!(app.visible_agent_prediction().is_none());
    app.agent.composer.set_text("我的输入");
    predict(&mut app, "builtin", "here", 7);
    assert!(!app.accept_agent_prediction());
    assert_eq!(app.agent.composer.text(), "我的输入");
    app.agent.composer.set_text("");
    assert!(app.visible_agent_prediction().is_none());
}

/// 【输入预测】【并行会话】无参数，验证后台完成的建议只在切回原标签后可见，不制造新消息活动，无返回值。
#[test]
fn prediction_follows_its_parked_tab_only() {
    let mut app = conversation(true);
    let tab = app.agent.active_tab_key.clone();
    app.switch_agent_backend_tab_offline("codex", None, None);
    app.agent.connecting = false;
    app.agent.transcript.session_id = Some("here".into());
    finish(&mut app);
    let activity = app.agent.parallel_sessions[&tab].last_activity;
    predict(&mut app, "builtin", "here", 7);
    assert!(app.visible_agent_prediction().is_none());
    assert_eq!(activity, app.agent.parallel_sessions[&tab].last_activity);
    app.execute_agent_input_text("/predict".into());
    assert!(app.agent.modal.is_none());
    app.activate_agent_tab_by_key(&tab);
    assert_eq!(app.visible_agent_prediction(), Some(NEXT));
    app.agent.transcript.begin_turn();
    assert!(!app.accept_agent_prediction());
}
