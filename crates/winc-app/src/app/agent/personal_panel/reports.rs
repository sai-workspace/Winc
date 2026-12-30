//! 【Winc Agent】【计划结果】按 Bot 和计划编号关联最近一份回执，保留已停用、已删除或一次性计划的结果。

use super::*;
use std::cmp::Reverse;
use winc_agent::kernel::personal::{RunReceipt, RunStatus, redact_secrets};

pub(crate) struct Report {
    pub(crate) bot: String,
    pub(crate) title: String,
    pub(crate) run: RunReceipt,
}

impl Report {
    /// 【Winc Agent】【窗口匹配】判断回执是否已覆盖 item 的触发时刻，或原审批尚未结算而禁止领取新窗口。
    pub(crate) fn covers(&self, item: &UpNextItem) -> bool {
        self.bot == item.bot_id
            && self.run.automation_id == item.automation_id
            && (self.run.scheduled_at >= item.next_fire_at
                || self.run.status == RunStatus::AwaitingApproval)
    }

    /// 【Winc Agent】【回执快照】从 scheduler 读取当前档案 config 的全部最近结果，按计划时间降序排列。
    pub(crate) fn read(
        scheduler: &BotRuntimeScheduler,
        config: &BotConfig,
    ) -> Result<Vec<Self>, String> {
        let mut runs = scheduler
            .run_receipts(&config.id)
            .map_err(|err| format!("{} 的回执读取失败：{err}", config.id))?;
        runs.sort_by_key(|row| Reverse(row.scheduled_at));
        Ok(runs
            .into_iter()
            .map(|mut run| {
                let title = match run.automation_id.as_str() {
                    "__look_around__" => "只读巡检".into(),
                    "__memory_upkeep__" => "记忆整理".into(),
                    id => config
                        .automations
                        .iter()
                        .find(|a| a.id == id)
                        .map_or_else(|| format!("已移除计划 · {id}"), |a| a.title.clone()),
                };
                run.detail = redact_secrets(&run.detail);
                Self {
                    bot: config.id.clone(),
                    title,
                    run,
                }
            })
            .collect())
    }

    /// 【Winc Agent】【状态映射】按当前待处理项 inbox 区分尚待审批和已裁决但未结算，不把认领当作完成。
    pub(crate) fn status(&self, inbox: &[NeedsYouItem]) -> &'static str {
        match self.run.status {
            RunStatus::Started => "已认领 · 结果未确认",
            RunStatus::Completed => "已完成",
            RunStatus::Failed => "失败",
            RunStatus::Skipped => "已跳过",
            RunStatus::AwaitingApproval if self.run.approval_directory().is_none() => {
                "缺少审批记录"
            }
            RunStatus::AwaitingApproval if self.pending_index(inbox).is_some() => "等待审批",
            RunStatus::AwaitingApproval => "等待结算",
        }
    }

    /// 【Winc Agent】【待办关联】核对 inbox 中的 Bot、任务及申请编号，返回本批待处理项的位置，不授予权限。
    pub(crate) fn pending_index(&self, inbox: &[NeedsYouItem]) -> Option<usize> {
        inbox.iter().position(|item| {
            item.bot_id == self.bot
                && self.run.references_approval(item)
                && !item.is_worker_review()
                && matches!(
                    item.payload,
                    NeedsYouKind::Approval { .. } | NeedsYouKind::EgressApproval { .. }
                )
        })
    }
}

impl PersonalHubModalState {
    /// 【Winc Agent】【加载回执】无参数，刷新时统一读取，绘制期间不访问磁盘。某个档案损坏不影响其他 Bot。
    pub(super) fn refresh_reports(&mut self) {
        self.reports.clear();
        self.report_open = None;
        self.run_form = None;
        for bot in &self.bots {
            match Report::read(&self.scheduler, &bot.config) {
                Ok(rows) => self.reports.extend(rows),
                Err(message) => self.status_note = Some((message, true)),
            }
        }
        self.reports.sort_by_key(|r| Reverse(r.run.scheduled_at));
    }

    /// 【Winc Agent】【到期状态】根据 item 的时间及同一计划回执判断是否仍有可认领窗口。
    pub(crate) fn due(&self, item: &UpNextItem) -> bool {
        std::time::SystemTime::from(item.next_fire_at) <= std::time::SystemTime::now()
            && !self.reports.iter().any(|row| row.covers(item))
    }
}
