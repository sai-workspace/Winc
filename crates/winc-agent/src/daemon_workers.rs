//! 【宿主桥接】【Daemon 常驻 Bot Worker 增量同步与控制】
//! 当 Winc GUI 处于 `daemon` 常驻 Bot 会话标签（`bot_<id>`）时，以 `?since_version=` 轻量轮询
//! 拉取该 Bot 下属全部托管 Worker（含 `WorkerRuntime` 派生 `w-*` 与纳管活跃会话 `wa-*`）的完整
//! [`WorkerDetailSnapshot`]（含 `Transcript` 与挂起审批），并将 GUI 触发的停止、关闭、合并与
//! 权限审批动作路由至 `sai daemon`。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use crate::daemon_client::ensure_daemon_attach_client_async;
use crate::host::{AgentHost, AgentHostEvent, runtime};
use crate::{WorkerDetailSnapshot, WorkerRpcRequest, WorkerRpcResponse, WorkerRuntimeEvent};

/// 活跃 `daemon` Bot 标签下与 `sai daemon` 同步 Worker 快照的周期（版本未变时服务端直接返回 30 字节 `unchanged: true`）。
const DAEMON_WORKER_POLL_INTERVAL: Duration = Duration::from_millis(450);

/// 挂在 `AgentHost` 上的常驻 Bot Worker 同步状态。
#[derive(Default)]
pub(crate) struct DaemonWorkerSyncState {
    /// 当前绑定的常驻 Bot ID（如 `Some("sai-bot-01")`）；非 `daemon` Bot 标签时为 `None`
    pub(crate) active_bot_id: Option<String>,
    /// 【共享服务】【实例绑定】仅使用本次快照订阅的原始连接发送指令
    binding: Arc<OnceLock<sai_server::ipc::attach::AttachClient>>,
    /// 最近一次同步的守护进程 Worker 快照缓存
    pub(crate) cached_snapshots: Arc<RwLock<Vec<WorkerDetailSnapshot>>>,
    /// 后台同步循环取消标志
    cancel: Option<Arc<AtomicBool>>,
}

impl DaemonWorkerSyncState {
    /// 终止当前后台同步协程（若有）。
    pub(crate) fn stop(&mut self) {
        if let Some(flag) = self.cancel.take() {
            flag.store(true, Ordering::Release);
        }
    }

    /// 返回缓存的守护进程 Worker 快照副本。
    pub(crate) fn snapshots(&self) -> Vec<WorkerDetailSnapshot> {
        self.cached_snapshots
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

impl AgentHost {
    /// 【宿主桥接】【切换 Worker 数据源作用域】进入 `daemon` 常驻 Bot 标签时启动轻量 `since_version` 增量同步，
    /// 切回本地 `builtin` / ACP 标签时立即停止轮询并恢复本地 `WorkerRuntime` 快照视图。
    ///
    /// 参数:
    /// - `bot_id`: 目标常驻 Bot ID；传 `None` 表示切回本地 `WorkerRuntime`
    /// - `cwd`: 目标工作区目录（用于首次连接守护进程兜底）
    pub fn set_daemon_worker_scope(&mut self, bot_id: Option<String>, cwd: String) {
        let normalized = bot_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        if self.daemon_workers.active_bot_id == normalized {
            return;
        }
        // 1. 停止旧同步协程并切换当前作用域
        self.daemon_workers.stop();
        self.daemon_workers.active_bot_id = normalized.clone();
        self.daemon_workers.binding = Arc::default();
        // 【宿主桥接】【切换 Bot】独立缓存使上一个请求晚到时只能更新旧作用域
        self.daemon_workers.cached_snapshots = Arc::default();

        let Some(target_bot) = normalized else {
            // 切回本地后端：立即推送本地 WorkerRuntime 快照覆盖旧 daemon 列表
            let local = self.local_worker_snapshots();
            if self
                .tx
                .send(AgentHostEvent::Worker(
                    WorkerRuntimeEvent::SnapshotsChanged(local),
                ))
                .is_ok()
            {
                (self.wake_coalesced_fn())();
            }
            return;
        };

        // 2. 启动针对目标 Bot 的增量快照同步协程
        let Ok(rt) = runtime() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.daemon_workers.cancel = Some(Arc::clone(&cancel));
        let cache = Arc::clone(&self.daemon_workers.cached_snapshots);
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        let launch_bg = self.launch.clone();
        let cwd_path = PathBuf::from(cwd);
        let binding = Arc::clone(&self.daemon_workers.binding);

        rt.spawn(async move {
            let Ok(client) = ensure_daemon_attach_client_async(cwd_path, launch_bg).await else {
                return;
            };
            let _ = binding.set(client.clone());
            let mut last_version: Option<u64> = None;
            while !cancel.load(Ordering::Acquire) {
                match client
                    .list_bot_worker_snapshots(&target_bot, last_version)
                    .await
                {
                    Ok((ver, Some(list))) => {
                        last_version = Some(ver);
                        if let Ok(mut guard) = cache.write() {
                            *guard = list.clone();
                        }
                        if out_tx
                            .send(AgentHostEvent::Worker(
                                WorkerRuntimeEvent::SnapshotsChanged(list),
                            ))
                            .is_err()
                        {
                            break;
                        }
                        (wake)();
                    }
                    Ok((ver, None)) => {
                        last_version = Some(ver);
                    }
                    Err(_) => {}
                }
                tokio::time::sleep(DAEMON_WORKER_POLL_INTERVAL).await;
            }
        });
    }

    /// 若当前处于 `daemon` Bot 作用域，将权限审批答复路由至 `sai daemon` 并刷新快照。
    ///
    /// 返回:
    /// - 已路由至守护进程返回 `true`，需回退本地 `WorkerRuntime` 返回 `false`
    pub(crate) fn try_answer_daemon_worker_permission(
        &self,
        worker_id: String,
        rpc_id: serde_json::Value,
        option_id: Option<String>,
    ) -> bool {
        let Some(bot_id) = self.daemon_workers.active_bot_id.clone() else {
            return false;
        };
        let Ok(rt) = runtime() else {
            return true;
        };
        let cache = Arc::clone(&self.daemon_workers.cached_snapshots);
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        let Some(client) = self.daemon_workers.binding.get().cloned() else {
            return true;
        };
        // 【子代理】【严格匹配】拒绝选项不能因携带编号被解释为允许
        let Some(req) = self
            .daemon_workers
            .snapshots()
            .into_iter()
            .find(|s| s.summary.worker_id == worker_id)
            .and_then(|s| s.pending_permission)
            .filter(|r| r.rpc_id == rpc_id)
        else {
            return true;
        };
        let allow = option_id.as_ref().is_some_and(|id| {
            req.options
                .iter()
                .any(|o| &o.option_id == id && o.kind == "allow_once")
        });

        rt.spawn(async move {
            let _ = client
                .resolve_worker_request(&bot_id, &worker_id, &rpc_id, allow, option_id)
                .await;
            if let Ok((_, Some(list))) = client.list_bot_worker_snapshots(&bot_id, None).await {
                if let Ok(mut guard) = cache.write() {
                    *guard = list.clone();
                }
                if out_tx
                    .send(AgentHostEvent::Worker(
                        WorkerRuntimeEvent::SnapshotsChanged(list),
                    ))
                    .is_ok()
                {
                    (wake)();
                }
            }
        });
        true
    }

    /// 【宿主桥接】【分发控制动作】按父会话与 worker_id 路由 request，send_id 标记发送回执，返回是否成功启动任务
    ///
    /// 参数:
    /// - `parent_session_id`: Worker 所属父会话 ID，用于隔离共享服务短 ID
    /// - `worker_id`: Worker 短 ID
    /// - `request`: 标准化 Worker 控制请求
    /// - `send_id`: 可选发送回执编号
    pub(crate) fn dispatch_worker_action(
        &self,
        parent_session_id: Option<String>,
        worker_id: String,
        request: WorkerRpcRequest,
        send_id: Option<u64>,
    ) -> anyhow::Result<()> {
        // 1. 【共享服务】【隔离转发】父会话优先于前台标签，不把后台操作投给当前 Bot 的同名子任务
        let Some(parent) = parent_session_id.as_deref() else {
            anyhow::bail!("缺少 Worker 父会话");
        };
        if self.is_shared_worker_parent(parent) {
            return self.dispatch_shared_worker_action(
                parent.to_owned(),
                worker_id,
                request,
                send_id,
            );
        }
        let owner = crate::kernel::personal::extract_bot_id_from_session_key(parent);
        if owner.as_deref().map(str::to_ascii_lowercase) != self.daemon_workers.active_bot_id
            || !self.worker_snapshots().iter().any(|snapshot| {
                snapshot.summary.parent_session_id == parent
                    && snapshot.summary.worker_id == worker_id
            })
        {
            anyhow::bail!("Worker 已关闭或已切换所属会话");
        }
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        let target = worker_id.clone();
        let finish = move |ok, message| {
            if out_tx
                .send(AgentHostEvent::WorkerActionResult {
                    worker_id,
                    send_id,
                    ok,
                    message,
                })
                .is_ok()
            {
                (wake)();
            }
        };
        // 2. 【宿主桥接】【本地控制】复用 WorkerRuntime 的非阻塞派发通道
        let Some(bot_id) = self.daemon_workers.active_bot_id.clone() else {
            let Some(wr) = &self.worker_runtime else {
                anyhow::bail!("本地 Worker 运行时尚未启动");
            };
            let _guard = rt.enter();
            wr.dispatch_detached(
                request,
                Some(Box::new(move |resp| match resp {
                    WorkerRpcResponse::Ok { message, .. }
                    | WorkerRpcResponse::Sessions { message, .. } => finish(true, message),
                    WorkerRpcResponse::Err { message } => finish(false, message),
                })),
            );
            return Ok(());
        };

        // 3. 【宿主桥接】【远程控制】固定提交时的 Bot 与缓存，避免切换后更新另一个 Bot
        let cache = Arc::clone(&self.daemon_workers.cached_snapshots);
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        let Some(client) = self.daemon_workers.binding.get().cloned() else {
            anyhow::bail!("Bot 连接已断开，请重新接管");
        };
        rt.spawn(async move {
            let result = match request {
                WorkerRpcRequest::Send { prompt, .. } => {
                    crate::daemon_client::bot_worker_send(&client, &bot_id, &target, &prompt).await
                }
                WorkerRpcRequest::Cancel { .. } => {
                    client
                        .bot_worker_action(&bot_id, &target, "cancel", false, false)
                        .await
                }
                WorkerRpcRequest::Close { .. } => {
                    client
                        .bot_worker_action(&bot_id, &target, "close", false, false)
                        .await
                }
                WorkerRpcRequest::Merge { squash, keep, .. } => {
                    client
                        .bot_worker_action(&bot_id, &target, "merge", squash, keep)
                        .await
                }
                _ => anyhow::Result::Err(anyhow::anyhow!("不支持的 Worker 操作")),
            };
            let (ok, message) =
                result.unwrap_or_else(|err| (false, format!("Worker 操作失败：{err}")));
            finish(ok, message);
            if let Ok((_, Some(list))) = client.list_bot_worker_snapshots(&bot_id, None).await {
                if let Ok(mut guard) = cache.write() {
                    *guard = list.clone();
                }
                if out_tx
                    .send(AgentHostEvent::Worker(
                        WorkerRuntimeEvent::SnapshotsChanged(list),
                    ))
                    .is_ok()
                {
                    (wake)();
                }
            }
        });
        Ok(())
    }
}
