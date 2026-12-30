//! 【Winc Agent】【计划测试宿主】在测试档案内使用固定工具调用，不打开供应商连接。

use super::*;
use sai_core::kernel::ai::*;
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
    ScheduleJob::spawn(scheduler, config, cwd, watch, launch, wake, || {
        Arc::new(WriteRequest)
    })
}
