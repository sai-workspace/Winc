//! 【Winc Agent】【模型图标标识推导与目录匹配】纯函数模块：负责从原始模型 ID、展示名、
//! 后端路由以及 `models.dev/api.json` 目录推导对应的 `models.dev` 图标标识。

use serde_json::Value;

/// 聚合中转/云托管平台清单：在 `models.dev/api.json` 反查时降低其权重，优先匹配模型原厂图标。
const RELAY_PROVIDERS: &[&str] = &[
    "openrouter",
    "aihubmix",
    "siliconflow",
    "siliconflow-cn",
    "togetherai",
    "fireworks-ai",
    "deepinfra",
    "novita-ai",
    "groq",
    "cerebras",
    "baseten",
    "cloudflare-ai-gateway",
    "cloudflare-workers-ai",
    "amazon-bedrock",
    "google-vertex",
    "google-vertex-anthropic",
    "azure",
    "azure-cognitive-services",
    "github-copilot",
    "huggingface",
    "chutes",
    "302ai",
    "aimlapi",
    "vercel",
    "abacus",
    "requesty",
    "zenmux",
];

/// 【模型图标】【构建查询键】规范化当前路由与模型上下文，生成稳定的内存/磁盘检索键。
///
/// 参数:
/// - `raw_model_id`: 原始模型 ID（如 `workbuddy/deepseek-v4.1-flash`）
/// - `display_name`: 界面展示名称（如 `DeepSeek V4.1 Flash 1017`）
/// - `backend_id`: 当前规范后端标识（如 `builtin`、`codex`、`claude`、`agy`）
///
/// 返回:
/// - 规范化后的查询键字符串
pub fn model_logo_query_key(raw_model_id: &str, display_name: &str, backend_id: &str) -> String {
    format!(
        "{}|{}|{}",
        backend_id.trim().to_ascii_lowercase(),
        raw_model_id.trim().to_ascii_lowercase(),
        display_name.trim().to_ascii_lowercase()
    )
}

/// 【模型图标】【推导候选图标标识】按「模型族优先 -> 供应商前缀 -> 外部后端兜底」顺序生成去重候选列表。
///
/// 参数:
/// - `raw_model_id`: 原始模型 ID
/// - `display_name`: 界面模型展示名称
/// - `backend_id`: 当前后端规范标识
///
/// 返回:
/// - 有序、去重的 `models.dev` 图标标识列表（首位优先级最高）
pub fn resolve_logo_candidates(
    raw_model_id: &str,
    display_name: &str,
    backend_id: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |id: &str| {
        let clean = sanitize_logo_id(id);
        if !clean.is_empty() && !out.iter().any(|existing| existing == &clean) {
            out.push(clean);
        }
    };

    // 1. 拆分可能存在的 `provider/vendor/model` 层级，提取模型核心段与供应商段
    let raw_trimmed = raw_model_id.trim();
    let segments: Vec<&str> = raw_trimmed
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let model_slug = segments.last().copied().unwrap_or(raw_trimmed);

    // 2. 优先按模型族推导原厂图标（经中转/自定义供应商代理时仍准确显示模型原厂徽标）
    if let Some(family_logo) = infer_logo_from_model_name(model_slug) {
        push(family_logo);
    }
    if let Some(family_logo) = infer_logo_from_model_name(display_name) {
        push(family_logo);
    }

    // 3. 按原始模型路径中的内层/外层供应商前缀映射
    if segments.len() >= 2 {
        for &seg in segments[..segments.len() - 1].iter().rev() {
            if let Some(mapped) = map_provider_alias(seg) {
                push(mapped);
            } else if !is_generic_provider_segment(seg) {
                push(seg);
            }
        }
    }

    // 4. 外部 ACP 后端最后兜底（当模型名仅展示 Auto 或未携带品牌特征时）
    match backend_id.trim().to_ascii_lowercase().as_str() {
        "codex" => push("openai"),
        "claude" | "claude-code" => push("anthropic"),
        "agy" | "antigravity" | "gemini" => push("google"),
        "qwen" | "qwen-code" => push("alibaba"),
        "opencode" => push("opencode"),
        _ => {}
    }

    out
}

/// 【模型图标】【推导供应商图标候选】根据供应商 ID、展示名与接口 Base URL 主机推导 `models.dev` 图标标识列表。
///
/// 参数:
/// - `provider_id`: 供应商配置 ID（如 `qwen`、`moonshot`、`ollama`、`my-ds`）
/// - `display_name`: 界面展示名称（如 `Qwen (DashScope)`、`DeepSeek`）
/// - `base_url`: 接口基础地址（用于自定义 ID 指向官方域名时自动识别原厂图标）
///
/// 返回:
/// - 有序、去重的 `models.dev` 图标标识列表
pub fn resolve_provider_logo_candidates(
    provider_id: &str,
    display_name: &str,
    base_url: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |id: &str| {
        let clean = sanitize_logo_id(id);
        if !clean.is_empty() && !out.iter().any(|existing| existing == &clean) {
            out.push(clean);
        }
    };

    // 1. 优先映射已知供应商 ID 别名，再尝试原始清洗 ID
    if let Some(mapped) = map_provider_alias(provider_id) {
        push(mapped);
    } else if !is_generic_provider_segment(provider_id) {
        push(provider_id);
    }

    // 2. 从接口 URL 主机名识别官方域名（如自定义 ID 指向 `api.deepseek.com` / `openrouter.ai`）
    if let Some(host_logo) = infer_logo_from_base_url(base_url) {
        push(host_logo);
    }

    // 3. 按展示名中携带的厂商/模型品牌词兜底
    if let Some(name_logo) = infer_logo_from_model_name(display_name) {
        push(name_logo);
    }

    out
}

/// 构建供应商图标稳定查询键（与模型查询键按前缀隔离）。
///
/// 参数:
/// - `provider_id`: 供应商配置 ID
/// - `base_url`: 接口基础地址
///
/// 返回:
/// - 规范化后的供应商查询键
pub fn provider_logo_query_key(provider_id: &str, base_url: &str) -> String {
    format!(
        "provider|{}|{}",
        provider_id.trim().to_ascii_lowercase(),
        extract_url_host(base_url).unwrap_or_default()
    )
}

/// 在 `models.dev/api.json` 目录中按模型 ID 与展示名反查最佳供应商图标 ID（原厂优先于聚合中转）。
///
/// 参数:
/// - `catalog`: 已解析的 `models.dev/api.json` JSON 根对象
/// - `raw_model_id`: 原始模型 ID
/// - `display_name`: 模型展示名称
///
/// 返回:
/// - 得分最高的 `models.dev` 供应商键名
pub(super) fn lookup_provider_in_catalog(
    catalog: &Value,
    raw_model_id: &str,
    display_name: &str,
) -> Option<String> {
    let providers = catalog.as_object()?;
    let target_slug = raw_model_id
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or(raw_model_id)
        .trim()
        .to_ascii_lowercase();
    let target_norm = normalize_match_token(&target_slug);
    let display_norm = normalize_match_token(display_name);
    if target_norm.is_empty() && display_norm.is_empty() {
        return None;
    }

    let mut best: Option<(i32, String)> = None;
    for (pid, pval) in providers {
        let Some(models) = pval.get("models").and_then(Value::as_object) else {
            continue;
        };
        let is_relay = RELAY_PROVIDERS.iter().any(|r| r.eq_ignore_ascii_case(pid));
        let provider_bonus = if is_relay { -30 } else { 20 };

        for (mkey, mval) in models {
            let mkey_l = mkey.to_ascii_lowercase();
            let mid_l = mval
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(mkey)
                .to_ascii_lowercase();
            let mname_norm = mval
                .get("name")
                .and_then(Value::as_str)
                .map(normalize_match_token)
                .unwrap_or_default();

            let mut score = 0;
            if !target_slug.is_empty() && (mkey_l == target_slug || mid_l == target_slug) {
                score = 120;
            } else if !target_norm.is_empty()
                && (normalize_match_token(&mkey_l) == target_norm
                    || normalize_match_token(&mid_l) == target_norm)
            {
                score = 105;
            } else if !display_norm.is_empty()
                && !mname_norm.is_empty()
                && mname_norm == display_norm
            {
                score = 100;
            } else if target_norm.len() >= 6
                && (normalize_match_token(&mid_l).starts_with(&target_norm)
                    || target_norm.starts_with(&normalize_match_token(&mid_l)))
            {
                let cand_len = normalize_match_token(&mid_l).len();
                if cand_len >= 6 {
                    score = 75;
                }
            }
            if score == 0 {
                continue;
            }
            let total = score + provider_bonus;
            if best.as_ref().is_none_or(|(bs, _)| total > *bs) {
                best = Some((total, sanitize_logo_id(pid)));
            }
        }
    }

    best.and_then(|(_, id)| (!id.is_empty()).then_some(id))
}

/// 清理图标标识为安全的路径文件名（仅保留小写 ASCII 字母、数字与短横线）。
pub(super) fn sanitize_logo_id(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

/// 归一化模型名比较键（仅保留小写字母与数字）。
pub(super) fn normalize_match_token(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// 根据模型名称或展示名推导对应的 `models.dev` 原厂图标标识。
fn infer_logo_from_model_name(input: &str) -> Option<&'static str> {
    let lower = input.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }

    if lower.contains("deepseek") {
        return Some("deepseek");
    }
    if lower.contains("claude") {
        return Some("anthropic");
    }
    if lower.contains("gemini")
        || lower.contains("gemma")
        || lower.contains("imagen")
        || has_token(&lower, "palm")
    {
        return Some("google");
    }
    if lower.contains("gpt")
        || lower.contains("chatgpt")
        || lower.contains("codex")
        || lower.contains("dall-e")
        || has_openai_o_series(&lower)
    {
        return Some("openai");
    }
    if lower.contains("qwen")
        || has_token(&lower, "qwq")
        || has_token(&lower, "qvq")
        || lower.contains("wanx")
    {
        return Some("alibaba");
    }
    if lower.contains("glm") || lower.contains("chatglm") || lower.contains("codegeex") {
        return Some("zhipuai");
    }
    if lower.contains("kimi") || lower.contains("moonshot") {
        return Some("moonshotai");
    }
    if lower.contains("minimax") || has_token(&lower, "abab") {
        return Some("minimax");
    }
    if lower.contains("grok") {
        return Some("xai");
    }
    if lower.contains("mistral")
        || lower.contains("mixtral")
        || lower.contains("codestral")
        || lower.contains("devstral")
        || lower.contains("pixtral")
        || lower.contains("ministral")
        || lower.contains("magistral")
    {
        return Some("mistral");
    }
    if lower.contains("llama") {
        return Some("meta");
    }
    if lower.contains("doubao") || lower.contains("bytedance") || has_token(&lower, "seed") {
        return Some("volcengine");
    }
    if lower.contains("mimo") || lower.contains("xiaomi") {
        return Some("xiaomi");
    }
    if lower.contains("stepfun") || lower.starts_with("step-") || lower.contains("/step-") {
        return Some("stepfun");
    }
    if lower.contains("cohere") || lower.starts_with("command-") || lower.contains("command-r") {
        return Some("cohere");
    }
    if lower.contains("perplexity") || has_token(&lower, "sonar") {
        return Some("perplexity");
    }
    if lower.contains("nemotron") || lower.contains("nvidia") {
        return Some("nvidia");
    }
    if lower.contains("hunyuan") {
        return Some("tencent-tokenhub");
    }
    if lower.contains("mercury") && (lower.contains("coder") || lower.contains("inception")) {
        return Some("inception");
    }
    if lower.contains("trinity") || lower.contains("arcee") {
        return Some("arcee");
    }
    if lower.contains("bailing") {
        return Some("bailing");
    }
    if lower.starts_with("nova-") || lower.contains("amazon") {
        return Some("amazon-bedrock");
    }
    if lower.starts_with("phi-") || lower.starts_with("phi3") || lower.starts_with("phi4") {
        return Some("azure");
    }
    None
}

/// 将常见本地/第三方供应商别名映射到 `models.dev` 对应的规范图标标识。
fn map_provider_alias(segment: &str) -> Option<&'static str> {
    match segment.trim().to_ascii_lowercase().as_str() {
        "ollama" | "ollama-local" => Some("ollama-cloud"),
        "lmstudio" | "lm-studio" => Some("lmstudio"),
        "together" | "together-ai" | "togetherai" => Some("togetherai"),
        "fireworks" | "fireworks-ai" => Some("fireworks-ai"),
        "novita" | "novita-ai" => Some("novita-ai"),
        "zhipu" | "zhipuai" | "bigmodel" | "glm" => Some("zhipuai"),
        "moonshot" | "moonshotai" | "kimi" => Some("moonshotai"),
        "dashscope" | "bailian" | "aliyun" | "alibaba" | "qwen" => Some("alibaba"),
        "ark" | "volc" | "volcengine" | "doubao" | "bytedance" => Some("volcengine"),
        "bedrock" | "aws" | "amazon" | "amazon-bedrock" => Some("amazon-bedrock"),
        "vertex" | "google-vertex" => Some("google-vertex"),
        "gemini" | "google" | "google-ai" => Some("google"),
        "claude" | "anthropic" => Some("anthropic"),
        "openai" => Some("openai"),
        "deepseek" => Some("deepseek"),
        "minimax" => Some("minimax"),
        "xai" | "grok" => Some("xai"),
        "mistral" | "mistralai" => Some("mistral"),
        "meta" | "meta-llama" => Some("meta"),
        "github" | "copilot" | "github-copilot" => Some("github-copilot"),
        "siliconflow" => Some("siliconflow"),
        "openrouter" => Some("openrouter"),
        "aihubmix" => Some("aihubmix"),
        "stepfun" => Some("stepfun"),
        "xiaomi" => Some("xiaomi"),
        _ => None,
    }
}

/// 过滤明显属于本地占位或无意义前缀的供应商名称，避免无谓的 404 请求。
fn is_generic_provider_segment(segment: &str) -> bool {
    matches!(
        segment.trim().to_ascii_lowercase().as_str(),
        "" | "local" | "custom" | "default" | "builtin" | "proxy" | "relay" | "api" | "v1"
    )
}

/// 从接口 Base URL 提取小写主机名（去除协议、端口与路径）。
fn extract_url_host(base_url: &str) -> Option<String> {
    let trimmed = base_url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    let host_port = rest.split('/').next().unwrap_or("");
    let host = host_port.split(':').next().unwrap_or("").trim();
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}

/// 根据接口域名特征推导官方或主流中转平台的 `models.dev` 图标标识。
fn infer_logo_from_base_url(base_url: &str) -> Option<&'static str> {
    let host = extract_url_host(base_url)?;
    let rules: &[(&str, &str)] = &[
        ("openai.com", "openai"),
        ("anthropic.com", "anthropic"),
        ("googleapis.com", "google"),
        ("deepseek.com", "deepseek"),
        ("x.ai", "xai"),
        ("moonshot.cn", "moonshotai"),
        ("moonshot.ai", "moonshotai"),
        ("bigmodel.cn", "zhipuai"),
        ("z.ai", "zhipuai"),
        ("minimax.chat", "minimax"),
        ("minimaxi.com", "minimax"),
        ("aliyuncs.com", "alibaba"),
        ("volces.com", "volcengine"),
        ("bytepluses.com", "byteplus"),
        ("openrouter.ai", "openrouter"),
        ("siliconflow.cn", "siliconflow"),
        ("siliconflow.com", "siliconflow"),
        ("aihubmix.com", "aihubmix"),
        ("together.xyz", "togetherai"),
        ("groq.com", "groq"),
        ("mistral.ai", "mistral"),
        ("fireworks.ai", "fireworks-ai"),
        ("deepinfra.com", "deepinfra"),
        ("cerebras.ai", "cerebras"),
        ("novita.ai", "novita-ai"),
        ("perplexity.ai", "perplexity"),
        ("cohere.com", "cohere"),
        ("huggingface.co", "huggingface"),
        ("nvidia.com", "nvidia"),
        ("stepfun.com", "stepfun"),
        ("xiaomi.com", "xiaomi"),
    ];
    rules
        .iter()
        .find_map(|&(suffix, logo)| (host == suffix || host.ends_with(&format!(".{suffix}"))).then_some(logo))
}

/// 检测 OpenAI `o1` / `o3` / `o4` 推理系列词边界，防止误匹配 `foo1` 或 `pro3`。
fn has_openai_o_series(lower: &str) -> bool {
    ["o1", "o3", "o4"].iter().any(|p| has_token(lower, p))
}

/// 检查 `lower` 中是否包含以非字母数字分隔的完整词元 `token`。
fn has_token(lower: &str, token: &str) -> bool {
    let bytes = lower.as_bytes();
    let tlen = token.len();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find(token) {
        let start = pos + rel;
        let end = start + tlen;
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        pos = start + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_model_family_before_relay_provider() {
        let cands = resolve_logo_candidates(
            "workbuddy/deepseek-v4.1-flash",
            "DeepSeek V4.1 Flash 1017",
            "builtin",
        );
        assert_eq!(cands.first().map(String::as_str), Some("deepseek"));
        assert!(cands.iter().any(|c| c == "workbuddy"));

        let or_claude = resolve_logo_candidates(
            "openrouter/anthropic/claude-sonnet-4-5",
            "Claude Sonnet 4.5",
            "builtin",
        );
        assert_eq!(or_claude[0], "anthropic");
        assert!(or_claude.contains(&"openrouter".to_owned()));
    }

    #[test]
    fn resolves_openai_o_series_with_word_boundaries() {
        let o3 = resolve_logo_candidates("custom/o3-mini", "o3-mini", "builtin");
        assert_eq!(o3.first().map(String::as_str), Some("openai"));

        // 含子串 o3 但并非词边界的模型名不得误判为 OpenAI
        let false_pos = resolve_logo_candidates("custom/mypro3-chat", "MyPro3 Chat", "builtin");
        assert!(!false_pos.iter().any(|c| c == "openai"));
    }

    #[test]
    fn resolves_acp_backend_fallback_when_model_name_is_generic() {
        let codex = resolve_logo_candidates("auto", "Auto", "codex");
        assert_eq!(codex, vec!["openai".to_owned()]);

        let claude = resolve_logo_candidates("", "未选择模型", "claude");
        assert_eq!(claude, vec!["anthropic".to_owned()]);
    }

    #[test]
    fn catalog_lookup_prefers_official_provider_over_relay() {
        let catalog = serde_json::json!({
            "openrouter": {
                "models": {
                    "deepseek-flash": {
                        "id": "deepseek-flash",
                        "name": "DeepSeek V4.1 Flash 1017"
                    }
                }
            },
            "deepseek": {
                "models": {
                    "deepseek-flash": {
                        "id": "deepseek-flash",
                        "name": "DeepSeek V4.1 Flash 1017"
                    }
                }
            }
        });
        let matched = lookup_provider_in_catalog(
            &catalog,
            "proxy/deepseek-flash",
            "DeepSeek V4.1 Flash 1017",
        );
        assert_eq!(matched.as_deref(), Some("deepseek"));
    }

    #[test]
    fn resolves_provider_presets_and_custom_url_hosts() {
        assert_eq!(
            resolve_provider_logo_candidates("qwen", "Qwen (DashScope)", "https://dashscope.aliyuncs.com/compatible-mode/v1")[0],
            "alibaba"
        );
        assert_eq!(
            resolve_provider_logo_candidates("ollama", "Ollama", "http://localhost:11434/v1")[0],
            "ollama-cloud"
        );
        let custom_ds = resolve_provider_logo_candidates("my-corp-key", "自建通道", "https://api.deepseek.com/v1");
        assert!(custom_ds.contains(&"deepseek".to_owned()));
    }
}
