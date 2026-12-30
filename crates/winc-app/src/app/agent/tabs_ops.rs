//! 【Winc Agent】【多标签激活与关闭操作】负责按索引或稳定 `tab_key` 切换活跃标签，
//! 以及安全关闭前台/后台标签（含取消在途任务、丢弃迟到建连回包与无剩余标签时重置空白对话）。

use std::path::PathBuf;

use winc_agent::acp::AcpCommand;

use super::{App, Focus};

impl App {
    /// 按顶栏多标签索引激活对应标签页（兼容任意 ACP 内核与建连中标签）。
    ///
    /// 参数:
    /// - `tab_idx`: 顶栏渲染的标签索引
    pub(crate) fn activate_agent_tab_at(&mut self, tab_idx: usize) {
        let tabs = self.agent_open_tabs();
        let Some(tab) = tabs.get(tab_idx) else {
            return;
        };
        if tab.is_active && !tab.is_child() {
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.request_redraw();
            return;
        }
        if let Some(key) = tab.tab_key.clone() {
            self.activate_agent_tab_by_key(&key);
        } else if !tab.session_id.is_empty() {
            self.switch_or_resume_agent_thread_for_backend(
                &tab.session_id,
                Some(&tab.backend),
                (!tab.cwd.trim().is_empty()).then_some(tab.cwd.as_str()),
            );
        }
    }

    /// 按稳定 `tab_key` 将后台驻留标签切换至前台（原前台标签自动驻留保留）。
    ///
    /// 参数:
    /// - `key`: 目标标签唯一键
    pub(crate) fn activate_agent_tab_by_key(&mut self, key: &str) {
        if self.activate_child_tab(key) {
            return;
        }
        if key == self.agent.active_tab_key {
            self.exit_child_agent_view();
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.request_redraw();
            return;
        }
        let Some(slot) = self.agent.parallel_sessions.remove(key) else {
            return;
        };
        let old_key = self.agent.active_tab_key.clone();
        if !self.park_foreground_thread() {
            self.agent.tab_order.retain(|k| k != &old_key);
        }
        self.restore_tab_slot(key.to_owned(), slot);
        self.sync_agent_worker_scope();
    }

    /// 按顶栏多标签索引关闭对应标签页（关闭当前标签时自动切换至相邻存活标签，支持跨内核无缝切换）。
    ///
    /// 参数:
    /// - `tab_idx`: 顶栏渲染的标签索引
    pub(crate) fn close_agent_tab_at(&mut self, tab_idx: usize) {
        let tabs = self.agent_open_tabs();
        let Some(tab) = tabs.get(tab_idx) else {
            return;
        };
        if let Some(key) = tab.tab_key.clone() {
            self.close_agent_tab_by_key(&key);
        }
    }

    /// 按稳定 `tab_key` 关闭指定标签页。
    ///
    /// 参数:
    /// - `key`: 待关闭标签的唯一键
    pub(crate) fn close_agent_tab_by_key(&mut self, key: &str) {
        if self.close_child_tab(key) {
            return;
        }
        // 1. 关闭后台驻留标签：取消在途任务、标记迟到建连丢弃计数并直接销毁，不影响当前前台标签
        if key != self.agent.active_tab_key {
            if let Some(slot) = self.agent.parallel_sessions.remove(key) {
                let backend = winc_agent::canonical_backend_id(&slot.backend);
                self.mirror_agent_tab_closed(&backend, slot.transcript.session_id.as_deref());
                if slot.busy
                    && let Some(sid) = slot.transcript.session_id.as_deref()
                    && let Some(host) = &self.agent.host
                    && !host.is_shared_backend(&backend)
                {
                    let _ = host.send_to(
                        &backend,
                        AcpCommand::Cancel {
                            session_id: sid.to_owned(),
                        },
                    );
                }
                if slot.connecting && slot.transcript.session_id.is_none() {
                    *self
                        .agent
                        .discarded_session_ready
                        .entry(backend)
                        .or_insert(0) += 1;
                }
            }
            self.agent.tab_order.retain(|k| k != key);
            self.request_redraw();
            return;
        }

        // 2. 关闭当前前台标签：先取消自身在途任务，再优先切到相邻的另一已打开标签（支持跨内核）
        self.park_child_view();
        let closing_backend = self.active_agent_backend_id();
        let closing_sid = self.agent.transcript.session_id.clone();
        self.mirror_agent_tab_closed(&closing_backend, closing_sid.as_deref());
        let closing_connecting =
            self.agent.connecting && self.agent.transcript.session_id.is_none();
        if self.agent.busy
            && let Some(sid) = self.agent.transcript.session_id.clone()
            && let Some(host) = &self.agent.host
            && !host.is_shared_backend(&closing_backend)
        {
            let _ = host.send_to(&closing_backend, AcpCommand::Cancel { session_id: sid });
        }

        let ordered = self.ordered_open_tab_keys();
        let pos = ordered.iter().position(|k| k == key);
        let neighbor = pos.and_then(|i| {
            ordered
                .get(i + 1)
                .or_else(|| i.checked_sub(1).and_then(|p| ordered.get(p)))
                .cloned()
        });
        self.agent.parallel_sessions.remove(key);
        self.agent.tab_order.retain(|k| k != key);

        let next_key = neighbor
            .filter(|k| self.agent.parallel_sessions.contains_key(k))
            .or_else(|| self.agent.parallel_sessions.keys().next().cloned());

        if let Some(target_key) = next_key
            && let Some(slot) = self.agent.parallel_sessions.remove(&target_key)
        {
            if closing_connecting {
                *self
                    .agent
                    .discarded_session_ready
                    .entry(closing_backend)
                    .or_insert(0) += 1;
            }
            self.restore_tab_slot(target_key, slot);
            self.sync_agent_worker_scope();
            return;
        }

        // 3. 已无其他标签时，在当前内核重置为一条干净的新对话标签并回归编辑器默认工作区
        let fresh_key = self.alloc_agent_tab_key();
        self.agent.active_tab_key = fresh_key;
        let default_cwd = self.default_agent_cwd();
        self.agent.workspace_override =
            (!default_cwd.trim().is_empty()).then(|| PathBuf::from(&default_cwd));
        self.agent.last_cwd = (!default_cwd.trim().is_empty()).then(|| default_cwd.clone());
        self.reset_foreground_transcript_for_new_session(None, None);
        let backend = self.active_agent_backend_id();
        if !closing_connecting
            && self.agent.initialized_backends.contains(&backend)
            && let Some(host) = &self.agent.host
        {
            let _ = host.send_to(&backend, AcpCommand::NewSession { cwd: default_cwd });
        }
        self.focus = self.agent_content_focus();
        self.request_redraw();
    }
}
