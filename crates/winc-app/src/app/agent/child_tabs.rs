//! 【Winc Agent】【子会话标签】在主会话内保存只读子标签，独立维护时间线位置与折叠状态。

use super::sessions::{ThreadListRow, ThreadStatusKind};
use super::subagent_view::{ChildAgentViewSource, ChildAgentViewState, ChildViewHit};
use super::{AgentFocus, App, Focus};

/// 当前标签的视图由 `AgentState` 持有，切出时归还到对应标签
pub(crate) struct ChildTab {
    row: ThreadListRow,
    parked: Option<ChildAgentViewState>,
}

impl ThreadListRow {
    /// 【Winc Agent】【识别子会话】返回此行是否使用子会话专属标签键
    pub(crate) fn is_child(&self) -> bool {
        self.tab_key
            .as_deref()
            .is_some_and(|key| key.starts_with("child:"))
    }
}

impl App {
    /// 【Winc Agent】【识别主会话】返回当前是否为已绑定或正在恢复的 Bot 会话
    pub(crate) fn is_bot_thread(&self) -> bool {
        self.agent.active_bot.is_some()
            || self
                .agent
                .transcript
                .session_id
                .as_deref()
                .is_some_and(|id| id.starts_with("bot_"))
    }

    /// 【Winc Agent】【查询子标签】返回侧栏行 row 对应的标签是否已打开
    pub(crate) fn child_tab_is_open(&self, row: &ThreadListRow) -> bool {
        self.agent
            .child_tabs
            .iter()
            .any(|t| t.row.tab_key == row.tab_key)
    }

    /// 【Winc Agent】【查询子标签】返回 row 是否为当前选中的子标签
    pub(super) fn child_tab_is_active(&self, row: &ThreadListRow) -> bool {
        self.agent
            .child_tabs
            .iter()
            .any(|t| t.parked.is_none() && t.row.tab_key == row.tab_key)
    }

    /// 【Winc Agent】【构造子会话行】按目标 hit 生成稳定键和标题，来源已失效时返回空
    fn child_thread_row(&self, hit: ChildViewHit) -> Option<ThreadListRow> {
        let (key, name, session_id, backend, status) = match hit {
            ChildViewHit::OpenWorker(idx) => {
                let w = self.agent.managed_workers.get(idx)?;
                let s = &w.summary;
                let status = if w.pending_permission.is_some() {
                    ThreadStatusKind::WaitingInput
                } else if w.busy {
                    ThreadStatusKind::Running
                } else {
                    ThreadStatusKind::ActiveIdle
                };
                (
                    format!("child:worker:{}", s.worker_id),
                    if s.name.trim().is_empty() {
                        s.worker_id.clone()
                    } else {
                        s.name.clone()
                    },
                    s.session_id.clone().unwrap_or_default(),
                    s.acp.clone(),
                    status,
                )
            }
            ChildViewHit::OpenSubagent(eid) => {
                let a = self
                    .agent
                    .subagents
                    .agents
                    .iter()
                    .find(|a| a.entry_id == eid)?;
                (
                    format!("child:local:{eid}"),
                    a.role_label().to_owned(),
                    a.id.clone()?,
                    self.active_agent_backend_id(),
                    if a.phase.finished() {
                        ThreadStatusKind::ActiveIdle
                    } else {
                        ThreadStatusKind::Running
                    },
                )
            }
            _ => return None,
        };
        let is_active = self
            .agent
            .child_tabs
            .iter()
            .any(|t| t.parked.is_none() && t.row.tab_key.as_ref() == Some(&key));
        Some(ThreadListRow {
            tab_key: Some(key),
            session_id,
            cwd: self.agent_cwd(),
            title: format!("子会话 · {name}"),
            subtitle: String::new(),
            backend,
            status,
            is_active,
            changed_count: 0,
            unread_activity: false,
        })
    }

    /// 【Winc Agent】【侧栏子会话】在当前 Bot 行下插入可读的子会话，移除 rows 中重复的历史入口
    pub(super) fn insert_sidebar_children(&self, rows: &mut Vec<ThreadListRow>) {
        if !self.is_bot_thread() {
            return;
        }
        let children: Vec<_> = self
            .collect_switchable_child_views()
            .into_iter()
            .filter_map(|item| self.child_thread_row(item.hit))
            .collect();
        self.mark_bot_archive_rows(rows);
        rows.retain(|r| {
            (r.tab_key.is_some() && !r.is_child())
                || r.session_id.is_empty()
                || !children.iter().any(|c| {
                    c.session_id == r.session_id
                        && (r.backend == c.backend || r.backend == "daemon")
                })
        });
        let pos = rows
            .iter()
            .position(|r| r.tab_key.as_ref() == Some(&self.agent.active_tab_key))
            .map_or(0, |i| {
                rows[i].is_active = self.agent.child_view.is_none();
                i + 1
            });
        rows.splice(pos..pos, children);
    }

    /// 【Winc Agent】【切换侧栏】按过滤后的行号 idx 打开子标签、驻留标签或历史会话
    pub(super) fn select_agent_sidebar_thread(&mut self, idx: usize) {
        let Some(row) = self.agent_thread_rows().into_iter().nth(idx) else {
            return;
        };
        if (!row.is_child() && self.agent.child_view.is_none()) || !self.agent.open {
            self.open_agent();
        }
        if let Some(key) = row.tab_key {
            self.activate_agent_tab_by_key(&key);
        } else {
            self.switch_or_resume_agent_thread_for_backend(
                &row.session_id,
                Some(&row.backend),
                (!row.cwd.trim().is_empty()).then_some(row.cwd.as_str()),
            );
        }
    }

    /// 【Winc Agent】【更新子标签】跟随托管快照的状态变化，移除已释放的后台 Worker 标签
    pub(super) fn refresh_child_tabs(&mut self) {
        let workers = &self.agent.managed_workers;
        self.agent.child_tabs.retain_mut(|tab| {
            let Some(id) = tab
                .row
                .tab_key
                .as_deref()
                .and_then(|k| k.strip_prefix("child:worker:"))
            else {
                return true;
            };
            let Some(w) = workers.iter().find(|w| w.summary.worker_id == id) else {
                return false;
            };
            tab.row.status = if w.pending_permission.is_some() {
                ThreadStatusKind::WaitingInput
            } else if w.busy {
                ThreadStatusKind::Running
            } else {
                ThreadStatusKind::ActiveIdle
            };
            tab.row.session_id = w.summary.session_id.clone().unwrap_or_default();
            true
        });
    }

    /// 【Winc Agent】【标签条】将当前主会话下已经打开的子会话追加到 tabs
    pub(super) fn append_open_child_tabs(&self, tabs: &mut Vec<ThreadListRow>) {
        if self.agent.child_view.is_some() {
            for tab in &mut *tabs {
                tab.is_active = false;
            }
        }
        for child in &self.agent.child_tabs {
            let mut row = child.row.clone();
            row.is_active = child.parked.is_none();
            tabs.push(row);
        }
    }

    /// 【Winc Agent】【驻留子标签】保存当前子视图，返回是否存在活动子标签
    pub(super) fn park_child_view(&mut self) -> bool {
        let Some(view) = self.agent.child_view.take() else {
            return false;
        };
        if let Some(tab) = self
            .agent
            .child_tabs
            .iter_mut()
            .find(|t| t.parked.is_none())
        {
            tab.parked = Some(view);
        }
        true
    }

    /// 【Winc Agent】【打开子标签】从 view 对应的数据源打开或复用标签，保持主会话继续接收事件
    pub(super) fn show_child_tab(&mut self, view: ChildAgentViewState) {
        let hit = match &view.source {
            ChildAgentViewSource::Worker { worker_id, .. } => {
                let Some(idx) = self
                    .agent
                    .managed_workers
                    .iter()
                    .position(|w| &w.summary.worker_id == worker_id)
                else {
                    return;
                };
                ChildViewHit::OpenWorker(idx)
            }
            ChildAgentViewSource::Subagent { entry_id, .. } => {
                let Some(eid) = entry_id else { return };
                ChildViewHit::OpenSubagent(*eid)
            }
        };
        let Some(row) = self.child_thread_row(hit) else {
            return;
        };
        self.display_child_tab(row, view);
    }

    /// 【Winc Agent】【显示子标签】按 row 中的稳定键保存当前状态并安装目标 view
    pub(super) fn display_child_tab(&mut self, row: ThreadListRow, view: ChildAgentViewState) {
        let Some(key) = row.tab_key.clone() else {
            return;
        };
        if !self.child_tab_is_open(&row) {
            self.agent.child_tabs.push(ChildTab {
                row,
                parked: Some(view),
            });
        }
        self.restore_child_tab(&key);
    }

    /// 【Winc Agent】【激活子标签】按稳定键 key 定位最新的 Worker 或子代理，返回是否处理
    pub(super) fn activate_child_tab(&mut self, key: &str) -> bool {
        if !key.starts_with("child:") {
            return false;
        }
        if self.restore_child_tab(key) {
            return true;
        }
        if let Some(id) = key.strip_prefix("child:history:") {
            self.open_bot_archive(id);
            return true;
        }
        if let Some(id) = key.strip_prefix("child:worker:") {
            self.open_child_view_for_worker_id(id);
            return true;
        }
        if let Some(eid) = key
            .strip_prefix("child:local:")
            .and_then(|s| s.parse().ok())
        {
            self.open_child_view_for_subagent(eid);
            return true;
        }
        false
    }

    /// 【Winc Agent】【恢复子标签】从已打开的标签中恢复 key 对应的状态，返回是否命中
    fn restore_child_tab(&mut self, key: &str) -> bool {
        let Some(index) = self
            .agent
            .child_tabs
            .iter()
            .position(|t| t.row.tab_key.as_deref() == Some(key))
        else {
            return false;
        };
        if self.agent.child_tabs[index].parked.is_some() {
            self.park_child_view();
            self.agent.child_view = self.agent.child_tabs[index].parked.take();
            self.agent.markdown_cache.clear();
            self.agent.text_selection = None;
        }
        self.agent.modal = None;
        self.agent.pinned_hud_tab = None;
        self.focus = Focus::Agent(AgentFocus::Panel);
        self.request_redraw();
        true
    }

    /// 【Winc Agent】【关闭子标签】移除当前查看的标签并恢复主会话，不终止 Worker
    pub(super) fn close_active_child_tab(&mut self) {
        self.agent.child_tabs.retain(|t| t.parked.is_some());
        self.exit_child_agent_view();
    }

    /// 【Winc Agent】【关闭子标签】按 key 关闭标签，返回是否属于子会话
    pub(super) fn close_child_tab(&mut self, key: &str) -> bool {
        if !key.starts_with("child:") {
            return false;
        }
        if let Some(idx) = self
            .agent
            .child_tabs
            .iter()
            .position(|t| t.row.tab_key.as_deref() == Some(key))
        {
            if self.agent.child_tabs[idx].parked.is_none() {
                self.close_active_child_tab();
            } else {
                self.agent.child_tabs.remove(idx);
                self.request_redraw();
            }
        }
        true
    }
}
