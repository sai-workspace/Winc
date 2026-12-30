//! 【多宿主桥接】【Winc 多标签 ACP 双向镜像】将 Winc 前台与全部后台标签页
//! （`builtin` / `agy` / `codex` / `claude`，无论运行中、待输入还是待审批）实时镜像至
//! `sai daemon`，并执行 Bot 协调器发来的 Prompt/Steer/Cancel/审批/模式切换指令。

use std::time::Instant;

use winc_agent::HostBridgeDownstream;
use winc_agent::acp::{AcpCommand, AcpEvent, ImagePayload};

use super::App;

impl App {
    /// 【Winc -> daemon】在分发单条 ACP 事件前将其镜像至本机 `sai daemon`（自动跳过 `"daemon"` 自身标签）。
    ///
    /// 参数:
    /// - `backend`: 规范化后的后端标识（如 `"builtin"` / `"agy"` / `"codex"` / `"claude"`）
    /// - `ev`: 原始 ACP 事件引用
    pub(super) fn mirror_agent_acp_event(&mut self, backend: &str, ev: &AcpEvent) {
        if backend == "daemon" {
            return;
        }
        // 【共享服务】【跳过镜像】共享会话事件由常驻服务直接广播，不再重复上报旧宿主桥
        if self
            .agent
            .host
            .as_ref()
            .is_some_and(|host| host.is_shared_backend(backend))
        {
            return;
        }
        let is_active_backend = self.active_agent_backend_id() == backend;
        let fallback_cwd = self.agent_cwd();

        match ev {
            AcpEvent::SessionReady {
                session_id,
                current_mode,
                current_model_name,
                ..
            } => {
                if session_id.trim().is_empty() || session_id.starts_with("bot_") {
                    return;
                }
                // 1. 精确匹配目标标签槽位（涵盖前台、后台已绑定、后台 pending_resume 与正在建连的后台空槽）
                let matched_bg = self
                    .agent
                    .parallel_sessions
                    .values()
                    .find(|s| {
                        s.backend == backend
                            && (s.transcript.session_id.as_deref() == Some(session_id.as_str())
                                || s.pending_resume.as_deref() == Some(session_id.as_str()))
                    })
                    .or_else(|| {
                        if is_active_backend
                            && (self.agent.connecting
                                || self.agent.pending_resume.as_deref()
                                    == Some(session_id.as_str())
                                || self.agent.transcript.session_id.as_deref()
                                    == Some(session_id.as_str()))
                        {
                            None
                        } else {
                            self.agent.parallel_sessions.values().find(|s| {
                                s.backend == backend
                                    && s.connecting
                                    && s.transcript.session_id.is_none()
                            })
                        }
                    });

                let (cwd, title, running) = if let Some(slot) = matched_bg {
                    let t = slot
                        .transcript
                        .title
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| format!("{backend} 会话"));
                    (slot.effective_cwd(&fallback_cwd), t, slot.busy)
                } else if is_active_backend {
                    let t = self
                        .agent
                        .transcript
                        .title
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| format!("{backend} 会话"));
                    (fallback_cwd, t, self.agent.busy)
                } else {
                    (fallback_cwd, format!("{backend} 会话"), false)
                };
                if let Some(host) = &mut self.agent.host {
                    host.mirror_sync_session(
                        session_id.clone(),
                        backend.to_owned(),
                        cwd,
                        title,
                        running,
                        current_model_name.clone(),
                        current_mode.clone(),
                    );
                }
            }
            _ => {
                let (sid, cwd) = self.resolve_mirror_target_for_event(backend, ev, &fallback_cwd);
                let Some(sid) = sid else {
                    return;
                };
                if sid.starts_with("bot_") {
                    return;
                }
                if let Some(host) = &mut self.agent.host {
                    host.mirror_acp_event(&sid, backend, &cwd, ev);
                }
            }
        }
    }

    /// 【Winc -> daemon】将用户在 Winc 本地发送的提示词实时上报至 `sai daemon`。
    pub(super) fn mirror_agent_user_prompt(&mut self, backend: &str, session_id: &str, text: &str) {
        if backend == "daemon" || session_id.trim().is_empty() || session_id.starts_with("bot_") {
            return;
        }
        // 【共享服务】【跳过镜像】共享会话输入由服务端广播，避免经旧宿主桥重复提交
        if self.agent.host.as_ref().is_some_and(|host| {
            host.is_shared_backend(backend) || host.is_shared_session(session_id)
        }) {
            return;
        }
        let cwd = self.agent_cwd();
        if let Some(host) = &mut self.agent.host {
            host.mirror_user_prompt(
                session_id.to_owned(),
                backend.to_owned(),
                cwd,
                text.to_owned(),
            );
        }
    }

    /// 【Winc -> daemon】关闭标签页时通知 `sai daemon` 摘除对应镜像会话。
    pub(super) fn mirror_agent_tab_closed(&mut self, backend: &str, session_id: Option<&str>) {
        if backend == "daemon" {
            return;
        }
        // 【共享服务】【跳过镜像】关闭标签不关闭共享会话，也不通知旧宿主桥摘除
        if self.agent.host.as_ref().is_some_and(|host| {
            host.is_shared_backend(backend)
                || session_id.is_some_and(|sid| host.is_shared_session(sid))
        }) {
            return;
        }
        if let Some(sid) = session_id
            && !sid.trim().is_empty()
            && !sid.starts_with("bot_")
            && let Some(host) = &mut self.agent.host
        {
            host.mirror_close_session(sid);
        }
    }

    /// 【daemon -> Winc】执行来自 Bot 协调器或移动端的下行控制指令（兼容前台与后台任意 ACP 标签页）。
    ///
    /// 参数:
    /// - `cmd`: 从 `/api/v1/control/host-bridge` 收到的控制指令
    pub(super) fn handle_daemon_host_command(&mut self, cmd: HostBridgeDownstream) {
        match cmd {
            HostBridgeDownstream::Prompt {
                session_id,
                backend,
                text,
                images,
                ..
            } => {
                let canonical = winc_agent::canonical_backend_id(&backend);
                let core_images: Vec<ImagePayload> = images
                    .into_iter()
                    .filter(|img| !img.base64_data.trim().is_empty())
                    .map(|img| ImagePayload {
                        mime_type: img.mime_type,
                        base64_data: img.base64_data,
                    })
                    .collect();

                // 1. 命中当前前台标签页：置位防回声标志后走前台气泡与在途队列逻辑
                if self.active_agent_backend_id() == canonical
                    && self.agent.transcript.session_id.as_deref() == Some(session_id.as_str())
                {
                    if self.agent.busy {
                        self.agent
                            .transcript
                            .push_steer_user(text.clone(), Vec::new());
                    } else {
                        self.agent.transcript.push_user(text.clone(), Vec::new());
                    }
                    self.agent.suppress_mirror_prompt = true;
                    self.dispatch_agent_prompt(text, String::new(), core_images);
                    self.agent.suppress_mirror_prompt = false;
                    return;
                }

                // 2. 命中后台驻留标签页（例如后台运行的 agy / codex / claude / builtin 标签）
                let prompt_id = self.agent.next_prompt_id;
                self.agent.next_prompt_id += 1;
                if let Some(slot) = self.agent.parallel_sessions.values_mut().find(|s| {
                    s.backend == canonical
                        && s.transcript.session_id.as_deref() == Some(session_id.as_str())
                }) {
                    let was_busy = slot.busy;
                    if !slot.busy || slot.turn_started_at.is_none() {
                        slot.turn_started_at = Some(Instant::now());
                        slot.transcript.begin_turn();
                    }
                    if was_busy {
                        slot.transcript.push_steer_user(text.clone(), Vec::new());
                    } else {
                        slot.transcript.push_user(text.clone(), Vec::new());
                    }
                    slot.busy = true;
                    slot.pending_prompts.push_back(prompt_id);
                    slot.last_activity = Instant::now();
                }
                if let Some(host) = &self.agent.host {
                    let _ = host.send_to(
                        &canonical,
                        AcpCommand::Prompt {
                            prompt_id,
                            session_id,
                            text,
                            images: core_images,
                        },
                    );
                }
            }
            HostBridgeDownstream::Cancel {
                session_id,
                backend,
            } => {
                let canonical = winc_agent::canonical_backend_id(&backend);
                if let Some(host) = &self.agent.host {
                    let _ = host.send_to(&canonical, AcpCommand::Cancel { session_id });
                }
            }
            HostBridgeDownstream::AnswerPermission {
                session_id,
                backend,
                rpc_id,
                option_id,
            } => {
                let canonical = winc_agent::canonical_backend_id(&backend);
                if self
                    .agent
                    .permission
                    .as_ref()
                    .is_some_and(|p| p.req.session_id == session_id && p.req.rpc_id == rpc_id)
                {
                    self.agent.permission = None;
                }
                for slot in self.agent.parallel_sessions.values_mut() {
                    if slot.transcript.session_id.as_deref() == Some(session_id.as_str())
                        && slot.permission.as_ref().is_some_and(|p| {
                            p.req.session_id == session_id && p.req.rpc_id == rpc_id
                        })
                    {
                        slot.permission = None;
                    }
                }
                self.sync_worker_questions();
                if let Some(host) = &self.agent.host {
                    let _ = host.send_to(
                        &canonical,
                        AcpCommand::AnswerPermission { rpc_id, option_id },
                    );
                }
            }
            HostBridgeDownstream::AnswerElicitation {
                session_id,
                backend,
                rpc_id,
                action,
                content,
            } => {
                let canonical = winc_agent::canonical_backend_id(&backend);
                if self.agent.elicitation.as_ref().is_some_and(|e| {
                    !e.is_review() && e.req.session_id == session_id && e.req.rpc_id == rpc_id
                }) {
                    self.agent.elicitation = None;
                }
                for slot in self.agent.parallel_sessions.values_mut() {
                    if slot.transcript.session_id.as_deref() == Some(session_id.as_str())
                        && slot.elicitation.as_ref().is_some_and(|e| {
                            !e.is_review()
                                && e.req.session_id == session_id
                                && e.req.rpc_id == rpc_id
                        })
                    {
                        slot.elicitation = None;
                    }
                }
                self.sync_worker_questions();
                if let Some(host) = &self.agent.host {
                    let _ = host.send_to(
                        &canonical,
                        AcpCommand::AnswerElicitation {
                            rpc_id,
                            action,
                            content,
                        },
                    );
                }
            }
            HostBridgeDownstream::SetConfigOption {
                session_id,
                backend,
                config_id,
                value,
            } => {
                let canonical = winc_agent::canonical_backend_id(&backend);
                if config_id == "mode" || self.is_session_mode(&canonical, &session_id, &config_id)
                {
                    self.send_session_mode(&canonical, &session_id, &value);
                } else if let Some(host) = &self.agent.host {
                    let _ = host.send_to(
                        &canonical,
                        AcpCommand::SetConfigOption {
                            session_id,
                            config_id,
                            value,
                        },
                    );
                }
            }
            HostBridgeDownstream::SetMode {
                session_id,
                backend,
                mode_id,
            } => {
                let canonical = winc_agent::canonical_backend_id(&backend);
                self.send_session_mode(&canonical, &session_id, &mode_id);
            }
        }
    }

    /// 按显式 `session_id` 与 `prompt_id` 精确反查事件所属标签页（消除同后端多标签串台）。
    fn resolve_mirror_target_for_event(
        &self,
        backend: &str,
        ev: &AcpEvent,
        fallback_cwd: &str,
    ) -> (Option<String>, String) {
        // 1. 优先匹配事件自带的显式 session_id
        let explicit_sid = match ev {
            AcpEvent::Update { session_id, .. } if !session_id.is_empty() => {
                Some(session_id.clone())
            }
            AcpEvent::PermissionRequested(req) if !req.session_id.is_empty() => {
                Some(req.session_id.clone())
            }
            AcpEvent::ElicitationRequested(req) if !req.session_id.is_empty() => {
                Some(req.session_id.clone())
            }
            _ => None,
        };
        if let Some(sid) = explicit_sid {
            if self.active_agent_backend_id() == backend
                && self.agent.transcript.session_id.as_deref() == Some(sid.as_str())
            {
                return (Some(sid), fallback_cwd.to_owned());
            }
            if let Some(slot) = self.agent.parallel_sessions.values().find(|s| {
                s.backend == backend && s.transcript.session_id.as_deref() == Some(sid.as_str())
            }) {
                return (Some(sid), slot.effective_cwd(fallback_cwd));
            }
            return (Some(sid), fallback_cwd.to_owned());
        }

        // 2. PromptFinished / PromptRejected 按 prompt_id 反查在途队列，精准定位同后端多标签
        let event_prompt_id = match ev {
            AcpEvent::PromptFinished { prompt_id, .. }
            | AcpEvent::PromptRejected { prompt_id, .. }
                if *prompt_id != 0 =>
            {
                Some(*prompt_id)
            }
            _ => None,
        };
        if let Some(pid) = event_prompt_id {
            if self.active_agent_backend_id() == backend
                && self.agent.in_flight_prompts.contains(&pid)
                && let Some(sid) = self.agent.transcript.session_id.clone()
            {
                return (Some(sid), fallback_cwd.to_owned());
            }
            if let Some(slot) = self.agent.parallel_sessions.values().find(|s| {
                s.backend == backend
                    && s.pending_prompts.contains(&pid)
                    && s.transcript.session_id.is_some()
            }) {
                return (
                    slot.transcript.session_id.clone(),
                    slot.effective_cwd(fallback_cwd),
                );
            }
        }

        // 3. 兜底匹配：优先前台同后端，其次最近活跃的同后端后台标签
        if self.active_agent_backend_id() == backend {
            return (
                self.agent.transcript.session_id.clone(),
                fallback_cwd.to_owned(),
            );
        }
        if let Some(slot) = self
            .agent
            .parallel_sessions
            .values()
            .filter(|s| s.backend == backend && s.transcript.session_id.is_some())
            .max_by_key(|s| s.last_activity)
        {
            return (
                slot.transcript.session_id.clone(),
                slot.effective_cwd(fallback_cwd),
            );
        }
        (None, fallback_cwd.to_owned())
    }
}
