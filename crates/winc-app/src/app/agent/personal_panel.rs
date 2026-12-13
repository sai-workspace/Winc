//! 【Winc Agent】【Personal Agent 控制面状态机】承接 `Bots`、`Needs You` 与 `Up Next` 三标签视图，
//! 同时支持在「设置 → AI」框架内嵌呈现以及通过 `/bots`、`/inbox`、`/schedule` 与顶栏入口快速调起。

mod actions;
mod editor;
mod profile;
pub(crate) use profile::{Preference, ProfilePage, Section, Switch};
mod runtime;
mod schedules;
pub(crate) use actions::{HubAction, HubField, HubLink, SessionFilter, SettingKey};
pub(crate) use schedules::{PlanAction, PlanDraft};

use std::collections::HashMap;
#[cfg(test)]
use std::path::PathBuf;

use winc_agent::acp::AcpCommand;
#[cfg(test)]
use winc_agent::kernel::personal::SecretsBroker;
use winc_agent::kernel::personal::{
    BotConfig, BotPermissionMode, BotProfile, BotRoleMode, BotRuntimeScheduler, BotStore,
    InboxResolutionKind, InboxStore, NeedsYouItem, NeedsYouKind, UpNextItem, short_inbox_id,
};
use winc_agent::{DaemonBotRuntimeDto, daemon_start_bot, daemon_stop_bot, probe_daemon_bots};

use super::App;
use super::modals::AgentModal;
use super::settings_embed::SettingsAgentSubpage;
use crate::app::Focus;
use crate::field::TextField;

/// Personal Agent 三标签页签枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalHubTab {
    /// Bot-as-a-Folder 列表、权限模式、启停与记忆回滚
    Bots,
    /// 全局 `Needs You` 异步审批、出站域名放行、提问与巡检建议
    Inbox,
    /// 全机 `Up Next` 自动化与巡检计划队列
    Schedule,
    Sessions,
    Settings,
}

impl PersonalHubTab {
    /// 返回页签序号（`0=Bots`, `1=Needs You`, `2=Up Next`）。
    pub(crate) const fn slot(self) -> u8 {
        match self {
            Self::Bots => 0,
            Self::Inbox => 1,
            Self::Schedule => 2,
            Self::Sessions => 3,
            Self::Settings => 4,
        }
    }

    /// 由页签序号恢复枚举。
    pub(crate) const fn from_slot(slot: u8) -> Self {
        match slot {
            1 => Self::Inbox,
            2 => Self::Schedule,
            3 => Self::Sessions,
            4 => Self::Settings,
            _ => Self::Bots,
        }
    }
}

/// Personal Agent 面板内的交互点击动作枚举（挂接于单一 `AgentHit::Personal` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonalHit {
    Action(HubAction),
    Plan(PlanAction),
    Profile(Preference),
    /// 切换顶部分段标签（`0=Bots`, `1=Needs You`, `2=Up Next`）。
    SelectTab(u8),
    /// 聚焦新建 Bot 的 ID 输入框。
    CreateBotField,
    /// 提交新建 Bot（默认 `Ask` 安全权限）。
    CreateBotSubmit,
    /// 一键与第 `idx` 个 Bot 开启专属对话（关闭设置/弹窗、打开 Agent 停靠栏并绑定该 Bot）。
    ChatWithBot(usize),
    /// 启动或停止第 `idx` 个常驻 Bot（联动本机 `sai daemon` 自动上线与 IM 连接）。
    ToggleBotOnline(usize),
    /// 切换第 `idx` 个 Bot 的协调器/直连角色模式（`Coordinator` <-> `Direct`）。
    ToggleBotRoleMode(usize),
    /// 切换第 `idx` 个 Bot 的启用/停用状态。
    ToggleBotEnabled(usize),
    /// 选择指定 Bot 的权限模式。
    SetBotMode(usize, BotPermissionMode),
    /// 一键回滚第 `idx` 个 Bot 的最近一次 `MEMORY.md` 改动。
    UndoBotMemory(usize),
    /// 批准或采纳第 `idx` 条 `Needs You` 条目。
    ApproveInbox(usize),
    /// 拒绝第 `idx` 条 `Needs You` 条目。
    DenyInbox(usize),
    /// 忽略并关闭第 `idx` 条 `Needs You` 条目。
    DismissInbox(usize),
    /// 手动刷新磁盘快照。
    Refresh,
    /// 关闭面板或返回「设置 → AI」。
    Close,
}

/// Personal Agent 控制中心桌面端弹窗与设置内嵌共享状态。
pub(crate) struct PersonalHubModalState {
    pub(crate) page: bool,
    pub(crate) profile: ProfilePage,
    pub(crate) query: TextField,
    pub(crate) field: Option<HubField>,
    pub(crate) filter: SessionFilter,
    pub(crate) session_rows: HashMap<usize, super::sessions::ThreadListRow>,
    pub(crate) draft: PlanDraft,
    pub(crate) confirm: Option<PersonalHit>,
    pub(crate) expanded: Option<usize>,
    pub(crate) scheduler: BotRuntimeScheduler,
    pub(crate) active_tab: PersonalHubTab,
    pub(crate) bots: Vec<BotProfile>,
    pub(crate) runtime_by_bot: HashMap<String, DaemonBotRuntimeDto>,
    pub(crate) daemon_online: bool,
    pending: Option<runtime::Pending>,
    pub(crate) probe_daemon: bool,
    pub(crate) inbox: Vec<NeedsYouItem>,
    pub(crate) up_next: Vec<UpNextItem>,
    pub(crate) scroll: f32,
    pub(crate) create_id: TextField,
    pub(crate) create_focused: bool,
    pub(crate) status_note: Option<(String, bool)>,
}

impl PersonalHubModalState {
    /// 使用默认本地仓储构造并加载最新快照（含非阻塞守护进程运行态探测）。
    pub(crate) fn load_default(tab: PersonalHubTab) -> Self {
        Self::load_with_scheduler(BotRuntimeScheduler::default_scheduler(), tab, true)
    }

    /// 使用隔离目录构造（供离屏快照回归测试使用，不探测宿主机守护进程）。
    #[cfg(test)]
    pub(crate) fn load_with_root(root: PathBuf, tab: PersonalHubTab) -> Self {
        let sched = BotRuntimeScheduler::new(
            BotStore::new(root.join("bots")),
            InboxStore::new(root.join("inbox.json")),
            SecretsBroker::new(root.join("secrets.vault.json")),
        );
        Self::load_with_scheduler(sched, tab, false)
    }

    /// 使用指定调度协调器加载三标签快照。
    pub(crate) fn load_with_scheduler(
        scheduler: BotRuntimeScheduler,
        tab: PersonalHubTab,
        probe_daemon: bool,
    ) -> Self {
        let mut st = Self {
            page: false,
            profile: ProfilePage::default(),
            query: TextField::default(),
            field: None,
            filter: SessionFilter::All,
            session_rows: HashMap::new(),
            draft: PlanDraft::default(),
            confirm: None,
            expanded: None,
            scheduler,
            active_tab: tab,
            bots: Vec::new(),
            runtime_by_bot: HashMap::new(),
            daemon_online: false,
            pending: None,
            probe_daemon,
            inbox: Vec::new(),
            up_next: Vec::new(),
            scroll: 0.0,
            create_id: TextField::default(),
            create_focused: false,
            status_note: None,
        };
        if !matches!(tab, PersonalHubTab::Sessions | PersonalHubTab::Settings) {
            st.refresh();
        }
        st
    }

    /// 【Winc Agent】【刷新】读取档案、待处理项和调度队列，按标识保持展开项，无参数和返回值。
    pub(crate) fn refresh(&mut self) {
        if self.active_tab == PersonalHubTab::Inbox {
            self.expanded = None;
            self.field = None;
            self.draft = PlanDraft::default();
        }
        self.confirm = None;
        self.status_note = None;
        let selected = self
            .expanded
            .and_then(|i| self.bots.get(i))
            .map(|b| b.config.id.clone());
        match self.scheduler.bots.list_bots() {
            Ok(list) => {
                self.bots = list;
                self.expanded =
                    selected.and_then(|id| self.bots.iter().position(|b| b.config.id == id));
            }
            Err(err) => self.status_note = Some((format!("读取 Bots 失败: {err}"), true)),
        }
        match self.scheduler.inbox.list_pending_now(None) {
            Ok(list) => self.inbox = list,
            Err(err) => self.status_note = Some((format!("读取待处理请求失败: {err}"), true)),
        }
        match self.scheduler.list_up_next_now() {
            Ok(list) => self.up_next = list,
            Err(err) => self.status_note = Some((format!("计算下次执行时间失败: {err}"), true)),
        }
    }

    /// 判断屏幕坐标 `(x, y)` 是否命中新建 Bot 输入框。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        self.active_field()
            .is_some_and(|f| f.view.area.contains(x, y))
    }

    /// 以安全默认 `Ask` 权限创建新 Bot。
    pub(crate) fn create_bot(&mut self) {
        let raw_id = self.create_id.text().trim().to_owned();
        if raw_id.is_empty() {
            self.status_note = Some(("请输入 Bot ID（例如 daily-review）".to_owned(), true));
            return;
        }
        match BotConfig::new_safe(&raw_id, &raw_id, "Winc 桌面端创建")
            .and_then(|cfg| self.scheduler.bots.create_bot(cfg, "", ""))
        {
            Ok(profile) => {
                let id = profile.config.id.clone();
                self.create_id.set_text("");
                self.create_focused = false;
                self.refresh();
                self.status_note = Some((format!("已创建 Bot `{id}`（默认 Ask 权限）"), false));
            }
            Err(err) => self.status_note = Some((format!("创建失败: {err}"), true)),
        }
    }

    /// 切换第 `idx` 个 Bot 的角色模式（`Coordinator` 常驻协调器 <-> `Direct` 直连执行）。
    pub(crate) fn toggle_bot_role_mode(&mut self, idx: usize) {
        let Some(mut profile) = self.bots.get(idx).cloned() else {
            return;
        };
        profile.config.role_mode = match profile.config.role_mode {
            BotRoleMode::Coordinator => BotRoleMode::Direct,
            BotRoleMode::Direct => BotRoleMode::Coordinator,
        };
        let label = bot_role_label_zh(profile.config.role_mode);
        match self.scheduler.bots.save_config(&mut profile.config) {
            Ok(()) => {
                let id = profile.config.id.clone();
                self.refresh();
                self.status_note = Some((format!("Bot `{id}` 角色已切换为 {label}"), false));
            }
            Err(err) => self.status_note = Some((format!("保存角色模式失败: {err}"), true)),
        }
    }

    /// 切换第 `idx` 个 Bot 的启用/停用状态并持久化。
    pub(crate) fn toggle_bot_enabled(&mut self, idx: usize) {
        let Some(mut profile) = self.bots.get(idx).cloned() else {
            return;
        };
        profile.config.enabled = !profile.config.enabled;
        match self.scheduler.bots.save_config(&mut profile.config) {
            Ok(()) => {
                let id = profile.config.id.clone();
                let state = if profile.config.enabled {
                    "启用"
                } else {
                    "停用"
                };
                self.refresh();
                self.status_note = Some((format!("Bot `{id}` 已{state}"), false));
            }
            Err(err) => self.status_note = Some((format!("保存配置失败: {err}"), true)),
        }
    }

    /// 【Winc Agent】【权限选择】将索引 idx 对应的 Bot 切到 mode，完全放行需明确确认，无返回值。
    fn set_bot_mode(&mut self, idx: usize, mode: BotPermissionMode) {
        let Some(mut config) = self.bots.get(idx).map(|b| b.config.clone()) else {
            return;
        };
        let action = PersonalHit::SetBotMode(idx, mode);
        if config.permission_mode == mode {
            self.confirm = None;
            return;
        }
        if mode == BotPermissionMode::FullAccess {
            self.confirm = Some(action);
            return;
        }
        config.permission_mode = mode;
        self.persist(config);
    }

    /// 一键回滚第 `idx` 个 Bot 的最近一次 `MEMORY.md` 快照。
    pub(crate) fn undo_bot_memory(&mut self, idx: usize) {
        let Some(bot_id) = self.bots.get(idx).map(|b| b.config.id.clone()) else {
            return;
        };
        match self.scheduler.bots.undo_memory(&bot_id) {
            Ok(Some(_)) => {
                self.refresh();
                if self.profile.id == bot_id && self.profile.section == Section::Memory {
                    self.profile_back();
                }
                self.status_note = Some((format!("已将 `{bot_id}` 的记忆回滚至上一份快照"), false));
            }
            Ok(None) => {
                self.status_note = Some((format!("Bot `{bot_id}` 暂无可回滚的记忆备份"), false));
            }
            Err(err) => self.status_note = Some((format!("回滚记忆失败: {err}"), true)),
        }
    }

    /// 裁决第 `idx` 条待处理的 `Needs You` 条目。
    pub(crate) fn resolve_inbox_item(&mut self, idx: usize, kind: InboxResolutionKind) {
        let Some(item) = self.inbox.get(idx).cloned() else {
            return;
        };
        let short = short_inbox_id(&item.id).to_owned();
        match self.scheduler.inbox.resolve(&item.id, kind, "winc") {
            Ok(updated) => {
                self.refresh();
                self.status_note = Some((format!("已处理 #{short}  {}", updated.title), false));
            }
            Err(err) => self.status_note = Some((format!("裁决失败: {err}"), true)),
        }
    }
}

/// 返回角色模式的中文短标签。
pub(crate) const fn bot_role_label_zh(mode: BotRoleMode) -> &'static str {
    match mode {
        BotRoleMode::Coordinator => "协调器",
        BotRoleMode::Direct => "直连",
    }
}

/// 返回权限模式的中文短标签。
pub(crate) const fn bot_mode_label_zh(mode: BotPermissionMode) -> &'static str {
    match mode {
        BotPermissionMode::ReadOnly => "只读",
        BotPermissionMode::Ask => "询问 (Ask)",
        BotPermissionMode::AcceptEdits => "允许编辑",
        BotPermissionMode::FullAccess => "完全放行 (Full)",
    }
}

impl App {
    /// 打开独立居中的 Personal Agent 面板（`/bots`、`/inbox`、`/schedule` 或顶栏徽标入口）。
    pub(crate) fn open_agent_personal_hub(&mut self, tab: PersonalHubTab) {
        let mut st = PersonalHubModalState::load_default(tab);
        st.page = self.agent_workspace_mode();
        if !matches!(tab, PersonalHubTab::Sessions | PersonalHubTab::Settings) {
            self.agent.personal_inbox_pending = st.inbox.len();
            self.sync_agent_sidebar_bots_from_hub(&st.bots, &st.runtime_by_bot);
        }
        self.agent.modal = Some(AgentModal::PersonalHub(Box::new(st)));
        self.request_hub_runtime(None);
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 在「设置 → AI」框架内嵌打开 Personal Bots 与 Needs You 管理子页（不关闭设置、不弹外浮窗）。
    pub(crate) fn open_agent_personal_from_settings(&mut self) {
        let st = PersonalHubModalState::load_default(PersonalHubTab::Bots);
        self.agent.personal_inbox_pending = st.inbox.len();
        self.sync_agent_sidebar_bots_from_hub(&st.bots, &st.runtime_by_bot);
        self.enter_settings_agent_subpage(SettingsAgentSubpage::PersonalBots);
        self.agent.modal = Some(AgentModal::PersonalHub(Box::new(st)));
        self.request_hub_runtime(None);
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 供离屏快照测试使用隔离根目录在「设置 → AI」框架内嵌打开 Personal Bots 子页。
    #[cfg(test)]
    pub(crate) fn open_agent_personal_from_settings_with_root(
        &mut self,
        root: PathBuf,
        tab: PersonalHubTab,
    ) {
        let st = PersonalHubModalState::load_with_root(root, tab);
        self.agent.personal_inbox_pending = st.inbox.len();
        self.enter_settings_agent_subpage(SettingsAgentSubpage::PersonalBots);
        self.agent.modal = Some(AgentModal::PersonalHub(Box::new(st)));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 刷新顶栏展示的 `Needs You` 待处理角标计数（仅按需调用，不在渲染帧内读盘）。
    #[allow(dead_code)]
    pub(crate) fn refresh_personal_inbox_badge(&mut self) {
        if let Ok(items) = InboxStore::default_store().list_pending_now(None) {
            self.agent.personal_inbox_pending = items.len();
        }
    }

    /// 绑定、切换或解绑当前 Agent 对话会话的活跃 Personal Bot。
    ///
    /// 参数:
    /// - `bot_id`: `Some(id)` 绑定并载入指定 Bot 的 SOUL/MEMORY/安全守卫；`None` 解绑
    pub(crate) fn bind_agent_active_bot(&mut self, bot_id: Option<&str>) {
        self.bind_agent_active_bot_with_mode(bot_id, &BotStore::default_store(), !cfg!(test));
    }

    /// 使用指定 `BotStore` 绑定或解绑当前会话 Bot（默认生产环境走常驻 Daemon 互通模式，离屏单测走隔离本地回退）。
    #[allow(dead_code)]
    pub(crate) fn bind_agent_active_bot_with_store(
        &mut self,
        bot_id: Option<&str>,
        store: &BotStore,
    ) {
        self.bind_agent_active_bot_with_mode(bot_id, store, false);
    }

    /// 按显式模式进入或解绑指定 Bot：`prefer_daemon = true` 时直接附着本机 `sai daemon` 持久化 `bot_<id>` 会话。
    pub(crate) fn bind_agent_active_bot_with_mode(
        &mut self,
        bot_id: Option<&str>,
        store: &BotStore,
        prefer_daemon: bool,
    ) {
        let target = bot_id.map(str::trim).filter(|s| !s.is_empty());
        let Some(id) = target else {
            self.agent.active_bot = None;
            self.refresh_bot_overview(false);
            self.agent.pending_bot_bind = None;
            if let (Some(host), Some(sid)) = (
                &self.agent.host,
                self.agent.transcript.session_id.as_deref(),
            ) {
                host.send(AcpCommand::SetConfigOption {
                    session_id: sid.to_owned(),
                    config_id: "__bind_bot__".into(),
                    value: String::new(),
                });
            }
            self.agent
                .push_toast("已退出 Bot 绑定，恢复普通对话模式", false);
            self.request_redraw();
            return;
        };

        let profile = match store.load_bot(id) {
            Ok(Some(p)) => p,
            Ok(None) => {
                self.agent.push_toast(
                    format!("未找到 Bot `{id}`，可先在 Personal Bots 中创建"),
                    true,
                );
                self.request_redraw();
                return;
            }
            Err(err) => {
                self.agent.push_toast(format!("读取 Bot 失败: {err}"), true);
                self.request_redraw();
                return;
            }
        };

        // 1. 生产常驻模式：直接接入本机 sai daemon 持久化 bot_<id> 会话（与 sai TUI / 微信实时互通）
        if prefer_daemon {
            self.open_daemon_bot_tab(&profile);
            return;
        }

        // 2. 本地隔离模式（离线单测）：收起设置/弹窗并向本地内置内核下发 __bind_bot__
        if self.settings.open {
            self.agent.settings_subpage = None;
            self.close_settings();
        }
        self.agent.modal = None;
        self.open_agent();

        // 2. 记录活跃 Bot 身份并向内置内核下发 __bind_bot__（会话尚未就绪时暂存待 SessionReady 补发）
        self.agent.active_bot = Some((profile.config.id.clone(), profile.config.name.clone()));
        self.refresh_bot_overview(false);
        if let (Some(host), Some(sid)) = (
            &self.agent.host,
            self.agent.transcript.session_id.as_deref(),
        ) {
            host.send(AcpCommand::SetConfigOption {
                session_id: sid.to_owned(),
                config_id: "__bind_bot__".into(),
                value: profile.config.id.clone(),
            });
            self.agent.pending_bot_bind = None;
        } else {
            self.agent.pending_bot_bind = Some(profile.config.id.clone());
        }
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.agent.push_toast(
            format!(
                "已切入 Bot「{}」({}) · 权限 {}，可直接输入对话",
                profile.config.name,
                profile.config.id,
                bot_mode_label_zh(profile.config.permission_mode)
            ),
            false,
        );
        self.request_redraw();
    }

    /// 处理 `/bots` 与 `/bot [use <id>|<id>|off]` 斜杠命令。
    pub(crate) fn handle_agent_bot_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        if trimmed.is_empty() {
            self.open_agent_personal_hub(PersonalHubTab::Bots);
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        if matches!(lower.as_str(), "off" | "clear" | "none" | "reset") {
            self.bind_agent_active_bot(None);
            return;
        }
        let target = trimmed
            .strip_prefix("use ")
            .or_else(|| trimmed.strip_prefix("USE "))
            .unwrap_or(trimmed)
            .trim();
        self.bind_agent_active_bot(Some(target));
    }

    /// 分发 Personal Agent 面板内全部交互控件点击。
    pub(crate) fn handle_agent_personal_hit(&mut self, action: PersonalHit, x: f32, y: f32) {
        match action {
            PersonalHit::Profile(step) => self.profile_action(step, x, y),
            PersonalHit::Action(action) => self.handle_hub_action(action, x, y),
            PersonalHit::Plan(action) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.plan_action(action);
                }
                if matches!(
                    action,
                    PlanAction::Save
                        | PlanAction::Toggle(..)
                        | PlanAction::Remove(..)
                        | PlanAction::LookAround(_)
                        | PlanAction::Upkeep(_)
                ) {
                    self.refresh_bot_overview(true);
                }
            }
            PersonalHit::SelectTab(slot) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.active_tab = PersonalHubTab::from_slot(slot);
                    st.reset_page();
                    st.scroll = 0.0;
                    st.create_focused = false;
                }
            }
            PersonalHit::CreateBotField => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.field = None;
                    st.create_focused = true;
                    st.status_note = None;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
            }
            PersonalHit::CreateBotSubmit => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.create_bot();
                    self.agent.personal_inbox_pending = st.inbox.len();
                    let bots = st.bots.clone();
                    let rt = st.runtime_by_bot.clone();
                    self.sync_agent_sidebar_bots_from_hub(&bots, &rt);
                }
            }
            PersonalHit::ChatWithBot(idx) => {
                let target = match self.agent.modal.as_ref() {
                    Some(AgentModal::PersonalHub(st)) => st.bots.get(idx).map(|b| {
                        (
                            b.config.id.clone(),
                            st.scheduler.bots.clone(),
                            st.probe_daemon,
                        )
                    }),
                    _ => None,
                };
                if let Some((bot_id, store, prefer_daemon)) = target {
                    self.bind_agent_active_bot_with_mode(Some(&bot_id), &store, prefer_daemon);
                    return;
                }
            }
            PersonalHit::ToggleBotOnline(idx) => self.request_hub_runtime(Some(idx)),
            PersonalHit::ToggleBotRoleMode(idx) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.toggle_bot_role_mode(idx);
                    if st.profile.section == Section::Tools {
                        st.profile.focus = None;
                    }
                }
            }
            PersonalHit::ToggleBotEnabled(idx) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.toggle_bot_enabled(idx);
                }
            }
            PersonalHit::SetBotMode(idx, mode) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.set_bot_mode(idx, mode);
                }
            }
            PersonalHit::UndoBotMemory(idx) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.undo_bot_memory(idx);
                    st.refresh_profile();
                }
            }
            PersonalHit::ApproveInbox(idx) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    let kind = match st.inbox.get(idx).map(|i| &i.payload) {
                        Some(NeedsYouKind::Suggestion { .. }) => {
                            InboxResolutionKind::AcceptSuggestion
                        }
                        _ => InboxResolutionKind::ApproveOnce,
                    };
                    st.resolve_inbox_item(idx, kind);
                    self.agent.personal_inbox_pending = st.inbox.len();
                }
            }
            PersonalHit::DenyInbox(idx) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.resolve_inbox_item(idx, InboxResolutionKind::Deny { reason: None });
                    self.agent.personal_inbox_pending = st.inbox.len();
                }
            }
            PersonalHit::DismissInbox(idx) => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.resolve_inbox_item(idx, InboxResolutionKind::Dismiss);
                    self.agent.personal_inbox_pending = st.inbox.len();
                }
            }
            PersonalHit::Refresh => {
                if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                    st.refresh();
                    st.refresh_profile();
                    self.agent.personal_inbox_pending = st.inbox.len();
                    if !matches!(st.status_note, Some((_, true))) {
                        st.status_note = Some(("已更新".into(), false));
                    }
                }
                self.request_hub_runtime(None);
            }
            PersonalHit::Close => {
                if self.is_agent_modal_embedded_in_settings() {
                    self.exit_settings_agent_subpage();
                    return;
                }
                self.agent.modal = None;
                self.focus = Focus::Agent(super::AgentFocus::Composer);
            }
        }
        self.request_redraw();
    }
}
