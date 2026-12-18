//! 【Winc Agent】【Magpie 风格本地供应商与 ACP 双路由回归测试】覆盖：
//! 1. 本地供应商总览列表、首屏快速预设与分类预设网格（本机服务 / 模型厂商 / 聚合中转）；
//! 2. 单页供应商编辑器（协议分段、本机免密钥、Key 显隐、逗号手填模型、保存与删除）；
//! 3. 统一接入中心在「本地供应商」与「ACP 后端」路由页签间无跳变切换（共享 `models_path`）；
//! 4. 本地供应商与自定义 ACP 后端（如 `grok`）的默认启动路由与运行时路由切换。

use std::sync::Arc;

use winc_agent::acp::{ConfigChoice, ConfigOption};
use winc_agent::kernel::ai::WireApi;
use winc_agent::kernel::config_store::load_acp_config;
use winc_agent::kernel::discovery::{DiscoveredModel, DiscoveredProviderResult, ProtocolChoice};
use winc_agent::provider_store::load_local_providers_snapshot;
use winc_agent::{ConnectDiscoveryEvent, ConnectionTestResult};

use super::*;
use crate::app::agent::acp_panel::AcpConfigHit;
use crate::app::agent::connect::presets::PROVIDER_PRESETS;
use crate::app::agent::connect::{ConnectModalState, ProvidersView};
use crate::app::agent::{AgentHit, AgentModal, ConnectHit, RouteHubTab};

/// 【Winc Agent】【供应商导航】检验三分类预设网格搜索、返回、长清单芯片勾选与显式保存的完整流程。
#[test]
fn provider_search_and_model_checklist_are_keyboard_accessible() {
    let (mut app, dir) = build_route_test_app("provider-navigation", false);
    let path = dir.join("models.json");
    app.open_agent_connect_modal_with_path(path.clone());
    // 1. 连续方向键可定位至预设目录末项，且三分类多列网格在首屏完整呈现
    assert!(app.step_agent_modal_cursor(100));
    paint(&mut app);
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else { unreachable!() };
    assert_eq!(st.cursor.index, st.rows().len() - 1);
    st.search.set_text("ollama");
    app.handle_agent_connect_enter();
    assert!(app.handle_agent_connect_escape());
    let Some(AgentModal::Connect(st)) = &app.agent.modal else { unreachable!() };
    assert_eq!(st.search.text(), "ollama");
    assert_eq!(st.view, ProvidersView::List);
    app.handle_agent_connect_enter();
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else { unreachable!() };
    let ed = st.editor.as_mut().unwrap();
    assert_eq!(ed.provider_id.text(), "ollama");
    ed.models = (0..75).map(|i| DiscoveredModel {
        id: format!("local-{i:02}"),
        selected: false,
        ..Default::default()
    }).collect();
    ed.focused = crate::app::agent::ConnectFormField::ModelFilter;
    // 2. 长模型芯片列表末项可通过键盘自动滚入视口并由鼠标/回车访问，回车只改变草稿
    assert!(app.step_agent_modal_cursor(74));
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::Connect(ConnectHit::ToggleModel(74))).is_some());
    app.handle_agent_connect_enter();
    assert!(!path.exists());
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else { unreachable!() };
    let ed = st.editor.as_mut().unwrap();
    assert!(ed.models[74].selected);
    ed.model_filter.set_text("local-07");
    app.handle_agent_connect_enter();
    assert!(app.handle_agent_connect_escape());
    assert!(!path.exists());
    // 3. 全局保存只写入供应商配置；保存后列表可反查模型，预设网格保留已添加绿点标示
    assert!(app.try_run_agent_focus_action(crate::app::AgentFocus::Modal, crate::keymap::Action::Save));
    let snapshot = load_local_providers_snapshot(Some(&path));
    assert_eq!(snapshot.providers[0].models.len(), 2);
    let Some(AgentModal::Connect(st)) = &mut app.agent.modal else { unreachable!() };
    assert_eq!(st.rows(), [ConnectHit::EditProvider(0)]);
    st.search.set_text("local-74");
    assert_eq!(st.rows(), [ConnectHit::EditProvider(0)]);
    assert_eq!(st.matched_models_for_provider(0), ["local-74"]);
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::OpenAddPreset), 0.0, 0.0);
    let Some(AgentModal::Connect(st)) = &app.agent.modal else { unreachable!() };
    assert!(st.is_preset_added("ollama"));
    assert!(st.rows().contains(&ConnectHit::PickPreset(0)));
    assert!(st.rows().contains(&ConnectHit::OpenCustomEditor));
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【模型目录】快捷列表包含当前项和不同供应商，展开与搜索共用完整引用。
#[test]
fn model_catalog_preserves_active_and_searches_beyond_shortcuts() {
    use crate::app::agent::model_picker::{ModelGroupBy, ModelPickerHit, ModelPickerTab};
    let (mut app, dir) = build_route_test_app("model-catalog", false);
    app.agent.config_options = vec![ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        category: "model".into(),
        current_value: "WorkBuddy/deepseek-v4.1-flash".into(),
        options: vec![
            ConfigChoice {
                value: "rsia/gpt-5.2".into(),
                name: "GPT-5.2".into(),
                description: "rsia [openai-responses] · 400k ctx · 思考 · 可用".into(),
            },
            ConfigChoice {
                value: "rsia/gpt-4.1".into(),
                name: "GPT-4.1".into(),
                description: "rsia [openai-responses] · 1m ctx · 可用".into(),
            },
            ConfigChoice {
                value: "any/claude-sonnet-4-5".into(),
                name: "Claude Sonnet 4.5".into(),
                description: "any [anthropic-messages] · 200k ctx · 思考 · 可用".into(),
            },
            ConfigChoice {
                value: "any/claude-opus-4-6".into(),
                name: "Claude Opus 4.6".into(),
                description: "any [anthropic-messages] · 200k ctx · 思考 · 可用".into(),
            },
            ConfigChoice {
                value: "ChatGPT/o3".into(),
                name: "o3".into(),
                description: "ChatGPT [openai-responses] · 200k ctx · 思考 · 可用".into(),
            },
            ConfigChoice {
                value: "WorkBuddy/deepseek-v4.1-flash".into(),
                name: "DeepSeek V4.1 Flash".into(),
                description: "WorkBuddy [openai-chat] · 1m ctx · 可用".into(),
            },
            ConfigChoice {
                value: "WorkBuddy/hy4".into(),
                name: "Hy4".into(),
                description: "WorkBuddy [openai-chat] · 960k ctx · 可用".into(),
            },
            ConfigChoice {
                value: "WorkBuddy/hy4-flash".into(),
                name: "Hy4 flash (FREE)".into(),
                description: "WorkBuddy [openai-chat] · 960k ctx · 可用".into(),
            },
        ],
    }];
    app.open_agent_model_picker();
    paint(&mut app);
    // 1. 隐藏 rsia 的一项模型，使左侧栏出现部分勾选三态（1/2）与全选（3/3）对照，并点选 WorkBuddy 采集浅色截图
    app.handle_agent_hit_click(AgentHit::ModelPicker(ModelPickerHit::ModelCheck(1)), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::ModelPicker(ModelPickerHit::RailGroup(3)), 0.0, 0.0);
    maybe_save_shot(&mut app, "08-model-magpie-provider-light");
    {
        let Some(AgentModal::ModelPicker(p)) = &app.agent.modal else { unreachable!() };
        assert_eq!(p.total_counts().0, 7);
        assert_eq!(p.total_counts().1, 8);
        assert_eq!(p.visible_model_indices().len(), 3);
    }

    // 2. 切换「按厂商」分组，验证 Anthropic / OpenAI / DeepSeek / 其他 顺序与暗色视觉效果
    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
    app.handle_agent_hit_click(
        AgentHit::ModelPicker(ModelPickerHit::GroupBy(ModelGroupBy::Maker)),
        0.0,
        0.0,
    );
    maybe_save_shot(&mut app, "09-model-magpie-maker-dark");
    {
        let Some(AgentModal::ModelPicker(p)) = &app.agent.modal else { unreachable!() };
        let labels: Vec<&str> = p.groups().iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["Anthropic", "OpenAI", "DeepSeek", "其他"]);
    }

    // 3. 切换「排序」视图验证拖拽与 Alt+↑/↓ 移位及默认排序复位
    app.handle_agent_hit_click(
        AgentHit::ModelPicker(ModelPickerHit::Tab(ModelPickerTab::Order)),
        0.0,
        0.0,
    );
    maybe_save_shot(&mut app, "10-model-magpie-order-dark");
    app.handle_agent_hit_click(
        AgentHit::ModelPicker(ModelPickerHit::OrderMoveDown(0)),
        0.0,
        0.0,
    );
    {
        let Some(AgentModal::ModelPicker(p)) = &app.agent.modal else { unreachable!() };
        assert!(p.has_custom_order);
    }
    app.handle_agent_hit_click(AgentHit::ModelPicker(ModelPickerHit::ResetOrder), 0.0, 0.0);
    {
        let Some(AgentModal::ModelPicker(p)) = &app.agent.modal else { unreachable!() };
        assert!(!p.has_custom_order);
    }

    // 4. 回到「全部」视图并搜索跨供应商模型，再验证左侧分组筛选与搜索互不阻断
    app.handle_agent_hit_click(
        AgentHit::ModelPicker(ModelPickerHit::GroupBy(ModelGroupBy::Provider)),
        0.0,
        0.0,
    );
    app.handle_agent_hit_click(
        AgentHit::ModelPicker(ModelPickerHit::Tab(ModelPickerTab::All)),
        0.0,
        0.0,
    );
    paint(&mut app);
    let provider = app
        .hits
        .agent
        .hit_rect(AgentHit::ModelPicker(ModelPickerHit::RailGroup(3)))
        .unwrap();
    let row = app.hits.agent.hit_rect(AgentHit::PickerItem(0)).unwrap();
    assert!(provider.right() < row.x);
    click(&mut app, (provider.x + 12.0, provider.y + 8.0));
    paint(&mut app);
    {
        let Some(AgentModal::ModelPicker(p)) = &mut app.agent.modal else { unreachable!() };
        assert_eq!(p.visible_model_indices().len(), 3);
        p.filter.set_text("rsia gpt-5.2");
        p.sync_filter();
        assert_eq!(p.visible_model_indices(), [0]);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【模型悬停】无参数，验证两种主题下的命中、延迟提示与移出行为，无返回值。
#[test]
fn model_hover_tracks_visible_rows_without_changing_selection() {
    use crate::app::agent::model_picker::ModelPickerHit;
    for theme in ["dark", "light"] {
        let name = format!("model-hover-{theme}");
        let (mut app, dir) = build_route_test_app(&name, theme == "dark");
        app.agent.config_options = vec![ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "local/model-7".into(),
            options: (0..8).map(|i| ConfigChoice {
                value: format!("{}/model-{i}", if i == 7 { "local" } else { "cloud" }),
                name: format!("Model {i}"),
                description: String::new(),
            }).collect(),
        }];
        app.open_agent_model_picker();
        paint(&mut app);
        // 1. 按供应商分组后，cloud 组排在前面且内部按版本号降序（Model 6 在首行），左栏首组为 cloud（7/7）
        for (hit, expected) in [
            (AgentHit::PickerItem(0), "Model 6\ncloud/model-6"),
            (AgentHit::PickerItem(7), "当前模型 · Model 7\nlocal/model-7"),
            (AgentHit::ModelPicker(ModelPickerHit::RailGroup(0)), "cloud（7/7）"),
        ] {
            let area = app.hits.agent.hit_rect(hit).unwrap();
            let (x, y) = (area.x + 10.0, area.y + area.h / 2.0);
            app.pointer.mouse = (x, y);
            app.set_hover(app.hover_at(x, y));
            assert_eq!(app.pointer.hover, crate::app::Hover::Agent(hit));
            assert!(app.overlays.tooltip.since.is_some());
            paint(&mut app);
            assert!(app.overlays.tooltip.last.borrow().is_none());
            // 2. 停留后显示完整引用，移动指针不改变键盘选中行
            app.overlays.tooltip.since = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
            if hit == AgentHit::PickerItem(0) {
                maybe_save_shot(&mut app, &name);
            } else {
                paint(&mut app);
            }
            let tip = app.overlays.tooltip.last.borrow();
            assert_eq!(tip.as_ref().unwrap().1, expected);
            let Some(AgentModal::ModelPicker(p)) = &app.agent.modal else { unreachable!() };
            assert_eq!(p.selected, 7);
        }
        app.pointer.mouse = (0.0, 0.0);
        app.set_hover(app.hover_at(0.0, 0.0));
        paint(&mut app);
        assert!(app.overlays.tooltip.last.borrow().is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// 【Winc Agent】【模型命令】同名模型进入筛选，无结果按回车仍允许修正输入。
#[test]
fn ambiguous_model_query_opens_picker_and_empty_enter_keeps_it_open() {
    let (mut app, dir) = build_route_test_app("ambiguous-model", true);
    app.agent.config_options = vec![ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        category: "model".into(),
        current_value: "beta/sonnet-4".into(),
        options: ["alpha", "beta"].into_iter().map(|id| ConfigChoice {
            value: format!("{id}/sonnet-4"),
            name: "Sonnet 4".into(),
            description: "200k".into(),
        }).collect(),
    }];
    app.execute_agent_input_text("/model sonnet-4".into());
    assert!(app.step_agent_modal_cursor(1));
    paint(&mut app);
    let Some(AgentModal::ModelPicker(p)) = &mut app.agent.modal else { unreachable!() };
    assert_eq!(p.filter.text(), "sonnet-4");
    assert_eq!(p.selected, 1);
    p.filter.set_text("missing-model");
    app.commit_agent_model_selection(None);
    assert!(matches!(app.agent.modal, Some(AgentModal::ModelPicker(_))));
    let _ = std::fs::remove_dir_all(dir);
}

/// 构建离线测试 App 并展开 Agent 宽屏视图，返回 `(App, 临时目录)`。
fn build_route_test_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend_spec = "builtin".into();
    app.agent.transcript.session_id = Some("sess-v14-route".into());
    app.relayout();
    (app, dir)
}

/// 当设置了 `WINC_SNAPSHOT_DIR` 环境变量时，将离屏帧输出便于目视验收，否则执行完整渲染校验。
fn maybe_save_shot(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn local_providers_magpie_crud_and_acp_dual_routing() {
    let (mut app, dir) = build_route_test_app("magpie-dual-route", false);
    let models_path = dir.join("models.json");

    // 1. 打开统一接入中心（空配置态）：应展示路由分段栏与首屏本机服务快速预设
    app.open_agent_connect_modal_with_path(models_path.clone());
    assert!(matches!(app.agent.modal, Some(AgentModal::Connect(_))));
    maybe_save_shot(&mut app, "01-providers-empty-light");

    let providers_card = app
        .hits
        .agent
        .modal_card
        .expect("本地供应商浮卡应正常渲染");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::SwitchRouteTab(
                RouteHubTab::Providers
            )))
            .is_some(),
        "顶栏应渲染「本地供应商」路由页签"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::SwitchRouteTab(RouteHubTab::Acp)))
            .is_some(),
        "顶栏应渲染「ACP 后端」路由页签"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::PickPreset(0)))
            .is_some(),
        "空态列表应直接展示 Ollama 等本机服务快捷预设瓷砖"
    );

    // 2. 点击 Ollama 预设进入 Magpie 单页编辑器，手填多个模型并保存
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::PickPreset(0)), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        assert_eq!(st.view, ProvidersView::Editor);
        let ed = st.editor.as_mut().expect("应进入编辑器状态");
        assert!(ed.is_local_server);
        assert_eq!(ed.provider_id.text(), "ollama");
        assert_eq!(ed.base_url.text(), "http://localhost:11434/v1");
        assert!(ed.api_key.text().is_empty(), "本机服务默认免密钥");
        ed.manual_model.set_text("qwen2.5-coder:32b, llama3.3");
    } else {
        panic!("点击预设后应保持在 Connect 模态中");
    }
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::AddManualModel), 0.0, 0.0);
    maybe_save_shot(&mut app, "02-provider-editor-ollama-light");

    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::SaveOnly), 0.0, 0.0);
    let snap1 = load_local_providers_snapshot(Some(&models_path));
    assert_eq!(snap1.providers.len(), 1);
    assert_eq!(snap1.providers[0].id, "ollama");
    assert_eq!(snap1.providers[0].models.len(), 2);
    assert!(snap1.providers[0].is_default_provider);

    // 3. 进入分类预设页搜索并添加云端厂商 DeepSeek（含 API Key 显隐切换与协议切换）
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::OpenAddPreset), 0.0, 0.0);
    maybe_save_shot(&mut app, "03-provider-add-presets-light");
    let ds_idx = PROVIDER_PRESETS
        .iter()
        .position(|p| p.id == "deepseek")
        .expect("预设目录应包含 deepseek");
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::PickPreset(ds_idx)), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal
        && let Some(ed) = &mut st.editor
    {
        ed.api_key.set_text("sk-deepseek-demo-9876");
        ed.manual_model.set_text("deepseek-chat");
    }
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::ToggleKeyVisibility), 0.0, 0.0);
    app.handle_agent_hit_click(
        AgentHit::Connect(ConnectHit::SelectProtocol(ProtocolChoice::OpenAiCompletions)),
        0.0,
        0.0,
    );
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::SaveOnly), 0.0, 0.0);

    // 列表页应同时展示 deepseek（默认）与 ollama（本机免密钥）
    maybe_save_shot(&mut app, "04-providers-list-light");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::EditProvider(0)))
            .is_some()
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::ActivateProvider(0)))
            .is_some()
    );

    // 4. 点击顶栏「ACP 后端」页签：应无缝切换至 AcpConfig 且浮卡几何完全一致（零跳变）
    app.handle_agent_hit_click(
        AgentHit::Connect(ConnectHit::SwitchRouteTab(RouteHubTab::Acp)),
        0.0,
        0.0,
    );
    assert!(matches!(app.agent.modal, Some(AgentModal::AcpConfig(_))));
    maybe_save_shot(&mut app, "05-acp-tab-light");
    let acp_card = app
        .hits
        .agent
        .modal_card
        .expect("ACP 路由浮卡应正常渲染");
    assert_eq!(
        (providers_card.x, providers_card.y, providers_card.w, providers_card.h),
        (acp_card.x, acp_card.y, acp_card.w, acp_card.h),
        "在本地供应商与 ACP 路由页签间切换时浮卡几何应完全对齐不跳变"
    );

    // 新增自定义 ACP 后端 `grok` 并设为默认启动路由
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::AddCustom), 0.0, 0.0);
    if let Some(AgentModal::AcpConfig(st)) = &mut app.agent.modal {
        st.id_field.set_text("grok");
        st.label_field.set_text("Grok Build");
        st.entry_field.set_text("grok");
        st.launch_field.set_text("--no-auto-update agent stdio");
    }
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::SetDefault), 0.0, 0.0);
    let acp_saved = load_acp_config(Some(&models_path));
    assert_eq!(acp_saved.effective_default_backend(), "grok");

    // 5. 切回「本地供应商」页签：验证同步读取最新默认路由与删除供应商
    app.handle_agent_hit_click(
        AgentHit::Connect(ConnectHit::SwitchRouteTab(RouteHubTab::Providers)),
        0.0,
        0.0,
    );
    if let Some(AgentModal::Connect(st)) = &app.agent.modal {
        assert_eq!(st.snapshot.default_backend, "grok");
        assert_eq!(st.snapshot.providers.len(), 2);
    } else {
        panic!("应切回本地供应商页签");
    }

    // 模拟当前正运行在外部 ACP（codex）上：此时顶栏应出现「切回本地供应商」快捷按钮
    app.agent.active_backend = "codex".into();
    app.agent.active_backend_spec = "codex".into();
    app.palette = Arc::new(crate::theme::DARK.clone());
    maybe_save_shot(&mut app, "06-providers-list-dark-on-acp");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::RouteToLocalKernel))
            .is_some(),
        "当前处于外部 ACP 时，本地供应商顶栏应提供一键「切回本地供应商」按钮"
    );

    // 删除 ollama 后仅保留 deepseek，再点击「启用」将默认启动路由切回 builtin
    let ollama_idx = match &app.agent.modal {
        Some(AgentModal::Connect(st)) => st
            .snapshot
            .providers
            .iter()
            .position(|p| p.id == "ollama")
            .expect("应存在 ollama"),
        _ => unreachable!(),
    };
    app.handle_agent_hit_click(
        AgentHit::Connect(ConnectHit::EditProvider(ollama_idx)),
        0.0,
        0.0,
    );
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::DeleteProvider), 0.0, 0.0);
    let after_del = load_local_providers_snapshot(Some(&models_path));
    assert_eq!(after_del.providers.len(), 1);
    assert_eq!(after_del.providers[0].id, "deepseek");

    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::ActivateProvider(0)), 0.0, 0.0);
    assert!(app.agent.modal.is_none(), "一键启用本地供应商后应关闭面板");
    let final_snap = load_local_providers_snapshot(Some(&models_path));
    assert_eq!(final_snap.default_backend, "builtin");
    assert_eq!(final_snap.default_provider.as_deref(), Some("deepseek"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn runtime_model_picker_routes_dynamically_between_local_providers_and_acp() {
    let (mut app, dir) = build_route_test_app("runtime-router", true);
    let mut cfg = winc_agent::acp::AcpConfig::default();
    cfg.upsert_backend(
        "grok",
        Some("Grok".into()),
        Some("grok".into()),
        Some("--no-auto-update agent stdio".into()),
        std::collections::BTreeMap::new(),
    );

    // 1. 动态路由标签首项为「本地供应商」，随后包含自定义 ACP `grok` 与预设后端
    let tabs = app.agent_route_tabs_from_config(&cfg);
    assert!(tabs[0].is_local_provider);
    assert_eq!(tabs[0].spec_id, "builtin");
    assert_eq!(tabs[0].label, "本地供应商");
    assert!(tabs[0].active);
    assert!(
        tabs.iter().any(|t| !t.is_local_provider && t.spec_id == "grok"),
        "动态运行时路由标签应包含自定义 ACP 后端 grok"
    );

    // 2. 内置本地供应商模型在 /model 浮层中应带有供应商前缀徽标
    app.agent.config_options = vec![ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        category: "model".into(),
        current_value: "ollama/qwen2.5-coder:32b".into(),
        options: vec![
            ConfigChoice {
                value: "ollama/qwen2.5-coder:32b".into(),
                name: "Qwen 2.5 Coder 32B".into(),
                description: "localhost:11434 · 128k".into(),
            },
            ConfigChoice {
                value: "deepseek/deepseek-chat".into(),
                name: "DeepSeek Chat".into(),
                description: "api.deepseek.com · 128k".into(),
            },
        ],
    }];
    app.open_agent_model_picker();
    if let Some(AgentModal::ModelPicker(pk)) = &app.agent.modal {
        assert!(pk.items[0].active);
        assert_eq!(pk.items[0].provider.as_deref(), Some("ollama"));
        assert_eq!(pk.items[1].provider.as_deref(), Some("deepseek"));
        let labels: Vec<&str> = pk.groups().iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["ollama", "deepseek"]);
    } else {
        panic!("应打开模型路由选择器");
    }
    maybe_save_shot(&mut app, "07-model-route-popover-dark");
    assert!(app.hits.agent.hit_rect(AgentHit::PickerBackendTab(0)).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::PickerAddProvider).is_some());

    // 3. 输入台模型展示标签：本地供应商保持纯净模型名，外部 ACP 自动带路由前缀
    assert_eq!(app.current_agent_composer_model_label(), "Qwen 2.5 Coder 32B");
    app.agent.active_backend = "codex".into();
    app.agent.active_backend_spec = "codex".into();
    assert_eq!(
        app.current_agent_composer_model_label(),
        "Codex · Qwen 2.5 Coder 32B"
    );

    let _ = ConnectModalState::from_path(dir.join("models.json"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn connect_editor_defaults_unselected_select_all_clear_test_connection_and_fresh_write() {
    let (mut app, dir) = build_route_test_app("connect-onboarding-fixes", false);
    // 1. 模拟仅安装 Winc、未曾运行 sai（目录与 models.json 均不存在）的全新路径
    let fresh_models_path = dir.join("no-sai").join("sai-agent").join("models.json");
    assert!(!fresh_models_path.exists());

    app.open_agent_connect_modal_with_path(fresh_models_path.clone());
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::OpenCustomEditor), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        st.request_id = 101;
        let ed = st.editor.as_mut().expect("应进入自定义编辑器");
        ed.provider_id.set_text("demo");
        ed.base_url.set_text("https://api.example.com/v1");
        ed.api_key.set_text("sk-demo-123456");
    } else {
        panic!("应打开 Connect 编辑器");
    }

    // 2. 模拟探测返回 3 个模型（上游即使带 selected=true，新探测模型也必须默认不勾选）
    let mk = |id: &str| DiscoveredModel {
        id: id.into(),
        name: id.into(),
        context_window: 128_000,
        max_tokens: 8_192,
        selected: true,
        ..Default::default()
    };
    app.handle_agent_connect_event(ConnectDiscoveryEvent::Fetched {
        request_id: 101,
        result: Ok(DiscoveredProviderResult {
            provider_id: "demo".into(),
            base_url: "https://api.example.com/v1".into(),
            api: WireApi::OpenAiCompletions,
            models: vec![mk("gpt-4.1"), mk("gpt-4.1-mini"), mk("claude-sonnet-4")],
            catalog_enriched_count: 3,
        }),
    });
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert_eq!(ed.models.len(), 3);
        assert_eq!(ed.selected_model_count(), 0, "首次探测出的模型必须默认不选");
    } else {
        panic!("探测后应停留在编辑器");
    }

    // 未勾选时保存必须被拦截且不落盘，并展示明确错误提示
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::SaveOnly), 0.0, 0.0);
    assert!(!fresh_models_path.exists(), "未勾选模型时不应写入空供应商");
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert!(ed.error.is_some(), "未勾选模型保存应给出可见错误提示");
    }

    // 3. 验证「全选」「全不选」按钮渲染态与按筛选条件批量勾选语义
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::SelectAllModels))
            .is_some(),
        "0 选态下「全选」按钮应可点击"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::DeselectAllModels))
            .is_none(),
        "0 选态下「全不选」按钮应处于禁用态"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::TestConnection))
            .is_some(),
        "底栏应渲染「测试连接」按钮"
    );

    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::SelectAllModels), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert_eq!(ed.selected_model_count(), 3, "点击全选应勾选全部模型");
    }
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::DeselectAllModels))
            .is_some(),
        "全选后「全不选」按钮应可点击"
    );

    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::DeselectAllModels), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal
        && let Some(ed) = &mut st.editor
    {
        assert_eq!(ed.selected_model_count(), 0, "点击全不选应清空勾选");
        ed.model_filter.set_text("claude");
    }
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::SelectAllModels), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal
        && let Some(ed) = &mut st.editor
    {
        assert_eq!(ed.selected_model_count(), 1, "筛选后全选应仅勾选匹配模型");
        assert!(ed.models.iter().any(|m| m.id == "claude-sonnet-4" && m.selected));
        ed.model_filter.set_text("");
        st.request_id = 102;
    }

    // 再次探测时：已勾选模型保留原勾选态，新增探测模型继续默认不选
    app.handle_agent_connect_event(ConnectDiscoveryEvent::Fetched {
        request_id: 102,
        result: Ok(DiscoveredProviderResult {
            provider_id: "demo".into(),
            base_url: "https://api.example.com/v1".into(),
            api: WireApi::OpenAiCompletions,
            models: vec![mk("claude-sonnet-4"), mk("o3-mini")],
            catalog_enriched_count: 2,
        }),
    });
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert!(ed.models.iter().any(|m| m.id == "claude-sonnet-4" && m.selected));
        assert!(ed.models.iter().any(|m| m.id == "o3-mini" && !m.selected));
    }

    // 4. 验证连接测试异步反馈与协议变更后过期结果清理
    let test_req_id = if let Some(AgentModal::Connect(st)) = &mut app.agent.modal
        && let Some(ed) = &mut st.editor
    {
        ed.testing = true;
        ed.test_request_id = 201;
        201
    } else {
        unreachable!()
    };
    app.handle_agent_connect_event(ConnectDiscoveryEvent::Tested {
        request_id: test_req_id,
        result: Ok(ConnectionTestResult {
            model_id: "claude-sonnet-4".into(),
            api: WireApi::OpenAiCompletions,
            latency_ms: 142,
            reply_preview: "OK".into(),
        }),
    });
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert!(!ed.testing);
        let (msg, is_err) = ed.test_feedback.as_ref().expect("应记录测试成功反馈");
        assert!(!is_err);
        assert!(msg.contains("142ms") && msg.contains("claude-sonnet-4"));
    }
    paint(&mut app);

    app.handle_agent_hit_click(
        AgentHit::Connect(ConnectHit::SelectProtocol(ProtocolChoice::AnthropicMessages)),
        0.0,
        0.0,
    );
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert!(ed.test_feedback.is_none(), "切换协议后应清空旧测试结果");
    }

    // 5. 模拟 builtin 尚在建连中（session_id=None）点击「保存并切换」：必须真实建目录落盘并挂起热重载
    app.agent.transcript.session_id = None;
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::SaveAndActivate), 0.0, 0.0);
    assert!(fresh_models_path.is_file(), "无 sai 预置目录时也必须真实写入 models.json");
    let snap = load_local_providers_snapshot(Some(&fresh_models_path));
    assert_eq!(snap.providers.len(), 1);
    assert_eq!(snap.providers[0].id, "demo");
    assert_eq!(snap.providers[0].models.len(), 1);
    assert_eq!(snap.providers[0].models[0].id, "claude-sonnet-4");
    assert_eq!(snap.default_provider.as_deref(), Some("demo"));
    assert_eq!(snap.default_model.as_deref(), Some("claude-sonnet-4"));
    assert_eq!(
        app.agent.pending_builtin_model_reload,
        Some(Some("demo/claude-sonnet-4".to_owned())),
        "内置内核尚未 SessionReady 时必须挂起热重载请求而非静默丢弃"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
