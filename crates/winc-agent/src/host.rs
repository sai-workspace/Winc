//! 【宿主桥接】【Winc 桌面 Agent 多内核并发宿主控制器】
//! 提供惰性初始化的 Tokio 多线程运行时、非阻塞事件唤醒泵、内置内核与多外置 ACP 后端的
//! 并发保活池，以及 `/connect` 供应商模型异步发现通道，确保 Winc 冷启动零额外开销且
//! 跨内核切换标签页时不销毁既有后端会话。

use std::collections::HashMap;
use std::sync::{Arc, OnceLock, mpsc as std_mpsc};

use anyhow::Result;
use tokio::runtime::{Builder as RuntimeBuilder, Runtime};
use tokio::sync::mpsc as tokio_mpsc;

use crate::acp::backend::{BackendHandle, ResolvedAcpSpec, resolve_acp_spec};
use crate::acp::{AcpCommand, AcpEvent};
use crate::connection_test::{ConnectionTestResult, test_provider_connection};
use crate::model_logos::{
    ModelLogoFetchResult, fetch_model_logo_svg, fetch_provider_logo_svg,
};
use crate::kernel::BuiltinLaunchConfig;
use crate::kernel::ai::WireApi;
use crate::kernel::discovery::{
    DiscoveredModel, DiscoveredProviderResult, ProtocolChoice, build_manual_model_entry,
    fetch_provider_models,
};
use crate::session_discovery::canonical_backend_id;
use crate::{
    WorkerDetailSnapshot, WorkerHostBridge, WorkerRpcRequest, WorkerRpcResponse,
    WorkerRuntimeEvent, WorkerRuntimeHandle,
};
use sai_core::WorkerRuntimeConfig;

static SHARED_RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();

/// 惰性初始化共享异步运行时（首次启动 Agent 或网络探测时创建，不影响 Winc IDE 冷启动耗时）。
///
/// 返回:
/// - 全局共享 Tokio 多线程运行时引用
fn runtime() -> Result<&'static Runtime> {
    let res = SHARED_RUNTIME.get_or_init(|| {
        RuntimeBuilder::new_multi_thread()
            .worker_threads(4)
            .thread_name("winc-agent-rt")
            .enable_all()
            .build()
            .map_err(|e| format!("初始化 winc-agent 异步运行时失败: {e}"))
    });
    match res {
        Ok(rt) => Ok(rt),
        Err(err) => Err(anyhow::anyhow!("{err}")),
    }
}

/// `/connect` 后台异步探测任务回传事件。
#[derive(Debug)]
pub enum ConnectDiscoveryEvent {
    /// 供应商模型列表拉取与公开目录元数据补全完成
    Fetched {
        /// 单调递增请求序号（用于丢弃过期异步结果）
        request_id: u64,
        /// 成功返回发现结果，失败返回可读错误文本
        result: std::result::Result<DiscoveredProviderResult, String>,
    },
    /// 手工输入单模型 ID 后的元数据补全完成
    ManualEnriched {
        /// 单调递增请求序号
        request_id: u64,
        /// 供应商 ID
        provider_id: String,
        /// 规范化 Base URL
        base_url: String,
        /// 线协议类型
        api: WireApi,
        /// 补全后的模型条目
        model: DiscoveredModel,
    },
    /// 单模型端到端连接测试完成
    Tested {
        /// 单调递增测试请求序号（与模型探测序号独立）
        request_id: u64,
        /// 成功返回延迟与回复摘要，失败返回可读错误文本
        result: std::result::Result<ConnectionTestResult, String>,
    },
}

/// 由 `AgentHost` 投递给 GUI 主线程的非阻塞事件封套。
#[derive(Debug)]
pub enum AgentHostEvent {
    /// 来自某后端实例（`backend`, `epoch`）的 ACP 事件
    Acp {
        /// 所属后端规范标识（如 `"builtin"` / `"agy"` / `"codex"` / `"claude"`）
        backend: String,
        /// 后端实例代际编号，用于淘汰同后端重启前的迟到事件
        epoch: u64,
        /// 协议事件载荷
        event: AcpEvent,
    },
    /// `/connect` 供应商模型异步发现结果
    Connect(ConnectDiscoveryEvent),
    /// 统一 `WorkerRuntime` 推送的托管 Worker 快照或待审批权限事件
    Worker(WorkerRuntimeEvent),
    /// GUI 直接触发的 Worker 控制操作（合并/停止/关闭）异步执行反馈
    WorkerActionResult {
        /// 目标 Worker ID
        worker_id: String,
        /// 操作是否成功
        ok: bool,
        /// 人类可读的结果提示
        message: String,
    },
    /// 后台从 `models.dev` 或本地缓存拉取模型 SVG 图标完成
    ModelLogoFetched {
        /// 规范化查询键（由 `model_logo_query_key` 生成）
        query_key: String,
        /// 拉取成功时返回图标标识与 SVG 文本，未命中或离线时为 `None`
        result: Option<ModelLogoFetchResult>,
    },
}

/// 进程池中托管的单个实时后端实例。
struct ManagedBackend {
    spec: ResolvedAcpSpec,
    epoch: u64,
    handle: BackendHandle,
}

/// 运行期多后端并发宿主管理器（维护按规范后端 ID 索引的进程池、当前前台后端与 Winc 唤醒闭包）。
pub struct AgentHost {
    tx: std_mpsc::Sender<AgentHostEvent>,
    rx: std_mpsc::Receiver<AgentHostEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    next_epoch: u64,
    backends: HashMap<String, ManagedBackend>,
    active_backend: String,
    launch: BuiltinLaunchConfig,
    /// 惰性初始化的统一无头 Worker 编排运行时（仅在首次启动 Agent 时拉起，零冷启动开销）
    worker_runtime: Option<WorkerRuntimeHandle>,
}

impl AgentHost {
    /// 构建未启动后台运行时的轻量宿主句柄（O(1) 开销，不创建线程池）。
    ///
    /// 参数:
    /// - `wake`: 收到异步事件时唤醒 GUI 事件循环的回调闭包
    ///
    /// 返回:
    /// - 空宿主控制器实例
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        crate::image_bridge::install();
        let (tx, rx) = std_mpsc::channel();
        Self {
            tx,
            rx,
            wake,
            next_epoch: 0,
            backends: HashMap::new(),
            active_backend: "builtin".into(),
            launch: BuiltinLaunchConfig::default(),
            worker_runtime: None,
        }
    }

    /// 返回当前激活后端的实例代际编号。
    pub fn epoch(&self) -> u64 {
        self.backends
            .get(&self.active_backend)
            .map_or(self.next_epoch, |b| b.epoch)
    }

    /// 返回当前激活后端的规范短标识（如 `"builtin"` / `"agy"` / `"codex"` / `"claude"`）。
    pub fn active_backend(&self) -> &str {
        &self.active_backend
    }

    /// 返回当前激活后端的规范命令串（默认 `"builtin"`）。
    pub fn current_spec(&self) -> &str {
        self.backends
            .get(&self.active_backend)
            .map_or(self.active_backend.as_str(), |b| b.spec.raw_cmd.as_str())
    }

    /// 返回当前激活后端是否为进程内内置内核。
    pub fn is_builtin(&self) -> bool {
        self.backends
            .get(&self.active_backend)
            .map_or(self.active_backend == "builtin", |b| b.spec.is_builtin)
    }

    /// 判断宿主池中是否已有任意已启动的后端实例。
    pub fn is_started(&self) -> bool {
        !self.backends.is_empty()
    }

    /// 判断指定规范后端 ID 是否已在宿主池中运行。
    ///
    /// 参数:
    /// - `backend_id`: 后端别名或规范标识
    ///
    /// 返回:
    /// - `true` 表示该后端句柄存活于进程池中
    pub fn is_backend_started(&self, backend_id: &str) -> bool {
        let key = canonical_backend_id(backend_id);
        self.backends.contains_key(&key)
    }

    /// 返回当前宿主池中所有在线后端的规范短标识列表。
    pub fn running_backends(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.backends.keys().cloned().collect();
        keys.sort();
        keys
    }

    /// 将宿主默认投递目标切换为指定后端（不关闭其他运行中的后端）。
    ///
    /// 参数:
    /// - `backend_id`: 目标后端别名或规范标识
    ///
    /// 返回:
    /// - 目标后端是否已在池中就绪
    pub fn set_active_backend(&mut self, backend_id: &str) -> bool {
        let key = canonical_backend_id(backend_id);
        self.active_backend = key.clone();
        self.backends.contains_key(&key)
    }

    /// 更新启动参数覆盖项（用于 Winc AI 设置变更后生效，同时同步给 `WorkerRuntime`）。
    ///
    /// 参数:
    /// - `launch`: 内置内核启动覆盖配置
    pub fn set_launch(&mut self, launch: BuiltinLaunchConfig) {
        if let Some(wr) = &self.worker_runtime {
            wr.update_launch(launch.clone());
        }
        self.launch = launch;
    }

    /// 惰性启动统一 `WorkerRuntime`，使其事件流通过宿主通道推送并唤醒 GUI。
    fn ensure_worker_runtime(&mut self, base_launch: &BuiltinLaunchConfig) -> Result<WorkerRuntimeHandle> {
        if let Some(existing) = &self.worker_runtime {
            existing.update_launch(base_launch.clone());
            return Ok(existing.clone());
        }
        let rt = runtime()?;
        let _guard = rt.enter();
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        let handle = WorkerRuntimeHandle::spawn(WorkerRuntimeConfig {
            default_acp_cmd: "builtin".into(),
            launch: base_launch.clone(),
            on_event: Some(Arc::new(move |ev| {
                if out_tx.send(AgentHostEvent::Worker(ev)).is_ok() {
                    (wake)();
                }
            })),
            ..WorkerRuntimeConfig::default()
        });
        self.worker_runtime = Some(handle.clone());
        Ok(handle)
    }

    /// 返回当前全部托管 Worker 的轻量只读快照（未启动运行时直接返回空列表）。
    pub fn worker_snapshots(&self) -> Vec<WorkerDetailSnapshot> {
        self.worker_runtime
            .as_ref()
            .map(WorkerRuntimeHandle::snapshots)
            .unwrap_or_default()
    }

    /// 回复指定托管 Worker 挂起的人工权限审批请求（非阻塞）。
    pub fn answer_worker_permission(
        &self,
        worker_id: String,
        rpc_id: serde_json::Value,
        option_id: Option<String>,
    ) {
        if let Some(wr) = &self.worker_runtime {
            wr.answer_permission(worker_id, rpc_id, option_id);
        }
    }

    /// 将指定隔离 Worktree Worker 的代码变更安全合并回源仓库（异步执行并通过 `WorkerActionResult` 回传）。
    pub fn merge_worker(&self, target: String, squash: bool, keep: bool) {
        self.dispatch_worker_action(
            target.clone(),
            WorkerRpcRequest::Merge {
                target,
                squash,
                keep,
            },
        );
    }

    /// 取消指定运行中 Worker 的当前回合（异步执行并回传反馈）。
    pub fn cancel_worker(&self, target: String) {
        self.dispatch_worker_action(target.clone(), WorkerRpcRequest::Cancel { target });
    }

    /// 关闭指定 Worker 并清理关联 Worktree（异步执行并回传反馈）。
    pub fn close_worker(&self, target: String) {
        self.dispatch_worker_action(
            target.clone(),
            WorkerRpcRequest::Close {
                target: Some(target),
                all: false,
            },
        );
    }

    /// 内部公共异步动作派发器：通过 `WorkerRuntimeHandle` 执行控制请求并唤醒 GUI 接收反馈。
    fn dispatch_worker_action(&self, worker_id: String, request: WorkerRpcRequest) {
        let Some(wr) = self.worker_runtime.clone() else {
            return;
        };
        let Ok(rt) = runtime() else {
            return;
        };
        let _guard = rt.enter();
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        wr.dispatch_detached(
            request,
            Some(Box::new(move |resp| {
                let (ok, message) = match resp {
                    WorkerRpcResponse::Ok { message, .. } => (true, message),
                    WorkerRpcResponse::Err { message } => (false, message),
                };
                if out_tx
                    .send(AgentHostEvent::WorkerActionResult {
                        worker_id,
                        ok,
                        message,
                    })
                    .is_ok()
                {
                    (wake)();
                }
            })),
        );
    }

    /// 获取最近一次启动参数覆盖项只读引用。
    pub fn launch(&self) -> &BuiltinLaunchConfig {
        &self.launch
    }

    /// 【宿主桥接】【按需复用或启动目标后端】若目标后端已在池中运行且命令一致则直接复用并设为当前激活后端；
    /// 否则仅拉起该目标后端实例，保持其他 ACP/内核后端并发存活。
    ///
    /// 参数:
    /// - `cwd`: 目标工作区目录
    /// - `spec`: 可选后端别名或自定义命令串
    /// - `launch`: 内置内核启动配置
    ///
    /// 返回:
    /// - `(实例代际编号, 解析后的规格, 是否本次新拉起)`
    ///
    /// # Errors
    ///
    /// 当 Tokio 运行时或目标后端进程启动失败时返回错误。
    pub fn ensure_backend(
        &mut self,
        cwd: String,
        spec: Option<&str>,
        launch: BuiltinLaunchConfig,
    ) -> Result<(u64, ResolvedAcpSpec, bool)> {
        // 1. 解析目标后端规格并命中已有同规格实例直接复用
        let resolved = resolve_acp_spec(spec, self.current_spec());
        let backend_id = resolved.label.clone();
        if let Some(existing) = self.backends.get(&backend_id)
            && existing.spec.raw_cmd == resolved.raw_cmd
        {
            let epoch = existing.epoch;
            let spec_out = existing.spec.clone();
            self.active_backend = backend_id;
            self.launch = launch;
            return Ok((epoch, spec_out, false));
        }

        // 2. 池中尚无该后端或命令串已变化时，仅拉起该后端并保留池内其他后端
        let (epoch, started_spec) = self.spawn_backend_entry(cwd, resolved, launch)?;
        Ok((epoch, started_spec, true))
    }

    /// 【宿主桥接】【启动或重启指定后端】强制拉起目标规格对应的后端实例并替换同 ID 旧实例，
    /// 不会影响进程池中其他不同后端的并发运行。
    ///
    /// 参数:
    /// - `cwd`: 目标工作区目录
    /// - `spec`: 可选后端别名或自定义命令串
    /// - `launch`: 内置内核启动配置
    ///
    /// 返回:
    /// - `(实例代际编号, 解析后的规格)`
    ///
    /// # Errors
    ///
    /// 当 Tokio 运行时或目标后端进程启动失败时返回错误。
    pub fn start_backend(
        &mut self,
        cwd: String,
        spec: Option<&str>,
        launch: BuiltinLaunchConfig,
    ) -> Result<(u64, ResolvedAcpSpec)> {
        let resolved = resolve_acp_spec(spec, self.current_spec());
        self.spawn_backend_entry(cwd, resolved, launch)
    }

    /// 内部公共启动逻辑：为单个规范后端分配新代际并建立 Tokio -> std 事件桥接泵。
    fn spawn_backend_entry(
        &mut self,
        cwd: String,
        resolved: ResolvedAcpSpec,
        launch: BuiltinLaunchConfig,
    ) -> Result<(u64, ResolvedAcpSpec)> {
        let rt = runtime()?;
        let _guard = rt.enter();
        let backend_id = resolved.label.clone();

        // 1. 分配单调代际号并建立异步事件桥接通道
        self.next_epoch = self.next_epoch.wrapping_add(1).max(1);
        let epoch = self.next_epoch;
        let (acp_tx, mut acp_rx) = tokio_mpsc::unbounded_channel::<AcpEvent>();
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        let pump_backend = backend_id.clone();

        // 2. 先拉起目标后端，确保启动失败时不影响同 ID 既有存活实例；内置内核自动挂载统一 WorkerRuntime 桥接
        let handle = if resolved.is_builtin {
            let mut effective_launch = launch.clone();
            if effective_launch.worker_bridge.is_none() {
                let wr = self.ensure_worker_runtime(&launch)?;
                effective_launch.worker_bridge = Some(Arc::new(wr) as Arc<dyn WorkerHostBridge>);
            }
            BackendHandle::spawn_builtin(cwd, Vec::new(), effective_launch, acp_tx)?
        } else {
            BackendHandle::spawn_external_with_env(
                resolved.program.clone(),
                resolved.args.clone(),
                cwd,
                Vec::new(),
                acp_tx,
            )?
        };

        rt.spawn(async move {
            while let Some(ev) = acp_rx.recv().await {
                if out_tx
                    .send(AgentHostEvent::Acp {
                        backend: pump_backend.clone(),
                        epoch,
                        event: ev,
                    })
                    .is_err()
                {
                    break;
                }
                (wake)();
            }
        });

        // 3. 写入进程池并优雅回收同 ID 的旧实例，其余后端保持运行
        if let Some(prev) = self.backends.insert(
            backend_id.clone(),
            ManagedBackend {
                spec: resolved.clone(),
                epoch,
                handle,
            },
        ) {
            rt.spawn(async move {
                prev.handle.shutdown().await;
            });
        }
        self.launch = launch;
        self.active_backend = backend_id;
        Ok((epoch, resolved))
    }

    /// 向当前激活后端投递一条协议命令（非阻塞）。
    ///
    /// 参数:
    /// - `cmd`: 待投递的 ACP 协议命令
    pub fn send(&self, cmd: AcpCommand) {
        if let Some(backend) = self.backends.get(&self.active_backend) {
            backend.handle.send(cmd);
        }
    }

    /// 向指定规范后端 ID 定向投递一条协议命令（非阻塞），不改动当前激活后端指针。
    ///
    /// 参数:
    /// - `backend_id`: 目标后端别名或规范标识
    /// - `cmd`: 待投递的 ACP 协议命令
    ///
    /// 返回:
    /// - `true` 表示目标后端存在且已投递
    pub fn send_to(&self, backend_id: &str, cmd: AcpCommand) -> bool {
        let key = canonical_backend_id(backend_id);
        if let Some(backend) = self.backends.get(&key) {
            backend.handle.send(cmd);
            true
        } else {
            false
        }
    }

    /// 从进程池中移除并关闭指定后端（用于断连清理，不影响其他并发后端）。
    ///
    /// 参数:
    /// - `backend_id`: 待移除的后端别名或规范标识
    pub fn remove_backend(&mut self, backend_id: &str) {
        let key = canonical_backend_id(backend_id);
        if let Some(prev) = self.backends.remove(&key)
            && let Ok(rt) = runtime()
        {
            rt.spawn(async move {
                prev.handle.shutdown().await;
            });
        }
    }

    /// 非阻塞排出所有待处理宿主事件（保留池中任意在线后端匹配当前代际的 ACP 事件及 `/connect` 事件）。
    ///
    /// 返回:
    /// - 有效的宿主事件列表
    pub fn drain(&self) -> Vec<AgentHostEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match &ev {
                AgentHostEvent::Acp { backend, epoch, .. } => {
                    let alive = self
                        .backends
                        .get(backend)
                        .is_some_and(|entry| entry.epoch == *epoch);
                    if alive {
                        events.push(ev);
                    }
                }
                AgentHostEvent::Connect(_)
                | AgentHostEvent::Worker(_)
                | AgentHostEvent::WorkerActionResult { .. }
                | AgentHostEvent::ModelLogoFetched { .. } => events.push(ev),
            }
        }
        events
    }

    /// 在后台异步执行 `/connect` 模型列表拉取与元数据补全。
    ///
    /// # Errors
    ///
    /// 当后台异步运行时初始化失败时返回错误。
    pub fn fetch_connect_models(
        &self,
        request_id: u64,
        provider_id: String,
        base_url: String,
        api_key: String,
        protocol: ProtocolChoice,
    ) -> Result<()> {
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        rt.spawn(async move {
            let result = fetch_provider_models(&provider_id, &base_url, &api_key, protocol)
                .await
                .map_err(|e| e.to_string());
            if out_tx
                .send(AgentHostEvent::Connect(ConnectDiscoveryEvent::Fetched {
                    request_id,
                    result,
                }))
                .is_ok()
            {
                (wake)();
            }
        });
        Ok(())
    }

    /// 在后台异步补全手工输入的单模型公开目录元数据。
    ///
    /// # Errors
    ///
    /// 当后台异步运行时初始化失败时返回错误。
    pub fn enrich_manual_model(
        &self,
        request_id: u64,
        provider_id: String,
        base_url: String,
        api: WireApi,
        model_id: String,
    ) -> Result<()> {
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        rt.spawn(async move {
            let model = build_manual_model_entry(&model_id).await;
            if out_tx
                .send(AgentHostEvent::Connect(
                    ConnectDiscoveryEvent::ManualEnriched {
                        request_id,
                        provider_id,
                        base_url,
                        api,
                        model,
                    },
                ))
                .is_ok()
            {
                (wake)();
            }
        });
        Ok(())
    }

    /// 【宿主桥接】【异步测试模型连接】在后台异步发起一次极简多协议推理探测并回传延迟或错误信息。
    ///
    /// 参数:
    /// - `request_id`: 单调递增测试请求编号
    /// - `provider_id`: 供应商 ID
    /// - `base_url`: 接口基础地址
    /// - `api_key`: API Key 或环境变量占位
    /// - `api`: 目标线协议
    /// - `model_id`: 待测试模型 ID
    ///
    /// 返回:
    /// - 任务派发成功返回 `Ok(())`
    ///
    /// # Errors
    ///
    /// 当后台异步运行时初始化失败时返回错误。
    pub fn test_connect_model(
        &self,
        request_id: u64,
        provider_id: String,
        base_url: String,
        api_key: String,
        api: WireApi,
        model_id: String,
    ) -> Result<()> {
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        rt.spawn(async move {
            let result =
                test_provider_connection(&provider_id, &base_url, &api_key, api, &model_id).await;
            if out_tx
                .send(AgentHostEvent::Connect(ConnectDiscoveryEvent::Tested {
                    request_id,
                    result,
                }))
                .is_ok()
            {
                (wake)();
            }
        });
        Ok(())
    }

    /// 【宿主桥接】【异步获取模型图标】在后台查询本地磁盘缓存与 `models.dev` 获取模型 SVG 图标。
    ///
    /// 参数:
    /// - `query_key`: 规范化查询键
    /// - `raw_model_id`: 原始模型 ID
    /// - `display_name`: 界面模型展示名称
    /// - `backend_id`: 当前规范后端标识
    ///
    /// 返回:
    /// - 任务派发成功返回 `Ok(())`
    ///
    /// # Errors
    ///
    /// 当后台异步运行时初始化失败时返回错误。
    pub fn fetch_model_logo(
        &self,
        query_key: String,
        raw_model_id: String,
        display_name: String,
        backend_id: String,
    ) -> Result<()> {
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        rt.spawn(async move {
            let result = fetch_model_logo_svg(&raw_model_id, &display_name, &backend_id).await;
            if out_tx
                .send(AgentHostEvent::ModelLogoFetched { query_key, result })
                .is_ok()
            {
                (wake)();
            }
        });
        Ok(())
    }

    /// 【宿主桥接】【异步获取供应商图标】在后台查询本地缓存与 `models.dev` 获取供应商 SVG 图标。
    pub fn fetch_provider_logo(
        &self,
        query_key: String,
        provider_id: String,
        display_name: String,
        base_url: String,
    ) -> Result<()> {
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        rt.spawn(async move {
            let result = fetch_provider_logo_svg(&provider_id, &display_name, &base_url).await;
            if out_tx
                .send(AgentHostEvent::ModelLogoFetched { query_key, result })
                .is_ok()
            {
                (wake)();
            }
        });
        Ok(())
    }

    /// 优雅关闭进程池中的所有后端实例与统一 Worker 运行时。
    pub fn shutdown(&mut self) {
        if let Some(wr) = self.worker_runtime.take() {
            wr.shutdown_all();
        }
        let drained: Vec<ManagedBackend> = self.backends.drain().map(|(_, v)| v).collect();
        if drained.is_empty() {
            return;
        }
        if let Ok(rt) = runtime() {
            rt.spawn(async move {
                for entry in drained {
                    entry.handle.shutdown().await;
                }
            });
        }
    }
}

impl Drop for AgentHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
