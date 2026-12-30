//! 【Winc Agent】【前后台流式更新与回合收尾路由】承载 `SessionUpdate` 在前台标签与后台多内核槽位中的
//! 状态落盘、回合结束底栏模型落款，以及偏好设置自动应用。

use std::time::Instant;

use winc_agent::acp::{AcpCommand, SessionUpdate, TurnUsage};
use winc_agent::todo::{extract_plan_items_from_tool, is_todo_tool};
use winc_agent::transcript::short_id;

use super::App;
use super::async_turn::is_terminal_tool_status;
use super::ide_bridge::strip_active_editor_tag;

mod compaction;

/// 【Winc Agent】【消息回放】按原时间 `sent_at_ms` 将 `text` 与 `images` 合并至 `transcript`，隐藏自动附加的文件位置，无返回值。
fn append_user_chunk(
    transcript: &mut winc_agent::Transcript,
    text: &str,
    images: Vec<winc_agent::acp::ToolImage>,
    sent_at_ms: Option<i64>,
) {
    // 1. 【Winc Agent】【消息回放】先合并分段，兼容标记与正文分开发送
    transcript.append_user_chunk_at(text, images, sent_at_ms);
    // 2. 【Winc Agent】【消息回放】复制、编辑与复用消息均读取同一份展示文本
    if let Some(entry) = transcript.entries.last_mut()
        && let Some(body) = strip_active_editor_tag(&entry.text)
    {
        entry.text.drain(..entry.text.len() - body.len());
    }
}

impl App {
    /// 将单条流式 `SessionUpdate` 写入当前前台标签的对话流、计划与改动文件状态。
    ///
    /// 参数:
    /// - `update`: ACP 会话增量更新载荷
    pub(super) fn handle_foreground_agent_update(&mut self, update: SessionUpdate) {
        match update {
            SessionUpdate::InputPrediction { prompt_id, text } => {
                self.receive_agent_prediction(prompt_id, text);
            }
            SessionUpdate::UserMessageChunk {
                text,
                images,
                sent_at_ms,
            } => {
                append_user_chunk(&mut self.agent.transcript, &text, images, sent_at_ms);
            }
            SessionUpdate::AgentThoughtChunk(text) => {
                if !self.agent.connecting && !text.is_empty() {
                    self.mark_foreground_async_turn_activity();
                }
                if !self.agent.connecting && self.agent.transcript.turn_started.is_none() {
                    self.agent.transcript.begin_turn();
                }
                self.agent.transcript.append_thought(&text);
            }
            SessionUpdate::AgentMessageChunk(text) => {
                if !self.agent.connecting {
                    if !text.is_empty() {
                        self.mark_foreground_async_turn_activity();
                    }
                    if self.agent.transcript.turn_started.is_none() {
                        self.agent.transcript.begin_turn();
                    }
                    self.agent.background.on_agent_message_chunk(&text);
                }
                self.agent.transcript.append_assistant(&text);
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
                    if !call_id.is_empty() {
                        self.agent.todo_call_ids.insert(call_id);
                    }
                    if let Some(items) = extract_plan_items_from_tool(&name, raw_input.as_ref()) {
                        if !items.is_empty() {
                            self.mark_foreground_async_turn_activity();
                        }
                        self.agent.transcript.update_plan(items);
                    }
                    return;
                }
                if !is_terminal_tool_status(&status) {
                    self.mark_foreground_async_turn_activity();
                }
                self.agent.record_tool_diffs(&diffs);
                let has_diffs = !diffs.is_empty();
                let entry_id = self.agent.transcript.upsert_tool(
                    call_id.clone(),
                    Some(name.clone()),
                    Some(title.clone()),
                    Some(kind.clone()),
                    Some(status.clone()),
                    raw_input.clone(),
                    output,
                    diffs,
                );
                self.agent.transcript.attach_tool_images(entry_id, images);
                if let Some(snap) = self.agent.transcript.tool_snapshot(&call_id) {
                    self.agent.subagents.update(snap);
                }
                if !self.agent.connecting {
                    let _ = self.agent.background.on_tool_event(
                        &call_id,
                        entry_id,
                        Some(&name),
                        Some(&title),
                        Some(&kind),
                        Some(&status),
                        raw_input.as_ref(),
                    );
                }
                if has_diffs {
                    self.sync_agent_workspace_changes();
                    self.agent.turn_touched_workspace = false;
                } else if tool_may_mutate_workspace(&kind, &name) {
                    self.agent.turn_touched_workspace = true;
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
                let matched_todo = name.as_deref().is_some_and(is_todo_tool)
                    || (!call_id.is_empty() && self.agent.todo_call_ids.contains(&call_id));
                if matched_todo {
                    let tool_name = name.as_deref().unwrap_or("update_steps");
                    if let Some(items) = extract_plan_items_from_tool(tool_name, raw_input.as_ref())
                    {
                        if !items.is_empty() {
                            self.mark_foreground_async_turn_activity();
                        }
                        self.agent.transcript.update_plan(items);
                    }
                    return;
                }
                let is_terminal = status.as_deref().is_some_and(is_terminal_tool_status);
                if !is_terminal {
                    self.mark_foreground_async_turn_activity();
                } else {
                    self.clear_agent_elicitation_if_matches(Some(&call_id));
                    self.refresh_foreground_async_turn_after_tool();
                }
                self.agent.record_tool_diffs(&diffs);
                let has_diffs = !diffs.is_empty();
                let entry_id = self.agent.transcript.upsert_tool(
                    call_id.clone(),
                    name.clone(),
                    title.clone(),
                    kind.clone(),
                    status.clone(),
                    raw_input.clone(),
                    output,
                    diffs,
                );
                self.agent.transcript.attach_tool_images(entry_id, images);
                if let Some(snap) = self.agent.transcript.tool_snapshot(&call_id) {
                    self.agent.subagents.update(snap);
                }
                if !self.agent.connecting {
                    let _ = self.agent.background.on_tool_event(
                        &call_id,
                        entry_id,
                        name.as_deref(),
                        title.as_deref(),
                        kind.as_deref(),
                        status.as_deref(),
                        raw_input.as_ref(),
                    );
                }
                if has_diffs {
                    self.sync_agent_workspace_changes();
                    self.agent.turn_touched_workspace = false;
                } else if tool_may_mutate_workspace(
                    kind.as_deref().unwrap_or(""),
                    name.as_deref().unwrap_or(""),
                ) {
                    self.agent.turn_touched_workspace = true;
                }
            }
            SessionUpdate::ToolCallOutputDelta { call_id, chunk } => {
                if self.agent.transcript.append_tool_output_delta(&call_id, &chunk) {
                    self.mark_foreground_async_turn_activity();
                }
            }
            SessionUpdate::ToolCallPreparing { call_id, name } => {
                self.agent.transcript.mark_tool_call_preparing(&call_id, &name);
                self.mark_foreground_async_turn_activity();
            }
            SessionUpdate::ToolCallArgumentDelta { call_id, chunk } => {
                self.agent.transcript.append_tool_argument_delta(&call_id, &chunk);
                self.mark_foreground_async_turn_activity();
            }
            SessionUpdate::Plan(items) => {
                if !items.is_empty() {
                    self.mark_foreground_async_turn_activity();
                }
                self.agent.transcript.update_plan(items);
            }
            SessionUpdate::AvailableCommands(cmds) => {
                self.agent.available_commands = cmds;
            }
            SessionUpdate::ConfigOptions(opts) => {
                if !opts.is_empty() {
                    super::execution_mode::sync_current(&opts, &mut self.agent.current_mode);
                    self.agent.config_options = opts;
                    // 若模型配置浮层正处于打开状态，实时刷新列表中的当前模型与上下文容量标注
                    let backend_id = self.active_agent_backend_id();
                    let builtin = backend_id == "builtin";
                    let backend_prefs = self.agent.model_picker_prefs.backend_prefs(&backend_id);
                    if let Some(super::AgentModal::ModelPicker(pk)) = &mut self.agent.modal
                        && let Some(model_opt) = self
                            .agent
                            .config_options
                            .iter()
                            .find(|c| c.id == "model" || c.category == "model")
                    {
                        pk.refresh_models(
                            super::model_search::model_entries(model_opt, builtin),
                            &backend_prefs,
                        );
                    }
                }
            }
            SessionUpdate::CurrentMode(mode) => {
                self.agent.current_mode = mode;
            }
            SessionUpdate::SessionTitle(title) => {
                if !title.trim().is_empty() {
                    self.agent.transcript.title = Some(title);
                }
            }
            SessionUpdate::Usage { used, size } => {
                self.agent.transcript.context_used = used;
                if size > 0 {
                    self.agent.transcript.context_window = size;
                }
                self.note_foreground_async_turn_usage();
                if used > 0 {
                    self.agent.context_requests = self.agent.context_requests.saturating_add(1);
                    let window = if size > 0 {
                        size
                    } else {
                        self.agent.transcript.context_window
                    };
                    self.agent
                        .transcript
                        .record_context_usage(used, window);
                }
            }
            SessionUpdate::GoalUpdated(goal) => {
                self.agent.current_goal = goal;
            }
            SessionUpdate::RequestUsage(usage) => {
                self.agent.transcript.apply_request_usage(&usage);
            }
            SessionUpdate::ContextCompacted => self.agent.transcript.push_context_compaction(),
            SessionUpdate::CompactionReport(report) => {
                compaction::append(&mut self.agent.transcript, report);
            }
            SessionUpdate::CompactionProgress { id, progress } => {
                if !self.agent.connecting && self.agent.transcript.session_id.is_some() {
                    self.agent
                        .transcript
                        .apply_compaction_progress(id, progress);
                }
            }
            SessionUpdate::TurnMetrics(metrics) => {
                self.agent.transcript.apply_turn_metrics(metrics);
            }
            SessionUpdate::GoalTurnStarted {
                round,
                objective,
                tokens_used,
                token_budget,
                time_used_seconds,
            } => {
                // 1. 若上一轮异步续跑尚未到达静默结算窗口，立即收尾上一轮再写入新一轮起点标记
                if !self.agent.connecting
                    && !self.agent.busy
                    && self.agent.async_turn_last_event.is_some()
                {
                    self.finish_foreground_async_turn();
                }
                self.agent.transcript.push_goal_turn(
                    round,
                    objective,
                    tokens_used,
                    token_budget,
                    time_used_seconds,
                );
                // 2. 即刻激活新一轮异步计时与活动指示，在首字返回前即可明确感知新轮次启动
                if !self.agent.connecting {
                    self.mark_foreground_async_turn_activity();
                }
            }
        }
    }

    /// 按 `(backend, session_id)` 将后台标签的 `SessionUpdate` 定向写入对应槽位。
    ///
    /// 参数:
    /// - `backend`: 事件来源后端规范标识
    /// - `session_id`: 目标会话 ID
    /// - `update`: ACP 增量更新载荷
    pub(super) fn route_background_agent_update(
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
            SessionUpdate::GoalUpdated(g) => slot.current_goal = g,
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
                if !slot.connecting
                    && !slot.busy
                    && slot.async_turn_last_event.take().is_some()
                {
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
                super::execution_mode::sync_current(&opts, &mut slot.current_mode);
                slot.config_options = opts;
            }
            SessionUpdate::CurrentMode(m) => slot.current_mode = m,
            SessionUpdate::AvailableCommands(cmds) => slot.available_commands = cmds,
            SessionUpdate::ConfigOptions(_) => {}
        }
    }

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
    pub(super) fn route_background_prompt_finished(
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

    /// 为当前前台标签自动套用用户偏好的思考深度。
    pub(super) fn apply_agent_preferred_settings(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        let backend = self.active_agent_backend_id();
        if let Some(level) = self.agent.preferred_thought_level.clone()
            && let Some(opt) = self
                .agent
                .config_options
                .iter()
                .find(|c| c.id == "thought_level" || c.category == "thought_level")
        {
            let cur_key = format!("{backend}:{sid}:{}", self.current_agent_model_label());
            if self.agent.last_auto_applied_thought.as_deref() != Some(cur_key.as_str()) {
                self.agent.last_auto_applied_thought = Some(cur_key);
                if opt.current_value != level
                    && opt.options.iter().any(|o| o.value == level)
                    && let Some(host) = &self.agent.host
                {
                    let _ = host.send_to(
                        &backend,
                        AcpCommand::SetConfigOption {
                            session_id: sid.clone(),
                            config_id: opt.id.clone(),
                            value: level,
                        },
                    );
                }
            }
        }
    }

    /// 当前台标签处于空闲且已就绪时，自动出队发送下一条排队提示词。
    pub(super) fn drain_queued_agent_prompts_if_idle(&mut self) {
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

/// 判断工具类型或名称是否可能改动磁盘文件（用于区分只读回合与写盘回合，避免只读回合误清全量排版缓存）。
fn tool_may_mutate_workspace(kind: &str, name: &str) -> bool {
    let k = kind.trim();
    if k.eq_ignore_ascii_case("execute")
        || k.eq_ignore_ascii_case("edit")
        || k.eq_ignore_ascii_case("write")
        || k.eq_ignore_ascii_case("delete")
        || k.eq_ignore_ascii_case("move")
        || k.eq_ignore_ascii_case("code_mode")
    {
        return true;
    }
    let n = name.trim();
    n.eq_ignore_ascii_case("bash")
        || n.eq_ignore_ascii_case("shell")
        || n.eq_ignore_ascii_case("run_command")
        || n.eq_ignore_ascii_case("exec_command")
        || n.eq_ignore_ascii_case("edit_file")
        || n.eq_ignore_ascii_case("write_file")
        || n.eq_ignore_ascii_case("apply_patch")
        || n.eq_ignore_ascii_case("delete_file")
        || n.eq_ignore_ascii_case("move_file")
        || n.eq_ignore_ascii_case("execute_code")
}
