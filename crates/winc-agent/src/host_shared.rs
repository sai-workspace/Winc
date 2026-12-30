//! 【共享服务】【Winc 宿主接入】确保本机常驻后端进程、挂载共享 ACP 后端并记录
//! 共享会话与按父会话隔离的 Worker 快照；窗口关闭只断开本地订阅，不向服务端发送停止请求。

use std::collections::HashMap;
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use anyhow::{Context, Result};
use sai_client::Client;
use tokio::sync::mpsc as tokio_mpsc;

use crate::WorkerDetailSnapshot;
use crate::acp::backend::BackendHandle;
use crate::acp::{AcpCommand, AcpEvent, ResolvedAcpSpec};
use crate::daemon_client::resolve_sai_binary;
use crate::kernel::BuiltinLaunchConfig;

/// 【共享服务】【会话归属】只接受当前后端代次，失联后保留父会话占位，禁止回退到同名本地任务。
#[derive(Default)]
pub(crate) struct SharedHostState {
    sessions: RwLock<HashMap<String, SharedSession>>,
}

#[derive(Default)]
struct SharedSession {
    epoch: Option<u64>,
    workers: Vec<WorkerDetailSnapshot>,
}

impl SharedHostState {
    /// 【共享服务】【更新订阅】根据有效代次 epoch 的事件 event 更新归属与快照，不接受未就绪连接的子任务。
    pub(crate) fn record(&self, epoch: u64, event: &AcpEvent) {
        let Ok(mut sessions) = self.sessions.write() else {
            return;
        };
        match event {
            AcpEvent::SessionReady { session_id, .. } if !session_id.is_empty() => {
                let session = sessions.entry(session_id.clone()).or_default();
                if session.epoch != Some(epoch) {
                    session.workers.clear();
                    session.epoch = Some(epoch);
                }
            }
            AcpEvent::WorkerSnapshots {
                session_id,
                workers,
            } => {
                if let Some(session) = sessions.get_mut(session_id)
                    && session.epoch == Some(epoch)
                {
                    session.workers.clone_from(workers);
                }
            }
            AcpEvent::Disconnected(_) => {
                for session in sessions.values_mut().filter(|s| s.epoch == Some(epoch)) {
                    *session = SharedSession::default();
                }
            }
            _ => {}
        }
    }

    /// 【共享服务】【判断归属】传入父会话 id，返回是否已登记为共享会话，断开后仍保留归属。
    pub(crate) fn is_session(&self, id: &str) -> bool {
        self.sessions
            .read()
            .is_ok_and(|sessions| sessions.contains_key(id))
    }

    /// 【共享服务】【定位订阅】按父会话 id 和 worker 编号查找快照所属代次，断线或目标不存在时返回空。
    pub(crate) fn worker_epoch(&self, id: &str, worker: &str) -> Option<u64> {
        let sessions = self.sessions.read().ok()?;
        let session = sessions.get(id)?;
        session.epoch.filter(|_| {
            session
                .workers
                .iter()
                .any(|w| w.summary.worker_id == worker && w.summary.parent_session_id == id)
        })
    }

    /// 【共享服务】【替换分组】用界面收到的 workers 更新父会话 id 的投影，不能由快照建立订阅。
    pub(crate) fn replace_workers(&self, id: &str, workers: Vec<WorkerDetailSnapshot>) {
        if !id.trim().is_empty()
            && let Ok(mut sessions) = self.sessions.write()
        {
            sessions.entry(id.to_owned()).or_default().workers = workers;
        }
    }

    /// 【共享服务】【读取分组】按父会话 id 返回快照副本，没有快照时返回空。
    pub(crate) fn workers_for(&self, id: &str) -> Option<Vec<WorkerDetailSnapshot>> {
        let sessions = self.sessions.read().ok()?;
        let workers = &sessions.get(id)?.workers;
        (!workers.is_empty()).then(|| workers.clone())
    }
}

/// 【共享服务】【确保进程】按当前 Winc 可执行程序拉起或复用本机常驻后端并返回客户端。
///
/// 参数:
/// - `cwd`: 首次拉起服务时使用的默认工作目录
///
/// 返回:
/// - 已握手的共享服务客户端
pub(crate) async fn ensure_shared_client(cwd: &str) -> Result<Client> {
    let bin = resolve_sai_binary();
    let dir = Path::new(cwd);
    Client::ensure(&bin, dir)
        .await
        .context("确保本机共享 Agent 服务失败")
}

/// 【共享服务】【发现进程】仅发现已在运行的共享服务客户端，不自动拉起新进程。
///
/// 返回:
/// - 已运行服务客户端或连接错误
pub(crate) async fn discover_shared_client() -> Result<Client> {
    Client::discover()
        .await
        .context("连接本机共享 Agent 服务失败")
}

/// 【共享服务】【挂载后端】确保共享进程后按规格挂载共享 ACP 后端并返回订阅句柄。
///
/// 参数:
/// - `spec`: 已解析后端启动规格
/// - `launch`: 内置内核启动配置
/// - `cwd`: 会话工作目录
/// - `events`: 服务端事件接收通道
/// - `binding`: 该后端独占的实例句柄，供同代次 Worker 操作复用
///
/// 返回:
/// - 共享后端订阅句柄
pub(crate) async fn spawn_shared_backend(
    spec: ResolvedAcpSpec,
    launch: &BuiltinLaunchConfig,
    cwd: &str,
    events: tokio_mpsc::UnboundedSender<AcpEvent>,
    binding: &OnceLock<Client>,
) -> Result<BackendHandle> {
    let client = ensure_shared_client(cwd).await?;
    let _ = binding.set(client.clone());
    client
        .backend(spec, launch, events)
        .context("挂载共享 Agent 后端失败")
}

/// 【共享服务】【转发命令】持续向共享后端转发本地命令；收到关闭请求仅结束本地订阅，不停止服务端任务。
///
/// 参数:
/// - `handle`: 共享后端订阅句柄
/// - `cmd_rx`: 本地命令队列接收端
pub(crate) async fn pump_shared_commands(
    handle: BackendHandle,
    mut cmd_rx: tokio_mpsc::UnboundedReceiver<AcpCommand>,
) {
    while let Some(cmd) = cmd_rx.recv().await {
        // 1. 关闭窗口不能取消后台正在运行的任务，丢弃 Shutdown 并结束本地订阅
        if matches!(cmd, AcpCommand::Shutdown) {
            break;
        }
        handle.send(cmd);
    }
    // 2. 仅释放本地连接句柄，服务端会话与运行中任务继续存活
    drop(handle);
}
