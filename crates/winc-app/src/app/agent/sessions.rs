//! 多会话 / 并行线程槽位管理（仿 Codex Desktop 并行线程池状态、切换、新建、恢复与分叉）。

use std::collections::{HashSet, VecDeque};
use std::time::Instant;

use winc_agent::Transcript;
use winc_agent::acp::{
    AcpCommand, ConfigOption, ImagePayload, ModeInfo, ThreadGoal, ToolDiff,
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

/// 挂在后台并行会话池中的完整会话快照。
pub(crate) struct ThreadSlot {
    pub(crate) transcript: Transcript,
    pub(crate) busy: bool,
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
    pub(crate) changed_files: Vec<ToolDiff>,
    pub(crate) last_activity: Instant,
}

/// 用于左侧线程列表或下拉菜单渲染的轻量线程行摘要。
#[derive(Debug, Clone)]
pub(crate) struct ThreadListRow {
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

impl App {
    /// 将当前前台会话保存进后台并行槽位池（保留进行中的任务、审批和队列）。
    pub(crate) fn park_foreground_thread(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        let slot = ThreadSlot {
            transcript: std::mem::take(&mut self.agent.transcript),
            busy: self.agent.busy,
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
            changed_files: std::mem::take(&mut self.agent.changed_files),
            last_activity: Instant::now(),
        };
        self.agent.parallel_sessions.insert(sid, slot);
        self.agent.busy = false;
        self.agent.connecting = false;
    }

    /// 创建一个全新空会话线程（保留旧活跃会话在后台槽位继续运行）。
    pub(crate) fn new_agent_thread(&mut self) {
        self.ensure_agent_started();
        self.park_foreground_thread();
        self.agent.connecting = true;
        self.agent.pending_resume = None;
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
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::NewSession {
                cwd: self.agent_cwd(),
            });
        }
        self.focus = Focus::AgentComposer;
        self.request_redraw();
    }

    /// 切换或恢复指定 `session_id` 对应的对话线程（自动兼容跨 ACP / 内核切换）。
    pub(crate) fn switch_or_resume_agent_thread(&mut self, session_id: &str) {
        self.switch_or_resume_agent_thread_for_backend(session_id, None, None);
    }

    /// 切换或恢复指定后端与 `session_id` 对应的对话线程；若目标会话归属其他 ACP/内核则自动切换后端再恢复。
    ///
    /// 参数:
    /// - `session_id`: 目标会话 ID
    /// - `target_backend`: 可选目标后端标识（缺省时自动在多后端历史列表中检索）
    /// - `target_cwd`: 可选目标会话工作目录
    pub(crate) fn switch_or_resume_agent_thread_for_backend(
        &mut self,
        session_id: &str,
        target_backend: Option<&str>,
        target_cwd: Option<&str>,
    ) {
        let cur_backend = self.active_agent_backend_id();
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

        // 1. 命中的会话属于不同后端时，重启切换目标 ACP/内核并在建连完成后自动下发 LoadSession
        if resolved_backend != cur_backend {
            self.switch_agent_backend_with_resume(
                &resolved_backend,
                Some(session_id.to_owned()),
                resolved_cwd,
            );
            self.focus = Focus::AgentComposer;
            return;
        }

        if self.agent.transcript.session_id.as_deref() == Some(session_id) {
            self.focus = Focus::AgentComposer;
            return;
        }
        self.ensure_agent_started();
        self.park_foreground_thread();

        // 2. 已挂在后台并行池中的会话直接前台瞬切
        if let Some(slot) = self.agent.parallel_sessions.remove(session_id) {
            self.agent.transcript = slot.transcript;
            self.agent.busy = slot.busy;
            self.agent.background = slot.background;
            self.agent.subagents = slot.subagents;
            self.agent.todo_call_ids = slot.todo_call_ids;
            if !slot.config_options.is_empty() {
                self.agent.config_options = slot.config_options;
            }
            if !slot.modes.is_empty() {
                self.agent.modes = slot.modes;
            }
            self.agent.current_mode = slot.current_mode;
            self.agent.fallback_model_name = slot.fallback_model_name;
            self.agent.tier = slot.tier;
            self.agent.permission = slot.permission;
            self.agent.elicitation = slot.elicitation;
            self.agent.prompt_queue = slot.prompt_queue;
            self.agent.in_flight_prompts = slot.pending_prompts;
            self.agent.current_goal = slot.current_goal;
            self.agent.changed_files = slot.changed_files;
            self.agent.connecting = false;
            self.agent.auto_follow = true;
            self.agent.markdown_cache.clear();
            self.focus = Focus::AgentComposer;
            self.request_redraw();
            return;
        }

        // 3. 同后端历史会话：发送 LoadSession 从持久化文件恢复
        self.agent.connecting = true;
        self.agent.turn_started_at = Some(Instant::now());
        self.agent.pending_resume = Some(session_id.to_string());
        self.agent.pending_resume_cwd = resolved_cwd.clone();
        self.agent.transcript = Transcript::new();
        self.agent.markdown_cache.clear();
        let load_cwd = resolved_cwd.unwrap_or_else(|| self.agent_cwd());
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::LoadSession {
                session_id: session_id.to_string(),
                cwd: load_cwd,
            });
        }
        self.focus = Focus::AgentComposer;
        self.request_redraw();
    }

    /// 汇总全部后端的可用线程行（不受侧栏搜索框与后端筛选条约束，供 `/sessions` 浮层与侧栏过滤共享）。
    pub(crate) fn agent_all_thread_rows(&self) -> Vec<ThreadListRow> {
        let mut rows = Vec::new();
        let mut seen: HashSet<(String, String)> = HashSet::new();
        let active_backend = self.active_agent_backend_id();

        // 1. 当前激活的前台线程永远置顶
        if let Some(sid) = &self.agent.transcript.session_id {
            seen.insert((active_backend.clone(), sid.clone()));
            let status = if self.agent.permission.is_some() || self.agent.elicitation.is_some() {
                ThreadStatusKind::WaitingInput
            } else if self.agent.busy {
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
                .unwrap_or_else(|| "新对话".to_owned());
            let subtitle = self
                .agent
                .current_goal
                .as_ref()
                .map(|g| format!("Goal · {}", g.objective))
                .unwrap_or_else(|| self.current_agent_model_label());
            let cur_cwd = self.agent_cwd();
            rows.push(ThreadListRow {
                session_id: sid.clone(),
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

        // 2. 后台并行槽位（含等待审批或正在运行的线程）
        let mut slots: Vec<(&String, &ThreadSlot)> = self.agent.parallel_sessions.iter().collect();
        slots.sort_by_key(|a| std::cmp::Reverse(a.1.last_activity));
        for (sid, slot) in slots {
            seen.insert((active_backend.clone(), sid.clone()));
            let status = if slot.permission.is_some() || slot.elicitation.is_some() {
                ThreadStatusKind::WaitingInput
            } else if slot.busy {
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
                .unwrap_or_else(|| format!("未命名对话 · {}", tail_tag(sid)));
            let subtitle = slot
                .current_goal
                .as_ref()
                .map(|g| format!("Goal · {}", g.objective))
                .unwrap_or_else(|| "并行运行中 · 点击切换".into());
            let cur_cwd = self.agent_cwd();
            rows.push(ThreadListRow {
                session_id: sid.clone(),
                cwd: cur_cwd,
                title,
                subtitle,
                backend: active_backend.clone(),
                status,
                is_active: false,
                changed_count: slot.changed_files.len(),
                unread_activity: slot.permission.is_some() || slot.elicitation.is_some(),
            });
        }

        // 3. 来自多后端磁盘扫描与宿主上报的全部历史会话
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

    /// 返回当前已打开的前台及后台并行会话标签列表（供顶栏 Agent 多标签页条渲染与切换，不受侧栏搜索词过滤影响）。
    pub(crate) fn agent_open_tabs(&self) -> Vec<ThreadListRow> {
        let mut tabs = Vec::new();
        let cur_cwd = self.agent_cwd();
        let active_backend = self.active_agent_backend_id();
        if let Some(sid) = &self.agent.transcript.session_id {
            let status = if self.agent.permission.is_some() || self.agent.elicitation.is_some() {
                ThreadStatusKind::WaitingInput
            } else if self.agent.busy {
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
                .unwrap_or_else(|| "新对话".to_owned());
            tabs.push(ThreadListRow {
                session_id: sid.clone(),
                cwd: cur_cwd.clone(),
                title,
                subtitle: self.current_agent_model_label(),
                backend: active_backend.clone(),
                status,
                is_active: true,
                changed_count: self.agent.changed_files.len(),
                unread_activity: false,
            });
        }
        let mut slots: Vec<(&String, &ThreadSlot)> = self.agent.parallel_sessions.iter().collect();
        slots.sort_by_key(|a| std::cmp::Reverse(a.1.last_activity));
        for (sid, slot) in slots {
            let status = if slot.permission.is_some() || slot.elicitation.is_some() {
                ThreadStatusKind::WaitingInput
            } else if slot.busy {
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
                .unwrap_or_else(|| format!("未命名对话 · {}", tail_tag(sid)));
            tabs.push(ThreadListRow {
                session_id: sid.clone(),
                cwd: cur_cwd.clone(),
                title,
                subtitle: "并行运行中 · 点击切换".into(),
                backend: active_backend.clone(),
                status,
                is_active: false,
                changed_count: slot.changed_files.len(),
                unread_activity: slot.permission.is_some() || slot.elicitation.is_some(),
            });
        }
        if tabs.is_empty() {
            let title = self
                .agent
                .transcript
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or("新对话")
                .to_owned();
            let status = if self.agent.permission.is_some() || self.agent.elicitation.is_some() {
                ThreadStatusKind::WaitingInput
            } else if self.agent.busy {
                ThreadStatusKind::Running
            } else {
                ThreadStatusKind::ActiveIdle
            };
            tabs.push(ThreadListRow {
                session_id: self
                    .agent
                    .transcript
                    .session_id
                    .clone()
                    .unwrap_or_default(),
                cwd: cur_cwd,
                title,
                subtitle: self.current_agent_model_label(),
                backend: active_backend,
                status,
                is_active: true,
                changed_count: self.agent.changed_files.len(),
                unread_activity: false,
            });
        }
        tabs
    }

    /// 返回模型浮层顶部集成的内核与 ACP 后端切换标签元数据 `(spec_id, 短标签, 是否当前激活)`。
    pub(crate) fn agent_backend_tabs(&self) -> Vec<(&'static str, &'static str, bool)> {
        let cur = self
            .agent
            .host
            .as_ref()
            .map_or("builtin", |h| h.current_spec());
        let cur_label = winc_agent::acp::resolve_acp_spec(Some(cur), "builtin").label;
        [
            ("builtin", "内置"),
            ("agy", "AGY"),
            ("codex", "Codex"),
            ("claude", "Claude"),
        ]
        .into_iter()
        .map(|(id, short)| (id, short, id == cur_label))
        .collect()
    }

    /// 返回当前主后端的规范短标识（`builtin` / `agy` / `codex` / `claude` 等）。
    pub(crate) fn active_agent_backend_id(&self) -> String {
        let cur = self
            .agent
            .host
            .as_ref()
            .map_or("builtin", |h| h.current_spec());
        winc_agent::canonical_backend_id(cur)
    }

    /// 合并当前活跃后端上报列表与本机多后端磁盘历史会话。
    pub(crate) fn sync_multi_backend_sessions(&mut self) {
        let active_backend = self.active_agent_backend_id();
        let discovered =
            winc_agent::discover_all_backend_sessions(winc_agent::DEFAULT_MAX_SESSIONS_PER_BACKEND);
        self.agent.recent_sessions = winc_agent::merge_backend_sessions(
            &self.agent.host_recent_sessions,
            &active_backend,
            discovered,
        );
    }

    /// 刷新全部内核/ACP 的历史会话列表，并同步通知活跃后端上报最新会话。
    pub(crate) fn refresh_agent_sessions(&mut self) {
        self.sync_multi_backend_sessions();
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::ListSessions { cwd: None });
        }
    }

    /// 返回当前选中的模型简短展示名称。
    pub(crate) fn current_agent_model_label(&self) -> String {
        if let Some(opt) = self
            .agent
            .config_options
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
        if !self.agent.fallback_model_name.is_empty() {
            return self.agent.fallback_model_name.clone();
        }
        "未选择模型".into()
    }

    /// 返回当前选中的思考等级（Effort）简短名称。
    pub(crate) fn current_agent_effort_label(&self) -> Option<String> {
        self.agent
            .config_options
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

    /// 将一个真实提示词入队或直接派发给当前活跃线程（用于正常发送、斜杠指令与队列回放）。
    pub(crate) fn dispatch_agent_prompt(
        &mut self,
        text: String,
        display_text: String,
        images: Vec<ImagePayload>,
    ) {
        self.ensure_agent_started();
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            self.agent.prompt_queue.push_back(QueuedPrompt {
                text,
                display_text,
                images,
            });
            return;
        };

        let prompt_id = self.agent.next_prompt_id;
        self.agent.next_prompt_id += 1;
        let is_builtin = self
            .agent
            .host
            .as_ref()
            .is_some_and(winc_agent::AgentHost::is_builtin);
        if is_builtin && self.agent.busy {
            // 内置内核支持在上一回合运行中接收 steer 实时引导，不清空已有对话上下文
            let _ = display_text;
        }
        let was_busy = self.agent.busy;
        self.agent.busy = true;
        if !was_busy || self.agent.turn_started_at.is_none() {
            self.agent.turn_started_at = Some(Instant::now());
        }
        self.agent.in_flight_prompts.push_back(prompt_id);
        self.agent.auto_follow = true;
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::Prompt {
                prompt_id,
                session_id: sid,
                text,
                images,
            });
        }
        self.request_redraw();
    }

    /// 关闭指定线程列表行的会话（若为后台并行槽位则销毁槽位，若为活跃会话则切换或开启新会话）。
    pub(crate) fn close_agent_thread_at_row(&mut self, row_idx: usize) {
        let rows = self.agent_thread_rows();
        let Some(row) = rows.get(row_idx) else {
            return;
        };
        let sid = row.session_id.clone();
        if self.agent.parallel_sessions.remove(&sid).is_some() {
            self.request_redraw();
            return;
        }
        if self.agent.transcript.session_id.as_deref() == Some(sid.as_str()) {
            if let Some(other_sid) = self.agent.parallel_sessions.keys().next().cloned() {
                if let Some(slot) = self.agent.parallel_sessions.remove(&other_sid) {
                    self.agent.transcript = slot.transcript;
                    self.agent.busy = slot.busy;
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
                    self.agent.changed_files = slot.changed_files;
                    self.agent.markdown_cache.clear();
                }
            } else {
                self.new_agent_thread();
            }
        }
        self.request_redraw();
    }
}

/// 抽取会话 ID 尾部 4 位特征短码，避免同一前缀的未命名历史会话在列表中全部同名。
fn tail_tag(sid: &str) -> String {
    let clean: String = sid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let len = clean.len();
    if len <= 4 {
        clean
    } else {
        clean[len - 4..].to_owned()
    }
}
