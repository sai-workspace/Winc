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

    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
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

    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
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
            .hit_rect(AgentHit::AcpConfig(AcpConfigHit::Save))
            .is_some(),
        "ACP 保存按钮应生成点击热区"
    );

    // 3. 切换到 codex（下标 2：0=builtin, 1=agy, 2=codex），填写入口命令与启动命令并保存
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::SelectBackend(2)), 0.0, 0.0);
    if let Some(AgentModal::AcpConfig(st)) = &mut app.agent.modal {
        assert_eq!(st.current_backend_id(), "codex");
        st.entry_field.set_text("npx");
        st.launch_field.set_text("-y @agentclientprotocol/codex-acp");
    }
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::Save), 0.0, 0.0);

    let saved = load_acp_config(Some(&models_path));
    let resolved = resolve_acp_spec_with_config(Some("codex"), "builtin", &saved);
    assert_eq!(resolved.program, "npx");
    assert_eq!(resolved.args, vec!["-y", "@agentclientprotocol/codex-acp"]);

    // 4. 点击「+ 新增自定义」，创建自定义 ACP 后端并设为默认启动后端
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::AddCustom), 0.0, 0.0);
    if let Some(AgentModal::AcpConfig(st)) = &mut app.agent.modal {
        st.id_field.set_text("kimi");
        st.label_field.set_text("Kimi ACP");
        st.entry_field.set_text("/usr/local/bin/kimi");
        st.launch_field.set_text("acp --stdio");
    }
    paint(&mut app);
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::SetDefault), 0.0, 0.0);

    let saved2 = load_acp_config(Some(&models_path));
    assert_eq!(saved2.effective_default_backend(), "kimi");
    let kimi = resolve_acp_spec_with_config(None, "", &saved2);
    assert_eq!(kimi.label, "kimi");
    assert_eq!(kimi.program, "/usr/local/bin/kimi");
    assert_eq!(kimi.args, vec!["acp", "--stdio"]);

    // 5. 点击「删除后端」移除自定义项并确认默认启动后端安全回退为 builtin
    app.handle_agent_hit_click(AgentHit::AcpConfig(AcpConfigHit::ResetOrDelete), 0.0, 0.0);
    let saved3 = load_acp_config(Some(&models_path));
    assert_eq!(saved3.effective_default_backend(), "builtin");
    assert!(saved3.find_entry("kimi").is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
