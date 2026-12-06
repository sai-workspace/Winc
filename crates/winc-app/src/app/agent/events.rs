//! Agent 异步事件轮询泵（由 `UserEvent::Agent` 驱动，零轮询损耗）。

use std::time::Instant;

use winc_agent::AgentHostEvent;
use winc_agent::acp::{AcpCommand, AcpEvent, SessionUpdate};
use winc_agent::todo::{extract_plan_items_from_tool, is_todo_tool};
use winc_agent::transcript::{QuestionRecord, short_id};

use super::modals::{ElicitationModalState, PermissionModalState};
use super::App;

impl App {
    /// 非阻塞排空来自 `AgentHost` 的异步事件并更新 UI 状态。
    pub(in crate::app) fn poll_agent(&mut self) {
        let Some(host) = &self.agent.host else {
            return;
        };
        let events = host.drain();
        if events.is_empty() {
            return;
        }
        let mut any_changed = false;
        for ev in events {
            any_changed = true;
            match ev {
                AgentHostEvent::Acp { event, .. } => self.handle_agent_acp_event(event),
                AgentHostEvent::Connect(cev) => self.handle_agent_connect_event(cev),
            }
        }
        if any_changed {
            self.request_redraw();
        }
    }

    pub(in crate::app) fn handle_agent_acp_event(&mut self, ev: AcpEvent) {
        match ev {
            AcpEvent::Initialized {
                agent_name,
                agent_version,
            } => {
                self.agent.agent_banner = if agent_version.is_empty() {
                    agent_name
                } else {
                    format!("{agent_name} v{agent_version}")
                };
                let cwd = self.agent_cwd();
                let pending = self.agent.pending_resume.clone();
                let load_cwd = self
                    .agent
                    .pending_resume_cwd
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| cwd.clone());
                if let Some(host) = &self.agent.host {
                    host.send(AcpCommand::ListSessions { cwd: None });
                    if let Some(sid) = pending {
                        host.send(AcpCommand::LoadSession {
                            session_id: sid,
                            cwd: load_cwd,
                        });
                    } else {
                        host.send(AcpCommand::NewSession { cwd });
                    }
                }
            }
            AcpEvent::SessionReady {
                session_id,
                config_options,
                modes,
                current_mode,
                current_model_name,
                tier,
                is_load,
            } => {
                self.agent.parallel_sessions.remove(&session_id);
                self.agent.connecting = false;
                self.agent.pending_resume = None;
                self.agent.pending_resume_cwd = None;
                if !self.agent.busy {
                    self.agent.turn_started_at = None;
                }
                self.agent.background.clear();
                self.agent.todo_call_ids.clear();
                self.agent.async_turn_last_event = None;
                self.agent.async_turn_saw_usage = false;
                self.agent.transcript.session_id = Some(session_id.clone());
                if !config_options.is_empty() {
                    self.agent.config_options = config_options;
                }
                if !modes.is_empty() {
                    self.agent.modes = modes;
                }
                if let Some(m) = current_mode {
                    self.agent.current_mode = m;
                }
                if let Some(name) = current_model_name {
                    self.agent.fallback_model_name = name;
                }
                if tier.is_some() {
                    self.agent.tier = tier;
                }
                if is_load {
                    self.agent.subagents.on_session_loaded(Some(&session_id));
                    self.agent
                        .push_toast(format!("已恢复会话 #{}", short_id(&session_id)), false);
                    self.agent.auto_follow = true;
                } else {
                    self.agent.current_goal = None;
                }
                self.apply_agent_preferred_settings();
                self.refresh_agent_sessions();
                self.drain_queued_agent_prompts_if_idle();
            }
            AcpEvent::SessionsListed(list) => {
                self.agent.host_recent_sessions = list;
                self.sync_multi_backend_sessions();
            }
            AcpEvent::Update { session_id, update } => {
                if !session_id.is_empty()
                    && self.agent.transcript.session_id.as_deref() != Some(session_id.as_str())
                    && self.agent.pending_resume.as_deref() != Some(session_id.as_str())
                {
                    self.route_background_agent_update(&session_id, update);
                    return;
                }
                self.handle_foreground_agent_update(update);
            }
            AcpEvent::PermissionRequested(req) => {
                let is_fg = req.session_id.is_empty()
                    || self.agent.transcript.session_id.as_deref()
                        == Some(req.session_id.as_str());
                if is_fg {
                    self.agent.permission = Some(PermissionModalState::new(req));
                } else if let Some(slot) = self.agent.parallel_sessions.get_mut(&req.session_id) {
                    slot.permission = Some(PermissionModalState::new(req));
                    slot.last_activity = Instant::now();
                }
            }
            AcpEvent::ElicitationRequested(req) => {
                let is_fg = req.session_id.is_empty()
                    || self.agent.transcript.session_id.as_deref()
                        == Some(req.session_id.as_str());
                if is_fg {
                    let record = QuestionRecord::pending_from_request(&req);
                    self.agent.transcript.attach_pending_question(record);
                    self.agent.elicitation = Some(ElicitationModalState::new(req));
                } else if let Some(slot) = self.agent.parallel_sessions.get_mut(&req.session_id) {
                    let record = QuestionRecord::pending_from_request(&req);
                    slot.transcript.attach_pending_question(record);
                    slot.elicitation = Some(ElicitationModalState::new(req));
                    slot.last_activity = Instant::now();
                }
            }
            AcpEvent::PromptFinished {
                prompt_id,
                stop_reason,
                usage,
            } => {
                if self.route_background_prompt_finished(prompt_id, &stop_reason, usage.as_ref()) {
                    return;
                }
                if let Some(pos) = self
                    .agent
                    .in_flight_prompts
                    .iter()
                    .position(|id| *id == prompt_id)
                {
                    self.agent.in_flight_prompts.remove(pos);
                }
                self.agent.busy = !self.agent.in_flight_prompts.is_empty();
                self.agent.async_turn_last_event = None;
                self.agent.async_turn_saw_usage = false;
                let model_label = self.current_agent_model_label();
                let reason_text = if stop_reason == "cancelled" {
                    "cancelled"
                } else {
                    stop_reason.as_str()
                };
                self.agent
                    .transcript
                    .finish_turn(&model_label, reason_text, usage.as_ref());
                self.agent.background.on_prompt_finished(&stop_reason);
                if !self.agent.busy {
                    self.agent.turn_started_at = None;
                    self.sync_agent_workspace_changes();
                    self.refresh_agent_sessions();
                    self.drain_queued_agent_prompts_if_idle();
                }
            }
            AcpEvent::PromptRejected { prompt_id, message } => {
                if let Some(slot) = self
                    .agent
                    .parallel_sessions
                    .values_mut()
                    .find(|s| s.pending_prompts.contains(&prompt_id))
                {
                    slot.pending_prompts.retain(|id| *id != prompt_id);
                    slot.busy = !slot.pending_prompts.is_empty();
                    slot.transcript.push_notice(message, true);
                    slot.last_activity = Instant::now();
                    return;
                }
                self.agent.in_flight_prompts.retain(|id| *id != prompt_id);
                self.agent.busy = !self.agent.in_flight_prompts.is_empty();
                if !self.agent.busy {
                    self.agent.turn_started_at = None;
                }
                self.agent.transcript.push_notice(message, true);
            }
            AcpEvent::ConfigUpdated(opts) => {
                if !opts.is_empty() {
                    self.agent.config_options = opts;
                    if let Some(m) = self
                        .agent
                        .config_options
                        .iter()
                        .find(|c| c.id == "mode" || c.category == "mode")
                    {
                        self.agent.current_mode = m.current_value.clone();
                    }
                    self.apply_agent_preferred_settings();
                }
            }
            AcpEvent::HostConfigReloaded => {
                self.agent.prefs = winc_agent::AgentPrefs::load();
                self.agent.completion.invalidate();
                self.agent
                    .push_toast("已重载 Agent 配置（models / prefs）", false);
            }
            AcpEvent::SystemPromptSnapshot(snapshot) => {
                if self.agent.transcript.session_id.as_deref()
                    == Some(snapshot.session_id.as_str())
                {
                    self.open_agent_system_prompt_modal(snapshot);
                }
            }
            AcpEvent::SessionTreeSnapshot(snapshot) => {
                if self.agent.transcript.session_id.as_deref()
                    == Some(snapshot.session_id.as_str())
                {
                    self.open_agent_tree_modal(snapshot);
                }
            }
            AcpEvent::SessionTreeNavigated(nav) => {
                if self.agent.transcript.session_id.as_deref() == Some(nav.session_id.as_str()) {
                    self.agent.transcript.entries.clear();
                    self.agent.changed_files.clear();
                    self.agent.markdown_cache.clear();
                    self.agent.push_toast(
                        format!(
                            "已切换至分支节点 #{}",
                            short_id(nav.target_leaf_id.as_deref().unwrap_or("root"))
                        ),
                        false,
                    );
                }
            }
            AcpEvent::Error(msg) => {
                self.agent.connecting = false;
                self.agent.transcript.push_notice(msg.clone(), true);
                self.agent.push_toast(msg, true);
            }
            AcpEvent::Disconnected(reason) => {
                self.agent.connecting = false;
                self.agent.busy = false;
                self.agent.in_flight_prompts.clear();
                self.agent.permission = None;
                self.agent.elicitation = None;
                self.agent.transcript.push_notice(reason.clone(), true);
                self.agent.push_toast(reason, true);
            }
        }
    }

    fn handle_foreground_agent_update(&mut self, update: SessionUpdate) {
        match update {
            SessionUpdate::UserMessageChunk { text, images } => {
                self.agent.transcript.append_user_chunk(&text, images);
            }
            SessionUpdate::AgentThoughtChunk(text) => {
                self.agent.transcript.append_thought(&text);
            }
            SessionUpdate::AgentMessageChunk(text) => {
                if !self.agent.connecting {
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
                        self.agent.transcript.update_plan(items);
                    }
                    return;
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
                        self.agent.transcript.update_plan(items);
                    }
                    return;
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
                }
            }
            SessionUpdate::ToolCallOutputDelta { call_id, chunk } => {
                self.agent.transcript.append_tool_output_delta(&call_id, &chunk);
            }
            SessionUpdate::Plan(items) => {
                self.agent.transcript.update_plan(items);
            }
            SessionUpdate::AvailableCommands(cmds) => {
                self.agent.available_commands = cmds;
            }
            SessionUpdate::ConfigOptions(opts) => {
                if !opts.is_empty() {
                    self.agent.config_options = opts;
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
            }
            SessionUpdate::GoalUpdated(goal) => {
                self.agent.current_goal = goal;
            }
        }
    }

    fn route_background_agent_update(&mut self, session_id: &str, update: SessionUpdate) {
        let Some(slot) = self.agent.parallel_sessions.get_mut(session_id) else {
            return;
        };
        slot.last_activity = Instant::now();
        match update {
            SessionUpdate::UserMessageChunk { text, images } => {
                slot.transcript.append_user_chunk(&text, images);
            }
            SessionUpdate::AgentThoughtChunk(text) => slot.transcript.append_thought(&text),
            SessionUpdate::AgentMessageChunk(text) => slot.transcript.append_assistant(&text),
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
                        slot.transcript.update_plan(items);
                    }
                    return;
                }
                for d in &diffs {
                    if let Some(prev) = slot.changed_files.iter_mut().find(|x| x.path == d.path) {
                        prev.new_text = d.new_text.clone();
                    } else {
                        slot.changed_files.push(d.clone());
                    }
                }
                let id = slot.transcript.upsert_tool(
                    call_id,
                    Some(name),
                    Some(title),
                    Some(kind),
                    Some(status),
                    raw_input,
                    output,
                    diffs,
                );
                slot.transcript.attach_tool_images(id, images);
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
                        slot.transcript.update_plan(items);
                    }
                    return;
                }
                for d in &diffs {
                    if let Some(prev) = slot.changed_files.iter_mut().find(|x| x.path == d.path) {
                        prev.new_text = d.new_text.clone();
                    } else {
                        slot.changed_files.push(d.clone());
                    }
                }
                let id = slot.transcript.upsert_tool(
                    call_id, name, title, kind, status, raw_input, output, diffs,
                );
                slot.transcript.attach_tool_images(id, images);
            }
            SessionUpdate::ToolCallOutputDelta { call_id, chunk } => {
                slot.transcript.append_tool_output_delta(&call_id, &chunk);
            }
            SessionUpdate::Plan(items) => slot.transcript.update_plan(items),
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
            }
            SessionUpdate::GoalUpdated(g) => slot.current_goal = g,
            SessionUpdate::ConfigOptions(opts) if !opts.is_empty() => slot.config_options = opts,
            SessionUpdate::CurrentMode(m) => slot.current_mode = m,
            SessionUpdate::AvailableCommands(_) | SessionUpdate::ConfigOptions(_) => {}
        }
    }

    fn route_background_prompt_finished(
        &mut self,
        prompt_id: u64,
        stop_reason: &str,
        usage: Option<&winc_agent::acp::TurnUsage>,
    ) -> bool {
        let model_label = self.current_agent_model_label();
        let Some((sid, slot)) = self
            .agent
            .parallel_sessions
            .iter_mut()
            .find(|(_, s)| s.pending_prompts.contains(&prompt_id))
        else {
            return false;
        };
        slot.pending_prompts.retain(|id| *id != prompt_id);
        slot.busy = !slot.pending_prompts.is_empty();
        slot.transcript
            .finish_turn(&model_label, stop_reason, usage);
        slot.last_activity = Instant::now();
        let sid_clone = sid.clone();
        if !slot.busy {
            self.agent
                .push_toast(format!("后台会话 #{} 已完成本轮", short_id(&sid_clone)), false);
            self.sync_agent_workspace_changes();
        }
        true
    }

    fn apply_agent_preferred_settings(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        if let Some(level) = self.agent.preferred_thought_level.clone()
            && let Some(opt) = self
                .agent
                .config_options
                .iter()
                .find(|c| c.id == "thought_level" || c.category == "thought_level")
        {
            let cur_key = format!(
                "{sid}:{}",
                self.current_agent_model_label()
            );
            if self.agent.last_auto_applied_thought.as_deref() != Some(cur_key.as_str()) {
                self.agent.last_auto_applied_thought = Some(cur_key);
                if opt.current_value != level
                    && opt.options.iter().any(|o| o.value == level)
                    && let Some(host) = &self.agent.host
                {
                    host.send(AcpCommand::SetConfigOption {
                        session_id: sid.clone(),
                        config_id: opt.id.clone(),
                        value: level,
                    });
                }
            }
        }
        if let Some(desired) = self.agent.preferred_execution_mode.clone()
            && let Some(compat) =
                super::commands::resolve_compatible_mode(&self.agent.modes, &desired)
            && self.agent.current_mode != compat
            && let Some(host) = &self.agent.host
        {
            host.send(AcpCommand::SetMode {
                session_id: sid,
                mode_id: compat,
            });
        }
    }

    fn drain_queued_agent_prompts_if_idle(&mut self) {
        if self.agent.busy || self.agent.connecting || self.agent.transcript.session_id.is_none() {
            return;
        }
        if let Some(next) = self.agent.prompt_queue.pop_front() {
            self.dispatch_agent_prompt(next.text, next.display_text, next.images);
        }
    }
}
