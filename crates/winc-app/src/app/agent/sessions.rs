//! 【Winc Agent】【多会话槽位与跨内核线程聚合】定义并行标签槽位 [`ThreadSlot`]、
//! 侧栏/顶栏共享行摘要 [`ThreadListRow`]、多内核历史会话合并与提示词派发。

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use winc_agent::Transcript;
use winc_agent::acp::{
    AcpCommand, ConfigOption, ImagePayload, ModeInfo, SessionSummary, SlashCommandInfo,
    SystemPromptSnapshot, ThreadGoal, ToolDiff, TurnUsage,
};
use winc_agent::background::BackgroundTracker;
use winc_agent::subagent::Tracker as SubagentTracker;

use super::modals::{ElicitationModalState, PermissionModalState};
use super::{App, QueuedPrompt};
use crate::app::Focus;

/// 并行会话线程的状态枚举（对应侧栏/顶栏徽标指示器）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThreadStatusKind {
    /// 正在等待人工权限审批或提问回答。
    WaitingInput,
    /// 模型推理或工具调用运行中。
    Running,
    /// 已载入后台槽位，当前处于空闲待命状态。
    ActiveIdle,
    /// 仅保存在历史会话文件列表中，尚未激活加载。
    Inactive,
}

/// 挂在后台并行会话池中的完整单标签会话快照（各标签独立绑定自身 ACP/内核与工作区）。
pub(crate) struct ThreadSlot {
    /// 该标签所属后端规范短标识（`builtin` / `agy` / `codex` / `claude` 等）。
    pub(crate) backend: String,
    /// 该标签完整的后端启动规格串。
    pub(crate) backend_spec: String,
    /// 该标签后端名称与版本横幅。
    pub(crate) backend_banner: String,
    /// 该标签绑定的工作目录路径。
    pub(crate) cwd: String,
    /// 该标签独立的工作区覆盖目录。
    pub(crate) workspace_override: Option<PathBuf>,
    pub(crate) transcript: Transcript,
    pub(crate) busy: bool,
    pub(crate) connecting: bool,
    pub(crate) pending_resume: Option<String>,
    pub(crate) pending_resume_cwd: Option<String>,
    pub(crate) turn_started_at: Option<Instant>,
    pub(crate) available_commands: Vec<SlashCommandInfo>,
    pub(crate) background: BackgroundTracker,
    pub(crate) subagents: SubagentTracker,
    pub(crate) todo_call_ids: HashSet<String>,
    pub(crate) config_options: Vec<ConfigOption>,
    pub(crate) modes: Vec<ModeInfo>,
    pub(crate) current_mode: String,
    pub(crate) fallback_model_name: String,
    pub(crate) tier: Option<String>,
    pub(crate) permission: Option<PermissionModalState>,
    pub(crate) elicitation: Option<ElicitationModalState>,
    pub(crate) prompt_queue: VecDeque<QueuedPrompt>,
    pub(crate) pending_prompts: VecDeque<u64>,
    pub(crate) current_goal: Option<ThreadGoal>,
    pub(crate) async_turn_last_event: Option<Instant>,
    pub(crate) async_turn_saw_usage: bool,
    pub(crate) changed_files: Vec<ToolDiff>,
    pub(crate) context_history: Vec<u64>,
    pub(crate) context_requests: u32,
    pub(crate) last_turn_usage: Option<TurnUsage>,
    pub(crate) last_system_prompt: Option<SystemPromptSnapshot>,
    pub(crate) last_activity: Instant,
}

impl ThreadSlot {
    /// 返回该后台标签槽位独立绑定的工作区目录；仅在槽位自身未记录目录时回退至默认目录 `fallback`。
    ///
    /// 参数:
    /// - `fallback`: 编辑器默认工作区目录（不得使用其他前台标签的覆盖目录）
    ///
    /// 返回:
    /// - 该标签槽位的有效工作区路径字符串
    pub(crate) fn effective_cwd(&self, fallback: &str) -> String {
        if let Some(ov) = &self.workspace_override
            && !ov.as_os_str().is_empty()
        {
            return ov.to_string_lossy().into_owned();
        }
        if !self.cwd.trim().is_empty() {
            return self.cwd.clone();
        }
        fallback.to_owned()
    }

    /// 组装该槽位自身模型与思考深度的展示名称（用于后台回合结束底栏与标签副标题）。
    pub(crate) fn turn_done_model_label(&self) -> String {
        let mut label = model_label_from_options(&self.config_options, &self.fallback_model_name);
        if let Some(effort) = effort_label_from_options(&self.config_options)
            && !effort.trim().is_empty()
        {
            label.push_str(&format!(" ({effort})"));
        }
        label
    }

    /// 构造用于测试的轻量并行标签槽位。
    #[cfg(test)]
    pub(crate) fn for_test(backend: &str, transcript: Transcript, busy: bool) -> Self {
        let canonical = winc_agent::canonical_backend_id(backend);
        Self {
            backend: canonical.clone(),
            backend_spec: canonical.clone(),
            backend_banner: canonical,
            cwd: String::new(),
            workspace_override: None,
            transcript,
            busy,
            connecting: false,
            pending_resume: None,
            pending_resume_cwd: None,
            turn_started_at: None,
            available_commands: Vec::new(),
            background: BackgroundTracker::default(),
            subagents: SubagentTracker::default(),
            todo_call_ids: HashSet::new(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: "default".into(),
            fallback_model_name: String::new(),
            tier: None,
            permission: None,
            elicitation: None,
            prompt_queue: VecDeque::new(),
            pending_prompts: VecDeque::new(),
            current_goal: None,
            async_turn_last_event: None,
            async_turn_saw_usage: false,
            changed_files: Vec::new(),
            context_history: Vec::new(),
            context_requests: 0,
            last_turn_usage: None,
            last_system_prompt: None,
            last_activity: Instant::now(),
        }
    }
}

/// 用于左侧线程列表、顶栏多标签条或下拉菜单渲染的轻量线程行摘要。
#[derive(Debug, Clone)]
pub(crate) struct ThreadListRow {
    /// 若该行对应一个已打开的前台/后台标签，则携带其稳定 `tab_key`；磁盘历史会话为 `None`。
    pub(crate) tab_key: Option<String>,
    pub(crate) session_id: String,
    pub(crate) cwd: String,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    /// 所属后端规范标识（`builtin` / `agy` / `codex` / `claude` 等）。
    pub(crate) backend: String,
    pub(crate) status: ThreadStatusKind,
    pub(crate) is_active: bool,
    pub(crate) changed_count: usize,
    pub(crate) unread_activity: bool,
}

/// 模型浮层顶部「本地供应商 | 动态 ACP 后端」运行时路由标签元数据。
#[derive(Debug, Clone)]
pub(crate) struct AgentRouteTab {
    pub(crate) spec_id: String,
    pub(crate) label: String,
    pub(crate) is_local_provider: bool,
    pub(crate) active: bool,
    pub(crate) available: bool,
}

impl App {
    /// 切换或恢复指定 `session_id` 对应的对话线程（自动兼容跨 ACP / 内核无损多标签切换）。
    ///
    /// 参数:
    /// - `session_id`: 目标会话 ID
    pub(crate) fn switch_or_resume_agent_thread(&mut self, session_id: &str) {
        self.switch_or_resume_agent_thread_for_backend(session_id, None, None);
    }

    /// 切换或恢复指定后端与 `session_id` 对应的对话线程；若目标会话归属其他 ACP/内核，
    /// 会在保留全部已有标签的前提下直接切换或开启目标内核标签并恢复会话。
    ///
    /// 参数:
    /// - `session_id`: 目标会话 ID
    /// - `target_backend`: 可选目标后端标识（缺省时自动在并行槽位与多后端历史列表中检索）
    /// - `target_cwd`: 可选目标会话工作目录
    pub(crate) fn switch_or_resume_agent_thread_for_backend(
        &mut self,
        session_id: &str,
        target_backend: Option<&str>,
        target_cwd: Option<&str>,
    ) {
        let cur_backend = self.active_agent_backend_id();
        // 1. 优先在已打开的后台并行槽位中按 (backend, session_id) 精确检索
        let parked_match = self.agent.parallel_sessions.iter().find(|(_, slot)| {
            let slot_b = winc_agent::canonical_backend_id(&slot.backend);
            let sid_ok = slot.transcript.session_id.as_deref() == Some(session_id)
                || slot.pending_resume.as_deref() == Some(session_id);
            sid_ok
                && target_backend
                    .is_none_or(|want| slot_b == winc_agent::canonical_backend_id(want))
        });
        if let Some((tab_key, _)) = parked_match {
            let key = tab_key.clone();
            self.activate_agent_tab_by_key(&key);
            return;
        }

        // 2. 在多后端历史清单中解析规范后端与工作目录
        let summary_match = self
            .agent
            .recent_sessions
            .iter()
            .find(|s| {
                s.session_id == session_id
                    && target_backend.is_none_or(|b| {
                        winc_agent::canonical_backend_id(&s.backend)
                            == winc_agent::canonical_backend_id(b)
                    })
            })
            .cloned();
        let resolved_backend = target_backend
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(winc_agent::canonical_backend_id)
            .or_else(|| {
                summary_match
                    .as_ref()
                    .map(|s| s.backend.trim())
                    .filter(|s| !s.is_empty())
                    .map(winc_agent::canonical_backend_id)
            })
            .unwrap_or_else(|| cur_backend.clone());
        let resolved_cwd = target_cwd
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| {
                summary_match
                    .as_ref()
                    .map(|s| s.cwd.trim())
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
            });

        // 3. 若当前前台已是目标会话则直接聚焦输入器
        if resolved_backend == cur_backend
            && self.agent.transcript.session_id.as_deref() == Some(session_id)
        {
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.request_redraw();
            return;
        }

        // 4. 统一通过多内核标签管理器在新标签中恢复该会话（不丢失原标签）
        self.switch_agent_backend_tab(
            &resolved_backend,
            Some(session_id.to_owned()),
            resolved_cwd,
        );
    }

    /// 汇总全部后端的可用线程行（不受侧栏搜索框与后端筛选条约束，供 `/sessions` 浮层与侧栏过滤共享）。
    pub(crate) fn agent_all_thread_rows(&self) -> Vec<ThreadListRow> {
        let mut rows = Vec::new();
        let mut seen: HashSet<(String, String)> = HashSet::new();
        let active_backend = self.active_agent_backend_id();

        // 1. 当前激活的前台线程永远置顶（包含尚在建连/尚未分配 session_id 的跨内核活跃标签）
        if self.foreground_tab_has_state() || !self.agent.parallel_sessions.is_empty() {
            let sid = self
                .agent
                .transcript
                .session_id
                .clone()
                .unwrap_or_default();
            if !sid.is_empty() {
                seen.insert((active_backend.clone(), sid.clone()));
            }
            let status = if self.agent.permission.is_some() || self.agent.elicitation.is_some() {
                ThreadStatusKind::WaitingInput
            } else if self.agent.busy || self.agent.async_turn_last_event.is_some() {
                ThreadStatusKind::Running
            } else {
                ThreadStatusKind::ActiveIdle
            };
            let title = self
                .agent
                .transcript
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    if self.agent.connecting && sid.is_empty() {
                        format!(
                            "{} · 连接中",
                            winc_agent::backend_display_badge(&active_backend)
                        )
                    } else {
                        "新对话".to_owned()
                    }
                });
            let subtitle = self.current_agent_model_label();
            let cur_cwd = self.agent_cwd();
            rows.push(ThreadListRow {
                tab_key: Some(self.agent.active_tab_key.clone()),
                session_id: sid,
                cwd: cur_cwd,
                title,
                subtitle,
                backend: active_backend.clone(),
                status,
                is_active: true,
                changed_count: self.agent.changed_files.len(),
                unread_activity: false,
            });
        }

        // 2. 全部后台并行槽位（含不同 ACP/内核会话、等待审批或正在运行的线程）
        let mut slots: Vec<(&String, &ThreadSlot)> = self.agent.parallel_sessions.iter().collect();
        slots.sort_by(|a, b| {
            b.1.last_activity
                .cmp(&a.1.last_activity)
                .then_with(|| a.0.cmp(b.0))
        });
        let fallback_cwd = self.default_agent_cwd();
        for (tab_key, slot) in slots {
            let slot_backend = winc_agent::canonical_backend_id(&slot.backend);
            let sid = slot.transcript.session_id.clone().unwrap_or_default();
            if !sid.is_empty() {
                seen.insert((slot_backend.clone(), sid.clone()));
            }
            let status = if slot.permission.is_some() || slot.elicitation.is_some() {
                ThreadStatusKind::WaitingInput
            } else if slot.busy || slot.async_turn_last_event.is_some() {
                ThreadStatusKind::Running
            } else {
                ThreadStatusKind::ActiveIdle
            };
            let title = slot
                .transcript
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| {
                    if !sid.is_empty() {
                        format!("未命名对话 · {}", tail_tag(&sid))
                    } else {
                        format!(
                            "{} · 连接中",
                            winc_agent::backend_display_badge(&slot_backend)
                        )
                    }
                });
            let subtitle = {
                let lbl = slot.turn_done_model_label();
                if lbl == "未选择模型" {
                    "并行标签 · 点击切换".into()
                } else {
                    lbl
                }
            };
            let cwd = slot.effective_cwd(&fallback_cwd);
            rows.push(ThreadListRow {
                tab_key: Some(tab_key.clone()),
                session_id: sid,
                cwd,
                title,
                subtitle,
                backend: slot_backend,
                status,
                is_active: false,
                changed_count: slot.changed_files.len(),
                unread_activity: slot.permission.is_some() || slot.elicitation.is_some(),
            });
        }

        // 3. 来自多后端磁盘扫描与各在线宿主上报的全部历史会话
        for summary in &self.agent.recent_sessions {
            let backend = if summary.backend.trim().is_empty() {
                active_backend.clone()
            } else {
                winc_agent::canonical_backend_id(&summary.backend)
            };
            if !seen.insert((backend.clone(), summary.session_id.clone())) {
                continue;
            }
            let title = if summary.title.trim().is_empty() {
                format!("未命名对话 · {}", tail_tag(&summary.session_id))
            } else {
                summary.title.clone()
            };
            let subtitle = if summary.updated_at.trim().is_empty() {
                summary.cwd.clone()
            } else {
                summary.updated_at.clone()
            };
            rows.push(ThreadListRow {
                tab_key: None,
                session_id: summary.session_id.clone(),
                cwd: summary.cwd.clone(),
                title,
                subtitle,
                backend,
                status: ThreadStatusKind::Inactive,
                is_active: false,
                changed_count: 0,
                unread_activity: false,
            });
        }
        rows
    }

    /// 汇总当前侧栏展示的线程行（按后端筛选条与搜索关键字联合过滤）。
    pub(crate) fn agent_thread_rows(&self) -> Vec<ThreadListRow> {
        let mut rows = self.agent_all_thread_rows();
        if let Some(target) = self.agent.sidebar_backend_filter.as_deref() {
            let wanted = winc_agent::canonical_backend_id(target);
            rows.retain(|r| r.backend == wanted);
        }
        let filter = self.agent.sidebar_filter.text().trim().to_ascii_lowercase();
        if !filter.is_empty() {
            rows.retain(|r| {
                let badge = winc_agent::backend_display_badge(&r.backend).to_ascii_lowercase();
                r.title.to_ascii_lowercase().contains(&filter)
                    || r.subtitle.to_ascii_lowercase().contains(&filter)
                    || r.session_id.to_ascii_lowercase().contains(&filter)
                    || r.backend.to_ascii_lowercase().contains(&filter)
                    || badge.contains(&filter)
            });
        }
        rows
    }

    /// 返回模型浮层顶部动态路由标签（首项为「本地供应商」内核，其后为配置或检测到的 ACP 后端）。
    pub(crate) fn agent_route_tabs(&self) -> Vec<AgentRouteTab> {
        let cfg = if cfg!(test) {
            winc_agent::acp::AcpConfig::default()
        } else {
            let path = self.agent_models_path();
            winc_agent::kernel::config_store::load_acp_config(path.as_deref())
        };
        self.agent_route_tabs_from_config(&cfg)
    }

    /// 按给定共享 `AcpConfig` 构造「本地供应商 | ACP 后端」运行时路由标签列表。
    ///
    /// 参数:
    /// - `cfg`: 共享 ACP 配置快照
    ///
    /// 返回:
    /// - 供模型浮层顶部路由条展示的 [`AgentRouteTab`] 列表
    pub(crate) fn agent_route_tabs_from_config(
        &self,
        cfg: &winc_agent::acp::AcpConfig,
    ) -> Vec<AgentRouteTab> {
        let cur_label = self.active_agent_backend_id();
        let mut tabs = Vec::with_capacity(8);

        // 1. 首项始终为「本地供应商」路由（builtin sai-kernel）
        tabs.push(AgentRouteTab {
            spec_id: "builtin".into(),
            label: "本地供应商".into(),
            is_local_provider: true,
            active: cur_label == "builtin",
            available: true,
        });

        // 2. 随后动态展开 ACP 后端：优先展示当前激活项、用户自定义/覆盖项，再按序附加内置预设
        let mut backends = cfg.effective_backends();
        backends.sort_by_key(|b| {
            if b.id == cur_label {
                0
            } else if b.is_customized && !b.is_builtin_preset {
                1
            } else if b.is_customized {
                2
            } else if b.available {
                3
            } else {
                4
            }
        });
        for row in backends {
            let short = if row.is_builtin_preset {
                winc_agent::backend_display_badge(&row.id)
            } else if !row.label.trim().is_empty() && row.label.chars().count() <= 10 {
                row.label.clone()
            } else {
                row.id.clone()
            };
            tabs.push(AgentRouteTab {
                spec_id: row.id.clone(),
                label: short,
                is_local_provider: false,
                active: row.id == cur_label,
                available: row.available || row.is_customized,
            });
        }
        tabs
    }

    /// 合并所有在线后端上报列表与本机多后端磁盘历史会话。
    pub(crate) fn sync_multi_backend_sessions(&mut self) {
        let active_backend = self.active_agent_backend_id();
        let mut merged = winc_agent::discover_all_backend_sessions(
            winc_agent::DEFAULT_MAX_SESSIONS_PER_BACKEND,
        );
        // 1. 叠加每个在线后端实时上报的会话列表（保留各自真实后端标识）
        let mut backends: Vec<String> = self
            .agent
            .host_sessions_by_backend
            .keys()
            .cloned()
            .collect();
        backends.sort();
        for backend_id in backends {
            if let Some(list) = self.agent.host_sessions_by_backend.get(&backend_id) {
                merged = winc_agent::merge_backend_sessions(list, &backend_id, merged);
            }
        }
        // 2. 若当前后端尚未上报，仍保留磁盘多后端发现全集
        if self.agent.host_sessions_by_backend.is_empty() {
            let empty: [SessionSummary; 0] = [];
            merged = winc_agent::merge_backend_sessions(&empty, &active_backend, merged);
        }
        self.agent.recent_sessions = merged;
    }

    /// 刷新全部内核/ACP 的历史会话列表，并同步通知所有已完成握手的在线后端上报最新会话。
    pub(crate) fn refresh_agent_sessions(&mut self) {
        self.sync_multi_backend_sessions();
        if let Some(host) = &self.agent.host {
            let mut queried = false;
            for backend in &self.agent.initialized_backends {
                if host.send_to(backend, AcpCommand::ListSessions { cwd: None }) {
                    queried = true;
                }
            }
            if !queried {
                host.send(AcpCommand::ListSessions { cwd: None });
            }
        }
    }

    /// 返回当前选中的模型原始标识（优先 `config_options` 中 `model` 项的 `current_value`，供图标与路由识别）。
    pub(crate) fn current_agent_model_raw_id(&self) -> String {
        if let Some(opt) = self
            .agent
            .config_options
            .iter()
            .find(|c| c.id == "model" || c.category == "model")
            && !opt.current_value.trim().is_empty()
        {
            return opt.current_value.trim().to_owned();
        }
        self.agent.fallback_model_name.trim().to_owned()
    }

    /// 返回当前选中的模型简短展示名称。
    pub(crate) fn current_agent_model_label(&self) -> String {
        model_label_from_options(&self.agent.config_options, &self.agent.fallback_model_name)
    }

    /// 返回输入台底部模型按钮的路由化展示标签：处于外部 ACP 后端时附加后端路由前缀。
    pub(crate) fn current_agent_composer_model_label(&self) -> String {
        let model = self.current_agent_model_label();
        let backend = self.active_agent_backend_id();
        if backend == "builtin" {
            return model;
        }
        let badge = winc_agent::backend_display_badge(&backend);
        if model.eq_ignore_ascii_case(&badge)
            || model
                .to_ascii_lowercase()
                .starts_with(&format!("{} ", badge.to_ascii_lowercase()))
            || model
                .to_ascii_lowercase()
                .starts_with(&format!("{}·", badge.to_ascii_lowercase()))
        {
            model
        } else {
            format!("{badge} · {model}")
        }
    }

    /// 返回当前选中的思考等级（Effort）简短名称。
    pub(crate) fn current_agent_effort_label(&self) -> Option<String> {
        effort_label_from_options(&self.agent.config_options)
    }

    /// 组装回合结束底栏展示的「模型名 (思考深度)」标签（如 `Gemini 4 Neon (Extra)`）。
    pub(crate) fn turn_done_model_label(&self) -> String {
        let mut label = self.current_agent_model_label();
        if let Some(effort) = self.current_agent_effort_label()
            && !effort.trim().is_empty()
        {
            label.push_str(&format!(" ({effort})"));
        }
        label
    }

    /// 将一个真实提示词入队或直接派发给当前活跃线程（用于正常发送、斜杠指令与队列回放）。
    ///
    /// 参数:
    /// - `text`: 实际发送给模型的提示词文本
    /// - `display_text`: 界面气泡展示的原始用户输入
    /// - `images`: 随消息附带的图片载荷列表
    pub(crate) fn dispatch_agent_prompt(
        &mut self,
        text: String,
        display_text: String,
        images: Vec<ImagePayload>,
    ) {
        self.dispatch_agent_prompt_with_chips(text, display_text, images, Vec::new());
    }

    /// 携带用户气泡 `ImageChip` 派发提示词（若会话尚未就绪则保留芯片入队待建连后补发）。
    pub(crate) fn dispatch_agent_prompt_with_chips(
        &mut self,
        text: String,
        display_text: String,
        images: Vec<ImagePayload>,
        image_chips: Vec<winc_agent::transcript::ImageChip>,
    ) {
        self.ensure_agent_started();
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            self.agent.prompt_queue.push_back(QueuedPrompt {
                text,
                display_text,
                images,
                image_chips,
                pushed_to_transcript: true,
            });
            return;
        };

        let prompt_id = self.agent.next_prompt_id;
        self.agent.next_prompt_id += 1;
        if self.active_agent_is_builtin() && self.agent.busy {
            // 内置内核支持在上一回合运行中接收 steer 实时引导，不清空已有对话上下文
            let _ = display_text;
        }
        let was_busy = self.agent.busy;
        self.agent.busy = true;
        self.agent.async_turn_last_event = None;
        self.agent.async_turn_saw_usage = false;
        if !was_busy || self.agent.turn_started_at.is_none() {
            self.agent.turn_started_at = Some(Instant::now());
            self.agent.transcript.begin_turn();
        }
        self.agent.in_flight_prompts.push_back(prompt_id);
        self.agent.auto_follow = true;
        let backend = self.active_agent_backend_id();
        if let Some(host) = &self.agent.host {
            let _ = host.send_to(
                &backend,
                AcpCommand::Prompt {
                    prompt_id,
                    session_id: sid,
                    text,
                    images,
                },
            );
        }
        self.request_redraw();
    }

    /// 关闭指定线程列表行的会话（若为已打开标签则精确按 `tab_key` 关闭并切换至相邻标签）。
    ///
    /// 参数:
    /// - `row_idx`: 侧栏当前可见线程行下标
    pub(crate) fn close_agent_thread_at_row(&mut self, row_idx: usize) {
        let rows = self.agent_thread_rows();
        let Some(row) = rows.get(row_idx) else {
            return;
        };
        if let Some(key) = row.tab_key.clone() {
            self.close_agent_tab_by_key(&key);
            return;
        }
        if let Some(key) = self.find_parked_tab_key_by_session(&row.backend, &row.session_id) {
            self.close_agent_tab_by_key(&key);
        }
    }
}

/// 从给定 `config_options` 与兜底名称解析当前选中的模型展示标签。
fn model_label_from_options(options: &[ConfigOption], fallback: &str) -> String {
    if let Some(opt) = options
        .iter()
        .find(|c| c.id == "model" || c.category == "model")
    {
        if let Some(choice) = opt.options.iter().find(|o| o.value == opt.current_value) {
            return choice.name.clone();
        }
        if !opt.current_value.is_empty() {
            return opt.current_value.clone();
        }
    }
    if !fallback.is_empty() {
        return fallback.to_owned();
    }
    "未选择模型".into()
}

/// 从给定 `config_options` 解析当前选中的思考深度标签。
fn effort_label_from_options(options: &[ConfigOption]) -> Option<String> {
    options
        .iter()
        .find(|c| c.id == "thought_level" || c.category == "thought_level")
        .and_then(|opt| {
            opt.options
                .iter()
                .find(|o| o.value == opt.current_value)
                .map(|c| c.name.clone())
                .or_else(|| (!opt.current_value.is_empty()).then(|| opt.current_value.clone()))
        })
}

/// 抽取会话 ID 尾部 4 位特征短码，避免同一前缀的未命名历史会话在列表中全部同名。
pub(crate) fn tail_tag(sid: &str) -> String {
    let clean: String = sid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let len = clean.len();
    if len <= 4 {
        clean
    } else {
        clean[len - 4..].to_owned()
    }
}
