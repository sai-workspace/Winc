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
    pub(crate) title: String,
    pub(crate) subtitle: String,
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

    /// 切换或恢复指定 `session_id` 对应的对话线程。
    pub(crate) fn switch_or_resume_agent_thread(&mut self, session_id: &str) {
        if self.agent.transcript.session_id.as_deref() == Some(session_id) {
            self.focus = Focus::AgentComposer;
            return;
        }
        self.ensure_agent_started();
        self.park_foreground_thread();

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

        // 未在后台池中的历史会话：发送 LoadSession 从 JSONL 恢复
        self.agent.connecting = true;
        self.agent.pending_resume = Some(session_id.to_string());
        self.agent.transcript = Transcript::new();
        self.agent.markdown_cache.clear();
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::LoadSession {
                session_id: session_id.to_string(),
                cwd: self.agent_cwd(),
            });
        }
        self.focus = Focus::AgentComposer;
        self.request_redraw();
    }

    /// 汇总当前窗口可用的所有线程行（前台 + 后台并行槽 + 最近历史会话），供侧栏与线程下拉栏显示。
    pub(crate) fn agent_thread_rows(&self) -> Vec<ThreadListRow> {
        let mut rows = Vec::new();
        let mut seen = HashSet::new();

        // 1. 当前激活的前台线程永远置顶
        if let Some(sid) = &self.agent.transcript.session_id {
            seen.insert(sid.clone());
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
            rows.push(ThreadListRow {
                session_id: sid.clone(),
                title,
                subtitle,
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
            seen.insert(sid.clone());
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
            rows.push(ThreadListRow {
                session_id: sid.clone(),
                title,
                subtitle,
                status,
                is_active: false,
                changed_count: slot.changed_files.len(),
                unread_activity: slot.permission.is_some() || slot.elicitation.is_some(),
            });
        }

        // 3. 来自磁盘的历史会话列表
        for summary in &self.agent.recent_sessions {
            if seen.contains(&summary.session_id) {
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
                title,
                subtitle,
                status: ThreadStatusKind::Inactive,
                is_active: false,
                changed_count: 0,
                unread_activity: false,
            });
        }

        let filter = self.agent.sidebar_filter.text().trim().to_ascii_lowercase();
        if !filter.is_empty() {
            rows.retain(|r| {
                r.title.to_ascii_lowercase().contains(&filter)
                    || r.subtitle.to_ascii_lowercase().contains(&filter)
                    || r.session_id.to_ascii_lowercase().contains(&filter)
            });
        }
        rows
    }

    /// 刷新后台历史会话列表。
    pub(crate) fn refresh_agent_sessions(&self) {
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
        self.agent.busy = true;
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
