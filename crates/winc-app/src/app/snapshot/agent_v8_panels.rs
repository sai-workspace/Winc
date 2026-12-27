//! 【Winc Agent】【`/skills` 与 `/jev` GUI 配置面板端到端回归与视觉快照测试】覆盖：
//! 1. `/skills` 无参打开 GUI 配置面板、有参仍透传内核 CLI；
//! 2. `/skills` 来源默认档切换、单技能 4 态暴露档覆盖、单项/全部重置、来源与关键词筛选及 `models.json` 持久化；
//! 3. `/jev` 无参打开 GUI 配置面板、有参仍透传内核 CLI；
//! 4. `/jev` 接入端点/密钥/模型编辑、路由与审核双开关、数值边界拦截校验、持久化写回与恢复默认；
//! 5. 亮/暗双主题离屏渲染与滚动交互校验。

use std::path::PathBuf;

use winc_agent::kernel::config_store::read_models_file;
use winc_agent::kernel::tools::skill_policy::SkillExposure;

use super::*;
use crate::app::agent::{AgentHit, AgentModal};

/// 构造离屏最大化 Agent 应用实例。
fn build_v8_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v8-panels".into());
    app.agent.transcript.title = Some("技能与 Jev 配置面板".into());
    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 快照，否则执行完整渲染校验。
fn shoot_v8(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn skills_panel_opens_via_slash_persists_overrides_and_filters_cleanly() {
    let (mut app, dir) = build_v8_app("agent-v8-skills-panel", false);

    // 1. 在工作区创建 2 个外部技能用于真实扫描测试
    let s1_dir = dir.join(".agents/skills/rust-perf-audit");
    let s2_dir = dir.join(".agents/skills/ui-polish-guide");
    std::fs::create_dir_all(&s1_dir).unwrap();
    std::fs::create_dir_all(&s2_dir).unwrap();
    std::fs::write(
        s1_dir.join("SKILL.md"),
        "---\nname: rust-perf-audit\ndescription: 检查 Rust 热路径分配、锁竞争与编译体积\n---\n# Rust Perf\n",
    )
    .unwrap();
    std::fs::write(
        s2_dir.join("SKILL.md"),
        "---\nname: ui-polish-guide\ndescription: 校验桌面端紧凑布局、留白层级与深浅主题对比度\n---\n# UI Polish\n",
    )
    .unwrap();

    // 2. 验证 `/skills` 无参打开 GUI 面板，关闭后带参数 `/skills list` 仍透传后端
    app.execute_agent_input_text("/skills".into());
    assert!(
        matches!(app.agent.modal, Some(AgentModal::Skills(_))),
        "无参 /skills 应打开 GUI 技能策略配置面板"
    );
    assert!(app.close_agent_modal());
    app.execute_agent_input_text("/skills list".into());
    assert!(
        app.agent.modal.is_none(),
        "带子参数的 /skills list 应继续走内核命令透传"
    );
    app.agent.busy = false;
    app.agent.in_flight_prompts.clear();

    // 3. 使用隔离临时 `models.json` 打开 `/skills` 面板并校验全部配置与持久化链路
    let models_path = dir.join("test-models-skills.json");
    app.open_agent_skills_modal_with_path(models_path.clone());
    let (total_skills, target_idx, target_name) = match app.agent.modal.as_ref() {
        Some(AgentModal::Skills(st)) => {
            assert!(
                st.skills.len() >= 2,
                "应扫描到内置与工作区外部技能（实际={}）",
                st.skills.len()
            );
            let idx = st
                .skills
                .iter()
                .position(|s| s.name == "rust-perf-audit")
                .expect("应扫描到工作区外部技能 rust-perf-audit");
            (st.skills.len(), idx, st.skills[idx].name.clone())
        }
        _ => panic!("应处于 Skills 配置浮层"),
    };
    assert!(total_skills >= 2);

    // 切换外部技能默认暴露档为 `Jev` 并覆写 `rust-perf-audit` 为 `隐藏`
    app.handle_agent_hit_click(AgentHit::SkillsDefaultExposure(false, 2), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::SkillsItemExposure(target_idx, 3), 0.0, 0.0);

    let saved = read_models_file(&models_path)
        .and_then(|d| d.skills)
        .expect("操作后应立即将 skills 策略持久化到 models.json");
    assert_eq!(saved.external_default, Some(SkillExposure::JevRoute));
    assert_eq!(
        saved.overrides.get(&target_name).copied(),
        Some(SkillExposure::Hidden)
    );

    // 亮/暗双主题渲染快照并核验交互热区
    shoot_v8(&mut app, "agent-v8-skills-light");
    assert!(
        app.hits.agent.hit_rect(AgentHit::SkillsSearchField).is_some(),
        "应绘制技能搜索输入框"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::SkillsResetAll).is_some(),
        "应绘制恢复全部默认按钮"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::SkillsReload).is_some(),
        "应绘制重新扫描按钮"
    );

    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_v8(&mut app, "agent-v8-skills-dark");

    // 4. 验证来源筛选（仅外部）与单项重置、全部重置
    app.handle_agent_hit_click(AgentHit::SkillsSourceFilter(2), 0.0, 0.0);
    if let Some(AgentModal::Skills(st)) = app.agent.modal.as_ref() {
        let idxs = st.filtered_indices();
        assert!(!idxs.is_empty());
        assert!(idxs.iter().all(|&i| !st.skills[i].is_sai_builtin()));
    }
    app.handle_agent_hit_click(AgentHit::SkillsItemReset(target_idx), 0.0, 0.0);
    let after_item_reset = read_models_file(&models_path).and_then(|d| d.skills).unwrap();
    assert!(!after_item_reset.overrides.contains_key(&target_name));

    app.handle_agent_hit_click(AgentHit::SkillsResetAll, 0.0, 0.0);
    let after_all_reset = read_models_file(&models_path).unwrap();
    assert!(
        after_all_reset.skills.is_none(),
        "恢复全部默认后 models.json 应清理空 skills 键"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn jev_panel_opens_via_slash_validates_bounds_and_persists_to_models_json() {
    let (mut app, dir) = build_v8_app("agent-v8-jev-panel", false);

    // 1. 验证 `/jev` 无参打开 GUI 配置面板，有参 `/jev status` 继续透传内核
    app.execute_agent_input_text("/jev".into());
    assert!(
        matches!(app.agent.modal, Some(AgentModal::Jev(_))),
        "无参 /jev 应打开 GUI 配置面板"
    );
    assert!(app.close_agent_modal());
    app.execute_agent_input_text("/jev status".into());
    assert!(
        app.agent.modal.is_none(),
        "带子参数的 /jev status 应继续走内核命令透传"
    );
    app.agent.busy = false;
    app.agent.in_flight_prompts.clear();

    // 2. 使用隔离临时 `models.json` 打开 `/jev` 面板并填写完整路由/审核参数
    let models_path = dir.join("test-models-jev.json");
    app.open_agent_jev_modal_with_path(models_path.clone());
    if let Some(AgentModal::Jev(st)) = &mut app.agent.modal {
        st.endpoint.set_text("https://api.typesafe.ai/v1");
        st.api_key.set_text("ts-demo-key-999");
        st.model.set_text("jev-1.13");
        st.routing_threshold.set_text("0.65");
        st.routing_max_tools.set_text("8");
        st.routing_max_skills.set_text("4");
        st.routing_max_memories.set_text("5");
        st.routing_timeout.set_text("20");
        st.audit_min_prob.set_text("0.92");
        st.audit_min_conf.set_text("0.85");
        st.audit_timeout.set_text("12");
    }
    app.handle_agent_hit_click(AgentHit::JevToggleRouting, 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::JevToggleAudit, 0.0, 0.0);

    // 3. 亮/暗双主题渲染快照并验证关键按钮命中
    shoot_v8(&mut app, "agent-v8-jev-light");
    assert!(app.hits.agent.hit_rect(AgentHit::JevToggleRouting).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::JevToggleAudit).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::JevSave).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::JevResetDefaults).is_some());

    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_v8(&mut app, "agent-v8-jev-dark");

    // 4. 越界数值校验拦截（audit_min_prob = 0.20 不得写入磁盘）
    if let Some(AgentModal::Jev(st)) = &mut app.agent.modal {
        st.audit_min_prob.set_text("0.20");
    }
    app.handle_agent_hit_click(AgentHit::JevSave, 0.0, 0.0);
    if let Some(AgentModal::Jev(st)) = app.agent.modal.as_ref() {
        assert!(
            st.status_note.as_ref().is_some_and(|(_, is_err)| *is_err),
            "非法阈值保存时应在面板给出错误校验提示"
        );
    }
    assert!(
        read_models_file(&models_path).and_then(|d| d.jev).is_none(),
        "校验失败时绝不得写入非法配置"
    );

    // 5. 修正合法值并保存，验证 `models.json` 完整落盘
    if let Some(AgentModal::Jev(st)) = &mut app.agent.modal {
        st.audit_min_prob.set_text("0.92");
    }
    app.handle_agent_hit_click(AgentHit::JevSave, 0.0, 0.0);
    let saved = read_models_file(&models_path)
        .and_then(|d| d.jev)
        .expect("合法 Jev 配置保存后应持久化至 models.json");
    assert_eq!(saved.endpoint.as_deref(), Some("https://api.typesafe.ai/v1"));
    assert_eq!(saved.api_key.as_deref(), Some("ts-demo-key-999"));
    assert_eq!(saved.model.as_deref(), Some("jev-1.13"));
    assert!(saved.routing.enabled);
    assert!((saved.routing.threshold - 0.65).abs() < 1e-6);
    assert_eq!(saved.routing.max_tools, 8);
    assert_eq!(saved.routing.max_skills, 4);
    assert_eq!(saved.routing.max_memories, 5);
    assert_eq!(saved.routing.timeout_seconds, 20);
    assert!(saved.audit.enabled);
    assert!((saved.audit.minimum_probability - 0.92).abs() < 1e-6);
    assert!((saved.audit.minimum_confidence - 0.85).abs() < 1e-6);
    assert_eq!(saved.audit.timeout_seconds, 12);

    // 6. 点击恢复默认并保存：清理 `models.json` 中的 `jev` 字段
    app.handle_agent_hit_click(AgentHit::JevResetDefaults, 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::JevSave, 0.0, 0.0);
    let after_reset = read_models_file(&models_path).unwrap();
    assert!(
        after_reset.jev.is_none(),
        "恢复默认并保存后 models.json 应清理全默认 jev 字段"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn acp_config_modal_edits_entry_launch_adds_custom_and_persists_shared_models_json() {
    use crate::app::agent::acp_panel::{ACP_PICKER_OPEN_CONFIG_ID, AcpConfigHit};
    use winc_agent::acp::resolve_acp_spec_with_config;
    use winc_agent::kernel::config_store::load_acp_config;

    let (mut app, dir) = build_v8_app("agent-v8-acp-panel", false);
    let models_path = dir.join("models.json");

    // 1. `/acp` 后端选择器应包含一键打开共享配置面板的快捷项
    app.execute_agent_input_text("/acp".into());
    if let Some(AgentModal::Picker(picker)) = app.agent.modal.as_ref() {
        assert!(
            picker
                .items
                .iter()
                .any(|it| it.id == ACP_PICKER_OPEN_CONFIG_ID),
            "/acp 选择器应提供打开 ACP 配置面板的入口项"
        );
    } else {
        panic!("/acp 应打开后端选择器");
    }

    // 2. 打开 ACP 配置面板并完整绘制一次，验证入口/启动命令输入盒与操作按钮热区落位
    app.open_agent_acp_modal_with_path(models_path.clone());
    assert!(matches!(app.agent.modal, Some(AgentModal::AcpConfig(_))));
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::AcpConfig(AcpConfigHit::Field(2)))
            .is_some(),
        "ACP 入口命令输入框应生成点击热区"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::AcpConfig(AcpConfigHit::Field(3)))
            .is_some(),
        "ACP 启动命令输入框应生成点击热区"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::AcpConfig(AcpConfigHit::Field(4)))
            .is_some(),
        "ACP 环境变量输入框应生成点击热区"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::AcpConfig(AcpConfigHit::Save))
            .is_some(),
        "ACP 保存按钮应生成点击热区"
    );

    // 3. 切换到 codex（下标 2：0=builtin, 1=agy, 2=codex），填写入口命令、启动命令与环境变量并保存
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::SelectBackend(2)), 0.0, 0.0);
    if let Some(AgentModal::AcpConfig(st)) = &mut app.agent.modal {
        assert_eq!(st.current_backend_id(), "codex");
        st.entry_field.set_text("npx");
        st.launch_field.set_text("-y @agentclientprotocol/codex-acp");
        st.env_field
            .set_text("OPENAI_BASE_URL=https://proxy.example/v1\nHTTP_PROXY=http://127.0.0.1:7890");
    }
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::Save), 0.0, 0.0);

    let saved = load_acp_config(Some(&models_path));
    let resolved = resolve_acp_spec_with_config(Some("codex"), "builtin", &saved);
    assert_eq!(resolved.program, "npx");
    assert_eq!(resolved.args, vec!["-y", "@agentclientprotocol/codex-acp"]);
    assert_eq!(
        resolved.env,
        vec![
            ("HTTP_PROXY".into(), "http://127.0.0.1:7890".into()),
            ("OPENAI_BASE_URL".into(), "https://proxy.example/v1".into()),
        ]
    );

    // 4. 点击「+ 新增自定义」，创建自定义 ACP 后端（含环境变量）并设为默认启动后端
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::AddCustom), 0.0, 0.0);
    if let Some(AgentModal::AcpConfig(st)) = &mut app.agent.modal {
        st.id_field.set_text("kimi");
        st.label_field.set_text("Kimi ACP");
        st.entry_field.set_text("/usr/local/bin/kimi");
        st.launch_field.set_text("acp --stdio");
        st.env_field.set_text("KIMI_API_KEY=sk-kimi");
    }
    paint(&mut app);
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::SetDefault), 0.0, 0.0);

    let saved2 = load_acp_config(Some(&models_path));
    assert_eq!(saved2.effective_default_backend(), "kimi");
    let kimi = resolve_acp_spec_with_config(None, "", &saved2);
    assert_eq!(kimi.label, "kimi");
    assert_eq!(kimi.program, "/usr/local/bin/kimi");
    assert_eq!(kimi.args, vec!["acp", "--stdio"]);
    assert_eq!(kimi.env, vec![("KIMI_API_KEY".into(), "sk-kimi".into())]);

    // 5. 点击「删除后端」移除自定义项并确认默认启动后端安全回退为 builtin
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::ResetOrDelete), 0.0, 0.0);
    let saved3 = load_acp_config(Some(&models_path));
    assert_eq!(saved3.effective_default_backend(), "builtin");
    assert!(saved3.find_entry("kimi").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prompt_config_modal_renders_edits_saves_via_ctrl_s_and_isolates_system_prompt() {
    use winc_agent::kernel::agent::prompt::DEFAULT_BASE_SYSTEM_PROMPT;
    use winc_agent::kernel::config_store::{PromptConfig, load_prompt_config};

    use crate::app::agent::prompt_config_panel::PromptConfigHit;
    use winc_keymap::Action;

    let (mut app, dir) = build_v8_app("agent-v8-prompt-config", false);
    let models_path = dir.join("prompt-models.json");
    std::fs::write(dir.join("AGENTS.md"), "# 项目规则\n所有回复保持简洁严谨").unwrap();
    app.agent.prefs.instruction_file = None;

    // 1. `/prompt-config` 与 `/prompt` 均打开配置弹窗，不污染只读 `/system-prompt`
    app.execute_agent_input_text("/prompt".into());
    assert!(matches!(app.agent.modal, Some(AgentModal::PromptConfig(_))));
    let _ = app.close_agent_modal();

    app.open_agent_prompt_config_modal_with_path(models_path.clone());
    assert!(matches!(app.agent.modal, Some(AgentModal::PromptConfig(_))));

    // 2. 亮色完整渲染并验证输入框、预设按钮、恢复默认、取消与保存热区完整落位
    shoot_v8(&mut app, "agent-v8-prompt-config-light");
    for hit in [
        AgentHit::PromptConfig(PromptConfigHit::Field(0)),
        AgentHit::PromptConfig(PromptConfigHit::Field(1)),
        AgentHit::PromptConfig(PromptConfigHit::PresetAgentsMd),
        AgentHit::PromptConfig(PromptConfigHit::PresetClaudeMd),
        AgentHit::PromptConfig(PromptConfigHit::ClearFile),
        AgentHit::PromptConfig(PromptConfigHit::ResetBase),
        AgentHit::PromptConfig(PromptConfigHit::Cancel),
        AgentHit::PromptConfig(PromptConfigHit::Save),
    ] {
        assert!(
            app.hits.agent.hit_rect(hit).is_some(),
            "/prompt-config 弹窗缺少交互热区: {hit:?}"
        );
    }

    // 3. 点击 AGENTS.md 快捷按钮并写入多行自定义开头提示词，通过 Ctrl/Cmd+S（Action::Save）保存落盘
    app.handle_agent_hit_click(
        AgentHit::PromptConfig(PromptConfigHit::PresetAgentsMd),
        0.0,
        0.0,
    );
    if let Some(AgentModal::PromptConfig(st)) = &mut app.agent.modal {
        assert_eq!(st.instruction_file.text(), "AGENTS.md");
        assert!(st.inspect_instruction_file().exists);
        st.base_prompt.set_text("自定义开场定位\n第二行工程规范");
    }
    assert!(
        app.run_action(Action::Save),
        "Modal 下 Action::Save (Ctrl/Cmd+S) 应由提示词配置弹窗消费"
    );
    let saved = load_prompt_config(Some(&models_path));
    assert_eq!(
        saved,
        PromptConfig {
            instruction_file: Some("AGENTS.md".into()),
            base_prompt: Some("自定义开场定位\n第二行工程规范".into()),
        }
    );

    // 4. 在独立暗色主题实例中回读刚写入的 models.json 并渲染验证，再在原实例中测试「恢复默认」
    let (mut dark_app, dark_dir) = build_v8_app("agent-v8-prompt-config-dark", true);
    dark_app.open_agent_prompt_config_modal_with_path(models_path.clone());
    if let Some(AgentModal::PromptConfig(st)) = &dark_app.agent.modal {
        assert_eq!(st.instruction_file.text(), "AGENTS.md");
        assert_eq!(st.base_prompt.text(), "自定义开场定位\n第二行工程规范");
    }
    shoot_v8(&mut dark_app, "agent-v8-prompt-config-dark");
    let _ = std::fs::remove_dir_all(&dark_dir);

    app.handle_agent_hit_click(
        AgentHit::PromptConfig(PromptConfigHit::ResetBase),
        0.0,
        0.0,
    );
    if let Some(AgentModal::PromptConfig(st)) = &app.agent.modal {
        assert_eq!(st.base_prompt.text(), DEFAULT_BASE_SYSTEM_PROMPT);
    }
    app.handle_agent_hit_click(AgentHit::PromptConfig(PromptConfigHit::Save), 0.0, 0.0);
    let after_reset = load_prompt_config(Some(&models_path));
    assert_eq!(after_reset.base_prompt, None);
    assert_eq!(after_reset.instruction_file.as_deref(), Some("AGENTS.md"));

    // 5. 关闭弹窗后确认 `/system-prompt` 保持独立，不误开 PromptConfig
    app.handle_agent_hit_click(AgentHit::PromptConfig(PromptConfigHit::Cancel), 0.0, 0.0);
    assert!(app.agent.modal.is_none());
    app.execute_agent_input_text("/system-prompt".into());
    assert!(!matches!(app.agent.modal, Some(AgentModal::PromptConfig(_))));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ai_settings_hosts_api_connect_and_prompt_entries_without_header_buttons() {
    use winc_layout::{Setting, SettingsPage};

    let (mut app, dir) = build_v8_app("agent-v8-ai-settings-entries", false);

    // 1. 【Winc Agent】【顶栏】会话菜单收起时不占用额外的工具按钮位置
    paint(&mut app);
    let hits = &app.hits.agent;
    assert!(hits.hit_rect(AgentHit::HeaderThreadSwitcher).is_some());
    assert!(hits.hit_rect(AgentHit::PickerSessionTree).is_none());
    assert!(hits.hit_rect(AgentHit::PickerUsage).is_none());

    // 2. 打开「设置 -> AI」并完整渲染，确认三项操作按钮行均已落位
    app.open_settings();
    app.settings_show_page(SettingsPage::Ai);
    paint(&mut app);
    for setting in [
        Setting::AgentConnect,
        Setting::AgentPromptConfig,
        Setting::AgentSystemPrompt,
    ] {
        assert!(
            app.settings_layout().row(setting).is_some(),
            "设置 -> AI 页应列出 {setting:?}"
        );
    }

    // 3. 点击「API 接入与模型路由」应保留设置浮层并在框架内嵌打开统一接入路由子页
    app.settings_open_menu(Setting::AgentConnect);
    assert!(app.settings.open);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(crate::app::agent::SettingsAgentSubpage::RouteHub)
    );
    assert!(matches!(app.agent.modal, Some(AgentModal::Connect(_))));
    let _ = app.close_agent_modal();
    assert!(app.settings.open);
    assert!(app.settings_agent_subpage().is_none());

    // 4. 点击「内置提示词配置」应在设置框架内嵌打开 /prompt-config 子页
    app.settings_open_menu(Setting::AgentPromptConfig);
    assert!(app.settings.open);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(crate::app::agent::SettingsAgentSubpage::PromptConfig)
    );
    assert!(matches!(app.agent.modal, Some(AgentModal::PromptConfig(_))));
    let _ = app.close_agent_modal();
    assert!(app.settings.open);

    // 5. 会话建连中点击「系统提示词审查」应在设置框架内嵌进入审查子页并登记就绪后自动审查
    app.agent.transcript.session_id = None;
    app.agent.connecting = true;
    app.settings_open_menu(Setting::AgentSystemPrompt);
    assert!(app.settings.open);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(crate::app::agent::SettingsAgentSubpage::SystemPrompt)
    );
    assert!(app.agent.pending_system_prompt_inspect);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn attached_file_context_and_inline_mentions_render_rich_user_bubbles_and_open_files() {
    use crate::app::agent::ide_bridge::{AttachedContext, AttachedContextKind};

    let (mut app, dir) = build_v8_app("agent-v8-user-rich-bubbles", false);
    let target_file = dir.join("demo.rs");
    std::fs::write(&target_file, "fn alpha() {}\nfn beta() {}\nfn gamma() {}\n").unwrap();

    // 1. 引用编辑器文件/选区后不输入额外文字直接发送：用户气泡必须非空并生成可点击文件胶囊
    app.agent.attached_contexts.push(AttachedContext {
        label: "demo.rs:2-3".into(),
        line_range: Some((2, 3)),
        body: "fn beta() {}\nfn gamma() {}".into(),
        kind: AttachedContextKind::Selection,
    });
    paint(&mut app);
    app.submit_agent_composer();
    assert!(app.agent.attached_contexts.is_empty());
    let first_user = app
        .agent
        .transcript
        .entries
        .iter()
        .find(|e| matches!(e.kind, winc_agent::transcript::EntryKind::User { .. }))
        .expect("仅引用文件发送后应生成用户消息条目");
    assert!(
        first_user.text.contains("@demo.rs:2-3"),
        "用户气泡展示文案应保留引用文件标记，实际为: {:?}",
        first_user.text
    );

    // 2. 同时在输入台渲染 @file 与 #skill 高亮，发送后验证用户气泡可点击文件胶囊热区
    app.agent.composer.set_text("请使用 #code-review 检查 @demo.rs:2 并补充测试");
    paint(&mut app);
    app.submit_agent_composer();

    // 3. 模拟会话回放包含原始 XML 上下文块的用户消息，验证亮/暗双主题渲染零崩溃且可直达文件
    app.agent.transcript.push_user(
        "<selection ref=\"demo.rs:1-2\" lines=\"1-2\">\nfn alpha() {}\n</selection>\n<lsp_diagnostics ref=\"LSP 诊断 (2)\">\n[ERROR] demo.rs:1\n</lsp_diagnostics>\n\n帮我修复上述报错".into(),
        Vec::new(),
    );
    shoot_v8(&mut app, "agent-v8-user-rich-light");
    assert!(
        app.hits
            .agent
            .file_targets
            .iter()
            .any(|(p, line)| p == "demo.rs" && *line == Some(2)),
        "用户气泡内的 @demo.rs:2-3 胶囊应登记可点击文件目标与行号"
    );
    assert!(
        app.hits
            .agent
            .file_targets
            .iter()
            .any(|(p, line)| p == "demo.rs" && *line == Some(1)),
        "XML 回放的 <selection ref=\"demo.rs:1-2\"> 胶囊应登记可点击文件目标"
    );

    // 4. 暗色主题完整绘制验证
    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_v8(&mut app, "agent-v8-user-rich-dark");

    let _ = std::fs::remove_dir_all(&dir);
}
