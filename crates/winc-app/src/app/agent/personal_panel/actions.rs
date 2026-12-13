//! 【Winc Agent】【工作区导航】管理页面焦点、配置和对话跳转。

use super::*;
use crate::app::agent::sessions::{ThreadListRow, ThreadStatusKind};
use crate::layout::Setting;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubField {
    Query,
    Name,
    Title,
    Prompt,
    Time,
    Reply,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SessionFilter {
    #[default]
    All,
    Open,
    Running,
    Waiting,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubLink {
    Models,
    Prompt,
    Code,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingKey(pub Setting);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HubAction {
    Field(HubField),
    Filter(SessionFilter),
    Session(usize),
    Clear,
    Setting(SettingKey),
    Link(HubLink),
    Expand(usize),
    Startup(usize),
    Connect(usize),
    Rename(usize),
    SaveName,
    Cancel,
    ConfirmMemory(usize),
    Answer(usize, Option<usize>),
}

impl PersonalHubModalState {
    /// 【Winc Agent】【路由】切换子页后清空局部筛选和编辑状态，无参数和返回值。
    pub(super) fn reset_page(&mut self) {
        self.query.set_text("");
        self.field = None;
        self.draft = PlanDraft::default();
        self.expanded = None;
        self.confirm = None;
        self.status_note = None;
        self.scroll = 0.0;
    }

    /// 【Winc Agent】【表单】返回当前输入框的只读引用，无参数。
    pub(super) fn active_field(&self) -> Option<&TextField> {
        if self.create_focused {
            return Some(&self.create_id);
        }
        match self.field? {
            HubField::Query => Some(&self.query),
            HubField::Title | HubField::Name => Some(&self.draft.title),
            HubField::Prompt | HubField::Reply => Some(&self.draft.prompt),
            HubField::Time => Some(&self.draft.time),
        }
    }

    /// 【Winc Agent】【表单】返回当前输入框的可变引用，无参数。
    pub(crate) fn active_field_mut(&mut self) -> Option<&mut TextField> {
        if self.create_focused {
            return Some(&mut self.create_id);
        }
        match self.field? {
            HubField::Query => Some(&mut self.query),
            HubField::Title | HubField::Name => Some(&mut self.draft.title),
            HubField::Prompt | HubField::Reply => Some(&mut self.draft.prompt),
            HubField::Time => Some(&mut self.draft.time),
        }
    }

    /// 【Winc Agent】【表单】根据 back 在任务表单内切换焦点，无返回值。
    pub(crate) fn step_field(&mut self, back: bool) {
        if self.draft.open {
            let order = [HubField::Title, HubField::Prompt, HubField::Time];
            let i = order
                .iter()
                .position(|f| Some(*f) == self.field)
                .unwrap_or(0);
            self.field = Some(order[(i + if back { 2 } else { 1 }) % 3]);
        }
    }

    /// 【Winc Agent】【表单】无参数，返回回车对应的当前表单操作。
    pub(crate) fn enter_action(&self) -> Option<PersonalHit> {
        if self.create_focused {
            return Some(PersonalHit::CreateBotSubmit);
        }
        match self.field? {
            HubField::Name => Some(PersonalHit::Action(HubAction::SaveName)),
            HubField::Query => None,
            HubField::Reply => Some(PersonalHit::Action(HubAction::Answer(self.expanded?, None))),
            _ => Some(PersonalHit::Plan(PlanAction::Save)),
        }
    }

    /// 【Winc Agent】【会话筛选】按当前条件过滤 app 的会话，返回原始索引和行，不重复展示 Bot。
    pub(crate) fn sessions(&self, app: &App) -> Vec<(usize, ThreadListRow)> {
        let query = self.query.text().trim().to_lowercase();
        app.agent_all_thread_rows()
            .into_iter()
            .enumerate()
            .filter(|(_, row)| {
                if row.backend == "daemon" && row.session_id.starts_with("bot_") {
                    return false;
                }
                let status = match self.filter {
                    SessionFilter::All => true,
                    SessionFilter::Open => row.tab_key.is_some(),
                    SessionFilter::Running => row.status == ThreadStatusKind::Running,
                    SessionFilter::Waiting => row.status == ThreadStatusKind::WaitingInput,
                    SessionFilter::History => row.status == ThreadStatusKind::Inactive,
                };
                status
                    && (query.is_empty()
                        || [&row.title, &row.cwd, &row.subtitle, &row.backend]
                            .iter()
                            .any(|s| s.to_lowercase().contains(&query)))
            })
            .collect()
    }

    /// 【Winc Agent】【Bot 配置】保存 config，成功后刷新快照，返回是否成功。
    pub(super) fn persist(&mut self, mut config: BotConfig) -> bool {
        match self.scheduler.bots.save_config(&mut config) {
            Ok(()) => {
                self.refresh();
                if self.status_note.is_none() {
                    self.status_note = Some(("已保存".into(), false));
                }
                true
            }
            Err(e) => {
                self.status_note = Some((e.to_string(), true));
                false
            }
        }
    }
}

impl App {
    /// 【Winc Agent】【路由】返回主工作区当前功能页，无参数。
    pub(crate) fn hub_page(&self) -> Option<PersonalHubTab> {
        match &self.agent.modal {
            Some(AgentModal::PersonalHub(st))
                if st.page && self.agent_workspace_mode() && !self.settings.open =>
            {
                Some(st.active_tab)
            }
            _ => None,
        }
    }

    /// 【Winc Agent】【页面操作】按 action 分发设置、筛选及 Bot 操作，x、y 为鼠标坐标，无返回值。
    pub(super) fn handle_hub_action(&mut self, action: HubAction, x: f32, y: f32) {
        use HubAction as H;
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        match action {
            H::Field(field) => {
                st.create_focused = false;
                st.field = Some(field);
                self.focus = Focus::Agent(crate::app::AgentFocus::Modal);
                self.click_field(x, y);
            }
            H::Filter(filter) => {
                st.filter = filter;
                st.scroll = 0.0;
            }
            H::Clear => {
                st.query.set_text("");
                st.scroll = 0.0;
            }
            H::Expand(i) => {
                st.confirm = None;
                st.field = None;
                st.create_focused = false;
                st.draft = PlanDraft::default();
                st.expanded = (st.expanded != Some(i)).then_some(i);
            }
            H::Cancel => {
                st.confirm = None;
                st.field = None;
                st.draft = PlanDraft::default();
            }
            H::Link(link) => {
                self.close_agent_modal();
                match link {
                    HubLink::Models => self.open_agent_connect_wizard(),
                    HubLink::Prompt => self.open_agent_prompt_config_modal(),
                    HubLink::Code => self.open_agent_codemode_modal(),
                    HubLink::All => self.open_settings(),
                }
            }
            H::Setting(key) => self.settings_toggle(key.0),
            H::Session(index) => {
                let Some(row) = st.session_rows.remove(&index) else {
                    return;
                };
                self.close_agent_modal();
                if let Some(key) = row.tab_key {
                    self.activate_agent_tab_by_key(&key);
                } else {
                    self.switch_or_resume_agent_thread_for_backend(
                        &row.session_id,
                        Some(&row.backend),
                        Some(&row.cwd),
                    );
                }
            }
            H::Startup(i) | H::Connect(i) => {
                let Some(mut cfg) = st.bots.get(i).map(|b| b.config.clone()) else {
                    return;
                };
                if matches!(action, H::Startup(_)) {
                    cfg.auto_start = !cfg.auto_start;
                } else {
                    cfg.auto_connect_im = !cfg.auto_connect_im;
                }
                st.persist(cfg);
            }
            H::Rename(i) => {
                if let Some(bot) = st.bots.get(i) {
                    st.expanded = Some(i);
                    st.field = Some(HubField::Name);
                    st.create_focused = false;
                    st.draft.title.set_text(&bot.config.name);
                    st.draft.owner = bot.config.id.clone();
                }
            }
            H::SaveName => {
                let name = st.draft.title.text().trim();
                let Some(mut cfg) = st
                    .bots
                    .iter()
                    .find(|b| b.config.id == st.draft.owner)
                    .map(|b| b.config.clone())
                else {
                    return;
                };
                if name.is_empty() || name.chars().count() > 64 {
                    st.status_note = Some(("名称需要 1 至 64 个字符".into(), true));
                    return;
                }
                cfg.name = name.to_string();
                if st.persist(cfg.clone()) {
                    st.field = None;
                    st.draft = PlanDraft::default();
                    if let Some((id, label)) = &mut self.agent.active_bot
                        && *id == cfg.id
                    {
                        label.clone_from(&cfg.name);
                    }
                    let bots = st.bots.clone();
                    let rt = st.runtime_by_bot.clone();
                    self.sync_agent_sidebar_bots_from_hub(&bots, &rt);
                }
            }
            H::ConfirmMemory(i) => st.confirm = Some(PersonalHit::UndoBotMemory(i)),
            H::Answer(i, idx) => {
                let Some(NeedsYouKind::Question { options }) = st.inbox.get(i).map(|e| &e.payload)
                else {
                    return;
                };
                let (option_id, text) = if let Some(j) = idx {
                    let Some(choice) = options.get(j) else {
                        return;
                    };
                    (Some(choice.id.clone()), choice.label.clone())
                } else {
                    (None, st.draft.prompt.text().trim().to_string())
                };
                if text.is_empty() {
                    st.status_note = Some(("请填写回复".into(), true));
                    return;
                }
                st.resolve_inbox_item(i, InboxResolutionKind::Answer { option_id, text });
                st.field = None;
                st.expanded = None;
                st.draft.prompt.set_text("");
                self.agent.personal_inbox_pending = st.inbox.len();
            }
        }
    }
}
