//! 【子代理】【命令审批】将本地运行时或守护进程的请求映射到派发会话的单选问答。

use super::{AgentFocus, App, ElicitationModalState, PermissionModalState};
use crate::app::Focus;
use winc_agent::WorkerDetailSnapshot;
use winc_agent::acp::{
    AcpCommand, ElicitationField, ElicitationFieldKind, ElicitationOption, ElicitationRequest,
    PermissionRequest,
};

#[derive(PartialEq, Eq)]
pub(super) enum ReviewTarget {
    Local {
        worker: String,
        session: String,
        call: String,
    },
    Daemon,
}

impl PermissionModalState {
    /// 【子代理】【识别转发】无参数，返回是否为守护进程通过主会话转发的单次审批
    pub(crate) fn is_bot_review(&self) -> bool {
        self.req.session_id.starts_with("bot_")
            && self
                .req
                .rpc_id
                .as_str()
                .is_some_and(|id| id.starts_with("bot_review_"))
    }
}

impl ElicitationModalState {
    /// 【子代理】【识别问答】无参数，返回当前表单是否仅允许选择已有审批选项
    pub(crate) fn is_review(&self) -> bool {
        self.review.is_some()
    }
}

/// 【子代理】【确认归属】沿列表 workers 中的派发关系查找子代理 child 所属的主会话，返回会话编号
fn owner<'a>(workers: &'a [WorkerDetailSnapshot], child: &'a WorkerDetailSnapshot) -> &'a str {
    let mut parent = child.summary.parent_session_id.as_str();
    for _ in 0..child.summary.depth.saturating_sub(1).min(workers.len()) {
        let Some(next) = workers
            .iter()
            .find(|w| w.summary.session_id.as_deref() == Some(parent))
        else {
            break;
        };
        parent = &next.summary.parent_session_id;
    }
    parent
}

/// 【子代理】【构造问答】用派发会话 parent、原始请求 req 和可选本地子代理 child 创建未选中的单选表单
fn question(
    parent: &str,
    req: &PermissionRequest,
    child: Option<&WorkerDetailSnapshot>,
) -> ElicitationModalState {
    // 1. 【子代理】【展示操作】命令取自完整参数，避免仅显示工具标题的截断预览
    let mut title = req.title.clone();
    if let Some(input) = &req.raw_input {
        if let Some(command) = input["command"].as_str() {
            if !title.ends_with(command) {
                title = format!("{title}\n{command}");
            }
        } else if !input.is_null() {
            title = format!("{title}\n{input}");
        }
    }
    let target = if let Some(child) = child {
        let summary = &child.summary;
        title = format!(
            "{} ({}) · {}\n{title}",
            summary.name, summary.worker_id, summary.cwd
        );
        ReviewTarget::Local {
            worker: summary.worker_id.clone(),
            session: req.session_id.clone(),
            call: req.tool_call_id.clone(),
        }
    } else {
        ReviewTarget::Daemon
    };
    // 2. 【子代理】【保留选项】原样保留后端选项编号和顺序，取消操作单独返回空值
    let options = req
        .options
        .iter()
        .map(|opt| ElicitationOption {
            value: opt.option_id.clone(),
            label: if opt.name.is_empty() {
                opt.option_id.clone()
            } else {
                opt.name.clone()
            },
            description: String::new(),
        })
        .collect();
    let mut state = ElicitationModalState::new(ElicitationRequest {
        rpc_id: req.rpc_id.clone(),
        session_id: parent.to_owned(),
        elicitation_id: format!("review/{}", req.tool_call_id),
        mode: "form".into(),
        message: String::new(),
        url: None,
        fields: vec![ElicitationField {
            key: "permission".into(),
            title,
            description: String::new(),
            required: true,
            kind: ElicitationFieldKind::SingleSelect(options),
            other_key: None,
            other_title: String::new(),
        }],
    });
    state.review = Some(target);
    state.editing_custom = false;
    state
}

/// 【子代理】【核对请求】用当前表单 el 校验本地快照 child 和原请求 req，返回是否仍为同一操作
fn matches_local(
    el: &ElicitationModalState,
    child: &WorkerDetailSnapshot,
    req: &PermissionRequest,
) -> bool {
    matches!(&el.review, Some(ReviewTarget::Local { worker, session, call })
        if *worker == child.summary.worker_id && *session == req.session_id
            && *call == req.tool_call_id && el.req.rpc_id == req.rpc_id)
}

/// 【子代理】【同步问答】根据后端 backend、会话 sid、快照 workers 和审批 permission 更新表单 current，无返回值
fn reconcile(
    backend: &str,
    sid: Option<&str>,
    workers: &[WorkerDetailSnapshot],
    permission: Option<&PermissionModalState>,
    current: &mut Option<ElicitationModalState>,
) {
    // 1. 【子代理】【保留输入】普通提问优先，同一审批刷新时保留用户已选项
    if current.as_ref().is_some_and(|el| !el.is_review()) {
        return;
    }
    let Some(parent) = sid.filter(|id| !id.is_empty()) else {
        *current = None;
        return;
    };
    if backend == "daemon" {
        let Some(card) = permission.filter(|p| p.is_bot_review() && p.req.session_id == parent)
        else {
            *current = None;
            return;
        };
        if !current.as_ref().is_some_and(|el| {
            el.review == Some(ReviewTarget::Daemon)
                && el.req.session_id == parent
                && el.req.rpc_id == card.req.rpc_id
        }) {
            *current = Some(question(parent, &card.req, None));
        }
        return;
    }
    if permission.is_some() {
        *current = None;
        return;
    }
    // 2. 【子代理】【依次处理】从权威快照恢复待审批队列，撤回和完成的请求不再显示
    let mut pending = workers.iter().filter_map(|child| {
        let req = child.pending_permission.as_ref()?;
        (owner(workers, child) == parent
            && child.summary.session_id.as_ref() == Some(&req.session_id))
        .then_some((child, req))
    });
    if let Some(el) = current.as_ref()
        && el.req.session_id == parent
        && pending
            .clone()
            .any(|(child, req)| matches_local(el, child, req))
    {
        return;
    }
    *current = pending
        .next()
        .map(|(child, req)| question(parent, req, Some(child)));
}

impl App {
    /// 【子代理】【同步会话】无参数，更新前后台派发会话的问答，保留无关标签的焦点，无返回值
    pub(super) fn sync_worker_questions(&mut self) {
        let backend = self.active_agent_backend_id();
        let was_review = self
            .agent
            .elicitation
            .as_ref()
            .is_some_and(ElicitationModalState::is_review);
        // 1. 【子代理】【按父会话隔离】当前前台和每个后台槽位分别读取自己父会话的快照，短 ID 不串台
        let fg_sid = self.agent.transcript.session_id.clone();
        let fg_workers = self.worker_snapshots_for_parent(&backend, fg_sid.as_deref());
        let slot_workers: Vec<Vec<WorkerDetailSnapshot>> = self
            .agent
            .parallel_sessions
            .values()
            .map(|slot| {
                self.worker_snapshots_for_parent(
                    &slot.backend,
                    slot.transcript.session_id.as_deref(),
                )
            })
            .collect();
        reconcile(
            &backend,
            fg_sid.as_deref(),
            &fg_workers,
            self.agent.permission.as_ref(),
            &mut self.agent.elicitation,
        );
        for (slot, workers) in self
            .agent
            .parallel_sessions
            .values_mut()
            .zip(slot_workers.iter())
        {
            reconcile(
                &slot.backend,
                slot.transcript.session_id.as_deref(),
                workers,
                slot.permission.as_ref(),
                &mut slot.elicitation,
            );
        }
        // 2. 【子代理】【切换焦点】禁止后台请求打断编辑器输入
        let active = self
            .agent
            .elicitation
            .as_ref()
            .is_some_and(ElicitationModalState::is_review);
        if self.agent.modal.is_none()
            && self.agent.child_view.is_none()
            && self.agent.workspace_ui.usage.is_none()
        {
            if active
                && !was_review
                && matches!(
                    self.focus,
                    Focus::Agent(AgentFocus::Composer | AgentFocus::Panel)
                )
            {
                self.focus = Focus::Agent(AgentFocus::Modal);
            } else if was_review && !active && self.focus == Focus::Agent(AgentFocus::Modal) {
                self.focus = Focus::Agent(AgentFocus::Composer);
            }
        }
    }

    /// 【子代理】【回复审批】按表单 el 中的原始编号提交选项，accept 为假时取消，无返回值
    pub(super) fn submit_worker_question(&mut self, el: ElicitationModalState, accept: bool) {
        let option = if accept {
            let Some(ElicitationFieldKind::SingleSelect(opts)) =
                el.current_field().map(|f| &f.kind)
            else {
                return;
            };
            let Some(opt) = el.selections[0].iter().next().and_then(|i| opts.get(*i)) else {
                return;
            };
            Some(opt.value.clone())
        } else {
            None
        };
        // 1. 【子代理】【校验目标】只回复当前派发会话的原请求，避免跨标签和过期点击
        let parent = &el.req.session_id;
        let backend = self.active_agent_backend_id();
        if self.agent.transcript.session_id.as_ref() != Some(parent) {
            self.sync_worker_questions();
            return;
        }
        let Some(host) = &self.agent.host else {
            self.agent.elicitation = Some(el);
            self.agent.push_toast("会话尚未连接，审批未发送", true);
            self.request_redraw();
            return;
        };
        match &el.review {
            Some(ReviewTarget::Daemon)
                if backend == "daemon"
                    && self.agent.permission.as_ref().is_some_and(|p| {
                        p.is_bot_review()
                            && p.req.session_id == *parent
                            && p.req.rpc_id == el.req.rpc_id
                    }) =>
            {
                if host.send_to(
                    &backend,
                    AcpCommand::AnswerPermission {
                        rpc_id: el.req.rpc_id,
                        option_id: option,
                    },
                ) {
                    self.agent.permission = None;
                }
            }
            Some(ReviewTarget::Local { worker, .. }) if backend != "daemon" => {
                let workers = &mut self.agent.managed_workers;
                if let Some(index) = workers.iter().position(|w| {
                    owner(workers, w) == parent
                        && w.pending_permission
                            .as_ref()
                            .is_some_and(|req| matches_local(&el, w, req))
                }) {
                    host.answer_worker_permission(parent, worker.clone(), el.req.rpc_id, option);
                    workers[index].pending_permission = None;
                }
            }
            _ => {}
        }
        // 2. 【子代理】【继续问答】只推进当前会话，普通问答历史不写入授权结果
        self.focus = Focus::Agent(AgentFocus::Composer);
        self.sync_worker_questions();
        self.request_redraw();
    }
}
