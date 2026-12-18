//! 【Winc Agent】【输入框布局】验证主工作区和窄停靠面板的工具位置与点击区域。

use super::*;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use winc_agent::acp::{ConfigChoice, ConfigOption};

/// 【Winc Agent】【显示宽度】验证宽度选择器与直接命令，并检查短对话的逐轮刻度和权限名称空间。
#[test]
fn display_width_changes_column_and_keeps_one_tick_per_question() {
    let mut app = blank_app(false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.frame.renderer = Some(offscreen(&app, (1920.0, 820.0), SCALE));
    app.relayout();
    app.agent.transcript.push_user("第一问".into(), Vec::new());
    app.execute_agent_input_text("/width".into());
    paint(&mut app);
    let r = app.hits.agent.hit_rect(AgentHit::PickerItem(0)).unwrap();
    click(&mut app, (r.x + 12.0, r.y + 10.0));
    paint(&mut app);
    assert_eq!(app.hits.agent.composer_card.unwrap().w, 640.0);
    assert_eq!(app.hits.agent.overview_targets.len(), 1);
    assert!(app.hits.agent.hit_rect(AgentHit::ComposerPickMode).unwrap().w > 56.0);
    app.agent.transcript.push_user("第二问".into(), Vec::new());
    app.execute_agent_input_text("/width 稍宽".into());
    paint(&mut app);
    assert_eq!(app.hits.agent.composer_card.unwrap().w, 860.0);
    assert_eq!(app.hits.agent.overview_targets.len(), 2);
    app.execute_agent_input_text("/width full".into());
    paint(&mut app);
    let card = app.hits.agent.composer_card.unwrap();
    assert!(card.w > 860.0 && card.w <= app.hits.agent.main_area.w);
}

/// 【Winc Agent】【输入框布局】无参数，检查两种主题下的卡片高度、工作区位置与插话操作，无返回值。
#[test]
fn composer_keeps_workspace_below_card_and_actions_separate() {
    let dir = sample_folder("composer-workspace");
    for dark in [false, true] {
        let mut app = if dark {
            app_with(&dir.join("short.rs"), dark)
        } else {
            blank_app(dark)
        };
        app.agent.open = true;
        app.agent.fallback_model_name = "workbuddy/hy4flash-free (opus)".into();
        app.agent.activated = true;
        app.agent.maximized = !dark;
        app.agent.width = 340.0;
        app.agent.motion = None;
        app.agent.grow = None;
        app.agent.workspace_override = std::env::home_dir();
        app.agent.config_options = vec![ConfigOption {
            id: "thought_level".into(),
            name: "Thinking".into(),
            category: "thought_level".into(),
            current_value: "high".into(),
            options: vec![ConfigChoice {
                name: "High".into(),
                value: "high".into(),
                description: String::new(),
            }],
        }];
        if dark {
            app.agent.current_mode = "yolo".into();
            app.agent.busy = true;
            app.agent.transcript.context_window = 100_000;
            app.agent.transcript.context_used = 92_000;
            app.agent.composer.set_text("先检查测试结果");
        }
        app.relayout();
        shoot_if_asked(
            &mut app,
            if dark {
                "composer-narrow"
            } else {
                "composer-wide"
            },
        );
        let hits = &app.hits.agent;
        let card = hits.composer_card.unwrap();
        let workspace = hits.hit_rect(AgentHit::ComposerPickWorkspace).unwrap();
        let input = hits.hit_rect(AgentHit::ComposerInput).unwrap();
        if dark {
            assert!(card.w <= 340.0, "expected a docked panel, got {card:?}");
            let auto_chip = hits.hit_rect(AgentHit::ComposerToggleAutoAttach).unwrap();
            assert!(auto_chip.y > card.y && auto_chip.bottom() <= input.y);
            let meter = hits.hit_rect(AgentHit::ComposerContextMeter).unwrap();
            assert!(meter.y >= card.bottom() && meter.right() <= card.right());
        } else {
            assert!(card.w >= 700.0);
            assert!(hits.hit_rect(AgentHit::ComposerPickModel).unwrap().w > 150.0);
            assert!(hits.hit_rect(AgentHit::ComposerPickEffort).unwrap().w > 40.0);
            assert!(input.y > card.y && input.y - card.y <= 14.0);
        }
        assert!(workspace.y >= card.bottom());
        assert!(input.h >= 40.0);
        if app.agent.workspace_override.is_some() {
            assert_eq!(app.agent_active_workspace_name().as_deref(), Some("~"));
        }
        let mut actions = vec![
            AgentHit::ComposerAttachContext,
            AgentHit::ComposerPickMode,
            AgentHit::ComposerPickModel,
            AgentHit::ComposerPickEffort,
        ];
        if dark {
            actions.push(AgentHit::ComposerStop);
        }
        actions.push(AgentHit::ComposerSubmit);
        let mut left = card.x;
        for action in actions {
            let r = hits
                .hit_rect(action)
                .unwrap_or_else(|| panic!("missing {action:?}"));
            assert!(
                r.x >= left && r.right() <= card.right(),
                "{action:?}: {r:?}"
            );
            assert!(r.y >= input.bottom() && r.bottom() <= card.bottom());
            assert_eq!(hits.hit_at(r.x + r.w / 2.0, r.y + r.h / 2.0), Some(action));
            left = r.right();
        }
        // 1. 【Winc Agent】【输入框布局】通过真实鼠标事件验证图标和框外工作区可打开对应选择器
        for (action, kind) in [
            (AgentHit::ComposerPickMode, AgentPickerKind::Mode),
            (AgentHit::ComposerPickModel, AgentPickerKind::Model),
            (AgentHit::ComposerPickEffort, AgentPickerKind::Effort),
            (AgentHit::ComposerPickWorkspace, AgentPickerKind::Workspace),
        ] {
            let r = app.hits.agent.hit_rect(action).unwrap();
            click(&mut app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
            assert!(
                matches!(&app.agent.modal, Some(AgentModal::Picker(pk)) if pk.kind == kind),
                "{action:?}"
            );
            app.close_agent_modal();
            paint(&mut app);
        }
        // 2. 【Winc Agent】【输入框布局】首两行共用最小高度，第三行再向上扩展
        if !dark {
            app.agent.composer.set_text("1\n2");
            paint(&mut app);
            assert_eq!(app.hits.agent.composer_card.unwrap().h, card.h);
            app.agent.composer.set_text("1\n2\n3");
            paint(&mut app);
            assert!(app.hits.agent.composer_card.unwrap().h > card.h);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}
