//! 【Winc Agent】【后台计划】显式按用户确认的 Bot 和工作目录提交到常驻后端，
//! 客户端关闭不停止值守；支持查询、停止和终态读取，不复用聊天权限。

use crate::host::runtime;
use anyhow::{Result, ensure};
use sai_core::kernel::{
    BuiltinLaunchConfig,
    personal::{BotConfig, BotRuntimeScheduler, RunReceipt},
};
pub use sai_protocol::schedules::ScheduleJobSnapshot;
use sai_protocol::{
    Launch,
    schedules::{ScheduleRequest, ScheduleResponse},
};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::Duration;

mod service;

#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
#[cfg(test)]
mod tests;

/// 【Winc Agent】【计划事件】回执只表示本轮变化；停止事件不代替工具结果。
pub enum ScheduleEvent {
    Checked(Vec<RunReceipt>),
    Stopped,
    Failed(String),
}

/// 【Winc Agent】【事件通道】把后台监控线程的事件安全送回窗口线程并唤醒界面。
pub(super) struct Channel {
    tx: mpsc::Sender<ScheduleEvent>,
    wake: Box<dyn Fn() + Send>,
}

impl Channel {
    /// 【Winc Agent】【投递事件】传入事件，接收端仍存在时发送并唤醒窗口，返回是否发送成功。
    pub(super) fn send(&self, event: ScheduleEvent) -> bool {
        if self.tx.send(event).is_ok() {
            (self.wake)();
            true
        } else {
            false
        }
    }
}

/// 【Winc Agent】【后台值守】窗口保留停止入口和事件接收端，退出客户端不会停止后台任务。
pub struct ScheduleJob {
    pub cwd: PathBuf,
    pub watch: bool,
    stop: Option<mpsc::Sender<()>>,
    stopping: Arc<AtomicBool>,
    events: mpsc::Receiver<ScheduleEvent>,
}

impl ScheduleJob {
    /// 【Winc Agent】【开始执行】按确认的档案、目录、值守模式和启动配置提交后台任务，返回窗口控制句柄。
    pub fn start(
        scheduler: BotRuntimeScheduler,
        config: BotConfig,
        cwd: PathBuf,
        watch: bool,
        launch: BuiltinLaunchConfig,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        validate_start(&config, &cwd)?;
        let launch = Launch::try_from(&launch)?;
        // 1. 【Winc Agent】【重连查询】若后台已有同 Bot 活动任务，只有目录和值守模式一致才挂接
        let existing = probe_active(&config.id);
        if let Some(snapshot) = &existing {
            ensure!(
                snapshot.cwd == cwd && snapshot.watch == watch,
                "该 Bot 已有不同的后台计划任务，请先停止或查询状态核对"
            );
        }
        let (actual_cwd, actual_watch) = existing
            .as_ref()
            .map(|snapshot| (snapshot.cwd.clone(), snapshot.watch))
            .unwrap_or((cwd.clone(), watch));
        let (job, tx, stop_rx) = Self::new_pair(actual_cwd.clone(), actual_watch);
        let bin = crate::daemon_client::resolve_sai_binary();
        let bot = config.id.clone();
        // 2. 【Winc Agent】【后台客户端】独立线程发现或启动服务并持续监控任务，不阻塞 UI
        Self::spawn_monitor(
            scheduler,
            bot,
            Some(config),
            bin,
            actual_cwd,
            actual_watch,
            Some(launch),
            existing,
            stop_rx,
            tx,
            wake,
        )?;
        Ok(job)
    }

    /// 【Winc Agent】【挂接任务】传入已运行的后台任务快照，仅发现既有服务并持续查询，不启动新服务或重发 Start。
    pub fn attach(
        scheduler: BotRuntimeScheduler,
        snapshot: ScheduleJobSnapshot,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let cwd = snapshot.cwd.clone();
        let watch = snapshot.watch;
        let bot = snapshot.bot.clone();
        let (job, tx, stop_rx) = Self::new_pair(cwd.clone(), watch);
        let bin = crate::daemon_client::resolve_sai_binary();
        Self::spawn_monitor(
            scheduler,
            bot,
            None,
            bin,
            cwd,
            watch,
            None,
            Some(snapshot),
            stop_rx,
            tx,
            wake,
        )?;
        Ok(job)
    }

    /// 【Winc Agent】【启动监控线程】传入确认参数和事件通道，独立线程运行后台监控并回传失败摘要。
    #[allow(clippy::too_many_arguments)]
    fn spawn_monitor(
        scheduler: BotRuntimeScheduler,
        bot: String,
        config: Option<BotConfig>,
        bin: PathBuf,
        cwd: PathBuf,
        watch: bool,
        launch: Option<Launch>,
        attach: Option<ScheduleJobSnapshot>,
        stop_rx: mpsc::Receiver<()>,
        tx: mpsc::Sender<ScheduleEvent>,
        wake: impl Fn() + Send + 'static,
    ) -> Result<()> {
        std::thread::Builder::new()
            .name(format!("winc-schedule-{bot}"))
            .spawn(move || {
                let channel = Channel {
                    tx,
                    wake: Box::new(wake),
                };
                let outcome = runtime().and_then(|rt| {
                    rt.block_on(service::monitor(
                        scheduler.clone(),
                        bot,
                        config,
                        bin,
                        cwd,
                        watch,
                        launch,
                        attach,
                        stop_rx,
                        &channel,
                    ))
                });
                if let Err(error) = outcome {
                    let message = scheduler.secrets.redact_output(&error.to_string());
                    let _ = channel.send(ScheduleEvent::Failed(message));
                }
            })?;
        Ok(())
    }

    /// 【Winc Agent】【创建通道】传入目录和值守模式，返回窗口句柄、事件发送端和停止接收端。
    fn new_pair(
        cwd: PathBuf,
        watch: bool,
    ) -> (Self, mpsc::Sender<ScheduleEvent>, mpsc::Receiver<()>) {
        let (stop, control) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let job = Self {
            cwd,
            watch,
            stop: Some(stop),
            stopping: Arc::new(AtomicBool::new(false)),
            events,
        };
        (job, tx, control)
    }

    /// 【Winc Agent】【停止值守】无参数，仅发送显式停止信号；丢弃句柄或关闭窗口不会停止后台任务。
    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            self.stopping.store(true, Ordering::SeqCst);
            let _ = stop.send(());
        }
    }

    /// 【Winc Agent】【停止状态】无参数，返回是否已请求停止并等待当前轮结算。
    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    /// 【Winc Agent】【接收事件】无参数，返回下一条已就绪的消息；调用方收到终态后移除句柄。
    pub fn next_event(&self) -> Option<ScheduleEvent> {
        match self.events.try_recv() {
            Ok(event) => Some(event),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(ScheduleEvent::Failed("执行器中断，请刷新核对回执".into()))
            }
        }
    }
}

/// 【Winc Agent】【启动校验】传入确认的配置和目录，确认内置后端启用且目录为有效的本地项目路径。
fn validate_start(config: &BotConfig, cwd: &Path) -> Result<()> {
    ensure!(
        config.enabled && config.backend == "builtin",
        "需要启用使用内置后端的 Bot"
    );
    ensure!(
        cwd.is_absolute() && cwd.parent().is_some(),
        "请选择本地项目目录"
    );
    Ok(())
}

/// 【Winc Agent】【目录固定】传入用户已看到的规范目录 cwd，拒绝链接改向、无效路径和不可逆转码，返回内核工作目录。
#[cfg(any(test, feature = "test-support"))]
pub(super) fn checked_directory(cwd: &Path) -> Result<&str> {
    ensure!(
        cwd.is_dir() && sai_core::paths::canonicalize_clean(cwd)? == cwd,
        "工作目录已变化，请重新选择"
    );
    cwd.to_str()
        .ok_or_else(|| anyhow::anyhow!("工作目录不是有效的 UTF-8 路径"))
}

/// 【Winc Agent】【活动任务探测】传入 Bot 标识，短时查询既有后台服务，返回仍在运行的任务快照。
fn probe_active(bot: &str) -> Option<ScheduleJobSnapshot> {
    let rt = runtime().ok()?;
    rt.block_on(async {
        tokio::time::timeout(Duration::from_millis(300), async {
            let client = sai_client::Client::discover().await.ok()?;
            let response = client
                .schedule(ScheduleRequest::Status {
                    bot: bot.to_owned(),
                })
                .await
                .ok()?;
            let ScheduleResponse::Snapshot { job } = response else {
                return None;
            };
            job.filter(ScheduleJobSnapshot::is_active)
        })
        .await
        .ok()
        .flatten()
    })
}

/// 【Winc Agent】【查询活动任务】无参数，仅发现既有后台服务并列出活动任务，不自动启动服务。
pub fn probe_active_jobs() -> Result<Vec<ScheduleJobSnapshot>> {
    let rt = runtime()?;
    rt.block_on(async {
        tokio::time::timeout(Duration::from_millis(800), async {
            let client = sai_client::Client::discover().await?;
            match client.schedule(ScheduleRequest::Jobs).await? {
                ScheduleResponse::Jobs { jobs } => Ok(jobs
                    .into_iter()
                    .filter(ScheduleJobSnapshot::is_active)
                    .collect()),
                _ => Err(anyhow::anyhow!("后台服务返回了意外的任务列表响应")),
            }
        })
        .await
        .map_err(|_| anyhow::anyhow!("查询后台计划任务超时"))?
    })
}
