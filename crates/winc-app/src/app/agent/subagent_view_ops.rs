//! 【Winc Agent】【子 Agent 视图交互分发】承接子视图顶部横幅动作（返回、停止、合并、权限审批）
//! 以及子视图独立时间线内的折叠/展开与复制路由，避免与 `subagent_view.rs` 耦合过长。

use winc_agent::transcript::{EntryKind, ThoughtDisplay};

use super::subagent_view::{ChildAgentViewSource, ChildViewHit};
use super::{AgentHit, App};

impl App {
    /// 统一分发子 Agent 视图横幅与入口按钮的点击动作。
    ///
    /// 参数:
    /// - `hit`: 子视图交互控件标识
    pub(in crate::app) fn handle_agent_child_view_hit(&mut self, hit: ChildViewHit) {
        match hit {
            ChildViewHit::Back => {
                let _ = self.exit_child_agent_view();
            }
            ChildViewHit::OpenWorker(idx) => self.open_child_view_for_worker_idx(idx),
            ChildViewHit::OpenSubagent(eid) => {
                let _ = self.open_child_view_for_subagent(eid);
            }
            ChildViewHit::OpenWorkerDetail => {
                if let Some(ChildAgentViewSource::Worker { worker_id, .. }) =
                    self.agent.child_view.as_ref().map(|v| &v.source)
                    && let Some(idx) = self
                        .agent
                        .managed_workers
                        .iter()
                        .position(|w| w.summary.worker_id == *worker_id)
                {
                    self.open_agent_worker_detail(idx);
                }
            }
            ChildViewHit::SendToWorker => {
                if self.interactive_child_worker().is_some() {
                    self.submit_agent_composer();
                }
            }
            ChildViewHit::StopWorker => {
                if let Some(ChildAgentViewSource::Worker { worker_id, .. }) =
                    self.agent.child_view.as_ref().map(|v| &v.source)
                    && let Some(host) = &self.agent.host
                {
                    host.cancel_worker(worker_id.clone());
                    self.request_redraw();
                }
            }
            ChildViewHit::MergeWorker(squash) => {
                if let Some(ChildAgentViewSource::Worker { worker_id, .. }) =
                    self.agent.child_view.as_ref().map(|v| &v.source)
                    && let Some(host) = &self.agent.host
                {
                    host.merge_worker(worker_id.clone(), squash, false);
                    self.agent
                        .push_toast("正在合并 Worker Worktree 变更...", false);
                    self.request_redraw();
                }
            }
            ChildViewHit::OpenWorktreeInIde => {
                let wt_info = self
                    .agent
                    .child_view
                    .as_ref()
                    .and_then(|v| match &v.source {
                        ChildAgentViewSource::Worker { worker_id, .. } => self
                            .agent
                            .managed_workers
                            .iter()
                            .find(|w| w.summary.worker_id == *worker_id)
                            .and_then(|w| {
                                w.summary
                                    .worktree_path
                                    .as_deref()
                                    .map(|p| (w.summary.name.clone(), std::path::PathBuf::from(p)))
                            }),
                        _ => None,
                    });
                if let Some((w_name, wt_path)) = wt_info {
                    #[allow(
                        clippy::disallowed_methods,
                        reason = "托管 Worker 的隔离 Git Worktree 位于本机文件系统"
                    )]
                    let exists = wt_path.is_dir();
                    if exists {
                        self.open_folder_now(&wt_path);
                        self.agent.push_toast(
                            format!("已接管 Worker `{w_name}` 的隔离 Worktree: {}", wt_path.display()),
                            false,
                        );
                    } else {
                        self.agent.push_toast(
                            format!("Worktree 目录不存在或已清理: {}", wt_path.display()),
                            true,
                        );
                    }
                    self.request_redraw();
                }
            }
            ChildViewHit::PermAllow(opt_idx) => {
                let req = self.active_child_worker_permission().map(|(wid, p)| {
                    let opt = p.options.get(opt_idx).map(|o| o.option_id.clone());
                    (wid, p.rpc_id.clone(), opt)
                });
                if let (Some((wid, rpc_id, opt_id)), Some(host)) = (req, &self.agent.host) {
                    host.answer_worker_permission(wid, rpc_id, opt_id);
                    self.request_redraw();
                }
            }
            ChildViewHit::PermDeny => {
                let req = self
                    .active_child_worker_permission()
                    .map(|(wid, p)| (wid, p.rpc_id.clone()));
                if let (Some((wid, rpc_id)), Some(host)) = (req, &self.agent.host) {
                    host.answer_worker_permission(wid, rpc_id, None);
                    self.request_redraw();
                }
            }
        }
    }

    /// 【Winc Agent】【提交子会话】展开当前 Worker 的文本草稿并投递，收到成功回执前保留内容
    pub(super) fn submit_child_worker_text(&mut self) {
        let Some(worker) = self.interactive_child_worker() else {
            return;
        };
        if self.child_send_pending() {
            return;
        }
        // 1. 【Winc Agent】【检查消息】控制面只接收文本，禁止执行父会话命令或携带父会话附件
        if !self.agent.attached_images.is_empty() || !self.agent.attached_contexts.is_empty() {
            self.agent
                .push_toast("Worker 仅支持文本消息，请移除附件", true);
            self.request_redraw();
            return;
        }
        let prompt = super::composer_paste::expand_pasted_placeholders(
            self.agent.composer.text(),
            &self.agent.pasted_blocks,
        );
        if prompt.trim().is_empty() {
            return;
        }
        // 2. 【Winc Agent】【固定目标】使用稳定编号，不根据列表位置或名称重新查找目标
        let Some(host) = &self.agent.host else {
            self.agent.push_toast("Worker 尚未连接，消息未发送", true);
            self.request_redraw();
            return;
        };
        match host.send_worker(
            &worker.parent_session_id,
            worker.worker_id.clone(),
            prompt.clone(),
        ) {
            Ok(id) => {
                self.track_child_send(id, prompt);
                if let Some(view) = &mut self.agent.child_view {
                    view.auto_follow = true;
                }
            }
            Err(err) => self.agent.push_toast(err.to_string(), true),
        }
        self.request_redraw();
    }

    /// 查找当前正在查看的托管 Worker 挂起权限请求（用于顶部审批栏操作）。
    fn active_child_worker_permission(
        &self,
    ) -> Option<(String, &winc_agent::acp::PermissionRequest)> {
        let Some(ChildAgentViewSource::Worker { worker_id, .. }) =
            self.agent.child_view.as_ref().map(|v| &v.source)
        else {
            return None;
        };
        let w = self
            .agent
            .managed_workers
            .iter()
            .find(|w| w.summary.worker_id == *worker_id)?;
        let perm = w.pending_permission.as_ref()?;
        Some((worker_id.clone(), perm))
    }

    /// 当处于子 Agent 工作视图时，将时间线内部折叠/展开与复制动作路由到子视图独立状态，避免污染主会话。
    ///
    /// 参数:
    /// - `hit`: 命中的 Agent 控件标识
    ///
    /// 返回:
    /// - 已被子视图消费时返回 `true`，交回主路由处理时返回 `false`
    pub(in crate::app) fn handle_child_view_timeline_toggle(&mut self, hit: AgentHit) -> bool {
        let Some(cv) = &mut self.agent.child_view else {
            return false;
        };
        match hit {
            AgentHit::StickyFoldCollapse => {
                self.collapse_agent_sticky_fold();
                return true;
            }
            AgentHit::HeaderAutoFollow => {
                cv.auto_follow = !cv.auto_follow;
                if cv.auto_follow {
                    cv.scroll = cv.max_scroll;
                }
            }
            AgentHit::ThoughtToggle(entry_id) => {
                let mut was_model_expanded = false;
                if let ChildAgentViewSource::Subagent { transcript, .. } = &mut cv.source
                    && let Some(entry) = transcript.entries.iter_mut().find(|e| e.id == entry_id)
                    && let EntryKind::Thought { display, .. } = &mut entry.kind
                    && *display == ThoughtDisplay::Expanded
                {
                    *display = ThoughtDisplay::Collapsed;
                    was_model_expanded = true;
                }
                let removed = cv.expanded_thoughts.remove(&entry_id);
                if !removed && !was_model_expanded {
                    cv.expanded_thoughts.insert(entry_id);
                }
            }
            AgentHit::ThoughtCollapse(entry_id) => {
                cv.expanded_thoughts.remove(&entry_id);
                if let ChildAgentViewSource::Subagent { transcript, .. } = &mut cv.source
                    && let Some(entry) = transcript.entries.iter_mut().find(|e| e.id == entry_id)
                    && let EntryKind::Thought { display, .. } = &mut entry.kind
                    && *display == ThoughtDisplay::Expanded
                {
                    *display = ThoughtDisplay::Collapsed;
                }
            }
            AgentHit::ToolToggle(entry_id) | AgentHit::ToolCollapse(entry_id) => {
                if !cv.expanded_tools.remove(&entry_id) {
                    cv.expanded_tools.insert(entry_id);
                }
            }
            AgentHit::ToolOutputExpand(entry_id) => {
                if cv.expanded_full_outputs.remove(&entry_id) {
                    cv.fold_state.reset_to_preview(entry_id);
                } else {
                    cv.expanded_full_outputs.insert(entry_id);
                    cv.fold_state.reveal_all(entry_id);
                }
            }
            AgentHit::ToolOutputStep(entry_id) => cv.fold_state.reveal_step(entry_id),
            AgentHit::ToolOutputPreview(entry_id) => {
                cv.expanded_full_outputs.remove(&entry_id);
                cv.fold_state.reset_to_preview(entry_id);
            }
            AgentHit::ToolReadFullFile(entry_id) => {
                cv.expanded_full_outputs.insert(entry_id);
                cv.fold_state.enable_full_file(entry_id);
            }
            AgentHit::TurnChangesToggle(turn_id) => cv.fold_state.toggle_turn_changes(turn_id),
            AgentHit::TurnWorkToggle(turn_id) => cv.fold_state.toggle_turn_work(turn_id),
            AgentHit::PlanEntryToggle(entry_id) => {
                if !cv.expanded_plans.remove(&entry_id) {
                    cv.expanded_plans.insert(entry_id);
                }
            }
            AgentHit::ReadGroupToggle(group_id) => {
                if !cv.expanded_read_groups.remove(&group_id) {
                    cv.expanded_read_groups.insert(group_id);
                }
            }
            AgentHit::UserBubbleToggle(entry_id) => cv.fold_state.toggle_user_bubble(entry_id),
            AgentHit::UserBubbleCopy(entry_id) => {
                let text = match &cv.source {
                    ChildAgentViewSource::Worker { worker_id, .. } => self
                        .agent
                        .managed_workers
                        .iter()
                        .find(|w| w.summary.worker_id == *worker_id)
                        .and_then(|w| w.transcript.entries.iter().find(|e| e.id == entry_id))
                        .map(|e| e.text.clone()),
                    ChildAgentViewSource::Subagent { transcript, .. } => transcript
                        .entries
                        .iter()
                        .find(|e| e.id == entry_id)
                        .map(|e| e.text.clone()),
                };
                if let Some(t) = text {
                    self.copy_agent_text(&t);
                }
                return true;
            }
            _ => return false,
        }
        self.request_redraw();
        true
    }
}
