//! 【Winc Agent】【本机常驻 Daemon Bot 控制客户端】通过 `~/.config/sai-agent/remote/server.lock`
//! 探测并操作本机运行中的 `sai daemon`（支持无感拉起 `sai daemon --no-tunnel --loopback-only`），
//! 为 Winc GUI 提供 Bot 实时在线状态查询、单 Bot 上线/下线以及 Worker 脱离互转接口。

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

use crate::host::runtime;

/// 从 `~/.config/sai-agent/remote/server.lock` 读取的守护进程连接元信息。
#[derive(Debug, Clone)]
struct LocalServerLock {
    gateway_port: u16,
    local_control_token: String,
    gateway_id: String,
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

fn lock_file_path() -> PathBuf {
    sai_core::paths::remote_server_dir().join("server.lock")
}

fn read_lock() -> Option<LocalServerLock> {
    let raw = std::fs::read_to_string(lock_file_path()).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let gateway_port = u16::try_from(val.get("gateway_port")?.as_u64()?).ok()?;
    let local_control_token = val.get("local_control_token")?.as_str()?.to_owned();
    let gateway_id = val.get("gateway_id")?.as_str()?.to_owned();
    Some(LocalServerLock {
        gateway_port,
        local_control_token,
        gateway_id,
    })
}

fn parse_bot_runtime_dto(v: &Value) -> Option<DaemonBotRuntimeDto> {
    Some(DaemonBotRuntimeDto {
        bot_id: v.get("bot_id")?.as_str()?.to_owned(),
        name: v
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        session_id: v
            .get("session_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        role_mode: v
            .get("role_mode")
            .and_then(Value::as_str)
            .unwrap_or("coordinator")
            .to_owned(),
        online: v.get("online").and_then(Value::as_bool).unwrap_or(false),
        paused: v.get("paused").and_then(Value::as_bool).unwrap_or(false),
        auto_start: v.get("auto_start").and_then(Value::as_bool).unwrap_or(true),
        auto_connect_im: v
            .get("auto_connect_im")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        active_workers: usize::try_from(
            v.get("active_workers").and_then(Value::as_u64).unwrap_or(0),
        )
        .unwrap_or(0),
        pending_approvals: usize::try_from(
            v.get("pending_approvals")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        )
        .unwrap_or(0),
        session_entries: usize::try_from(
            v.get("session_entries").and_then(Value::as_u64).unwrap_or(0),
        )
        .unwrap_or(0),
    })
}

fn build_http(timeout_ms: u64) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_millis(timeout_ms))
        .build()
        .context("构造本地 Daemon HTTP 客户端失败")
}

async fn probe_lock_healthy(http: &reqwest::Client) -> Option<LocalServerLock> {
    let lock = read_lock()?;
    let url = format!("http://127.0.0.1:{}/health", lock.gateway_port);
    let val: Value = http.get(url).send().await.ok()?.json().await.ok()?;
    let gid = val.get("gateway_id")?.as_str()?;
    if gid == lock.gateway_id {
        Some(lock)
    } else {
        None
    }
}

/// 快速探测本机 `sai daemon` 中全部 Bot 的实时在线状态（350ms 超时，绝不阻塞 GUI 线程）。
///
/// 返回:
/// - 守护进程在线时返回 `Some(Vec<DaemonBotRuntimeDto>)`，离线时返回 `None`
pub fn probe_daemon_bots() -> Option<Vec<DaemonBotRuntimeDto>> {
    let rt = runtime().ok()?;
    rt.block_on(async {
        let http = build_http(350).ok()?;
        let lock = probe_lock_healthy(&http).await?;
        let url = format!("http://127.0.0.1:{}/api/v1/bots/runtime", lock.gateway_port);
        let val: Value = http
            .get(url)
            .bearer_auth(&lock.local_control_token)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?
            .json()
            .await
            .ok()?;
        let bots = val
            .get("bots")?
            .as_array()?
            .iter()
            .filter_map(parse_bot_runtime_dto)
            .collect();
        Some(bots)
    })
}

async fn ensure_daemon_lock_async() -> Result<LocalServerLock> {
    let http = build_http(800)?;
    if let Some(lock) = probe_lock_healthy(&http).await {
        return Ok(lock);
    }

    // 尝试自动后台拉起 PATH 中的 `sai daemon --no-tunnel --loopback-only`
    let mut cmd = Command::new("sai");
    cmd.args(["daemon", "--no-tunnel", "--loopback-only"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let _ = cmd
        .spawn()
        .context("本机未检测到运行中的 sai daemon，且自动拉起 `sai` 失败（请确认已安装 sai 到 PATH）")?;

    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(125)).await;
        if let Some(lock) = probe_lock_healthy(&http).await {
            return Ok(lock);
        }
    }
    bail!("自动拉起 sai daemon 超时，请在终端运行 `sai daemon --no-tunnel` 确认状态")
}

/// 上线本机守护进程中的指定常驻 Bot（若守护进程未运行将自动拉起并连接已配置 IM）。
///
/// 参数:
/// - `bot_id`: 目标 Bot 标识
///
/// 返回:
/// - 上线后的唯一规范会话键（`bot_<id>`）
pub fn daemon_start_bot(bot_id: &str) -> Result<String> {
    let rt = runtime()?;
    let id = bot_id.trim().to_owned();
    rt.block_on(async move {
        let lock = ensure_daemon_lock_async().await?;
        let http = build_http(3000)?;
        let url = format!(
            "http://127.0.0.1:{}/api/v1/bots/{}/start",
            lock.gateway_port, id
        );
        let val: Value = http
            .post(url)
            .bearer_auth(&lock.local_control_token)
            .send()
            .await
            .context("请求守护进程上线 Bot 失败")?
            .error_for_status()
            .context("守护进程拒绝上线 Bot")?
            .json()
            .await
            .context("解析上线响应失败")?;
        Ok(val
            .get("session_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    })
}

/// 停止本机守护进程中的指定常驻 Bot（保留持久会话与记忆）。
///
/// 参数:
/// - `bot_id`: 目标 Bot 标识
///
/// 返回:
/// - 成功停止在线 Bot 返回 `Ok(true)`
pub fn daemon_stop_bot(bot_id: &str) -> Result<bool> {
    let rt = runtime()?;
    let id = bot_id.trim().to_owned();
    rt.block_on(async move {
        let http = build_http(2000)?;
        let Some(lock) = probe_lock_healthy(&http).await else {
            return Ok(false);
        };
        let url = format!(
            "http://127.0.0.1:{}/api/v1/bots/{}/stop",
            lock.gateway_port, id
        );
        let val: Value = http
            .post(url)
            .bearer_auth(&lock.local_control_token)
            .send()
            .await
            .context("请求守护进程下线 Bot 失败")?
            .error_for_status()
            .context("守护进程拒绝下线 Bot")?
            .json()
            .await
            .context("解析下线响应失败")?;
        Ok(val.get("stopped").and_then(Value::as_bool).unwrap_or(false))
    })
}

/// 通知守护进程将指定 Bot 下的 Worker 脱离编排转为独立可交互会话。
///
/// 参数:
/// - `bot_id`: 所属 Bot 标识
/// - `target`: 可选目标 Worker ID
///
/// 返回:
/// - 守护进程返回的确认说明
pub fn daemon_detach_worker(bot_id: &str, target: Option<&str>) -> Result<String> {
    let rt = runtime()?;
    let id = bot_id.trim().to_owned();
    let target_owned = target.map(str::to_owned);
    rt.block_on(async move {
        let http = build_http(3000)?;
        let Some(lock) = probe_lock_healthy(&http).await else {
            bail!("本机 sai daemon 当前未运行");
        };
        let url = format!(
            "http://127.0.0.1:{}/api/v1/bots/{}/workers/detach",
            lock.gateway_port, id
        );
        let val: Value = http
            .post(url)
            .bearer_auth(&lock.local_control_token)
            .json(&serde_json::json!({ "target": target_owned }))
            .send()
            .await
            .context("请求脱离 Worker 失败")?
            .error_for_status()
            .context("守护进程拒绝脱离 Worker")?
            .json()
            .await
            .context("解析脱离响应失败")?;
        Ok(val
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("已脱离 Worker")
            .to_owned())
    })
}
