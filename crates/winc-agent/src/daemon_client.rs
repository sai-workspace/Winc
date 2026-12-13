//! 【Winc Agent】【本机常驻 Daemon Bot 控制客户端】通过 `~/.config/sai-agent/remote/server.lock`
//! 探测并操作本机运行中的 `sai daemon`（支持无感拉起 `sai daemon --no-tunnel --loopback-only`），
//! 为 Winc GUI 提供 Bot 实时在线状态查询、单 Bot 上线/下线以及 Worker 脱离互转接口。

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use sai_core::acp::SessionSummary;
use sai_core::kernel::BuiltinLaunchConfig;
use sai_core::kernel::personal::BotRoleMode;
use sai_server::ipc::attach::AttachClient;
use sai_server::personal::bot_actor::BotRuntimeStatus;
use sai_server::{SaiServerConfig, SaiServerHandle};
use tokio::time::timeout;

#[cfg(test)]
mod tests;

use crate::host::runtime;

/// 当宿主机未独立安装 `sai` 可执行文件时，Winc 内嵌启动的本机回环常驻网关实例（供无 `sai` 环境兜底）。
static EMBEDDED_SERVER: OnceLock<Mutex<Option<SaiServerHandle>>> = OnceLock::new();

/// 按优先级定位本机 `sai` 可执行文件，避免桌面启动器未包含 `~/.local/bin` 导致拉起守护进程失败：
/// 1. 环境变量 `SAI_BIN` 显式路径；
/// 2. 与当前 `winc` 可执行文件同目录的 `sai` / `sai.exe`；
/// 3. 默认用户安装目录（`~/.local/bin/sai` 或 `%LOCALAPPDATA%\sai\sai.exe`）；
/// 4. 回退 `PATH` 中的 `sai`。
pub fn resolve_sai_binary() -> PathBuf {
    let bin_name = if cfg!(windows) { "sai.exe" } else { "sai" };
    if let Some(raw) = std::env::var_os("SAI_BIN") {
        let p = PathBuf::from(raw);
        if p.is_file() {
            return p;
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join(bin_name);
        if sibling.is_file() {
            return sibling;
        }
    }
    #[cfg(not(windows))]
    if let Some(home) = std::env::var_os("HOME") {
        let local_bin = PathBuf::from(home)
            .join(".local")
            .join("bin")
            .join(bin_name);
        if local_bin.is_file() {
            return local_bin;
        }
    }
    #[cfg(windows)]
    if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local_app).join("sai").join(bin_name);
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(bin_name)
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

/// 确保本机 `sai daemon`（或无 `sai` 安装时的 Winc 内嵌回环网关）运行并返回已验活的 [`AttachClient`]。
///
/// 参数:
/// - `cwd`: 若需新拉起守护进程时使用的默认工作区目录
/// - `launch`: 兜底内嵌网关时继承的内置内核配置
///
/// 返回:
/// - 已通过 `/health` 校验的本机 [`AttachClient`]
pub(crate) async fn ensure_daemon_attach_client_async(
    cwd: PathBuf,
    launch: BuiltinLaunchConfig,
) -> Result<AttachClient> {
    // 1. 优先复用本机运行中的 sai daemon 或既有网关实例
    if let Ok(client) = AttachClient::discover(None).await {
        return Ok(client);
    }

    // 2. 尝试以独立后台进程拉起 `sai daemon --no-tunnel --loopback-only`（关闭 Winc 后后台仍持续在线）
    let sai_bin = resolve_sai_binary();
    let mut cmd = Command::new(&sai_bin);
    cmd.args(["daemon", "--no-tunnel", "--loopback-only"])
        .arg("--cwd")
        .arg(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if cmd.spawn().is_ok() {
        for _ in 0..48 {
            tokio::time::sleep(Duration::from_millis(125)).await;
            if let Ok(client) = AttachClient::discover(None).await {
                return Ok(client);
            }
        }
    }

    // 3. 宿主机未安装 `sai` 时，在 Winc 进程内启动本机回环 `SaiServerHandle`（写 `server.lock` 仍可与后续 `sai` 互通）
    let cfg = SaiServerConfig {
        host_kind: "winc-embedded".to_owned(),
        bind_addr: IpAddr::V4(Ipv4Addr::LOCALHOST),
        port: 0,
        enable_lan_relocate: false,
        write_lock_file: true,
        default_cwd: cwd,
        default_backend: "builtin".to_owned(),
        launch,
        ..SaiServerConfig::default()
    };
    let handle = SaiServerHandle::start(cfg)
        .await
        .context("拉起本机 sai daemon 失败，且启动 Winc 内嵌常驻网关失败")?;
    let slot = EMBEDDED_SERVER.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(handle);
    }
    AttachClient::discover(None)
        .await
        .context("连接 Winc 内嵌常驻网关失败")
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
