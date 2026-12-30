//! 【Winc Agent】【右上角 Worker HUD 与详情控制】管理统一 `WorkerRuntime` 同步到 GUI 的
//! 托管 Worker 快照列表、详情查看浮卡状态，以及Worktree 合并、停止与关闭动作。

use winc_agent::WorkerDetailSnapshot;
use winc_agent::WorkerRuntimeEvent;

use super::App;
use super::hits::AgentHit;
use super::modals::AgentModal;

/// Worker 详情浮卡交互状态（点击右上角 HUD 条目展开，不污染顶部主标签栏）。
pub(crate) struct WorkerDetailModalState {
    /// 目标托管 Worker 短 ID（如 `w-1`）
    pub(crate) worker_id: String,
    /// 对话与工具动态流纵向滚动像素偏移
    pub(crate) scroll: f32,
    /// 最近一次在详情卡中执行快捷控制后的反馈提示 `(文本, 是否错误)`
    pub(crate) status_note: Option<(String, bool)>,
}

impl App {
    /// 【Winc Agent】【消费 Worker 运行时事件】刷新托管 Worker 快照列表并向派发会话同步待审批请求。
    ///
    /// 参数:
    /// - `ev`: 来自 `AgentHost` 的 `WorkerRuntimeEvent`
    pub(in crate::app) fn handle_agent_worker_event(&mut self, ev: WorkerRuntimeEvent) {
        match ev {
            WorkerRuntimeEvent::SnapshotsChanged(list) => {
                self.agent.managed_workers = list;
                self.refresh_child_tabs();
                self.agent
                    .subagents
                    .reconcile_managed_workers(&self.agent.managed_workers);
                // 若当前打开的详情卡对应 Worker 已被关闭移除，自动收起浮卡
                if let Some(AgentModal::WorkerDetail(st)) = &self.agent.modal {
                    let exists = self
                        .agent
                        .managed_workers
                        .iter()
                        .any(|w| w.summary.worker_id == st.worker_id);
                    if !exists {
                        self.agent.modal = None;
                    }
                }
                self.sync_active_child_view();
            }
            WorkerRuntimeEvent::PermissionRequested { .. } => {
                // 1. 【子代理】【同步审批】只采信当前作用域快照，运行时随后会发布包含请求的新快照
                self.refresh_managed_workers_from_host();
            }
            WorkerRuntimeEvent::TurnFinished {
                worker_id,
                name,
                status,
                error,
                ..
            } => {
                self.refresh_managed_workers_from_host();
                self.agent
                    .subagents
                    .reconcile_managed_workers(&self.agent.managed_workers);
                let is_err = error.is_some() || status == "error" || status == "disconnected";
                let msg = if let Some(err) = error {
                    format!("Worker `{name}` ({worker_id}) 执行异常: {err}")
                } else {
                    format!("Worker `{name}` ({worker_id}) 本轮已结束 ({status})")
                };
                self.agent.push_toast(msg, is_err);
                self.sync_active_child_view();
            }
        }
        self.sync_worker_questions();
        if self.agent.open || matches!(self.agent.modal, Some(AgentModal::WorkerDetail(_))) {
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【消费 Worker 控制动作反馈】将合并/停止/关闭结果显示在详情卡或轻提示中。
    pub(in crate::app) fn handle_agent_worker_action_result(
        &mut self,
        worker_id: String,
        ok: bool,
        message: String,
    ) {
        self.refresh_managed_workers_from_host();
        self.agent
            .subagents
            .reconcile_managed_workers(&self.agent.managed_workers);
        if let Some(AgentModal::WorkerDetail(st)) = &mut self.agent.modal
            && st.worker_id == worker_id
        {
            let still_exists = self
                .agent
                .managed_workers
                .iter()
                .any(|w| w.summary.worker_id == worker_id);
            if !still_exists {
                self.agent.modal = None;
                self.agent.push_toast(message, !ok);
            } else {
                st.status_note = Some((message, !ok));
            }
        } else {
            self.agent.push_toast(message, !ok);
        }
        self.sync_active_child_view();
        self.sync_worker_questions();
        if self.agent.open || matches!(self.agent.modal, Some(AgentModal::WorkerDetail(_))) {
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【同步当前标签页的 Worker 数据源】切入 `daemon` 常驻 Bot 标签时开启守护进程
    /// Worker 增量快照同步，切回本地 `builtin` / ACP 标签时恢复进程内 `WorkerRuntime` 快照并对账状态。
    pub(in crate::app) fn sync_agent_worker_scope(&mut self) {
        self.refresh_bot_overview(false);
        let daemon_bot_id = if self.active_agent_backend_id() == "daemon" {
            self.agent
                .active_bot
                .as_ref()
                .map(|(id, _)| id.clone())
                .or_else(|| {
                    self.agent
                        .transcript
                        .session_id
                        .as_deref()
                        .or(self.agent.pending_resume.as_deref())
                        .and_then(|s| s.strip_prefix("bot_"))
                        .map(ToOwned::to_owned)
                })
        } else {
            None
        };
        let cwd = self.agent_cwd();
        if let Some(host) = &mut self.agent.host {
            host.set_daemon_worker_scope(daemon_bot_id, cwd);
        }
        self.refresh_managed_workers_from_host();
        self.agent
            .subagents
            .reconcile_managed_workers(&self.agent.managed_workers);
        self.sync_worker_questions();
    }

    /// 【Winc Agent】【当前父会话】返回当前前台会话用于隔离 Worker 短 ID 的父会话标识。
    pub(super) fn active_worker_parent_session_id(&self) -> Option<String> {
        self.agent
            .transcript
            .session_id
            .clone()
            .filter(|sid| !sid.trim().is_empty())
            .or_else(|| {
                self.agent
                    .pending_resume
                    .clone()
                    .filter(|sid| !sid.trim().is_empty())
            })
    }

    /// 【Winc Agent】【刷新托管快照】按当前活跃父会话从宿主读取隔离后的 Worker 快照列表。
    pub(super) fn refresh_managed_workers_from_host(&mut self) {
        // 【子代理】【保留投影】无宿主时本地事件仍是有效数据源，切换标签不等于收到空快照
        if let Some(host) = &self.agent.host {
            let parent = self.active_worker_parent_session_id();
            self.agent.managed_workers = host.worker_snapshots_for_session(parent.as_deref());
        }
    }

    /// 【共享服务】【按父会话快照】返回指定会话作用域的 Worker 快照，用于多标签审批隔离。
    ///
    /// 参数:
    /// - `backend`: 目标标签所属后端标识
    /// - `session_id`: 目标标签的会话 ID
    ///
    /// 返回:
    /// - 该会话对应作用域的 Worker 快照列表
    pub(super) fn worker_snapshots_for_parent(
        &self,
        backend: &str,
        session_id: Option<&str>,
    ) -> Vec<WorkerDetailSnapshot> {
        let canonical = winc_agent::canonical_backend_id(backend);
        let Some(host) = &self.agent.host else {
            return if canonical == self.active_agent_backend_id() {
                self.agent.managed_workers.clone()
            } else {
                Vec::new()
            };
        };
        if canonical == "daemon" {
            return host.worker_snapshots();
        }
        if let Some(sid) = session_id {
            if let Some(workers) = host.shared_worker_snapshots(sid) {
                return workers;
            }
            if host.is_shared_session(sid) {
                return Vec::new();
            }
            if canonical == self.active_agent_backend_id()
                && self.agent.transcript.session_id.as_deref() == Some(sid)
            {
                return self.agent.managed_workers.clone();
            }
            return host.local_worker_snapshots();
        }
        if canonical == self.active_agent_backend_id() {
            self.agent.managed_workers.clone()
        } else {
            Vec::new()
        }
    }

    /// 【共享服务】【接收快照】处理服务端按父会话推送的 Worker 快照，记录缓存并只刷新当前活跃会话视图。
    ///
    /// 参数:
    /// - `backend`: 事件来源后端规范标识
    /// - `session_id`: 快照所属父会话 ID
    /// - `workers`: 该父会话下的 Worker 详情快照
    pub(in crate::app) fn handle_agent_worker_snapshots(
        &mut self,
        backend: &str,
        session_id: String,
        workers: Vec<WorkerDetailSnapshot>,
    ) {
        // 1. 【共享服务】【按父会话保存】短 ID 跨父会话可能重复，必须按父会话分组覆盖
        if let Some(host) = &self.agent.host {
            host.record_shared_worker_snapshots(&session_id, workers.clone());
        }
        // 2. 【Winc Agent】【隔离刷新】后台审批立即对账，但不覆盖前台 HUD 或切换焦点
        let active = self.active_agent_backend_id() == winc_agent::canonical_backend_id(backend)
            && (self.agent.transcript.session_id.as_deref() == Some(session_id.as_str())
                || self.agent.pending_resume.as_deref() == Some(session_id.as_str()));
        if !active {
            self.sync_worker_questions();
            return;
        }
        self.agent.managed_workers = workers;
        self.refresh_child_tabs();
        self.agent
            .subagents
            .reconcile_managed_workers(&self.agent.managed_workers);
        if let Some(AgentModal::WorkerDetail(st)) = &self.agent.modal {
            let exists = self
                .agent
                .managed_workers
                .iter()
                .any(|w| w.summary.worker_id == st.worker_id);
            if !exists {
                self.agent.modal = None;
            }
        }
        self.sync_active_child_view();
        self.sync_worker_questions();
        if self.agent.open || matches!(self.agent.modal, Some(AgentModal::WorkerDetail(_))) {
            self.request_redraw();
        }
    }

    /// 打开指定下标托管 Worker 的详情查看与控制浮卡。
    ///
    /// 参数:
    /// - `idx`: `self.agent.managed_workers` 中的下标
    pub(in crate::app) fn open_agent_worker_detail(&mut self, idx: usize) {
        let Some(snap) = self.agent.managed_workers.get(idx) else {
            return;
        };
        let worker_id = snap.summary.worker_id.clone();
        self.agent.pinned_hud_tab = None;
        self.agent.modal = Some(AgentModal::WorkerDetail(WorkerDetailModalState {
            worker_id,
            scroll: 0.0,
            status_note: None,
        }));
        if self.agent.open || matches!(self.agent.modal, Some(AgentModal::WorkerDetail(_))) {
            self.request_redraw();
        }
    }

    /// 统一分发右上角 Worker HUD 条目点击与详情浮卡内按钮动作。
    ///
    /// 参数:
    /// - `hit`: 命中的 Worker 控件标识
    pub(in crate::app) fn handle_agent_worker_hit(&mut self, hit: AgentHit) {
        match hit {
            AgentHit::WorkerDetailOpen(idx) => self.open_agent_worker_detail(idx),
            AgentHit::WorkerMerge(squash) => {
                if let (Some(parent), Some(wid), Some(host)) = (
                    self.active_worker_parent_session_id(),
                    self.active_worker_detail_id(),
                    &self.agent.host,
                ) {
                    host.merge_worker(&parent, wid, squash, false);
                    if let Some(AgentModal::WorkerDetail(st)) = &mut self.agent.modal {
                        st.status_note = Some(("正在合并 Worktree 变更...".into(), false));
                    }
                    self.request_redraw();
                }
            }
            AgentHit::WorkerCancel => {
                if let (Some(parent), Some(wid), Some(host)) = (
                    self.active_worker_parent_session_id(),
                    self.active_worker_detail_id(),
                    &self.agent.host,
                ) {
                    host.cancel_worker(&parent, wid);
                    self.request_redraw();
                }
            }
            AgentHit::WorkerClose => {
                if let (Some(parent), Some(wid), Some(host)) = (
                    self.active_worker_parent_session_id(),
                    self.active_worker_detail_id(),
                    &self.agent.host,
                ) {
                    host.close_worker(&parent, wid);
                    self.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn active_worker_detail_id(&self) -> Option<String> {
        match &self.agent.modal {
            Some(AgentModal::WorkerDetail(st)) => Some(st.worker_id.clone()),
            _ => None,
        }
    }
}
