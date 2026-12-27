//! 【上下文压缩】【桌面回归】验证明暗主题下的分割线与折叠交互。

use super::*;

/// 【上下文压缩】【桌面回归】验证分割线两侧的过程可独立展开，文件改动仍归入同一轮，无参数和返回值。
#[test]
fn context_compaction_keeps_both_sides_visible_and_changes_together() {
    use winc_agent::acp::SessionUpdate;
    use winc_agent::transcript::EntryKind;

    for (name, dark) in [
        ("agent-compact-light", false),
        ("agent-compact-narrow", true),
    ] {
        let (mut app, dir) = build_turn_work_app(name, dark);
        if dark {
            app.frame.renderer = Some(offscreen(&app, (600.0, 820.0), SCALE));
            app.relayout();
        }
        app.agent.active_backend = "builtin".into();
        app.agent.transcript.session_id = Some(name.into());
        app.agent
            .transcript
            .push_user("更新配置并验证构建".into(), Vec::new());
        app.agent.transcript.begin_turn();
        app.agent.busy = true;
        let update = |app: &mut App, update| {
            app.handle_agent_acp_event(
                "builtin",
                AcpEvent::Update {
                    session_id: name.into(),
                    update,
                },
            );
        };

        // 1. 【上下文压缩】【实时更新】连续压缩不额外分轮，正在运行的步骤保持展开
        let edit = app.agent.transcript.upsert_tool(
            "config-edit".into(),
            Some("edit_file".into()),
            Some("config.toml".into()),
            Some("edit".into()),
            Some("completed".into()),
            None,
            Some("ok".into()),
            vec![ToolDiff {
                path: "config.toml".into(),
                old_text: "version = 1".into(),
                new_text: "version = 2".into(),
            }],
        );
        update(
            &mut app,
            SessionUpdate::AgentMessageChunk("配置已更新，接下来验证构建。".into()),
        );
        let first = app.agent.transcript.entries.last().unwrap().id;
        update(&mut app, SessionUpdate::ContextCompacted);
        update(&mut app, SessionUpdate::ContextCompacted);
        update(
            &mut app,
            SessionUpdate::AgentThoughtChunk("核对构建结果".into()),
        );
        paint(&mut app);
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::ToolToggle(edit))
                .is_some()
        );
        assert_eq!(
            app.agent
                .transcript
                .entries
                .iter()
                .filter(|e| matches!(e.kind, EntryKind::ContextCompacted))
                .count(),
            1
        );

        // 2. 【上下文压缩】【完成回合】两个折叠区间分居压缩线两侧，旧文件改动保留在最终回复下方
        update(
            &mut app,
            SessionUpdate::AgentMessageChunk("构建通过，配置已生效。".into()),
        );
        let last = app.agent.transcript.entries.last().unwrap().id;
        app.agent.busy = false;
        app.agent.transcript.finish_turn("", "end_turn", None);
        shoot_work(&mut app, name);
        for id in [first, last] {
            assert!(
                app.hits
                    .agent
                    .hit_rect(AgentHit::TurnWorkToggle(id))
                    .is_some()
            );
        }
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::TurnChangesToggle(last))
                .is_some()
        );
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::ToolToggle(edit))
                .is_none()
        );
        app.handle_agent_hit_click(AgentHit::TurnWorkToggle(first), 0.0, 0.0);
        paint(&mut app);
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::ToolToggle(edit))
                .is_some()
        );
        assert!(!app.agent.fold_state.is_turn_work_expanded(last));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 【上下文压缩】【后台标签】验证压缩事件只出现在对应会话，切回后仍保留，无参数和返回值。
#[test]
fn context_compaction_stays_in_its_parked_tab() {
    use winc_agent::acp::SessionUpdate;
    use winc_agent::transcript::EntryKind;

    let (mut app, dir) = build_turn_work_app("agent-compact-parked", false);
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("build".into());
    app.agent
        .transcript
        .push_user("构建项目".into(), Vec::new());
    let parked = app.agent.active_tab_key.clone();
    assert!(app.park_foreground_thread());
    app.agent.active_tab_key = app.alloc_agent_tab_key();
    app.agent.transcript.session_id = Some("test".into());
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "build".into(),
            update: SessionUpdate::ContextCompacted,
        },
    );
    assert!(app.agent.transcript.entries.is_empty());
    app.activate_agent_tab_by_key(&parked);
    assert_eq!(app.agent.transcript.session_id.as_deref(), Some("build"));
    assert!(matches!(
        app.agent.transcript.entries.last().unwrap().kind,
        EntryKind::ContextCompacted
    ));
    let _ = std::fs::remove_dir_all(dir);
}
