//! 【Winc Agent】【Bot 概览】异步读取当前 Bot 的共享事项，切换时丢弃上一份接收端。

use std::sync::mpsc::{self, Receiver, TryRecvError};

use super::{App, UserEvent};
use winc_agent::kernel::personal::{
    BotRuntimeScheduler, BotStore,
    items::{self, Item, Status},
    redact_secrets,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BotSection {
    #[default]
    Items,
    Inbox,
    Schedule,
}

#[derive(Default)]
pub(crate) struct BotDetails {
    pub(crate) inbox: Vec<(String, String)>,
    pub(crate) schedule: Vec<(String, String)>,
    pub(crate) profile: String,
    pub(crate) preferences: winc_agent::kernel::personal::preferences::BotPreferences,
}

impl BotDetails {
    /// 【Winc Agent】【读取概览】从 scheduler 获取 id 对应的待处理、自动化和档案信息，返回当前 Bot 的摘要。
    pub(crate) fn read(scheduler: &BotRuntimeScheduler, id: &str) -> Self {
        let pending = scheduler.inbox.list_pending_now(Some(id));
        let inbox = match &pending {
            Ok(rows) => rows
                .iter()
                .map(|row| (redact_secrets(&row.title), redact_secrets(&row.detail)))
                .collect(),
            Err(_) => vec![("读取待处理列表失败".into(), "请刷新重试".into())],
        };
        let mut schedule = Vec::new();
        let mut recent = Vec::new();
        let mut preferences = Default::default();
        let profile = scheduler
            .bots
            .load_bot(id)
            .ok()
            .flatten()
            .map(|bot| {
                let config = bot.config;
                // 【Winc Agent】【计划概览】先显示最近回执，单次任务离开待执行队列后仍然可见
                match super::personal_panel::Report::read(scheduler, &config) {
                    Ok(rows) => {
                        let pending = pending.as_deref().unwrap_or_default();
                        recent = rows;
                        for row in &recent {
                            schedule.push((
                                format!("{} · {}", row.status(pending), row.title),
                                row.run
                                    .scheduled_at
                                    .format("计划时间  %m-%d %H:%M UTC")
                                    .to_string(),
                            ));
                        }
                    }
                    Err(message) => schedule.push((message, "请刷新重试".into())),
                }
                preferences = config.preferences;
                let backend = config
                    .model
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or(&config.backend);
                format!(
                    "{}   ·   {}",
                    backend,
                    super::personal_panel::bot_mode_label_zh(config.permission_mode)
                )
            })
            .unwrap_or_default();
        match scheduler.list_up_next_now() {
            Ok(rows) => schedule.extend(
                rows.into_iter()
                    .filter(|row| row.bot_id == id && !recent.iter().any(|r| r.covers(row)))
                    .map(|row| {
                        let label = if std::time::SystemTime::from(row.next_fire_at)
                            <= std::time::SystemTime::now()
                        {
                            "到期"
                        } else {
                            "下次"
                        };
                        (
                            row.title,
                            format!("{label}  {}", row.next_fire_at.format("%m-%d %H:%M UTC")),
                        )
                    }),
            ),
            Err(_) => schedule.push(("读取自动化列表失败".into(), "请刷新重试".into())),
        }
        Self {
            inbox,
            schedule,
            profile,
            preferences,
        }
    }
}

type Snapshot = (Result<Vec<Item>, String>, BotDetails);

#[derive(Default)]
pub(crate) struct BotOverview {
    pub(crate) owner: Option<String>,
    pub(crate) visible: Option<bool>,
    pub(crate) section: BotSection,
    pub(crate) details: BotDetails,
    pub(crate) page: usize,
    pub(crate) selected: Option<u64>,
    pub(crate) items: Vec<Item>,
    pub(crate) error: Option<String>,
    pending: Option<Receiver<Snapshot>>,
}

impl BotOverview {
    /// 【Winc Agent】【事项布局】根据可用宽度 width 返回是否默认展示侧栏，用户选择优先。
    pub(crate) fn shown(&self, width: f32) -> bool {
        self.visible.unwrap_or(width >= 810.0)
    }

    /// 【Winc Agent】【事项状态】无参数，返回是否正在后台读取事项。
    pub(crate) fn loading(&self) -> bool {
        self.pending.is_some()
    }

    /// 【Winc Agent】【事项分组】按 status 返回显示顺序和中文组名。
    pub(crate) fn group(status: Status) -> (u8, &'static str) {
        match status {
            Status::NeedsYou => (0, "需要你处理"),
            Status::InProgress => (1, "进行中"),
            Status::Waiting => (2, "等待中"),
            Status::Todo => (3, "计划中"),
            Status::Done => (4, "已完成"),
            Status::Cancelled => (5, "已取消"),
        }
    }

    /// 【Winc Agent】【读取事项】使用 store 读取 id 对应清单，返回按状态和更新时间排序的结果。
    pub(crate) fn read(store: &BotStore, id: &str) -> Result<Vec<Item>, String> {
        let mut items =
            items::list(store, id).map_err(|_| "读取事项失败，请刷新重试".to_owned())?;
        items.sort_by_key(|item| {
            (
                Self::group(item.status).0,
                std::cmp::Reverse(item.updated_at),
            )
        });
        Ok(items)
    }
}

impl App {
    /// 【Winc Agent】【事项刷新】切换 Bot 时重建接收端，force 指定是否刷新同一个 Bot，无返回值。
    pub(super) fn refresh_bot_overview(&mut self, force: bool) {
        let owner = self
            .agent_workspace_mode()
            .then(|| self.agent.active_bot.as_ref().map(|b| b.0.clone()))
            .flatten();
        if self.agent_workspace_mode() && self.agent.workspace_ui.overview.owner != owner {
            // 1. 【Winc Agent】【右侧工具】切换 Bot 时重新分配文件树和事项面板的空间
            self.agent.workspace_ui.overview.visible = None;
            self.relayout();
        }
        let panel = &mut self.agent.workspace_ui.overview;
        if panel.owner != owner {
            *panel = BotOverview {
                owner: owner.clone(),
                ..Default::default()
            };
        } else if !force || panel.loading() {
            return;
        }
        let Some(id) = owner else {
            return;
        };
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        panel.pending = Some(rx);
        panel.error = None;
        if std::thread::Builder::new()
            .name("bot-items".into())
            .spawn(move || {
                let scheduler = BotRuntimeScheduler::default_scheduler();
                let data = (
                    BotOverview::read(&scheduler.bots, &id),
                    BotDetails::read(&scheduler, &id),
                );
                if tx.send(data).is_ok() {
                    let _ = proxy.send_event(UserEvent::Agent);
                }
            })
            .is_err()
        {
            panel.pending = None;
            panel.error = Some("无法启动事项刷新".to_owned());
        }
    }

    /// 【Winc Agent】【事项接收】无参数，只接收当前 Bot 的结果并通知重绘，无返回值。
    pub(super) fn receive_bot_overview(&mut self) {
        let panel = &mut self.agent.workspace_ui.overview;
        let Some(rx) = &panel.pending else {
            return;
        };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok((items, details)) => {
                panel.details = details;
                match items {
                    Ok(items) => panel.items = items,
                    Err(error) => panel.error = Some(error),
                }
            }
            Err(TryRecvError::Disconnected) => panel.error = Some("读取事项中断".into()),
        }
        panel.pending = None;
        self.request_redraw();
    }
}
