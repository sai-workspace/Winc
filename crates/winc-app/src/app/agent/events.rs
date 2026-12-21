//! 【Winc Agent】【多内核异步事件轮询泵】由 `UserEvent::Agent` 驱动，零轮询损耗；
//! 按 `(backend, session_id)` 隔离前台活跃标签与各后台驻留标签的协议事件，
//! 确保跨 ACP 内核并发运行时互不覆盖、断连仅影响对应后端标签。

use std::time::Instant;

use winc_agent::AgentHostEvent;
use winc_agent::acp::{AcpCommand, AcpEvent};
use winc_agent::transcript::{QuestionRecord, short_id};

use super::modals::{AgentModal, ElicitationModalState, PermissionModalState};
use super::App;
use crate::app::Focus;

impl App {
    /// 非阻塞排空来自 `AgentHost` 多后端池的异步事件并按所属后端分发更新 UI 状态。
    pub(in crate::app) fn poll_agent(&mut self) {
        self.receive_bot_overview();
        self.receive_hub_runtime();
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
                AgentHostEvent::Acp { backend, event, .. } => {
                    self.handle_agent_acp_event(&backend, event);
                }
                AgentHostEvent::Connect(cev) => self.handle_agent_connect_event(cev),
                // 【Winc Agent】【同步子会话】旧 Bot 的在途通知只能触发刷新，不能覆盖当前 Bot 的快照
                AgentHostEvent::Worker(winc_agent::WorkerRuntimeEvent::SnapshotsChanged(_)) => {
                    if let Some(host) = &self.agent.host {
                        let current = host.worker_snapshots();
                        self.handle_agent_worker_event(
                            winc_agent::WorkerRuntimeEvent::SnapshotsChanged(current),
                        );
                    }
                }
                AgentHostEvent::Worker(wev) => self.handle_agent_worker_event(wev),
                AgentHostEvent::WorkerActionResult {
                    send_id: Some(id),
                    ok,
                    message,
                    ..
                } => {
                    self.finish_child_send(id, ok, message);
                }
                AgentHostEvent::WorkerActionResult {
                    send_id: None,
                    worker_id,
                    ok,
                    message,
                } => self.handle_agent_worker_action_result(worker_id, ok, message),
                AgentHostEvent::ModelLogoFetched { query_key, result } => {
                    self.agent.model_logos.on_fetched(query_key, result);
                }
                AgentHostEvent::DiscoveredSessions(list) => {
                    self.handle_discovered_disk_sessions(list);
                }
                AgentHostEvent::CompletionFiles {
                    cwd,
                    generation,
                    files,
                    complete,
                } => {
                    self.handle_agent_completion_files(cwd, generation, files, complete);
                }
                AgentHostEvent::ExternalDirEntries(res) => {
                    self.handle_agent_external_dir_entries(res);
                }
                AgentHostEvent::DaemonHostCommand(cmd) => {
                    self.handle_daemon_host_command(cmd);
                }
            }
        }
        let sidebar_agent = self.panels.sidebar.visible
            && self.panels.sidebar.view == winc_layout::SidebarView::Agent;
        let visible = self.agent.open
            || sidebar_agent
            || self.agent.modal.is_some()
            || self.agent.inline_edit.is_some();
        if any_changed && visible {
            self.request_redraw();
        }
    }

    /// 按所属后端规范标识分发单条 ACP 协议事件至前台或后台对应标签槽位。
    ///
    /// 参数:
    /// - `backend`: 事件来源后端规范标识（`builtin` / `agy` / `codex` / `claude` 等）
    /// - `ev`: ACP 协议事件载荷
    pub(in crate::app) fn handle_agent_acp_event(&mut self, backend: &str, ev: AcpEvent) {
        let backend = winc_agent::canonical_backend_id(backend);
        self.mirror_agent_acp_event(&backend, &ev);
        let is_active_backend = self.active_agent_backend_id() == backend;

        match ev {
            AcpEvent::Initialized {
                agent_name,
                agent_version,
            } => {
                // 1. 记录该后端握手完成与名称横幅，不覆盖其他后端标签的横幅
                let banner = if agent_version.is_empty() {
                    agent_name
                } else {
                    format!("{agent_name} v{agent_version}")
                };
                self.agent
                    .backend_banners
                    .insert(backend.clone(), banner.clone());
                self.agent.initialized_backends.insert(backend.clone());
                if is_active_backend {
                    self.agent.agent_banner = banner;
                }

                // 2. 汇总该后端下全部等待建连的前台与后台标签并统一下发会话请求（各槽位独立解析工作区）
                let fg_cwd = self.agent_cwd();
                let fallback_cwd = self.default_agent_cwd();
                let mut requests: Vec<(Option<String>, String)> = Vec::new();
                if is_active_backend
                    && self.agent.connecting
                    && self.agent.transcript.session_id.is_none()
                {
                    let load_cwd = self
                        .agent
                        .pending_resume_cwd
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| fg_cwd.clone());
                    requests.push((self.agent.pending_resume.clone(), load_cwd));
                }
                for slot in self.agent.parallel_sessions.values() {
                    if winc_agent::canonical_backend_id(&slot.backend) == backend
                        && slot.connecting
                        && slot.transcript.session_id.is_none()
                    {
                        let slot_cwd = slot
                            .pending_resume_cwd
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(ToOwned::to_owned)
                            .unwrap_or_else(|| slot.effective_cwd(&fallback_cwd));
                        requests.push((slot.pending_resume.clone(), slot_cwd));
                    }
                }
                if requests.is_empty()
                    && is_active_backend
                    && self.agent.transcript.session_id.is_none()
                {
                    requests.push((self.agent.pending_resume.clone(), fg_cwd));
                }

                if let Some(host) = &self.agent.host {
                    // 优先派发 NewSession / LoadSession 尽快完成首会话就绪，避免排在 ListSessions 之后被慢盘拖累
                    for (pending_sid, cwd) in requests {
                        if let Some(sid) = pending_sid {
                            let _ = host.send_to(
                                &backend,
                                AcpCommand::LoadSession {
                                    session_id: sid,
                                    cwd,
                                },
                            );
                        } else {
                            let _ = host.send_to(&backend, AcpCommand::NewSession { cwd });
                        }
                    }
                    // 内置内核会话已由后台头尾截取扫描器异步发现，跳过重型 ListSessions 防止卡死内核命令循环
                    if backend != "builtin" {
                        let _ = host.send_to(&backend, AcpCommand::ListSessions { cwd: None });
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
                // 0. 空白标签在建连途中改切工作区时，先丢弃早先发出的旧工作区 NewSession 回包
                if !is_load
                    && let Some(count) = self.agent.superseded_fg_sessions.get_mut(&backend)
                    && *count > 0
                {
                    *count -= 1;
                    if *count == 0 {
                        self.agent.superseded_fg_sessions.remove(&backend);
                    }
                    return;
                }

                // 1. 判断是否由前台标签承接，否则定向写入该后端正在建连的后台驻留槽位
                let fg_claims = is_active_backend
                    && (self.agent.connecting
                        || self.agent.transcript.session_id.as_deref()
                            == Some(session_id.as_str())
                        || self.agent.pending_resume.as_deref() == Some(session_id.as_str()));

                if !fg_claims
                    && let Some(slot_key) =
                        self.find_parked_connecting_tab_key(&backend, &session_id)
                {
                    if let Some(slot) = self.agent.parallel_sessions.get_mut(&slot_key) {
                        slot.connecting = false;
                        slot.pending_resume = None;
                        slot.pending_resume_cwd = None;
                        if !slot.busy {
                            slot.turn_started_at = None;
                        }
                        slot.background.clear();
                        slot.todo_call_ids.clear();
                        slot.async_turn_last_event = None;
                        slot.async_turn_saw_usage = false;
                        slot.transcript.session_id = Some(session_id.clone());
                        slot.current_mode = current_mode.unwrap_or_default();
                        super::execution_mode::sync_current(&config_options, &mut slot.current_mode);
                        slot.config_options = config_options;
                        slot.modes = modes;
                        if let Some(name) = current_model_name {
                            slot.fallback_model_name = name;
                        }
                        if tier.is_some() {
                            slot.tier = tier;
                        }
                        if is_load {
                            slot.transcript.mark_loaded_turns_finished();
                            slot.subagents.on_session_loaded(Some(&session_id));
                        } else {
                            slot.current_goal = None;
                        }
                        slot.last_activity = Instant::now();
                    }
                    if backend == "builtin"
                        && let Some(pending_target) = self.agent.pending_builtin_model_reload.take()
                        && let Some(host) = &self.agent.host
                    {
                        let _ = host.send_to(
                            "builtin",
                            AcpCommand::SetConfigOption {
                                session_id: session_id.clone(),
                                config_id: "__reload_models__".into(),
                                value: pending_target.unwrap_or_default(),
                            },
                        );
                    }
                    self.request_async_session_discovery(false);
                    return;
                }

                // 2. 若本次事件对应已关闭建连中标签的迟到回包，直接消费丢弃避免复活幽灵标签
                if !fg_claims
                    && let Some(count) = self.agent.discarded_session_ready.get_mut(&backend)
                    && *count > 0
                {
                    *count -= 1;
                    if *count == 0 {
                        self.agent.discarded_session_ready.remove(&backend);
                    }
                    return;
                }

                // 3. 非当前激活后端且无待建连后台槽位时直接忽略，不劫持前台其他内核标签
                if !is_active_backend {
                    return;
                }

                // 4. 若当前活跃后端因分叉（/fork）推送了全新会话，先驻留原标签再承接新会话
                if !fg_claims && self.park_foreground_thread() {
                    self.agent.active_tab_key = self.alloc_agent_tab_key();
                    self.agent.transcript = winc_agent::Transcript::new();
                    self.agent.changed_files.clear();
                    self.agent.markdown_cache.clear();
                }

                // 4. 移除同后端同 session_id 的重复后台占位槽位并更新前台状态
                if let Some(dup_key) = self.find_parked_tab_key_by_session(&backend, &session_id) {
                    self.agent.parallel_sessions.remove(&dup_key);
                    self.agent.tab_order.retain(|k| k != &dup_key);
                }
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
                self.agent.current_mode = current_mode.unwrap_or_default();
                super::execution_mode::sync_current(&config_options, &mut self.agent.current_mode);
                self.agent.config_options = config_options;
                self.agent.modes = modes;
                if let Some(name) = current_model_name {
                    self.agent.fallback_model_name = name;
                }
                if tier.is_some() {
                    self.agent.tier = tier;
                }
                if is_load {
                    self.agent.transcript.mark_loaded_turns_finished();
                    self.agent.subagents.on_session_loaded(Some(&session_id));
                    self.agent
                        .push_toast(format!("已恢复会话 #{}", short_id(&session_id)), false);
                    self.agent.auto_follow = true;
                } else {
                    self.agent.current_goal = None;
                }
                self.sync_agent_worker_scope();
                if backend == "builtin"
                    && let Some(pending_target) = self.agent.pending_builtin_model_reload.take()
                    && let Some(host) = &self.agent.host
                {
                    let _ = host.send_to(
                        "builtin",
                        AcpCommand::SetConfigOption {
                            session_id: session_id.clone(),
                            config_id: "__reload_models__".into(),
                            value: pending_target.unwrap_or_default(),
                        },
                    );
                }
                self.restore_builtin_mode(&backend, &session_id);
                self.apply_agent_preferred_settings();
                if backend == "builtin"
                    && let Some(bot_id) = self.agent.pending_bot_bind.take()
                    && let Some(host) = &self.agent.host
                {
                    let _ = host.send_to(
                        "builtin",
                        AcpCommand::SetConfigOption {
                            session_id: session_id.clone(),
                            config_id: "__bind_bot__".into(),
                            value: bot_id,
                        },
                    );
                }
                self.request_async_session_discovery(false);
                if std::mem::take(&mut self.agent.pending_system_prompt_inspect) {
                    self.request_agent_system_prompt();
                }
                self.drain_queued_agent_prompts_if_idle();
            }
            AcpEvent::SessionsListed(list) => {
                self.agent.host_sessions_by_backend.insert(backend, list);
                self.rebuild_recent_sessions_from_cache();
            }
            AcpEvent::Update { session_id, update } => {
                let is_fg = is_active_backend
                    && (session_id.is_empty()
                        || self.agent.transcript.session_id.as_deref()
                            == Some(session_id.as_str())
                        || self.agent.pending_resume.as_deref() == Some(session_id.as_str()));
                if !is_fg {
                    self.route_background_agent_update(&backend, &session_id, update);
                    return;
                }
                self.handle_foreground_agent_update(update);
            }
            AcpEvent::PermissionResolved { session_id, rpc_id } => {
                // 【Winc Agent】【关闭审批】仅移除对应会话中已经由其他入口处理的卡片
                let matches = |card: &PermissionModalState| {
                    card.req.session_id == session_id && card.req.rpc_id == rpc_id
                };
                if is_active_backend && self.agent.permission.as_ref().is_some_and(matches) {
                    self.agent.permission = None;
                }
                if let Some(key) = self.find_parked_tab_key_by_session(&backend, &session_id)
                    && let Some(slot) = self.agent.parallel_sessions.get_mut(&key)
                    && slot.permission.as_ref().is_some_and(matches)
                {
                    slot.permission = None;
                }
                self.sync_worker_questions();
            }
            AcpEvent::PermissionRequested(req) => {
                let is_fg = is_active_backend
                    && (req.session_id.is_empty()
                        || self.agent.transcript.session_id.as_deref()
                            == Some(req.session_id.as_str()));
                if is_fg {
                    self.agent.permission = Some(PermissionModalState::new(req));
                } else if let Some(slot_key) =
                    self.find_parked_tab_key_by_session(&backend, &req.session_id)
                    && let Some(slot) = self.agent.parallel_sessions.get_mut(&slot_key)
                {
                    slot.permission = Some(PermissionModalState::new(req));
                    slot.last_activity = Instant::now();
                }
                self.sync_worker_questions();
            }
            AcpEvent::ElicitationRequested(req) => {
                let is_fg = is_active_backend
                    && (req.session_id.is_empty()
                        || self.agent.transcript.session_id.as_deref()
                            == Some(req.session_id.as_str()));
                if is_fg {
                    self.open_agent_elicitation(req);
                } else if let Some(slot_key) =
                    self.find_parked_tab_key_by_session(&backend, &req.session_id)
                    && let Some(slot) = self.agent.parallel_sessions.get_mut(&slot_key)
                {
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
                if self.route_background_prompt_finished(
                    &backend,
                    prompt_id,
                    &stop_reason,
                    usage.as_ref(),
                ) {
                    return;
                }
                if !is_active_backend {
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
                if let Some(ref u) = usage {
                    self.agent.last_turn_usage = Some(u.clone());
                }
                // 仍有并发插话在途时先不闭合回合，避免过早写入结束行或错误折叠中间过程
                if self.agent.busy {
                    return;
                }
                self.agent.async_turn_last_event = None;
                self.agent.async_turn_saw_usage = false;
                let model_label = self.turn_done_model_label();
                let reason_text = if stop_reason == "cancelled" {
                    "cancelled"
                } else {
                    stop_reason.as_str()
                };
                self.agent
                    .transcript
                    .finish_turn(&model_label, reason_text, usage.as_ref());
                self.agent.context_requests = self.agent.context_requests.saturating_add(1);
                let cur_used = self.agent.transcript.context_used;
                if cur_used > 0 && self.agent.context_history.last().copied() != Some(cur_used) {
                    if self.agent.context_history.len() >= 64 {
                        self.agent.context_history.remove(0);
                    }
                    self.agent.context_history.push(cur_used);
                }
                self.agent.background.on_prompt_finished(&stop_reason);
                if !self.agent.busy {
                    self.clear_agent_elicitation_if_matches(None);
                    self.agent.turn_started_at = None;
                    if std::mem::take(&mut self.agent.turn_touched_workspace) {
                        self.sync_agent_workspace_changes();
                    }
                    self.refresh_bot_overview(true);
                    self.agent.markdown_cache.sweep_memo();
                    self.request_async_session_discovery(false);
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
                if !is_active_backend {
                    return;
                }
                self.agent.in_flight_prompts.retain(|id| *id != prompt_id);
                self.agent.busy = !self.agent.in_flight_prompts.is_empty();
                if !self.agent.busy {
                    self.clear_agent_elicitation_if_matches(None);
                    self.agent.turn_started_at = None;
                }
                self.agent.transcript.push_notice(message, true);
            }
            AcpEvent::ConfigUpdated(opts) => {
                if opts.is_empty() {
                    return;
                }
                if is_active_backend {
                    super::execution_mode::sync_current(&opts, &mut self.agent.current_mode);
                    self.agent.config_options = opts;
                    self.apply_agent_preferred_settings();
                } else if let Some(slot_key) =
                    self.find_latest_parked_tab_key_for_backend(&backend)
                    && let Some(slot) = self.agent.parallel_sessions.get_mut(&slot_key)
                {
                    super::execution_mode::sync_current(&opts, &mut slot.current_mode);
                    slot.config_options = opts;
                }
            }
            AcpEvent::HostConfigReloaded => {
                self.agent.prefs = winc_agent::AgentPrefs::load();
                self.agent.input_history = self.agent.prefs.input_history.clone();
                self.agent
                    .composer
                    .set_history(self.agent.input_history.clone());
                self.agent.completion.invalidate();
                self.agent
                    .push_toast("已重载 Agent 配置（models / prefs）", false);
            }
            AcpEvent::SystemPromptSnapshot(snapshot) => {
                if is_active_backend
                    && self.agent.transcript.session_id.as_deref()
                        == Some(snapshot.session_id.as_str())
                {
                    self.agent.last_system_prompt = Some(snapshot.clone());
                    if self.agent.pending_context_refresh {
                        self.agent.pending_context_refresh = false;
                        if matches!(
                            self.agent.modal,
                            Some(super::modals::AgentModal::Context(_))
                        ) {
                            let refreshed = self.build_agent_context_window_snapshot();
                            if let Some(super::modals::AgentModal::Context(ctx)) =
                                &mut self.agent.modal
                            {
                                ctx.refresh_snapshot(refreshed);
                            }
                        }
                    } else if !self.settings.open
                        || self.settings_agent_subpage()
                            == Some(super::SettingsAgentSubpage::SystemPrompt)
                    {
                        self.open_agent_system_prompt_modal(snapshot);
                    }
                }
            }
            AcpEvent::SessionTreeSnapshot(snapshot) => {
                if is_active_backend
                    && self.agent.transcript.session_id.as_deref()
                        == Some(snapshot.session_id.as_str())
                {
                    self.open_agent_tree_modal(snapshot);
                }
            }
            AcpEvent::SessionTreeNavigated(nav) => {
                if is_active_backend
                    && self.agent.transcript.session_id.as_deref() == Some(nav.session_id.as_str())
                {
                    // 1. 清空旧分支状态（保留当前 session_id）并准备回放目标分支
                    let sid = self.agent.transcript.session_id.clone();
                    self.agent.transcript.clear();
                    self.agent.transcript.session_id = sid;
                    self.agent.changed_files.clear();
                    self.agent.markdown_cache.clear();
                    self.agent.background.clear();
                    self.agent.todo_call_ids.clear();
                    self.agent.context_history.clear();
                    self.agent.context_requests = 0;
                    self.agent.last_turn_usage = None;
                    self.agent.last_system_prompt = None;
                    self.agent.current_goal = None;
                    self.agent.async_turn_last_event = None;
                    self.agent.async_turn_saw_usage = false;
                    self.agent.pinned_hud_tab = None;
                    self.agent.fold_state = super::fold_state::TimelineFoldState::default();
                    self.agent.expanded_thoughts.clear();
                    self.agent.expanded_tools.clear();
                    self.agent.expanded_read_groups.clear();
                    self.agent.expanded_plans.clear();

                    // 2. 完整回放目标分支从根到目标叶节点的全部消息、工具、计划与目标事件
                    let prev_connecting = self.agent.connecting;
                    self.agent.connecting = true;
                    for update in nav.updates {
                        self.handle_foreground_agent_update(update);
                    }
                    self.agent.connecting = prev_connecting;
                    self.agent.transcript.mark_loaded_turns_finished();

                    // 3. 同步目标分支的上下文容量、模型与执行模式
                    self.agent.transcript.context_used = nav.used_tokens;
                    if nav.context_window > 0 {
                        self.agent.transcript.context_window = nav.context_window;
                    }
                    if nav.used_tokens > 0 {
                        self.agent.context_history.push(nav.used_tokens);
                    }
                    if !nav.current_mode.is_empty() {
                        self.agent.current_mode = nav.current_mode;
                    }
                    if let Some(model_name) = nav.model_name
                        && !model_name.trim().is_empty()
                    {
                        self.agent.fallback_model_name = model_name;
                    }
                    if !nav.config_options.is_empty() {
                        self.agent.config_options = nav.config_options;
                    }
                    self.agent.auto_follow = true;
                    self.agent.timeline_scroll_target = None;
                    self.agent.history_edit = None;
                    if let Some(text) = self.agent.pending_tree_input.take() {
                        self.agent.composer.set_text(&text);
                        self.on_agent_composer_changed();
                    }
                    if matches!(self.agent.modal, Some(AgentModal::Tree(_))) {
                        self.agent.modal = None;
                        if self.focus == Focus::Agent(super::AgentFocus::Modal) {
                            self.focus = Focus::Agent(super::AgentFocus::Composer);
                        }
                    }

                    // 4. 若本次切换由「历史用户消息编辑重发」触发，回放完成后立即在目标父节点下发送新消息
                    if let Some(pending) = self.agent.pending_branch_prompt.take() {
                        if pending.session_id == nav.session_id {
                            self.send_or_queue_agent_prompt_with_chips(
                                pending.prompt_text,
                                pending.display_text,
                                pending.images,
                                pending.image_chips,
                            );
                            self.agent.push_toast(
                                "已切换分支并发送新消息（原分支保留在 /tree）",
                                false,
                            );
                        } else {
                            let toast_msg = match nav.target_leaf_id.as_deref() {
                                Some(leaf) => format!("已切换至分支节点 #{}", short_id(leaf)),
                                None => "已切换至会话起点（空根）".to_owned(),
                            };
                            self.agent.push_toast(toast_msg, false);
                        }
                    } else {
                        let toast_msg = match nav.target_leaf_id.as_deref() {
                            Some(leaf) => format!("已切换至分支节点 #{}", short_id(leaf)),
                            None => "已切换至会话起点（空根）".to_owned(),
                        };
                        self.agent.push_toast(toast_msg, false);
                    }
                }
            }
            AcpEvent::BtwDelta {
                btw_id,
                text,
                is_thought,
                ..
            } => {
                self.handle_agent_btw_delta(&backend, btw_id, text, is_thought);
            }
            AcpEvent::BtwFinished {
                btw_id,
                usage,
                error,
                cancelled,
                ..
            } => {
                self.handle_agent_btw_finished(&backend, btw_id, usage, error, cancelled);
            }
            AcpEvent::Error(msg) => {
                if is_active_backend {
                    self.agent.connecting = false;
                    self.agent.pending_branch_prompt = None;
                    self.agent.transcript.push_notice(msg.clone(), true);
                    self.agent.push_toast(msg, true);
                } else {
                    let badge = winc_agent::backend_display_badge(&backend);
                    if let Some(slot_key) = self.find_latest_parked_tab_key_for_backend(&backend)
                        && let Some(slot) = self.agent.parallel_sessions.get_mut(&slot_key)
                    {
                        slot.connecting = false;
                        slot.transcript.push_notice(msg.clone(), true);
                        slot.last_activity = Instant::now();
                    }
                    self.agent.push_toast(format!("[{badge}] {msg}"), true);
                }
            }
            AcpEvent::Disconnected(reason) => {
                // 仅清理该断连后端进程与归属该后端的标签运行态，不影响其他并发内核标签
                self.agent.initialized_backends.remove(&backend);
                self.agent.discarded_session_ready.remove(&backend);
                self.agent.superseded_fg_sessions.remove(&backend);
                if let Some(host) = &mut self.agent.host {
                    host.remove_backend(&backend);
                }
                if is_active_backend {
                    self.agent.connecting = false;
                    self.agent.busy = false;
                    self.agent.async_turn_last_event = None;
                    self.agent.async_turn_saw_usage = false;
                    self.agent.in_flight_prompts.clear();
                    self.agent.permission = None;
                    self.agent.elicitation = None;
                    self.agent.transcript.push_notice(reason.clone(), true);
                    self.agent.push_toast(reason.clone(), true);
                } else {
                    let badge = winc_agent::backend_display_badge(&backend);
                    self.agent
                        .push_toast(format!("[{badge}] {reason}"), true);
                }
                for slot in self.agent.parallel_sessions.values_mut() {
                    if winc_agent::canonical_backend_id(&slot.backend) == backend {
                        slot.connecting = false;
                        slot.busy = false;
                        slot.async_turn_last_event = None;
                        slot.async_turn_saw_usage = false;
                        slot.pending_prompts.clear();
                        slot.permission = None;
                        slot.elicitation = None;
                        slot.transcript.push_notice(reason.clone(), true);
                    }
                }
            }
        }
    }
}
