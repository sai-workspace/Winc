//! 【Winc Agent】【供应商编辑器智能粘贴解析】参考 Magpie `curlOf` 能力：
//! 当用户在地址或 API Key 输入框粘贴示例 `curl` 命令时，自动提取规范化基础地址、
//! 接口协议、API Key 与可选模型 ID，省去逐字段拆填的繁琐步骤。

use winc_agent::kernel::discovery::{ProtocolChoice, normalize_base_url};

/// 从 `curl` 命令解析出的供应商字段草稿。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedCurlSnippet {
    /// 剥离具体动作路径并规范化后的接口基础地址。
    pub(crate) base_url: String,
    /// 从端点路径或认证头推断出的线协议（无法确定时为 `None`）。
    pub(crate) protocol: Option<ProtocolChoice>,
    /// 从 `Authorization: Bearer` 或 `x-api-key` 提取的密钥。
    pub(crate) api_key: Option<String>,
    /// 从 `-d` / `--data` JSON 请求体提取的模型 ID。
    pub(crate) model: Option<String>,
}

/// 【供应商编辑器】【解析 curl 命令】检测输入文本是否为 `curl` 请求并提取地址、协议、密钥与模型。
///
/// 参数:
/// - `raw`: 剪贴板粘贴文本
///
/// 返回:
/// - 命中有效 `curl` 命令且包含 `http(s)://` 地址时返回 `Some(ParsedCurlSnippet)`，否则返回 `None`
pub(crate) fn parse_curl_snippet(raw: &str) -> Option<ParsedCurlSnippet> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. 仅处理以 `curl` 开头的命令片段，避免干扰常规 URL 或 API Key 粘贴
    let tokens = shell_split(trimmed);
    let first = tokens.first()?.as_str();
    if !first.eq_ignore_ascii_case("curl") {
        return None;
    }

    // 2. 顺序扫描命令行参数，收集 URL、请求头与请求体 JSON
    let mut url: Option<String> = None;
    let mut api_key: Option<String> = None;
    let mut protocol: Option<ProtocolChoice> = None;
    let mut model: Option<String> = None;

    let mut i = 1usize;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        match tok {
            "-H" | "--header" => {
                if let Some(hdr) = tokens.get(i + 1) {
                    inspect_header(hdr, &mut api_key, &mut protocol);
                }
                i += 2;
                continue;
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--json" => {
                if let Some(body) = tokens.get(i + 1)
                    && model.is_none()
                {
                    model = extract_json_model(body);
                }
                i += 2;
                continue;
            }
            "--url" => {
                if let Some(u) = tokens.get(i + 1)
                    && is_http_url(u)
                {
                    url = Some(u.clone());
                }
                i += 2;
                continue;
            }
            "-X" | "--request" | "-u" | "--user" | "-A" | "--user-agent" => {
                i += 2;
                continue;
            }
            _ => {}
        }

        if let Some(hdr) = tok.strip_prefix("--header=") {
            inspect_header(hdr, &mut api_key, &mut protocol);
        } else if let Some(body) = tok
            .strip_prefix("--data=")
            .or_else(|| tok.strip_prefix("--data-raw="))
            .or_else(|| tok.strip_prefix("--json="))
        {
            if model.is_none() {
                model = extract_json_model(body);
            }
        } else if let Some(u) = tok.strip_prefix("--url=") {
            if is_http_url(u) {
                url = Some(u.to_owned());
            }
        } else if url.is_none() && is_http_url(tok) {
            url = Some(tok.to_owned());
        }
        i += 1;
    }

    let raw_url = url?;
    let (base_url, url_proto, url_model) = strip_endpoint_suffix(&raw_url);
    let final_proto = url_proto.or(protocol);
    let final_model = model.or(url_model);

    Some(ParsedCurlSnippet {
        base_url: normalize_base_url(&base_url),
        protocol: final_proto,
        api_key,
        model: final_model,
    })
}

/// 检查 HTTP 请求头字符串，提取 Bearer / `x-api-key` 密钥并辅助判断 Anthropic 协议。
fn inspect_header(hdr: &str, api_key: &mut Option<String>, protocol: &mut Option<ProtocolChoice>) {
    let Some((name, val)) = hdr.split_once(':') else {
        return;
    };
    let k = name.trim().to_ascii_lowercase();
    let v = val.trim();
    if k == "authorization" {
        if let Some(bearer) = v
            .strip_prefix("Bearer ")
            .or_else(|| v.strip_prefix("bearer "))
        {
            let key = bearer.trim();
            if !key.is_empty() && !is_placeholder_key(key) {
                *api_key = Some(key.to_owned());
            }
        }
    } else if k == "x-api-key" {
        if !v.is_empty() && !is_placeholder_key(v) {
            *api_key = Some(v.to_owned());
        }
        if protocol.is_none() {
            *protocol = Some(ProtocolChoice::AnthropicMessages);
        }
    } else if k == "anthropic-version" && protocol.is_none() {
        *protocol = Some(ProtocolChoice::AnthropicMessages);
    } else if k == "x-goog-api-key" {
        if !v.is_empty() && !is_placeholder_key(v) {
            *api_key = Some(v.to_owned());
        }
        if protocol.is_none() {
            *protocol = Some(ProtocolChoice::GoogleGenerativeAi);
        }
    }
}

/// 剥离具体调用端点后缀并返回 `(基础地址, 推断协议, 路径中的 Gemini 模型名)`。
fn strip_endpoint_suffix(raw_url: &str) -> (String, Option<ProtocolChoice>, Option<String>) {
    let without_query = raw_url.split('?').next().unwrap_or(raw_url).trim_end_matches('/');

    // 1. Gemini `.../models/<id>:generateContent` 或 `:streamGenerateContent`
    if let Some(pos) = without_query.find("/models/") {
        let rest = &without_query[pos + "/models/".len()..];
        if rest.contains(":generateContent") || rest.contains(":streamGenerateContent") {
            let model = rest.split(':').next().map(str::trim).filter(|s| !s.is_empty());
            return (
                without_query[..pos].to_owned(),
                Some(ProtocolChoice::GoogleGenerativeAi),
                model.map(str::to_owned),
            );
        }
    }

    // 2. OpenAI / Anthropic 标准动作路径
    for (suffix, proto) in [
        ("/chat/completions", Some(ProtocolChoice::OpenAiCompletions)),
        ("/responses", Some(ProtocolChoice::OpenAiResponses)),
        ("/v1/messages", Some(ProtocolChoice::AnthropicMessages)),
        ("/messages", Some(ProtocolChoice::AnthropicMessages)),
        ("/models", None),
    ] {
        if let Some(stripped) = without_query.strip_suffix(suffix) {
            return (stripped.to_owned(), proto, None);
        }
    }

    (without_query.to_owned(), None, None)
}

/// 从 JSON 请求体中解析顶层 `"model"` 字段。
fn extract_json_model(body: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
    let m = parsed.get("model")?.as_str()?.trim();
    (!m.is_empty()).then(|| m.to_owned())
}

/// 过滤文档示例中的无意义占位符密钥，保留真实密钥与 `$ENV_VAR` 环境变量写法。
fn is_placeholder_key(val: &str) -> bool {
    let low = val.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "your_api_key" | "your-api-key" | "<api_key>" | "<your-api-key>" | "sk-..." | "xxx"
    )
}

fn is_http_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

/// 轻量化 Shell 分词器：支持单双引号与反斜杠续行（`\\\n`）。
fn shell_split(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            Some('"') => {
                if ch == '"' {
                    quote = None;
                } else if ch == '\\' {
                    if let Some(&next) = chars.peek()
                        && matches!(next, '"' | '\\' | '$' | '`' | '\n')
                    {
                        chars.next();
                        if next != '\n' {
                            cur.push(next);
                        }
                    } else {
                        cur.push(ch);
                    }
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch == '\\' {
                    if let Some(&next) = chars.peek() {
                        chars.next();
                        if next == '\r' && chars.peek() == Some(&'\n') {
                            chars.next();
                        } else if next != '\n' {
                            cur.push(next);
                        }
                    }
                } else if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                } else if ch.is_whitespace() {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(ch);
                }
            }
            Some(_) => unreachable!(),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openai_chat_curl_command() {
        let cmd = r#"curl https://api.deepseek.com/v1/chat/completions \
          -H "Content-Type: application/json" \
          -H "Authorization: Bearer sk-live-9988" \
          -d '{"model": "deepseek-chat", "messages": []}'"#;
        let parsed = parse_curl_snippet(cmd).expect("应成功解析 curl 命令");
        assert_eq!(parsed.base_url, "https://api.deepseek.com/v1");
        assert_eq!(parsed.protocol, Some(ProtocolChoice::OpenAiCompletions));
        assert_eq!(parsed.api_key.as_deref(), Some("sk-live-9988"));
        assert_eq!(parsed.model.as_deref(), Some("deepseek-chat"));
    }

    #[test]
    fn parses_anthropic_messages_curl_command() {
        let cmd = r#"curl -X POST https://relay.example.com/v1/messages -H 'x-api-key: $ANTHROPIC_API_KEY' -d '{"model":"claude-sonnet-4-5"}'"#;
        let parsed = parse_curl_snippet(cmd).expect("应成功解析 Anthropic curl");
        assert_eq!(parsed.base_url, "https://relay.example.com");
        assert_eq!(parsed.protocol, Some(ProtocolChoice::AnthropicMessages));
        assert_eq!(parsed.api_key.as_deref(), Some("$ANTHROPIC_API_KEY"));
        assert_eq!(parsed.model.as_deref(), Some("claude-sonnet-4-5"));
    }

    #[test]
    fn ignores_plain_urls_and_keys() {
        assert!(parse_curl_snippet("https://api.openai.com/v1").is_none());
        assert!(parse_curl_snippet("sk-proj-1234567890").is_none());
    }
}
