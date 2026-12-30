//! 【宿主桥接】【Worker 快照汇总与远程控制】按父会话隔离汇总本地运行时、守护进程与共享服务
//! 推送的 Worker 快照，并把发送、合并、停止、关闭、审批与选项请求路由到对应作用域。

use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::Result;

use crate::host::{AgentHost, AgentHostEvent, runtime};
use crate::{WorkerDetailSnapshot, WorkerRpcRequest, WorkerRpcResponse};

impl AgentHost {
    /// 【宿主桥接】【判断共享后端】返回指定规范后端是否由共享服务托管。
    ///
    /// 参数:
    /// - `backend_id`: 后端别名或规范标识
    ///
    /// 返回:
    /// - 共享后端实例返回 `true`
    pub fn is_shared_backend(&self, backend_id: &str) -> bool {
        let key = crate::backend_id::canonical_backend_id(backend_id);
        self.backends.get(&key).is_some_and(|entry| entry.shared)
    }

    /// 【宿主桥接】【判断共享会话】返回指定会话是否已登记为共享后端会话。
    ///
    /// 参数:
    /// - `session_id`: 会话 ID
    ///
    /// 返回:
    /// - 属于共享后端时返回 `true`
    pub fn is_shared_session(&self, session_id: &str) -> bool {
        self.shared_state.is_session(session_id)
    }

    /// 【宿主桥接】【判断作用域】返回父会话是否属于共享服务 Worker 作用域。
    ///
    /// 参数:
    /// - `parent_session_id`: 父会话 ID
    ///
    /// 返回:
    /// - 共享会话或已有共享 Worker 分组时返回 `true`
    pub(crate) fn is_shared_worker_parent(&self, parent_session_id: &str) -> bool {
        self.shared_state.is_session(parent_session_id)
    }

    /// 【共享服务】【绑定实例】核对父会话 parent 和 worker 归属，返回原订阅客户端；无有效订阅时拒绝转发。
    fn shared_worker_client(&self, parent: &str, worker: &str) -> Result<sai_client::Client> {
        let epoch = self.shared_state.worker_epoch(parent, worker);
        self.backends
            .values()
            .find(|entry| Some(entry.epoch) == epoch)
            .and_then(|entry| entry.binding.as_ref()?.get())
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Worker 已关闭或共享会话已断开，请重新接管"))
    }

    /// 【宿主桥接】【记录快照】接收服务端按父会话推送的 Worker 快照并覆盖对应分组。
    ///
    /// 参数:
    /// - `parent_session_id`: 快照所属父会话 ID
    /// - `workers`: 该父会话下的 Worker 详情快照
    pub fn record_shared_worker_snapshots(
        &self,
        parent_session_id: &str,
        workers: Vec<WorkerDetailSnapshot>,
    ) {
        self.shared_state
            .replace_workers(parent_session_id, workers);
    }

    /// 【宿主桥接】【返回分组】返回指定父会话的共享 Worker 快照副本。
    ///
    /// 参数:
    /// - `parent_session_id`: 父会话 ID
    ///
    /// 返回:
    /// - 命中共享分组时返回 `Some(list)`
    pub fn shared_worker_snapshots(
        &self,
        parent_session_id: &str,
    ) -> Option<Vec<WorkerDetailSnapshot>> {
        self.shared_state.workers_for(parent_session_id)
    }

    /// 【宿主桥接】【返回当前作用域快照】兼容旧调用方，守护进程 Bot 标签返回 Bot 快照，其余返回本地运行时快照。
    pub fn worker_snapshots(&self) -> Vec<WorkerDetailSnapshot> {
        if self.daemon_workers.active_bot_id.is_some() {
            return self.daemon_workers.snapshots();
        }
        self.local_worker_snapshots()
    }

    /// 【宿主桥接】【按会话返回快照】按父会话隔离返回当前应展示的 Worker 快照，避免跨父会话短 ID 冲突。
    ///
    /// 参数:
    /// - `parent_session_id`: 当前活跃父会话 ID；`None` 时回退本地运行时
    ///
    /// 返回:
    /// - 对应作用域的 Worker 快照列表
    pub fn worker_snapshots_for_session(
        &self,
        parent_session_id: Option<&str>,
    ) -> Vec<WorkerDetailSnapshot> {
        if self.daemon_workers.active_bot_id.is_some() {
            return self.daemon_workers.snapshots();
        }
        if let Some(parent) = parent_session_id {
            if let Some(workers) = self.shared_state.workers_for(parent) {
                return workers;
            }
            if self.shared_state.is_session(parent) {
                return Vec::new();
            }
        }
        self.local_worker_snapshots()
    }

    /// 返回进程内本地 `WorkerRuntime` 托管快照。
    pub fn local_worker_snapshots(&self) -> Vec<WorkerDetailSnapshot> {
        self.worker_runtime
            .as_ref()
            .map(|wr| wr.snapshots())
            .unwrap_or_default()
    }

    /// 回复指定托管 Worker 挂起的人工权限审批请求，按父会话作用域路由至守护进程、共享服务或本地运行时。
    ///
    /// 参数:
    /// - `parent_session_id`: 审批所属父会话 ID
    /// - `worker_id`: Worker 短 ID
    /// - `rpc_id`: 原始权限请求编号
    /// - `option_id`: 选中选项，`None` 表示拒绝
    pub fn answer_worker_permission(
        &self,
        parent_session_id: &str,
        worker_id: String,
        rpc_id: serde_json::Value,
        option_id: Option<String>,
    ) {
        // 1. 守护进程 Bot 作用域继续走既有 Bot Worker 审批接口
        if let Some(bot) = &self.daemon_workers.active_bot_id {
            if parent_session_id == format!("bot_{bot}") {
                self.try_answer_daemon_worker_permission(worker_id, rpc_id, option_id);
            }
            return;
        }
        // 2. 共享服务作用域把审批连同父会话 ID 转发给常驻后端
        if self.is_shared_worker_parent(parent_session_id) {
            let parent = parent_session_id.to_owned();
            if let Ok(rt) = runtime()
                && let Ok(client) = self.shared_worker_client(&parent, &worker_id)
            {
                rt.spawn(async move {
                    if let Err(err) = client
                        .answer_worker(&parent, worker_id, rpc_id, option_id)
                        .await
                    {
                        eprintln!("【共享服务】【Worker 审批】转发失败: {err:#}");
                    }
                });
            }
            return;
        }
        // 3. 本地运行时继续按短 ID 定向回复
        if let Some(wr) = &self.worker_runtime {
            wr.answer_permission(worker_id, rpc_id, option_id);
        }
    }

    /// 【宿主桥接】【追加指令】向 parent_session_id 所属的 target 投递 prompt，返回回执编号或目标失效错误。
    ///
    /// 参数:
    /// - `parent_session_id`: Worker 所属父会话 ID
    /// - `target`: Worker 短 ID
    /// - `prompt`: 待投递文本
    ///
    /// 返回:
    /// - 本地回执编号
    pub fn send_worker(
        &self,
        parent_session_id: &str,
        target: String,
        prompt: String,
    ) -> Result<u64> {
        static NEXT_SEND: AtomicU64 = AtomicU64::new(1);
        // 1. 共享服务作用域按父会话分组核对短 ID，禁止跨父会话命中同名 Worker
        if self.is_shared_worker_parent(parent_session_id) {
            let Some(workers) = self.shared_state.workers_for(parent_session_id) else {
                anyhow::bail!("Worker 已关闭或已切换所属会话");
            };
            if !workers
                .iter()
                .any(|w| w.summary.worker_id == target && w.summary.is_interactive())
            {
                anyhow::bail!("Worker 已关闭或已切换所属会话");
            }
            if prompt.trim().is_empty() {
                anyhow::bail!("Worker 消息不能为空");
            }
            let id = NEXT_SEND.fetch_add(1, Ordering::Relaxed);
            self.dispatch_worker_action(
                Some(parent_session_id.to_owned()),
                target.clone(),
                WorkerRpcRequest::Send {
                    target,
                    prompt,
                    wait: false,
                    timeout_secs: None,
                },
                Some(id),
            )?;
            return Ok(id);
        }
        // 2. 【宿主桥接】【核对归属】禁止在守护进程和本地运行时之间回退到同名 Worker
        let bot = crate::kernel::personal::extract_bot_id_from_session_key(parent_session_id);
        if bot.as_deref().map(str::to_ascii_lowercase) != self.daemon_workers.active_bot_id
            || !self.worker_snapshots().iter().any(|w| {
                w.summary.worker_id == target
                    && w.summary.parent_session_id == parent_session_id
                    && w.summary.is_interactive()
            })
        {
            anyhow::bail!("Worker 已关闭或已切换所属会话");
        }
        if prompt.trim().is_empty() {
            anyhow::bail!("Worker 消息不能为空");
        }
        // 3. 【宿主桥接】【分发消息】只等待投递结果，回复经现有快照同步
        let id = NEXT_SEND.fetch_add(1, Ordering::Relaxed);
        self.dispatch_worker_action(
            Some(parent_session_id.to_owned()),
            target.clone(),
            WorkerRpcRequest::Send {
                target,
                prompt,
                wait: false,
                timeout_secs: None,
            },
            Some(id),
        )?;
        Ok(id)
    }

    /// 【宿主桥接】【合并改动】按 squash 和 keep 选项合并 target 的隔离工作区，结果经事件返回。
    ///
    /// 参数:
    /// - `parent_session_id`: Worker 所属父会话 ID
    /// - `target`: Worker 短 ID
    /// - `squash`: 是否压缩提交
    /// - `keep`: 合并后是否保留工作区
    pub fn merge_worker(&self, parent_session_id: &str, target: String, squash: bool, keep: bool) {
        let _ = self.dispatch_worker_action(
            Some(parent_session_id.to_owned()),
            target.clone(),
            WorkerRpcRequest::Merge {
                target,
                squash,
                keep,
            },
            None,
        );
    }

    /// 【宿主桥接】【停止回合】取消 target 当前任务，结果经事件返回。
    ///
    /// 参数:
    /// - `parent_session_id`: Worker 所属父会话 ID
    /// - `target`: Worker 短 ID
    pub fn cancel_worker(&self, parent_session_id: &str, target: String) {
        let _ = self.dispatch_worker_action(
            Some(parent_session_id.to_owned()),
            target.clone(),
            WorkerRpcRequest::Cancel { target },
            None,
        );
    }

    /// 【宿主桥接】【关闭会话】关闭 target 并清理关联工作区，结果经事件返回。
    ///
    /// 参数:
    /// - `parent_session_id`: Worker 所属父会话 ID
    /// - `target`: Worker 短 ID
    pub fn close_worker(&self, parent_session_id: &str, target: String) {
        let _ = self.dispatch_worker_action(
            Some(parent_session_id.to_owned()),
            target.clone(),
            WorkerRpcRequest::Close {
                target: Some(target),
                all: false,
            },
            None,
        );
    }

    /// 【宿主桥接】【设置选项】向共享 Worker 提交模型/思考等级等配置项，成功结果由服务端快照同步。
    ///
    /// 参数:
    /// - `parent_session_id`: Worker 所属父会话 ID
    /// - `worker_id`: Worker 短 ID
    /// - `worker_session`: Worker 底层 ACP 会话 ID
    /// - `key`: 配置键
    /// - `value`: 配置值
    pub fn set_worker_option(
        &self,
        parent_session_id: &str,
        worker_id: String,
        worker_session: String,
        key: String,
        value: String,
    ) {
        let Ok(client) = self.shared_worker_client(parent_session_id, &worker_id) else {
            return;
        };
        let parent = parent_session_id.to_owned();
        let Ok(rt) = runtime() else {
            return;
        };
        rt.spawn(async move {
            if let Err(err) = client
                .worker_option(&parent, worker_id, worker_session, key, value)
                .await
            {
                eprintln!("【共享服务】【Worker 选项】转发失败: {err:#}");
            }
        });
    }

    /// 【共享服务】【派发控制】把 Worker 控制请求连同父会话 ID 发送至共享服务并回传操作结果事件。
    ///
    /// 参数:
    /// - `parent_session_id`: 父会话 ID
    /// - `worker_id`: Worker 短 ID
    /// - `request`: 标准化 Worker 控制请求
    /// - `send_id`: 可选发送回执编号
    ///
    /// 返回:
    /// - 后台任务派发成功返回 `Ok(())`
    pub(crate) fn dispatch_shared_worker_action(
        &self,
        parent_session_id: String,
        worker_id: String,
        request: WorkerRpcRequest,
        send_id: Option<u64>,
    ) -> Result<()> {
        let client = self.shared_worker_client(&parent_session_id, &worker_id)?;
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        rt.spawn(async move {
            let finish = move |ok: bool, message: String| {
                if out_tx
                    .send(AgentHostEvent::WorkerActionResult {
                        worker_id: worker_id.clone(),
                        send_id,
                        ok,
                        message,
                    })
                    .is_ok()
                {
                    (wake)();
                }
            };
            let (ok, message) = match client.worker(&parent_session_id, request).await {
                Ok(WorkerRpcResponse::Ok { message, .. })
                | Ok(WorkerRpcResponse::Sessions { message, .. }) => (true, message),
                Ok(WorkerRpcResponse::Err { message }) => (false, message),
                Err(err) => (false, format!("共享服务 Worker 请求失败：{err:#}")),
            };
            finish(ok, message);
        });
        Ok(())
    }
}
