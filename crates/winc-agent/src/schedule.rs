//! 【Winc Agent】【本地计划】仅处理用户确认的一个 Bot 和一个工作目录，与聊天服务及窗口绘制解耦。

use crate::host::runtime;
use anyhow::{Result, ensure};
use sai_core::kernel::BuiltinLaunchConfig;
use sai_core::kernel::ai::{HttpLlmClient, LlmClient};
use sai_core::kernel::personal::{BotConfig, BotRuntimeScheduler, RunReceipt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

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

/// 【Winc Agent】【本地值守】窗口持有停止通道，关闭窗口后不再领取下一轮任务。
pub struct ScheduleJob {
    pub cwd: PathBuf,
    pub watch: bool,
    stop: Option<mpsc::Sender<()>>,
    events: mpsc::Receiver<ScheduleEvent>,
}

impl ScheduleJob {
    /// 【Winc Agent】【开始执行】按确认的档案、目录、值守模式和窗口配置启动，事件就绪调用 wake，返回窗口控制句柄。
    pub fn start(
        scheduler: BotRuntimeScheduler,
        config: BotConfig,
        cwd: PathBuf,
        watch: bool,
        launch: BuiltinLaunchConfig,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        Self::spawn(scheduler, config, cwd, watch, launch, wake, || {
            Arc::new(HttpLlmClient::new())
        })
    }

    /// 【Winc Agent】【调度线程】传入已确认的执行范围、回调和模型构造器，返回独立接收端，不占用 UI 或共享异步线程等待下一轮。
    fn spawn(
        scheduler: BotRuntimeScheduler,
        config: BotConfig,
        cwd: PathBuf,
        watch: bool,
        launch: BuiltinLaunchConfig,
        wake: impl Fn() + Send + 'static,
        client: impl FnOnce() -> Arc<dyn LlmClient> + Send + 'static,
    ) -> Result<Self> {
        ensure!(
            config.enabled && config.backend == "builtin",
            "需要启用使用内置后端的 Bot"
        );
        ensure!(
            cwd.is_absolute() && cwd.parent().is_some(),
            "请选择本地项目目录"
        );
        let (stop, control) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        let job = Self {
            cwd: cwd.clone(),
            watch,
            stop: Some(stop),
            events,
        };
        std::thread::Builder::new()
            .name("winc-schedule".into())
            .spawn(move || {
                let poll = || -> Result<()> {
                    let rt = runtime()?;
                    let llm = client();
                    let mut first = true;
                    loop {
                        // 1. 【Winc Agent】【范围复核】启动前核对确认快照；后续由内核重新读取计划和权限，拒绝同名新档案
                        if !matches!(control.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                            return Ok(());
                        }
                        let profile = scheduler
                            .bots
                            .load_bot(&config.id)?
                            .ok_or_else(|| anyhow::anyhow!("Bot 已移除"))?;
                        ensure!(
                            profile.config.created_at == config.created_at
                                && (!first || profile.config == config),
                            "Bot 配置已变更，请刷新后重新确认"
                        );
                        let path = checked_directory(&cwd)?;
                        // 2. 【Winc Agent】【执行到期任务】每轮复用内核的审批恢复、认领锁和脱敏回执，不从聊天文本重新推导操作
                        let receipts = rt.block_on(scheduler.run_due_once(
                            &config.id,
                            path,
                            llm.clone(),
                            launch.clone(),
                        ))?;
                        if first || !receipts.is_empty() {
                            if tx.send(ScheduleEvent::Checked(receipts)).is_err() {
                                return Ok(());
                            }
                            wake();
                        }
                        first = false;
                        // 3. 【Winc Agent】【安全停止】不得中途丢弃已认领的调用，窗口释放或手动停止都在本轮结算后生效
                        if !watch
                            || !matches!(
                                control.recv_timeout(Duration::from_secs(10)),
                                Err(mpsc::RecvTimeoutError::Timeout)
                            )
                        {
                            return Ok(());
                        }
                    }
                };
                let last = match poll() {
                    Ok(()) => ScheduleEvent::Stopped,
                    Err(error) => {
                        ScheduleEvent::Failed(scheduler.secrets.redact_output(&error.to_string()))
                    }
                };
                if tx.send(last).is_ok() {
                    wake();
                }
            })?;
        Ok(job)
    }

    /// 【Winc Agent】【停止值守】无参数，关闭控制端唤醒等待线程，不取消已开始的操作。
    pub fn stop(&mut self) {
        self.stop = None;
    }

    /// 【Winc Agent】【停止状态】无参数，返回是否等待最后一轮结算。
    pub fn stopping(&self) -> bool {
        self.stop.is_none()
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

/// 【Winc Agent】【目录固定】传入用户已看到的规范目录 cwd，拒绝链接改向、无效路径和不可逆转码，返回内核工作目录。
fn checked_directory(cwd: &Path) -> Result<&str> {
    ensure!(
        cwd.is_dir() && sai_core::paths::canonicalize_clean(cwd)? == cwd,
        "工作目录已变化，请重新选择"
    );
    cwd.to_str()
        .ok_or_else(|| anyhow::anyhow!("工作目录不是有效的 UTF-8 路径"))
}
