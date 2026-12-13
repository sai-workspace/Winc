//! 【Winc Agent】【工作区】管理 Agent 与 IDE 模式切换，保持编辑器和会话原有状态。

use super::bot_overview::{BotOverview, BotSection};
use super::personal_panel::PersonalHubTab;
use super::{AgentFocus, App, Focus, MIN_AGENT_WIDTH};
use crate::layout::SidebarView;

#[derive(Default)]
pub(crate) struct WorkspaceUi {
    navigation: Option<bool>,
    ide_view: Option<(SidebarView, bool)>,
    last_doc: Option<winc_editor::DocumentId>,
    pub(crate) editor: bool,
    return_docked: bool,
    pub(crate) overview: BotOverview,
    pub(crate) bots_collapsed: bool,
    pub(crate) filters: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspaceAction {
    SwitchMode,
    ToggleEditor,
    Inbox,
    Schedule,
    ManageBots,
    ToggleBots,
    Filters,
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
            Self::SwitchMode if app.agent_workspace_mode() => "切换到 IDE 模式",
            Self::SwitchMode => "切换到 Agent 模式",
            Self::ToggleEditor if app.agent.workspace_ui.editor => "收起编辑区，返回对话",
            Self::ToggleEditor => "显示编辑区",
            Self::Inbox => "打开待处理的审批与提问",
            Self::Schedule => "查看自动化与计划",
            Self::ManageBots => "创建和管理 Bot",
            Self::Filters => "按后端筛选对话",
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

    /// 【Winc Agent】【工具侧栏】按窗口宽度 width 调整导航，返回侧栏应占用的比例。
    pub(in crate::app) fn prepare_agent_tools(&mut self, width: f32) -> f32 {
        let doc = self.editor.active().map(|d| d.id);
        let ui = &mut self.agent.workspace_ui;
        // 1. 临时借用原生视图，保留 IDE 的侧栏开关和宽度
        if ui.ide_view.is_none() {
            ui.ide_view = Some((self.panels.sidebar.view, self.panels.sidebar.visible));
            self.panels.sidebar.view = SidebarView::Agent;
            self.panels.sidebar.view_slide = None;
            self.panels.sidebar.motion = None;
        } else if doc != ui.last_doc {
            // 2. 打开文件、搜索结果或差异时显示编辑器，最后一个标签关闭后回到对话
            ui.editor = doc.is_some();
            if ui.editor && width < 620.0 {
                ui.navigation = Some(false);
            }
        }
        ui.last_doc = doc;
        let shown = ui.navigation.unwrap_or(width >= 620.0);
        self.panels.sidebar.visible = shown;
        if shown { 1.0 } else { 0.0 }
    }

    /// 【Winc Agent】【侧栏状态】无参数，返回保存工作区时使用的 IDE 侧栏可见性。
    pub(in crate::app) fn ide_sidebar_visible(&self) -> bool {
        self.agent
            .workspace_ui
            .ide_view
            .map_or(self.panels.sidebar.visible, |(_, visible)| visible)
    }

    /// 【Winc Agent】【工具侧栏】退出工作区时恢复 IDE 的视图，无参数和返回值。
    pub(super) fn restore_ide_view(&mut self) {
        let ui = &mut self.agent.workspace_ui;
        if let Some((view, visible)) = ui.ide_view.take() {
            self.panels.sidebar.visible = visible;
            self.panels.sidebar.view = view;
            self.panels.sidebar.view_slide = None;
        }
        ui.editor = false;
        ui.navigation = None;
    }

    /// 【Winc Agent】【导航】按 show 打开或收起原生工具侧栏，无返回值。
    pub(in crate::app) fn set_agent_navigation(&mut self, show: bool) {
        if self.layout.window.w < 620.0 && show {
            self.agent.workspace_ui.overview.visible = Some(false);
        }
        self.agent.workspace_ui.navigation = Some(show);
        if !show
            && (self.focus_in_sidebar() || self.focus == Focus::Agent(AgentFocus::SidebarFilter))
        {
            self.focus = Focus::Agent(AgentFocus::Composer);
        }
        self.relayout();
        self.request_redraw();
    }

    /// 【Winc Agent】【编辑器】根据 show 显示文件或返回对话，保留当前标签和草稿，无返回值。
    pub(in crate::app) fn set_workspace_editor(&mut self, show: bool) {
        self.agent.workspace_ui.editor = show;
        if self.layout.window.w < 620.0 {
            self.agent.workspace_ui.navigation = Some(false);
        }
        self.set_focus(if show {
            Focus::Editor
        } else {
            Focus::Agent(AgentFocus::Composer)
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
            self.focus = Focus::Agent(AgentFocus::Composer);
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
                - 2.0 * crate::theme::ISLAND_MARGIN
                - crate::theme::ISLAND_GAP;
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

    /// 【Winc Agent】【窄屏导航】根据 hit 判断选择目标后是否恢复聊天区，无返回值。
    pub(super) fn settle_workspace_navigation(&mut self, hit: super::AgentHit) {
        use super::AgentHit as H;
        if self.agent_workspace_mode()
            && self.layout.window.w < 620.0
            && matches!(
                hit,
                H::SidebarBot(_)
                    | H::ThreadSelect(_)
                    | H::RecentResume(_)
                    | H::HeaderNewThread
                    | H::SidebarWorkspaceNewThread(_)
            )
        {
            self.set_agent_navigation(false);
        }
    }

    /// 【Winc Agent】【工作区操作】根据 action 分发导航、模式和 Bot 操作，无返回值。
    pub(super) fn handle_workspace_action(&mut self, action: WorkspaceAction) {
        use WorkspaceAction as A;
        match action {
            A::ToggleEditor => self.set_workspace_editor(!self.agent.workspace_ui.editor),
            A::SwitchMode => self.toggle_agent_maximize(),
            A::ManageBots => self.open_agent_personal_hub(PersonalHubTab::Bots),
            A::Inbox => self.open_agent_personal_hub(PersonalHubTab::Inbox),
            A::Schedule => self.open_agent_personal_hub(PersonalHubTab::Schedule),
            A::Settings => self.open_settings(),
            A::Filters => {
                if self.agent.sidebar_backend_filter.take().is_some() {
                    self.agent.workspace_ui.filters = false;
                } else {
                    self.agent.workspace_ui.filters = !self.agent.workspace_ui.filters;
                }
                self.agent.thread_list_scroll = 0.0;
            }
            A::ToggleBots => {
                self.agent.workspace_ui.bots_collapsed = !self.agent.workspace_ui.bots_collapsed
            }
            A::ToggleOverview => {
                let width = self.hits.agent.main_area.w;
                let panel = &mut self.agent.workspace_ui.overview;
                panel.visible = Some(!panel.shown(width + self.hits.agent.overview_width));
                if panel.visible == Some(true) {
                    self.refresh_bot_overview(true);
                }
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
