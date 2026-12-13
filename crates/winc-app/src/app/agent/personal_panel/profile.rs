//! 【Winc Agent】【Bot 设置】用档案标识定位当前 Bot，独立维护子页面和返回位置。

use super::*;
use winc_agent::kernel::personal::preferences::Note;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Home,
    Identity,
    Model,
    Permission,
    Computer,
    Projects,
    Upkeep,
    Inactivity,
    Soul,
    Memory,
    Connectors,
    Ask,
    Tools,
    Skills,
    Skill,
    Share,
    Archive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preference {
    Back,
    Open(Section),
    Focus(bool),
    Save,
    ChooseProject(usize),
    ChooseModel(Option<usize>),
    ConfirmFull,
    Tool(&'static str),
    DefaultTools,
    Skill(usize),
    NewSkill,
    Toggle(Switch),
    Days(u16),
    Archive,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Wechat,
    Sharing,
    Muted,
    Decisions,
    Completed,
    Errors,
    CatchUp,
    Weekdays,
}

#[derive(Default)]
pub(crate) struct ProfilePage {
    pub id: String,
    pub section: Section,
    pub skills: Vec<String>,
    pub projects: Vec<std::path::PathBuf>,
    pub models: Vec<String>,
    pub backups: usize,
    pub first: TextField,
    pub second: TextField,
    pub focus: Option<bool>,
    pub original: Option<String>,
    pub selected_skill: Option<String>,
    pub settings_scroll: f32,
    pub list_scroll: f32,
    pub max_scroll: f32,
}

impl ProfilePage {
    /// 【Winc Agent】【工具预览】用草稿和当前档案 cfg 计算协调器限制，返回生效的工具标识。
    pub(crate) fn tool_preview(&self, cfg: &BotConfig) -> Vec<String> {
        let mut preview = cfg.clone();
        preview.coordinator_self_deny = self
            .first
            .text()
            .split([',', '，', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        winc_agent::kernel::personal::effective_coordinator_self_deny(&preview)
    }

    /// 【Winc Agent】【输入框】返回当前正文是否支持多行，无参数。
    pub(crate) fn multiline(&self) -> bool {
        matches!(
            self.section,
            Section::Soul | Section::Memory | Section::Skill | Section::Projects | Section::Ask
        )
    }

    /// 【Winc Agent】【编辑焦点】参数 second 区分首项与次项，返回对应文本框。
    pub(super) fn field(&self, second: bool) -> &TextField {
        if second { &self.second } else { &self.first }
    }

    /// 【Winc Agent】【编辑焦点】参数 second 区分首项与次项，返回可编辑文本框。
    pub(super) fn field_mut(&mut self, second: bool) -> &mut TextField {
        if second {
            &mut self.second
        } else {
            &mut self.first
        }
    }

    /// 【Winc Agent】【编辑笔记】无参数，按页面返回固定笔记目标。
    pub(super) fn note(&self) -> Option<Note<'_>> {
        match self.section {
            Section::Soul => Some(Note::Soul),
            Section::Memory => Some(Note::Memory),
            Section::Skill => Some(Note::Skill(
                self.selected_skill
                    .as_deref()
                    .unwrap_or_else(|| self.second.text().trim()),
            )),
            _ => None,
        }
    }
}

impl PersonalHubModalState {
    /// 【Winc Agent】【档案定位】无参数，返回当前设置对应的最新列表下标。
    pub(crate) fn profile_index(&self) -> Option<usize> {
        self.bots
            .iter()
            .position(|b| b.config.id == self.profile.id)
    }

    /// 【Winc Agent】【进入设置】接收 Bot 标识 id，绑定专属技能、备份和页面位置，无返回值。
    pub(super) fn show_profile(&mut self, id: String) {
        let Some(i) = self.bots.iter().position(|b| b.config.id == id) else {
            self.status_note = Some(("找不到该 Bot，请刷新".into(), true));
            return;
        };
        self.profile = ProfilePage {
            id,
            list_scroll: self.scroll,
            ..Default::default()
        };
        self.expanded = Some(i);
        self.create_focused = false;
        self.field = None;
        self.scroll = 0.0;
        self.status_note = None;
        self.confirm = None;
        self.refresh_profile();
    }

    /// 【Winc Agent】【刷新资料】无参数，加载当前机器人的技能和备份数，无返回值。
    pub(super) fn refresh_profile(&mut self) {
        let page = &mut self.profile;
        if page.id.is_empty() {
            return;
        }
        page.skills = self
            .scheduler
            .bots
            .skill_names(&page.id)
            .unwrap_or_default();
        page.backups = self
            .scheduler
            .bots
            .list_memory_backups(&page.id)
            .map_or(0, |rows| rows.len());
    }

    /// 【Winc Agent】【返回导航】无参数，逐级退出并恢复上一页滚动位置，返回是否处理。
    pub(crate) fn profile_back(&mut self) -> bool {
        use Section::*;
        if self.profile.id.is_empty() {
            return false;
        }
        self.confirm = None;
        self.status_note = None;
        let page = &mut self.profile;
        page.focus = None;
        self.scroll = 0.0;
        match page.section {
            Home => {
                self.scroll = page.list_scroll;
                self.profile = ProfilePage::default();
                self.expanded = None;
            }
            Skill => page.section = Skills,
            _ => {
                self.scroll = page.settings_scroll;
                page.section = Home;
            }
        }
        true
    }

    /// 【Winc Agent】【设置导航】根据 section 与可选技能名 skill 加载编辑数据，失败保留原页面，无返回值。
    fn visit(&mut self, section: Section, skill: Option<String>) {
        let Some(i) = self.profile_index() else {
            return;
        };
        let cfg = &self.bots[i].config;
        let mut next = ProfilePage {
            section,
            selected_skill: skill,
            ..Default::default()
        };
        use Section::*;
        let (first, second) = match section {
            Identity => (cfg.name.clone(), cfg.description.clone()),
            Projects => (
                cfg.workspaces
                    .iter()
                    .map(|path| path.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\n"),
                String::new(),
            ),
            Ask => (cfg.who_can_ask.join("\n"), String::new()),
            Upkeep => (
                cfg.memory_upkeep.hour_utc.to_string(),
                cfg.look_around.interval_hours.to_string(),
            ),
            Tools => (cfg.coordinator_self_deny.join(", "), String::new()),
            Computer => (
                cfg.max_concurrent_workers.to_string(),
                cfg.max_daily_worker_spawns.to_string(),
            ),
            Skill if next.selected_skill.is_none() => (String::new(), String::new()),
            Soul | Memory | Skill => {
                let store = &self.scheduler.bots;
                match store.owner_note(&cfg.id, next.note().unwrap(), &self.scheduler.secrets) {
                    Ok(old) => {
                        next.original = old.clone();
                        (old.unwrap_or_default(), String::new())
                    }
                    Err(e) => {
                        self.status_note = Some((e.to_string(), true));
                        return;
                    }
                }
            }
            _ => (String::new(), String::new()),
        };
        let page = &mut self.profile;
        if page.section == Home {
            page.settings_scroll = self.scroll
        }
        page.section = section;
        page.original = next.original;
        page.selected_skill = next.selected_skill;
        page.first = if page.multiline() {
            TextField::multiline().keeping_tabs()
        } else {
            TextField::default()
        };
        page.second = TextField::default();
        page.first.set_text(&first);
        if page.multiline() {
            page.first.set_caret(0, false);
        }
        page.second.set_text(&second);
        page.focus = match section {
            Identity | Projects | Ask | Upkeep | Computer | Soul | Memory => Some(false),
            Skill => Some(page.selected_skill.is_none()),
            _ => None,
        };
        page.max_scroll = 0.0;
        self.scroll = 0.0;
        self.confirm = None;
        self.status_note = None;
    }

    /// 【Winc Agent】【偏好更新】处理 action 对应的页面和单项切换，返回是否需要刷新联系人。
    fn change_profile(&mut self, action: Preference) -> bool {
        use Preference as P;
        let Some(i) = self.profile_index() else {
            return false;
        };
        let mut cfg = self.bots[i].config.clone();
        let prefs = &mut cfg.preferences;
        match action {
            P::Open(section) => self.visit(section, None),
            P::Back => {
                self.profile_back();
            }
            P::Focus(second) => self.profile.focus = Some(second),
            P::NewSkill => self.visit(Section::Skill, None),
            P::Skill(index) => {
                if let Some(name) = self.profile.skills.get(index).cloned() {
                    self.visit(Section::Skill, Some(name))
                }
            }
            P::ChooseProject(n) => {
                if let Some(project) = self.profile.projects.get(n) {
                    let value = project.to_string_lossy();
                    let mut list = self
                        .profile
                        .first
                        .text()
                        .lines()
                        .map(str::to_owned)
                        .collect::<Vec<_>>();
                    if list.iter().any(|s| s == &value) {
                        list.retain(|s| s != &value)
                    } else {
                        list.push(value.into_owned())
                    }
                    self.profile.first.set_text(&list.join("\n"));
                }
            }
            P::ChooseModel(index) => {
                if self.profile.section != Section::Model {
                    return false;
                }
                // 1. 【Winc Agent】【启动模型】只接受当前目录内的选项，空选择明确恢复内核默认
                let model = match index {
                    Some(n) => {
                        let Some(key) = self.profile.models.get(n) else {
                            return false;
                        };
                        Some(key.clone())
                    }
                    None => None,
                };
                if cfg.model == model {
                    return false;
                }
                // 2. 保存成功后从档案刷新选中行，不中断运行中的任务
                cfg.model = model;
                if self.persist(cfg) {
                    self.status_note = Some(("已保存，下次启动此 Bot 时生效".into(), false));
                    return true;
                }
            }
            P::Tool(tool) => {
                if self.profile.section != Section::Tools
                    || cfg.role_mode != BotRoleMode::Coordinator
                {
                    return false;
                }
                let mut list = self.profile.tool_preview(&cfg);
                if list.iter().any(|s| s == tool) {
                    list.retain(|s| s != tool);
                    if list.is_empty() {
                        self.status_note = Some((
                            "协调器至少保留一项限制。若无需限制，可切换为直连。".into(),
                            true,
                        ));
                        return false;
                    }
                } else {
                    list.push(tool.to_owned());
                }
                self.profile.first.set_text(&list.join(", "));
                self.status_note = None;
            }
            P::DefaultTools => {
                self.profile.first.set_text("");
                self.status_note = None;
            }
            P::ConfirmFull => {
                let mode = BotPermissionMode::FullAccess;
                if self.profile.section == Section::Permission
                    && self.confirm == Some(PersonalHit::SetBotMode(i, mode))
                {
                    self.confirm = None;
                    cfg.permission_mode = mode;
                    return self.persist(cfg);
                }
            }
            P::Days(days) => {
                prefs.inactive_days = days;
                if self.persist(cfg) {
                    self.profile_back();
                    return true;
                }
            }
            P::Toggle(key) => {
                let value = match key {
                    Switch::Wechat => &mut prefs.wechat_enabled,
                    Switch::Sharing if cfg.who_can_ask.is_empty() => {
                        self.visit(Section::Ask, None);
                        return false;
                    }
                    Switch::Sharing => &mut prefs.sharing_paused,
                    Switch::Muted => &mut prefs.notifications.muted,
                    Switch::Decisions => &mut prefs.notifications.decisions,
                    Switch::Completed => &mut prefs.notifications.completed,
                    Switch::Errors => &mut prefs.notifications.errors,
                    Switch::CatchUp => &mut cfg.memory_upkeep.catch_up_on_wake,
                    Switch::Weekdays => &mut cfg.look_around.weekdays_only,
                };
                *value = !*value;
                return self.persist(cfg);
            }
            P::Save => return self.save_profile(cfg),
            P::Archive => return self.archive_profile(cfg),
        }
        false
    }
}

impl App {
    /// 【Winc Agent】【直达设置】按联系人标识 id 打开设置，不改变当前聊天，无返回值。
    pub(in crate::app::agent) fn open_bot_preferences(&mut self, id: String) {
        self.set_workspace_editor(false);
        self.open_agent_personal_hub(PersonalHubTab::Bots);
        if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
            st.show_profile(id)
        }
    }

    /// 【Winc Agent】【设置操作】按 action 执行设置变更，x、y 为输入框点击位置，无返回值。
    pub(super) fn profile_action(&mut self, action: Preference, x: f32, y: f32) {
        let launch =
            (action == Preference::Open(Section::Model)).then(|| self.agent_launch_config());
        let builtin = self.active_agent_is_builtin()
            || (self.agent.active_backend == "daemon" && self.agent.active_bot.is_some());
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        if action == Preference::Open(Section::Projects) {
            let dirs = self
                .agent_workspace_items()
                .into_iter()
                .map(|ws| ws.path)
                .collect();
            if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                st.profile.projects = dirs;
            }
        } else if action == Preference::Open(Section::Model) {
            st.profile.models = self
                .agent
                .config_options
                .iter()
                .find(|o| builtin && (o.id == "model" || o.category == "model"))
                .map(|o| {
                    o.options
                        .iter()
                        .map(|choice| choice.value.clone())
                        .collect()
                })
                .unwrap_or_default();
            // 1. 【Winc Agent】【启动模型】没有前台内核时读取本地已配置模型
            if st.profile.models.is_empty()
                && let Some(launch) = launch
            {
                st.profile.models = winc_agent::kernel::config::ModelRegistry::load(&launch)
                    .sorted_models()
                    .into_iter()
                    .filter(|model| model.is_configured())
                    .map(|model| model.full_key())
                    .collect();
            }
        }
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        self.focus = Focus::Agent(super::super::AgentFocus::Modal);
        if action == Preference::Open(Section::Archive) {
            st.change_profile(action);
            self.request_hub_runtime(None);
            return;
        }
        if st.change_profile(action) {
            let id = st.profile.id.clone();
            if let Some((active, name)) = &mut self.agent.active_bot
                && *active == id
                && let Some(i) = st.profile_index()
            {
                name.clone_from(&st.bots[i].config.name);
            }
            let bots = st.bots.clone();
            let runtime = st.runtime_by_bot.clone();
            self.sync_agent_sidebar_bots_from_hub(&bots, &runtime);
            self.refresh_bot_overview(true);
        } else if matches!(action, Preference::Focus(_)) {
            self.click_field(x, y);
        }
    }
}
