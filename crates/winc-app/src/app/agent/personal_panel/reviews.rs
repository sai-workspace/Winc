//! 【Winc Agent】【审批裁决】仅接受可见的结构化选项。聊天文字和执行结果均不参与授权。

use super::*;
use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};
use winc_agent::kernel::personal::GrantScope;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewAction {
    Task(usize),
    Minutes(usize),
    Confirm(usize),
}

impl PersonalHubModalState {
    /// 【Winc Agent】【授权选项】无参数，从原申请读取允许的范围，读取失败时不提供扩展授权。
    pub(super) fn refresh_scopes(&mut self) {
        self.review_id = None;
        self.scopes = if self.inbox.is_empty() {
            BTreeMap::new()
        } else {
            self.scheduler.inbox.review_options().unwrap_or_default()
        };
    }

    /// 【Winc Agent】【审批选择】处理点击 hit，对操作审批确认编号和授权范围，其他类型走原有裁决，不返回执行结果。
    pub(super) fn review(&mut self, hit: PersonalHit) {
        use PersonalHit as H;
        use ReviewAction as R;
        let index = match hit {
            H::ApproveInbox(i)
            | H::DenyInbox(i)
            | H::DismissInbox(i)
            | H::Review(R::Task(i) | R::Minutes(i) | R::Confirm(i)) => i,
            _ => return,
        };
        let Some(item) = self.inbox.get(index) else {
            return;
        };
        let decision = match hit {
            H::DismissInbox(_) => InboxResolutionKind::Dismiss,
            H::DenyInbox(_) => InboxResolutionKind::Deny { reason: None },
            H::ApproveInbox(_) if matches!(item.payload, NeedsYouKind::Suggestion { .. }) => {
                InboxResolutionKind::AcceptSuggestion
            }
            _ if self.active_tab != PersonalHubTab::Inbox
                || self.expanded != Some(index)
                || !matches!(
                    item.payload,
                    NeedsYouKind::Approval { .. } | NeedsYouKind::EgressApproval { .. }
                ) =>
            {
                return;
            }
            H::Review(R::Confirm(_)) if self.review_id.as_ref() == Some(&item.id) => {
                let scopes = self.scopes.get(&item.id);
                match self.confirm {
                    Some(H::ApproveInbox(i)) if i == index => InboxResolutionKind::ApproveOnce,
                    Some(H::Review(R::Task(i)))
                        if i == index
                            && !item.is_worker_review()
                            && scopes.is_some_and(|s| s.contains(&"approve_task")) =>
                    {
                        let Ok(scope) = self.scheduler.inbox.task_scope(&item.id) else {
                            self.status_note = Some(("原任务已失效，请刷新".into(), true));
                            return;
                        };
                        InboxResolutionKind::ApproveScoped { scope }
                    }
                    Some(H::Review(R::Minutes(i)))
                        if i == index
                            && !item.is_worker_review()
                            && scopes.is_some_and(|s| s.contains(&"approve_15min")) =>
                    {
                        let expires_at = (SystemTime::now() + Duration::from_secs(900)).into();
                        InboxResolutionKind::ApproveScoped {
                            scope: GrantScope::TimeBounded { expires_at },
                        }
                    }
                    _ => return,
                }
            }
            H::ApproveInbox(_) | H::Review(R::Task(_) | R::Minutes(_)) => {
                self.confirm = Some(hit);
                self.review_id = Some(item.id.clone());
                self.status_note = None;
                return;
            }
            _ => return,
        };
        self.resolve_inbox_item(index, decision);
    }

    /// 【Winc Agent】【记录决定】将 kind 写入 idx 对应的收件箱原始编号，核对当前快照并刷新，不在窗口线程执行工具。
    pub(super) fn resolve_inbox_item(&mut self, idx: usize, kind: InboxResolutionKind) {
        let Some(item) = self.inbox.get(idx) else {
            return;
        };
        let short = short_inbox_id(&item.id).to_owned();
        if self.scheduler.inbox.get(&item.id).ok().flatten().as_ref() != Some(item) {
            self.refresh();
            self.status_note = Some(("申请已变化，请重新查看".into(), true));
            return;
        }
        let label = match &kind {
            InboxResolutionKind::ApproveOnce | InboxResolutionKind::ApproveScoped { .. }
                if item.is_worker_review() =>
            {
                "已授权，等待子会话返回结果"
            }
            InboxResolutionKind::ApproveOnce | InboxResolutionKind::ApproveScoped { .. }
                if item.routine_id.is_some() =>
            {
                "已授权，尚未执行。请在「自动化」中使用原目录执行或值守"
            }
            InboxResolutionKind::ApproveOnce | InboxResolutionKind::ApproveScoped { .. } => {
                "已授权，等待原会话返回结果"
            }
            InboxResolutionKind::Deny { .. } => "已拒绝",
            InboxResolutionKind::Dismiss => "已忽略",
            InboxResolutionKind::AcceptSuggestion => "已采纳建议",
            InboxResolutionKind::Answer { .. } => "已回复",
        };
        let result = self.scheduler.inbox.resolve(&item.id, kind, "winc");
        self.refresh();
        match result {
            Ok(_) if self.status_note.is_none() => {
                self.status_note = Some((format!("#{short}  {label}"), false))
            }
            Err(error) => self.status_note = Some((format!("处理失败：{error}"), true)),
            _ => {}
        }
    }
}
