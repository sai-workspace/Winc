//! 【Winc Agent】【本机常驻服务 Bot 控制客户端】通过共享服务的 BotService 兼容接口
//! 探测并操作本机运行中的 Bot，为 Winc GUI 提供实时在线状态查询、单 Bot 上线/下线以及
//! Worker 脱离互转接口。

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use sai_core::acp::SessionSummary;
use sai_core::kernel::BuiltinLaunchConfig;
use sai_core::kernel::personal::BotRoleMode;
use sai_server::ipc::attach::AttachClient;
use sai_server::personal::bot_actor::BotRuntimeStatus;
use tokio::time::timeout;

#[cfg(test)]
mod tests;

use crate::host::runtime;

/// 按优先级定位本机共享服务可执行文件：
/// 1. 环境变量 `SAI_BIN` 显式路径；
/// 2. 当前 Winc 可执行程序自身（由入口支持 `app-server serve` 子进程，无需安装全局 `sai`）。
pub fn resolve_sai_binary() -> PathBuf {
    if let Some(raw) = std::env::var_os("SAI_BIN") {
        let p = PathBuf::from(raw);
        if p.is_file() {
            return p;
        }
    }
    std::env::current_exe()
        .unwrap_or_else(|_| PathBuf::from(if cfg!(windows) { "sai.exe" } else { "sai" }))
}

/// 守护进程返回的单个 Bot 实时运行态投影。
#[derive(Debug, Clone)]
pub struct DaemonBotRuntimeDto {
    pub bot_id: String,
    pub name: String,
    pub session_id: String,
    pub role_mode: String,
    pub online: bool,
    pub paused: bool,
    pub auto_start: bool,
    pub auto_connect_im: bool,
    pub active_workers: usize,
    pub pending_approvals: usize,
    pub session_entries: usize,
}

impl From<BotRuntimeStatus> for DaemonBotRuntimeDto {
    /// 【Winc Agent】【状态映射】传入服务端运行状态 bot，返回桌面端展示数据。
    fn from(bot: BotRuntimeStatus) -> Self {
        Self {
            bot_id: bot.bot_id,
            name: bot.name,
            session_id: bot.session_id,
            role_mode: match bot.role_mode {
                BotRoleMode::Coordinator => "coordinator",
                BotRoleMode::Direct => "direct",
            }
            .to_owned(),
            online: bot.online,
            paused: bot.paused,
            auto_start: bot.auto_start,
            auto_connect_im: bot.auto_connect_im,
            active_workers: bot.active_workers,
            pending_approvals: bot.pending_approvals,
            session_entries: bot.session_entries,
        }
    }
}

/// 【Winc Agent】【服务发现】按可选锁路径 path 使用 SAI 自身的协议校验网关，返回在线 Bot 状态。
async fn bot_runtimes(path: Option<&std::path::Path>) -> Result<Vec<DaemonBotRuntimeDto>> {
    let client = AttachClient::discover(path).await?;
    Ok(client
        .list_bot_runtimes()
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

/// 【Winc Agent】【在线状态】无参数，返回本机 Bot 状态，连接失败或超时返回空选项。
pub fn probe_daemon_bots() -> Option<Vec<DaemonBotRuntimeDto>> {
    runtime().ok()?.block_on(async {
        timeout(Duration::from_millis(350), bot_runtimes(None))
            .await
            .ok()?
            .ok()
    })
}

/// 【Winc Agent】【会话发现】无参数，返回可附着会话，过滤桌面镜像和 Bot 主聊天。
pub fn probe_daemon_sessions() -> Option<Vec<SessionSummary>> {
    runtime().ok()?.block_on(async {
        let list = async {
            let client = AttachClient::discover(None).await.ok()?;
            let sessions = client.list_sessions().await.ok()?;
            Some(
                sessions
                    .into_iter()
                    .filter(|s| {
                        s.live
                            && !s.session_id.is_empty()
                            && !s.session_id.starts_with("bot_")
                            && s.host_kind.as_deref() != Some("winc")
                    })
                    .map(|s| SessionSummary {
                        session_id: s.session_id,
                        cwd: s.cwd,
                        title: s.title,
                        updated_at: s.updated_at,
                        backend: "daemon".to_owned(),
                        parent_session_id: s.parent_session_id.filter(|id| !id.trim().is_empty()),
                    })
                    .collect(),
            )
        };
        timeout(Duration::from_millis(250), list).await.ok()?
    })
}

/// 确保本机共享服务进程运行并返回兼容 BotService 的已验活 [`AttachClient`]。
///
/// 参数:
/// - `cwd`: 若需拉起共享服务时使用的默认工作区目录
/// - `launch`: 保持调用方签名的启动配置，共享进程由自身管理
///
/// 返回:
/// - 共享进程提供的本机 [`AttachClient`]
pub(crate) async fn ensure_daemon_attach_client_async(
    cwd: PathBuf,
    _launch: BuiltinLaunchConfig,
) -> Result<AttachClient> {
    // 1. 【共享服务】【确保进程】先确保共享常驻后端可用（复用或按当前程序拉起）
    let bin = resolve_sai_binary();
    let _ = sai_client::Client::ensure(&bin, &cwd)
        .await
        .context("确保本机共享 Agent 服务失败")?;
    // 2. 【共享服务】【发现接口】通过共享服务提供的 server.lock 找到 BotService 兼容连接
    AttachClient::discover(None)
        .await
        .context("连接本机共享服务 Bot 接口失败")
}

/// 【Winc Agent】【启动 Bot】传入 bot_id，复用聊天页面的服务发现和启动流程，返回会话标识。
pub fn daemon_start_bot(bot_id: &str) -> Result<String> {
    runtime()?.block_on(async {
        let client = ensure_daemon_attach_client_async(
            std::env::current_dir()?,
            BuiltinLaunchConfig::default(),
        )
        .await?;
        client.start_bot(bot_id.trim()).await
    })
}

/// 【Winc Agent】【停止 Bot】按 bot_id 停止已在线的助手，返回服务端实际停止结果。
pub fn daemon_stop_bot(bot_id: &str) -> Result<bool> {
    runtime()?.block_on(async {
        let client = AttachClient::discover(None)
            .await
            .context("无法连接当前守护进程")?;
        client.stop_bot(bot_id.trim()).await
    })
}

/// 【Winc Agent】【脱离 Worker】按 bot_id 和可选 target 脱离子任务，返回服务端确认说明。
pub fn daemon_detach_worker(bot_id: &str, target: Option<&str>) -> Result<String> {
    runtime()?.block_on(async {
        let client = AttachClient::discover(None)
            .await
            .context("无法连接当前守护进程")?;
        client.detach_bot_worker(bot_id.trim(), target).await
    })
}

/// 【守护进程】【追加指令】用 client 向 bot_id 下的 worker_id 投递 prompt，返回投递结果与提示
pub(crate) async fn bot_worker_send(
    client: &AttachClient,
    bot_id: &str,
    worker_id: &str,
    prompt: &str,
) -> Result<(bool, String)> {
    client
        .bot_worker_send(bot_id, worker_id, prompt, false, None)
        .await
}
