//! 【Winc Agent】【异步续答回合生命周期与静默收尾】负责追踪 `/goal` 自动续跑与后台任务唤醒等
//! `prompt_id == 0` 内部回合的流式活动，并在静默超时且无前台工具/交互弹窗阻塞时自动结算
//! `transcript.finish_turn(...)`，使最终回复前的工作过程（含 Code Mode `exec`/`wait` 与嵌套工具）
//! 及时收起至 `worked Xs` 折叠条。

use std::time::{Duration, Instant};

use winc_agent::transcript::{Entry, EntryKind};

use super::App;
use super::sessions::ThreadSlot;

/// 根据是否已收到最新模型 `Usage` 及时间线末尾条目类型，计算异步续答回合的静默收尾时长。
///
/// 参数:
/// - `saw_usage`: 当前异步续答步是否已收到模型 `Usage` 事件
/// - `entries`: 当前会话时间线条目切片
///
/// 返回:
/// - 静默等待阈值（收到 `Usage` 后 500ms 快速收尾；工具或思考刚结束等待模型 TTFT 时放宽至 15s）
pub(crate) fn async_turn_idle_limit(saw_usage: bool, entries: &[Entry]) -> Duration {
    if saw_usage {
        return Duration::from_millis(500);
    }
    // 1. 工具刚返回终态、停留在思考块或刚启动新一轮 Goal 续跑且未收到新一轮 Usage，放宽兜底窗口防中途误切
    let waiting_post_tool_llm = entries.last().is_some_and(|e| {
        matches!(
            e.kind,
            EntryKind::Tool { .. } | EntryKind::Thought { .. } | EntryKind::GoalTurn { .. }
        )
    });
    if waiting_post_tool_llm {
        Duration::from_secs(15)
    } else {
        Duration::from_millis(1500)
    }
}

/// 判断工具状态字符串是否表示已完结的终态。
///
/// 参数:
/// - `status`: ACP 工具状态文本
///
/// 返回:
/// - 处于完成、失败、取消等终态时返回 `true`
pub(crate) fn is_terminal_tool_status(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "completed"
            | "failed"
            | "error"
            | "cancelled"
            | "canceled"
            | "done"
            | "succeeded"
            | "escalated"
            | "degraded"
    )
}

impl App {
    /// 【共享服务】【接管回合】处理共享服务返回的活跃回合登记，只接管在途编号，绝不重发或重放输入。
    ///
    /// 参数:
    /// - `backend`: 事件来源后端规范标识
    /// - `session_id`: 活跃回合所属会话 ID
    /// - `prompt_id`: 服务端正在执行的回合编号
    pub(super) fn handle_agent_turn_joined(
        &mut self,
        backend: &str,
        session_id: &str,
        prompt_id: u64,
    ) {
        let canonical = winc_agent::canonical_backend_id(backend);
        // 1. 【当前前台】命中前台会话（含正在恢复的待定会话）时接管在途编号并置忙
        if self.active_agent_backend_id() == canonical
            && (self.agent.transcript.session_id.as_deref() == Some(session_id)
                || self.agent.pending_resume.as_deref() == Some(session_id))
        {
            let was_busy = self.agent.busy;
            if !self.agent.in_flight_prompts.contains(&prompt_id) {
                self.agent.in_flight_prompts.push_back(prompt_id);
            }
            self.agent.busy = true;
            if !was_busy || self.agent.turn_started_at.is_none() {
                self.agent.turn_started_at = Some(Instant::now());
                self.agent.transcript.begin_turn();
            }
            self.agent.async_turn_last_event = None;
            self.agent.async_turn_saw_usage = false;
            // 【共享服务】【编号隔离】接管编号由服务生成，不推进本地发送序列
            self.request_redraw();
            return;
        }
        // 2. 【后台驻留】命中后台标签槽位时仅接管编号，不重新提交提示词
        let matched = self.agent.parallel_sessions.values_mut().find(|slot| {
            winc_agent::canonical_backend_id(&slot.backend) == canonical
                && (slot.transcript.session_id.as_deref() == Some(session_id)
                    || slot.pending_resume.as_deref() == Some(session_id))
        });
        if let Some(slot) = matched {
            let was_busy = slot.busy;
            if !slot.pending_prompts.contains(&prompt_id) {
                slot.pending_prompts.push_back(prompt_id);
            }
            slot.busy = true;
            if !was_busy || slot.turn_started_at.is_none() {
                slot.turn_started_at = Some(Instant::now());
                slot.transcript.begin_turn();
            }
            slot.async_turn_last_event = None;
            slot.async_turn_saw_usage = false;
            slot.last_activity = Instant::now();
            self.request_redraw();
        }
    }

    /// 标记前台会话在 `busy == false` 期间收到服务端异步续答流式内容，开启静默收尾计时。
    pub(super) fn mark_foreground_async_turn_activity(&mut self) {
        if self.agent.busy || self.agent.connecting {
            return;
        }
        let was_idle = self.agent.async_turn_last_event.is_none();
        if was_idle {
            self.agent.transcript.begin_turn();
            if self.agent.turn_started_at.is_none() {
                self.agent.turn_started_at = Some(Instant::now());
            }
        }
        self.agent.async_turn_last_event = Some(Instant::now());
        self.agent.async_turn_saw_usage = false;
    }

    /// 在前台异步续答期间收到工具终态时刷新时间戳，避免长耗时 Code Mode 工具刚结束便误判静默超时。
    pub(super) fn refresh_foreground_async_turn_after_tool(&mut self) {
        if !self.agent.busy && !self.agent.connecting && self.agent.async_turn_last_event.is_some()
        {
            self.agent.async_turn_last_event = Some(Instant::now());
            self.agent.async_turn_saw_usage = false;
        }
    }

    /// 记录前台异步续答回合已收到模型 `Usage` 统计，进入 500ms 快速静默收尾窗口。
    pub(super) fn note_foreground_async_turn_usage(&mut self) {
        if self.agent.async_turn_last_event.is_some() {
            self.agent.async_turn_saw_usage = true;
            self.agent.async_turn_last_event = Some(Instant::now());
        }
    }

    /// 结束当前前台异步续答回合：闭合未结束思考块、写入 `▣` 结束行、登记已完成回合与耗时并触发重绘。
    pub(crate) fn finish_foreground_async_turn(&mut self) {
        if self.agent.async_turn_last_event.take().is_none() {
            return;
        }
        self.agent.async_turn_saw_usage = false;
        let model_label = self.turn_done_model_label();
        self.agent
            .transcript
            .finish_turn(&model_label, "end_turn", None);
        self.agent.background.on_prompt_finished("end_turn");
        if !self.agent.busy {
            self.agent.turn_started_at = None;
            self.sync_agent_workspace_changes();
            self.refresh_agent_sessions();
            self.drain_queued_agent_prompts_if_idle();
        }
        self.request_redraw();
    }

    /// 标记后台驻留标签在空闲期间收到异步续答流式内容，开启该槽位的静默收尾计时。
    ///
    /// 参数:
    /// - `slot`: 目标后台驻留会话槽位
    pub(super) fn mark_slot_async_turn_activity(slot: &mut ThreadSlot) {
        if slot.busy || slot.connecting {
            return;
        }
        if slot.async_turn_last_event.is_none() {
            slot.transcript.begin_turn();
            if slot.turn_started_at.is_none() {
                slot.turn_started_at = Some(Instant::now());
            }
        }
        slot.async_turn_last_event = Some(Instant::now());
        slot.async_turn_saw_usage = false;
    }

    /// 在后台驻留标签收到工具终态时刷新其异步续答计时，避免等待下一轮模型首字时提前切段。
    ///
    /// 参数:
    /// - `slot`: 目标后台驻留会话槽位
    pub(super) fn refresh_slot_async_turn_after_tool(slot: &mut ThreadSlot) {
        if !slot.busy && !slot.connecting && slot.async_turn_last_event.is_some() {
            slot.async_turn_last_event = Some(Instant::now());
            slot.async_turn_saw_usage = false;
        }
    }

    /// 记录后台驻留标签异步续答已收到 `Usage` 统计，进入 500ms 快速静默收尾窗口。
    ///
    /// 参数:
    /// - `slot`: 目标后台驻留会话槽位
    pub(super) fn note_slot_async_turn_usage(slot: &mut ThreadSlot) {
        if slot.async_turn_last_event.is_some() {
            slot.async_turn_saw_usage = true;
            slot.async_turn_last_event = Some(Instant::now());
        }
    }

    /// 推进前台与所有后台驻留标签的异步续答静默收尾计时器，并返回下一次最早需要唤醒的时刻。
    ///
    /// 参数:
    /// - `now`: 当前单调时钟时刻
    ///
    /// 返回:
    /// - 若仍有待收尾的异步续答计时器，返回最早到期时刻供事件循环定时唤醒
    pub(in crate::app) fn tick_agent_async_turns(&mut self, now: Instant) -> Option<Instant> {
        let mut next_wake: Option<Instant> = None;

        // 1. 检查前台活跃标签：静默到期且无前台工具/交互弹窗阻塞时自动结算回合
        if let Some(last_ev) = self.agent.async_turn_last_event
            && !self.agent.busy
            && self.agent.transcript.compaction_preview().is_none()
            && !self.agent.connecting
            && !self.agent.background.has_foreground_tool()
            && self.agent.permission.is_none()
            && self.agent.elicitation.is_none()
        {
            let limit = async_turn_idle_limit(
                self.agent.async_turn_saw_usage,
                &self.agent.transcript.entries,
            );
            let due = last_ev + limit;
            if now >= due {
                self.finish_foreground_async_turn();
            } else {
                next_wake = Some(next_wake.map_or(due, |cur| cur.min(due)));
            }
        }

        // 2. 同步检查全部后台驻留标签，保证后台 `/goal` 自动续跑切回前台前也已完成收起结算
        let mut any_bg_finished = false;
        for slot in self.agent.parallel_sessions.values_mut() {
            if let Some(last_ev) = slot.async_turn_last_event
                && !slot.busy
                && slot.transcript.compaction_preview().is_none()
                && !slot.connecting
                && !slot.background.has_foreground_tool()
                && slot.permission.is_none()
                && slot.elicitation.is_none()
            {
                let limit =
                    async_turn_idle_limit(slot.async_turn_saw_usage, &slot.transcript.entries);
                let due = last_ev + limit;
                if now >= due {
                    slot.async_turn_last_event = None;
                    slot.async_turn_saw_usage = false;
                    let label = slot.turn_done_model_label();
                    slot.transcript.finish_turn(&label, "end_turn", None);
                    slot.background.on_prompt_finished("end_turn");
                    slot.turn_started_at = None;
                    slot.last_activity = now;
                    any_bg_finished = true;
                } else {
                    next_wake = Some(next_wake.map_or(due, |cur| cur.min(due)));
                }
            }
        }
        if any_bg_finished {
            self.sync_agent_workspace_changes();
            self.request_redraw();
        }

        next_wake
    }
}
