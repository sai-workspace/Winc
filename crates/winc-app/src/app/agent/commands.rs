//! 斜杠命令解析与本地/内核指令分发中心。

use winc_agent::acp::AcpCommand;
use winc_agent::transcript::ToolLabelStyle;

use super::modals::AgentPickerKind;
use super::App;

impl App {
    /// 解析并执行用户输入的文本或斜杠指令；未知斜杠命令透传给当前后端处理。
    pub(crate) fn execute_agent_input_text(&mut self, raw: String) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        if !trimmed.starts_with('/') {
            let prompt_body = self.build_prompt_with_attachments(trimmed);
            self.send_or_queue_agent_prompt(prompt_body, trimmed.to_string(), Vec::new());
            return;
        }

        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let cmd = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("").trim();

        match cmd.to_ascii_lowercase().as_str() {
            "/new" | "/clear" => {
                self.new_agent_thread();
                self.agent.push_toast("已开启新会话线程", false);
            }
            "/connect" => self.open_agent_connect_wizard(),
            "/model" => {
                if rest.is_empty() {
                    self.open_agent_picker(AgentPickerKind::Model);
                } else {
                    self.apply_agent_model_by_query(rest);
                }
            }
            "/effort" | "/thinking" => {
                if rest.is_empty() {
                    self.open_agent_picker(AgentPickerKind::Effort);
                } else {
                    self.apply_agent_config_option("thought_level", rest);
                }
            }
            "/mode" => {
                if rest.is_empty() {
                    self.open_agent_picker(AgentPickerKind::Mode);
                } else {
                    self.apply_agent_mode(rest);
                }
            }
            "/acp" => {
                if rest.is_empty() {
                    self.open_agent_picker(AgentPickerKind::Backend);
                } else {
                    self.switch_agent_backend(rest);
                }
            }
            "/sessions" | "/resume" => {
                self.refresh_agent_sessions();
                self.open_agent_picker(AgentPickerKind::Session);
            }
            "/tree" => self.request_agent_tree_snapshot(),
            "/system-prompt" | "/prompt" => self.request_agent_system_prompt(),
            "/goal" => {
                if rest.is_empty() {
                    self.open_agent_goal_modal();
                } else {
                    // 带参数直接作为内核 /goal 指令执行
                    self.send_raw_command_to_backend(trimmed);
                }
            }
            "/tools" if matches!(rest.to_ascii_lowercase().as_str(), "zh" | "en" | "cn" | "semantic") => {
                if let Some(style) = ToolLabelStyle::parse(rest) {
                    self.agent.prefs.tool_labels = style;
                    self.agent.prefs.save();
                    self.agent
                        .push_toast(format!("工具标签风格已切换：{}", style.label()), false);
                }
            }
            "/help" => {
                self.agent.transcript.push_notice(
                    "快捷键：Ctrl/Cmd+L 开关面板 · Ctrl/Cmd+K 内联编辑 · Shift+Enter 插话引导 · /connect 接入模型 · /tree 分支历史 · /goal 长程目标",
                    false,
                );
            }
            // `/compact` `/fork` `/tools` `/jev` `/codemode` `/skills` `/memory` `/reload` 及远端命令交由后端处理
            _ => self.send_raw_command_to_backend(trimmed),
        }
        self.request_redraw();
    }

    /// 直接把纯命令文本转发给当前会话所在后端执行。
    pub(crate) fn send_raw_command_to_backend(&mut self, command_text: &str) {
        self.ensure_agent_started();
        self.agent
            .transcript
            .push_user(command_text.to_string(), Vec::new());
        self.dispatch_agent_prompt(command_text.to_string(), command_text.to_string(), Vec::new());
    }

    /// 按指定后端别名（`builtin` / `agy` / `codex` / `claude` / 自定义命令）重启并切换主后端。
    pub(crate) fn switch_agent_backend(&mut self, spec: &str) {
        self.agent.parallel_sessions.clear();
        self.agent.transcript = winc_agent::Transcript::new();
        self.agent.markdown_cache.clear();
        self.agent.busy = false;
        self.agent.connecting = true;
        self.agent.permission = None;
        self.agent.elicitation = None;
        self.agent.changed_files.clear();
        self.agent.current_goal = None;

        let launch = self.agent_launch_config();
        let cwd = self.agent_cwd();
        self.ensure_agent_started();
        if let Some(host) = &mut self.agent.host {
            match host.start_backend(cwd, Some(spec), launch) {
                Ok((_, resolved)) => {
                    self.agent.agent_banner = resolved.label.clone();
                    self.agent
                        .push_toast(format!("已切换至 Agent 后端：{}", resolved.raw_cmd), false);
                }
                Err(err) => {
                    self.agent.connecting = false;
                    self.agent
                        .push_toast(format!("切换后端失败：{err}"), true);
                }
            }
        }
        self.request_redraw();
    }

    /// 切换模型：精确或模糊匹配当前配置选项，并写入内核。
    pub(crate) fn apply_agent_model_by_query(&mut self, query: &str) {
        let q = query.trim().to_ascii_lowercase();
        let found = self
            .agent
            .config_options
            .iter()
            .find(|c| c.id == "model" || c.category == "model")
            .and_then(|opt| {
                opt.options
                    .iter()
                    .find(|c| {
                        c.value.eq_ignore_ascii_case(&q)
                            || c.name.eq_ignore_ascii_case(&q)
                            || c.value.to_ascii_lowercase().contains(&q)
                            || c.name.to_ascii_lowercase().contains(&q)
                    })
                    .map(|c| (opt.id.clone(), c.value.clone()))
            });
        if let Some((config_id, val)) = found {
            self.apply_agent_config_option(&config_id, &val);
        } else {
            self.apply_agent_config_option("model", query.trim());
        }
    }

    /// 通用下发 `SetConfigOption` 并记录用户的思考等级偏好。
    pub(crate) fn apply_agent_config_option(&mut self, config_id: &str, value: &str) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        if config_id == "thought_level" {
            self.agent.preferred_thought_level = Some(value.to_string());
            self.agent.prefs.thought_level = Some(value.to_string());
            self.agent.prefs.save();
        }
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::SetConfigOption {
                session_id: sid,
                config_id: config_id.to_string(),
                value: value.to_string(),
            });
        }
    }

    /// 切换执行模式（`default` / `accept-edits` / `plan` / `yolo`）并持久化偏好。
    pub(crate) fn apply_agent_mode(&mut self, mode_id: &str) {
        self.agent.preferred_execution_mode = Some(mode_id.to_string());
        self.agent.prefs.execution_mode = Some(mode_id.to_string());
        self.agent.prefs.save();
        if let Some(sid) = self.agent.transcript.session_id.clone()
            && let Some(host) = &self.agent.host
        {
            host.send(AcpCommand::SetMode {
                session_id: sid,
                mode_id: mode_id.to_string(),
            });
        }
        self.agent.current_mode = mode_id.to_string();
        self.request_redraw();
    }

    /// 请求内置内核返回当前会话的完整系统提示词快照。
    pub(crate) fn request_agent_system_prompt(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            self.agent.push_toast("当前尚无活跃会话", true);
            return;
        };
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::InspectSystemPrompt { session_id: sid });
        }
    }

    /// 请求内置内核返回当前会话分支树快照。
    pub(crate) fn request_agent_tree_snapshot(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            self.agent.push_toast("当前尚无活跃会话", true);
            return;
        };
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::InspectSessionTree { session_id: sid });
        }
    }
}
