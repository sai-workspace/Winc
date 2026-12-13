//! 【Winc Agent】【待处理】审批和问题按请求类型提供独立操作。
use super::*;
use winc_agent::kernel::personal::NeedsYouKind;

/// 【Winc Agent】【收件箱】从 st 读取待处理请求，在 pane 显示详情和当前可用操作，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &mut State) {
    if st.inbox.is_empty() {
        pane.title("没有待处理的请求");
        pane.caption("Bot 需要批准操作、询问问题或提交巡检建议时，会显示在这里。");
        return;
    }
    for (i, item) in st.inbox.iter().enumerate() {
        let kind = match &item.payload {
            NeedsYouKind::Question { .. } => "提问",
            NeedsYouKind::Suggestion { .. } => "巡检建议",
            NeedsYouKind::Approval { .. } => "操作审批",
            NeedsYouKind::EgressApproval { .. } => "外部访问",
            NeedsYouKind::GoalBlocked { .. } => "任务阻塞",
        };
        pane.caption(&format!(
            "{}   ·   {}   ·   {} UTC",
            item.bot_name,
            kind,
            item.created_at.format("%m-%d %H:%M")
        ));
        pane.title(&item.title);
        let expanded = st.expanded == Some(i);
        if expanded {
            for line in item.detail.lines() {
                let mut segment = String::new();
                for ch in line.chars() {
                    segment.push(ch);
                    if segment.chars().count()
                        >= (pane.clip.w / (pane.app.fonts.ui_small * 1.1)).max(1.0) as usize
                    {
                        pane.caption(&segment);
                        segment.clear();
                    }
                }
                if !segment.is_empty() {
                    pane.caption(&segment);
                }
            }
        } else {
            pane.caption(item.detail.lines().next().unwrap_or(""));
        }
        pane.actions(&[
            (
                if expanded { "收起" } else { "查看详情" },
                Hit::Action(A::Expand(i)),
                false,
            ),
            ("忽略", Hit::DismissInbox(i), false),
        ]);
        if expanded {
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
                NeedsYouKind::Suggestion { .. } => {
                    pane.actions(&[("采纳建议", Hit::ApproveInbox(i), true)])
                }
                NeedsYouKind::GoalBlocked { reason, .. } => pane.caption(reason),
                _ => pane.actions(&[
                    ("允许一次", Hit::ApproveInbox(i), true),
                    ("拒绝", Hit::DenyInbox(i), false),
                ]),
            }
        }
        pane.end();
    }
}
