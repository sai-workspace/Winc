//! 【Winc Agent】【执行回执】按计划时间显示最近一次结果，并提供查看申请和恢复执行的入口。

use super::*;
use winc_agent::kernel::personal::RunStatus;

/// 【Winc Agent】【回执列表】把 st 中的计划结果逐项绘制到 pane；只有来自内核的完成回执显示成功。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &State) {
    if st.reports.is_empty() {
        pane.title("还没有执行回执");
        pane.wrapped(
            "在计划列表中选择 Bot 和工作目录，执行到期任务后可在这里查看结果。",
            pane.p.text_muted,
        );
        return;
    }
    pane.caption("每项计划仅显示最近一次回执，时间为计划触发时间。");
    for (i, row) in st.reports.iter().enumerate() {
        let run = &row.run;
        let status = row.status(&st.inbox);
        let ink = match run.status {
            RunStatus::Completed => pane.p.git_added,
            RunStatus::Failed => pane.p.error,
            RunStatus::AwaitingApproval | RunStatus::Started => pane.p.warning,
            RunStatus::Skipped => pane.p.text_muted,
        };
        let head = pane.row(30.0);
        let w = pane
            .frame
            .measure(Font::ui(pane.app.fonts.ui_small), status)
            .ceil()
            + 3.0;
        pane.label(Rect::new(head.x, head.y, w, head.h), status, ink, true);
        pane.label(
            Rect::new(head.x + w + 10.0, head.y, head.w - w - 10.0, head.h),
            &row.title,
            pane.p.text,
            false,
        );
        pane.caption(&format!(
            "{} UTC   ·   {}",
            run.scheduled_at.format("%Y-%m-%d %H:%M"),
            row.bot
        ));
        let expanded = st.report_open == Some(i);
        let mut actions = vec![(
            if expanded { "收起" } else { "查看回执" },
            Hit::Run(Run::Expand(i)),
            false,
        )];
        if expanded {
            pane.wrapped(
                &format!("计划编号  {}", run.automation_id),
                pane.p.text_muted,
            );
            pane.y += 5.0;
            if run.status == RunStatus::AwaitingApproval {
                pane.caption("上次执行记录");
            }
            pane.wrapped(&run.detail, pane.p.text);
        } else if run.status != RunStatus::AwaitingApproval {
            pane.caption(run.detail.lines().next().unwrap_or_default());
        }
        if run.status == RunStatus::AwaitingApproval {
            let Some(directory) = run.approval_directory() else {
                pane.wrapped(
                    "缺少原申请记录，无法恢复。请核对任务状态，不要重复执行。",
                    pane.p.warning,
                );
                pane.actions(&actions);
                pane.end();
                continue;
            };
            pane.wrapped(
                &format!("原工作目录  {}", directory.display()),
                pane.p.text_muted,
            );
            if row.pending_index(&st.inbox).is_some() {
                actions.push(("查看申请", Hit::Run(Run::Review(i)), true));
            } else if pane.app.agent.schedule_jobs.contains_key(&row.bot) {
                pane.wrapped(
                    "等待执行器核对审批，最终结果以更新后的回执为准。",
                    pane.p.text_muted,
                );
            } else if let Some(index) = st.bots.iter().position(|b| {
                b.config.id == row.bot && b.config.enabled && b.config.backend == "builtin"
            }) {
                pane.wrapped(
                    "审批已处理或过期，请在原工作目录执行一轮，核对最终结果。",
                    pane.p.text_muted,
                );
                actions.push(("本地执行", Hit::Run(Run::Setup(index)), false));
            } else {
                pane.wrapped(
                    "此 Bot 当前不能执行本地计划，请核对启用状态和后端。",
                    pane.p.warning,
                );
            }
        }
        pane.actions(&actions);
        pane.end();
    }
}
