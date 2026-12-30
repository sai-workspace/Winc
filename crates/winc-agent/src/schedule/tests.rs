//! 【Winc Agent】【计划执行回归】以隔离档案、脚本模型和真实文件验证执行边界。

use super::*;
use sai_core::kernel::ai::*;
use sai_core::kernel::personal::*;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};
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

struct Fixture {
    root: PathBuf,
    project: PathBuf,
    scheduler: BotRuntimeScheduler,
    config: BotConfig,
}

impl Fixture {
    /// 【Winc Agent】【隔离数据】无参数，返回一个只授权单个项目且有一项到期计划的测试环境。
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("winc-local-{}-{stamp}", std::process::id()));
        let project = root.join("project");
        fs::create_dir_all(&project).unwrap();
        let project = sai_core::paths::canonicalize_clean(&project).unwrap();
        let scheduler = BotRuntimeScheduler::new(
            BotStore::new(root.join("state/bots")),
            InboxStore::new(root.join("state/inbox.json")),
            SecretsBroker::new(root.join("state/vault.json")),
        );
        let mut config = BotConfig::new_workspace("daily", "日报", "").unwrap();
        config.workspaces = vec![project.clone()];
        config.memory_upkeep.enabled = false;
        config.automations.push(AutomationSpec {
            id: "status".into(),
            title: "构建报告".into(),
            prompt: "生成日报".into(),
            schedule: ScheduleSpec::WakeAt {
                at: config.created_at,
            },
            kind: AutomationKind::Routine,
            enabled: true,
            catch_up_on_wake: true,
            use_wake_gate: false,
            last_run_at: None,
        });
        let config = scheduler.bots.create_bot(config, "", "").unwrap().config;
        Self {
            root,
            project,
            scheduler,
            config,
        }
    }

    /// 【Winc Agent】【启动测试】传入 watch 值守模式和 cwd 目录，返回运行句柄，不使用用户配置。
    fn run(&self, watch: bool, cwd: &Path) -> ScheduleJob {
        let launch = BuiltinLaunchConfig {
            models_path: Some(self.root.join("models.json")),
            personal_root: Some(self.root.join("state")),
            ..Default::default()
        };
        ScheduleJob::spawn(
            self.scheduler.clone(),
            self.config.clone(),
            cwd.to_owned(),
            watch,
            launch,
            || {},
            || Arc::new(WriteRequest),
        )
        .unwrap()
    }
}

impl Drop for Fixture {
    /// 【Winc Agent】【清理测试】无参数，仅删除本用例创建的临时数据。
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// 【Winc Agent】【读取事件】从 job 等待下一条实际执行事件，超时则失败。
fn receive(job: &ScheduleJob) -> ScheduleEvent {
    job.events.recv_timeout(Duration::from_secs(5)).unwrap()
}

/// 【Winc Agent】【执行验收】无参数，验证值守停止、异步审批、原参数恢复和跨实例去重。
#[test]
fn review_and_resume_once() {
    let mut f = Fixture::new();
    let mut watch = f.run(true, &f.project);
    let ScheduleEvent::Checked(first) = receive(&watch) else {
        panic!("没有收到申请")
    };
    assert_eq!(first[0].status, RunStatus::AwaitingApproval, "{first:?}");
    watch.stop();
    assert!(watch.stopping());
    assert!(matches!(receive(&watch), ScheduleEvent::Stopped));
    let item = f.scheduler.inbox.list_pending_now(None).unwrap().remove(0);
    f.scheduler
        .inbox
        .resolve(&item.id, InboxResolutionKind::ApproveOnce, "winc")
        .unwrap();
    let path = f.project.join("report.txt");
    assert!(!path.exists());
    let job = f.run(false, &f.project);
    let ScheduleEvent::Checked(done) = receive(&job) else {
        panic!("缺少执行回执")
    };
    assert_eq!(done[0].status, RunStatus::Completed);
    assert!(matches!(receive(&job), ScheduleEvent::Stopped));
    assert_eq!(fs::read_to_string(&path).unwrap(), "日报");
    fs::write(&path, "手工更新").unwrap();
    f.config = f.scheduler.bots.load_bot("daily").unwrap().unwrap().config;
    let retry = f.run(false, &f.project);
    assert!(matches!(receive(&retry), ScheduleEvent::Checked(rows) if rows.is_empty()));
    assert!(matches!(receive(&retry), ScheduleEvent::Stopped));
    assert_eq!(fs::read_to_string(&path).unwrap(), "手工更新");
}

/// 【Winc Agent】【权限复核】无参数，验证跨目录和过期确认均不能认领任务。
#[test]
fn stale_or_unauthorized_run_never_claims_a_slot() {
    let f = Fixture::new();
    let root = sai_core::paths::canonicalize_clean(&f.root).unwrap();
    assert!(matches!(
        receive(&f.run(false, &root)),
        ScheduleEvent::Failed(_)
    ));
    let mut cfg = f.config.clone();
    cfg.automations[0].prompt = "已更改".into();
    f.scheduler.bots.save_config(&mut cfg).unwrap();
    assert!(
        matches!(receive(&f.run(true, &f.project)), ScheduleEvent::Failed(note) if note.contains("已变更"))
    );
    assert!(f.scheduler.run_receipts("daily").unwrap().is_empty());
    assert!(f.scheduler.inbox.list_pending_now(None).unwrap().is_empty());
}
