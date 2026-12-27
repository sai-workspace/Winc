//! 【Winc Agent】【本地供应商端到端连接测试】基于 `sai-core` 的多协议 `HttpLlmClient`，
//! 使用用户当前填写的接口地址、密钥、线协议与目标模型发起一次极简低开销推理请求，
//! 验证鉴权、路由与模型可用性并回传往返延迟及首段回复预览。

use std::time::{Duration, Instant};

use sai_core::kernel::ai::{
    CacheRetention, ContentBlock, HttpLlmClient, LlmClient, LlmContext, LlmMessage, ModelCost,
    ModelSpec, RequestConfig, StopReason, StreamOptions, ThinkingLevel, WireApi,
};
use sai_core::kernel::discovery::{normalize_base_url, resolve_key_for_probe};
use tokio::sync::watch;

use crate::provider_store::is_local_server_url;

/// 单次连接测试超时上限（避免错误地址或不可达代理长时间挂起）。
const CONNECTION_TEST_TIMEOUT: Duration = Duration::from_secs(20);

/// 供应商单模型端到端连接测试成功结果摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionTestResult {
    /// 本次测试实际请求的模型 ID
    pub model_id: String,
    /// 本次测试实际使用的线协议类型
    pub api: WireApi,
    /// 端到端往返耗时（毫秒）
    pub latency_ms: u64,
    /// 模型返回的首段简短文本预览（单行裁剪）
    pub reply_preview: String,
}

/// 【本地供应商】【端到端连接测试】按给定参数发起一次极简推理探测，校验凭据、协议与模型可用性。
///
/// 参数:
/// - `provider_id`: 供应商 ID（可为空，仅用于日志与规格标注）
/// - `base_url`: 接口基础地址（支持带末尾斜杠或接口路径后缀，内部自动规范化）
/// - `api_key`: API Key 或 `$ENV_VAR` 占位文本（本机服务允许留空）
/// - `api`: 本次测试采用的目标线协议
/// - `model_id`: 用于探测的模型 ID
///
/// 返回:
/// - 连接与推理均成功时返回 `Ok(ConnectionTestResult)`；否则返回可读中文错误说明
pub async fn test_provider_connection(
    provider_id: &str,
    base_url: &str,
    api_key: &str,
    api: WireApi,
    model_id: &str,
) -> std::result::Result<ConnectionTestResult, String> {
    test_connection_with_request(
        provider_id,
        base_url,
        api_key,
        api,
        model_id,
        RequestConfig::default(),
    )
    .await
}

/// 【模型请求】【连接测试】按 provider_id、base_url、api_key、api、model_id 和合并后的 request 发送请求，返回延迟与简短结果或错误。
pub async fn test_connection_with_request(
    provider_id: &str,
    base_url: &str,
    api_key: &str,
    api: WireApi,
    model_id: &str,
    mut request: RequestConfig,
) -> Result<ConnectionTestResult, String> {
    // 1. 校验接口地址、模型 ID 与远端服务凭据
    let norm_url = normalize_base_url(base_url);
    if !norm_url.starts_with("http://") && !norm_url.starts_with("https://") {
        return Err("接口地址必须以 http:// 或 https:// 开头".into());
    }
    let clean_model = model_id.trim();
    if clean_model.is_empty() {
        return Err("请先勾选或输入一个模型 ID 再测试连接".into());
    }

    let raw_key = api_key.trim();
    let resolved_key = resolve_key_for_probe(raw_key);
    let is_local = is_local_server_url(&norm_url);
    if resolved_key.is_empty() && !is_local && request.headers.is_empty() {
        if raw_key.starts_with('$') {
            return Err(format!("环境变量 {raw_key} 未设置或为空，请填写真实 API Key"));
        }
        return Err("远端供应商测试连接需要填写 API Key".into());
    }

    // 2. 兼容局域网免密钥推理服务（HttpLlmClient 仅对回环地址免检空密钥，局域网免密服务填入占位键）
    let effective_key = if resolved_key.is_empty() && is_local && !is_loopback_url(&norm_url) {
        Some("local".to_owned())
    } else if resolved_key.is_empty() {
        None
    } else {
        Some(resolved_key)
    };

    let eff_provider = {
        let p = provider_id.trim();
        if p.is_empty() { "custom" } else { p }
    };

    // 3. 构造最小化模型规格与单轮极简上下文（关闭思考与缓存，限制极小输出 Token）
    request.validate().map_err(|err| err.1.to_owned())?;
    if request.max_retries.is_some() && request.timeout_seconds.is_none() {
        request.timeout_seconds = Some(CONNECTION_TEST_TIMEOUT.as_secs() as u32);
    }
    let spec = ModelSpec {
        id: clean_model.to_owned(),
        name: clean_model.to_owned(),
        provider: eff_provider.to_owned(),
        api,
        base_url: norm_url,
        api_key_env: None,
        api_key_literal: effective_key.clone(),
        request,
        reasoning: false,
        thinking_levels: vec![ThinkingLevel::Off],
        supports_images: false,
        context_window: 128_000,
        context_limit: None,
        max_tokens: 32,
        cost: ModelCost::default(),
        cache_retention: CacheRetention::None,
    };
    let ctx = LlmContext {
        system_prompt: "Connection check.".into(),
        messages: vec![LlmMessage::User {
            content: vec![ContentBlock::Text {
                text: "Reply with OK.".into(),
            }],
            timestamp: 0,
        }],
        tools: Vec::new(),
    };
    let opts = StreamOptions {
        thinking_level: ThinkingLevel::Off,
        max_tokens: Some(16),
        temperature: Some(0.0),
        session_id: Some("winc-connect-test".into()),
        cache_retention: CacheRetention::None,
        api_key: effective_key,
    };

    // 4. 在独立超时保护下发起真实多协议请求并统计耗时
    let client = HttpLlmClient::new();
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let started = Instant::now();
    let call = client.stream(&spec, &ctx, &opts, None, cancel_rx);
    let msg = if spec.request.timeout_seconds.is_some() || spec.request.max_retries.is_some() {
        // 【模型请求】【独立时限】由内核分次计时，避免外层固定时限截断重试
        call.await
    } else {
        match tokio::time::timeout(CONNECTION_TEST_TIMEOUT, call).await {
            Ok(reply) => reply,
            Err(_) => {
                let _ = cancel_tx.send(true);
                return Err("连接测试超时（>20s），请检查接口地址、网络或代理设置".into());
            }
        }
    };
    let latency_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;

    if matches!(msg.stop_reason, StopReason::Error | StopReason::Aborted) {
        let err = msg
            .error_message
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("模型接口返回异常");
        return Err(compact_single_line(err, 180));
    }

    let raw_text = msg.joined_text();
    let preview = compact_single_line(&raw_text, 40);
    Ok(ConnectionTestResult {
        model_id: clean_model.to_owned(),
        api,
        latency_ms,
        reply_preview: if preview.is_empty() {
            "已响应".into()
        } else {
            preview
        },
    })
}

/// 判断地址是否属于本机回环地址（与 `sai-core` 保持一致）。
fn is_loopback_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.contains("127.0.0.1") || lower.contains("localhost") || lower.contains("[::1]")
}

/// 将多行响应或错误消息压缩为单行并在字符边界截断。
fn compact_single_line(raw: &str, max_chars: usize) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = collapsed.chars().take(max_chars).collect();
    if collapsed.chars().count() > max_chars {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// 启动一次性本地 TCP 测试桩，返回监听端口并在后台线程回写原始 HTTP 响应。
    fn spawn_mock_http_server(raw_response: String) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").expect("应绑定本地临时端口");
        let port = listener.local_addr().expect("应读取监听地址").port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(raw_response.as_bytes());
                let _ = stream.flush();
            }
        });
        port
    }

    #[tokio::test]
    async fn test_connection_validates_inputs_and_reports_success_or_http_error() {
        // 1. 地址与模型参数前置校验
        let bad_url = test_provider_connection(
            "demo",
            "api.example.com",
            "sk-test",
            WireApi::OpenAiCompletions,
            "gpt-4o",
        )
        .await;
        assert!(bad_url.is_err());

        let no_model = test_provider_connection(
            "demo",
            "https://api.example.com/v1",
            "sk-test",
            WireApi::OpenAiCompletions,
            "   ",
        )
        .await;
        assert!(no_model.is_err());

        let no_key = test_provider_connection(
            "demo",
            "https://api.example.com/v1",
            "",
            WireApi::OpenAiCompletions,
            "gpt-4o",
        )
        .await;
        assert!(no_key.is_err());

        // 2. 本地模拟 OpenAI SSE 成功响应
        let sse_body = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"OK\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        let ok_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            sse_body.len(),
            sse_body
        );
        let ok_port = spawn_mock_http_server(ok_resp);
        let ok = test_provider_connection(
            "ollama",
            &format!("http://127.0.0.1:{ok_port}/v1"),
            "",
            WireApi::OpenAiCompletions,
            "qwen2.5-coder:32b",
        )
        .await
        .expect("合法 SSE 响应应判定连接成功");
        assert_eq!(ok.model_id, "qwen2.5-coder:32b");
        assert_eq!(ok.api, WireApi::OpenAiCompletions);
        assert_eq!(ok.reply_preview, "OK");

        // 3. 本地模拟 HTTP 401 鉴权失败响应（不重试，立即返回明确错误）
        let err_body = r#"{"error":{"message":"Invalid API key"}}"#;
        let err_resp = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            err_body.len(),
            err_body
        );
        let err_port = spawn_mock_http_server(err_resp);
        let err = test_provider_connection(
            "openai",
            &format!("http://127.0.0.1:{err_port}/v1"),
            "sk-wrong",
            WireApi::OpenAiCompletions,
            "gpt-4o",
        )
        .await
        .expect_err("401 鉴权失败应返回错误");
        assert!(err.contains("401"), "错误消息应包含状态码：{err}");
        assert!(
            err.contains("Invalid API key"),
            "错误消息应透传服务端错误摘要：{err}"
        );
    }
}
