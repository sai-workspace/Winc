//! 【Winc Agent】【历史子会话】按父会话标识将已归档的内置子会话映射到只读标签。

use std::collections::HashSet;

use super::App;
use super::sessions::{ThreadListRow, ThreadStatusKind};
use super::subagent_view::ChildAgentViewState;
use winc_agent::kernel::personal::extract_bot_id_from_session_key;
use winc_agent::subagent::transcript_view::load_builtin_session_transcript;

impl App {
    /// 【Winc Agent】【归属检查】在 rows 中标记当前 Bot 直接派发的内置历史会话，绘制时不读取磁盘
    pub(super) fn mark_bot_archive_rows(&self, rows: &mut [ThreadListRow]) {
        let session_id = self.agent.transcript.session_id.as_deref();
        let bot = self
            .agent
            .active_bot
            .as_ref()
            .map(|(id, _)| id.clone())
            .or_else(|| session_id.and_then(extract_bot_id_from_session_key));
        let Some(bot) = bot else { return };
        let ids: HashSet<_> = self
            .agent
            .recent_sessions
            .iter()
            .filter(|s| {
                s.backend == "builtin"
                    && s.parent_session_id.as_deref().is_some_and(|parent| {
                        Some(parent) == session_id
                            || extract_bot_id_from_session_key(parent)
                                .is_some_and(|id| id.eq_ignore_ascii_case(&bot))
                    })
            })
            .map(|s| s.session_id.as_str())
            .collect();
        for row in rows {
            if row.tab_key.is_some()
                || row.backend != "builtin"
                || !ids.contains(row.session_id.as_str())
            {
                continue;
            }
            row.tab_key = Some(format!("child:history:{}", row.session_id));
            row.title = format!("子会话 · {}", row.title);
            row.is_active = self.child_tab_is_active(row);
        }
    }

    /// 【Winc Agent】【打开历史子会话】根据 sid 读取已归档的对话并复用 Markdown 时间线
    pub(super) fn open_bot_archive(&mut self, sid: &str) {
        let mut rows = self.agent_all_thread_rows();
        self.mark_bot_archive_rows(&mut rows);
        let Some(mut row) = rows
            .into_iter()
            .find(|r| r.is_child() && r.session_id == sid)
        else {
            return;
        };
        let Some(transcript) = load_builtin_session_transcript(sid) else {
            self.agent.push_toast("未找到可读的子会话记录", false);
            self.request_redraw();
            return;
        };
        row.status = ThreadStatusKind::ActiveIdle;
        let view = ChildAgentViewState::for_subagent(
            None,
            sid.to_owned(),
            row.title.clone(),
            "历史记录".into(),
            false,
            transcript,
        );
        self.display_child_tab(row, view);
    }
}
