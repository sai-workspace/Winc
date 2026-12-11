//! 【宿主桥接】【Winc <-> sai 常驻守护进程后端】在 `AgentHost` 并发后端池中挂载规范标识为
//! `"daemon"` 的共享多会话附着后端，使 Winc GUI 与 `sai` TUI、微信、手机端实时共享同一
//! `sai daemon` 持久化 `bot_<id>` 及常驻会话，且 GUI 主线程全程零阻塞。

use std::path::PathBuf;

use anyhow::Result;
use sai_server::ipc::daemon_backend::spawn_daemon_backend;
use tokio::sync::mpsc as tokio_mpsc;

use crate::acp::backend::ResolvedAcpSpec;
use crate::acp::{AcpCommand, AcpEvent};
use crate::daemon_client::ensure_daemon_attach_client_async;
use crate::host::{AgentHost, AgentHostEvent, BackendDriver, ManagedBackend, runtime};
use crate::kernel::BuiltinLaunchConfig;

/// 构造规范的 `daemon` 后端规格元数据。
pub fn daemon_resolved_spec() -> ResolvedAcpSpec {
    ResolvedAcpSpec {
        program: "daemon".into(),
        args: Vec::new(),
        env: Vec::new(),
        label: "daemon".into(),
        raw_cmd: "daemon".into(),
        is_builtin: false,
    }
}

impl AgentHost {
    /// 【宿主桥接】【复用或后台附着 `sai daemon`】若池中已存在 `"daemon"` 后端则直接复用并设为当前激活后端；
    /// 否则在后台 Tokio 运行时异步探活或拉起 `sai daemon`（无 `sai` 环境自动回退 Winc 内嵌回环网关），
    /// 并建立多会话 WebSocket 附着后端，GUI 主线程立即返回零等待。
    ///
    /// 参数:
    /// - `cwd`: 若需新拉起守护进程时使用的默认工作区目录
    /// - `launch`: 兜底内嵌网关继承的内置内核配置
    ///
    /// 返回:
    /// - `(实例代际编号, daemon 规格, 是否本次新拉起)`
    pub fn ensure_daemon_backend(
        &mut self,
        cwd: String,
        launch: BuiltinLaunchConfig,
    ) -> Result<(u64, ResolvedAcpSpec, bool)> {
        let resolved = daemon_resolved_spec();
        if let Some(existing) = self.backends.get("daemon") {
            let epoch = existing.epoch;
            let spec_out = existing.spec.clone();
            self.active_backend = "daemon".into();
            self.launch = launch;
            return Ok((epoch, spec_out, false));
        }

        let rt = runtime()?;
        let _guard = rt.enter();
        self.next_epoch = self.next_epoch.wrapping_add(1).max(1);
        let epoch = self.next_epoch;
        let (acp_tx, mut acp_rx) = tokio_mpsc::unbounded_channel::<AcpEvent>();
        let (cmd_tx, mut cmd_rx) = tokio_mpsc::unbounded_channel::<AcpCommand>();
        let out_tx = self.tx.clone();
        let wake = self.wake_coalesced_fn();

        // 1. 在后台异步连接本机 sai daemon（或内嵌回环网关）并挂载统一 DaemonBackend
        let cwd_path = PathBuf::from(&cwd);
        let launch_bg = launch.clone();
        let acp_tx_err = acp_tx.clone();
        rt.spawn(async move {
            let client = match ensure_daemon_attach_client_async(cwd_path, launch_bg).await {
                Ok(c) => c,
                Err(err) => {
                    let _ = acp_tx_err.send(AcpEvent::Error(format!(
                        "连接本机 sai daemon 失败：{err}"
                    )));
                    return;
                }
            };
            let handle = spawn_daemon_backend(client, acp_tx);
            while let Some(cmd) = cmd_rx.recv().await {
                if matches!(cmd, AcpCommand::Shutdown) {
                    break;
                }
                handle.send(cmd);
            }
            handle.shutdown().await;
        });

        // 2. 启动事件转发泵，按代际编号投递至 GUI 主线程并触发合并唤醒
        rt.spawn(async move {
            while let Some(ev) = acp_rx.recv().await {
                if out_tx
                    .send(AgentHostEvent::Acp {
                        backend: "daemon".into(),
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

        self.backends.insert(
            "daemon".into(),
            ManagedBackend {
                spec: resolved.clone(),
                epoch,
                driver: BackendDriver::Queued(cmd_tx),
            },
        );
        self.launch = launch;
        self.active_backend = "daemon".into();
        Ok((epoch, resolved, true))
    }
}
