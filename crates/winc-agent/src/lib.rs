//! `winc-agent`：Winc 桌面端 Agent 薄适配层。
//! 无头内核、ACP v1 客户端、Code Mode 沙盒、Jev 路由/审计与树状会话引擎均来自共享核心库
//! `sai-core`（维护于 `sai-workspace/sai`）；本 crate 仅保留 Winc 宿主并发池与 `winc-preview`
//! 图片解码桥接。

#![allow(
    missing_docs,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::doc_markdown
)]

pub mod backend_id;
pub mod connection_test;
pub mod daemon_backend;
pub mod daemon_client;
mod daemon_workers;
pub mod external_dir_scan;
pub mod host;
pub mod host_mirror;
mod host_shared;
mod host_tasks;
mod host_workers;
pub mod image_bridge;
pub mod model_logos;
pub mod provider_store;
pub mod schedule;
pub mod session_delete;
pub mod session_scan;

pub use sai_core::{
    acp, background, completion, kernel, paths, prefs, session_discovery, subagent, todo,
    transcript, usage_stats, worker,
};

pub use backend_id::{
    backend_display_badge, canonical_backend_id, merge_all_backend_sessions, merge_backend_sessions,
};
pub use connection_test::{ConnectionTestResult, test_provider_connection};
pub use daemon_backend::daemon_resolved_spec;
pub use daemon_client::{
    DaemonBotRuntimeDto, daemon_detach_worker, daemon_start_bot, daemon_stop_bot,
    probe_daemon_bots, probe_daemon_sessions, resolve_sai_binary,
};
pub use external_dir_scan::{ExternalDirEntry, ExternalDirScanResult, scan_external_dir_shallow};
pub use host::{AgentHost, AgentHostEvent, ConnectDiscoveryEvent};
pub use model_logos::ModelLogoFetchResult;
pub use sai_core::{
    AgentPrefs, BuiltinBackend, BuiltinLaunchConfig, DEFAULT_MAX_SESSIONS_PER_BACKEND,
    DecodedRaster, DiscoveryRoots, NormalizedImage, QueuedMode, ToolLabelStyle, Transcript,
    UserPrefs, WincAiBridge, WorkerDetailSnapshot, WorkerHostBridge, WorkerPermissionPolicy,
    WorkerRpcRequest, WorkerRpcResponse, WorkerRuntimeEvent, WorkerRuntimeHandle, WorkerSummary,
    WorkerTranscriptLine, decode_base64, discover_sessions_from_roots, encode_base64,
};
pub use sai_server::protocol::host_bridge::HostBridgeDownstream;
pub use session_delete::delete_local_session;
pub use session_scan::{discover_all_backend_sessions_fast, scan_builtin_sessions_fast};

/// 高速发现本机全部后端的历史会话（兼容既有无参签名，内部使用头尾截取扫描避免全量读盘）。
pub fn discover_all_backend_sessions(max_per_backend: usize) -> Vec<acp::SessionSummary> {
    discover_all_backend_sessions_fast(None, max_per_backend)
}

/// 确保已注册 `winc-preview` 栅格解码桥后，将原始图片规范化为各视觉模型安全接受的尺寸与体积。
///
/// 参数:
/// - `raw_bytes`: 原始图片字节流
/// - `orig_mime`: 原始 MIME 类型（如 `image/png`、`image/jpeg`）
///
/// 返回:
/// - 规范化后的 [`NormalizedImage`]
pub fn normalize_image_for_llm(raw_bytes: &[u8], orig_mime: &str) -> NormalizedImage {
    image_bridge::install();
    sai_core::normalize_image_for_llm(raw_bytes, orig_mime)
}
