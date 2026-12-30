//! 【多宿主桥接】【Winc 宿主实时会话镜像】在 `AgentHost` 首次收到真实会话事件时惰性建立
//! 到本机 `sai daemon` 的回环 WebSocket（`/api/v1/control/host-bridge`），
//! 将 Winc 前台与全部后台标签页（`builtin` / `agy` / `codex` / `claude`）实时同步至 `SessionHub`，
//! 并将 Bot 协调器发出的控制指令经 `AgentHostEvent::DaemonHostCommand` 投递回 GUI 主循环。

use std::sync::Arc;

use sai_core::acp::AcpEvent;
use sai_server::ipc::host_bridge_client::HostBridgeClient;

use crate::host::{AgentHost, AgentHostEvent, runtime};

impl AgentHost {
    /// 惰性启动 Winc 到 `sai daemon` 的自动重连宿主桥接客户端（单元测试环境自动跳过以保持离线隔离）。
    fn ensure_host_mirror(&mut self) -> Option<&HostBridgeClient> {
        if cfg!(test) {
            return None;
        }
        if self.host_mirror.is_none() {
            let Ok(rt) = runtime() else {
                return None;
            };
            let tx = self.tx.clone();
            let wake = self.wake_coalesced_fn();
            let client = rt.block_on(async {
                let (bridge, mut down_rx) = HostBridgeClient::spawn("winc", None);
                tokio::spawn(async move {
                    while let Some(cmd) = down_rx.recv().await {
                        if tx.send(AgentHostEvent::DaemonHostCommand(cmd)).is_err() {
                            break;
                        }
                        (wake)();
                    }
                });
                bridge
            });
            self.host_mirror = Some(client);
        }
        self.host_mirror.as_ref()
    }

    /// 同步单个 Winc 活跃会话标签页（含 `builtin` / `agy` / `codex` / `claude`）的元数据与运行态。
    #[allow(clippy::too_many_arguments)]
    pub fn mirror_sync_session(
        &mut self,
        session_id: String,
        backend: String,
        cwd: String,
        title: String,
        running: bool,
        model: Option<String>,
        mode: Option<String>,
    ) {
        // 1. 【共享服务】【跳过镜像】共享会话本身已在服务端可见，不再重复上报旧宿主桥
        if self.is_shared_backend(&backend) {
            return;
        }
        if let Some(client) = self.ensure_host_mirror() {
            client.sync_session(session_id, backend, cwd, title, running, model, mode);
        }
    }

    /// 上报 Winc 用户向本地会话提交的新消息。
    pub fn mirror_user_prompt(
        &mut self,
        session_id: String,
        backend: String,
        cwd: String,
        text: String,
    ) {
        // 1. 【共享服务】【跳过镜像】共享会话输入由服务端直接广播，避免旧宿主桥回声
        if self.is_shared_backend(&backend) {
            return;
        }
        if let Some(client) = self.ensure_host_mirror() {
            client.send_user_prompt(session_id, backend, cwd, text, Vec::new());
        }
    }

    /// 将 Winc 某个标签页收到的 `AcpEvent` 镜像至 `sai daemon`。
    pub fn mirror_acp_event(
        &mut self,
        session_id: &str,
        backend: &str,
        cwd: &str,
        event: &AcpEvent,
    ) {
        // 1. 【共享服务】【跳过镜像】共享会话事件不再重复镜像至旧宿主桥
        if self.is_shared_backend(backend) {
            return;
        }
        if let Some(client) = self.ensure_host_mirror() {
            client.mirror_acp_event(session_id, backend, cwd, event);
        }
    }

    /// 通知 `sai daemon` Winc 已关闭指定标签页会话。
    pub fn mirror_close_session(&mut self, session_id: &str) {
        // 1. 【共享服务】【跳过镜像】关闭 Winc 标签不关闭共享会话，也不向旧宿主桥摘除会话
        if self.is_shared_session(session_id) {
            return;
        }
        if let Some(client) = &self.host_mirror {
            client.close_session(session_id);
        }
    }

    /// 退出前优雅关闭宿主镜像客户端。
    pub(crate) fn shutdown_host_mirror(&mut self) {
        if let Some(client) = self.host_mirror.take() {
            client.shutdown();
        }
    }
}

/// 测试辅助：验证模块不依赖外部阻塞环境即可编译。
#[allow(dead_code)]
fn _assert_wake_send_sync(_w: Arc<dyn Fn() + Send + Sync>) {}
