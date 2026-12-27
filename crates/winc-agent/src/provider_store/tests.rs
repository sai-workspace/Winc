//! 【Winc Agent】【供应商持久化测试】验证模型覆盖值、路由和配置写入。

use super::*;

/// 【本地供应商】【路由切换回归】验证清除默认后端时保留 ACP 命令、环境变量和独立行为配置。
#[test]
fn switching_to_local_keeps_separate_backend_and_agent_settings() {
    let dir = std::env::temp_dir().join(format!("winc-provider-split-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("models.json");
    let acp = dir.join("acp.json");
    let agent = dir.join("agent.json");
    let settings = r#"{ "basePrompt": "unchanged" }"#;
    std::fs::write(&agent, settings).unwrap();
    std::fs::write(
        &acp,
        r#"{"defaultBackend":"codex","backends":[{"id":"codex","env":{"CODEX_PATH":"/usr/bin/codex"}}]}"#,
    ).unwrap();
    assert_eq!(
        load_local_providers_snapshot(Some(&path)).default_backend,
        "codex"
    );

    set_default_route_to_local(&path, Some("local"), Some("model")).unwrap();
    let snapshot = load_local_providers_snapshot(Some(&path));
    assert_eq!(snapshot.default_backend, "builtin");
    assert_eq!(snapshot.default_provider.as_deref(), Some("local"));
    assert_eq!(snapshot.default_model.as_deref(), Some("model"));
    let backend: serde_json::Value = serde_json::from_slice(&std::fs::read(&acp).unwrap()).unwrap();
    assert!(backend.get("defaultBackend").is_none());
    assert_eq!(
        backend["backends"][0]["env"]["CODEX_PATH"],
        "/usr/bin/codex"
    );
    let models: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(models.get("acp").is_none() && models.get("basePrompt").is_none());
    assert_eq!(std::fs::read_to_string(agent).unwrap(), settings);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn provider_crud_and_route_default_roundtrip() {
    let dir = std::env::temp_dir().join(format!("winc-provider-store-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("models.json");

    let model = DiscoveredModel {
        id: "qwen2.5-coder:32b".into(),
        name: "Qwen 2.5 Coder 32B".into(),
        context_window: 131_072,
        max_tokens: 8_192,
        reasoning: true,
        thinking_levels: vec![sai_core::kernel::ai::ThinkingLevel::High],
        supports_images: true,
        cost: sai_core::kernel::ai::ModelCost {
            input: 1.25,
            output: 5.0,
            cache_read: 0.12,
            cache_write: 0.25,
        },
        selected: true,
        ..Default::default()
    };
    let limits = [("qwen2.5-coder:32b".to_owned(), Some(65_536))]
        .into_iter()
        .collect();
    save_local_provider_with_context_limits(
        &path,
        None,
        "ollama",
        "http://localhost:11434/v1",
        WireApi::OpenAiCompletions,
        None,
        &[model],
        Some("qwen2.5-coder:32b"),
        true,
        &limits,
    )
    .expect("应成功保存本地供应商");

    let snap = load_local_providers_snapshot(Some(&path));
    assert_eq!(snap.providers.len(), 1);
    assert_eq!(snap.providers[0].id, "ollama");
    assert_eq!(snap.providers[0].host, "localhost:11434");
    assert!(snap.providers[0].is_default_provider);
    assert_eq!(snap.default_backend, "builtin");
    assert!(is_local_server_url(&snap.providers[0].base_url));
    let saved = &snap.providers[0].models[0];
    assert!(saved.reasoning && saved.supports_images);
    assert_eq!(
        saved.thinking_levels,
        vec![sai_core::kernel::ai::ThinkingLevel::High]
    );
    assert_eq!(saved.cost.input, 1.25);
    assert_eq!(
        snap.providers[0].model_context_limits["qwen2.5-coder:32b"],
        65_536
    );
    assert_eq!(mask_api_key("sk-1234567890abcd"), "sk-1…abcd");
    assert_eq!(mask_api_key("$OPENAI_API_KEY"), "$OPENAI_API_KEY");

    assert!(delete_local_provider(&path, "ollama").expect("删除应成功"));
    let after = load_local_providers_snapshot(Some(&path));
    assert!(after.providers.is_empty());
    assert!(after.default_provider.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

/// 【本地供应商】【配置迁移】无参数，验证旧上限清除、模型独立配置与其他供应商隔离，无返回值。
#[test]
fn model_overrides_survive_provider_rename_and_limit_reset() {
    assert!(valid_model_base_url("https://models.example.com/v2"));
    assert!(valid_model_base_url("http://127.0.0.1:11434/v1"));
    assert!(!valid_model_base_url("https://"));
    assert!(!valid_model_base_url(
        "https://user:secret@models.example.com/v1"
    ));
    assert!(!valid_model_base_url(
        "https://models.example.com/v1?token=secret"
    ));
    let dir = std::env::temp_dir().join(format!("winc-model-overrides-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("models.json");
    std::fs::write(
        &path,
        r#"{
      "contextLimits":{"DEMO/a":1000,"demo/B":2000,"other/a":3000},
      "providers":{"Demo":{"baseUrl":"http://localhost/v1", "models":[
          {"id":"A","contextLimit":900,"cacheRetention":"long","thinkingLevels":["high"]},
          {"id":"B","contextWindow":2048,"maxTokens":512,"input":["text"]}
      ]}}
    }"#,
    )
    .unwrap();
    let snapshot = load_local_providers_snapshot(Some(&path));
    let record = &snapshot.providers[0];
    assert_eq!(record.model_context_limits["a"], 900);
    assert_eq!(record.model_context_limits["b"], 2000);
    assert_eq!(
        record.model_cache_retention["a"],
        sai_core::kernel::ai::CacheRetention::Long
    );
    assert!(record.models[0].reasoning && record.models[0].supports_images);
    let overrides = LocalProviderModelOverrides {
        requests: None,
        context_limits: HashMap::from([("a".to_owned(), None)]),
        cache_retention: HashMap::from([(
            "a".to_owned(),
            Some(sai_core::kernel::ai::CacheRetention::Short),
        )]),
    };
    save_local_provider_with_overrides(
        &path,
        Some("Demo"),
        "renamed",
        &record.base_url,
        WireApi::OpenAiCompletions,
        None,
        &record.models,
        None,
        false,
        &overrides,
    )
    .unwrap();
    let doc = read_models_file(&path).unwrap();
    assert_eq!(
        doc.context_limits,
        HashMap::from([("other/a".to_owned(), 3000)])
    );
    assert!(!doc.providers.contains_key("Demo"));
    let saved = &doc.providers["renamed"].models;
    assert_eq!(saved[0].context_limit, None);
    assert_eq!(
        saved[0].cache_retention,
        Some(sai_core::kernel::ai::CacheRetention::Short)
    );
    assert_eq!(saved[1].context_limit, Some(2000));
    assert_eq!(saved[1].context_window, Some(2048));
    assert_eq!(saved[1].max_tokens, Some(512));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn creates_missing_parent_dirs_and_sets_first_provider_default_without_sai() {
    let base = std::env::temp_dir().join(format!(
        "winc-fresh-provider-store-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let nested_path = base
        .join("fresh-winc")
        .join("sai-agent")
        .join("models.json");
    assert!(!nested_path.exists());

    let model = DiscoveredModel {
        id: "deepseek-chat".into(),
        name: "DeepSeek Chat".into(),
        context_window: 128_000,
        max_tokens: 8_192,
        selected: true,
        ..Default::default()
    };
    save_local_provider(
        &nested_path,
        None,
        "deepseek",
        "https://api.deepseek.com/v1",
        WireApi::OpenAiCompletions,
        Some("sk-demo-key".into()),
        &[model],
        None,
        true,
    )
    .expect("无预置目录时也应自动创建目录并写入 models.json");

    assert!(nested_path.is_file(), "models.json 应真实落盘");
    let snap = load_local_providers_snapshot(Some(&nested_path));
    assert_eq!(snap.providers.len(), 1);
    assert_eq!(snap.default_provider.as_deref(), Some("deepseek"));
    assert_eq!(snap.default_model.as_deref(), Some("deepseek-chat"));
    assert!(snap.providers[0].is_default_provider);

    let _ = std::fs::remove_dir_all(&base);
}
