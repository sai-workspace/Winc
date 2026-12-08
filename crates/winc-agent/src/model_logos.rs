//! 【Winc Agent】【模型图标元数据获取与缓存】基于 `models.dev` 公开模型目录与矢量图标库
//! (`https://models.dev/logos/{provider}.svg`)，提供本地磁盘缓存、异步 SVG 下载以及
//! `models.dev/api.json` 目录反查能力。

mod resolve;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::OnceCell;

use resolve::{lookup_provider_in_catalog, normalize_match_token, sanitize_logo_id};
pub use resolve::{
    model_logo_query_key, provider_logo_query_key, resolve_logo_candidates,
    resolve_provider_logo_candidates,
};

/// `models.dev` 矢量图标下载地址前缀。
const MODELS_DEV_LOGO_BASE: &str = "https://models.dev/logos";
/// `models.dev` 完整模型元数据目录地址（仅当静态候选图标均未命中时惰性拉取）。
const MODELS_DEV_CATALOG_URL: &str = "https://models.dev/api.json";
/// 单张 SVG 图标拉取超时（避免慢网或离线环境拖累后台任务）。
const LOGO_FETCH_TIMEOUT: Duration = Duration::from_secs(4);
/// 完整目录拉取超时。
const CATALOG_FETCH_TIMEOUT: Duration = Duration::from_secs(6);
/// 单张 SVG 图标安全体积上限（128 KiB，正常图标仅 0.3~8 KiB）。
const MAX_SVG_BYTES: usize = 128 * 1024;
/// 本地磁盘缓存子目录名称。
const LOGO_CACHE_SUBDIR: &str = "model-logos";
/// 动态目录解析别名缓存子目录名称。
const ALIAS_CACHE_SUBDIR: &str = "aliases";
/// `models.dev` 对未知供应商返回的默认三星占位 SVG 路径特征（须识别并拒收，避免污染缓存或阻断回退）。
const MODELS_DEV_DEFAULT_PLACEHOLDER_MARKER: &str = "M9.8132 15.9038L9 18.75L8.1868 15.9038";

/// 进程级共享 HTTP 客户端。
static LOGO_HTTP_CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
/// 进程级 `models.dev/api.json` 目录缓存（单次拉取供全会话复用）。
static MODELS_DEV_CATALOG: OnceCell<Option<Value>> = OnceCell::const_new();

/// 模型图标获取结果（已校验为有效 `<svg` 文本）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelLogoFetchResult {
    /// 命中的 `models.dev` 图标标识（如 `"deepseek"`、`"openai"`、`"anthropic"`）
    pub logo_id: String,
    /// 原始 SVG XML 文本
    pub svg: String,
}

/// 【模型图标】【读取本地磁盘缓存】仅执行轻量本地文件读取，不发起任何网络请求。
///
/// 参数:
/// - `raw_model_id`: 原始模型 ID
/// - `display_name`: 界面展示名称
/// - `backend_id`: 当前规范后端标识
///
/// 返回:
/// - 本地缓存命中且 SVG 合法时返回 `Some(ModelLogoFetchResult)`，否则返回 `None`
pub fn load_cached_logo_for_model(
    raw_model_id: &str,
    display_name: &str,
    backend_id: &str,
) -> Option<ModelLogoFetchResult> {
    let dir = logo_cache_dir()?;
    load_cached_logo_in_dir(&dir, raw_model_id, display_name, backend_id)
}

/// 【模型图标】【读取供应商本地缓存】按候选列表检查本地磁盘缓存，不发起网络请求。
///
/// 参数:
/// - `provider_id`: 供应商配置 ID
/// - `display_name`: 供应商展示名称
/// - `base_url`: 接口基础地址
///
/// 返回:
/// - 缓存命中有效非占位 SVG 时返回 `Some(ModelLogoFetchResult)`
pub fn load_cached_logo_for_provider(
    provider_id: &str,
    display_name: &str,
    base_url: &str,
) -> Option<ModelLogoFetchResult> {
    let dir = logo_cache_dir()?;
    let candidates = resolve_provider_logo_candidates(provider_id, display_name, base_url);
    for logo_id in &candidates {
        if let Some(svg) = read_cached_svg(&dir, logo_id) {
            return Some(ModelLogoFetchResult {
                logo_id: logo_id.clone(),
                svg,
            });
        }
    }
    None
}

/// 【模型图标】【异步获取供应商图标】按供应商候选顺序查缓存或下载 `models.dev` 真实厂商 SVG（拒绝默认占位图）。
///
/// 参数:
/// - `provider_id`: 供应商配置 ID
/// - `display_name`: 供应商展示名称
/// - `base_url`: 接口基础地址
///
/// 返回:
/// - 成功获取真实厂商图标时返回 `Some(ModelLogoFetchResult)`，无收录或离线时返回 `None`
pub async fn fetch_provider_logo_svg(
    provider_id: &str,
    display_name: &str,
    base_url: &str,
) -> Option<ModelLogoFetchResult> {
    let cache_dir = logo_cache_dir();
    let candidates = resolve_provider_logo_candidates(provider_id, display_name, base_url);
    if candidates.is_empty() {
        return None;
    }

    // 1. 优先命中本地磁盘缓存
    if let Some(ref dir) = cache_dir {
        for logo_id in &candidates {
            if let Some(svg) = read_cached_svg(dir, logo_id) {
                return Some(ModelLogoFetchResult {
                    logo_id: logo_id.clone(),
                    svg,
                });
            }
        }
    }

    // 2. 依次尝试从 models.dev 拉取真实 SVG（自动剔除默认三星占位图）
    let client = shared_http_client()?;
    for logo_id in &candidates {
        if let Some(svg) = download_logo_svg(client, logo_id).await {
            if let Some(ref dir) = cache_dir {
                let _ = write_cached_svg(dir, logo_id, &svg);
            }
            return Some(ModelLogoFetchResult {
                logo_id: logo_id.clone(),
                svg,
            });
        }
    }
    None
}

/// 【模型图标】【异步获取并缓存】依次尝试本地缓存、静态候选直连下载及 `models.dev/api.json` 目录反查。
///
/// 参数:
/// - `raw_model_id`: 原始模型 ID
/// - `display_name`: 界面展示名称
/// - `backend_id`: 当前规范后端标识
///
/// 返回:
/// - 成功获取有效 SVG 图标时返回 `Some(ModelLogoFetchResult)`，离线或未收录时返回 `None`
pub async fn fetch_model_logo_svg(
    raw_model_id: &str,
    display_name: &str,
    backend_id: &str,
) -> Option<ModelLogoFetchResult> {
    let cache_dir = logo_cache_dir();

    // 1. 优先命中本地磁盘缓存（含历史动态目录映射别名），零网络开销
    if let Some(ref dir) = cache_dir
        && let Some(hit) = load_cached_logo_in_dir(dir, raw_model_id, display_name, backend_id)
    {
        return Some(hit);
    }

    let client = shared_http_client()?;

    // 2. 按优先级依次请求静态候选 `https://models.dev/logos/{id}.svg`
    let candidates = resolve_logo_candidates(raw_model_id, display_name, backend_id);
    for logo_id in &candidates {
        if let Some(svg) = download_logo_svg(client, logo_id).await {
            if let Some(ref dir) = cache_dir {
                let _ = write_cached_svg(dir, logo_id, &svg);
            }
            return Some(ModelLogoFetchResult {
                logo_id: logo_id.clone(),
                svg,
            });
        }
    }

    // 3. 静态候选均未命中时，查询进程级缓存的 `models.dev/api.json` 目录反查官方供应商 ID
    let catalog = get_models_dev_catalog(client).await?;
    let provider_id = lookup_provider_in_catalog(catalog, raw_model_id, display_name)?;
    if candidates.iter().any(|c| c == &provider_id) {
        return None;
    }
    if let Some(ref dir) = cache_dir
        && let Some(svg) = read_cached_svg(dir, &provider_id)
    {
        let _ = write_model_alias(dir, raw_model_id, display_name, &provider_id);
        return Some(ModelLogoFetchResult {
            logo_id: provider_id,
            svg,
        });
    }

    let svg = download_logo_svg(client, &provider_id).await?;
    if let Some(ref dir) = cache_dir {
        let _ = write_cached_svg(dir, &provider_id, &svg);
        let _ = write_model_alias(dir, raw_model_id, display_name, &provider_id);
    }
    Some(ModelLogoFetchResult {
        logo_id: provider_id,
        svg,
    })
}

/// 校验文本是否为可安全渲染的真实 `<svg` 图标文档（排除 `models.dev` 未知供应商默认三星占位图）。
///
/// 参数:
/// - `text`: 待校验文本
///
/// 返回:
/// - 包含有效 `<svg` 根标签、非默认占位图且体积在安全上限内返回 `true`
pub fn is_valid_svg_document(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_SVG_BYTES {
        return false;
    }
    if trimmed.contains(MODELS_DEV_DEFAULT_PLACEHOLDER_MARKER) {
        return false;
    }
    let lowered_head: String = trimmed
        .chars()
        .take(256)
        .collect::<String>()
        .to_ascii_lowercase();
    lowered_head.contains("<svg") && trimmed.contains("</svg>")
}

/// 在指定缓存目录内尝试读取候选图标或动态别名缓存。
fn load_cached_logo_in_dir(
    dir: &Path,
    raw_model_id: &str,
    display_name: &str,
    backend_id: &str,
) -> Option<ModelLogoFetchResult> {
    // 1. 优先命中静态候选图标文件
    let candidates = resolve_logo_candidates(raw_model_id, display_name, backend_id);
    for logo_id in &candidates {
        if let Some(svg) = read_cached_svg(dir, logo_id) {
            return Some(ModelLogoFetchResult {
                logo_id: logo_id.clone(),
                svg,
            });
        }
    }
    // 2. 再检查曾由 `models.dev/api.json` 反查并落盘的模型别名
    if let Some(alias_id) = read_model_alias(dir, raw_model_id, display_name)
        && let Some(svg) = read_cached_svg(dir, &alias_id)
    {
        return Some(ModelLogoFetchResult {
            logo_id: alias_id,
            svg,
        });
    }
    None
}

/// 返回本地模型图标缓存根目录（与 `sai-core` 缓存根同级）。
fn logo_cache_dir() -> Option<PathBuf> {
    let clip_dir = sai_core::paths::clip_cache_dir()?;
    let root = clip_dir.parent().unwrap_or(&clip_dir);
    Some(root.join(LOGO_CACHE_SUBDIR))
}

/// 获取惰性初始化的共享 HTTP 客户端。
fn shared_http_client() -> Option<&'static reqwest::Client> {
    LOGO_HTTP_CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .user_agent("winc-agent-logo-loader/1.0")
                .timeout(CATALOG_FETCH_TIMEOUT)
                .build()
                .ok()
        })
        .as_ref()
}

/// 从 `models.dev/logos/{logo_id}.svg` 下载单张 SVG 图标并做内容校验。
async fn download_logo_svg(client: &reqwest::Client, logo_id: &str) -> Option<String> {
    let clean = sanitize_logo_id(logo_id);
    if clean.is_empty() {
        return None;
    }
    let url = format!("{MODELS_DEV_LOGO_BASE}/{clean}.svg");
    let resp = client
        .get(&url)
        .timeout(LOGO_FETCH_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.text().await.ok()?;
    if is_valid_svg_document(&body) {
        Some(body)
    } else {
        None
    }
}

/// 拉取并进程级缓存 `https://models.dev/api.json` 元数据目录。
async fn get_models_dev_catalog(client: &reqwest::Client) -> Option<&'static Value> {
    MODELS_DEV_CATALOG
        .get_or_init(|| async {
            let resp = client
                .get(MODELS_DEV_CATALOG_URL)
                .timeout(CATALOG_FETCH_TIMEOUT)
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            resp.json::<Value>().await.ok()
        })
        .await
        .as_ref()
}

/// 读取指定 `logo_id` 的本地磁盘 SVG 缓存。
fn read_cached_svg(dir: &Path, logo_id: &str) -> Option<String> {
    let clean = sanitize_logo_id(logo_id);
    if clean.is_empty() {
        return None;
    }
    let path = dir.join(format!("{clean}.svg"));
    let text = fs::read_to_string(path).ok()?;
    is_valid_svg_document(&text).then_some(text)
}

/// 将验证过的 SVG 图标原子写入本地磁盘缓存。
fn write_cached_svg(dir: &Path, logo_id: &str, svg: &str) -> std::io::Result<()> {
    let clean = sanitize_logo_id(logo_id);
    if clean.is_empty() || !is_valid_svg_document(svg) {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    let target = dir.join(format!("{clean}.svg"));
    let tmp = dir.join(format!(".{clean}.svg.tmp"));
    fs::write(&tmp, svg)?;
    let _ = fs::rename(&tmp, &target).or_else(|_| fs::write(&target, svg));
    let _ = fs::remove_file(&tmp);
    Ok(())
}

/// 为动态目录命中的模型生成稳定短文件名键。
fn alias_file_key(raw_model_id: &str, display_name: &str) -> Option<String> {
    let slug = raw_model_id
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or(raw_model_id)
        .trim();
    let base = if slug.is_empty() { display_name } else { slug };
    let norm = normalize_match_token(base);
    if norm.is_empty() {
        return None;
    }
    let capped: String = norm.chars().take(64).collect();
    Some(capped)
}

/// 读取曾通过 `models.dev/api.json` 反查并落盘的 `模型 -> 图标 ID` 别名。
fn read_model_alias(dir: &Path, raw_model_id: &str, display_name: &str) -> Option<String> {
    let key = alias_file_key(raw_model_id, display_name)?;
    let path = dir.join(ALIAS_CACHE_SUBDIR).join(format!("{key}.txt"));
    let raw = fs::read_to_string(path).ok()?;
    let clean = sanitize_logo_id(&raw);
    (!clean.is_empty()).then_some(clean)
}

/// 持久化动态反查命中的 `模型 -> 图标 ID` 映射，避免下次重启重复拉取目录。
fn write_model_alias(
    dir: &Path,
    raw_model_id: &str,
    display_name: &str,
    logo_id: &str,
) -> std::io::Result<()> {
    let Some(key) = alias_file_key(raw_model_id, display_name) else {
        return Ok(());
    };
    let clean = sanitize_logo_id(logo_id);
    if clean.is_empty() {
        return Ok(());
    }
    let alias_dir = dir.join(ALIAS_CACHE_SUBDIR);
    fs::create_dir_all(&alias_dir)?;
    fs::write(alias_dir.join(format!("{key}.txt")), clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_cache_reads_svg_and_dynamic_aliases() {
        let tmp = std::env::temp_dir().join(format!("winc-model-logo-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let svg = r#"<svg viewBox="0 0 40 40" xmlns="http://www.w3.org/2000/svg"><circle cx="20" cy="20" r="10" fill="currentColor"/></svg>"#;
        write_cached_svg(&tmp, "deepseek", svg).unwrap();
        write_model_alias(&tmp, "relay/mystery-v9", "Mystery V9", "deepseek").unwrap();

        let direct = load_cached_logo_in_dir(&tmp, "deepseek-v4", "DeepSeek V4", "builtin")
            .expect("静态候选命中本地缓存");
        assert_eq!(direct.logo_id, "deepseek");
        assert_eq!(direct.svg, svg);

        let via_alias = load_cached_logo_in_dir(&tmp, "relay/mystery-v9", "Mystery V9", "builtin")
            .expect("动态别名命中本地缓存");
        assert_eq!(via_alias.logo_id, "deepseek");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn rejects_models_dev_default_sparkle_placeholder_svg() {
        let placeholder = r#"<svg viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg"><path d="M9.8132 15.9038L9 18.75L8.1868 15.9038Z" stroke="currentColor"/></svg>"#;
        assert!(!is_valid_svg_document(placeholder));
    }
}
