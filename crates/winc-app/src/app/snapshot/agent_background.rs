//! 【Winc Agent】【工具移交】验证运行中按钮、命令分流及内核状态同步。

use super::*;
use crate::app::agent::AgentHit;
use winc_agent::acp::{AcpEvent, SessionUpdate};

/// 将给定工具事件发给测试内置会话，按真实前端路径更新工具状态。
fn receive(app: &mut App, update: SessionUpdate) {
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "search-session".into(),
            update,
        },
    );
}

/// 检查移交入口只在当前可移交的会话内显示，避免影响草稿和输入队列。
#[test]
fn background_search_tracks_acknowledgment_and_terminal_event() {
    let dir = sample_folder("background-search");
    let mut app = app_with(&dir, true);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("search-session".into());
    app.agent.busy = true;
    app.relayout();
    assert!(!app.can_background_agent_tools());

    // 1. 仅内置主会话可请求移交，点击按钮不发出用户消息
    receive(
        &mut app,
        SessionUpdate::ToolCall {
            call_id: "lookup".into(),
            name: "web_search".into(),
            title: "搜索项目文档".into(),
            kind: "search".into(),
            status: "in_progress".into(),
            raw_input: None,
            output: None,
            diffs: vec![],
            images: vec![],
        },
    );
    app.agent.active_backend = "codex".into();
    assert!(!app.can_background_agent_tools());
    app.agent.active_backend = "builtin".into();
    app.agent.composer.set_text("保留草稿");
    shoot_if_asked(&mut app, "agent-background-search");
    let button = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerBackground)
        .unwrap();
    let card = app.hits.agent.composer_card.unwrap();
    let stop = app.hits.agent.hit_rect(AgentHit::ComposerStop).unwrap();
    assert!(button.y >= card.bottom() && button.right() <= card.right() && stop.bottom() <= card.bottom());
    let entries = app.agent.transcript.entries.len();
    app.handle_agent_hit_click(AgentHit::ComposerBackground, button.x, button.y);
    assert_eq!(app.agent.composer.text(), "保留草稿");
    assert!(app.can_background_agent_tools());
    assert!(app.agent.background.running_tasks().is_empty());

    // 2. 忙碌时命令和别名都应立即解析，不进入插话或排队流程
    for input in ["/bg-tools", "/bg"] {
        app.agent.composer.set_text(input);
        app.agent_steer_now();
        assert!(app.agent.composer.text().is_empty());
        assert!(app.agent.prompt_queue.is_empty());
        assert_eq!(app.agent.transcript.entries.len(), entries);
    }

    // 3. 内核确认后收起按钮，后台工具完成后移除跟踪记录
    for (status, running) in [("in_progress", 1), ("completed", 0)] {
        receive(
            &mut app,
            SessionUpdate::ToolCallUpdate {
                call_id: "lookup".into(),
                name: None,
                title: None,
                kind: None,
                status: Some(status.into()),
                raw_input: (running == 1).then(|| serde_json::json!({"background": true})),
                output: None,
                diffs: vec![],
                images: vec![],
            },
        );
        paint(&mut app);
        assert_eq!(app.agent.background.running_tasks().len(), running);
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::ComposerBackground)
                .is_none()
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}
