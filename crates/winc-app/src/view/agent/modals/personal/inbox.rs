//! 【Winc Agent】【待处理】区分建议、阻塞、提问和工具审批，授权前明确展示操作及适用范围。

use super::*;
use winc_agent::kernel::personal::{
    IrreversibleAction, NeedsYouItem, NeedsYouKind, redact_secrets,
};

/// 【Winc Agent】【收件箱】从 st 读取待处理请求，在 pane 显示详情和当前可用操作，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &mut State) {
    if st.inbox.is_empty() {
        pane.title("没有待处理的请求");
        pane.wrapped(
            "Bot 需要批准操作、询问问题或提交巡检建议时，会显示在这里。",
            pane.p.text_muted,
        );
        return;
    }
    for (i, item) in st.inbox.iter().enumerate() {
        let kind = match &item.payload {
            NeedsYouKind::Question { .. } => "提问",
            NeedsYouKind::Suggestion { .. } => "巡检建议",
            NeedsYouKind::Approval { .. } if item.is_worker_review() => "子会话审批",
            NeedsYouKind::Approval { .. } => "操作审批",
            NeedsYouKind::EgressApproval { .. } => "外部访问",
            NeedsYouKind::GoalBlocked { .. } => "任务阻塞",
        };
        let expanded = st.expanded == Some(i);
        let heading = format!(
            "{}   ·   {}   ·   {} UTC",
            item.bot_name,
            kind,
            item.created_at.format("%m-%d %H:%M")
        );
        let title = redact_secrets(&item.title);
        let detail = redact_secrets(&item.detail);
        if !expanded {
            pane.caption(&heading);
            pane.title(&title);
            pane.caption(detail.lines().next().unwrap_or_default());
            pane.actions(&[
                ("查看详情", Hit::Action(A::Expand(i)), false),
                ("忽略", Hit::DismissInbox(i), false),
            ]);
            pane.end();
            continue;
        }
        pane.wrapped(&heading, pane.p.text_muted);
        pane.wrapped(&title, pane.p.text);
        pane.actions(&[
            ("收起", Hit::Action(A::Expand(i)), false),
            ("忽略", Hit::DismissInbox(i), false),
        ]);
        if matches!(
            item.payload,
            NeedsYouKind::Approval { .. } | NeedsYouKind::EgressApproval { .. }
        ) {
            approval_target(pane, st, item);
        }
        if !detail.is_empty() {
            pane.y += 5.0;
            pane.wrapped(&detail, pane.p.text);
            pane.y += 5.0;
        }
        match &item.payload {
            NeedsYouKind::Question { options } => {
                for (j, choice) in options.iter().enumerate() {
                    pane.actions(&[(&choice.label, Hit::Action(A::Answer(i, Some(j))), false)]);
                }
                let input = pane.row(32.0);
                pane.input(
                    input,
                    &mut st.draft.prompt,
                    "输入回复",
                    Hit::Action(A::Field(Field::Reply)),
                    st.field == Some(Field::Reply),
                );
                pane.actions(&[("回复", Hit::Action(A::Answer(i, None)), true)]);
            }
            NeedsYouKind::Suggestion { suggested_prompt } => {
                if let Some(prompt) = suggested_prompt {
                    pane.wrapped(&redact_secrets(prompt), pane.p.text_muted);
                }
                pane.actions(&[("采纳建议", Hit::ApproveInbox(i), true)]);
            }
            NeedsYouKind::GoalBlocked { reason, .. } => {
                if reason != &item.detail {
                    pane.wrapped(&redact_secrets(reason), pane.p.warning);
                }
            }
            NeedsYouKind::Approval { .. } | NeedsYouKind::EgressApproval { .. } => {
                approval_actions(pane, st, i)
            }
        }
        pane.end();
    }
}

/// 【Winc Agent】【操作核对】从 st 查找申请 item 的来源，在 pane 完整显示目标、风险和到期时间，无返回值。
fn approval_target(pane: &mut Pane<'_, '_>, st: &State, item: &NeedsYouItem) {
    pane.wrapped(
        &format!("Bot  {}   ·   申请  {}", item.bot_id, item.id),
        pane.p.text_muted,
    );
    if let Some(id) = &item.routine_id {
        let title = st
            .bots
            .iter()
            .find(|bot| bot.config.id == item.bot_id)
            .and_then(|bot| bot.config.automations.iter().find(|plan| &plan.id == id))
            .map_or_else(|| id.clone(), |plan| format!("{}   ·   {id}", plan.title));
        pane.wrapped(&format!("来源计划  {title}"), pane.p.text_muted);
    }
    if let Some(expiry) = item.expires_at {
        pane.wrapped(
            &format!("有效至  {} UTC", expiry.format("%Y-%m-%d %H:%M")),
            pane.p.text_muted,
        );
    }
    match &item.payload {
        NeedsYouKind::Approval {
            tool_name,
            target_summary,
            irreversible,
        } => {
            if let Some(risk) = irreversible {
                let name = match risk {
                    IrreversibleAction::Delete => "删除数据",
                    IrreversibleAction::GitPush => "推送至远程仓库",
                    IrreversibleAction::ExternalSend => "对外发送消息",
                    IrreversibleAction::Payment => "支付或购买",
                    IrreversibleAction::CredentialAccess => "访问凭据",
                };
                pane.wrapped(&format!("高风险操作：{name}"), pane.p.warning);
            }
            pane.wrapped(
                &redact_secrets(&format!("{tool_name}   ·   {target_summary}")),
                pane.p.text,
            );
        }
        NeedsYouKind::EgressApproval { domain, url } => {
            pane.wrapped(
                &redact_secrets(&format!("目标域名  {domain}\n{url}")),
                pane.p.text,
            );
        }
        _ => {}
    }
}

/// 【Winc Agent】【授权确认】按 st 中第 i 条请求允许的范围显示操作，在 pane 二次确认，不提交模型生成的自由文本。
fn approval_actions(pane: &mut Pane<'_, '_>, st: &State, i: usize) {
    let item = &st.inbox[i];
    if let Some(time) = item.expires_at
        && std::time::SystemTime::from(time) <= std::time::SystemTime::now()
    {
        pane.wrapped("申请已过期，请刷新待处理列表。", pane.p.warning);
        return;
    }
    if st.review_id.as_ref() == Some(&item.id) {
        let label = match st.confirm {
            Some(Hit::ApproveInbox(index)) if index == i => "只允许这一次操作",
            Some(Hit::Review(Review::Task(index))) if index == i => "仅在当前任务内允许相同操作",
            Some(Hit::Review(Review::Minutes(index))) if index == i => {
                "在接下来的 15 分钟内允许相同操作"
            }
            _ => return,
        };
        pane.wrapped(label, pane.p.warning);
        pane.wrapped(
            if item.routine_id.is_some() {
                "批准后，执行器可在原目录恢复该操作。请在「自动化」中查看最终回执。"
            } else {
                "批准后，原会话可继续执行该操作。"
            },
            pane.p.text_muted,
        );
        pane.actions(&[
            ("确认授权", Hit::Review(Review::Confirm(i)), true),
            ("取消", Hit::Action(A::Cancel), false),
        ]);
    } else {
        let mut actions = vec![("允许一次", Hit::ApproveInbox(i), false)];
        if !item.is_worker_review()
            && let Some(scopes) = st.scopes.get(&item.id)
        {
            if scopes.contains(&"approve_task") {
                actions.push(("允许本任务", Hit::Review(Review::Task(i)), false));
            }
            if scopes.contains(&"approve_15min") {
                actions.push(("允许 15 分钟", Hit::Review(Review::Minutes(i)), false));
            }
        }
        actions.push(("拒绝", Hit::DenyInbox(i), false));
        pane.actions(&actions);
    }
}
