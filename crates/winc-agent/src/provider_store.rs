//! 【Winc Agent】【本地供应商持久化存储】基于 `sai-core` 的 `ModelsFile` 提供面向 GUI 的
//! 供应商结构化查询、删除、默认模型/默认路由切换、API Key 脱敏展示与 Host 提取能力。

use std::path::Path;

use anyhow::{Context, Result};
use sai_core::kernel::ai::WireApi;
use sai_core::kernel::config_store::{
    ModelFileEntry, ModelsFile, ProviderFileEntry, read_models_file,
};
use sai_core::kernel::discovery::DiscoveredModel;

/// 面向 Magpie 风格供应商管理界面的单条已配置本地供应商完整快照。
#[derive(Debug, Clone)]
pub struct LocalProviderRecord {
    /// 供应商唯一 ID（如 `ollama`、`openai`、`deepseek`）
    pub id: String,
    /// 接口基础地址
    pub base_url: String,
    /// 提取出的展示主机与端口（如 `localhost:11434`、`api.openai.com`）
    pub host: String,
    /// 线协议类型
    pub api: Option<WireApi>,
    /// 原始 API Key 或 `$ENV_VAR` 占位
    pub api_key: String,
    /// 已保存的模型完整条目列表
    pub models: Vec<DiscoveredModel>,
    /// 是否为当前 `models.json` 中的 `defaultProvider`
    pub is_default_provider: bool,
    /// 若为默认供应商，记录其默认模型 ID
    pub default_model: Option<String>,
}

/// 面向 UI 展示的共享路由概览（同时涵盖本地供应商默认项与 ACP 默认启动后端）。
#[derive(Debug, Clone, Default)]
pub struct LocalProvidersSnapshot {
    /// 按默认优先 + ID 字母序排列的已配置供应商列表
    pub providers: Vec<LocalProviderRecord>,
    /// `models.json` 根级 `defaultProvider`
    pub default_provider: Option<String>,
    /// `models.json` 根级 `defaultModel`
    pub default_model: Option<String>,
    /// `models.json -> acp.defaultBackend`（`None` 或 `"builtin"` 表示默认启动本地供应商内核）
    pub default_backend: String,
}

/// 【本地供应商】【读取配置快照】从指定或默认 `models.json` 加载全部本地供应商与默认路由信息。
///
/// 参数:
/// - `path`: 可选显式 `models.json` 路径；为空时自动定位 `sai-agent/models.json`
///
/// 返回:
/// - 结构化的 [`LocalProvidersSnapshot`]；文件缺失时返回空快照且默认后端为 `"builtin"`
pub fn load_local_providers_snapshot(path: Option<&Path>) -> LocalProvidersSnapshot {
    let resolved = path
        .map(Path::to_path_buf)
        .or_else(sai_core::paths::kernel_models_path);
    let Some(file_path) = resolved else {
        return LocalProvidersSnapshot {
            default_backend: "builtin".into(),
            ..Default::default()
        };
    };
    let Some(doc) = read_models_file(&file_path) else {
        return LocalProvidersSnapshot {
            default_backend: "builtin".into(),
            ..Default::default()
        };
    };

    // 1. 提取默认启动路由（ACP 后端或内置本地供应商内核）与默认供应商/模型
    let default_backend = doc
        .acp
        .as_ref()
        .map(|a| a.effective_default_backend().to_owned())
        .unwrap_or_else(|| "builtin".into());
    let def_prov = doc.default_provider.clone();
    let def_model = doc.default_model.clone();

    // 2. 将每个 `ProviderFileEntry` 转换为可供编辑器直接回填的 `LocalProviderRecord`
    let mut providers: Vec<LocalProviderRecord> = doc
        .providers
        .into_iter()
        .map(|(id, entry)| {
            let base_url = entry.base_url.unwrap_or_default();
            let is_default_provider = def_prov
                .as_deref()
                .is_some_and(|d| d.eq_ignore_ascii_case(&id));
            let models = entry
                .models
                .into_iter()
                .map(model_entry_to_discovered)
                .collect();
            LocalProviderRecord {
                host: extract_url_host(&base_url),
                id,
                base_url,
                api: entry.api,
                api_key: entry.api_key.unwrap_or_default(),
                models,
                is_default_provider,
                default_model: is_default_provider.then(|| def_model.clone()).flatten(),
            }
        })
        .collect();

    // 3. 排序：默认供应商置顶，其余按小写 ID 稳定排序
    providers.sort_by(|a, b| {
        b.is_default_provider
            .cmp(&a.is_default_provider)
            .then_with(|| a.id.to_ascii_lowercase().cmp(&b.id.to_ascii_lowercase()))
    });

    LocalProvidersSnapshot {
        providers,
        default_provider: def_prov,
        default_model: def_model,
        default_backend,
    }
}

/// 【本地供应商】【删除供应商】从 `models.json` 中移除指定供应商，并在需要时安全清理默认指向。
///
/// 参数:
/// - `path`: `models.json` 目标路径
/// - `provider_id`: 待删除的供应商 ID
///
/// 返回:
/// - 删除成功返回 `Ok(true)`，未找到对应供应商返回 `Ok(false)`
pub fn delete_local_provider(path: &Path, provider_id: &str) -> Result<bool> {
    let mut doc = read_models_file(path).unwrap_or_default();
    let actual_key = doc
        .providers
        .keys()
        .find(|k| k.eq_ignore_ascii_case(provider_id))
        .cloned();
    let Some(key) = actual_key else {
        return Ok(false);
    };
    doc.providers.remove(&key);

    // 1. 若删除的正是默认供应商，清空默认指向以免残留失效引用
    if doc
        .default_provider
        .as_deref()
        .is_some_and(|p| p.eq_ignore_ascii_case(&key))
    {
        doc.default_provider = None;
        doc.default_model = None;
    }

    write_models_file(path, &doc)?;
    Ok(true)
}

/// 【本地供应商】【重命名并保存】更新供应商配置；若用户修改了既有供应商 ID，同时清理旧键并保留自定义 Header。
///
/// 参数:
/// - `path`: `models.json` 目标路径
/// - `original_id`: 编辑前的原始供应商 ID（新建时为 `None`）
/// - `provider_id`: 保存后的新供应商 ID
/// - `base_url`: 规范化后的接口基础地址
/// - `api`: 线协议类型
/// - `api_key`: API Key 或环境变量占位（空白则不写入）
/// - `selected_models`: 已勾选保存的模型清单
/// - `set_default_model`: 可选默认模型 ID
/// - `set_builtin_default_route`: 是否同步将默认启动路由设为 `builtin`（本地供应商）
///
/// 返回:
/// - 写盘成功返回 `Ok(())`
#[allow(clippy::too_many_arguments)]
pub fn save_local_provider(
    path: &Path,
    original_id: Option<&str>,
    provider_id: &str,
    base_url: &str,
    api: WireApi,
    api_key: Option<String>,
    selected_models: &[DiscoveredModel],
    set_default_model: Option<&str>,
    set_builtin_default_route: bool,
) -> Result<()> {
    let mut doc = read_models_file(path).unwrap_or_default();

    // 1. 若编辑已有供应商且更改了 ID，继承旧条目的 headers / cache_retention 并移除旧键
    let old_key = original_id.and_then(|orig| {
        doc.providers
            .keys()
            .find(|k| k.eq_ignore_ascii_case(orig))
            .cloned()
    });
    let preserved = old_key
        .as_deref()
        .and_then(|k| doc.providers.get(k))
        .or_else(|| doc.providers.get(provider_id))
        .cloned();
    if let Some(ref ok) = old_key
        && !ok.eq_ignore_ascii_case(provider_id)
    {
        doc.providers.remove(ok);
        if doc
            .default_provider
            .as_deref()
            .is_some_and(|d| d.eq_ignore_ascii_case(ok))
        {
            doc.default_provider = Some(provider_id.to_owned());
        }
    }

    let existing_headers = preserved
        .as_ref()
        .map(|p| p.headers.clone())
        .unwrap_or_default();
    let existing_cache = preserved.as_ref().and_then(|p| p.cache_retention);
    let norm_base = base_url.trim_end_matches('/');

    let model_entries: Vec<ModelFileEntry> = selected_models
        .iter()
        .map(|m| {
            let existing_limit = preserved
                .as_ref()
                .and_then(|p| {
                    p.models
                        .iter()
                        .find(|em| em.id.eq_ignore_ascii_case(&m.id))
                        .and_then(|em| em.context_limit)
                })
                .filter(|&v| v > 0);
            let input = if m.supports_images {
                vec!["text".into(), "image".into()]
            } else {
                vec!["text".into()]
            };
            let per_model_base = m
                .base_url
                .as_deref()
                .map(|u| u.trim().trim_end_matches('/'))
                .filter(|u| !u.is_empty() && *u != norm_base)
                .map(String::from);
            ModelFileEntry {
                id: m.id.clone(),
                name: (m.name != m.id && !m.name.is_empty()).then(|| m.name.clone()),
                api: m.api.filter(|&a| a != api),
                base_url: per_model_base,
                reasoning: m.reasoning,
                thinking_levels: m.thinking_levels.clone(),
                input,
                context_window: Some(m.context_window.max(4_096)),
                context_limit: existing_limit,
                max_tokens: Some(m.max_tokens.max(1_024)),
                cost: m.cost,
                cache_retention: None,
            }
        })
        .collect();

    doc.providers.insert(
        provider_id.to_owned(),
        ProviderFileEntry {
            base_url: Some(base_url.to_owned()),
            api_key: api_key.filter(|k| !k.trim().is_empty()),
            api: Some(api),
            headers: existing_headers,
            cache_retention: existing_cache,
            models: model_entries,
        },
    );

    if let Some(def_model) = set_default_model.filter(|s| !s.trim().is_empty()) {
        doc.default_provider = Some(provider_id.to_owned());
        doc.default_model = Some(def_model.to_owned());
    }
    if set_builtin_default_route
        && let Some(acp) = doc.acp.as_mut()
    {
        acp.default_backend = None;
        let normalized = acp.normalized();
        doc.acp = (!normalized.is_empty()).then_some(normalized);
    }

    write_models_file(path, &doc)
}

/// 【本地供应商】【切换默认启动路由至本地供应商】清除 `acp.defaultBackend` 并可选更新默认供应商与模型。
///
/// 参数:
/// - `path`: `models.json` 目标路径
/// - `default_provider`: 可选默认供应商 ID
/// - `default_model`: 可选默认模型 ID
///
/// 返回:
/// - 写盘成功返回 `Ok(())`
pub fn set_default_route_to_local(
    path: &Path,
    default_provider: Option<&str>,
    default_model: Option<&str>,
) -> Result<()> {
    let mut doc = read_models_file(path).unwrap_or_default();
    if let Some(acp) = doc.acp.as_mut() {
        acp.default_backend = None;
        let normalized = acp.normalized();
        doc.acp = (!normalized.is_empty()).then_some(normalized);
    }
    if let Some(prov) = default_provider.filter(|s| !s.trim().is_empty()) {
        doc.default_provider = Some(prov.to_owned());
    }
    if let Some(model) = default_model.filter(|s| !s.trim().is_empty()) {
        doc.default_model = Some(model.to_owned());
    }
    write_models_file(path, &doc)
}

/// 将 API Key 脱敏为 Magpie 风格短文本（环境变量占位原样保留，长密钥保留前后缀）。
///
/// 参数:
/// - `raw`: 原始密钥或 `$ENV_VAR` 字符串
///
/// 返回:
/// - 脱敏后的短标签
pub fn mask_api_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with('$') {
        return trimmed.to_owned();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••".to_owned();
    }
    let prefix: String = chars.iter().take(4).collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}…{suffix}")
}

/// 从 URL 中提取不含协议与路径的简洁主机（含非默认端口），用于 Magpie 风格列表副标题。
///
/// 参数:
/// - `raw`: 完整接口地址（如 `http://localhost:11434/v1`）
///
/// 返回:
/// - 简洁主机串（如 `localhost:11434`）
pub fn extract_url_host(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let authority = without_scheme.split('/').next().unwrap_or(without_scheme);
    let host = authority.split('@').next_back().unwrap_or(authority);
    host.trim().to_owned()
}

/// 判断给定接口地址是否指向本机或局域网推理服务（本地服务通常无需强制 API Key）。
///
/// 参数:
/// - `raw`: 接口地址
///
/// 返回:
/// - 指向 `localhost` / `127.*` / `0.0.0.0` / `::1` / 常见内网网段时返回 `true`
pub fn is_local_server_url(raw: &str) -> bool {
    let host = extract_url_host(raw).to_ascii_lowercase();
    let bare = host
        .strip_prefix('[')
        .and_then(|s| s.split(']').next())
        .unwrap_or_else(|| host.split(':').next().unwrap_or(&host));
    matches!(bare, "localhost" | "0.0.0.0" | "::1")
        || bare.starts_with("127.")
        || bare.starts_with("192.168.")
        || bare.starts_with("10.")
        || bare.ends_with(".local")
}

/// 将 `ModelFileEntry` 还原为带默认选中态的 `DiscoveredModel`，供单页编辑器回填与勾选。
fn model_entry_to_discovered(entry: ModelFileEntry) -> DiscoveredModel {
    let supports_images = entry.input.iter().any(|i| i.eq_ignore_ascii_case("image"));
    DiscoveredModel {
        name: entry.name.unwrap_or_else(|| entry.id.clone()),
        id: entry.id,
        api: entry.api,
        base_url: entry.base_url,
        context_window: entry.context_window.unwrap_or(128_000),
        max_tokens: entry.max_tokens.unwrap_or(16_384),
        reasoning: entry.reasoning,
        thinking_levels: entry.thinking_levels,
        supports_images,
        cost: entry.cost,
        is_non_chat: false,
        selected: true,
    }
}

/// 原子化创建父目录并以格式化 JSON 写回 `models.json`。
fn write_models_file(path: &Path, doc: &ModelsFile) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("无法创建配置目录 {}", parent.display()))?;
    }
    let json_text = serde_json::to_string_pretty(doc)?;
    std::fs::write(path, json_text)
        .with_context(|| format!("写入配置文件失败 {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_crud_and_route_default_roundtrip() {
        let dir = std::env::temp_dir().join(format!(
            "winc-provider-store-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("models.json");

        let model = DiscoveredModel {
            id: "qwen2.5-coder:32b".into(),
            name: "Qwen 2.5 Coder 32B".into(),
            context_window: 131_072,
            max_tokens: 8_192,
            selected: true,
            ..Default::default()
        };
        save_local_provider(
            &path,
            None,
            "ollama",
            "http://localhost:11434/v1",
            WireApi::OpenAiCompletions,
            None,
            &[model],
            Some("qwen2.5-coder:32b"),
            true,
        )
        .expect("应成功保存本地供应商");

        let snap = load_local_providers_snapshot(Some(&path));
        assert_eq!(snap.providers.len(), 1);
        assert_eq!(snap.providers[0].id, "ollama");
        assert_eq!(snap.providers[0].host, "localhost:11434");
        assert!(snap.providers[0].is_default_provider);
        assert_eq!(snap.default_backend, "builtin");
        assert!(is_local_server_url(&snap.providers[0].base_url));
        assert_eq!(mask_api_key("sk-1234567890abcd"), "sk-1…abcd");
        assert_eq!(mask_api_key("$OPENAI_API_KEY"), "$OPENAI_API_KEY");

        assert!(delete_local_provider(&path, "ollama").expect("删除应成功"));
        let after = load_local_providers_snapshot(Some(&path));
        assert!(after.providers.is_empty());
        assert!(after.default_provider.is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
