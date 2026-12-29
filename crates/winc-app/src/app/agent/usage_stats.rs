//! 【Winc Agent】【用量统计】管理独立页面、后台读取、时间筛选和明细选择。

use std::path::PathBuf;

use winc_agent::usage_stats::{Group, Period, Report, Totals, UsageLoader};
use winc_config::TokenUnit;
use winit::keyboard::{Key, NamedKey};

use super::connect::store_path::resolve_winc_launch_storage_paths;
use super::{AgentFocus, App, Focus, UserEvent};

/// 【Winc Agent】【用量页面】离开页面时释放接收端，迟到的结果不会写入下一次打开的页面。
#[derive(Default)]
pub(crate) struct UsagePage {
    pub(in crate::app) root: Option<PathBuf>,
    pub(crate) loader: UsageLoader,
    pub(crate) period: Period,
    pub(crate) trend: Trend,
    pub(crate) group: GroupBy,
    pub(crate) selected: Option<usize>,
    pub(crate) expanded: Option<usize>,
    pub(crate) reveal_row: bool,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
    pub(crate) viewport: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Trend {
    #[default]
    Tokens,
    Calls,
    Cache,
    Cost,
}

impl Trend {
    /// 【Winc Agent】【趋势口径】将时段合计 v 转为两段柱高，单值指标只使用第一段，未计价时返回空。
    pub(crate) fn parts(self, v: Totals) -> Option<(f64, f64)> {
        match self {
            Self::Tokens => Some((v.input as f64, v.output as f64)),
            Self::Calls => Some((v.calls as f64, 0.0)),
            Self::Cache => Some((v.read as f64, v.write as f64)),
            Self::Cost if v.priced == 0 || !v.cost_usd.is_finite() => None,
            Self::Cost => Some((v.cost_usd, 0.0)),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum GroupBy {
    #[default]
    Model,
    Provider,
}

impl GroupBy {
    /// 【Winc Agent】【用量分组】从报表 report 中返回已按用量排序的模型或供应商，无需再读盘。
    pub(crate) fn rows(self, report: &Report) -> &[Group] {
        match self {
            Self::Model => &report.models,
            Self::Provider => &report.providers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UsageAction {
    Back,
    Refresh,
    Unit(TokenUnit),
    Period(Period),
    Trend(Trend),
    Bucket(usize),
    Group(GroupBy),
    Expand(usize),
}

impl App {
    /// 【Winc Agent】【打开统计】无参数，将用量页放在当前对话位置，保留 IDE 停靠布局，无返回值。
    pub(crate) fn open_agent_usage_stats(&mut self) {
        // 1. 【Winc Agent】【读取用量】首次进入时读取内置会话目录，重复点击保留快照与筛选条件
        self.close_agent_modal();
        if self.agent.workspace_ui.usage.is_none() {
            let root = self.link.proxy.as_ref().map(|_| {
                resolve_winc_launch_storage_paths()
                    .sessions_dir
                    .unwrap_or_else(winc_agent::paths::kernel_sessions_dir)
            });
            self.agent.workspace_ui.usage = Some(Box::new(UsagePage {
                root,
                ..Default::default()
            }));
            self.refresh_agent_usage();
        }
        // 2. 【Winc Agent】【页面切换】单栏导航回到内容区，IDE 保留原停靠位置和编辑器宽度
        if self.agent_workspace_mode() {
            self.show_workspace_content(false);
        } else {
            self.set_focus(self.agent_content_focus());
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【返回对话】无参数，释放用量快照并恢复原会话的可用焦点，无返回值。
    pub(in crate::app) fn close_agent_usage(&mut self) {
        if self.agent.workspace_ui.usage.take().is_some() {
            self.set_focus(self.agent_content_focus());
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【刷新统计】无参数，异步读取当前页面绑定的目录，完成后唤醒事件循环，无返回值。
    pub(in crate::app) fn refresh_agent_usage(&mut self) {
        let Some(page) = &mut self.agent.workspace_ui.usage else {
            return;
        };
        let Some(root) = page.root.clone() else {
            return;
        };
        let proxy = self.link.proxy.clone();
        page.loader.refresh(root, move || {
            if let Some(proxy) = proxy {
                let _ = proxy.send_event(UserEvent::Agent);
            }
        });
    }

    /// 【Winc Agent】【接收统计】无参数，成功替换快照后清除可能对应其他分组的旧索引，无返回值。
    pub(in crate::app) fn receive_agent_usage(&mut self) {
        if let Some(page) = &mut self.agent.workspace_ui.usage
            && page.loader.poll()
        {
            if !page.loader.failed {
                page.selected = None;
                page.expanded = None;
            }
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【统计操作】将 action 应用到当前页面，切换时段与分组只读取内存快照，无返回值。
    pub(super) fn handle_usage_action(&mut self, action: UsageAction) {
        let Some(page) = &mut self.agent.workspace_ui.usage else {
            return;
        };
        self.focus = Focus::Agent(AgentFocus::Panel);
        match action {
            UsageAction::Back => self.close_agent_usage(),
            UsageAction::Refresh => self.refresh_agent_usage(),
            UsageAction::Unit(unit) => {
                if self.config.agent_usage_unit != Some(unit) {
                    self.config.agent_usage_unit = Some(unit);
                    self.save_config();
                }
            }
            UsageAction::Period(period) if period != page.period => {
                page.period = period;
                page.selected = None;
                page.expanded = None;
                page.scroll = 0.0;
            }
            UsageAction::Trend(trend) => page.trend = trend,
            UsageAction::Bucket(index) => {
                page.selected = (page.selected != Some(index)).then_some(index);
            }
            UsageAction::Group(group) if group != page.group => {
                page.group = group;
                page.expanded = None;
            }
            UsageAction::Expand(index) => {
                page.expanded = (page.expanded != Some(index)).then_some(index);
                page.reveal_row = page.expanded.is_some();
            }
            UsageAction::Period(_) | UsageAction::Group(_) => {}
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【统计快捷键】根据 key 切换范围、刷新或翻页，shift 控制反向切换，返回是否已处理。
    pub(in crate::app) fn handle_usage_key(&mut self, key: &Key, shift: bool) -> bool {
        let Some(page) = &mut self.agent.workspace_ui.usage else {
            return false;
        };
        let action = match key {
            Key::Named(NamedKey::Escape) => UsageAction::Back,
            Key::Named(NamedKey::ArrowLeft) => UsageAction::Period(page.period.step(-1)),
            Key::Named(NamedKey::ArrowRight) => UsageAction::Period(page.period.step(1)),
            Key::Named(NamedKey::Tab) => {
                UsageAction::Period(page.period.step(if shift { -1 } else { 1 }))
            }
            Key::Character(c) if c.eq_ignore_ascii_case("r") => UsageAction::Refresh,
            Key::Named(k) => {
                let next = match k {
                    NamedKey::ArrowUp => page.scroll - 30.0,
                    NamedKey::ArrowDown => page.scroll + 30.0,
                    NamedKey::PageUp => page.scroll - page.viewport,
                    NamedKey::PageDown => page.scroll + page.viewport,
                    NamedKey::Home => 0.0,
                    NamedKey::End => page.max_scroll,
                    _ => return false,
                };
                page.scroll = next.clamp(0.0, page.max_scroll);
                self.request_redraw();
                return true;
            }
            _ => return false,
        };
        self.handle_usage_action(action);
        true
    }
}
