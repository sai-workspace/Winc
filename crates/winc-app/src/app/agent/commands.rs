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
            let (prompt_body, display_text) = self.build_prompt_and_display_with_attachments(trimmed);
            self.send_or_queue_agent_prompt(prompt_body, display_text, Vec::new());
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
            "/predict" => self.handle_agent_prediction_command(rest),
            "/width" if rest.is_empty() => self.open_agent_picker(AgentPickerKind::Width),
            "/width" => self.set_agent_width(rest),
            "/bg-tools" | "/bg" if rest.is_empty() => self.background_agent_tools(),
            "/bg-tools" | "/bg" => self.agent.push_toast("用法：/bg-tools，无需参数", true),
            "/model" => {
                if rest.is_empty() {
                    self.open_agent_model_picker();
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
            "/perm" | "/mode" => {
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
                    let mut sub_parts = rest.splitn(2, char::is_whitespace);
                    let first = sub_parts.next().unwrap_or("").to_ascii_lowercase();
                    let tail = sub_parts.next().unwrap_or("").trim();
                    if matches!(first.as_str(), "config" | "cfg" | "setup") {
                        self.handle_agent_acp_config_subcommand(tail);
                    } else {
                        self.switch_agent_backend(rest);
                    }
                }
            }
            "/acp-config" => self.handle_agent_acp_config_subcommand(rest),
            "/sessions" | "/resume" => {
                self.refresh_agent_sessions();
                self.open_agent_picker(AgentPickerKind::Session);
            }
            "/tree" => self.request_agent_tree_snapshot(),
            "/btw" => self.handle_agent_btw_command(rest),
            "/context" => self.open_agent_context_window(),
            "/stats" => self.open_agent_usage_stats(),
            "/system-prompt" => self.request_agent_system_prompt(),
            "/prompt-config" | "/prompt" => self.handle_agent_prompt_config_command(rest),
            "/codemode" | "/code-mode" => self.handle_agent_codemode_command(rest),
            "/web" | "/websearch" | "/web-search" => self.handle_agent_web_command(rest),
            "/bots" | "/bot" => {
                self.handle_agent_bot_command(rest);
            }
            "/inbox" | "/needs" | "/needs-you" => {
                self.open_agent_personal_hub(super::personal_panel::PersonalHubTab::Inbox);
            }
            "/schedule" | "/up-next" => {
                self.open_agent_personal_hub(super::personal_panel::PersonalHubTab::Schedule);
            }
            "/goal" => {
                if rest.is_empty() {
                    self.open_agent_goal_modal();
                } else {
                    // 带参数直接作为内核 /goal 指令执行
                    self.send_raw_command_to_backend(trimmed);
                }
            }
            "/skills" => {
                if rest.is_empty() {
                    self.open_agent_skills_modal();
                } else {
                    self.send_raw_command_to_backend(trimmed);
                }
            }
            "/memory" => {
                if rest.is_empty() || rest.eq_ignore_ascii_case("ui") {
                    self.open_agent_memory_modal();
                } else {
                    self.send_raw_command_to_backend(trimmed);
                }
            }
            "/jev" => {
                if rest.is_empty() {
                    self.open_agent_jev_modal();
                } else {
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
                    "快捷键：Ctrl/Cmd+L 开关面板 · Ctrl/Cmd+K 内联编辑 · Shift+Enter 插话引导 · /bg-tools 转后台 · /connect 接入模型 · /predict 输入预测（Tab 接受，Esc 收起） · /tree 分支历史 · /goal 长程目标",
                    false,
                );
            }
            // `/compact` `/fork` `/tools` `/jev` `/codemode` `/skills` `/memory` `/reload` 及远端命令交由后端处理
            _ => self.send_raw_command_to_backend(trimmed),
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【显示宽度】解析档位 raw 并更新共享偏好，保留其他终端最近写入的配置。
    pub(super) fn set_agent_width(&mut self, raw: &str) {
        let Some(width) = winc_agent::prefs::DisplayWidth::parse(raw) else {
            self.agent.push_toast("用法：/width 较窄、稍宽或铺满", true);
            return;
        };
        self.agent.prefs.display_width = width;
        if !cfg!(test) {
            let mut stored = winc_agent::AgentPrefs::load();
            stored.display_width = width;
            stored.save();
        }
        self.agent.push_toast(format!("显示宽度 · {}", width.label()), false);
        self.request_redraw();
    }

    /// 【Winc Agent】【工具移交】检查当前会话是否有可转后台的前台调用，供工具栏和命令共用。
    pub(crate) fn can_background_agent_tools(&self) -> bool {
        self.agent.background.has_backgroundable_tool()
            && self.active_agent_is_builtin()
            && self.agent.child_view.is_none()
            && self.agent.active_bot.is_none()
            && !self.agent.connecting
            && self.agent.transcript.session_id.is_some()
    }

    /// 【Winc Agent】【工具移交】向当前内置会话发送移交请求，保留草稿和消息队列，等待内核确认后更新工具状态。
    pub(crate) fn background_agent_tools(&mut self) {
        if !self.can_background_agent_tools() {
            self.agent.push_toast("当前会话没有可转后台的搜索或命令", false);
        } else if let Some(session_id) = self.agent.transcript.session_id.clone() {
            let command = AcpCommand::SetConfigOption {
                session_id,
                config_id: "__background_tool__".into(),
                value: String::new(),
            };
            if self.agent.host.as_ref().is_some_and(|host| host.send_to("builtin", command)) {
                self.agent.push_toast("已请求将当前搜索和命令转到后台", false);
            } else {
                self.agent.push_toast("内置会话未连接，无法转到后台", true);
            }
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
        self.switch_agent_backend_with_resume(spec, None, None);
    }

    /// 按指定后端别名切换至对应 ACP/内核标签页，并可选在建连后自动恢复目标历史会话（完整保留原有全部标签）。
    ///
    /// 参数:
    /// - `spec`: 目标后端别名或命令串
    /// - `resume_session_id`: 建连后需要恢复的历史会话 ID
    /// - `resume_cwd`: 恢复历史会话时优先传递的工作目录
    pub(crate) fn switch_agent_backend_with_resume(
        &mut self,
        spec: &str,
        resume_session_id: Option<String>,
        resume_cwd: Option<String>,
    ) {
        self.switch_agent_backend_tab(spec, resume_session_id, resume_cwd);
    }

    /// 根据命令参数切换唯一匹配的模型，有歧义时打开带查询词的列表。
    pub(crate) fn apply_agent_model_by_query(&mut self, query: &str) {
        let query = query.trim();
        let items = self.agent.config_options.iter()
            .find(|c| c.id == "model" || c.category == "model")
            .map(|opt| super::model_search::model_entries(opt, self.active_agent_backend_id() == "builtin"))
            .unwrap_or_default();
        if items.is_empty() {
            // 1. 兼容未公布模型清单的后端
            self.apply_model_value(query);
        } else if let Some(index) = super::model_search::unique(&items, query) {
            self.apply_model_value(&items[index].id);
        } else {
            self.open_agent_model_picker();
            if let Some(super::AgentModal::ModelPicker(picker)) = &mut self.agent.modal {
                picker.set_query(query);
            }
        }
    }

    /// 将完整模型 ID 下发至后端声明的模型配置项。
    pub(super) fn apply_model_value(&mut self, value: &str) {
        let key = self.agent.config_options.iter()
            .find(|c| c.id == "model" || c.category == "model")
            .map_or_else(|| "model".to_owned(), |c| c.id.clone());
        self.apply_agent_config_option(&key, value);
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
            host.send_to(&self.active_agent_backend_id(), AcpCommand::SetConfigOption {
                session_id: sid,
                config_id: config_id.to_string(),
                value: value.to_string(),
            });
        }
    }

    /// 请求内置内核返回当前会话的完整系统提示词快照；若会话尚在建连则登记就绪后自动拉起。
    pub(crate) fn request_agent_system_prompt(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            if self.agent.connecting {
                self.agent.pending_system_prompt_inspect = true;
                self.agent
                    .push_toast("正在初始化会话，就绪后自动打开系统提示词审查…", false);
            } else {
                self.agent.push_toast("当前尚无活跃会话", true);
            }
            self.request_redraw();
            return;
        };
        self.agent.pending_system_prompt_inspect = false;
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::InspectSystemPrompt { session_id: sid });
        }
    }

    /// 【Winc Agent】【设置页入口】在「设置 → AI」框架内嵌打开 API 供应商接入与 ACP 路由管理子页。
    pub(crate) fn open_agent_connect_from_settings(&mut self) {
        if self.settings.open {
            self.open_embedded_agent_route_hub();
            return;
        }
        if !self.agent.open {
            self.open_agent();
        }
        self.open_agent_route_hub();
    }

    /// 【Winc Agent】【设置页入口】在「设置 → AI」框架内嵌打开内置提示词配置子页（`/prompt-config`）。
    pub(crate) fn open_agent_prompt_config_from_settings(&mut self) {
        if self.settings.open {
            self.open_embedded_agent_prompt_config();
            return;
        }
        if !self.agent.open {
            self.open_agent();
        }
        self.open_agent_prompt_config_modal();
    }

    /// 【Winc Agent】【设置页入口】在「设置 → AI」框架内嵌打开 Code Mode 沙箱配置子页（`/codemode`）。
    pub(crate) fn open_agent_codemode_from_settings(&mut self) {
        if self.settings.open {
            self.open_embedded_agent_codemode();
            return;
        }
        if !self.agent.open {
            self.open_agent();
        }
        self.open_agent_codemode_modal();
    }

    /// 【Winc Agent】【设置页入口】在「设置 → AI」框架内嵌打开 Web 网络搜索配置子页（/web）。
    pub(crate) fn open_agent_web_from_settings(&mut self) {
        if self.settings.open {
            self.open_embedded_agent_web();
            return;
        }
        if !self.agent.open {
            self.open_agent();
        }
        self.open_agent_web_modal();
    }

    /// 【Winc Agent】【设置页入口】在「设置 → AI」框架内嵌打开当前会话系统提示词审查子页（`/system-prompt`）。
    pub(crate) fn open_agent_system_prompt_from_settings(&mut self) {
        if self.settings.open {
            self.open_embedded_agent_system_prompt();
            return;
        }
        if !self.agent.open {
            self.open_agent();
        }
        self.request_agent_system_prompt();
    }

    /// 【Winc Agent】【会话树】无参数，向当前会话所属后端请求分支快照，未连接时给出提示，无返回值。
    pub(crate) fn request_agent_tree_snapshot(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            self.agent.push_toast("当前尚无活跃会话", true);
            return;
        };
        let command = AcpCommand::InspectSessionTree { session_id: sid };
        if !self
            .agent
            .host
            .as_ref()
            .is_some_and(|host| host.send_to(&self.agent.active_backend, command))
        {
            self.agent
                .push_toast("当前会话未连接，无法查看会话树", true);
        }
    }
}

/// 【Winc Agent】【跨后端模式兼容】按目标后端实际声明的 `available` 模式列表解析兼容模式 ID，
/// 防止内置内核偏好（如 `yolo`）在切换至外部 ACP 后端时被原样下发并触发「未定义的模式」报错。
///
/// 参数:
/// - `available`: 目标后端当前上报的可用模式列表
/// - `desired`: 用户偏好或输入的模式标识
///
/// 返回:
/// - 目标后端支持的匹配模式 ID；若后端未声明任何兼容模式则返回 `None`（跳过下发）
pub(crate) fn resolve_compatible_mode(
    available: &[winc_agent::acp::ModeInfo],
    desired: &str,
) -> Option<String> {
    if available.is_empty() {
        return None;
    }
    let q = desired.trim();
    if q.is_empty() {
        return None;
    }
    // 1. 优先精确忽略大小写匹配
    if let Some(hit) = available.iter().find(|m| m.id.eq_ignore_ascii_case(q)) {
        return Some(hit.id.clone());
    }
    // 2. 按语义组映射（如 builtin `yolo` <-> Claude `bypassPermissions` / Codex `full-auto`）
    let group = canonical_mode_group(q)?;
    available
        .iter()
        .find(|m| canonical_mode_group(&m.id) == Some(group))
        .map(|m| m.id.clone())
}

/// 将各后端不同命名的执行模式归一化为四大语义分组。
pub(crate) fn canonical_mode_group(mode_id: &str) -> Option<&'static str> {
    let norm: String = mode_id
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match norm.as_str() {
        "yolo" | "full" | "fullauto" | "fullaccess" | "bypass" | "bypasspermissions"
        | "dontask" | "auto" | "unrestricted" => Some("yolo"),
        "acceptedits" | "autoedit" | "autoedits" | "edits" => Some("accept-edits"),
        "plan" | "readonly" | "architect" => Some("plan"),
        "default" | "ask" | "normal" | "suggest" | "standard" => Some("default"),
        _ => None,
    }
}

#[cfg(test)]
mod mode_compat_tests {
    use super::*;
    use winc_agent::acp::ModeInfo;

    fn mode(id: &str) -> ModeInfo {
        ModeInfo {
            id: id.into(),
            name: id.into(),
            description: String::new(),
        }
    }

    #[test]
    fn maps_yolo_safely_across_builtin_and_external_acp_backends() {
        let claude = vec![mode("default"), mode("acceptEdits"), mode("bypassPermissions")];
        assert_eq!(
            resolve_compatible_mode(&claude, "yolo").as_deref(),
            Some("bypassPermissions")
        );
        assert_eq!(
            resolve_compatible_mode(&claude, "accept-edits").as_deref(),
            Some("acceptEdits")
        );

        let restrictive = vec![mode("ask"), mode("plan")];
        assert_eq!(resolve_compatible_mode(&restrictive, "yolo"), None);
        assert_eq!(resolve_compatible_mode(&[], "yolo"), None);
    }
}
