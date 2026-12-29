//! 【Winc Agent】【/web 网络搜索配置端到端回归测试】覆盖：
//! 1. /web 打开 GUI 配置浮层并渲染全部交互控件热区；
//! 2. 切换 Keenable 搜索供应商、模式、禁用卡片与 API Key 后保存落盘；
//! 3. 「设置 → AI」内嵌入口 `Subpage::Web`、非法超时校验与恢复默认清理 web 键。

use std::path::PathBuf;

use winc_agent::kernel::config_store::{load_web_config, read_models_file};

use super::*;
use crate::app::agent::SettingsAgentSubpage;
use crate::app::agent::web_panel::{WebHit, WebModalState};
use crate::app::agent::{AgentHit, AgentModal};
use winc_layout::{Setting, SettingsPage};

fn build_web_app(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-web-config".into());
    app.relayout();
    (app, dir)
}

#[test]
fn web_modal_edits_keenable_config_and_settings_entry() {
    let (mut app, dir) = build_web_app("agent-v33-web-config");
    let models_path = dir.join("web-models.json");
    std::fs::write(&models_path, r#"{"defaultProvider":"anthropic"}"#).unwrap();

    // 1. /web 打开图形化配置弹窗，先渲染并检查主要控件热区
    app.execute_agent_input_text("/web".into());
    assert!(matches!(app.agent.modal, Some(AgentModal::Web(_))));
    let _ = app.close_agent_modal();

    app.open_agent_web_modal_with_path(models_path.clone());
    paint(&mut app);
    for hit in [
        AgentHit::Web(WebHit::SelectSearch(1)),
        AgentHit::Web(WebHit::SelectFetch(1)),
        AgentHit::Web(WebHit::ToggleDirectFallback),
        AgentHit::Web(WebHit::ResetDefaults),
        AgentHit::Web(WebHit::Save),
        AgentHit::Web(WebHit::Cancel),
    ] {
        assert!(
            app.hits.agent.hit_rect(hit).is_some(),
            "/web 弹窗缺少交互热区: {hit:?}"
        );
    }
    // 滚动到底部后 Keenable 扩展参数控件应进入视口并可命中
    if let Some(AgentModal::Web(st)) = &mut app.agent.modal {
        st.scroll = 400.0;
    }
    paint(&mut app);
    for hit in [
        AgentHit::Web(WebHit::SelectMode(1)),
        AgentHit::Web(WebHit::ToggleDisableCards),
        AgentHit::Web(WebHit::Field(6)),
    ] {
        assert!(
            app.hits.agent.hit_rect(hit).is_some(),
            "/web 弹窗滚动后缺少交互热区: {hit:?}"
        );
    }

    // 2. 切换默认搜索供应商为 Keenable、模式 realtime、禁用卡片，并填写 API Key
    app.handle_agent_hit_click(AgentHit::Web(WebHit::SelectSearch(1)), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::Web(WebHit::SelectFetch(1)), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::Web(WebHit::SelectMode(1)), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::Web(WebHit::ToggleDisableCards), 0.0, 0.0);
    if let Some(AgentModal::Web(st)) = &mut app.agent.modal {
        st.keenable_api_key.set_text("keen_test_key_abcdef");
        st.keenable_api_key.set_caret("keen_test_key_abcdef".len(), false);
    }
    app.handle_agent_hit_click(AgentHit::Web(WebHit::Save), 0.0, 0.0);

    let saved = load_web_config(Some(&models_path));
    assert_eq!(saved.search_provider, "keenable");
    assert_eq!(saved.fetch_provider, "keenable");
    assert_eq!(
        saved.providers["keenable"].api_key.as_deref(),
        Some("keen_test_key_abcdef")
    );
    assert_eq!(
        saved.providers["keenable"].extra["mode"],
        serde_json::json!("realtime")
    );
    assert_eq!(
        saved.providers["keenable"].extra["disableCards"],
        serde_json::json!(true)
    );
    assert_eq!(
        read_models_file(&models_path)
            .unwrap()
            .default_provider
            .as_deref(),
        Some("anthropic")
    );

    // 3. 非法超时被拦截并展示错误提示
    if let Some(AgentModal::Web(st)) = &mut app.agent.modal {
        st.timeout.set_text("999");
    }
    app.handle_agent_hit_click(AgentHit::Web(WebHit::Save), 0.0, 0.0);
    if let Some(AgentModal::Web(st)) = &app.agent.modal {
        assert!(matches!(st.status_note, Some((_, true))));
    }

    // 4. 恢复默认并保存后 models.json -> web 清理，弹窗取消关闭
    app.handle_agent_hit_click(AgentHit::Web(WebHit::ResetDefaults), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::Web(WebHit::Save), 0.0, 0.0);
    assert!(read_models_file(&models_path).unwrap().web.is_none());
    app.handle_agent_hit_click(AgentHit::Web(WebHit::Cancel), 0.0, 0.0);
    assert!(app.agent.modal.is_none());

    // 5. 设置 → AI 中存在网络搜索入口并内嵌打开 Web 子页
    app.open_settings();
    app.settings_show_page(SettingsPage::Ai);
    paint(&mut app);
    assert!(app.settings_layout().row(Setting::AgentWebSearch).is_some());
    app.settings_open_menu(Setting::AgentWebSearch);
    assert!(app.settings.open);
    assert_eq!(app.settings_agent_subpage(), Some(SettingsAgentSubpage::Web));
    assert!(matches!(app.agent.modal, Some(AgentModal::Web(_))));
    let _ = app.close_agent_modal();
    app.close_settings();

    // 6. 直接验证草稿校验函数对 Keenable 扩展参数的解析
    let st = WebModalState::load(models_path.clone());
    assert_eq!(st.search_provider, "deepseek");
    let cfg = st.build_validated_config().unwrap();
    assert!(cfg.fallback_to_direct_fetch);

    let _ = std::fs::remove_dir_all(&dir);
}
