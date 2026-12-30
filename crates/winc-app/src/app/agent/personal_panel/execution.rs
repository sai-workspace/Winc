//! 【Winc Agent】【本地计划】绑定当前窗口的任务，关闭个人面板不丢失停止入口和执行结果。

use super::*;
use crate::app::UserEvent;
use std::path::{Path, PathBuf};
use winc_agent::kernel::personal::{RunReceipt, RunStatus};
use winc_agent::schedule::ScheduleEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    Setup(usize),
    Directory(usize),
    Watch(bool),
    Start,
    Stop(usize),
    Back,
    Reports(bool),
    Expand(usize),
    Review(usize),
}

pub(crate) struct RunForm {
    pub(crate) config: BotConfig,
    pub(crate) choices: Vec<PathBuf>,
    pub(crate) selected: usize,
    pub(crate) watch: bool,
}

impl RunForm {
    /// 【Winc Agent】【选择目录】按 config 的授权范围、打开的项目 folders 和待结算回执 reports 构造确认表单。
    fn new(config: BotConfig, folders: Vec<PathBuf>, reports: &[Report]) -> Self {
        let local = |path: &Path| {
            if !path.is_absolute() || winc_backend::is_remote(path) {
                return None;
            }
            winc_agent::paths::canonicalize_clean(path)
                .ok()
                .filter(|p| {
                    p.parent().is_some() && winc_backend::fs::is_dir(p) && p.to_str().is_some()
                })
        };
        let allowed: Vec<_> = config.workspaces.iter().filter_map(|p| local(p)).collect();
        let mut choices = Vec::new();
        for path in folders
            .iter()
            .filter_map(|p| local(p))
            .chain(allowed.iter().cloned())
        {
            if (config.workspaces.is_empty() || allowed.iter().any(|p| path.starts_with(p)))
                && !choices.contains(&path)
            {
                choices.push(path);
            }
        }
        // 1. 【Winc Agent】【审批归属】内核先结算此 Bot 的所有旧申请，必须逐一匹配相同的原目录
        let mut awaiting = reports
            .iter()
            .filter(|r| r.bot == config.id && r.run.status == RunStatus::AwaitingApproval);
        if let Some(first) = awaiting.next() {
            let original = first
                .run
                .approval_directory()
                .filter(|dir| awaiting.all(|r| r.run.approval_directory() == Some(*dir)));
            // 2. 【Winc Agent】【授权目录】原项目可以是已绑定项目的子目录，历史回执本身不能新增授权
            if let Some(dir) = original
                && allowed.iter().any(|root| dir.starts_with(root))
                && local(dir).as_deref() == Some(dir)
            {
                choices = vec![dir.to_owned()];
            } else {
                choices.retain(|path| Some(path.as_path()) == original);
            }
        }
        Self {
            config,
            choices,
            selected: 0,
            watch: false,
        }
    }
}

impl App {
    /// 【Winc Agent】【执行入口】接收一次明确点击 action，只有已打开确认页且选择有效目录才能启动，不使用聊天权限。
    pub(super) fn handle_schedule_action(&mut self, action: RunAction) {
        use RunAction as R;
        let folders = if matches!(action, R::Setup(_)) {
            let mut list: Vec<_> = self.agent.workspace_override.iter().cloned().collect();
            if let Some(root) = self
                .editor
                .root()
                .or_else(|| self.editor.active()?.path.as_deref()?.parent())
            {
                list.push(root.to_path_buf());
            }
            list.extend(self.agent.workspaces.iter().cloned());
            list
        } else {
            Vec::new()
        };
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        if st.active_tab != PersonalHubTab::Schedule || st.draft.open {
            return;
        }
        st.status_note = None;
        st.confirm = None;
        match action {
            R::Setup(i) => {
                let Some(bot) = st.bots.get(i) else { return };
                if !bot.config.enabled
                    || bot.config.backend != "builtin"
                    || self.agent.schedule_jobs.contains_key(&bot.config.id)
                {
                    return;
                }
                st.run_form = Some(RunForm::new(bot.config.clone(), folders, &st.reports));
                st.scroll = 0.0;
            }
            R::Watch(watch) => {
                if let Some(form) = &mut st.run_form {
                    form.watch = watch;
                }
            }
            R::Directory(index) => {
                if let Some(form) = &mut st.run_form
                    && index < form.choices.len()
                {
                    form.selected = index;
                }
            }
            R::Back => {
                st.run_form = None;
                st.scroll = 0.0;
            }
            R::Reports(show) => {
                st.show_reports = show;
                st.scroll = 0.0;
                st.refresh();
                self.agent.personal_inbox_pending = st.inbox.len();
            }
            R::Expand(i) if st.show_reports && i < st.reports.len() => {
                st.report_open = (st.report_open != Some(i)).then_some(i);
            }
            R::Review(i) if st.show_reports => {
                let Some(index) = st.reports.get(i).and_then(|r| r.pending_index(&st.inbox)) else {
                    return;
                };
                st.reset_page();
                st.active_tab = PersonalHubTab::Inbox;
                // 【Winc Agent】【审批导航】只把目标展示在首位，仍须查看详情并明确裁决
                st.inbox[..=index].rotate_right(1);
                st.expanded = Some(0);
            }
            R::Start => self.start_schedule(),
            R::Stop(i) => {
                if let Some(bot) = st.bots.get(i)
                    && let Some(job) = self.agent.schedule_jobs.get_mut(&bot.config.id)
                    && job.watch
                {
                    job.stop();
                    st.status_note = Some(("已请求停止，本轮结束后不再领取计划".into(), false));
                }
            }
            _ => {}
        }
    }

    /// 【Winc Agent】【执行确认】无参数，冻结选择的档案和规范工作目录，使用独立回执通道唤醒窗口。
    fn start_schedule(&mut self) {
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        let Some(form) = &st.run_form else { return };
        let Some(cwd) = form.choices.get(form.selected).cloned() else {
            return;
        };
        let id = form.config.id.clone();
        if self.agent.schedule_jobs.contains_key(&id) {
            return;
        }
        let scheduler = st.scheduler.clone();
        let config = form.config.clone();
        let watch = form.watch;
        let proxy = self.link.proxy.clone();
        if proxy.is_none() && !cfg!(test) {
            st.status_note = Some(("窗口尚未就绪，请稍后重试".into(), true));
            return;
        }
        let wake = move || {
            if let Some(proxy) = &proxy {
                let _ = proxy.send_event(UserEvent::Agent);
            }
        };
        #[cfg(not(test))]
        let job = winc_agent::schedule::ScheduleJob::start(
            scheduler,
            config,
            cwd,
            watch,
            self.agent_launch_config(),
            wake,
        );
        #[cfg(test)]
        let job = winc_agent::schedule::test_support::start(scheduler, config, cwd, watch, wake);
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        match job {
            Ok(job) => {
                self.agent.schedule_jobs.insert(id.clone(), job);
                st.run_form = None;
                st.scroll = 0.0;
                st.status_note = Some((format!("正在检查 {id} 的计划和审批…"), false));
            }
            Err(err) => st.status_note = Some((format!("无法启动：{err}"), true)),
        }
    }

    /// 【Winc Agent】【处理回执】无参数，接收所有活动执行器的新事件，更新计划结果、收件箱计数和当前会话概览。
    pub(in crate::app::agent) fn receive_schedule_events(&mut self) {
        let mut notes = Vec::new();
        self.agent.schedule_jobs.retain(|id, job| {
            while let Some(event) = job.next_event() {
                match event {
                    ScheduleEvent::Checked(rows) => notes.push(summary(id, &rows, job.watch)),
                    ScheduleEvent::Stopped => {
                        if job.watch {
                            notes.push((format!("{id} 已停止值守"), false));
                        }
                        return false;
                    }
                    ScheduleEvent::Failed(message) => {
                        notes.push((format!("{id} 执行器已停止：{message}"), true));
                        return false;
                    }
                }
            }
            true
        });
        if notes.is_empty() {
            return;
        }
        let failed = notes.iter().any(|n| n.1);
        let message = notes
            .into_iter()
            .map(|n| n.0)
            .collect::<Vec<_>>()
            .join("；");
        // 【Winc Agent】【异步刷新】不重排正在审批的条目，也不覆盖用户尚未提交的编辑或目录确认
        if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal
            && st.active_tab == PersonalHubTab::Schedule
            && !st.draft.open
            && st.run_form.is_none()
            && st.confirm.is_none()
        {
            st.refresh();
            self.agent.personal_inbox_pending = st.inbox.len();
            if st.status_note.is_none() {
                st.status_note = Some((message, failed));
            }
        } else {
            self.refresh_personal_inbox_badge();
            self.agent.push_toast(message, failed);
        }
        self.refresh_bot_overview(true);
        self.request_redraw();
    }
}

/// 【Winc Agent】【结果简报】根据 bot、回执 rows 和是否持续 watch 返回消息及错误标记，不输出原始指令。
fn summary(bot: &str, rows: &[RunReceipt], watch: bool) -> (String, bool) {
    if rows.is_empty() {
        let state = if watch { "值守中" } else { "检查结束" };
        return (format!("{bot} {state}，暂无新回执"), false);
    }
    let count = |status: RunStatus| rows.iter().filter(|r| r.status == status).count();
    let failed = count(RunStatus::Failed);
    let completed = count(RunStatus::Completed);
    let awaiting = count(RunStatus::AwaitingApproval);
    let skipped = count(RunStatus::Skipped);
    (
        format!(
            "{bot}：完成 {completed}，待审批 {awaiting}，失败 {failed}，跳过 {skipped}。详见执行回执"
        ),
        failed > 0,
    )
}
