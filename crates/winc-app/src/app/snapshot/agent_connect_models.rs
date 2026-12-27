//! 【Winc Agent】【供应商模型】验证模型导航、右键菜单和单模型配置的保存行为。

use super::*;

/// 【Winc Agent】【供应商导航】检验三分类预设网格搜索、返回、长清单芯片勾选与显式保存的完整流程。
#[test]
fn provider_search_and_model_checklist_are_keyboard_accessible() {
    let (mut app, dir) = build_route_test_app("provider-navigation", false);
    let path = dir.join("models.json");
    app.open_agent_connect_modal_with_path(path.clone());
    // 1. 连续方向键可定位至预设目录末项，且三分类多列网格在首屏完整呈现
    assert!(app.step_agent_modal_cursor(100));
    paint(&mut app);
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else {
        unreachable!()
    };
    assert_eq!(st.cursor.index, st.rows().len() - 1);
    st.search.set_text("ollama");
    app.handle_agent_connect_enter();
    assert!(app.handle_agent_connect_escape());
    let Some(AgentModal::Connect(st)) = &app.agent.modal else {
        unreachable!()
    };
    assert_eq!(st.search.text(), "ollama");
    assert_eq!(st.view, ProvidersView::List);
    app.handle_agent_connect_enter();
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else {
        unreachable!()
    };
    let ed = st.editor.as_mut().unwrap();
    assert_eq!(ed.provider_id.text(), "ollama");
    ed.models = (0..75)
        .map(|i| DiscoveredModel {
            id: format!("local-{i:02}"),
            selected: false,
            ..Default::default()
        })
        .collect();
    ed.focused = crate::app::agent::ConnectFormField::ModelFilter;
    // 2. 长模型芯片列表末项可通过键盘自动滚入视口并由鼠标/回车访问，回车只改变草稿
    assert!(app.step_agent_modal_cursor(74));
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::ToggleModel(74)))
            .is_some()
    );
    app.handle_agent_connect_enter();
    assert!(!path.exists());
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else {
        unreachable!()
    };
    let ed = st.editor.as_mut().unwrap();
    assert!(ed.models[74].selected);
    ed.model_filter.set_text("local-07");
    paint(&mut app);
    let model_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::Connect(ConnectHit::ToggleModel(0)))
        .expect("筛选后的模型胶囊应能命中");
    let model_target = app
        .agent_context_target(
            model_rect.x + model_rect.w / 2.0,
            model_rect.y + model_rect.h / 2.0,
        )
        .expect("模型胶囊右键应解析为模型菜单");
    assert_eq!(
        model_target,
        crate::app::agent::context_menu::AgentMenuTarget::ConnectModel("local-07".into())
    );
    let menu = app.build_agent_context_menu(&model_target);
    assert_eq!(menu.len(), 4, "右键菜单应含高级设置、单模型测试和两种复制");
    app.run_agent_context_command(
        model_target.clone(),
        crate::app::input::context_menu::MenuCommand::Agent(
            crate::app::agent::context_menu::AgentMenuCommand::CopyConnectModelId,
        ),
    );
    assert_eq!(app.clipboard.copied.as_deref(), Some("local-07"));
    app.run_agent_context_command(
        model_target.clone(),
        crate::app::input::context_menu::MenuCommand::Agent(
            crate::app::agent::context_menu::AgentMenuCommand::CopyFullConnectModelId,
        ),
    );
    assert_eq!(app.clipboard.copied.as_deref(), Some("ollama/local-07"));
    app.agent.toast = None;
    let parent = app.hits.agent.modal_card.unwrap();
    app.run_agent_context_command(
        model_target.clone(),
        crate::app::input::context_menu::MenuCommand::Agent(
            crate::app::agent::context_menu::AgentMenuCommand::ConnectModelSettings,
        ),
    );
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::SaveModelSettings))
            .is_some()
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::CancelModelSettings))
            .is_some()
    );
    assert_eq!(app.hits.agent.modal_card, Some(parent));
    for hit in [
        ConnectHit::SaveOnly,
        ConnectHit::ToggleModel(0),
        ConnectHit::SwitchRouteTab(RouteHubTab::Acp),
    ] {
        assert!(app.hits.agent.hit_rect(AgentHit::Connect(hit)).is_none());
    }
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::ToggleModelThinkingLevel(
                winc_agent::kernel::ai::ThinkingLevel::Max
            )))
            .is_none()
    );
    let toggle = app
        .hits
        .agent
        .hit_rect(AgentHit::Connect(ConnectHit::ToggleModelSettingsReasoning))
        .unwrap();
    click(&mut app, (toggle.x + 10.0, toggle.y + toggle.h / 2.0));
    paint(&mut app);
    let last_level = app
        .hits
        .agent
        .hit_rect(AgentHit::Connect(ConnectHit::ToggleModelThinkingLevel(
            winc_agent::kernel::ai::ThinkingLevel::Max,
        )))
        .expect("最高推理等级应有独立点击区域");
    let cancel = app
        .hits
        .agent
        .hit_rect(AgentHit::Connect(ConnectHit::CancelModelSettings))
        .expect("取消按钮应有独立点击区域");
    assert!(
        last_level.bottom() + 5.0 <= cancel.y,
        "推理等级与固定底栏至少保留 5 像素间隔，等级底边 {}，底栏顶边 {}",
        last_level.bottom(),
        cancel.y
    );
    maybe_save_shot(&mut app, "agent-connect-model-settings");
    assert!(
        !matches!(
            app.agent_context_target(
                model_rect.x + model_rect.w / 2.0,
                model_rect.y + model_rect.h / 2.0
            ),
            Some(crate::app::agent::context_menu::AgentMenuTarget::ConnectModel(_))
        ),
        "高级设置打开后，底层模型胶囊不应出现右键菜单"
    );
    app.handle_agent_connect_hit(ConnectHit::SwitchRouteTab(RouteHubTab::Acp), 0.0, 0.0);
    assert!(matches!(
        &app.agent.modal,
        Some(AgentModal::Connect(st))
            if st.editor.as_ref().is_some_and(|ed| ed.model_settings.is_some())
    ));
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        st.editor
            .as_mut()
            .unwrap()
            .model_settings
            .as_mut()
            .unwrap()
            .name
            .set_text("Discard me");
    } else {
        unreachable!()
    }
    assert!(app.handle_agent_connect_escape());
    if let Some(AgentModal::Connect(st)) = &app.agent.modal {
        let ed = st.editor.as_ref().unwrap();
        let model = ed.models.iter().find(|m| m.id == "local-07").unwrap();
        assert!(!model.selected, "取消高级设置不应勾选模型");
        assert!(model.name.is_empty(), "取消应丢弃高级设置草稿");
    } else {
        unreachable!()
    }
    app.connect_open_model_settings("local-07");
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        let settings = st.editor.as_mut().unwrap().model_settings.as_mut().unwrap();
        settings.name.set_text("Local Seven");
        settings.base_url.set_text("https://models.example.com/v2");
        settings.context_window.set_text("12800000");
        settings.context_limit.set_text("300k");
        settings.max_tokens.set_text("64000");
        settings.cost_input.set_text("NaN");
    } else {
        unreachable!()
    }
    app.handle_agent_connect_enter();
    if let Some(AgentModal::Connect(st)) = &app.agent.modal {
        let ed = st.editor.as_ref().unwrap();
        assert!(ed.model_settings.is_some(), "非法定价应保留设置草稿");
        assert_eq!(
            ed.models.iter().find(|m| m.id == "local-07").unwrap().name,
            "",
            "非法配置不应部分修改模型"
        );
    } else {
        unreachable!()
    }
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        let settings = st.editor.as_mut().unwrap().model_settings.as_mut().unwrap();
        settings.cost_input.set_text("0.25");
        settings.cost_output.set_text("1.5");
        settings.supports_images = true;
        settings.reasoning = true;
        settings.thinking_levels = vec![winc_agent::kernel::ai::ThinkingLevel::High];
        settings.api = Some(winc_agent::kernel::ai::WireApi::OpenAiResponses);
    }
    paint(&mut app);
    for expected in [
        Some(winc_agent::kernel::ai::CacheRetention::None),
        Some(winc_agent::kernel::ai::CacheRetention::Short),
        Some(winc_agent::kernel::ai::CacheRetention::Long),
    ] {
        let hit = AgentHit::Connect(ConnectHit::SetModelSettingsCacheRetention(expected));
        let rect = app
            .hits
            .agent
            .hit_rect(hit)
            .expect("模型级缓存策略应可切换");
        app.handle_agent_hit_click(hit, rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let Some(AgentModal::Connect(st)) = &app.agent.modal else {
            unreachable!()
        };
        assert_eq!(
            st.editor
                .as_ref()
                .unwrap()
                .model_settings
                .as_ref()
                .unwrap()
                .cache_retention,
            expected
        );
        paint(&mut app);
    }
    app.handle_agent_connect_enter();
    if let Some(AgentModal::Connect(st)) = &app.agent.modal {
        let ed = st.editor.as_ref().unwrap();
        let model = ed.models.iter().find(|m| m.id == "local-07").unwrap();
        assert!(model.selected, "应用模型高级设置应将模型加入待保存清单");
        assert_eq!(model.name, "Local Seven");
        assert_eq!(
            model.base_url.as_deref(),
            Some("https://models.example.com/v2")
        );
        assert_eq!(model.context_window, 12_800_000);
        assert_eq!(model.max_tokens, 64_000);
        assert!(model.supports_images && model.reasoning);
        assert_eq!(
            ed.model_cache_retention["local-07"],
            Some(winc_agent::kernel::ai::CacheRetention::Long)
        );
        assert_eq!(
            model.api,
            Some(winc_agent::kernel::ai::WireApi::OpenAiResponses)
        );
        assert_eq!(ed.model_context_limits["local-07"], Some(300_000));
    } else {
        unreachable!()
    }
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        st.request_id = 301;
    }
    app.handle_agent_connect_event(ConnectDiscoveryEvent::Fetched {
        request_id: 301,
        result: Ok(DiscoveredProviderResult {
            provider_id: "ollama".into(),
            base_url: "http://localhost:11434".into(),
            api: winc_agent::kernel::ai::WireApi::OpenAiCompletions,
            models: vec![DiscoveredModel {
                id: "local-07".into(),
                name: "Fresh catalog name".into(),
                context_window: 32_000,
                max_tokens: 4_000,
                selected: false,
                ..Default::default()
            }],
            catalog_enriched_count: 1,
        }),
    });
    if let Some(AgentModal::Connect(st)) = &app.agent.modal {
        let model = st
            .editor
            .as_ref()
            .unwrap()
            .models
            .iter()
            .find(|m| m.id == "local-07")
            .unwrap();
        assert_eq!(model.name, "Local Seven", "重新探测应保留显示名称覆盖");
        assert_eq!(model.context_window, 12_800_000, "重新探测应保留上下文容量");
        assert!(model.selected, "重新探测应保留模型勾选状态");
        assert_eq!(
            model.api,
            Some(winc_agent::kernel::ai::WireApi::OpenAiResponses),
            "重新探测应保留模型协议覆盖"
        );
    } else {
        unreachable!()
    }
    app.handle_agent_connect_event(ConnectDiscoveryEvent::ManualEnriched {
        request_id: 301,
        provider_id: "ollama".into(),
        base_url: "http://localhost:11434".into(),
        api: winc_agent::kernel::ai::WireApi::OpenAiCompletions,
        model: DiscoveredModel {
            id: "local-07".into(),
            name: "Manual metadata".into(),
            context_window: 16_000,
            max_tokens: 2_000,
            selected: false,
            ..Default::default()
        },
    });
    let Some(AgentModal::Connect(st)) = &app.agent.modal else {
        unreachable!()
    };
    let model = st
        .editor
        .as_ref()
        .unwrap()
        .models
        .iter()
        .find(|m| m.id == "local-07")
        .unwrap();
    assert_eq!(model.name, "Local Seven");
    assert_eq!(model.context_window, 12_800_000);
    assert!(model.selected, "手动补全也应保留模型勾选状态");
    assert!(app.handle_agent_connect_escape());
    assert!(!path.exists());
    // 3. 全局保存只写入供应商配置；保存后列表可反查模型，预设网格保留已添加绿点标示
    assert!(
        app.try_run_agent_focus_action(crate::app::AgentFocus::Modal, winc_keymap::Action::Save)
    );
    let snapshot = load_local_providers_snapshot(Some(&path));
    assert_eq!(snapshot.providers[0].models.len(), 2);
    let configured = snapshot.providers[0]
        .models
        .iter()
        .find(|model| model.id == "local-07")
        .unwrap();
    assert_eq!(configured.name, "Local Seven");
    assert_eq!(configured.context_window, 12_800_000);
    assert_eq!(configured.max_tokens, 64_000);
    assert!(configured.supports_images && configured.reasoning);
    assert_eq!(
        snapshot.providers[0].model_cache_retention["local-07"],
        winc_agent::kernel::ai::CacheRetention::Long
    );
    assert_eq!(
        configured.api,
        Some(winc_agent::kernel::ai::WireApi::OpenAiResponses)
    );
    assert_eq!(
        snapshot.providers[0].model_context_limits["local-07"],
        300_000
    );
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else {
        unreachable!()
    };
    assert_eq!(st.rows(), [ConnectHit::EditProvider(0)]);
    st.search.set_text("local-74");
    assert_eq!(st.rows(), [ConnectHit::EditProvider(0)]);
    assert_eq!(st.matched_models_for_provider(0), ["local-74"]);
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::OpenAddPreset), 0.0, 0.0);
    let Some(AgentModal::Connect(st)) = &app.agent.modal else {
        unreachable!()
    };
    assert!(st.is_preset_added("ollama"));
    assert!(st.rows().contains(&ConnectHit::PickPreset(0)));
    assert!(st.rows().contains(&ConnectHit::OpenCustomEditor));
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【模型胶囊】验证延迟提示能区分模型名称、厂商和接口 ID。
#[test]
fn model_chip_hover_tooltip_includes_maker_group() {
    let (mut app, dir) = build_route_test_app("model-chip-group-tooltip", false);
    let path = dir.join("models.json");
    app.open_agent_connect_modal_with_path(path);
    app.step_agent_modal_cursor(100);
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        st.search.set_text("ollama");
    }
    app.handle_agent_connect_enter();
    assert!(app.handle_agent_connect_escape());
    app.handle_agent_connect_enter();
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else {
        unreachable!()
    };
    let ed = st.editor.as_mut().expect("应进入供应商编辑器");
    ed.models = vec![DiscoveredModel {
        id: "gpt-6-luna-decision".into(),
        name: "GPT-6 Luna Decision".into(),
        selected: true,
        ..Default::default()
    }];
    paint(&mut app);
    let chip = app
        .hits
        .agent
        .hit_rect(AgentHit::Connect(ConnectHit::ToggleModel(0)))
        .expect("模型胶囊应可命中");
    app.on_mouse_move(chip.x + chip.w / 2.0, chip.y + chip.h / 2.0);
    assert!(app.pointer.hover.has_tooltip(), "悬停时需要唤醒延时提示");
    assert!(app.overlays.tooltip.since.is_some());
    app.overlays.tooltip.since =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    maybe_save_shot(&mut app, "model-provider-hover");
    {
        let last = app.overlays.tooltip.last.borrow();
        let (_, tip, _, _) = last.as_ref().expect("应渲染模型胶囊悬停提示");
        // 1. 【Winc Agent】【模型详情】供应商未提供容量时，提示中不应出现虚假的零值
        assert!(!tip.contains("0k") && !tip.contains("最大输出") && !tip.contains("上下文窗口"));
        assert!(
            tip.contains("模型名称：GPT-6 Luna Decision") && tip.contains("模型厂商：OpenAI"),
            "悬停提示应带原厂分组名称，实际为: {tip}"
        );
        assert!(
            tip.contains("gpt-6-luna-decision"),
            "应保留原始模型 ID: {tip}"
        );
    }
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else {
        unreachable!()
    };
    let ed = st.editor.as_mut().unwrap();
    for id in ["gpt-6-luna-decision-v1", "gpt-6-luna-decision-v2"] {
        ed.models.push(DiscoveredModel {
            id: id.into(),
            name: "GPT-6 Luna Decision".into(),
            context_window: 128_000,
            max_tokens: 512,
            supports_images: true,
            reasoning: true,
            thinking_levels: vec![winc_agent::kernel::ai::ThinkingLevel::High],
            api: Some(WireApi::OpenAiResponses),
            ..Default::default()
        });
    }
    // 2. 【Winc Agent】【模型详情】同名同容量模型经过筛选后，提示必须与当前命中的真实 ID 一致
    ed.model_filter.set_text("decision-v");
    let ids = ed
        .filtered_model_indices()
        .into_iter()
        .map(|index| ed.models[index].id.clone())
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 2);
    paint(&mut app);
    for (index, id) in ids.iter().enumerate() {
        let chip = app
            .hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::ToggleModel(index)))
            .unwrap();
        app.on_mouse_move(chip.x + chip.w / 2.0, chip.y + chip.h / 2.0);
        app.overlays.tooltip.since =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        if index == 1 {
            maybe_save_shot(&mut app, "model-same-name-hover");
        } else {
            paint(&mut app);
        }
        let last = app.overlays.tooltip.last.borrow();
        let tip = &last.as_ref().unwrap().1;
        assert!(tip.contains(id) && !tip.contains(&ids[1 - index]));
        assert!(tip.contains("128000") && tip.contains("512"));
        assert!(tip.contains("Responses") && tip.contains("推理（高）"));
        assert!(tip.contains("右键"));
    }
    app.pointer.hover = crate::app::Hover::None;
    app.overlays.tooltip.since = None;
    let _ = std::fs::remove_dir_all(dir);
}
