//! 【宿主桥接】【AgentHost 后台异步任务派发】
//! 承接无需阻塞 GUI 主线程的异步后台任务：
//! 1. `/connect` 供应商模型列表拉取、单模型元数据补全与端到端连接测试；
//! 2. `models.dev` 模型/供应商 SVG 图标后台下载；
//! 3. 防重入合并的多后端磁盘历史会话异步扫描（`discover_sessions_async`）。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};

use anyhow::Result;
use tokio::runtime::Runtime;
use tokio::sync::mpsc as tokio_mpsc;

use crate::acp::AcpCommand;
#[cfg(test)]
use crate::acp::backend::BackendHandle;

/// 进程池中托管的单个实时后端驱动（支持后台异步非阻塞启动或直连句柄）。
pub(crate) enum BackendDriver {
    /// 后台 `spawn_blocking` 启动中的非阻塞命令转发通道（UI 主线程零等待 TLS 与进程拉起）
    Queued(tokio_mpsc::UnboundedSender<AcpCommand>),
    /// 仅记录下发指令的轻量内存测试桩通道（供上层离线单测验证协议顺序）
    Recording(std_mpsc::Sender<AcpCommand>),
    /// 同步直连句柄（供单元测试桩等无运行时直连场景复用）
    #[cfg(test)]
    Direct(BackendHandle),
}

impl BackendDriver {
    pub(crate) fn send(&self, cmd: AcpCommand) {
        match self {
            Self::Queued(tx) => {
                let _ = tx.send(cmd);
            }
            Self::Recording(tx) => {
                let _ = tx.send(cmd);
            }
            #[cfg(test)]
            Self::Direct(handle) => handle.send(cmd),
        }
    }

    pub(crate) fn shutdown_async(self, rt: &Runtime) {
        match self {
            Self::Queued(tx) => {
                let _ = tx.send(AcpCommand::Shutdown);
            }
            Self::Recording(tx) => {
                let _ = tx.send(AcpCommand::Shutdown);
            }
            #[cfg(test)]
            Self::Direct(handle) => {
                rt.spawn(async move {
                    handle.shutdown().await;
                });
            }
        }
        let _ = rt;
    }
}

use crate::connection_test::test_connection_with_request;
use crate::host::{AgentHost, AgentHostEvent, ConnectDiscoveryEvent, runtime};
use crate::kernel::ai::{RequestConfig, WireApi};
use crate::kernel::discovery::{
    ProtocolChoice, build_manual_model_entry, fetch_provider_models_with_request,
};
use crate::model_logos::{fetch_model_logo_svg, fetch_provider_logo_svg};
use crate::session_scan::discover_all_backend_sessions_fast;

/// 确保异常或提前退出时自动复位 `discovery_in_flight` 原子标志的 RAII 守卫。
struct InFlightGuard(Arc<AtomicBool>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

impl AgentHost {
    /// 返回当前是否已有在途的多后端磁盘会话扫描任务。
    pub fn is_session_discovery_in_flight(&self) -> bool {
        self.discovery_in_flight.load(Ordering::Acquire)
    }

    /// 【宿主桥接】【后台异步发现多后端历史会话】在 Tokio 阻塞线程池执行头尾截取快速扫描，
    /// 并发触发自动合并去重，完成后通过 `AgentHostEvent::DiscoveredSessions` 唤醒 GUI 主线程。
    ///
    /// 参数:
    /// - `builtin_sessions_dir`: 可选便携版内置会话目录（为空时扫描默认全局目录）
    /// - `max_per_backend`: 每个后端最多返回的会话数
    ///
    /// 返回:
    /// - 本次实际派发新任务返回 `Ok(true)`；已有在途任务自动合并跳过返回 `Ok(false)`
    ///
    /// # Errors
    ///
    /// 当后台异步运行时初始化失败时返回错误。
    pub fn discover_sessions_async(
        &self,
        builtin_sessions_dir: Option<PathBuf>,
        max_per_backend: usize,
    ) -> Result<bool> {
        if self
            .discovery_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Ok(false);
        }

        let rt = match runtime() {
            Ok(rt) => rt,
            Err(err) => {
                self.discovery_in_flight.store(false, Ordering::Release);
                return Err(err);
            }
        };
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        let flag = Arc::clone(&self.discovery_in_flight);
        let launch = self.launch.clone();
        rt.spawn(async move {
            let _guard = InFlightGuard(flag);
            // 1. 【宿主桥接】【磁盘扫描】在阻塞线程池执行头尾截取快速扫描
            let disk_dir = builtin_sessions_dir.clone();
            let mut sessions = tokio::task::spawn_blocking(move || {
                discover_all_backend_sessions_fast(disk_dir.as_deref(), max_per_backend)
            })
            .await
            .unwrap_or_default();
            // 2. 【共享服务】【在线会话】仅发现已运行共享服务并合入其在线普通会话，不自动拉起进程
            if !cfg!(test)
                && let Ok(client) = crate::host_shared::discover_shared_client().await
                && let Ok(list) = client.list(&launch, None).await
            {
                sessions.extend(list.into_iter().filter(|s| {
                    !s.session_id.trim().is_empty() && !s.session_id.starts_with("bot_")
                }));
            }
            if out_tx
                .send(AgentHostEvent::DiscoveredSessions(sessions))
                .is_ok()
            {
                (wake)();
            }
        });
        Ok(true)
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
        request: RequestConfig,
    ) -> Result<()> {
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        rt.spawn(async move {
            let result = fetch_provider_models_with_request(
                &provider_id,
                &base_url,
                &api_key,
                protocol,
                &request,
            )
            .await
            .map_err(|e| e.message);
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
        let wake = self.wake_coalesced_fn();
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
    #[allow(clippy::too_many_arguments)]
    pub fn test_connect_model(
        &self,
        request_id: u64,
        provider_id: String,
        base_url: String,
        api_key: String,
        api: WireApi,
        model_id: String,
        request: RequestConfig,
    ) -> Result<()> {
        let rt = runtime()?;
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        rt.spawn(async move {
            let result = test_connection_with_request(
                &provider_id,
                &base_url,
                &api_key,
                api,
                &model_id,
                request,
            )
            .await;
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
        let wake = self.wake_coalesced_fn();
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

    /// 【宿主桥接】【后台异步渐进扫描 `@` 工作区文件】避免键入 `@` 在大仓库中阻塞 GUI 主线程。
    ///
    /// 参数:
    /// - `cwd`: 目标工作区根目录
    /// - `generation`: `CompletionCache::mark_files_scanning` 分配的代际号
    ///
    /// 返回:
    /// - 派发成功返回 `Ok(())`
    ///
    /// # Errors
    ///
    /// 当后台异步运行时初始化失败时返回错误。
    pub fn scan_completion_files_async(&self, cwd: String, generation: u64) -> Result<()> {
        let rt = runtime()?;
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.completion_scan_cancel.lock()
            && let Some(prev) = guard.replace(Arc::clone(&cancel))
        {
            prev.store(true, Ordering::Relaxed);
        }
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        rt.spawn_blocking(move || {
            let cwd_cb = cwd.clone();
            let _ = sai_core::completion::scan_workspace_files_progressive(
                &cwd,
                &cancel,
                |files, complete| {
                    if out_tx
                        .send(AgentHostEvent::CompletionFiles {
                            cwd: cwd_cb.clone(),
                            generation,
                            files,
                            complete,
                        })
                        .is_ok()
                    {
                        (wake)();
                    }
                },
            );
        });
        Ok(())
    }

    /// 【宿主桥接】【后台异步单层扫描外部目录】供 `@C:\...` / `@/...` / `@~/...` / `@../...` 使用，
    /// 仅读取单个目录的直接子项并立即取消旧目录扫描，绝不阻塞 GUI 主线程。
    ///
    /// 参数:
    /// - `dir_key`: 规范化缓存键
    /// - `dir_path`: 待读取的目标目录路径
    /// - `generation`: `ExternalPathCompletionCache` 分配的单调代际号
    ///
    /// 返回:
    /// - 派发成功返回 `Ok(())`
    ///
    /// # Errors
    ///
    /// 当后台异步运行时初始化失败时返回错误。
    pub fn scan_external_dir_async(
        &self,
        dir_key: String,
        dir_path: PathBuf,
        generation: u64,
    ) -> Result<()> {
        let rt = runtime()?;
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut guard) = self.external_dir_scan_cancel.lock()
            && let Some(prev) = guard.replace(Arc::clone(&cancel))
        {
            prev.store(true, Ordering::Relaxed);
        }
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();
        rt.spawn_blocking(move || {
            let (entries, truncated) =
                crate::external_dir_scan::scan_external_dir_shallow(&dir_path, &cancel);
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let result = crate::external_dir_scan::ExternalDirScanResult {
                dir_key,
                generation,
                entries,
                truncated,
            };
            if out_tx
                .send(AgentHostEvent::ExternalDirEntries(result))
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
        let wake = self.wake_coalesced_fn();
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
}
