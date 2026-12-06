//! `winc-agent`：Winc 桌面端 Agent 引擎，内置多协议内核、ACP v1 客户端、CodeMode JS 沙盒、
//! Jev System One 路由/审计、Goal 长程自治与树状 JSONL 会话存储。

#![allow(
    missing_docs,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::doc_markdown
)]

pub mod acp;
pub mod background;
pub mod completion;
pub mod host;
pub mod kernel;
pub mod paths;
pub mod prefs;
pub mod session_discovery;
pub mod subagent;
pub mod todo;
pub mod transcript;

pub use host::{AgentHost, AgentHostEvent, ConnectDiscoveryEvent};
pub use kernel::tools::image_norm::{NormalizedImage, normalize_image_for_llm};
pub use kernel::{BuiltinBackend, BuiltinLaunchConfig, WincAiBridge};
pub use prefs::{AgentPrefs, QueuedMode, UserPrefs};
pub use session_discovery::{
    DEFAULT_MAX_SESSIONS_PER_BACKEND, DiscoveryRoots, backend_display_badge, canonical_backend_id,
    discover_all_backend_sessions, discover_sessions_from_roots, merge_backend_sessions,
};
pub use transcript::{ToolLabelStyle, Transcript};

/// 将原始字节编码为标准 Base64 字符串。
pub fn encode_base64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// 将标准 Base64 字符串解码为原始字节；格式非法时返回 `None`。
pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(input.trim())
        .ok()
}

#[cfg(test)]
mod tests {
    use super::{decode_base64, encode_base64};

    #[test]
    fn base64_roundtrip_and_invalid_input() {
        for sample in [
            b"".as_slice(),
            b"a",
            b"ab",
            b"abc",
            &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
        ] {
            let encoded = encode_base64(sample);
            assert_eq!(decode_base64(&encoded).as_deref(), Some(sample));
        }
        assert_eq!(decode_base64("  YWJj \n").as_deref(), Some(b"abc".as_slice()));
        assert!(decode_base64("!!!not_base64!!!").is_none());
    }
}
