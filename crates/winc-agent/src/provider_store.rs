//! 【Winc Agent】【本地供应商持久化存储】基于 `sai-core` 的 `ModelsFile` 提供面向 GUI 的
//! 供应商结构化查询、删除、默认模型/默认路由切换、API Key 脱敏展示与 Host 提取能力。

use std::collections::HashMap;
use std::path::Path;

use anyhow::Result;
use sai_core::kernel::ai::{CacheRetention, WireApi};
use sai_core::kernel::config_store::{
    ConfigUpdate, ModelFileEntry, ProviderFileEntry, ProviderRequests, delete_provider,
    read_models_file,
};
use sai_core::kernel::discovery::DiscoveredModel;

/// 面向 Magpie 风格供应商管理界面的单条已配置本地供应商完整快照。
#[derive(Debug, Clone)]
pub struct LocalProviderRecord {
    pub requests: ProviderRequests,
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
    /// `models.json` 中该供应商各模型的上下文使用上限。
    pub model_context_limits: HashMap<String, u64>,
    /// 单模型显式设置的 Prompt Cache 保留策略。
    pub model_cache_retention: HashMap<String, CacheRetention>,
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
    /// `acp.json -> defaultBackend`（`None` 或 `"builtin"` 表示默认启动本地供应商内核）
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
            let requests = ProviderRequests::from_entry(&entry);
            let base_url = entry.base_url.unwrap_or_default();
            let is_default_provider = def_prov
                .as_deref()
                .is_some_and(|d| d.eq_ignore_ascii_case(&id));
            let model_context_limits = entry
                .models
                .iter()
                .filter_map(|m| {
                    let limit = m.context_limit.filter(|&v| v > 0).or_else(|| {
                        let key = format!("{id}/{}", m.id);
                        doc.context_limits
                            .iter()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&key))
                            .map(|(_, v)| *v)
                    });
                    limit
                        .filter(|&v| v > 0)
                        .map(|v| (m.id.to_ascii_lowercase(), v))
                })
                .collect();
            let model_cache_retention = entry
                .models
                .iter()
                .filter_map(|model| {
                    model
                        .cache_retention
                        .map(|value| (model.id.to_ascii_lowercase(), value))
                })
                .collect();
            let models = entry
                .models
                .into_iter()
                .map(model_entry_to_discovered)
                .collect();
            LocalProviderRecord {
                requests,
                host: extract_url_host(&base_url),
                id,
                base_url,
                api: entry.api,
                api_key: entry.api_key.unwrap_or_default(),
                models,
                model_context_limits,
                model_cache_retention,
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
    delete_provider(path, provider_id)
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
    save_local_provider_with_context_limits(
        path,
        original_id,
        provider_id,
        base_url,
        api,
        api_key,
        selected_models,
        set_default_model,
        set_builtin_default_route,
        &HashMap::new(),
    )
}

/// 【本地供应商】【保存模型高级配置】按 [save_local_provider] 的参数更新供应商，在同一次写入中更新上限。
///
/// model_context_limits 以小写模型 ID 为键，缺失时沿用原值，显式传入空值时清除上限。
///
/// 参数:
/// - path: 目标配置文件路径。
/// - original_id: 原供应商 ID，新供应商为空值。
/// - provider_id: 保存后的供应商 ID。
/// - base_url: 供应商接口地址。
/// - api: 默认线协议。
/// - api_key: API Key。
/// - selected_models: 要保存的模型列表。
/// - set_default_model: 可选默认模型 ID。
/// - set_builtin_default_route: 是否切换默认启动路由。
/// - model_context_limits: 模型上下文上限覆盖。
///
/// 返回:
/// - 配置文件写入结果。
#[allow(clippy::too_many_arguments)]
pub fn save_local_provider_with_context_limits(
    path: &Path,
    original_id: Option<&str>,
    provider_id: &str,
    base_url: &str,
    api: WireApi,
    api_key: Option<String>,
    selected_models: &[DiscoveredModel],
    set_default_model: Option<&str>,
    set_builtin_default_route: bool,
    model_context_limits: &HashMap<String, Option<u64>>,
) -> Result<()> {
    let overrides = LocalProviderModelOverrides {
        context_limits: model_context_limits.clone(),
        ..Default::default()
    };
    save_local_provider_with_overrides(
        path,
        original_id,
        provider_id,
        base_url,
        api,
        api_key,
        selected_models,
        set_default_model,
        set_builtin_default_route,
        &overrides,
    )
}

/// 单供应商编辑器保存时覆盖的单模型配置项。
#[derive(Debug, Clone, Default)]
pub struct LocalProviderModelOverrides {
    /// 未传请求草稿时保留磁盘原值，空草稿表示清除所有请求覆盖
    pub requests: Option<ProviderRequests>,
    /// 按小写模型 ID 保存上下文使用上限，空值表示清除覆盖值。
    pub context_limits: HashMap<String, Option<u64>>,
    /// 按小写模型 ID 保存模型级 Prompt Cache 保留策略，空值表示继承供应商策略。
    pub cache_retention: HashMap<String, Option<CacheRetention>>,
}

/// 【本地供应商】【保存模型配置】按保存请求更新供应商和单模型配置，使用一次原子写入。
///
/// overrides 中的模型 ID 使用小写形式。
///
/// 参数:
/// - path: 目标配置文件路径。
/// - original_id: 原供应商 ID，新供应商为空值。
/// - provider_id: 保存后的供应商 ID。
/// - base_url: 供应商接口地址。
/// - api: 默认线协议。
/// - api_key: API Key。
/// - selected_models: 要保存的模型列表。
/// - set_default_model: 可选默认模型 ID。
/// - set_builtin_default_route: 是否切换默认启动路由。
/// - overrides: 单模型配置覆盖值。
///
/// 返回:
/// - 配置文件写入结果。
#[allow(clippy::too_many_arguments)]
pub fn save_local_provider_with_overrides(
    path: &Path,
    original_id: Option<&str>,
    provider_id: &str,
    base_url: &str,
    api: WireApi,
    api_key: Option<String>,
    selected_models: &[DiscoveredModel],
    set_default_model: Option<&str>,
    set_builtin_default_route: bool,
    overrides: &LocalProviderModelOverrides,
) -> Result<()> {
    let mut update = ConfigUpdate::open(path)?;
    let doc = &mut update.config;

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
        && ok != provider_id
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

    let requests = overrides
        .requests
        .clone()
        .or_else(|| preserved.as_ref().map(ProviderRequests::from_entry))
        .unwrap_or_default();
    let existing_cache = preserved.as_ref().and_then(|p| p.cache_retention);
    // 2. 【本地供应商】【保存模型高级配置】将历史根级上限迁移到对应模型条目，保留其他供应商的配置
    let previous_id = old_key.as_deref().unwrap_or(provider_id);
    let mut inherited_limits = HashMap::new();
    for (key, value) in &doc.context_limits {
        let Some((owner, model_id)) = key.split_once('/') else {
            continue;
        };
        if owner.eq_ignore_ascii_case(previous_id) || owner.eq_ignore_ascii_case(provider_id) {
            inherited_limits.insert(model_id.to_ascii_lowercase(), *value);
        }
    }
    doc.context_limits.retain(|key, _| {
        key.split_once('/').is_none_or(|(owner, _)| {
            !owner.eq_ignore_ascii_case(previous_id) && !owner.eq_ignore_ascii_case(provider_id)
        })
    });
    let mut model_entries = Vec::with_capacity(selected_models.len());
    for model in selected_models {
        let previous = preserved.as_ref().and_then(|p| {
            p.models
                .iter()
                .find(|m| m.id.eq_ignore_ascii_case(&model.id))
        });
        let old_limit = previous
            .and_then(|m| m.context_limit)
            .filter(|&v| v > 0)
            .or_else(|| {
                inherited_limits
                    .get(&model.id.to_ascii_lowercase())
                    .copied()
            });
        let limit = overrides
            .context_limits
            .get(&model.id.to_ascii_lowercase())
            .copied()
            .unwrap_or(old_limit)
            .filter(|&v| v > 0);
        let mut entry = model.to_file_entry(base_url, api, limit);
        // 3. 【本地供应商】【保留模型覆盖】显式指定的协议和地址即使与供应商相同也不随供应商变更
        entry.request = requests.model(&model.id);
        entry.api = model.api;
        entry.base_url = model
            .base_url
            .as_deref()
            .map(|v| v.trim().trim_end_matches('/'))
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        entry.name = entry.name.filter(|s| !s.is_empty());
        entry.cache_retention = overrides
            .cache_retention
            .get(&model.id.to_ascii_lowercase())
            .copied()
            .unwrap_or_else(|| previous.and_then(|m| m.cache_retention));
        if model.context_window == 0 {
            entry.context_window = Some(128_000);
        }
        if model.max_tokens == 0 {
            entry.max_tokens = Some(8_192);
        }
        model_entries.push(entry);
    }

    doc.providers.insert(
        provider_id.to_owned(),
        ProviderFileEntry {
            base_url: Some(base_url.to_owned()),
            api_key: api_key.filter(|k| !k.trim().is_empty()),
            api: Some(api),
            request: requests.provider,
            cache_retention: existing_cache,
            models: model_entries,
        },
    );

    if let Some(def_model) = set_default_model.filter(|s| !s.trim().is_empty()) {
        doc.default_provider = Some(provider_id.to_owned());
        doc.default_model = Some(def_model.to_owned());
    } else if doc.default_provider.is_none()
        && let Some(first_model) = selected_models.first()
    {
        // 首次接入（无历史默认配置）时自动落盘默认供应商与默认模型，确保重启后直接生效
        doc.default_provider = Some(provider_id.to_owned());
        doc.default_model = Some(first_model.id.clone());
    }
    if set_builtin_default_route && let Some(acp) = doc.acp.as_mut() {
        acp.default_backend = None;
        let normalized = acp.normalized();
        doc.acp = (!normalized.is_empty()).then_some(normalized);
    }

    update.save()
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
    let mut update = ConfigUpdate::open(path)?;
    let doc = &mut update.config;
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
    update.save()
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

/// 【本地供应商】【校验模型地址】检查独立模型地址是否为有效的 HTTP 服务地址。
///
/// 参数:
/// - raw: 待校验的地址文本。
///
/// 返回:
/// - 地址有效时返回 true。
pub fn valid_model_base_url(raw: &str) -> bool {
    let Some(rest) = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.starts_with('/')
        && !raw.contains(char::is_whitespace)
        && reqwest::Url::parse(raw).is_ok_and(|url| {
            url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.fragment().is_none()
                && url.query().is_none()
        })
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
    let supports_images =
        entry.input.is_empty() || entry.input.iter().any(|i| i.eq_ignore_ascii_case("image"));
    DiscoveredModel {
        name: entry.name.unwrap_or_else(|| entry.id.clone()),
        id: entry.id,
        api: entry.api,
        base_url: entry.base_url,
        context_window: entry.context_window.unwrap_or(128_000),
        max_tokens: entry.max_tokens.unwrap_or(8_192),
        reasoning: entry.reasoning || !entry.thinking_levels.is_empty(),
        thinking_levels: entry.thinking_levels,
        supports_images,
        cost: entry.cost,
        is_non_chat: false,
        selected: true,
    }
}

#[cfg(test)]
mod tests;
