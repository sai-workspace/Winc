//! 【Winc Agent】【侧栏会话多选】管理左侧历史会话的选择态、批量删除与失效项清理。

use super::sessions::{ThreadListRow, ThreadStatusKind};
use super::{AgentHit, App};
use winc_i18n::t;

/// 返回冷历史会话行的多选键 `backend|session_id`；活跃标签、子代理与活跃会话返回 None。
///
/// 参数:
/// - `row`: 侧栏线程行摘要
///
/// 返回:
/// - 可参与多选的历史冷会话返回唯一键，其余返回 None
pub(crate) fn sidebar_row_selection_key(row: &ThreadListRow) -> Option<String> {
    if row.tab_key.is_some() || row.is_child() || row.status != ThreadStatusKind::Inactive {
        return None;
    }
    let session_id = row.session_id.trim();
    if session_id.is_empty() {
        return None;
    }
    let backend = winc_agent::canonical_backend_id(&row.backend);
    Some(format!("{backend}|{session_id}"))
}

impl App {
    /// 返回侧栏当前已选中的冷历史会话数量。
    ///
    /// 返回:
    /// - 已选中会话数量
    pub(crate) fn sidebar_selected_session_count(&self) -> usize {
        self.agent.sidebar_selected_sessions.len()
    }

    /// 判断给定侧栏线程行是否处于多选高亮态。
    ///
    /// 参数:
    /// - `row`: 侧栏线程行摘要
    ///
    /// 返回:
    /// - 该行为冷历史会话且处于选中集合时返回 true
    pub(crate) fn sidebar_row_is_selected(&self, row: &ThreadListRow) -> bool {
        sidebar_row_selection_key(row)
            .is_some_and(|key| self.agent.sidebar_selected_sessions.contains(&key))
    }

    /// 在按下侧栏线程行时尝试切换多选态，返回是否已消费该次点击。
    ///
    /// 参数:
    /// - `hit`: 命中的 Agent 控件
    ///
    /// 返回:
    /// - 已处理为多选切换时返回 true
    pub(crate) fn try_toggle_sidebar_session_selection(&mut self, hit: AgentHit) -> bool {
        let idx = match hit {
            AgentHit::ThreadSelect(idx) | AgentHit::RecentResume(idx) => idx,
            _ => return false,
        };
        let rows = self.agent_thread_rows();
        let Some(row) = rows.get(idx) else {
            return false;
        };
        let Some(key) = sidebar_row_selection_key(row) else {
            return false;
        };
        let selection_mode = !self.agent.sidebar_selected_sessions.is_empty();
        if !(self.command_held() || self.pointer.modifiers.shift_key() || selection_mode) {
            return false;
        }
        self.toggle_sidebar_session_selection_key(key);
        true
    }

    /// 切换指定侧栏冷历史会话行的多选状态。
    ///
    /// 参数:
    /// - `row_idx`: `agent_thread_rows()` 中的行下标
    ///
    /// 返回:
    /// - 无返回值
    pub(crate) fn toggle_sidebar_session_selection_at_row(&mut self, row_idx: usize) {
        let key = self
            .agent_thread_rows()
            .get(row_idx)
            .and_then(sidebar_row_selection_key);
        if let Some(key) = key {
            self.toggle_sidebar_session_selection_key(key);
        }
    }

    /// 按多选键切换会话是否处于选中集合。
    ///
    /// 参数:
    /// - `key`: `backend|session_id` 形式的多选键
    ///
    /// 返回:
    /// - 无返回值
    pub(crate) fn toggle_sidebar_session_selection_key(&mut self, key: String) {
        if !self.agent.sidebar_selected_sessions.remove(&key) {
            self.agent.sidebar_selected_sessions.insert(key);
        }
        self.request_redraw();
    }

    /// 清空侧栏当前全部多选会话。
    pub(crate) fn clear_sidebar_session_selection(&mut self) {
        if !self.agent.sidebar_selected_sessions.is_empty() {
            self.agent.sidebar_selected_sessions.clear();
            self.request_redraw();
        }
    }

    /// 为侧栏当前选中的冷历史会话发起批量删除确认。
    pub(crate) fn request_delete_sidebar_selected_sessions(&mut self) {
        let targets: Vec<(String, String, String)> = self
            .agent_thread_rows()
            .iter()
            .filter(|row| self.sidebar_row_is_selected(row))
            .filter_map(|row| {
                let backend = winc_agent::canonical_backend_id(&row.backend);
                let session_id = row.session_id.trim();
                (!session_id.is_empty()).then(|| {
                    (
                        backend,
                        session_id.to_owned(),
                        row.title.clone(),
                    )
                })
            })
            .collect();
        if targets.is_empty() {
            self.flash(t!("agent-session-delete-active-blocked"));
            return;
        }
        self.confirm_delete_agent_sessions(targets);
    }

}
