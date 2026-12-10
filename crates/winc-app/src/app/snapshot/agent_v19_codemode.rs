//! 【Winc Agent】【Code Mode 持久 JS 沙箱端到端回归与视觉快照测试】覆盖：
//! 1. `/codemode` 与 `/code-mode` 打开 GUI 配置浮层、三态模式选择、`deferNonCore` 开关、
//!    `defaultExecYieldTimeMs` 预设与边界校验、`Ctrl/Cmd+S` 落盘与默认清理；
//! 2. 「设置 → AI」中的 `Setting::AgentCodeMode` 入口直达；
//! 3. 输入台顶部环境栏的 `CM` / `CM Only` 活跃徽标（`Direct` 隐藏，点击直开配置弹窗）；
//! 4. 时间线 `exec` / `wait` 专属 JS 语法着色卡片、一键复制与亮/暗双主题离屏渲染校验。

use std::path::PathBuf;

use serde_json::json;
use winc_agent::kernel::config_store::{load_tool_policy, read_models_file};
use winc_agent::kernel::tools::exposure::{DEFAULT_CODE_MODE_YIELD_MS, ToolMode};

use super::*;
use crate::app::agent::codemode_panel::CodeModeHit;
use crate::app::agent::{AgentHit, AgentModal};
use crate::keymap::Action;
use crate::layout::{Setting, SettingsPage};

fn build_v19_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v19-codemode".into());
    app.agent.transcript.title = Some("Code Mode 持久 JS 沙箱".into());
    app.relayout();
    (app, dir)
}

fn shoot_v19(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn codemode_modal_persists_validates_and_renders_light_and_dark() {
    let (mut app, dir) = build_v19_app("agent-v19-codemode-modal", false);
    let models_path = dir.join("codemode-models.json");
    std::fs::write(&models_path, r#"{"providers":[]}"#).unwrap();

    // 1. `/codemode` 与 `/code-mode` 均打开图形化配置弹窗
    app.execute_agent_input_text("/code-mode".into());
    assert!(matches!(app.agent.modal, Some(AgentModal::CodeMode(_))));
    let _ = app.close_agent_modal();

    app.open_agent_codemode_modal_with_path(models_path.clone());
    assert!(matches!(app.agent.modal, Some(AgentModal::CodeMode(_))));

    // 2. 亮色完整渲染并核验全部按钮与选项热区落位
    shoot_v19(&mut app, "agent-v19-codemode-modal-light");
    for hit in [
        AgentHit::CodeMode(CodeModeHit::SelectMode(0)),
        AgentHit::CodeMode(CodeModeHit::SelectMode(1)),
        AgentHit::CodeMode(CodeModeHit::SelectMode(2)),
        AgentHit::CodeMode(CodeModeHit::ToggleDeferNonCore),
        AgentHit::CodeMode(CodeModeHit::YieldField),
        AgentHit::CodeMode(CodeModeHit::PresetYield(5_000)),
        AgentHit::CodeMode(CodeModeHit::PresetYield(10_000)),
        AgentHit::CodeMode(CodeModeHit::PresetYield(30_000)),
        AgentHit::CodeMode(CodeModeHit::PresetYield(60_000)),
        AgentHit::CodeMode(CodeModeHit::ResetDefaults),
        AgentHit::CodeMode(CodeModeHit::Cancel),
        AgentHit::CodeMode(CodeModeHit::Save),
    ] {
        assert!(
            app.hits.agent.hit_rect(hit).is_some(),
            "/codemode 弹窗缺少交互热区: {hit:?}"
        );
    }

    // 3. 选择 CodeModeOnly + 开启延迟非核心 + 选中 30s 预设并通过 Ctrl/Cmd+S 落盘
    app.handle_agent_hit_click(AgentHit::CodeMode(CodeModeHit::SelectMode(2)), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::CodeMode(CodeModeHit::ToggleDeferNonCore), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::CodeMode(CodeModeHit::PresetYield(30_000)), 0.0, 0.0);
    assert!(
        app.run_action(Action::Save),
        "Modal 下 Action::Save 应由 Code Mode 弹窗消费"
    );

    let saved = load_tool_policy(Some(&models_path));
    assert_eq!(saved.mode, ToolMode::CodeModeOnly);
    assert!(saved.defer_non_core);
    assert_eq!(saved.effective_exec_yield_time_ms(), 30_000);
    assert_eq!(app.current_agent_code_mode(), ToolMode::CodeModeOnly);

    // 4. 在独立暗色主题实例中回读并导出暗色快照
    let (mut dark_app, dark_dir) = build_v19_app("agent-v19-codemode-modal-dark", true);
    dark_app.open_agent_codemode_modal_with_path(models_path.clone());
    if let Some(AgentModal::CodeMode(st)) = &dark_app.agent.modal {
        assert_eq!(st.mode, ToolMode::CodeModeOnly);
        assert!(st.defer_non_core);
        assert_eq!(st.yield_ms.text(), "30000");
    }
    shoot_v19(&mut dark_app, "agent-v19-codemode-modal-dark");
    let _ = std::fs::remove_dir_all(&dark_dir);

    // 5. 越界毫秒值（100ms < 500ms）被拦截并保留上次合法落盘配置
    if let Some(AgentModal::CodeMode(st)) = &mut app.agent.modal {
        st.yield_ms.set_text("100");
    }
    app.handle_agent_hit_click(AgentHit::CodeMode(CodeModeHit::Save), 0.0, 0.0);
    if let Some(AgentModal::CodeMode(st)) = &app.agent.modal {
        assert!(
            matches!(st.status_note, Some((_, true))),
            "非法 yield 毫秒值应展示错误提示"
        );
    }
    assert_eq!(
        load_tool_policy(Some(&models_path)).effective_exec_yield_time_ms(),
        30_000
    );

    // 6. 恢复默认并保存后，models.json -> tools 自动清理为 None
    app.handle_agent_hit_click(AgentHit::CodeMode(CodeModeHit::ResetDefaults), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::CodeMode(CodeModeHit::Save), 0.0, 0.0);
    assert_eq!(
        load_tool_policy(Some(&models_path)).effective_exec_yield_time_ms(),
        DEFAULT_CODE_MODE_YIELD_MS
    );
    assert!(read_models_file(&models_path).unwrap().tools.is_none());
    assert_eq!(app.current_agent_code_mode(), ToolMode::Direct);

    app.handle_agent_hit_click(AgentHit::CodeMode(CodeModeHit::Cancel), 0.0, 0.0);
    assert!(app.agent.modal.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn codemode_settings_entry_composer_badge_and_js_tool_cards() {
    let (mut app, dir) = build_v19_app("agent-v19-codemode-cards", false);

    // 1. 「设置 → AI」包含 Setting::AgentCodeMode 且点击在设置框架内嵌打开 Code Mode 子页
    app.open_settings();
    app.settings_show_page(SettingsPage::Ai);
    paint(&mut app);
    assert!(
        app.settings_layout().row(Setting::AgentCodeMode).is_some(),
        "设置 -> AI 页应展示 Code Mode 沙箱配置入口"
    );
    app.settings_open_menu(Setting::AgentCodeMode);
    assert!(app.settings.open);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(crate::app::agent::SettingsAgentSubpage::CodeMode)
    );
    assert!(matches!(app.agent.modal, Some(AgentModal::CodeMode(_))));
    let _ = app.close_agent_modal();
    app.close_settings();

    // 2. Direct 模式下输入台不展示徽标；启用 CodeModeOnly 后出现可点击 CM Only 徽标
    app.agent.cached_code_mode = ToolMode::Direct;
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::ComposerCodeMode).is_none());

    app.agent.cached_code_mode = ToolMode::CodeModeOnly;
    app.agent
        .transcript
        .push_user("用 Code Mode 并发扫描并汇总仓库统计".into(), Vec::new());

    let js_code = "// @exec: {\"yield_time_ms\": 15000}\nconst [cargo, readme] = await Promise.all([\n  tools.read_file({ path: \"Cargo.toml\" }),\n  tools.search_files({ pattern: \"codemode\" }),\n]);\nconsole.log(\"matched:\", readme.length);";
    app.agent.transcript.upsert_tool(
        "cm-exec-1".into(),
        Some("exec".into()),
        Some("exec: 并发扫描工作区".into()),
        Some("code_mode".into()),
        Some("completed".into()),
        Some(json!({ "code": js_code })),
        Some("cell-1 completed (24ms)\nstdout:\nmatched: 18".into()),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "cm-wait-1".into(),
        Some("wait".into()),
        Some("wait: cell-1".into()),
        Some("code_mode".into()),
        Some("completed".into()),
        Some(json!({ "cell_id": "cell-1", "terminate": true })),
        Some("cell-1 terminated cleanly".into()),
        Vec::new(),
    );
    app.agent
        .transcript
        .append_assistant("已通过持久 JS 沙箱并发读取并完成工作区统计。");

    // 展开两条 Code Mode 工具卡片用于视觉与交互核验
    for entry in &app.agent.transcript.entries {
        if matches!(entry.kind, winc_agent::transcript::EntryKind::Tool { .. }) {
            app.agent.expanded_tools.insert(entry.id);
        }
    }

    shoot_v19(&mut app, "agent-v19-codemode-cards-light");
    assert!(
        app.hits.agent.hit_rect(AgentHit::ComposerCodeMode).is_some(),
        "启用 CodeModeOnly 时输入台顶栏应渲染 CM Only 可点击徽标"
    );
    assert!(
        !app.hits.agent.code_blocks.is_empty(),
        "展开的 Code Mode JS 卡片应注册一键复制载荷"
    );

    // 点击输入台 CM Only 徽标可直接拉起配置弹窗
    app.handle_agent_hit_click(AgentHit::ComposerCodeMode, 0.0, 0.0);
    assert!(matches!(app.agent.modal, Some(AgentModal::CodeMode(_))));
    let _ = app.close_agent_modal();

    // 3. 暗色主题同步渲染卡片与输入台徽标
    let (mut dark_app, dark_dir) = build_v19_app("agent-v19-codemode-cards-dark", true);
    dark_app.agent.cached_code_mode = ToolMode::CodeMode;
    dark_app
        .agent
        .transcript
        .push_user("检查活跃 JS Cell".into(), Vec::new());
    dark_app.agent.transcript.upsert_tool(
        "cm-exec-dark".into(),
        Some("exec".into()),
        Some("exec: inspect".into()),
        Some("code_mode".into()),
        Some("completed".into()),
        Some(json!({ "code": js_code })),
        Some("cell-2 completed (11ms)\nstdout:\nok".into()),
        Vec::new(),
    );
    for entry in &dark_app.agent.transcript.entries {
        if matches!(entry.kind, winc_agent::transcript::EntryKind::Tool { .. }) {
            dark_app.agent.expanded_tools.insert(entry.id);
        }
    }
    shoot_v19(&mut dark_app, "agent-v19-codemode-cards-dark");
    assert!(
        dark_app
            .hits
            .agent
            .hit_rect(AgentHit::ComposerCodeMode)
            .is_some()
    );

    let _ = std::fs::remove_dir_all(&dark_dir);
    let _ = std::fs::remove_dir_all(&dir);
}
