//! 【Winc Agent】【回合收尾与排队】处理后台回合完成落款及空闲队列继续派发。

use std::time::Instant;

use winc_agent::acp::TurnUsage;
use winc_agent::transcript::short_id;

use super::super::App;

impl App {
    /// 将后台标签的 `PromptFinished` 事件定向落盘并使用该槽位自身的模型标签生成回合落款。
    ///
    /// 参数:
    /// - `backend`: 事件来源后端规范标识
    /// - `prompt_id`: 回合请求编号
    /// - `stop_reason`: 结束原因
    /// - `usage`: 可选 Token 用量统计
    ///
    /// 返回:
    /// - `true` 表示命中后台驻留槽位并已消费
    pub(in crate::app::agent) fn route_background_prompt_finished(
        &mut self,
        backend: &str,
        prompt_id: u64,
        stop_reason: &str,
        usage: Option<&TurnUsage>,
    ) -> bool {
        let want = winc_agent::canonical_backend_id(backend);
        let Some((tab_key, slot)) = self.agent.parallel_sessions.iter_mut().find(|(_, s)| {
            winc_agent::canonical_backend_id(&s.backend) == want
                && s.pending_prompts.contains(&prompt_id)
        }) else {
            return false;
        };
        let model_label = slot.turn_done_model_label();
        slot.pending_prompts.retain(|id| *id != prompt_id);
        slot.busy = !slot.pending_prompts.is_empty();
        if let Some(u) = usage {
            slot.last_turn_usage = Some(u.clone());
        }
        // 仍有并发插话待完成时保持当前回合未闭合，等全部请求结束后再收尾折叠
        if slot.busy {
            slot.last_activity = Instant::now();
            return true;
        }
        slot.transcript.clear_compaction_preview();
        slot.async_turn_last_event = None;
        slot.async_turn_saw_usage = false;
        slot.transcript
            .finish_prompt_turn(prompt_id, &model_label, stop_reason, usage);
        slot.background.on_prompt_finished(stop_reason);
        slot.context_requests = slot.context_requests.saturating_add(1);
        let cur_used = slot.transcript.context_used;
        let cur_window = slot.transcript.context_window;
        slot.transcript.record_context_usage(cur_used, cur_window);
        slot.last_activity = Instant::now();
        let display_id = slot
            .transcript
            .session_id
            .clone()
            .unwrap_or_else(|| tab_key.clone());
        let badge = winc_agent::backend_display_badge(&want);
        if !slot.busy {
            slot.turn_started_at = None;
            self.agent.push_toast(
                format!("[{badge}] 后台会话 #{} 已完成本轮", short_id(&display_id)),
                false,
            );
            self.sync_agent_workspace_changes();
        }
        true
    }

    /// 当前台标签处于空闲且已就绪时，自动出队发送下一条排队提示词。
    pub(in crate::app::agent) fn drain_queued_agent_prompts_if_idle(&mut self) {
        if self.agent.busy
            || self.agent.async_turn_last_event.is_some()
            || self.agent.connecting
            || self.agent.transcript.session_id.is_none()
        {
            return;
        }
        if let Some(next) = self.agent.prompt_queue.pop_front() {
            if !next.pushed_to_transcript {
                self.agent
                    .transcript
                    .push_user(next.display_text.clone(), next.image_chips.clone());
            }
            self.dispatch_agent_prompt_with_chips(
                next.text,
                next.display_text,
                next.images,
                next.image_chips,
            );
        }
    }
}
