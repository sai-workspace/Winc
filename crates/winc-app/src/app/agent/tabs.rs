//! 【Winc Agent】【多内核并发标签管理器】维护跨内核（`builtin` / `agy` / `codex` / `claude` 等）
//! 的有序 Agent 多标签页生命周期：
//! - 切换 ACP/内核或恢复其他内核历史会话时先驻留前台标签，不销毁其他内核进程与既有标签；
//! - 每个标签独立保存所属后端、工作区、模型/模式配置、对话流、改动差异与待审批状态；
//! - 支持按稳定 `tab_key` 切换与关闭标签（含仍在建连尚未分配 `session_id` 的标签）。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use winc_agent::acp::{AcpCommand, ResolvedAcpSpec, resolve_acp_spec};
use winc_agent::transcript::short_id;
use winc_agent::{AgentHost, Transcript};

use super::sessions::ThreadSlot;
use super::{App, Focus, UserEvent};

impl App {
    /// 仅惰性创建 `AgentHost` 多内核宿主对象（不立即拉起具体后端进程）。
    pub(crate) fn ensure_agent_host_only(&mut self) {
        self.agent.activated = true;
        if self.agent.host.is_none() {
            let wake_proxy = self.link.proxy.clone();
            let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                if let Some(proxy) = &wake_proxy {
                    let _ = proxy.send_event(UserEvent::Agent);
                }
            });
            self.agent.host = Some(AgentHost::new(wake));
        }
    }

    /// 惰性创建并确保 `AgentHost` 与当前活跃标签对应的内核在进程池中就绪。
    pub(crate) fn ensure_agent_started(&mut self) {
        self.ensure_agent_host_only();
        let cwd = self.agent_cwd();
        if self.agent.workspace_override.is_none() && !cwd.trim().is_empty() {
            self.agent.workspace_override = Some(PathBuf::from(&cwd));
        }
        let host_empty = self.agent.host.as_ref().is_none_or(|h| !h.is_started());
        let active_backend = self.active_agent_backend_id();
        let need_start = host_empty
            || self
                .agent
                .host
                .as_ref()
                .is_some_and(|h| !h.is_backend_started(&active_backend));
        if need_start {
            // 1. 单次读取 models.json 同时获取共享 ACP 配置与 Code Mode 策略，避免首次打开重复读盘 3 次
            let acp_cfg = if cfg!(test) {
                winc_agent::acp::AcpConfig::default()
            } else if let Some(path) = self.agent_models_path()
                && let Some(doc) = winc_agent::kernel::config_store::read_models_file(&path)
            {
                self.agent.cached_code_mode = doc.tools.map_or(
                    winc_agent::kernel::tools::exposure::ToolMode::Direct,
                    |t| t.mode,
                );
                self.agent.code_mode_loaded = true;
                doc.acp.unwrap_or_default()
            } else {
                self.agent.code_mode_loaded = true;
                winc_agent::acp::AcpConfig::default()
            };
            let spec = if host_empty {
                self.config
                    .agent_backend
                    .clone()
                    .or_else(|| acp_cfg.default_backend.clone())
            } else {
                Some(self.agent.active_backend_spec.clone())
            };
            let launch = self.agent_launch_config();
            self.agent.connecting = true;
            self.agent.last_cwd = Some(cwd.clone());
            if let Some(host) = self.agent.host.as_mut() {
                match host.ensure_backend_with_config(cwd, spec.as_deref(), launch, &acp_cfg) {
                    Ok((_, resolved, newly_started)) => {
                        self.agent.active_backend = resolved.label.clone();
                        self.agent.active_backend_spec = resolved.raw_cmd;
                        self.agent.agent_banner = resolved.label.clone();
                        if newly_started {
                            self.agent.initialized_backends.remove(&resolved.label);
                        }
                    }
                    Err(err) => {
                        self.agent.connecting = false;
                        self.agent
                            .transcript
                            .push_notice(format!("启动 Agent 后端失败：{err}"), true);
                    }
                }
            }
        }
    }
    /// 返回当前活跃标签归属的规范后端短标识（`builtin` / `agy` / `codex` / `claude` 等）。
    pub(crate) fn active_agent_backend_id(&self) -> String {
        winc_agent::canonical_backend_id(&self.agent.active_backend)
    }

    /// 判断当前活跃标签是否运行于进程内内置内核。
    pub(crate) fn active_agent_is_builtin(&self) -> bool {
        self.active_agent_backend_id() == "builtin"
    }

    /// 确保给定 `tab_key` 记录在稳定的标签栏顺序列表中。
    pub(crate) fn ensure_tab_in_order(&mut self, tab_key: &str) {
        if !tab_key.is_empty() && !self.agent.tab_order.iter().any(|k| k == tab_key) {
            self.agent.tab_order.push(tab_key.to_owned());
        }
    }

    /// 分配新的稳定标签页唯一键并追加到标签栏末尾。
    ///
    /// 返回:
    /// - 新建标签键（如 `"tab-2"`）
    pub(crate) fn alloc_agent_tab_key(&mut self) -> String {
        let key = format!("tab-{}", self.agent.next_tab_seq);
        self.agent.next_tab_seq = self.agent.next_tab_seq.saturating_add(1);
        self.agent.tab_order.push(key.clone());
        key
    }

    /// 判断当前前台标签是否包含值得驻留保留的会话或连接态。
    pub(crate) fn foreground_tab_has_state(&self) -> bool {
        self.agent.transcript.session_id.is_some()
            || self.agent.connecting
            || self.agent.busy
            || self.agent.pending_resume.is_some()
            || !self.agent.transcript.entries.is_empty()
    }

    /// 将当前前台标签完整驻留进后台并行槽位池（保留后端归属、工作区、模型与进行中任务）。
    ///
    /// 返回:
    /// - `true` 表示前台标签已成功驻留；`false` 表示当前为空白未建连占位标签无需驻留
    pub(crate) fn park_foreground_thread(&mut self) -> bool {
        if !self.foreground_tab_has_state() {
            return false;
        }
        let tab_key = self.agent.active_tab_key.clone();
        self.ensure_tab_in_order(&tab_key);
        let backend = self.active_agent_backend_id();
        let backend_spec = if self.agent.active_backend_spec.trim().is_empty() {
            backend.clone()
        } else {
            self.agent.active_backend_spec.clone()
        };
        let cwd = self.agent_cwd();
        let workspace_override = self
            .agent
            .workspace_override
            .clone()
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| (!cwd.trim().is_empty()).then(|| PathBuf::from(&cwd)));
        let slot = ThreadSlot {
            backend,
            backend_spec,
            backend_banner: self.agent.agent_banner.clone(),
            cwd,
            workspace_override,
            transcript: std::mem::take(&mut self.agent.transcript),
            busy: self.agent.busy,
            connecting: self.agent.connecting,
            pending_resume: self.agent.pending_resume.take(),
            pending_resume_cwd: self.agent.pending_resume_cwd.take(),
            turn_started_at: self.agent.turn_started_at.take(),
            available_commands: std::mem::take(&mut self.agent.available_commands),
            background: std::mem::take(&mut self.agent.background),
            subagents: std::mem::take(&mut self.agent.subagents),
            todo_call_ids: std::mem::take(&mut self.agent.todo_call_ids),
            config_options: self.agent.config_options.clone(),
            modes: self.agent.modes.clone(),
            current_mode: self.agent.current_mode.clone(),
            fallback_model_name: self.agent.fallback_model_name.clone(),
            tier: self.agent.tier.clone(),
            permission: self.agent.permission.take(),
            elicitation: self.agent.elicitation.take(),
            prompt_queue: std::mem::take(&mut self.agent.prompt_queue),
            pending_prompts: std::mem::take(&mut self.agent.in_flight_prompts),
            current_goal: self.agent.current_goal.take(),
            async_turn_last_event: self.agent.async_turn_last_event.take(),
            async_turn_saw_usage: std::mem::take(&mut self.agent.async_turn_saw_usage),
            changed_files: std::mem::take(&mut self.agent.changed_files),
            context_history: std::mem::take(&mut self.agent.context_history),
            context_requests: self.agent.context_requests,
            last_turn_usage: self.agent.last_turn_usage.take(),
            last_system_prompt: self.agent.last_system_prompt.take(),
            last_activity: Instant::now(),
        };
        self.agent.parallel_sessions.insert(tab_key, slot);
        self.agent.context_requests = 0;
        self.agent.pending_context_refresh = false;
        self.agent.busy = false;
        self.agent.connecting = false;
        self.agent.pinned_hud_tab = None;
        self.agent.text_selection = None;
        self.agent.history_edit = None;
        self.agent.pending_branch_prompt = None;
        true
    }

    /// 将后台驻留槽位恢复至前台激活，并同步切换宿主当前默认后端指针（零进程重启）。
    ///
    /// 参数:
    /// - `tab_key`: 被激活标签的稳定键
    /// - `slot`: 该标签完整的会话快照
    pub(crate) fn restore_tab_slot(&mut self, tab_key: String, slot: ThreadSlot) {
        let backend = winc_agent::canonical_backend_id(&slot.backend);
        let backend_spec = if slot.backend_spec.trim().is_empty() {
            backend.clone()
        } else {
            slot.backend_spec
        };
        let banner = if !slot.backend_banner.trim().is_empty() {
            slot.backend_banner
        } else {
            self.agent
                .backend_banners
                .get(&backend)
                .cloned()
                .unwrap_or_else(|| backend.clone())
        };

        // 1. 恢复标签键、后端身份与宿主激活后端指针
        self.agent.active_tab_key = tab_key.clone();
        self.ensure_tab_in_order(&tab_key);
        self.agent.active_backend = backend.clone();
        self.agent.active_backend_spec = backend_spec;
        self.agent.agent_banner = banner;
        let restored_override = slot
            .workspace_override
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| (!slot.cwd.trim().is_empty()).then(|| PathBuf::from(&slot.cwd)));
        self.agent.workspace_override = restored_override.clone();
        if let Some(ov) = &restored_override {
            self.agent.last_cwd = Some(ov.to_string_lossy().into_owned());
        } else if !slot.cwd.trim().is_empty() {
            self.agent.last_cwd = Some(slot.cwd);
        }
        if let Some(host) = &mut self.agent.host {
            host.set_active_backend(&backend);
        }

        // 2. 恢复完整对话流、模型/模式配置与审批状态
        self.agent.transcript = slot.transcript;
        self.agent.busy = slot.busy;
        self.agent.connecting = slot.connecting;
        self.agent.pending_resume = slot.pending_resume;
        self.agent.pending_resume_cwd = slot.pending_resume_cwd;
        self.agent.turn_started_at = slot.turn_started_at;
        self.agent.available_commands = slot.available_commands;
        self.agent.background = slot.background;
        self.agent.subagents = slot.subagents;
        self.agent.todo_call_ids = slot.todo_call_ids;
        self.agent.config_options = slot.config_options;
        self.agent.modes = slot.modes;
        self.agent.current_mode = slot.current_mode;
        self.agent.fallback_model_name = slot.fallback_model_name;
        self.agent.tier = slot.tier;
        self.agent.permission = slot.permission;
        self.agent.elicitation = slot.elicitation;
        self.agent.prompt_queue = slot.prompt_queue;
        self.agent.in_flight_prompts = slot.pending_prompts;
        self.agent.current_goal = slot.current_goal;
        self.agent.async_turn_last_event = slot.async_turn_last_event;
        self.agent.async_turn_saw_usage = slot.async_turn_saw_usage;
        self.agent.changed_files = slot.changed_files;
        self.agent.context_history = slot.context_history;
        self.agent.context_requests = slot.context_requests;
        self.agent.last_turn_usage = slot.last_turn_usage;
        self.agent.last_system_prompt = slot.last_system_prompt;
        self.agent.pending_context_refresh = false;
        self.agent.pinned_hud_tab = None;
        self.agent.auto_follow = true;
        self.agent.markdown_cache.clear();
        self.agent.text_selection = None;
        self.agent.history_edit = None;
        self.agent.pending_branch_prompt = None;
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 在当前活跃内核上新建一条独立对话标签页（默认绑定编辑器默认工作区，原标签工作区完整保留）。
    pub(crate) fn new_agent_thread(&mut self) {
        self.new_agent_thread_with_workspace(None);
    }

    /// 在当前活跃内核上新建一条独立对话标签页，并仅为新标签绑定目标工作区（先驻留原前台标签，避免串改旧标签工作区）。
    ///
    /// 参数:
    /// - `target_workspace`: 可选指定工作区路径；为 `None` 时使用编辑器默认工作区
    pub(crate) fn new_agent_thread_with_workspace(&mut self, target_workspace: Option<PathBuf>) {
        self.ensure_agent_started();
        let backend = self.active_agent_backend_id();
        let spec = self.agent.active_backend_spec.clone();
        let cwd = target_workspace
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.default_agent_cwd());

        // 1. 若当前活跃后端曾断连，先重新确保其进程存活于池中
        let mut newly_started = false;
        let need_restart = self
            .agent
            .host
            .as_ref()
            .is_some_and(|h| !h.is_backend_started(&backend));
        if need_restart {
            let launch = self.agent_launch_config();
            if let Some(host) = &mut self.agent.host {
                match host.ensure_backend(cwd.clone(), Some(&spec), launch) {
                    Ok((_, resolved, started)) => {
                        newly_started = started;
                        if started {
                            self.agent.initialized_backends.remove(&resolved.label);
                        }
                    }
                    Err(err) => {
                        self.agent
                            .push_toast(format!("启动 Agent 后端失败：{err}"), true);
                        self.request_redraw();
                        return;
                    }
                }
            }
        }

        // 2. 先驻留原前台标签（完整保留其既有工作区），再为新标签绑定独立工作区并重置前台对话流
        if self.park_foreground_thread() {
            self.agent.active_tab_key = self.alloc_agent_tab_key();
        } else {
            let cur_key = self.agent.active_tab_key.clone();
            self.ensure_tab_in_order(&cur_key);
        }
        let trimmed_cwd = cwd.trim();
        self.agent.workspace_override =
            (!trimmed_cwd.is_empty()).then(|| PathBuf::from(trimmed_cwd));
        self.agent.last_cwd = (!trimmed_cwd.is_empty()).then(|| trimmed_cwd.to_owned());
        self.reset_foreground_transcript_for_new_session(None, None);

        // 3. 若该后端已完成握手立即下发 NewSession，否则等待 Initialized 事件统一派发
        if !newly_started
            && self.agent.initialized_backends.contains(&backend)
            && let Some(host) = &self.agent.host
        {
            let _ = host.send_to(&backend, AcpCommand::NewSession { cwd });
        }
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 【Winc Agent】【多内核无损切换】切换至目标 ACP/内核标签页（或恢复跨内核历史会话），
    /// 全程保留原内核进程与所有已打开标签页，绝不清空既有标签。
    ///
    /// 参数:
    /// - `spec`: 目标后端别名或命令串（如 `builtin` / `agy` / `codex` / `claude`）
    /// - `resume_session_id`: 可选待恢复的历史会话 ID
    /// - `resume_cwd`: 可选恢复会话绑定的工作目录
    pub(crate) fn switch_agent_backend_tab(
        &mut self,
        spec: &str,
        resume_session_id: Option<String>,
        resume_cwd: Option<String>,
    ) {
        let resolved = resolve_acp_spec(Some(spec), &self.agent.active_backend_spec);
        let target_backend = resolved.label.clone();

        // 1. 优先命中已打开的精确 (backend, session_id) 标签（前台或后台瞬切）
        if let Some(sid) = resume_session_id.as_deref() {
            if self.active_agent_backend_id() == target_backend
                && (self.agent.transcript.session_id.as_deref() == Some(sid)
                    || self.agent.pending_resume.as_deref() == Some(sid))
            {
                self.focus = Focus::Agent(super::AgentFocus::Composer);
                self.request_redraw();
                return;
            }
            if let Some(existing_key) = self.find_parked_tab_key_by_session(&target_backend, sid) {
                self.activate_agent_tab_by_key(&existing_key);
                return;
            }
        } else {
            // 2. 纯内核切换（未指定历史会话）：若已在该内核则直接聚焦，若后台已有该内核标签则直接激活
            if self.active_agent_backend_id() == target_backend {
                self.focus = Focus::Agent(super::AgentFocus::Composer);
                self.request_redraw();
                return;
            }
            if let Some(existing_key) = self.find_latest_parked_tab_key_for_backend(&target_backend) {
                self.activate_agent_tab_by_key(&existing_key);
                let badge = winc_agent::backend_display_badge(&target_backend);
                self.agent.push_toast(format!("已切换至 {badge} 标签页"), false);
                return;
            }
        }

        // 3. 在进程池中按需启动或复用目标后端（先启动再驻留旧标签，确保启动失败时原标签零损失）
        #[allow(
            clippy::disallowed_methods,
            reason = "Agent 后端子进程在本机运行，需校验本机工作目录是否仍然存在"
        )]
        let cwd = resume_cwd
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && Path::new(s).is_dir())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| self.default_agent_cwd());

        self.ensure_agent_host_only();
        let prev_backend = self.active_agent_backend_id();
        let launch = self.agent_launch_config();
        let Some(host) = &mut self.agent.host else {
            return;
        };
        let (started_spec, newly_started) = match host.ensure_backend(cwd.clone(), Some(spec), launch)
        {
            Ok((_, started, newly)) => (started, newly),
            Err(err) => {
                host.set_active_backend(&prev_backend);
                let badge = winc_agent::backend_display_badge(&target_backend);
                self.agent
                    .push_toast(format!("启动 {badge} 后端失败：{err}"), true);
                self.request_redraw();
                return;
            }
        };
        if newly_started {
            self.agent.initialized_backends.remove(&started_spec.label);
        }

        // 4. 驻留原前台标签，并在目标内核上开启新标签页（原有标签全部完整保留）
        self.open_new_backend_tab_state(
            &started_spec,
            resume_session_id.clone(),
            resume_cwd.clone(),
            &cwd,
        );

        // 5. 若该后端进程池已握手完成，立即下发 LoadSession 或 NewSession
        if !newly_started
            && self.agent.initialized_backends.contains(&started_spec.label)
            && let Some(host) = &self.agent.host
        {
            if let Some(sid) = resume_session_id.clone() {
                let _ = host.send_to(
                    &started_spec.label,
                    AcpCommand::LoadSession {
                        session_id: sid,
                        cwd: cwd.clone(),
                    },
                );
            } else {
                let _ = host.send_to(&started_spec.label, AcpCommand::NewSession { cwd });
            }
        }

        let badge = winc_agent::backend_display_badge(&started_spec.label);
        let msg = if let Some(sid) = resume_session_id.as_deref() {
            format!("已在新标签打开 {badge} 并恢复会话 #{}", short_id(sid))
        } else {
            format!("已在新标签打开 {badge}（原有标签已保留）")
        };
        self.agent.push_toast(msg, false);
        self.rebuild_recent_sessions_from_cache();
        self.request_async_session_discovery(false);
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 纯内存状态切换辅助：驻留当前前台标签并在目标内核规格上初始化全新前台标签（便于生产与离线单元测试共用）。
    ///
    /// 参数:
    /// - `spec`: 已解析的目标内核规格
    /// - `resume_session_id`: 可选待恢复会话 ID
    /// - `resume_cwd`: 可选待恢复工作目录
    /// - `cwd`: 目标标签生效工作目录
    pub(crate) fn open_new_backend_tab_state(
        &mut self,
        spec: &ResolvedAcpSpec,
        resume_session_id: Option<String>,
        resume_cwd: Option<String>,
        cwd: &str,
    ) {
        if self.park_foreground_thread() {
            self.agent.active_tab_key = self.alloc_agent_tab_key();
        } else {
            let cur_key = self.agent.active_tab_key.clone();
            self.ensure_tab_in_order(&cur_key);
        }
        self.agent.active_backend = spec.label.clone();
        self.agent.active_backend_spec = spec.raw_cmd.clone();
        self.agent.agent_banner = self
            .agent
            .backend_banners
            .get(&spec.label)
            .cloned()
            .unwrap_or_else(|| spec.label.clone());
        let trimmed_cwd = cwd.trim();
        self.agent.workspace_override =
            (!trimmed_cwd.is_empty()).then(|| PathBuf::from(trimmed_cwd));
        self.agent.last_cwd = (!trimmed_cwd.is_empty()).then(|| trimmed_cwd.to_owned());
        self.agent.modes.clear();
        self.agent.current_mode.clear();
        self.agent.config_options.clear();
        self.agent.fallback_model_name.clear();
        self.agent.tier = None;
        self.agent.available_commands.clear();
        self.reset_foreground_transcript_for_new_session(resume_session_id, resume_cwd);
    }

    /// 离线切换/打开目标内核标签（不拉起外部子进程，供单测验证多内核并发标签状态机）。
    #[cfg(test)]
    pub(crate) fn switch_agent_backend_tab_offline(
        &mut self,
        spec: &str,
        resume_session_id: Option<String>,
        resume_cwd: Option<String>,
    ) {
        let resolved = resolve_acp_spec(Some(spec), &self.agent.active_backend_spec);
        let target_backend = resolved.label.clone();
        if let Some(sid) = resume_session_id.as_deref() {
            if let Some(existing_key) = self.find_parked_tab_key_by_session(&target_backend, sid) {
                self.activate_agent_tab_by_key(&existing_key);
                return;
            }
        } else if self.active_agent_backend_id() == target_backend {
            return;
        } else if let Some(existing_key) =
            self.find_latest_parked_tab_key_for_backend(&target_backend)
        {
            self.activate_agent_tab_by_key(&existing_key);
            return;
        }
        let cwd = resume_cwd
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| self.default_agent_cwd());
        self.open_new_backend_tab_state(&resolved, resume_session_id, resume_cwd, &cwd);
    }

    /// 按顶栏多标签索引激活对应标签页（兼容任意 ACP 内核与建连中标签）。
    ///
    /// 参数:
    /// - `tab_idx`: 顶栏渲染的标签索引
    pub(crate) fn activate_agent_tab_at(&mut self, tab_idx: usize) {
        let tabs = self.agent_open_tabs();
        let Some(tab) = tabs.get(tab_idx) else {
            return;
        };
        if tab.is_active {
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
        if key == self.agent.active_tab_key {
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
        // 1. 关闭后台驻留标签：取消在途任务、标记迟到建连丢弃计数并直接销毁，不影响当前前台标签
        if key != self.agent.active_tab_key {
            if let Some(slot) = self.agent.parallel_sessions.remove(key) {
                let backend = winc_agent::canonical_backend_id(&slot.backend);
                if slot.busy
                    && let Some(sid) = slot.transcript.session_id.as_deref()
                    && let Some(host) = &self.agent.host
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
        let closing_backend = self.active_agent_backend_id();
        let closing_connecting = self.agent.connecting && self.agent.transcript.session_id.is_none();
        if self.agent.busy
            && let Some(sid) = self.agent.transcript.session_id.clone()
            && let Some(host) = &self.agent.host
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
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 重置当前前台会话的对话流与运行态（供新建标签与新内核标签初始化共用）。
    fn reset_foreground_transcript_for_new_session(
        &mut self,
        pending_resume: Option<String>,
        pending_resume_cwd: Option<String>,
    ) {
        self.agent.connecting = true;
        self.agent.busy = false;
        self.agent.turn_started_at = Some(Instant::now());
        self.agent.pending_resume = pending_resume;
        self.agent.pending_resume_cwd = pending_resume_cwd;
        self.agent.permission = None;
        self.agent.elicitation = None;
        self.agent.in_flight_prompts.clear();
        self.agent.prompt_queue.clear();
        self.agent.background.clear();
        self.agent.subagents = winc_agent::subagent::Tracker::default();
        self.agent.todo_call_ids.clear();
        self.agent.changed_files.clear();
        self.agent.context_history.clear();
        self.agent.context_requests = 0;
        self.agent.last_turn_usage = None;
        self.agent.last_system_prompt = None;
        self.agent.pending_context_refresh = false;
        self.agent.current_goal = None;
        self.agent.async_turn_last_event = None;
        self.agent.async_turn_saw_usage = false;
        self.agent.pinned_hud_tab = None;
        self.agent.transcript = Transcript::new();
        self.agent.transcript.default_thought_display = if self.agent.thought_compact {
            winc_agent::transcript::ThoughtDisplay::Collapsed
        } else {
            winc_agent::transcript::ThoughtDisplay::Preview
        };
        self.agent.transcript.default_plan_expanded = !self.agent.todos_compact;
        self.agent.timeline_scroll = 0.0;
        self.agent.auto_follow = true;
        self.agent.markdown_cache.clear();
        self.agent.text_selection = None;
        self.agent.history_edit = None;
        self.agent.pending_branch_prompt = None;
    }
}
