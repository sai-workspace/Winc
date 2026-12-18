//! 【Winc Agent】【Magpie 风格模型接入界面回归测试】验证：
//! 1. 预设网格无匹配时一键转自定义并预填充地址与 ID；
//! 2. `curl` 命令智能解析填充地址、协议、API Key 与模型；
//! 3. 编辑器内多原厂模型按 Magpie 原厂顺序与版本号降序分组，支持「全部 / 已选」过滤；
//! 4. 超过 80 项未选模型自动折叠并支持一键展开，以及深浅主题离线快照验收。

use std::sync::Arc;

use winc_agent::kernel::discovery::{DiscoveredModel, ProtocolChoice};

use super::*;
use crate::app::agent::connect::EditorModelFilter;
use crate::app::agent::connect::smart_paste::parse_curl_snippet;
use crate::app::agent::{AgentHit, AgentModal, ConnectHit};

fn build_connect_test_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend_spec = "builtin".into();
    app.agent.transcript.session_id = Some("sess-v30-connect".into());
    app.relayout();
    (app, dir)
}

fn maybe_save_shot(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

/// 【Winc Agent】【Magpie 原厂分组芯片与 curl 智能粘贴】检验多原厂模型芯片分组排序、
/// 全部/已选过滤、超出 80 项折叠展开、无预设匹配转自定义与明暗主题渲染。
#[test]
fn connect_magpie_maker_chips_filter_expand_and_curl_smart_paste() {
    let (mut app, dir) = build_connect_test_app("connect-magpie-chips", false);
    let models_path = dir.join("models.json");
    app.open_agent_connect_modal_with_path(models_path);

    // 1. 预设页无匹配搜索词可直接跳转预填充自定义供应商编辑器
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal {
        st.search.set_text("https://relay.acme.dev/v1");
    }
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::OpenCustomWithQuery))
            .is_some(),
        "预设无匹配时应展示一键添加自定义供应商入口"
    );
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::OpenCustomWithQuery), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal
        && let Some(ed) = &mut st.editor
    {
        assert_eq!(ed.base_url.text(), "https://relay.acme.dev/v1");
        assert!(!ed.provider_id.text().is_empty());

        // 2. 验证 curl 命令智能提取基础地址、协议、API Key 与模型
        let parsed = parse_curl_snippet(
            r#"curl https://openrouter.ai/api/v1/chat/completions \
              -H "Authorization: Bearer sk-or-v1-abc123999" \
              -d '{"model":"anthropic/claude-opus-4-6"}'"#,
        )
        .expect("应解析 OpenRouter curl 命令");
        let filled = ed.apply_curl_snippet(&parsed);
        assert_eq!(filled, ["接口地址", "协议", "API Key", "模型"]);
        assert_eq!(ed.base_url.text(), "https://openrouter.ai/api/v1");
        assert_eq!(ed.protocol, ProtocolChoice::OpenAiCompletions);
        assert_eq!(ed.api_key.text(), "sk-or-v1-abc123999");

        // 3. 注入多原厂模型，验证原厂顺序与组内新版本优先排序
        let mk = |id: &str, ctx: u64, selected: bool| DiscoveredModel {
            id: id.into(),
            name: id.into(),
            context_window: ctx,
            max_tokens: 16_384,
            selected,
            ..Default::default()
        };
        ed.models = vec![
            mk("claude-sonnet-4-5", 200_000, true),
            mk("claude-opus-4-6", 1_000_000, true),
            mk("gpt-4.1-mini", 1_000_000, false),
            mk("gpt-5.2", 400_000, true),
            mk("gemini-2.5-pro", 1_000_000, false),
            mk("deepseek-v3", 128_000, true),
            mk("deepseek-r1", 128_000, false),
            mk("qwen3-coder-plus", 256_000, false),
        ];
        ed.title = "OpenRouter".into();
        ed.note = "聚合多厂商模型统一网关".into();
        let listing = ed.model_listing();
        let makers: Vec<&str> = listing.groups.iter().map(|g| g.maker_label.as_str()).collect();
        assert_eq!(makers, ["Anthropic", "OpenAI", "Google", "DeepSeek", "Qwen"]);
        assert_eq!(listing.groups[0].chips[0].label, "claude-opus-4-6");
        assert_eq!(listing.groups[1].chips[0].label, "gpt-5.2");
    } else {
        panic!("应进入编辑器视图");
    }

    maybe_save_shot(&mut app, "08-provider-editor-multi-maker-light");

    // 4. 切换「已选」视图过滤并验证芯片数量与点击切换
    app.handle_agent_hit_click(
        AgentHit::Connect(ConnectHit::SetModelFilterMode(EditorModelFilter::Selected)),
        0.0,
        0.0,
    );
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert_eq!(ed.model_listing().visible_indices.len(), 4);
    }
    app.handle_agent_hit_click(
        AgentHit::Connect(ConnectHit::SetModelFilterMode(EditorModelFilter::All)),
        0.0,
        0.0,
    );

    // 5. 切深色主题保存多原厂模型芯片快照
    app.palette = Arc::new(crate::theme::DARK.clone());
    maybe_save_shot(&mut app, "09-provider-editor-multi-maker-dark");

    // 6. 验证超过 80 个未选模型时折叠并支持一键展开
    if let Some(AgentModal::Connect(st)) = &mut app.agent.modal
        && let Some(ed) = &mut st.editor
    {
        ed.models = (0..92)
            .map(|i| DiscoveredModel {
                id: format!("relay-model-{i:02}"),
                name: format!("relay-model-{i:02}"),
                context_window: 128_000,
                max_tokens: 8_192,
                selected: false,
                ..Default::default()
            })
            .collect();
        assert_eq!(ed.model_listing().hidden_rest_count, 12);
        st.scroll = 10_000.0;
    }
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Connect(ConnectHit::ExpandAllModels))
            .is_some(),
        "滚至芯片区底部后应渲染「展开其余」胶囊按钮"
    );
    app.handle_agent_hit_click(AgentHit::Connect(ConnectHit::ExpandAllModels), 0.0, 0.0);
    if let Some(AgentModal::Connect(st)) = &app.agent.modal
        && let Some(ed) = &st.editor
    {
        assert_eq!(ed.model_listing().hidden_rest_count, 0);
        assert_eq!(ed.model_listing().visible_indices.len(), 92);
    }

    let _ = std::fs::remove_dir_all(&dir);
}
