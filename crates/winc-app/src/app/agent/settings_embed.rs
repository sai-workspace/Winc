//! 【Winc Agent】【设置框架内嵌子页】将「设置 → AI」下的高级配置面板（API 接入与 ACP 路由、
//! 内置提示词配置、Code Mode 沙箱、系统提示词审查）直接嵌入设置卡片正文区域，避免关闭设置后
//! 再强开停靠栏并弹出独立浮窗的割裂体验。

use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::modals::AgentModal;
use super::{AgentFocus, AgentHit, App, Focus};
use crate::app::Hover;
use winc_layout::{Setting, SettingsPage};

/// 设置卡片正文区内嵌展示的 Agent 子页面类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsAgentSubpage {
    /// API 接入与模型路由（本地供应商 / ACP 后端）。
    RouteHub,
    /// 内置提示词配置（外部指令文件 / 系统开头提示词）。
    PromptConfig,
    /// Code Mode 持久 JS 沙箱配置。
    CodeMode,
    /// Web 网络搜索多供应商与密钥配置。
    Web,
    /// 当前会话系统提示词与工具暴露审查。
    SystemPrompt,
    /// Personal Bots、`Needs You` 审批收件箱与 `Up Next` 调度计划。
    PersonalBots,
}

impl SettingsAgentSubpage {
    /// 返回显示在设置标题面包屑末尾的简洁中文标题。
    ///
    /// 返回:
    /// - 对应子页的中文标题
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::RouteHub => "API 接入与模型路由",
            Self::PromptConfig => "内置提示词配置",
            Self::CodeMode => "Code Mode 沙箱",
            Self::Web => "网络搜索配置",
            Self::SystemPrompt => "系统提示词审查",
            Self::PersonalBots => "Bot、待处理与自动化",
        }
    }

    /// 返回该子页对应「设置 → AI」中的来源设置项（返回主列表时用于恢复选中行）。
    ///
    /// 返回:
    /// - 对应的 `Setting` 枚举项
    pub(crate) const fn source_setting(self) -> Setting {
        match self {
            Self::RouteHub => Setting::AgentConnect,
            Self::PromptConfig => Setting::AgentPromptConfig,
            Self::CodeMode => Setting::AgentCodeMode,
            Self::Web => Setting::AgentWebSearch,
            Self::SystemPrompt => Setting::AgentSystemPrompt,
            Self::PersonalBots => Setting::AgentPersonalBots,
        }
    }
}

impl App {
    /// 返回当前设置浮层内嵌激活的 Agent 子页面；未打开设置或未处于 AI 子页时返回 `None`。
    ///
    /// 返回:
    /// - 当前内嵌子页类型，未激活时为 `None`
    pub(crate) fn settings_agent_subpage(&self) -> Option<SettingsAgentSubpage> {
        if self.settings.open
            && self.settings.selected.page() == SettingsPage::Ai
            && !self.settings_searching()
        {
            self.agent.settings_subpage
        } else {
            None
        }
    }

    /// 判断当前 Agent 模态内容是否正作为子页嵌入在设置卡片框架内渲染。
    ///
    /// 返回:
    /// - 若处于设置内嵌渲染态则返回 `true`
    pub(crate) fn is_agent_modal_embedded_in_settings(&self) -> bool {
        self.settings_agent_subpage().is_some()
    }

    /// 进入指定设置内嵌 Agent 子页前的公共准备：确保停留在「设置 → AI」、清空搜索与底层缓存快照。
    ///
    /// 参数:
    /// - `subpage`: 目标内嵌子页类型
    pub(crate) fn enter_settings_agent_subpage(&mut self, subpage: SettingsAgentSubpage) {
        // 1. 离开可能正在编辑的普通设置输入框，并将选中行锚定回对应的 AI 设置项
        self.settings_leave_field();
        self.cancel_key_edit();
        self.set_recording(false);
        self.settings.before_search = None;
        if self.settings_searching() {
            self.settings.search.set_text("");
        }
        self.settings.selected = subpage.source_setting();
        self.settings.keyboard = false;
        self.settings.scroll_base = None;
        self.settings.scrolled_at = None;
        self.settings.cache = None;
        self.settings.motion = None;
        // 2. 标记进入设置框架内嵌子页，并清理旧的临时浮层悬停状态
        self.agent.settings_subpage = Some(subpage);
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    /// 退出设置内嵌 Agent 子页，清理其内部表单状态并平滑返回「设置 → AI」设置列表。
    ///
    /// 返回:
    /// - 原本处于内嵌子页且已退出时返回 `true`
    pub(crate) fn exit_settings_agent_subpage(&mut self) -> bool {
        let Some(subpage) = self.agent.settings_subpage.take() else {
            return false;
        };
        // 1. 释放内嵌子页占用的 AgentModal 与待加载审查标记
        self.agent.modal = None;
        self.agent.pending_system_prompt_inspect = false;
        self.hits.agent.modal_card = None;
        self.hits.agent.settings_back_rects.clear();
        // 2. 清理设置卡片缓存并把键盘焦点交还设置列表，选中来源设置项
        self.settings.scroll_base = None;
        self.settings.scrolled_at = None;
        self.settings.cache = None;
        if self.settings.open {
            self.settings.motion = None;
            self.settings.selected = subpage.source_setting();
            self.focus = Focus::Settings;
        }
        if matches!(self.pointer.hover, Hover::Agent(_)) {
            self.set_hover(Hover::None);
        }
        self.request_redraw();
        true
    }

    /// 在「设置 → AI」内嵌打开 API 接入与 ACP 路由管理子页（不关闭设置、不强开 Agent 停靠栏）。
    pub(crate) fn open_embedded_agent_route_hub(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位共享配置目录", true);
            self.request_redraw();
            return;
        };
        // 1. 切换设置卡片进入内嵌路由子页
        self.enter_settings_agent_subpage(SettingsAgentSubpage::RouteHub);
        // 2. 按当前活跃后端默认打开本地供应商或 ACP 后端页签
        if self.active_agent_backend_id() == "builtin" {
            self.open_agent_connect_modal_with_path(models_path);
        } else {
            self.open_agent_acp_modal_with_path(models_path);
        }
    }

    /// 在「设置 → AI」内嵌打开内置提示词配置子页（`/prompt-config`）。
    pub(crate) fn open_embedded_agent_prompt_config(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位共享配置目录", true);
            self.request_redraw();
            return;
        };
        self.enter_settings_agent_subpage(SettingsAgentSubpage::PromptConfig);
        self.open_agent_prompt_config_modal_with_path(models_path);
    }

    /// 在「设置 → AI」内嵌打开 Code Mode 持久沙箱配置子页（`/codemode`）。
    pub(crate) fn open_embedded_agent_codemode(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位共享配置目录", true);
            self.request_redraw();
            return;
        };
        self.enter_settings_agent_subpage(SettingsAgentSubpage::CodeMode);
        self.open_agent_codemode_modal_with_path(models_path);
    }

    /// 在「设置 → AI」内嵌打开 Web 网络搜索配置子页（/web）。
    pub(crate) fn open_embedded_agent_web(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位共享配置目录", true);
            self.request_redraw();
            return;
        };
        self.enter_settings_agent_subpage(SettingsAgentSubpage::Web);
        self.open_agent_web_modal_with_path(models_path);
    }

    /// 在「设置 → AI」内嵌打开系统提示词与工具暴露审查子页（`/system-prompt`）。
    pub(crate) fn open_embedded_agent_system_prompt(&mut self) {
        // 1. 先切入内嵌子页，清理上一子页残留的模态数据
        self.enter_settings_agent_subpage(SettingsAgentSubpage::SystemPrompt);
        if !matches!(self.agent.modal, Some(AgentModal::Inspector(_))) {
            self.agent.modal = None;
        }
        self.focus = Focus::Agent(AgentFocus::Modal);
        // 2. 有活跃会话时立即拉取快照；建连中则登记就绪后自动拉取；未启动则展示内嵌引导态
        if self.agent.transcript.session_id.is_some() {
            self.request_agent_system_prompt();
        } else if self.agent.connecting {
            self.agent.pending_system_prompt_inspect = true;
        }
        self.request_redraw();
    }

    /// 处理设置内嵌子页正文区域内的鼠标左键点击（含滚动条抓握、控件命中与输入框聚焦）。
    ///
    /// 参数:
    /// - `x`: 窗口逻辑横坐标
    /// - `y`: 窗口逻辑纵坐标
    pub(in crate::app) fn click_settings_agent_subpage(&mut self, x: f32, y: f32) {
        // 1. 优先命中内嵌子页自身的纵向滚动条
        if let Some((bar, grab)) =
            self.agent_modal_scrollbar_at(x, y, winc_theme::SCROLLBAR_HIT)
        {
            self.grab_scrollbar(bar, grab);
            return;
        }
        // 2. 命中内嵌视图中的交互控件或状态引导按钮
        if let Some(hit) = self.hits.agent.hit_at(x, y) {
            match hit {
                AgentHit::ModalClose => {
                    let _ = self.exit_settings_agent_subpage();
                }
                AgentHit::SettingsSubpageStartSession => {
                    self.start_session_for_embedded_inspector();
                }
                _ => self.handle_agent_hit_click(hit, x, y),
            }
            return;
        }
        // 3. 点击正文空白或文本输入框时同步焦点与光标选区
        self.focus = Focus::Agent(AgentFocus::Modal);
        if self.field_at(x, y) == Some(Focus::Agent(AgentFocus::Modal)) {
            self.click_field(x, y);
        }
        self.request_redraw();
    }

    /// 从设置内嵌「系统提示词审查」空态一键启动内置内核会话并在就绪后自动加载快照。
    pub(super) fn start_session_for_embedded_inspector(&mut self) {
        if !self.agent_enabled() {
            self.agent.push_toast("请先在「设置 → AI」中开启 Agent 功能", true);
            self.request_redraw();
            return;
        }
        self.agent.pending_system_prompt_inspect = true;
        if self.agent.transcript.session_id.is_some() {
            self.request_agent_system_prompt();
        } else {
            self.ensure_agent_started();
        }
        self.request_redraw();
    }

    /// 处理设置内嵌子页正文区域内的鼠标滚轮事件。
    ///
    /// 参数:
    /// - `dy`: 纵向滚动像素增量（正值向上、负值向下）
    pub(in crate::app) fn wheel_settings_agent_subpage(&mut self, dy: f32) {
        let origin = self.pointer.mouse;
        let _ = self.wheel_agent_modal_core(origin, dy, false);
    }

    /// 计算鼠标在设置内嵌子页正文区域内的悬停目标。
    ///
    /// 参数:
    /// - `x`: 窗口逻辑横坐标
    /// - `y`: 窗口逻辑纵坐标
    ///
    /// 返回:
    /// - 命中的悬停状态（滚动条、内嵌控件或无悬停）
    pub(in crate::app) fn hover_settings_agent_subpage(&self, x: f32, y: f32) -> Hover {
        if let Some((bar, _)) = self.agent_modal_scrollbar_at(x, y, winc_theme::SCROLLBAR_HIT) {
            return Hover::Scrollbar(bar);
        }
        if let Some(hit) = self.hits.agent.hit_at(x, y) {
            return Hover::Agent(hit);
        }
        Hover::None
    }

    /// 处理设置内嵌 Agent 子页激活期间的键盘输入（含 `Cmd/Ctrl+V` 粘贴与 `Esc` 逐级返回）。
    ///
    /// 参数:
    /// - `event`: 原始键盘事件
    /// - `base`: 归一化的基础键名
    /// - `cmd`: 是否按下主命令修饰键（macOS `⌘` / 其他平台 `Ctrl`）
    pub(in crate::app) fn on_key_settings_agent_subpage(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        // 1. 支持 Cmd/Ctrl+F 直接聚焦设置左侧搜索框
        if cmd && base == "f" {
            let _ = self.exit_settings_agent_subpage();
            self.focus_settings_search();
            return;
        }
        // 2. 设置模态打开时会屏蔽主快捷键表，显式放行 Cmd/Ctrl+V 粘贴到内嵌输入框
        if cmd && base == "v" {
            self.focus = Focus::Agent(AgentFocus::Modal);
            self.paste();
            return;
        }
        // 3. 有活动内嵌模态时交给 AgentModal 键盘处理器（含子视图 Esc 回退与表单快捷键）
        if self.agent.modal.is_some() {
            self.focus = Focus::Agent(AgentFocus::Modal);
            self.on_key_agent_focus(event, base, cmd);
            return;
        }
        // 4. 尚处于系统提示词加载/空态时，Esc 直接返回「设置 → AI」
        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
            let _ = self.exit_settings_agent_subpage();
        }
    }
}
