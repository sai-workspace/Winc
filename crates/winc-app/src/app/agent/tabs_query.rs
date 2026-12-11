//! 【Winc Agent】【多内核标签只读查询与检索】提供稳定顺序的已打开标签清单与后台槽位定位能力。

use super::App;
use super::sessions::{ThreadListRow, ThreadSlot, ThreadStatusKind, tail_tag};

impl App {
    /// 返回按稳定顺序排列的全部已打开标签键（前台标签 + 全部后台驻留标签）。
    pub(crate) fn ordered_open_tab_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        for key in &self.agent.tab_order {
            if key == &self.agent.active_tab_key || self.agent.parallel_sessions.contains_key(key) {
                keys.push(key.clone());
            }
        }
        if !keys.iter().any(|k| k == &self.agent.active_tab_key) {
            keys.insert(0, self.agent.active_tab_key.clone());
        }
        let mut extras: Vec<(&String, &ThreadSlot)> = self
            .agent
            .parallel_sessions
            .iter()
            .filter(|(k, _)| !keys.iter().any(|e| e == *k))
            .collect();
        extras.sort_by_key(|(_, s)| std::cmp::Reverse(s.last_activity));
        for (k, _) in extras {
            keys.push(k.clone());
        }
        keys
    }

    /// 返回当前全部已打开的前台与后台多内核会话标签摘要（供顶栏标签条渲染与点击切换）。
    pub(crate) fn agent_open_tabs(&self) -> Vec<ThreadListRow> {
        let cur_cwd = self.agent_cwd();
        let fallback_cwd = self.default_agent_cwd();
        let active_backend = self.active_agent_backend_id();
        let mut tabs = Vec::new();

        for key in self.ordered_open_tab_keys() {
            if key == self.agent.active_tab_key {
                let status = if self.agent.permission.is_some() || self.agent.elicitation.is_some()
                {
                    ThreadStatusKind::WaitingInput
                } else if self.agent.busy {
                    ThreadStatusKind::Running
                } else {
                    ThreadStatusKind::ActiveIdle
                };
                let title = self
                    .agent
                    .transcript
                    .title
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| {
                        if self.agent.connecting && self.agent.transcript.session_id.is_none() {
                            format!(
                                "{} · 连接中",
                                winc_agent::backend_display_badge(&active_backend)
                            )
                        } else {
                            "新对话".to_owned()
                        }
                    });
                tabs.push(ThreadListRow {
                    tab_key: Some(key),
                    session_id: self
                        .agent
                        .transcript
                        .session_id
                        .clone()
                        .unwrap_or_default(),
                    cwd: cur_cwd.clone(),
                    title,
                    subtitle: self.current_agent_model_label(),
                    backend: active_backend.clone(),
                    status,
                    is_active: true,
                    changed_count: self.agent.changed_files.len(),
                    unread_activity: false,
                });
            } else if let Some(slot) = self.agent.parallel_sessions.get(&key) {
                let backend = winc_agent::canonical_backend_id(&slot.backend);
                let status = if slot.permission.is_some() || slot.elicitation.is_some() {
                    ThreadStatusKind::WaitingInput
                } else if slot.busy {
                    ThreadStatusKind::Running
                } else {
                    ThreadStatusKind::ActiveIdle
                };
                let sid = slot.transcript.session_id.clone().unwrap_or_default();
                let title = slot
                    .transcript
                    .title
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| {
                        if slot.connecting && sid.is_empty() {
                            format!("{} · 连接中", winc_agent::backend_display_badge(&backend))
                        } else if !sid.is_empty() {
                            format!("未命名对话 · {}", tail_tag(&sid))
                        } else {
                            "新对话".to_owned()
                        }
                    });
                let cwd = slot.effective_cwd(&fallback_cwd);
                tabs.push(ThreadListRow {
                    tab_key: Some(key),
                    session_id: sid,
                    cwd,
                    title,
                    subtitle: slot.turn_done_model_label(),
                    backend,
                    status,
                    is_active: false,
                    changed_count: slot.changed_files.len(),
                    unread_activity: slot.permission.is_some() || slot.elicitation.is_some(),
                });
            }
        }
        self.append_open_child_tabs(&mut tabs);
        tabs
    }

    /// 按 `(backend, session_id)` 在后台驻留池中查找匹配的标签键。
    ///
    /// 参数:
    /// - `backend`: 后端规范标识
    /// - `session_id`: 会话 ID
    ///
    /// 返回:
    /// - 匹配的稳定 `tab_key`
    pub(crate) fn find_parked_tab_key_by_session(
        &self,
        backend: &str,
        session_id: &str,
    ) -> Option<String> {
        let want = winc_agent::canonical_backend_id(backend);
        self.agent
            .parallel_sessions
            .iter()
            .find(|(_, slot)| {
                (slot.transcript.session_id.as_deref() == Some(session_id)
                    || slot.pending_resume.as_deref() == Some(session_id))
                    && (slot.backend == want
                        || winc_agent::canonical_backend_id(&slot.backend) == want)
            })
            .map(|(k, _)| k.clone())
    }

    /// 查找指定后端在后台驻留池中最近活跃的一个标签键。
    ///
    /// 参数:
    /// - `backend`: 后端规范标识
    ///
    /// 返回:
    /// - 最近活跃的稳定 `tab_key`
    pub(crate) fn find_latest_parked_tab_key_for_backend(&self, backend: &str) -> Option<String> {
        let want = winc_agent::canonical_backend_id(backend);
        self.agent
            .parallel_sessions
            .iter()
            .filter(|(_, slot)| winc_agent::canonical_backend_id(&slot.backend) == want)
            .max_by_key(|(_, slot)| slot.last_activity)
            .map(|(k, _)| k.clone())
    }

    /// 查找指定后端正在等待 `SessionReady` 的后台驻留标签键。
    ///
    /// 参数:
    /// - `backend`: 后端规范标识
    /// - `session_id`: 即将就绪的会话 ID
    ///
    /// 返回:
    /// - 承接本次就绪事件的稳定 `tab_key`
    pub(crate) fn find_parked_connecting_tab_key(
        &self,
        backend: &str,
        session_id: &str,
    ) -> Option<String> {
        let want = winc_agent::canonical_backend_id(backend);
        if let Some(exact) = self.find_parked_tab_key_by_session(&want, session_id) {
            return Some(exact);
        }
        self.agent
            .parallel_sessions
            .iter()
            .filter(|(_, slot)| {
                winc_agent::canonical_backend_id(&slot.backend) == want
                    && slot.connecting
                    && slot.transcript.session_id.is_none()
            })
            .max_by_key(|(_, slot)| slot.last_activity)
            .map(|(k, _)| k.clone())
    }
}
