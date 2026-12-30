//! 【Winc Agent】【计划测试宿主】在测试档案内使用固定工具调用，不打开供应商连接或真实后台服务。

use super::*;
use sai_core::kernel::ai::*;
use std::sync::mpsc::TryRecvError;
use tokio::sync::{mpsc as events, watch};

struct WriteRequest;

impl LlmClient for WriteRequest {
    /// 【Winc Agent】【离线回复】按上下文 context 返回一次写入申请和结束消息，沿用 model 的协议，不联网。
    fn stream<'a>(
        &'a self,
        model: &'a ModelSpec,
        context: &'a LlmContext,
        _: &'a StreamOptions,
        _: Option<events::UnboundedSender<StreamDelta>>,
        _: watch::Receiver<bool>,
    ) -> StreamFuture<'a> {
        let done = context
            .messages
            .iter()
            .any(|m| matches!(m, LlmMessage::ToolResult { .. }));
        Box::pin(async move {
            let block = if done {
                ContentBlock::Text {
                    text: "已完成".into(),
                }
            } else {
                ContentBlock::ToolCall {
                    id: "call-write".into(),
                    name: "write".into(),
                    arguments: serde_json::json!({"path":"report.txt","content":"日报"}),
                    raw_arguments: None,
                }
            };
            AssistantMessage {
                content: vec![block],
                api: model.api,
                provider: model.provider.clone(),
                model: model.id.clone(),
                usage: LlmUsage::default(),
                stop_reason: if done {
                    StopReason::Stop
                } else {
                    StopReason::ToolUse
                },
                error_message: None,
                timestamp: 1,
            }
        })
    }
}

/// 【Winc Agent】【离屏执行】使用 scheduler 所在的临时目录、确认的 config、cwd 和 watch 参数启动离线作业，事件到达时调用 wake，返回窗口句柄。
pub fn start(
    scheduler: BotRuntimeScheduler,
    config: BotConfig,
    cwd: PathBuf,
    watch: bool,
    wake: impl Fn() + Send + 'static,
) -> Result<ScheduleJob> {
    validate_start(&config, &cwd)?;
    let root = scheduler
        .bots
        .root()
        .parent()
        .ok_or_else(|| anyhow::anyhow!("缺少测试档案目录"))?;
    let launch = BuiltinLaunchConfig {
        models_path: Some(root.join("models.json")),
        personal_root: Some(root.to_owned()),
        ..Default::default()
    };
    let (job, tx, control) = ScheduleJob::new_pair(cwd.clone(), watch);
    std::thread::Builder::new()
        .name("winc-schedule".into())
        .spawn(move || {
            let poll = || -> Result<()> {
                let rt = runtime()?;
                let llm: Arc<dyn LlmClient> = Arc::new(WriteRequest);
                let mut first = true;
                loop {
                    // 1. 【Winc Agent】【范围复核】启动前核对确认快照；后续由内核重新读取计划和权限，拒绝同名新档案
                    match control.try_recv() {
                        Ok(()) | Err(TryRecvError::Disconnected) => return Ok(()),
                        Err(TryRecvError::Empty) => {}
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
