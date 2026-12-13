//! 【Winc Agent】【右上角 Worker HUD 与详情控制】管理统一 `WorkerRuntime` 同步到 GUI 的
//! 托管 Worker 快照列表、详情查看浮卡状态，以及人工权限审批、Worktree 合并、停止与关闭动作。

use winc_agent::WorkerRuntimeEvent;

use super::hits::AgentHit;
use super::modals::AgentModal;
use super::App;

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
    /// 【Winc Agent】【消费 Worker 运行时事件】刷新托管 Worker 快照列表并在需要人工审批时温和提醒。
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
            WorkerRuntimeEvent::PermissionRequested { worker_id, request } => {
                // 刷新快照并在右上角给予温和轻提示，引导用户点击 HUD 审批
                if let Some(host) = &self.agent.host {
                    self.agent.managed_workers = host.worker_snapshots();
                    self.agent
                        .subagents
                        .reconcile_managed_workers(&self.agent.managed_workers);
                }
                self.agent.push_toast(
                    format!(
                        "Worker `{worker_id}` 等待审批: {}（点击右上角 Worker 面板处理）",
                        request.title
                    ),
                    false,
                );
            }
            WorkerRuntimeEvent::TurnFinished {
                worker_id,
                name,
                status,
                error,
                ..
            } => {
                if let Some(host) = &self.agent.host {
                    self.agent.managed_workers = host.worker_snapshots();
                    self.agent
                        .subagents
                        .reconcile_managed_workers(&self.agent.managed_workers);
                }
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
        if let Some(host) = &self.agent.host {
            self.agent.managed_workers = host.worker_snapshots();
            self.agent
                .subagents
                .reconcile_managed_workers(&self.agent.managed_workers);
        }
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
            self.agent.managed_workers = host.worker_snapshots();
            self.agent
                .subagents
                .reconcile_managed_workers(&self.agent.managed_workers);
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
            AgentHit::WorkerPermAllow(opt_idx) => {
                let Some(wid) = self.active_worker_detail_id() else {
                    return;
                };
                let req_info = self
                    .agent
                    .managed_workers
                    .iter()
                    .find(|w| w.summary.worker_id == wid)
                    .and_then(|w| w.pending_permission.as_ref())
                    .map(|p| {
                        let opt = p.options.get(opt_idx).map(|o| o.option_id.clone());
                        (p.rpc_id.clone(), opt)
                    });
                if let (Some((rpc_id, opt_id)), Some(host)) = (req_info, &self.agent.host) {
                    host.answer_worker_permission(wid, rpc_id, opt_id);
                    self.request_redraw();
                }
            }
            AgentHit::WorkerPermDeny => {
                let Some(wid) = self.active_worker_detail_id() else {
                    return;
                };
                let rpc_id = self
                    .agent
                    .managed_workers
                    .iter()
                    .find(|w| w.summary.worker_id == wid)
                    .and_then(|w| w.pending_permission.as_ref())
                    .map(|p| p.rpc_id.clone());
                if let (Some(rpc_id), Some(host)) = (rpc_id, &self.agent.host) {
                    host.answer_worker_permission(wid, rpc_id, None);
                    self.request_redraw();
                }
            }
            AgentHit::WorkerMerge(squash) => {
                if let (Some(wid), Some(host)) = (self.active_worker_detail_id(), &self.agent.host) {
                    host.merge_worker(wid, squash, false);
                    if let Some(AgentModal::WorkerDetail(st)) = &mut self.agent.modal {
                        st.status_note = Some(("正在合并 Worktree 变更...".into(), false));
                    }
                    self.request_redraw();
                }
            }
            AgentHit::WorkerCancel => {
                if let (Some(wid), Some(host)) = (self.active_worker_detail_id(), &self.agent.host) {
                    host.cancel_worker(wid);
                    self.request_redraw();
                }
            }
            AgentHit::WorkerClose => {
                if let (Some(wid), Some(host)) = (self.active_worker_detail_id(), &self.agent.host) {
                    host.close_worker(wid);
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
