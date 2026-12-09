//! 【Winc Agent】【子 Agent / Worker 工作视图切换】在具备完整可读对话流来源
//!（`WorkerRuntime` 托管 Worker 实时 `Transcript`，或具备本地可读日志的 `agy`/`sai` 子代理）
//! 的条件下，允许一键切入完整原生时间线视图查看子 Agent 实时工作渲染，并随时返回主会话。

use std::collections::HashSet;
use std::time::{Duration, Instant};

use winc_agent::Transcript;
use winc_agent::transcript::{EntryKind, ToolLabelStyle};

use super::fold_state::TimelineFoldState;
use super::{AgentFocus, App};
use crate::app::Focus;

/// 本地子代理日志定时增量刷新的最小间隔。
const SUBAGENT_VIEW_REFRESH_INTERVAL: Duration = Duration::from_millis(300);

/// 子 Agent / Worker 工作视图内的交互控件标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildViewHit {
    /// 返回主会话时间线
    Back,
    /// 按 `managed_workers` 下标切入托管 Worker 工作视图
    OpenWorker(usize),
    /// 按主时间线工具条目 `entry_id` 切入对应子代理或关联 Worker 的工作视图
    OpenSubagent(u64),
    /// 为当前正在查看的托管 Worker 打开摘要/控制详情浮卡
    OpenWorkerDetail,
    /// 在子视图顶部直接停止当前运行中的托管 Worker
    StopWorker,
    /// 在子视图顶部直接合并当前托管 Worker 的 Worktree 变更（`true` 为 squash）
    MergeWorker(bool),
    /// 在子视图顶部直接批准当前托管 Worker 的第 `idx` 个权限选项
    PermAllow(usize),
    /// 在子视图顶部直接拒绝当前托管 Worker 的挂起权限请求
    PermDeny,
}

/// 可切入子 Agent 视图的底层数据来源。
pub(crate) enum ChildAgentViewSource {
    /// 托管 Worker：实时跟踪 `self.agent.managed_workers` 中同 `worker_id` 的最新 `Transcript`
    Worker { worker_id: String },
    /// 本地可读日志子代理：按需读取并增量刷新本地 `agy`/`sai` 只读 `Transcript`
    Subagent {
        entry_id: u64,
        child_id: String,
        role_label: String,
        phase_label: String,
        running: bool,
        transcript: Box<Transcript>,
        last_refresh: Instant,
    },
}

/// 顶栏切换条中可供 1 键跳转的子 Agent 条目摘要。
#[derive(Debug, Clone)]
pub(crate) struct ChildViewSwitcherItem {
    /// 展示标签（Worker 名称或子代理角色）
    pub(crate) label: String,
    /// 紧凑状态徽标（运行中 / 待审批 / 已完成 / 失败）
    pub(crate) status: String,
    /// 当前是否正是正在查看的子 Agent
    pub(crate) active: bool,
    /// 触发切换的命中目标
    pub(crate) hit: ChildViewHit,
}

/// 子 Agent 视图解析结果（区分关联到托管 Worker 与本地日志子代理）。
pub(crate) enum ResolvedChildTarget {
    Worker(usize),
    LocalSubagent(u64),
}

/// 单个子 Agent 工作视图的独立滚动与折叠状态（绝不污染主会话折叠态与时间线位置）。
pub(crate) struct ChildAgentViewState {
    pub(crate) source: ChildAgentViewSource,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
    pub(crate) auto_follow: bool,
    pub(crate) fold_state: TimelineFoldState,
    pub(crate) expanded_thoughts: HashSet<u64>,
    pub(crate) expanded_tools: HashSet<u64>,
    pub(crate) expanded_full_outputs: HashSet<u64>,
    pub(crate) expanded_read_groups: HashSet<u64>,
    pub(crate) expanded_plans: HashSet<u64>,
}

impl ChildAgentViewState {
    /// 构造指向托管 Worker 的子视图状态。
    pub(crate) fn for_worker(worker_id: String) -> Self {
        Self {
            source: ChildAgentViewSource::Worker { worker_id },
            scroll: 0.0,
            max_scroll: 0.0,
            auto_follow: true,
            fold_state: TimelineFoldState::default(),
            expanded_thoughts: HashSet::new(),
            expanded_tools: HashSet::new(),
            expanded_full_outputs: HashSet::new(),
            expanded_read_groups: HashSet::new(),
            expanded_plans: HashSet::new(),
        }
    }

    /// 构造指向本地日志子代理的子视图状态。
    pub(crate) fn for_subagent(
        entry_id: u64,
        child_id: String,
        role_label: String,
        phase_label: String,
        running: bool,
        transcript: Transcript,
    ) -> Self {
        Self {
            source: ChildAgentViewSource::Subagent {
                entry_id,
                child_id,
                role_label,
                phase_label,
                running,
                transcript: Box::new(transcript),
                last_refresh: Instant::now(),
            },
            scroll: 0.0,
            max_scroll: 0.0,
            auto_follow: true,
            fold_state: TimelineFoldState::default(),
            expanded_thoughts: HashSet::new(),
            expanded_tools: HashSet::new(),
            expanded_full_outputs: HashSet::new(),
            expanded_read_groups: HashSet::new(),
            expanded_plans: HashSet::new(),
        }
    }
}

impl App {
    /// 判断指定主时间线工具条目 `entry_id` 是否满足切换子 Agent 视图的条件。
    ///
    /// 参数:
    /// - `entry_id`: 主时间线中子代理或 Worker 启动工具的条目 ID
    ///
    /// 返回:
    /// - 关联到活跃/历史托管 Worker 或本机可读子日志时返回 `true`
    pub(crate) fn can_open_subagent_view(&self, entry_id: u64) -> bool {
        self.resolve_subagent_view_source(entry_id).is_some()
    }

    /// 按 `entry_id` 解析对应的可渲染子 Agent 来源：优先关联托管 `Worker`，其次回退本地可读子日志。
    pub(crate) fn resolve_subagent_view_source(&self, entry_id: u64) -> Option<ResolvedChildTarget> {
        // 1. 优先通过工具入参/输出或子代理 ID 关联至统一 `WorkerRuntime` 托管 Worker
        if let Some(worker_idx) = self.find_managed_worker_for_entry(entry_id) {
            return Some(ResolvedChildTarget::Worker(worker_idx));
        }

        // 2. 其次检查 `subagents` 中是否存在具备本机可读日志的对应子代理
        if let Some(agent) = self
            .agent
            .subagents
            .agents
            .iter()
            .find(|a| a.entry_id == entry_id)
            && self.agent.subagents.can_inspect_agent(agent)
        {
            return Some(ResolvedChildTarget::LocalSubagent(entry_id));
        }

        None
    }

    /// 尝试将主时间线某条工具调用记录关联到 `self.agent.managed_workers` 下标。
    fn find_managed_worker_for_entry(&self, entry_id: u64) -> Option<usize> {
        if self.agent.managed_workers.is_empty() {
            return None;
        }
        // 1. 先按 subagents 记录的 child_id 精确匹配 worker_id / session_id
        if let Some(agent_id) = self
            .agent
            .subagents
            .agents
            .iter()
            .find(|a| a.entry_id == entry_id)
            .and_then(|a| a.id.as_deref())
            && let Some(idx) = self.agent.managed_workers.iter().position(|w| {
                w.summary.worker_id == agent_id
                    || w.summary.session_id.as_deref() == Some(agent_id)
            })
        {
            return Some(idx);
        }

        // 2. 再检查工具输出与入参中是否包含托管 Worker 的 `worker_id`、`session_id` 或显式名称
        let entry = self
            .agent
            .transcript
            .entries
            .iter()
            .find(|e| e.id == entry_id)?;
        let EntryKind::Tool {
            raw_input, output, ..
        } = &entry.kind
        else {
            return None;
        };
        for (idx, w) in self.agent.managed_workers.iter().enumerate() {
            let wid = w.summary.worker_id.as_str();
            if !wid.is_empty() && output.contains(wid) {
                return Some(idx);
            }
            if let Some(sid) = w.summary.session_id.as_deref()
                && !sid.is_empty()
                && output.contains(sid)
            {
                return Some(idx);
            }
            if let Some(inp) = raw_input {
                for key in ["target", "worker_id", "name", "Role", "role"] {
                    if let Some(val) = inp.get(key).and_then(serde_json::Value::as_str) {
                        let t = val.trim();
                        if !t.is_empty() && (t == wid || t == w.summary.name) {
                            return Some(idx);
                        }
                    }
                }
            }
        }
        None
    }

    /// 切入指定下标托管 Worker 的完整原生工作渲染视图。
    ///
    /// 参数:
    /// - `idx`: `self.agent.managed_workers` 中的下标
    pub(crate) fn open_child_view_for_worker_idx(&mut self, idx: usize) {
        let Some(wid) = self
            .agent
            .managed_workers
            .get(idx)
            .map(|w| w.summary.worker_id.clone())
        else {
            return;
        };
        self.open_child_view_for_worker_id(&wid);
    }

    /// 按 `worker_id` 切入托管 Worker 的完整原生工作渲染视图。
    pub(crate) fn open_child_view_for_worker_id(&mut self, worker_id: &str) {
        if !self
            .agent
            .managed_workers
            .iter()
            .any(|w| w.summary.worker_id == worker_id)
        {
            return;
        }
        self.agent.modal = None;
        self.agent.pinned_hud_tab = None;
        self.agent.markdown_cache.clear();
        self.agent.text_selection = None;
        self.agent.child_view = Some(ChildAgentViewState::for_worker(worker_id.to_owned()));
        self.focus = Focus::Agent(AgentFocus::Panel);
        self.request_redraw();
    }

    /// 按主时间线工具条目 `entry_id` 切入对应子代理或关联 Worker 的工作渲染视图。
    ///
    /// 参数:
    /// - `entry_id`: 主时间线工具条目 ID
    ///
    /// 返回:
    /// - 具备查看条件并成功切入时返回 `true`，不满足条件时返回 `false`
    pub(crate) fn open_child_view_for_subagent(&mut self, entry_id: u64) -> bool {
        match self.resolve_subagent_view_source(entry_id) {
            Some(ResolvedChildTarget::Worker(idx)) => {
                self.open_child_view_for_worker_idx(idx);
                true
            }
            Some(ResolvedChildTarget::LocalSubagent(eid)) => {
                let loaded = self
                    .agent
                    .subagents
                    .agents
                    .iter()
                    .find(|a| a.entry_id == eid)
                    .and_then(|agent| {
                        let cid = agent.id.clone()?;
                        let transcript = self.agent.subagents.load_agent_transcript(agent)?;
                        Some((
                            cid,
                            agent.role_label().to_owned(),
                            agent.phase.label_styled(ToolLabelStyle::Zh).to_owned(),
                            !agent.phase.finished(),
                            transcript,
                        ))
                    });
                let Some((cid, role_label, phase_label, running, transcript)) = loaded else {
                    self.agent
                        .push_toast("该子代理暂无可读的本地工作日志", false);
                    return false;
                };
                self.agent.modal = None;
                self.agent.pinned_hud_tab = None;
                self.agent.markdown_cache.clear();
                self.agent.text_selection = None;
                self.agent.child_view = Some(ChildAgentViewState::for_subagent(
                    eid,
                    cid,
                    role_label,
                    phase_label,
                    running,
                    transcript,
                ));
                self.focus = Focus::Agent(AgentFocus::Panel);
                self.request_redraw();
                true
            }
            None => false,
        }
    }

    /// 退出子 Agent 工作视图并返回主会话时间线。
    ///
    /// 返回:
    /// - 原先处于子视图并已成功退出时返回 `true`
    pub(crate) fn exit_child_agent_view(&mut self) -> bool {
        if self.agent.child_view.take().is_some() {
            self.agent.markdown_cache.clear();
            self.agent.text_selection = None;
            self.focus = Focus::Agent(AgentFocus::Composer);
            self.request_redraw();
            return true;
        }
        false
    }

    /// 汇总当前所有具备切换条件的 Worker 与 Subagent 条目（供子视图顶栏快速互切）。
    pub(crate) fn collect_switchable_child_views(&self) -> Vec<ChildViewSwitcherItem> {
        let mut out = Vec::new();
        let active_wid = match self.agent.child_view.as_ref().map(|v| &v.source) {
            Some(ChildAgentViewSource::Worker { worker_id }) => Some(worker_id.as_str()),
            _ => None,
        };
        let active_eid = match self.agent.child_view.as_ref().map(|v| &v.source) {
            Some(ChildAgentViewSource::Subagent { entry_id, .. }) => Some(*entry_id),
            _ => None,
        };

        for (idx, w) in self.agent.managed_workers.iter().enumerate() {
            let status = if w.pending_permission.is_some() {
                "待审批"
            } else {
                match w.summary.status.as_str() {
                    "starting" | "running" => "运行中",
                    "completed" | "idle" => "已完成",
                    "cancelled" => "已取消",
                    "error" => "失败",
                    _ => "就绪",
                }
            };
            out.push(ChildViewSwitcherItem {
                label: w.summary.name.clone(),
                status: status.to_owned(),
                active: active_wid == Some(w.summary.worker_id.as_str()),
                hit: ChildViewHit::OpenWorker(idx),
            });
        }

        for agent in &self.agent.subagents.agents {
            if self.find_managed_worker_for_entry(agent.entry_id).is_some() {
                continue;
            }
            if !self.agent.subagents.can_inspect_agent(agent) {
                continue;
            }
            out.push(ChildViewSwitcherItem {
                label: agent.role_label().to_owned(),
                status: agent.phase.label_styled(ToolLabelStyle::Zh).to_owned(),
                active: active_eid == Some(agent.entry_id),
                hit: ChildViewHit::OpenSubagent(agent.entry_id),
            });
        }
        out
    }

    /// 在渲染前同步当前打开子视图的存活态与本地子日志增量（仅本地运行中子代理按 300ms 节拍刷新）。
    pub(crate) fn sync_active_child_view(&mut self) {
        let need_exit_missing_worker = match self.agent.child_view.as_ref().map(|v| &v.source) {
            Some(ChildAgentViewSource::Worker { worker_id }) => !self
                .agent
                .managed_workers
                .iter()
                .any(|w| w.summary.worker_id == *worker_id),
            _ => false,
        };
        if need_exit_missing_worker {
            self.agent.child_view = None;
            self.agent.markdown_cache.clear();
            self.agent.push_toast("Worker 已关闭，已返回主会话", false);
            return;
        }

        let refresh_eid = match self.agent.child_view.as_ref().map(|v| &v.source) {
            Some(ChildAgentViewSource::Subagent {
                entry_id,
                running,
                last_refresh,
                ..
            }) if *running && last_refresh.elapsed() >= SUBAGENT_VIEW_REFRESH_INTERVAL => {
                Some(*entry_id)
            }
            _ => None,
        };
        if let Some(eid) = refresh_eid {
            let refreshed = self
                .agent
                .subagents
                .agents
                .iter()
                .find(|a| a.entry_id == eid)
                .map(|a| {
                    (
                        a.phase.label_styled(ToolLabelStyle::Zh).to_owned(),
                        !a.phase.finished(),
                        self.agent.subagents.load_agent_transcript(a),
                    )
                });
            if let (
                Some((phase_label, running, maybe_tr)),
                Some(ChildAgentViewState {
                    source:
                        ChildAgentViewSource::Subagent {
                            phase_label: cur_phase,
                            running: cur_running,
                            transcript,
                            last_refresh,
                            ..
                        },
                    ..
                }),
            ) = (refreshed, self.agent.child_view.as_mut())
            {
                *cur_phase = phase_label;
                *cur_running = running;
                *last_refresh = Instant::now();
                if let Some(tr) = maybe_tr {
                    **transcript = tr;
                }
            }
        }
    }

    /// 零污染临时挂载子 Agent 对话流与折叠态以复用主时间线渲染器，绘制完毕立即无损归还主会话状态。
    pub(crate) fn with_child_view_timeline<F>(&mut self, draw_fn: F)
    where
        F: FnOnce(&mut Self),
    {
        self.sync_active_child_view();
        let Some(mut cv) = self.agent.child_view.take() else {
            draw_fn(self);
            return;
        };

        // 1. 取出当前子视图要渲染的 Transcript 与运行态（Worker 克隆快照，Subagent 零拷贝移出）
        let (mut child_tr, child_busy, is_worker) = match &mut cv.source {
            ChildAgentViewSource::Worker { worker_id } => {
                match self
                    .agent
                    .managed_workers
                    .iter()
                    .find(|w| w.summary.worker_id == *worker_id)
                {
                    Some(w) => ((*w.transcript).clone(), w.busy, true),
                    None => {
                        self.agent.markdown_cache.clear();
                        draw_fn(self);
                        return;
                    }
                }
            }
            ChildAgentViewSource::Subagent {
                transcript,
                running,
                ..
            } => (std::mem::take(transcript.as_mut()), *running, false),
        };

        // 2. 与主会话前台渲染槽位原子互换，复用全套原生时间线组件渲染
        let prev_busy = self.agent.busy;
        let prev_connecting = self.agent.connecting;
        let prev_scroll = self.agent.timeline_scroll;
        let prev_max_scroll = self.agent.timeline_max_scroll;
        let prev_auto_follow = self.agent.auto_follow;
        let prev_async = self.agent.async_turn_last_event.take();

        std::mem::swap(&mut self.agent.transcript, &mut child_tr);
        std::mem::swap(&mut self.agent.fold_state, &mut cv.fold_state);
        std::mem::swap(&mut self.agent.expanded_thoughts, &mut cv.expanded_thoughts);
        std::mem::swap(&mut self.agent.expanded_tools, &mut cv.expanded_tools);
        std::mem::swap(
            &mut self.agent.expanded_full_outputs,
            &mut cv.expanded_full_outputs,
        );
        std::mem::swap(
            &mut self.agent.expanded_read_groups,
            &mut cv.expanded_read_groups,
        );
        std::mem::swap(&mut self.agent.expanded_plans, &mut cv.expanded_plans);

        self.agent.busy = child_busy;
        self.agent.connecting = false;
        self.agent.timeline_scroll = cv.scroll;
        self.agent.timeline_max_scroll = cv.max_scroll;
        self.agent.auto_follow = cv.auto_follow;

        draw_fn(self);

        // 3. 回写子视图最新滚动边界并完整还原主会话前台槽位
        cv.scroll = self.agent.timeline_scroll;
        cv.max_scroll = self.agent.timeline_max_scroll;
        cv.auto_follow = self.agent.auto_follow;

        self.agent.busy = prev_busy;
        self.agent.connecting = prev_connecting;
        self.agent.timeline_scroll = prev_scroll;
        self.agent.timeline_max_scroll = prev_max_scroll;
        self.agent.auto_follow = prev_auto_follow;
        self.agent.async_turn_last_event = prev_async;

        std::mem::swap(&mut self.agent.transcript, &mut child_tr);
        std::mem::swap(&mut self.agent.fold_state, &mut cv.fold_state);
        std::mem::swap(&mut self.agent.expanded_thoughts, &mut cv.expanded_thoughts);
        std::mem::swap(&mut self.agent.expanded_tools, &mut cv.expanded_tools);
        std::mem::swap(
            &mut self.agent.expanded_full_outputs,
            &mut cv.expanded_full_outputs,
        );
        std::mem::swap(
            &mut self.agent.expanded_read_groups,
            &mut cv.expanded_read_groups,
        );
        std::mem::swap(&mut self.agent.expanded_plans, &mut cv.expanded_plans);

        if !is_worker
            && let ChildAgentViewSource::Subagent { transcript, .. } = &mut cv.source
        {
            **transcript = child_tr;
        }
        self.agent.child_view = Some(cv);
    }

    /// 统一分发子 Agent 视图横幅与入口按钮的点击动作。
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
                if let Some(ChildAgentViewSource::Worker { worker_id }) =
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
            ChildViewHit::StopWorker => {
                if let Some(ChildAgentViewSource::Worker { worker_id }) =
                    self.agent.child_view.as_ref().map(|v| &v.source)
                    && let Some(host) = &self.agent.host
                {
                    host.cancel_worker(worker_id.clone());
                    self.request_redraw();
                }
            }
            ChildViewHit::MergeWorker(squash) => {
                if let Some(ChildAgentViewSource::Worker { worker_id }) =
                    self.agent.child_view.as_ref().map(|v| &v.source)
                    && let Some(host) = &self.agent.host
                {
                    host.merge_worker(worker_id.clone(), squash, false);
                    self.agent.push_toast("正在合并 Worker Worktree 变更...", false);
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

    fn active_child_worker_permission(
        &self,
    ) -> Option<(String, &winc_agent::acp::PermissionRequest)> {
        let Some(ChildAgentViewSource::Worker { worker_id }) =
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
    pub(in crate::app) fn handle_child_view_timeline_toggle(
        &mut self,
        hit: super::AgentHit,
    ) -> bool {
        use super::AgentHit;
        use winc_agent::transcript::ThoughtDisplay;

        let Some(cv) = &mut self.agent.child_view else {
            return false;
        };
        match hit {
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
                    ChildAgentViewSource::Worker { worker_id } => self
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
