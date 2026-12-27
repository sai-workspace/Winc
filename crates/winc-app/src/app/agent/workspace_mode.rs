//! 【Winc Agent】【工作区】管理 Agent 与 IDE 模式切换，保持编辑器和会话原有状态。

use super::bot_overview::{BotOverview, BotSection};
use super::personal_panel::PersonalHubTab;
use super::{AgentFocus, App, Focus, MIN_AGENT_WIDTH};
use winc_i18n::t;
use winc_layout::SidebarView;

/// 【Winc Agent】【模式切换】按 `to_agent` 指定的目标模式返回菜单和悬停提示共用的操作名称。
pub(crate) fn switch_mode_label(to_agent: bool) -> &'static str {
    if to_agent {
        t!("agent-switch-to-agent")
    } else {
        t!("agent-switch-to-ide")
    }
}

#[derive(Default)]
pub(crate) struct WorkspaceUi {
    navigation: Option<bool>,
    tools: Option<bool>,
    ide_view: Option<(SidebarView, bool, f32)>,
    tool_width: Option<f32>,
    pub(super) editor_width: Option<f32>,
    last_doc: Option<winc_editor::DocumentId>,
    pub(crate) editor: bool,
    return_docked: bool,
    pub(crate) overview: BotOverview,
    pub(crate) usage: Option<Box<super::usage_stats::UsagePage>>,
    pub(crate) bots_collapsed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceAction {
    SwitchMode,
    ToggleEditor,
    ToggleTools,
    GitTab,
    GitScope,
    Conversations,
    Inbox,
    Schedule,
    ManageBots,
    BotSettings(Option<usize>),
    ToggleBots,
    BotChat(usize),
    Usage,
    ToggleOverview,
    Section(BotSection),
    Refresh,
    Page(bool),
    Item(u64),
    Settings,
}

impl WorkspaceAction {
    /// 【Winc Agent】【操作提示】根据 app 当前模式与选中事项返回操作说明。
    pub(crate) fn tooltip(self, app: &App) -> String {
        match self {
            Self::SwitchMode => switch_mode_label(!app.agent_workspace_mode()),
            Self::ToggleEditor if app.agent.workspace_ui.editor => "收起编辑区，返回对话",
            Self::ToggleEditor => "显示编辑区",
            Self::ToggleTools if app.panels.sidebar.visible => "收起右侧工具",
            Self::ToggleTools => "显示文件、搜索和版本管理",
            Self::GitTab if !app.git_enabled() => "启用 Git 模块并打开版本管理",
            Self::GitTab => "打开 Git 仓库和更改列表",
            Self::GitScope if app.commit_shows_others() => "仅显示当前仓库",
            Self::GitScope => "显示所有仓库的更改",
            Self::Conversations => "返回对话",
            Self::Inbox => "打开待处理的审批与提问",
            Self::Schedule => "查看自动化与计划",
            Self::BotSettings(_) => "打开此 Bot 的设置",
            Self::ManageBots => "创建和管理 Bot",
            Self::Usage => t!("agent-usage-tip"),
            Self::BotChat(_) => "打开主聊天",
            Self::ToggleBots => "展开或收起 Bot",
            Self::ToggleOverview => "显示或隐藏当前 Bot 的事项",
            Self::Section(BotSection::Items) => "当前 Bot 的事项",
            Self::Section(BotSection::Inbox) => "当前 Bot 的待处理请求",
            Self::Section(BotSection::Schedule) => "当前 Bot 的自动化计划",
            Self::Refresh => "刷新当前 Bot 的事项",
            Self::Page(true) => "下一页",
            Self::Page(false) => "上一页",
            Self::Item(_) => "查看事项详情",
            Self::Settings => "打开设置",
        }
        .to_owned()
    }
}

impl App {
    /// 【Winc Agent】【工作区】无参数，返回本窗口是否使用 Agent 优先布局。
    pub(crate) fn agent_workspace_mode(&self) -> bool {
        self.agent.open && self.agent.maximized && !self.is_settings_window()
    }

    /// 【Winc Agent】【权限状态】无参数，返回当前会话在状态栏和提示中的权限名称。
    pub(crate) fn agent_mode_label(&self) -> &str {
        let mode = self.agent.current_mode.as_str();
        match super::commands::canonical_mode_group(mode) {
            Some("default") => "默认审批",
            Some("yolo") => "完全放行",
            Some("plan") => "规划模式",
            Some("accept-edits") => "自动接受修改",
            _ if mode.is_empty() => "默认审批",
            _ => mode,
        }
    }

    /// 【Winc Agent】【三栏布局】按窗口宽度 width 返回左侧导航和右侧工具的占用宽度。
    pub(in crate::app) fn prepare_agent_tools(&mut self, width: f32) -> (f32, f32) {
        self.sync_agent_git_workspace();
        let doc = self.editor.active().map(|d| d.id);
        let bot = self.agent.active_bot.is_some() && self.agent.child_view.is_none();
        let ui = &mut self.agent.workspace_ui;
        let side = &mut self.panels.sidebar;
        // 1. 保存 IDE 原始侧栏，文件树、搜索与提交共用独立的右栏
        if ui.ide_view.is_none() {
            ui.ide_view = Some((side.view, side.visible, side.width));
            side.view = SidebarView::Files;
            side.view_slide = None;
            side.motion = None;
        } else if doc != ui.last_doc {
            ui.editor = doc.is_some();
            if ui.editor && width < 620.0 {
                ui.navigation = Some(false);
                ui.tools = Some(false);
            }
        }
        ui.last_doc = doc;
        // 2. 宽屏左右对称，窄屏优先留出对话空间，手动打开时使用单栏
        let compact = width < 620.0;
        let flank = (width * 0.16).round().clamp(252.0, 378.0);
        let tools =
            ui.tools.unwrap_or(width >= 1000.0) && !(bot && ui.overview.shown(width - flank));
        // 3. 【Winc Agent】【并排阅读】空间不足时优先收起自动显示的侧栏，保留显式打开的工具
        let split = super::MIN_AGENT_WIDTH + super::AGENT_EDITOR_MIN_WIDTH
            + winc_theme::ISLAND_GAP + 2.0 * winc_theme::ISLAND_MARGIN;
        let tools = tools && (!ui.editor || ui.tools == Some(true) || width >= flank + split);
        let nav_room = width - if tools { flank } else { 0.0 };
        let nav = ui.navigation.unwrap_or(!compact && (!ui.editor || nav_room >= flank + split))
            && !(tools && width < 900.0);
        let left = if !nav {
            0.0
        } else if compact {
            width
        } else {
            flank
        };
        let reserve = if ui.editor && width - left >= split + winc_theme::MIN_PANEL_WIDTH {
            split
        } else {
            336.0
        };
        let max = (width - left - reserve).max(winc_theme::MIN_PANEL_WIDTH);
        side.width = ui.tool_width.unwrap_or(flank).min(max);
        side.visible = tools;
        let right = if !tools {
            0.0
        } else if compact {
            width
        } else {
            side.width
        };
        (left, right)
    }

    /// 【Winc Agent】【工具宽度】保存右栏当前拖动宽度，不覆盖 IDE 偏好，无参数和返回值。
    pub(in crate::app) fn remember_agent_tool_width(&mut self) {
        self.agent.workspace_ui.tool_width = Some(self.panels.sidebar.width);
    }

    /// 【Winc Agent】【工具开关】show 控制右栏，窄屏自动收起左栏，无返回值。
    pub(in crate::app) fn set_agent_tools(&mut self, show: bool) {
        let ui = &mut self.agent.workspace_ui;
        ui.tools = Some(show);
        if show {
            ui.overview.visible = Some(false);
        } else if self.focus_in_sidebar() {
            self.focus = self.agent_content_focus();
        }
        self.relayout();
        self.request_redraw();
    }

    /// 【Winc Agent】【侧栏状态】无参数，返回保存工作区时使用的 IDE 侧栏可见性。
    pub(in crate::app) fn ide_sidebar_visible(&self) -> bool {
        self.agent
            .workspace_ui
            .ide_view
            .map_or(self.panels.sidebar.visible, |(_, visible, _)| visible)
    }

    /// 【Winc Agent】【工具侧栏】退出工作区时恢复 IDE 的视图，无参数和返回值。
    pub(super) fn restore_ide_view(&mut self) {
        self.sync_agent_git_workspace();
        let ui = &mut self.agent.workspace_ui;
        if let Some((view, visible, width)) = ui.ide_view.take() {
            self.panels.sidebar.width = width;
            self.panels.sidebar.visible = visible;
            self.panels.sidebar.view = view;
            self.panels.sidebar.view_slide = None;
        }
        ui.tools = None;
        ui.editor = false;
        ui.navigation = None;
    }

    /// 【Winc Agent】【导航】按 show 打开或收起原生工具侧栏，无返回值。
    pub(in crate::app) fn set_agent_navigation(&mut self, show: bool) {
        if self.layout.window.w < 900.0 && show {
            self.agent.workspace_ui.tools = Some(false);
            self.agent.workspace_ui.overview.visible = Some(false);
        }
        self.agent.workspace_ui.navigation = Some(show);
        if !show && self.focus == Focus::Agent(AgentFocus::SidebarFilter) {
            self.focus = self.agent_content_focus();
        }
        self.relayout();
        self.request_redraw();
    }

    /// 【Winc Agent】【编辑器】根据 show 显示文件或返回对话，保留当前标签和草稿，无返回值。
    pub(in crate::app) fn set_workspace_editor(&mut self, show: bool) {
        self.agent.workspace_ui.usage = None;
        self.show_workspace_content(show);
    }

    /// 【Winc Agent】【主区布局】根据 show 分配编辑区和主区域，单栏时收起导航与工具栏，无返回值。
    pub(super) fn show_workspace_content(&mut self, show: bool) {
        self.agent.workspace_ui.editor = show;
        if self.layout.window.w < 620.0 {
            self.agent.workspace_ui.tools = Some(false);
            self.agent.workspace_ui.navigation = Some(false);
        }
        self.set_focus(if show {
            Focus::Editor
        } else {
            self.agent_content_focus()
        });
        self.relayout();
        self.request_redraw();
    }

    /// 【Winc Agent】【切换模式】无参数，复用窗口现有最大化命令切换两种工作区，无返回值。
    pub(crate) fn toggle_agent_maximize(&mut self) {
        self.set_agent_workspace_mode(!self.agent_workspace_mode());
    }

    /// 【Winc Agent】【打开引用】无参数，宽屏下保留旁边的聊天以便继续核对文件，无返回值。
    pub(super) fn reveal_agent_editor(&mut self) {
        if self.agent_workspace_mode() {
            self.set_workspace_editor(true);
        }
    }

    /// 【Winc Agent】【切换模式】enabled 指定是否优先显示对话，同步保存窗口偏好，无返回值。
    pub(crate) fn set_agent_workspace_mode(&mut self, enabled: bool) {
        if self.is_settings_window() {
            return;
        }
        self.agent.workspace_ui.usage = None;
        // 【Winc Agent】【退出工作区】离开时关闭导航页，避免回到 IDE 后页面变成独立弹窗
        if !enabled && self.hub_page().is_some() {
            self.close_agent_modal();
        }
        if enabled {
            self.agent.workspace_ui.return_docked = self.agent.open;
            if !self.agent.open {
                self.open_agent();
            }
        }
        self.agent.maximized = enabled;
        self.agent.motion = None;
        self.agent.grow = None;
        self.agent.workspace_ui.navigation = None;
        if enabled {
            self.focus = self.agent_content_focus();
        } else {
            self.restore_ide_view();
            self.agent.hide_welcome_editor = false;
            // 1. 【Winc Agent】【恢复编辑器】窗口过窄时不保留停靠面板，避免其再次占满编辑区
            let reserved = if self.panels.sidebar.visible {
                self.panels.sidebar.width
            } else {
                0.0
            };
            let room = self.layout.window.w
                - reserved
                - 2.0 * winc_theme::ISLAND_MARGIN
                - winc_theme::ISLAND_GAP;
            self.agent.open = self.agent.workspace_ui.return_docked
                && room >= MIN_AGENT_WIDTH + super::AGENT_EDITOR_MIN_WIDTH;
            self.focus = Focus::Editor;
        }
        let open = self.agent.open;
        self.update_state(move |state| {
            state.agent_open = open;
            state.agent_maximized = enabled;
            if !enabled {
                state.agent_hide_welcome = false;
            }
        });
        self.refresh_bot_overview(true);
        self.relayout();
        self.request_redraw();
    }

    /// 【Winc Agent】【恢复模式】无参数，按持久化状态恢复窗口，不在独立设置窗口启动会话，无返回值。
    pub(in crate::app) fn restore_agent_for_window(&mut self) {
        if self.frame.bench.silent() || self.is_settings_window() {
            return;
        }
        if let Some(w) = self.state.agent_width
            && w >= MIN_AGENT_WIDTH
        {
            self.agent.width = w;
        }
        self.agent.dock_left = self.state.agent_dock_left;
        self.agent.hide_welcome_editor = self.state.agent_hide_welcome;
        self.agent.workspaces = self.state.agent_workspaces.clone();
        if self.config.agent_enabled == Some(true) || self.state.agent_open {
            self.agent.activated = true;
        }
        if self.state.agent_open {
            self.agent.open = true;
            self.agent.maximized = self.state.agent_maximized;
            self.agent.motion = None;
            self.agent.grow = None;
            if !cfg!(test) {
                self.ensure_agent_started();
                if !self.agent.code_mode_loaded {
                    self.refresh_cached_agent_code_mode();
                }
                if self.agent.recent_sessions.is_empty() {
                    self.request_async_session_discovery(false);
                }
                self.refresh_agent_sidebar_bots_disk_only();
            }
            if self.agent.maximized {
                self.focus = Focus::Agent(AgentFocus::Composer);
            }
        }
        self.relayout();
    }

    /// 【Winc Agent】【会话导航】根据 hit 返回对应聊天，单栏模式同时收起导航，无返回值。
    pub(super) fn settle_workspace_navigation(&mut self, hit: super::AgentHit) {
        use super::AgentHit as H;
        if matches!(
            hit,
            H::SidebarBot(_)
                | H::Workspace(WorkspaceAction::BotChat(_))
                | H::ThreadSelect(_)
                | H::RecentResume(_)
                | H::HeaderNewThread
                | H::SidebarWorkspaceNewThread(_)
        ) {
            self.close_agent_usage();
            if self.agent_workspace_mode()
                && (self.layout.window.w < 620.0 || self.layout.agent.w == 0.0)
            {
                self.set_workspace_editor(false);
            }
        }
    }

    /// 【Winc Agent】【工作区操作】根据 action 分发导航、模式和 Bot 操作，无返回值。
    pub(super) fn handle_workspace_action(&mut self, action: WorkspaceAction) {
        use WorkspaceAction as A;
        if matches!(action, A::Inbox | A::Schedule | A::ManageBots | A::Settings) {
            self.set_workspace_editor(false);
        }
        match action {
            A::GitTab => {
                // 1. 【Winc Agent】【版本管理】仅在主动点击 Git 后启用模块，沿用原生扫描和仓库选择
                if !self.git_enabled() {
                    self.settings_toggle(winc_layout::Setting::GitModule);
                }
                self.set_agent_tools(true);
                self.show_commit();
            }
            A::GitScope => {
                if self.commit_shown() && self.git.repositories.len() > 1 {
                    self.toggle_all_repositories();
                }
            }
            A::ToggleTools => self.set_agent_tools(!self.panels.sidebar.visible),
            A::Conversations => self.set_workspace_editor(false),
            A::ToggleEditor => self.set_workspace_editor(!self.agent.workspace_ui.editor),
            A::SwitchMode => self.toggle_agent_maximize(),
            A::BotSettings(index) => {
                let id = match index {
                    Some(i) => self.agent.sidebar_bots.get(i).map(|b| b.bot_id.clone()),
                    None => self.agent.active_bot.as_ref().map(|(id, _)| id.clone()),
                };
                if let Some(id) = id {
                    self.open_bot_preferences(id)
                }
            }
            A::ManageBots => self.open_agent_personal_hub(PersonalHubTab::Bots),
            A::Inbox => self.open_agent_personal_hub(PersonalHubTab::Inbox),
            A::Schedule => self.open_agent_personal_hub(PersonalHubTab::Schedule),
            A::Settings => self.open_agent_personal_hub(PersonalHubTab::Settings),
            A::Usage => self.open_agent_usage_stats(),
            A::BotChat(idx) => {
                self.click_agent_sidebar_bot(idx);
                self.set_workspace_editor(false);
            }
            A::ToggleBots => {
                self.agent.workspace_ui.bots_collapsed = !self.agent.workspace_ui.bots_collapsed
            }
            A::ToggleOverview => {
                let width = self.hits.agent.main_area.w;
                let tools_visible = self.panels.sidebar.visible;
                let panel = &mut self.agent.workspace_ui.overview;
                panel.visible =
                    Some(tools_visible || !panel.shown(width + self.hits.agent.overview_width));
                if panel.visible == Some(true) {
                    self.refresh_bot_overview(true);
                }
                self.relayout();
            }
            A::Section(section) => {
                let panel = &mut self.agent.workspace_ui.overview;
                panel.section = section;
                panel.selected = None;
                panel.page = 0;
                self.refresh_bot_overview(true);
            }
            A::Refresh => self.refresh_bot_overview(true),
            A::Page(next) => {
                let panel = &mut self.agent.workspace_ui.overview;
                panel.page = if next {
                    panel.page.saturating_add(1)
                } else {
                    panel.page.saturating_sub(1)
                };
                panel.selected = None;
            }
            A::Item(id) => {
                let panel = &mut self.agent.workspace_ui.overview;
                panel.selected = (panel.selected != Some(id)).then_some(id);
            }
        }
        self.request_redraw();
    }
}
