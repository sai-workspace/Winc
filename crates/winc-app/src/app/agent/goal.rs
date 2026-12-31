//! 【Winc Agent】【目标管理】命令与表单共用校验和会话归属检查，状态只根据内核快照更新。

use super::{AgentFocus, AgentModal, AgentState, App, Focus};
use crate::field::TextField;
use winc_agent::acp::{
    AcpCommand, GoalCommandOp as Op, GoalDraft, ThreadGoal, ThreadGoalStatus as Status,
};
use winc_agent::kernel::goal::{self, GoalArgs, persistent};

/// 【Winc Agent】【目标草稿】记录打开时的会话与目标；计费事件不覆盖尚未提交的输入。
pub(crate) struct GoalModalState {
    pub(crate) objective: TextField,
    pub(crate) token_budget: TextField,
    pub(crate) max_turns: TextField,
    pub(crate) focused_field: usize,
    pub(crate) auto_continue: bool,
    pub(crate) replace: bool,
    pub(crate) confirming: bool,
    session: Option<String>,
    expected: Option<String>,
    status: Option<Status>,
}

impl GoalModalState {
    /// 【Winc Agent】【创建草稿】按 agent 当前快照和可选新任务 task 构造表单，保留精确数值。
    fn new(agent: &AgentState, task: Option<GoalArgs>) -> Self {
        let current = agent.current_goal.as_ref();
        let replace = task.is_some() || current.is_none();
        let args = task.unwrap_or_else(|| {
            current.map_or_else(GoalArgs::default, |g| GoalArgs {
                objective: g.objective.clone(),
                token_budget: g.token_budget,
                max_turns: g.continuation.max_turns,
            })
        });
        let mut objective = TextField::multiline();
        objective.set_text(&args.objective);
        objective.set_caret(0, false);
        let mut token_budget = TextField::default();
        if let Some(value) = args.token_budget {
            token_budget.set_text(&value.to_string());
        }
        let mut max_turns = TextField::default();
        if let Some(limit) = args.max_turns {
            max_turns.set_text(&limit.to_string());
        }
        Self {
            objective,
            token_budget,
            max_turns,
            focused_field: 0,
            auto_continue: true,
            replace,
            confirming: false,
            session: agent.transcript.session_id.clone(),
            expected: current.map(|g| g.goal_id.clone()),
            status: current.map(|g| g.status),
        }
    }

    /// 【Winc Agent】【检查归属】比较 agent 与打开时的目标身份、状态，拒绝跨会话及陈旧操作。
    pub(crate) fn matches(&self, agent: &AgentState) -> bool {
        self.session == agent.transcript.session_id
            && self.expected.as_ref() == agent.current_goal.as_ref().map(|g| &g.goal_id)
            && self.status == agent.current_goal.as_ref().map(|g| g.status)
    }

    /// 【Winc Agent】【解析表单】返回完整的原子提交内容；只有留空才表示移除限制。
    pub(crate) fn draft(&self) -> Result<GoalDraft, String> {
        let objective = self.objective.text().trim().to_owned();
        ThreadGoal::validate_objective(&objective)?;
        let budget = self.token_budget.text().trim();
        let turns = self.max_turns.text().trim();
        let status = if self.replace {
            if self.auto_continue {
                Status::Active
            } else {
                Status::Paused
            }
        } else {
            self.status
                .filter(|s| !s.is_terminal())
                .unwrap_or(Status::Active)
        };
        Ok(GoalDraft {
            expected_goal_id: self.expected.clone(),
            replace: self.replace,
            objective,
            token_budget: (!budget.is_empty())
                .then(|| goal::parse_positive_goal_budget(budget))
                .transpose()?,
            max_turns: (!turns.is_empty())
                .then(|| goal::parse_turn_limit(turns))
                .transpose()?,
            status,
        })
    }
}

impl App {
    /// 【Winc Agent】【打开表单】编辑当前目标，未设置目标时显示创建表单。
    pub(crate) fn open_agent_goal_modal(&mut self) {
        let form = GoalModalState::new(&self.agent, None);
        self.show_goal_form(form);
    }

    /// 【Winc Agent】【新建目标】打开空白表单，不清除当前目标。
    pub(super) fn new_agent_goal(&mut self) {
        let form = GoalModalState::new(&self.agent, Some(GoalArgs::default()));
        self.show_goal_form(form);
    }

    /// 【Winc Agent】【展示目标】切换到 form 并将焦点交给模态框，收起底层详情。
    fn show_goal_form(&mut self, form: GoalModalState) {
        self.agent.pinned_hud_tab = None;
        self.agent.modal = Some(AgentModal::Goal(form));
        self.focus = Focus::Agent(AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 【Winc Agent】【目标操作】向当前内置会话投递 build 构造的命令；未连接时保留表单并返回失败。
    fn send_goal_command(&mut self, build: impl FnOnce(String) -> AcpCommand) -> bool {
        let sent = self.active_agent_is_builtin()
            && !self.agent.connecting
            && self.agent.child_view.is_none()
            && self.agent.transcript.session_id.clone().is_some_and(|id| {
                self.agent
                    .host
                    .as_ref()
                    .is_some_and(|host| host.send_to("builtin", build(id)))
            });
        if !sent {
            self.agent.push_toast("内置会话尚未就绪，未提交操作", true);
        }
        self.request_redraw();
        sent
    }

    /// 【Winc Agent】【持续模式】按 input 切换当前会话或查询状态，不取消已有目标。
    pub(super) fn agent_persistent(&mut self, input: &str) {
        let current = persistent::enabled(&self.agent.config_options);
        if input == "status" {
            self.agent.push_toast(
                if current {
                    "持续模式已开启"
                } else {
                    "持续模式已关闭"
                },
                false,
            );
        } else {
            match persistent::selection(input, current) {
                Ok(on) => {
                    self.send_goal_command(|session_id| AcpCommand::SetConfigOption {
                        session_id,
                        config_id: persistent::CONFIG_ID.into(),
                        value: if on { "on" } else { "off" }.into(),
                    });
                }
                Err(e) => self.agent.push_toast(e, true),
            }
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【目标指令】将参数 raw 转为控制操作或草稿，编辑时继承未指定的限制。
    pub(super) fn agent_goal_command(&mut self, raw: &str) {
        let (word, rest) = raw.split_once(char::is_whitespace).unwrap_or((raw, ""));
        match word.to_ascii_lowercase().as_str() {
            "" => self.open_agent_goal_modal(),
            "pause" if rest.is_empty() => self.control_agent_goal(Some(Status::Paused)),
            "resume" if rest.is_empty() => self.control_agent_goal(Some(Status::Active)),
            "clear" if rest.is_empty() => self.control_agent_goal(None),
            "edit" if rest.is_empty() => self.open_agent_goal_modal(),
            sub => {
                let edit = sub == "edit" && self.agent.current_goal.is_some();
                let args = goal::parse_goal_args(if sub == "edit" { rest } else { raw });
                let mut form = match args {
                    Err(e) => {
                        self.agent.push_toast(e, true);
                        self.request_redraw();
                        return;
                    }
                    Ok(mut args) => {
                        if edit && let Some(g) = &self.agent.current_goal {
                            args.token_budget = args.token_budget.or(g.token_budget);
                            args.max_turns = args.max_turns.or(g.continuation.max_turns);
                        }
                        GoalModalState::new(&self.agent, Some(args))
                    }
                };
                form.replace = !edit;
                self.show_goal_form(form);
                self.submit_agent_goal(false);
            }
        }
    }

    /// 【Winc Agent】【目标控制】请求 status 指定的状态，空值表示清除；同时核验当前表单归属。
    pub(super) fn control_agent_goal(&mut self, status: Option<Status>) {
        if let Some(AgentModal::Goal(form)) = &self.agent.modal
            && !form.matches(&self.agent)
        {
            self.agent
                .push_toast("目标已变更，请重新打开目标面板", true);
            self.request_redraw();
            return;
        }
        let Some(goal) = self.agent.current_goal.as_ref() else {
            self.agent.push_toast("当前会话暂无目标", true);
            self.request_redraw();
            return;
        };
        self.dispatch_goal_op(Op::Control {
            goal_id: goal.goal_id.clone(),
            status,
        });
    }

    /// 【Winc Agent】【返回编辑】保留当前草稿，回车和返回按钮都不替换原目标。
    pub(super) fn return_to_goal_editor(&mut self) {
        if let Some(AgentModal::Goal(g)) = &mut self.agent.modal {
            g.confirming = false;
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【提交表单】只接受确认页显式触发的 confirm；回车不会直接覆盖未完成目标。
    pub(super) fn submit_agent_goal(&mut self, confirm: bool) {
        let Some(AgentModal::Goal(form)) = &self.agent.modal else {
            return;
        };
        if !form.matches(&self.agent) {
            self.agent
                .push_toast("目标已变更，请重新打开目标面板", true);
        } else if form.confirming != confirm {
            return;
        } else {
            match form.draft() {
                Err(e) => self.agent.push_toast(e, true),
                Ok(draft)
                    if draft.replace
                        && !confirm
                        && form.status.is_some_and(|s| s != Status::Complete) =>
                {
                    if let Some(AgentModal::Goal(g)) = &mut self.agent.modal {
                        g.confirming = true;
                    }
                }
                Ok(draft) => self.dispatch_goal_op(Op::Configure(draft)),
            }
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【投递变更】将 op 发送给后端，投递成功才关闭目标表单，等候真实更新。
    fn dispatch_goal_op(&mut self, op: Op) {
        if self.send_goal_command(|session_id| AcpCommand::GoalOp { session_id, op }) {
            self.agent.pinned_hud_tab = None;
            if matches!(self.agent.modal, Some(AgentModal::Goal(_))) {
                self.close_agent_modal();
            }
        }
    }
}
