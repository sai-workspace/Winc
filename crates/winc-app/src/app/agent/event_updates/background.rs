//! 【Winc Agent】【后台增量更新】按 `(backend, session_id)` 定向写入后台驻留标签的增量状态。

use std::time::Instant;

use winc_agent::acp::SessionUpdate;
use winc_agent::todo::{extract_plan_items_from_tool, is_todo_tool};

use super::super::App;
use super::super::async_turn::is_terminal_tool_status;

use super::append_user_chunk;
use super::compaction;

impl App {
    /// 按 `(backend, session_id)` 将后台标签的 `SessionUpdate` 定向写入对应槽位。
    ///
    /// 参数:
    /// - `backend`: 事件来源后端规范标识
    /// - `session_id`: 目标会话 ID
    /// - `update`: ACP 增量更新载荷
    pub(in crate::app::agent) fn route_background_agent_update(
        &mut self,
        backend: &str,
        session_id: &str,
        update: SessionUpdate,
    ) {
        let Some(slot_key) = self.find_parked_tab_key_by_session(backend, session_id) else {
            return;
        };
        let Some(slot) = self.agent.parallel_sessions.get_mut(&slot_key) else {
            return;
        };
        if !matches!(update, SessionUpdate::InputPrediction { .. }) {
            slot.last_activity = Instant::now();
        }
        match update {
            SessionUpdate::InputPrediction { prompt_id, text } => {
                if !slot.busy
                    && !slot.connecting
                    && slot.async_turn_last_event.is_none()
                    && slot.active_bot.is_none()
                    && slot.prompt_queue.is_empty()
                {
                    slot.transcript.receive_prediction(prompt_id, text);
                }
            }
            SessionUpdate::UserMessageChunk {
                text,
                images,
                sent_at_ms,
            } => {
                append_user_chunk(&mut slot.transcript, &text, images, sent_at_ms);
            }
            SessionUpdate::AgentThoughtChunk(text) => {
                if !slot.connecting && !text.is_empty() {
                    Self::mark_slot_async_turn_activity(slot);
                }
                if !slot.connecting && slot.transcript.turn_started.is_none() {
                    slot.transcript.begin_turn();
                }
                slot.transcript.append_thought(&text);
            }
            SessionUpdate::AgentMessageChunk(text) => {
                if !slot.connecting {
                    if !text.is_empty() {
                        Self::mark_slot_async_turn_activity(slot);
                    }
                    if slot.transcript.turn_started.is_none() {
                        slot.transcript.begin_turn();
                    }
                    slot.background.on_agent_message_chunk(&text);
                }
                slot.transcript.append_assistant(&text);
            }
            SessionUpdate::ToolCall {
                call_id,
                name,
                title,
                kind,
                status,
                raw_input,
                output,
                diffs,
                images,
            } => {
                if is_todo_tool(&name) {
                    slot.todo_call_ids.insert(call_id);
                    if let Some(items) = extract_plan_items_from_tool(&name, raw_input.as_ref()) {
                        if !items.is_empty() {
                            Self::mark_slot_async_turn_activity(slot);
                        }
                        slot.transcript.update_plan(items);
                    }
                    return;
                }
                if !is_terminal_tool_status(&status) {
                    Self::mark_slot_async_turn_activity(slot);
                }
                for d in &diffs {
                    if let Some(prev) = slot.changed_files.iter_mut().find(|x| x.path == d.path) {
                        prev.new_text = d.new_text.clone();
                    } else {
                        slot.changed_files.push(d.clone());
                    }
                }
                let id = slot.transcript.upsert_tool(
                    call_id.clone(),
                    Some(name.clone()),
                    Some(title.clone()),
                    Some(kind.clone()),
                    Some(status.clone()),
                    raw_input.clone(),
                    output,
                    diffs,
                );
                slot.transcript.attach_tool_images(id, images);
                if let Some(snap) = slot.transcript.tool_snapshot(&call_id) {
                    slot.subagents.update(snap);
                }
                if !slot.connecting {
                    let _ = slot.background.on_tool_event(
                        &call_id,
                        id,
                        Some(&name),
                        Some(&title),
                        Some(&kind),
                        Some(&status),
                        raw_input.as_ref(),
                    );
                }
            }
            SessionUpdate::ToolCallUpdate {
                call_id,
                name,
                title,
                kind,
                status,
                raw_input,
                output,
                diffs,
                images,
            } => {
                if name.as_deref().is_some_and(is_todo_tool)
                    || slot.todo_call_ids.contains(&call_id)
                {
                    let tname = name.as_deref().unwrap_or("update_steps");
                    if let Some(items) = extract_plan_items_from_tool(tname, raw_input.as_ref()) {
                        if !items.is_empty() {
                            Self::mark_slot_async_turn_activity(slot);
                        }
                        slot.transcript.update_plan(items);
                    }
                    return;
                }
                let is_terminal = status.as_deref().is_some_and(is_terminal_tool_status);
                if !is_terminal {
                    Self::mark_slot_async_turn_activity(slot);
                } else {
                    if slot
                        .elicitation
                        .as_ref()
                        .is_some_and(|el| el.req.elicitation_id == call_id)
                    {
                        slot.elicitation = None;
                    }
                    Self::refresh_slot_async_turn_after_tool(slot);
                }
                for d in &diffs {
                    if let Some(prev) = slot.changed_files.iter_mut().find(|x| x.path == d.path) {
                        prev.new_text = d.new_text.clone();
                    } else {
                        slot.changed_files.push(d.clone());
                    }
                }
                let id = slot.transcript.upsert_tool(
                    call_id.clone(),
                    name.clone(),
                    title.clone(),
                    kind.clone(),
                    status.clone(),
                    raw_input.clone(),
                    output,
                    diffs,
                );
                slot.transcript.attach_tool_images(id, images);
                if let Some(snap) = slot.transcript.tool_snapshot(&call_id) {
                    slot.subagents.update(snap);
                }
                if !slot.connecting {
                    let _ = slot.background.on_tool_event(
                        &call_id,
                        id,
                        name.as_deref(),
                        title.as_deref(),
                        kind.as_deref(),
                        status.as_deref(),
                        raw_input.as_ref(),
                    );
                }
            }
            SessionUpdate::ToolCallOutputDelta { call_id, chunk } => {
                if slot.transcript.append_tool_output_delta(&call_id, &chunk) {
                    Self::mark_slot_async_turn_activity(slot);
                }
            }
            SessionUpdate::ToolCallPreparing { call_id, name } => {
                slot.transcript.mark_tool_call_preparing(&call_id, &name);
                Self::mark_slot_async_turn_activity(slot);
            }
            SessionUpdate::ToolCallArgumentDelta { call_id, chunk } => {
                slot.transcript.append_tool_argument_delta(&call_id, &chunk);
                Self::mark_slot_async_turn_activity(slot);
            }
            SessionUpdate::Plan(items) => {
                if !items.is_empty() {
                    Self::mark_slot_async_turn_activity(slot);
                }
                slot.transcript.update_plan(items);
            }
            SessionUpdate::SessionTitle(title) => {
                if !title.trim().is_empty() {
                    slot.transcript.title = Some(title);
                }
            }
            SessionUpdate::Usage { used, size } => {
                slot.transcript.context_used = used;
                if size > 0 {
                    slot.transcript.context_window = size;
                }
                Self::note_slot_async_turn_usage(slot);
                if used > 0 {
                    slot.context_requests = slot.context_requests.saturating_add(1);
                    let window = if size > 0 {
                        size
                    } else {
                        slot.transcript.context_window
                    };
                    slot.transcript.record_context_usage(used, window);
                }
            }
            SessionUpdate::GoalUpdated(g) => {
                slot.goal_observed = Instant::now();
                slot.current_goal = g;
            }
            SessionUpdate::RequestUsage(usage) => slot.transcript.apply_request_usage(&usage),
            SessionUpdate::ContextCompacted => slot.transcript.push_context_compaction(),
            SessionUpdate::CompactionReport(report) => {
                compaction::append(&mut slot.transcript, report);
            }
            SessionUpdate::CompactionProgress { id, progress } => {
                if !slot.connecting && slot.transcript.session_id.as_deref() == Some(session_id) {
                    slot.transcript.apply_compaction_progress(id, progress);
                }
            }
            SessionUpdate::TurnMetrics(metrics) => slot.transcript.apply_turn_metrics(metrics),
            SessionUpdate::GoalTurnStarted {
                round,
                objective,
                tokens_used,
                token_budget,
                time_used_seconds,
            } => {
                if !slot.connecting && !slot.busy && slot.async_turn_last_event.take().is_some() {
                    slot.async_turn_saw_usage = false;
                    let label = slot.turn_done_model_label();
                    slot.transcript.finish_turn(&label, "end_turn", None);
                    slot.background.on_prompt_finished("end_turn");
                    slot.turn_started_at = None;
                }
                slot.transcript.push_goal_turn(
                    round,
                    objective,
                    tokens_used,
                    token_budget,
                    time_used_seconds,
                );
                if !slot.connecting {
                    Self::mark_slot_async_turn_activity(slot);
                }
            }
            SessionUpdate::ConfigOptions(opts) if !opts.is_empty() => {
                super::super::execution_mode::sync_current(&opts, &mut slot.current_mode);
                slot.config_options = opts;
            }
            SessionUpdate::CurrentMode(m) => slot.current_mode = m,
            SessionUpdate::AvailableCommands(cmds) => slot.available_commands = cmds,
            SessionUpdate::ConfigOptions(_) => {}
        }
    }
}
