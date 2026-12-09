//! 【Winc Agent】【/btw 旁路追问控制面】管理不写入主会话历史、不阻塞运行中主回合的
//! 只读旁路追问状态、独立取消与流式增量接收（主回合生成中亦可直接通过输入框或浮卡追问）。

use winc_agent::acp::{AcpCommand, TurnUsage};

use super::modals::AgentModal;
use super::{AgentFocus, App};
use crate::app::Focus;
use crate::field::TextField;

/// `/btw` 旁路追问浮卡内的可交互控件标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtwHit {
    /// 点击底部追问单行输入框并聚焦
    Input,
    /// 提交底部追问输入框内容
    Submit,
    /// 中止当前正在生成的旁路追问（不影响主回合）
    Stop,
    /// 复制当前旁路追问回答正文
    Copy,
    /// 展开或收起旁路思考过程
    ToggleThought,
}

/// `/btw` 旁路追问浮卡运行时状态。
pub(crate) struct BtwModalState {
    /// 旁路追问递增序号（防止已取消请求的迟到事件污染新追问）
    pub(crate) btw_id: u64,
    /// 关联的会话 ID
    pub(crate) session_id: String,
    /// 发起请求时的规范后端短标识
    pub(crate) backend: String,
    /// 当前提问正文
    pub(crate) question: String,
    /// 流式推理思考过程（默认折叠）
    pub(crate) thought: String,
    /// 流式回答正文（Markdown）
    pub(crate) answer: String,
    /// 是否仍在流式生成中
    pub(crate) running: bool,
    /// 错误说明（若有）
    pub(crate) error: Option<String>,
    /// 本次旁路追问 Token 用量统计
    pub(crate) usage: Option<TurnUsage>,
    /// 回答区纵向滚动偏移（逻辑像素）
    pub(crate) scroll: f32,
    /// 回答区最大纵向滚动偏移（由每帧渲染更新）
    pub(crate) max_scroll: f32,
    /// 流式输出期间是否自动跟随底部
    pub(crate) auto_follow: bool,
    /// 是否展开思考过程
    pub(crate) show_thought: bool,
    /// 浮卡底部内联追问输入框
    pub(crate) input: TextField,
    /// 底部轻反馈 `(文本, 是否错误)`
    pub(crate) status_note: Option<(String, bool)>,
}

impl BtwModalState {
    /// 构造等待用户输入问题的初始 `/btw` 浮卡。
    pub(crate) fn new_input(session_id: String, backend: String) -> Self {
        Self {
            btw_id: 0,
            session_id,
            backend,
            question: String::new(),
            thought: String::new(),
            answer: String::new(),
            running: false,
            error: None,
            usage: None,
            scroll: 0.0,
            max_scroll: 0.0,
            auto_follow: true,
            show_thought: false,
            input: TextField::default(),
            status_note: None,
        }
    }

    /// 构造立即进入流式生成态的 `/btw` 浮卡。
    pub(crate) fn new_running(
        btw_id: u64,
        session_id: String,
        backend: String,
        question: String,
    ) -> Self {
        Self {
            btw_id,
            session_id,
            backend,
            question,
            thought: String::new(),
            answer: String::new(),
            running: true,
            error: None,
            usage: None,
            scroll: 0.0,
            max_scroll: 0.0,
            auto_follow: true,
            show_thought: false,
            input: TextField::default(),
            status_note: None,
        }
    }

    /// 判断窗口坐标 `(x, y)` 是否命中内联追问输入框。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        self.input.view.area.contains(x, y)
    }
}

impl App {
    /// 【Winc Agent】【执行 `/btw` 命令】在主回合空闲或忙碌期间均可立即呼出旁路追问浮卡，
    /// 带问题参数直接流式提问，无参数则聚焦浮卡输入框等待输入。
    ///
    /// 参数:
    /// - `arg`: `/btw` 之后的追问文本
    pub(crate) fn handle_agent_btw_command(&mut self, arg: &str) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            self.agent
                .push_toast("当前会话尚未就绪，暂无法发起 /btw 旁路追问", true);
            self.request_redraw();
            return;
        };
        let backend = self.active_agent_backend_id();
        let trimmed = arg.trim();
        if trimmed.is_empty() {
            if !matches!(self.agent.modal, Some(AgentModal::Btw(_))) {
                self.agent.modal = Some(AgentModal::Btw(BtwModalState::new_input(sid, backend)));
            }
            self.focus = Focus::Agent(AgentFocus::Modal);
            self.reset_blink();
            self.request_redraw();
            return;
        }
        self.dispatch_agent_btw_question(sid, backend, trimmed.to_owned());
    }

    /// 分配新 `btw_id`、取消上一条在途旁路追问（如存在），并向对应后端下发 `AcpCommand::AskBtw`。
    ///
    /// 参数:
    /// - `session_id`: 目标会话 ID
    /// - `backend`: 所属后端规范短标识
    /// - `question`: 旁路追问正文
    pub(crate) fn dispatch_agent_btw_question(
        &mut self,
        session_id: String,
        backend: String,
        question: String,
    ) {
        self.cancel_agent_btw_request_only();
        let btw_id = self.agent.next_btw_id;
        self.agent.next_btw_id = self.agent.next_btw_id.saturating_add(1).max(1);
        self.agent.modal = Some(AgentModal::Btw(BtwModalState::new_running(
            btw_id,
            session_id.clone(),
            backend.clone(),
            question.clone(),
        )));
        self.focus = Focus::Agent(AgentFocus::Modal);
        if let Some(host) = &self.agent.host {
            let sent = host.send_to(
                &backend,
                AcpCommand::AskBtw {
                    btw_id,
                    session_id,
                    question,
                },
            );
            if !sent
                && let Some(AgentModal::Btw(st)) = &mut self.agent.modal
                && st.btw_id == btw_id
            {
                st.running = false;
                st.error = Some("当前后端未就绪，无法发送旁路追问".into());
            }
        } else if let Some(AgentModal::Btw(st)) = &mut self.agent.modal
            && st.btw_id == btw_id
        {
            st.running = false;
            st.error = Some("Agent 宿主尚未启动，无法发送旁路追问".into());
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 从 `/btw` 浮卡底部内联输入框提交新旁路追问。
    pub(crate) fn submit_agent_btw_input(&mut self) {
        let payload = match &mut self.agent.modal {
            Some(AgentModal::Btw(st)) => {
                let q = st.input.text().trim().to_owned();
                if q.is_empty() {
                    st.status_note = Some(("请输入追问内容".into(), true));
                    None
                } else {
                    st.input.set_text("");
                    Some((st.session_id.clone(), st.backend.clone(), q))
                }
            }
            _ => None,
        };
        if let Some((sid, backend, q)) = payload {
            self.dispatch_agent_btw_question(sid, backend, q);
        } else {
            self.request_redraw();
        }
    }

    /// 仅向后端发送 `CancelBtw` 中止当前在途旁路追问，保留浮卡本身与运行中的主回合。
    pub(crate) fn cancel_agent_btw_request_only(&mut self) {
        if let Some(AgentModal::Btw(st)) = &mut self.agent.modal
            && st.running
            && st.btw_id > 0
        {
            if let Some(host) = &self.agent.host {
                let _ = host.send_to(
                    &st.backend,
                    AcpCommand::CancelBtw {
                        btw_id: st.btw_id,
                        session_id: st.session_id.clone(),
                    },
                );
            }
            st.running = false;
            st.status_note = Some(("已中止旁路追问".into(), false));
        }
    }

    /// 消费内核推送的 `/btw` 流式增量（按 `backend` 与 `btw_id` 精确匹配）。
    pub(in crate::app) fn handle_agent_btw_delta(
        &mut self,
        backend: &str,
        btw_id: u64,
        text: String,
        is_thought: bool,
    ) {
        let Some(AgentModal::Btw(st)) = &mut self.agent.modal else {
            return;
        };
        if st.backend != backend || st.btw_id != btw_id {
            return;
        }
        if is_thought {
            st.thought.push_str(&text);
        } else {
            st.answer.push_str(&text);
        }
        self.request_redraw();
    }

    /// 消费内核推送的 `/btw` 结束事件并同步用量或错误状态。
    pub(in crate::app) fn handle_agent_btw_finished(
        &mut self,
        backend: &str,
        btw_id: u64,
        usage: Option<TurnUsage>,
        error: Option<String>,
        cancelled: bool,
    ) {
        let Some(AgentModal::Btw(st)) = &mut self.agent.modal else {
            return;
        };
        if st.backend != backend || st.btw_id != btw_id {
            return;
        }
        st.running = false;
        st.usage = usage;
        if let Some(err) = error {
            st.error = Some(err);
        } else if cancelled && st.answer.trim().is_empty() {
            st.status_note = Some(("已中止本次旁路追问".into(), false));
        }
        self.request_redraw();
    }

    /// 分发 `/btw` 浮卡内全部点击动作。
    pub(in crate::app) fn handle_agent_btw_hit(&mut self, hit: BtwHit, x: f32, y: f32) {
        match hit {
            BtwHit::Input => {
                self.focus = Focus::Agent(AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            BtwHit::Submit => self.submit_agent_btw_input(),
            BtwHit::Stop => {
                self.cancel_agent_btw_request_only();
                self.request_redraw();
            }
            BtwHit::ToggleThought => {
                if let Some(AgentModal::Btw(st)) = &mut self.agent.modal {
                    st.show_thought = !st.show_thought;
                    self.request_redraw();
                }
            }
            BtwHit::Copy => {
                let text = match &self.agent.modal {
                    Some(AgentModal::Btw(st)) if !st.answer.trim().is_empty() => {
                        Some(st.answer.trim().to_owned())
                    }
                    _ => None,
                };
                if let Some(t) = text {
                    let chars = t.chars().count();
                    self.copy_agent_text(&t);
                    if let Some(AgentModal::Btw(st)) = &mut self.agent.modal {
                        st.status_note = Some((format!("已复制旁路回答（{chars} 字）"), false));
                    }
                    self.request_redraw();
                }
            }
        }
    }
}
