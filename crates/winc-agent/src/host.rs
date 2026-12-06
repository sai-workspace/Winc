//! 【宿主桥接】【Winc 桌面 Agent 宿主控制器】
//! 提供惰性初始化的 Tokio 多线程运行时、非阻塞事件唤醒泵、`builtin` 与外置 ACP 后端的
//! 零重启切换，以及 `/connect` 供应商模型异步发现通道，确保 Winc 冷启动零额外开销。

use std::sync::{Arc, OnceLock, mpsc as std_mpsc};

use anyhow::Result;
use tokio::runtime::{Builder as RuntimeBuilder, Runtime};
use tokio::sync::mpsc as tokio_mpsc;

use crate::acp::backend::{BackendHandle, ResolvedAcpSpec, resolve_acp_spec};
use crate::acp::{AcpCommand, AcpEvent};
use crate::kernel::BuiltinLaunchConfig;
use crate::kernel::ai::WireApi;
use crate::kernel::discovery::{
    DiscoveredModel, DiscoveredProviderResult, ProtocolChoice, build_manual_model_entry,
    fetch_provider_models,
};

static SHARED_RUNTIME: OnceLock<Result<Runtime, String>> = OnceLock::new();

/// 惰性初始化共享异步运行时（首次启动 Agent 或网络探测时创建，不影响 Winc IDE 冷启动耗时）。
fn runtime() -> Result<&'static Runtime> {
    let res = SHARED_RUNTIME.get_or_init(|| {
        RuntimeBuilder::new_multi_thread()
            .worker_threads(2)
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
}

/// 由 `AgentHost` 投递给 GUI 主线程的非阻塞事件封套。
#[derive(Debug)]
pub enum AgentHostEvent {
    /// 来自某代际（`epoch`）Agent 后端的 ACP 事件
    Acp {
        /// 后端代际编号，用于丢弃切换前旧后端的迟到事件
        epoch: u64,
        /// 协议事件载荷
        event: AcpEvent,
    },
    /// `/connect` 供应商模型异步发现结果
    Connect(ConnectDiscoveryEvent),
}

/// 运行期主后端宿主管理器（持有异步通道、后端代际、启动规格与 Winc 唤醒闭包）。
pub struct AgentHost {
    tx: std_mpsc::Sender<AgentHostEvent>,
    rx: std_mpsc::Receiver<AgentHostEvent>,
    wake: Arc<dyn Fn() + Send + Sync>,
    epoch: u64,
    backend: Option<BackendHandle>,
    current_spec: String,
    is_builtin: bool,
    launch: BuiltinLaunchConfig,
}

impl AgentHost {
    /// 构建未启动后台运行时的轻量宿主句柄（O(1) 开销，不创建线程池）。
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (tx, rx) = std_mpsc::channel();
        Self {
            tx,
            rx,
            wake,
            epoch: 0,
            backend: None,
            current_spec: "builtin".into(),
            is_builtin: true,
            launch: BuiltinLaunchConfig::default(),
        }
    }

    /// 返回当前激活的后端代际编号。
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// 返回当前主后端规范命令串（默认 `"builtin"`）。
    pub fn current_spec(&self) -> &str {
        &self.current_spec
    }

    /// 返回当前主后端是否为进程内内置内核。
    pub fn is_builtin(&self) -> bool {
        self.is_builtin
    }

    /// 判断后端句柄是否已就绪。
    pub fn is_started(&self) -> bool {
        self.backend.is_some()
    }

    /// 更新启动参数覆盖项（用于 Winc AI 设置变更后生效）。
    pub fn set_launch(&mut self, launch: BuiltinLaunchConfig) {
        self.launch = launch;
    }

    /// 获取最近一次启动参数覆盖项只读引用。
    pub fn launch(&self) -> &BuiltinLaunchConfig {
        &self.launch
    }

    /// 【宿主桥接】【启动或热切换主后端】按给定工作目录与后端规格启动新后端，
    /// 并递增 `epoch` 自动淘汰旧后端迟到事件。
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
        let rt = runtime()?;
        let _guard = rt.enter();

        // 1. 优雅关闭旧后端并递增代际
        if let Some(prev) = self.backend.take() {
            rt.spawn(async move {
                prev.shutdown().await;
            });
        }
        self.epoch = self.epoch.wrapping_add(1).max(1);
        let epoch = self.epoch;

        // 2. 解析目标后端规格并建立 Tokio -> std 唤醒桥接泵
        let resolved = resolve_acp_spec(spec, &self.current_spec);
        let (acp_tx, mut acp_rx) = tokio_mpsc::unbounded_channel::<AcpEvent>();
        let out_tx = self.tx.clone();
        let wake = self.wake.clone();
        rt.spawn(async move {
            while let Some(ev) = acp_rx.recv().await {
                if out_tx.send(AgentHostEvent::Acp { epoch, event: ev }).is_err() {
                    break;
                }
                (wake)();
            }
        });

        // 3. 拉起内置内核或外部 ACP 子进程
        let handle = if resolved.is_builtin {
            BackendHandle::spawn_builtin(cwd, Vec::new(), launch.clone(), acp_tx)?
        } else {
            BackendHandle::spawn_external_with_env(
                resolved.program.clone(),
                resolved.args.clone(),
                cwd,
                Vec::new(),
                acp_tx,
            )?
        };

        self.launch = launch;
        self.current_spec = resolved.raw_cmd.clone();
        self.is_builtin = resolved.is_builtin;
        self.backend = Some(handle);
        Ok((epoch, resolved))
    }

    /// 向当前激活后端投递一条协议命令（非阻塞）。
    pub fn send(&self, cmd: AcpCommand) {
        if let Some(backend) = &self.backend {
            backend.send(cmd);
        }
    }

    /// 非阻塞排出所有待处理宿主事件（仅保留当前 `epoch` 的 ACP 事件及 `/connect` 事件）。
    pub fn drain(&self) -> Vec<AgentHostEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match &ev {
                AgentHostEvent::Acp { epoch, .. } if *epoch != self.epoch => continue,
                _ => events.push(ev),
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

    /// 优雅关闭当前后端（如存在）。
    pub fn shutdown(&mut self) {
        if let Some(prev) = self.backend.take()
            && let Ok(rt) = runtime()
        {
            rt.spawn(async move {
                prev.shutdown().await;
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
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn host_starts_lazily_and_initializes_builtin_session() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let wakes_cb = wakes.clone();
        let mut host = AgentHost::new(Arc::new(move || {
            wakes_cb.fetch_add(1, Ordering::SeqCst);
        }));
        assert!(!host.is_started());
        assert!(host.drain().is_empty());

        let ws = std::env::temp_dir().join(format!("winc-agent-host-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&ws);
        let launch = BuiltinLaunchConfig {
            ephemeral: true,
            ..BuiltinLaunchConfig::default()
        };
        let (epoch, resolved) = host
            .start_backend(ws.to_string_lossy().into_owned(), Some("builtin"), launch)
            .expect("should start builtin backend");
        assert_eq!(epoch, 1);
        assert!(resolved.is_builtin);
        assert!(host.is_started());

        // 等待 Initialized 事件唤醒
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let mut saw_init = false;
        while std::time::Instant::now() < deadline {
            for ev in host.drain() {
                if let AgentHostEvent::Acp {
                    event: AcpEvent::Initialized { .. },
                    ..
                } = ev
                {
                    saw_init = true;
                }
            }
            if saw_init {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(saw_init, "AgentHost should receive Initialized from builtin kernel");
        assert!(wakes.load(Ordering::SeqCst) > 0);

        host.shutdown();
        let _ = std::fs::remove_dir_all(&ws);
    }
}
