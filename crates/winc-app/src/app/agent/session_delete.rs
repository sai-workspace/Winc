//! 【Winc Agent】【历史会话删除】处理侧栏右键与 /sessions 选择器的删除确认、本机会话文件删除、
//! 内存缓存清理以及删除后的选择器刷新。

use super::App;
use super::modals::{
    AgentModal, AgentPickerKind, is_deletable_session_item, session_picker_history_target,
};
use super::sessions::ThreadStatusKind;
use crate::app::UserEvent;
use winc_i18n::t;

impl App {
    /// 弹出删除历史会话确认框；仅允许删除未激活且未打开标签的冷会话。
    ///
    /// 参数:
    /// - backend: 会话所属后端标识
    /// - `session_id`: 待删除会话 ID
    /// - title: 用于确认框与提示展示的会话标题
    pub(crate) fn confirm_delete_agent_session(
        &mut self,
        backend: &str,
        session_id: &str,
        title: &str,
    ) {
        let canonical = winc_agent::canonical_backend_id(backend);
        let sid = session_id.trim();
        if sid.is_empty() {
            return;
        }

        // 1. 仅允许删除当前侧栏中仍处于未激活状态、未打开为标签的冷会话
        if !self.is_cold_agent_session(&canonical, sid) {
            self.flash(t!("agent-session-delete-active-blocked"));
            return;
        }

        // 2. 构造确认框文案并携带删除目标事件等待用户确认
        let name = if title.trim().is_empty() {
            sid.to_owned()
        } else {
            title.trim().to_owned()
        };
        let badge = winc_agent::backend_display_badge(&canonical);
        let message = t!("agent-session-delete-confirm", title = name.clone());
        let detail = t!(
            "agent-session-delete-confirm-detail",
            backend = badge,
            id = sid.to_owned()
        );
        let action = t!("agent-session-delete-confirm-action");
        let backend_for_event = canonical;
        let sid_for_event = sid.to_owned();
        let title_for_event = name;
        self.show_confirm(&message, &detail, action, move |ok| {
            ok.then(|| UserEvent::DeleteAgentSession {
                backend: backend_for_event.clone(),
                session_id: sid_for_event.clone(),
                title: title_for_event.clone(),
            })
        });
    }

    /// 确认 /sessions 选择器中指定筛选下标对应历史会话的删除。
    ///
    /// 参数:
    /// - `filtered_idx`: 当前筛选结果中的行下标
    pub(crate) fn confirm_delete_agent_picker_session(&mut self, filtered_idx: usize) {
        let Some((backend, session_id, title)) = self.agent_picker_delete_target(filtered_idx)
        else {
            return;
        };
        self.confirm_delete_agent_session(&backend, &session_id, &title);
    }

    /// 确认 /sessions 选择器当前选中历史会话的删除。
    ///
    /// 返回:
    /// - true 表示已进入确认流程；false 表示当前选中项不是可删除历史会话
    pub(crate) fn confirm_delete_agent_picker_selected(&mut self) -> bool {
        let has_checked = matches!(
            self.agent.modal.as_ref(),
            Some(AgentModal::Picker(picker))
                if picker.kind == AgentPickerKind::Session
                    && !picker.selected_session_ids.is_empty()
        );
        let selected = self.agent_picker_selected_delete_targets();
        if has_checked {
            if selected.is_empty() {
                self.flash(t!("agent-session-delete-active-blocked"));
                return true;
            }
            if selected.len() > 1 {
                self.confirm_delete_agent_sessions(selected);
            } else if let Some((backend, session_id, title)) = selected.into_iter().next() {
                self.confirm_delete_agent_session(&backend, &session_id, &title);
            }
            return true;
        }
        let Some(filtered_idx) = self.agent_picker_selected_history_index() else {
            return false;
        };
        self.confirm_delete_agent_picker_session(filtered_idx);
        true
    }

    /// 切换当前筛选结果中冷历史会话的批量勾选状态。
    ///
    /// 参数:
    /// - `filtered_idx`: 筛选后列表中的行下标。
    ///
    /// 返回:
    /// - 无返回值。
    pub(crate) fn toggle_agent_picker_session_selection(&mut self, filtered_idx: usize) {
        let target = match &self.agent.modal {
            Some(AgentModal::Picker(picker)) if picker.kind == AgentPickerKind::Session => picker
                .filtered_indices()
                .get(filtered_idx)
                .and_then(|&orig| picker.items.get(orig))
                .filter(|item| is_deletable_session_item(picker.kind, item))
                .map(|item| item.id.clone()),
            _ => None,
        };
        let Some(id) = target else {
            return;
        };
        if let Some(AgentModal::Picker(picker)) = &mut self.agent.modal {
            if !picker.selected_session_ids.remove(&id) {
                picker.selected_session_ids.insert(id);
            }
        }
        self.request_redraw();
    }

    /// 切换当前筛选范围内所有冷历史会话的勾选状态。
    ///
    /// 参数:
    /// - 无。
    ///
    /// 返回:
    /// - 无返回值。
    pub(crate) fn toggle_all_agent_picker_session_selection(&mut self) {
        let Some(AgentModal::Picker(picker)) = &mut self.agent.modal else {
            return;
        };
        if picker.kind != AgentPickerKind::Session {
            return;
        }
        let visible: Vec<String> = picker
            .filtered_indices()
            .into_iter()
            .filter_map(|orig| picker.items.get(orig))
            .filter(|item| is_deletable_session_item(picker.kind, item))
            .map(|item| item.id.clone())
            .collect();
        let all_selected = !visible.is_empty()
            && visible
                .iter()
                .all(|id| picker.selected_session_ids.contains(id));
        for id in visible {
            if all_selected {
                picker.selected_session_ids.remove(&id);
            } else {
                picker.selected_session_ids.insert(id);
            }
        }
        self.request_redraw();
    }

    /// 为当前已勾选的冷历史会话建立一次性批量删除确认。
    ///
    /// 参数:
    /// - `targets`: 后端标识、会话 ID 与标题组成的删除目标列表。
    ///
    /// 返回:
    /// - 无返回值。
    pub(crate) fn confirm_delete_agent_sessions(&mut self, targets: Vec<(String, String, String)>) {
        // 1. 确认弹窗打开期间重新过滤已激活或已关闭的会话
        let targets: Vec<_> = targets
            .into_iter()
            .filter(|(backend, session_id, _)| {
                self.is_cold_agent_session(&winc_agent::canonical_backend_id(backend), session_id)
            })
            .collect();
        if targets.is_empty() {
            self.flash(t!("agent-session-delete-active-blocked"));
            return;
        }
        if targets.len() < 2 {
            if let Some((backend, session_id, title)) = targets.into_iter().next() {
                self.confirm_delete_agent_session(&backend, &session_id, &title);
            }
            return;
        }
        let count = targets.len();
        let message = t!("agent-session-delete-many-confirm", count = count);
        let detail = t!("agent-session-delete-many-detail", count = count);
        let action = t!("agent-session-delete-confirm-action");
        self.show_confirm(&message, &detail, action, move |ok| {
            ok.then(|| UserEvent::DeleteAgentSessions {
                targets: targets.clone(),
            })
        });
    }

    /// 执行已确认的历史会话删除：删除本机会话文件并同步清理内存列表。
    ///
    /// 参数:
    /// - backend: 会话所属后端标识
    /// - `session_id`: 待删除会话 ID
    /// - title: 成功提示展示的会话标题
    pub(crate) fn delete_agent_session(&mut self, backend: &str, session_id: &str, title: &str) {
        let storage = super::connect::store_path::resolve_winc_launch_storage_paths();
        self.delete_agent_session_with_sessions_dir(
            backend,
            session_id,
            title,
            storage.sessions_dir.as_deref(),
        );
    }

    /// 批量删除确认过的历史会话，并在完成后集中刷新缓存和选择器。
    ///
    /// 参数:
    /// - `targets`: 后端标识、会话 ID 与标题组成的目标列表。
    ///
    /// 返回:
    /// - 无返回值。
    pub(crate) fn delete_agent_sessions(&mut self, targets: &[(String, String, String)]) {
        let storage = super::connect::store_path::resolve_winc_launch_storage_paths();
        let mut deleted = 0usize;
        let mut failed = 0usize;
        // 1. 逐条校验状态并移除冷历史会话文件
        for (backend, session_id, _) in targets {
            let canonical = winc_agent::canonical_backend_id(backend);
            if !self.is_cold_agent_session(&canonical, session_id) {
                failed += 1;
                continue;
            }
            match winc_agent::delete_local_session(
                &canonical,
                session_id,
                storage.sessions_dir.as_deref(),
            ) {
                Ok(_) => {
                    deleted += 1;
                    self.agent.sidebar_selected_sessions.remove(&format!(
                        "{}|{}",
                        canonical,
                        session_id.trim()
                    ));
                    self.remove_agent_session_from_cache(&canonical, session_id);
                }
                Err(_) => failed += 1,
            }
        }
        // 2. 本轮有删除成功项时集中刷新列表与后台发现
        if deleted > 0 {
            self.rebuild_recent_sessions_from_cache();
            self.refresh_agent_picker_session_items();
            self.request_async_session_discovery(true);
        }
        let message = if failed == 0 {
            t!("agent-session-delete-many-success", count = deleted)
        } else {
            t!(
                "agent-session-delete-many-partial",
                deleted = deleted,
                failed = failed
            )
        };
        self.flash(message);
        self.request_redraw();
    }

    /// 使用指定便携版内置会话目录执行历史会话删除（测试环境可直接注入临时目录）。
    ///
    /// 参数:
    /// - backend: 会话所属后端标识
    /// - `session_id`: 待删除会话 ID
    /// - title: 成功提示展示的会话标题
    /// - `builtin_sessions_override`: 可选便携版内置会话根目录覆盖
    pub(crate) fn delete_agent_session_with_sessions_dir(
        &mut self,
        backend: &str,
        session_id: &str,
        title: &str,
        builtin_sessions_override: Option<&std::path::Path>,
    ) {
        let canonical = winc_agent::canonical_backend_id(backend);
        let sid = session_id.trim();
        if sid.is_empty() {
            return;
        }

        // 1. 删除前再次校验会话仍为冷会话，避免确认框打开期间会话被激活后误删
        if !self.is_cold_agent_session(&canonical, sid) {
            self.flash(t!("agent-session-delete-active-blocked"));
            return;
        }

        // 2. 调用共享核心删除本机会话文件，便携版内置目录优先并回退默认目录
        match winc_agent::delete_local_session(&canonical, sid, builtin_sessions_override) {
            Ok(_) => {
                // 3. 删除成功后清理内存缓存并刷新选择器与后台会话发现
                self.agent
                    .sidebar_selected_sessions
                    .remove(&format!("{canonical}|{sid}"));
                self.remove_agent_session_from_cache(&canonical, sid);
                self.rebuild_recent_sessions_from_cache();
                self.refresh_agent_picker_session_items();
                self.request_async_session_discovery(true);
                let name = if title.trim().is_empty() {
                    sid
                } else {
                    title.trim()
                };
                self.flash(t!("agent-session-delete-success", title = name.to_owned()));
                self.request_redraw();
            }
            Err(err) => {
                self.flash(t!("agent-session-delete-failed", error = err.to_string()));
                self.request_redraw();
            }
        }
    }

    /// 判断指定后端会话当前是否仍为未激活且未打开标签的冷会话。
    fn is_cold_agent_session(&self, canonical_backend: &str, session_id: &str) -> bool {
        self.agent_all_thread_rows().iter().any(|row| {
            row.tab_key.is_none()
                && !row.is_child()
                && row.status == ThreadStatusKind::Inactive
                && row.session_id == session_id
                && winc_agent::canonical_backend_id(&row.backend) == canonical_backend
        })
    }

    /// 清理扫描缓存、在线宿主桶与合并列表中的指定会话，避免删除后列表残留。
    fn remove_agent_session_from_cache(&mut self, canonical_backend: &str, session_id: &str) {
        let matches = |backend: &str, sid: &str| {
            sid == session_id && winc_agent::canonical_backend_id(backend) == canonical_backend
        };
        self.agent
            .discovered_disk_sessions
            .retain(|summary| !matches(&summary.backend, &summary.session_id));
        for (key, list) in &mut self.agent.host_sessions_by_backend {
            let key_matches = winc_agent::canonical_backend_id(key) == canonical_backend;
            list.retain(|summary| {
                !(summary.session_id == session_id
                    && (key_matches || matches(&summary.backend, &summary.session_id)))
            });
        }
        self.agent
            .recent_sessions
            .retain(|summary| !matches(&summary.backend, &summary.session_id));
    }

    /// 从 /sessions 选择器当前筛选结果解析可删除历史会话的后端、ID 与标题。
    fn agent_picker_delete_target(&self, filtered_idx: usize) -> Option<(String, String, String)> {
        let AgentModal::Picker(picker) = self.agent.modal.as_ref()? else {
            return None;
        };
        if picker.kind != AgentPickerKind::Session {
            return None;
        }
        let orig = *picker.filtered_indices().get(filtered_idx)?;
        let item = picker.items.get(orig)?;
        if !is_deletable_session_item(picker.kind, item) {
            return None;
        }
        let (backend, session_id) = session_picker_history_target(&item.id)?;
        Some((
            backend.to_owned(),
            session_id.to_owned(),
            item.label.clone(),
        ))
    }

    /// 返回当前 /sessions 选择器选中行在筛选结果中的下标（仅可删除历史会话）。
    fn agent_picker_selected_history_index(&self) -> Option<usize> {
        let AgentModal::Picker(picker) = self.agent.modal.as_ref()? else {
            return None;
        };
        if picker.kind != AgentPickerKind::Session {
            return None;
        }
        let orig = *picker.filtered_indices().get(picker.selected)?;
        let item = picker.items.get(orig)?;
        is_deletable_session_item(picker.kind, item).then_some(picker.selected)
    }

    /// 返回会话选择器中已勾选且仍可删除的后端、会话 ID 与显示标题。
    ///
    /// 参数:
    /// - 无。
    ///
    /// 返回:
    /// - 通过会话条目筛选的后端、会话 ID 与标题列表。
    fn agent_picker_selected_delete_targets(&self) -> Vec<(String, String, String)> {
        let Some(AgentModal::Picker(picker)) = self.agent.modal.as_ref() else {
            return Vec::new();
        };
        if picker.kind != AgentPickerKind::Session || picker.selected_session_ids.is_empty() {
            return Vec::new();
        }
        picker
            .items
            .iter()
            .filter(|item| {
                picker.selected_session_ids.contains(&item.id)
                    && is_deletable_session_item(picker.kind, item)
            })
            .filter_map(|item| {
                let (backend, session_id) = session_picker_history_target(&item.id)?;
                Some((
                    backend.to_owned(),
                    session_id.to_owned(),
                    item.label.clone(),
                ))
            })
            .collect()
    }

    /// 删除后原地重建 /sessions 选择器条目并修正选中下标。
    pub(crate) fn refresh_agent_picker_session_items(&mut self) {
        let is_session = matches!(
            self.agent.modal.as_ref(),
            Some(AgentModal::Picker(picker)) if picker.kind == AgentPickerKind::Session
        );
        if !is_session {
            return;
        }
        let refreshed = self.build_session_picker_items();
        if let Some(AgentModal::Picker(picker)) = &mut self.agent.modal {
            picker.items = refreshed;
            let deletable: std::collections::HashSet<String> = picker
                .items
                .iter()
                .filter(|item| is_deletable_session_item(picker.kind, item))
                .map(|item| item.id.clone())
                .collect();
            picker
                .selected_session_ids
                .retain(|id| deletable.contains(id));
            let len = picker.filtered_indices().len();
            if len == 0 {
                picker.selected = 0;
            } else {
                picker.selected = picker.selected.min(len - 1);
            }
            picker.reveal_selected = true;
        }
        self.request_redraw();
    }
}
