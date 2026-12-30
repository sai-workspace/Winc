//! 【Winc Agent】【执行范围】展示窗口内的值守状态、项目选择和本轮操作边界。

use super::controls::Row;
use super::*;
use crate::app::agent::personal_panel::RunForm;
use winc_agent::kernel::personal::RunStatus;

/// 【Winc Agent】【执行入口】按 st 的 Bot 下标 i 在 pane 绘制本机状态和操作，无返回值。
pub(super) fn header(pane: &mut Pane<'_, '_>, st: &State, i: usize) {
    let cfg = &st.bots[i].config;
    let job = pane.app.agent.schedule_jobs.get(&cfg.id);
    let cwd = job.map(|j| j.cwd.display().to_string());
    let (state, action, ink) = match job {
        Some(job) if job.stopping() => ("本轮结束后停止", None, pane.p.warning),
        Some(job) if job.watch => (
            "后台值守中",
            Some(("停止值守", Run::Stop(i))),
            pane.p.git_added,
        ),
        Some(_) => ("正在执行一轮", None, pane.p.accent),
        None if !cfg.enabled => ("Bot 已停用", None, pane.p.text_muted),
        None if cfg.backend != "builtin" => ("本地执行需要内置后端", None, pane.p.text_muted),
        None => (
            "未值守",
            Some(("本地执行", Run::Setup(i))),
            pane.p.text_muted,
        ),
    };
    let head = pane.row(52.0);
    let avatar = Rect::new(head.x, head.y + 8.0, 34.0, 34.0);
    crate::view::agent::bot_overview::avatar(pane.app, pane.frame, avatar, &cfg.id, &cfg.name);
    let x = avatar.right() + 10.0;
    let width = head.right() - x - if action.is_some() { 94.0 } else { 0.0 };
    pane.label(
        Rect::new(x, head.y + 3.0, width, 23.0),
        &cfg.name,
        pane.p.text,
        false,
    );
    pane.label(
        Rect::new(x, head.y + 25.0, width, 21.0),
        &format!("{state}   ·   {}", cfg.id),
        ink,
        true,
    );
    if let Some((label, hit)) = action {
        pane.button(
            Rect::new(head.right() - 84.0, head.y + 12.0, 84.0, 28.0),
            label,
            Hit::Run(hit),
            false,
        );
    }
    if let Some(path) = cwd {
        pane.wrapped(&path, pane.p.text_muted);
    }
}

/// 【Winc Agent】【确认本地执行】在 pane 显示 st 的待办和 form 绑定的 Bot、执行方式及规范目录，不启动任何作业。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &State, form: &RunForm) {
    let cfg = &form.config;
    pane.title(&format!("本地执行   ·   {}", cfg.name));
    pane.wrapped(
        &format!(
            "{}   ·   {}   ·   {}",
            cfg.id,
            bot_mode_label_zh(cfg.permission_mode),
            cfg.model.as_deref().unwrap_or("默认模型")
        ),
        pane.p.text_muted,
    );
    let recovering = st
        .reports
        .iter()
        .any(|r| r.bot == cfg.id && r.run.status == RunStatus::AwaitingApproval);
    if form.choices.is_empty() {
        pane.wrapped(
            if recovering {
                "无法核对原工作目录。请在执行回执中检查目录，确认项目已打开且仍有访问权限。"
            } else {
                "没有可用的本地项目。请打开一个项目，或在 Bot 设置中绑定可用目录。"
            },
            pane.p.warning,
        );
        pane.actions(&[("返回计划", Hit::Run(Run::Back), false)]);
        return;
    }
    // 1. 【Winc Agent】【目录选择】列表允许截短，当前选择必须按实际宽度完整展示
    if form.choices.len() > 1 {
        let rows: Vec<_> = form
            .choices
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let name = path.file_name().and_then(|v| v.to_str()).unwrap_or("项目");
                Row::action(None, name, "", Hit::Run(Run::Directory(i)))
                    .hint(path.to_str().unwrap_or_default())
                    .selected(i == form.selected)
            })
            .collect();
        pane.group("选择工作目录", &rows);
    }
    pane.y += 8.0;
    pane.caption(if recovering {
        "原工作目录（含待结算审批）"
    } else {
        "工作目录"
    });
    pane.wrapped(
        &form.choices[form.selected].display().to_string(),
        pane.p.text,
    );
    pane.group(
        "执行方式",
        &[
            Row::action(None, "执行一次", "", Hit::Run(Run::Watch(false)))
                .hint("检查一次到期计划和审批，完成后停止")
                .selected(!form.watch),
            Row::action(None, "持续值守", "", Hit::Run(Run::Watch(true)))
                .hint("每 10 秒检查一次，关闭窗口后仍在后台值守")
                .selected(form.watch),
        ],
    );
    // 2. 【Winc Agent】【任务预览】仅供核对，不把页面快照当作任务列表或审批结果交给执行器
    pane.y += 12.0;
    pane.caption("待检查的任务");
    let mut count = 0;
    for row in st
        .reports
        .iter()
        .filter(|r| r.bot == cfg.id && r.run.status == RunStatus::AwaitingApproval)
    {
        pane.wrapped(
            &format!("{}   ·   {}", row.status(&st.inbox), row.title),
            pane.p.warning,
        );
        count += 1;
    }
    for item in st
        .up_next
        .iter()
        .filter(|item| item.bot_id == cfg.id && st.due(item))
    {
        pane.wrapped(
            &format!(
                "到期   ·   {}   ·   {} UTC",
                item.title,
                item.next_fire_at.format("%m-%d %H:%M")
            ),
            pane.p.text,
        );
        count += 1;
    }
    if count == 0 {
        pane.caption("暂无到期计划或待结算审批");
    }
    pane.y += 10.0;
    pane.wrapped(
        if form.watch {
            "提交后由后台持续值守，关闭窗口不会停止。所有到期计划都会执行，包括之后启用的计划。"
        } else {
            "执行此助手的所有到期计划，包括已启用的巡检和记忆整理。"
        },
        pane.p.text_muted,
    );
    pane.wrapped(
        "可能消耗模型额度。已批准的操作只在原工作目录恢复，结果见执行回执。",
        pane.p.text_muted,
    );
    pane.y += 8.0;
    pane.actions(&[
        (
            if form.watch {
                "确认开始值守"
            } else {
                "确认执行一次"
            },
            Hit::Run(Run::Start),
            true,
        ),
        ("取消", Hit::Run(Run::Back), false),
    ]);
}
