//! 【Winc Agent】【用量统计】管理本机会话统计的后台读取、时间筛选和趋势选择。

use std::path::PathBuf;

use winc_agent::usage_stats::{Period, UsageLoader};
use winit::keyboard::{Key, NamedKey};

use super::connect::store_path::resolve_winc_launch_storage_paths;
use super::{AgentFocus, AgentModal, App, Focus, UserEvent};

/// 面板关闭时一并丢弃对应接收端，迟到的后台结果不会写入重新打开的面板。
#[derive(Default)]
pub(crate) struct UsagePanel {
    pub(in crate::app) root: Option<PathBuf>,
    pub(crate) loader: UsageLoader,
    pub(crate) period: Period,
    pub(crate) selected: Option<usize>,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
    pub(crate) viewport: f32,
}

/// 用量统计面板内部的点击目标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UsageAction {
    Period(Period),
    Bucket(usize),
    Refresh,
}

impl App {
    /// 【Winc Agent】【打开统计】无参数，打开本地历史统计并将键盘焦点移到面板，无返回值。
    pub(crate) fn open_agent_usage_stats(&mut self) {
        // 1. 按启动时的便携目录或全局目录定位会话，离屏测试使用独立目录
        let root = self.link.proxy.as_ref().map(|_| {
            resolve_winc_launch_storage_paths()
                .sessions_dir
                .unwrap_or_else(winc_agent::paths::kernel_sessions_dir)
        });
        self.agent.modal = Some(AgentModal::Usage(Box::new(UsagePanel {
            root,
            ..Default::default()
        })));
        self.focus = Focus::Agent(AgentFocus::Modal);
        self.refresh_agent_usage();
        self.request_redraw();
    }

    /// 【Winc Agent】【刷新统计】无参数，从当前面板绑定的会话目录读取用量，完成后唤醒事件循环，无返回值。
    pub(in crate::app) fn refresh_agent_usage(&mut self) {
        let Some(AgentModal::Usage(panel)) = &mut self.agent.modal else {
            return;
        };
        let Some(root) = panel.root.clone() else {
            return;
        };
        let proxy = self.link.proxy.clone();
        panel.selected = None;
        panel.loader.refresh(root, move || {
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(UserEvent::Agent);
            }
        });
    }

    /// 【Winc Agent】【接收统计】无参数，接收当前弹窗的结果并按需重绘，无返回值。
    pub(in crate::app) fn receive_agent_usage(&mut self) {
        if let Some(AgentModal::Usage(panel)) = &mut self.agent.modal
            && panel.loader.poll()
        {
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【统计操作】将 action 应用于当前统计窗口，切换时段不会重新读盘，无返回值。
    pub(super) fn handle_usage_action(&mut self, action: UsageAction) {
        let Some(AgentModal::Usage(panel)) = &mut self.agent.modal else {
            return;
        };
        match action {
            UsageAction::Refresh => self.refresh_agent_usage(),
            UsageAction::Period(period) => {
                panel.period = period;
                panel.selected = None;
                panel.scroll = 0.0;
            }
            UsageAction::Bucket(index) => {
                panel.selected = (panel.selected != Some(index)).then_some(index);
            }
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【统计快捷键】根据 key 切换范围、刷新或翻页，shift 控制反向切换，返回是否已处理。
    pub(in crate::app) fn handle_usage_key(&mut self, key: &Key, shift: bool) -> bool {
        let Some(AgentModal::Usage(panel)) = &mut self.agent.modal else {
            return false;
        };
        let action = match key {
            Key::Named(NamedKey::ArrowLeft) => UsageAction::Period(panel.period.step(-1)),
            Key::Named(NamedKey::ArrowRight) => UsageAction::Period(panel.period.step(1)),
            Key::Named(NamedKey::Tab) => {
                UsageAction::Period(panel.period.step(if shift { -1 } else { 1 }))
            }
            Key::Character(c) if c.eq_ignore_ascii_case("r") => UsageAction::Refresh,
            Key::Named(k) => {
                let next = match k {
                    NamedKey::ArrowUp => panel.scroll - 30.0,
                    NamedKey::ArrowDown => panel.scroll + 30.0,
                    NamedKey::PageUp => panel.scroll - panel.viewport,
                    NamedKey::PageDown => panel.scroll + panel.viewport,
                    NamedKey::Home => 0.0,
                    NamedKey::End => panel.max_scroll,
                    _ => return false,
                };
                panel.scroll = next.clamp(0.0, panel.max_scroll);
                self.request_redraw();
                return true;
            }
            _ => return false,
        };
        self.handle_usage_action(action);
        true
    }
}
