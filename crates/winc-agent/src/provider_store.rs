//! 【Winc Agent】【本地供应商持久化存储】基于 `sai-core` 的 `ModelsFile` 提供面向 GUI 的
//! 供应商结构化查询、删除、默认模型/默认路由切换、API Key 脱敏展示与 Host 提取能力。

use std::path::Path;

use anyhow::{Context, Result};
use sai_core::kernel::ai::WireApi;
use sai_core::kernel::config_store::{
    ModelFileEntry, ModelsFile, ProviderFileEntry, parse_models_file_strict, read_models_file,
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
    } else if doc.default_provider.is_none()
        && let Some(first_model) = selected_models.first()
    {
        // 首次接入（无历史默认配置）时自动落盘默认供应商与默认模型，确保重启后直接生效
        doc.default_provider = Some(provider_id.to_owned());
        doc.default_model = Some(first_model.id.clone());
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

/// 【本地供应商】【原子化持久化写盘】自动创建缺失的父目录（无 `sai` 预装时也能独立初始化），
/// 先写同目录临时文件落盘并原子替换目标文件，最后严格回读校验确保 JSON 完整可解析。
///
/// 参数:
/// - `path`: 目标 `models.json` 绝对路径
/// - `doc`: 待写入的 `ModelsFile` 配置文档
///
/// 返回:
/// - 落盘并回读校验通过时返回 `Ok(())`
fn write_models_file(path: &Path, doc: &ModelsFile) -> Result<()> {
    // 1. 强制确保目标父目录存在（兼容仅安装 Winc、未初始化 sai-agent 目录的全新环境）
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("无法创建配置目录 {}", parent.display()))?;
    }

    // 2. 序列化配置并优先走同目录临时文件 + 落盘替换，避免半写损坏
    let json_text = serde_json::to_string_pretty(doc)?;
    let write_res = write_via_temp_file(path, json_text.as_bytes());
    if write_res.is_err() {
        std::fs::write(path, json_text.as_bytes())
            .with_context(|| format!("写入配置文件失败 {}", path.display()))?;
    }

    // 3. 回读并严格校验 JSON 结构，确保配置确实已落盘且可被内置内核正常加载
    parse_models_file_strict(path).map_err(|msg| anyhow::anyhow!(msg))?;
    Ok(())
}

/// 在目标文件同级目录创建唯一临时文件、刷盘并替换目标路径（失败时自动清理临时文件）。
fn write_via_temp_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("models.json");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp = parent.join(format!(".{stem}.tmp.{}.{nanos}", std::process::id()));

    let write_step = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_step {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(err) => {
            #[cfg(windows)]
            {
                if path.exists() {
                    let _ = std::fs::remove_file(path);
                    if std::fs::rename(&tmp, path).is_ok() {
                        return Ok(());
                    }
                }
            }
            let _ = std::fs::remove_file(&tmp);
            Err(err)
        }
    }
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

    #[test]
    fn creates_missing_parent_dirs_and_sets_first_provider_default_without_sai() {
        let base = std::env::temp_dir().join(format!(
            "winc-fresh-provider-store-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let nested_path = base.join("fresh-winc").join("sai-agent").join("models.json");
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
}
