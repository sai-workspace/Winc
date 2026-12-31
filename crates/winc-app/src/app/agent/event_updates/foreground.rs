//! 【Winc Agent】【前台增量更新】将前台标签的 `SessionUpdate` 写入对话流、计划与改动文件状态。

use winc_agent::acp::SessionUpdate;
use winc_agent::todo::{extract_plan_items_from_tool, is_todo_tool};

use super::super::App;
use super::super::async_turn::is_terminal_tool_status;

use super::append_user_chunk;
use super::compaction;

impl App {
    /// 将单条流式 `SessionUpdate` 写入当前前台标签的对话流、计划与改动文件状态。
    ///
    /// 参数:
    /// - `update`: ACP 会话增量更新载荷
    pub(in crate::app::agent) fn handle_foreground_agent_update(&mut self, update: SessionUpdate) {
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
                if self
                    .agent
                    .transcript
                    .append_tool_output_delta(&call_id, &chunk)
                {
                    self.mark_foreground_async_turn_activity();
                }
            }
            SessionUpdate::ToolCallPreparing { call_id, name } => {
                self.agent
                    .transcript
                    .mark_tool_call_preparing(&call_id, &name);
                self.mark_foreground_async_turn_activity();
            }
            SessionUpdate::ToolCallArgumentDelta { call_id, chunk } => {
                self.agent
                    .transcript
                    .append_tool_argument_delta(&call_id, &chunk);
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
                    super::super::execution_mode::sync_current(&opts, &mut self.agent.current_mode);
                    self.agent.config_options = opts;
                    // 若模型配置浮层正处于打开状态，实时刷新列表中的当前模型与上下文容量标注
                    let backend_id = self.active_agent_backend_id();
                    let builtin = backend_id == "builtin";
                    let backend_prefs = self.agent.model_picker_prefs.backend_prefs(&backend_id);
                    if let Some(super::super::AgentModal::ModelPicker(pk)) = &mut self.agent.modal
                        && let Some(model_opt) = self
                            .agent
                            .config_options
                            .iter()
                            .find(|c| c.id == "model" || c.category == "model")
                    {
                        pk.refresh_models(
                            super::super::model_search::model_entries(model_opt, builtin),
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
                    self.agent.transcript.record_context_usage(used, window);
                }
            }
            SessionUpdate::GoalUpdated(goal) => {
                self.agent.goal_observed = std::time::Instant::now();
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
