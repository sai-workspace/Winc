//! 【Winc Agent】【停靠动画与面板交互辅助】管理 Agent 停靠栏的展开/收起过渡动画、
//! 分隔条拖拽缩放与各区域滚动条拖拽状态查询。

use std::time::Duration;

use super::{AGENT_EDITOR_MIN_WIDTH, App, MIN_AGENT_WIDTH};
use crate::app::animation::Clock;

/// Agent 停靠栏开闭滑入滑出动画状态。
#[derive(Debug, Clone, Copy)]
pub(crate) struct AgentPanelMotion {
    pub(super) from: f32,
    pub(crate) clock: Clock,
}

impl AgentPanelMotion {
    /// 返回当前展开比例（`0.0..=1.0`）。
    pub(crate) fn share(self, open: bool) -> f32 {
        self.clock.between(self.from, if open { 1.0 } else { 0.0 })
    }

    /// 动画是否已播放完毕。
    pub(crate) fn done(self) -> bool {
        self.clock.done()
    }
}

impl App {
    /// Agent 面板是否正在铺满编辑区一栏。
    pub(crate) fn agent_fullscreen(&self) -> bool {
        (self.agent.open || self.agent.motion.is_some())
            && ((self.agent.maximized && !self.agent.workspace_ui.editor)
                || self.agent.grow.is_some()
                || self.agent_hiding_welcome())
    }

    /// Agent 分隔条是否处于悬停或拖动状态。
    pub(crate) fn agent_divider_active(&self) -> bool {
        self.pointer.hover == crate::app::Hover::AgentDivider
            || matches!(self.pointer.drag, crate::app::Drag::AgentDivider { .. })
    }

    /// Agent 时间线滚动条是否正在拖动中。
    pub(crate) fn agent_timeline_dragging(&self) -> bool {
        matches!(
            self.pointer.drag,
            crate::app::Drag::Scrollbar {
                bar: winc_layout::Scrollbar::AgentTimeline,
                ..
            }
        )
    }

    /// Agent 左侧对话树侧栏滚动条是否正在拖动中。
    pub(crate) fn agent_sidebar_dragging(&self) -> bool {
        matches!(
            self.pointer.drag,
            crate::app::Drag::Scrollbar {
                bar: winc_layout::Scrollbar::AgentSidebar,
                ..
            }
        )
    }

    /// Agent 局部浮层滚动条是否正在拖动中。
    pub(crate) fn agent_modal_dragging(&self) -> bool {
        matches!(
            self.pointer.drag,
            crate::app::Drag::Scrollbar {
                bar: winc_layout::Scrollbar::AgentModal,
                ..
            }
        )
    }

    /// Agent 底部多行输入台或历史消息编辑框滚动条是否处于悬停或拖动状态。
    pub(crate) fn agent_input_scrollbar_active(&self, bar: winc_layout::Scrollbar) -> bool {
        self.pointer.hover == crate::app::Hover::Scrollbar(bar)
            || matches!(
                self.pointer.drag,
                crate::app::Drag::Scrollbar { bar: dragged, .. } if dragged == bar
            )
    }

    /// 切换左侧边栏至 `Agent` 多线程与任务概览视图。
    pub(crate) fn show_agent_sidebar(&mut self) {
        self.agent.activated = true;
        if self.agent_workspace_mode() {
            self.set_workspace_editor(false);
            self.set_agent_navigation(true);
            return;
        }
        self.ensure_agent_started();
        if self.agent.recent_sessions.is_empty() {
            self.request_async_session_discovery(false);
        }
        self.set_sidebar_view(winc_layout::SidebarView::Agent);
        self.request_redraw();
    }

    /// 从空闲或动画步进 `Agent` 停靠栏和最大化动画，返回是否需要下一帧。
    pub(in crate::app) fn step_agent_animation(&mut self) -> bool {
        let mut active = false;
        let mut settled = false;
        if let Some(m) = &self.agent.motion {
            if m.done() {
                self.agent.motion = None;
                settled = true;
            } else {
                active = true;
            }
        }
        if let Some(c) = &self.agent.grow {
            if c.done() {
                self.agent.grow = None;
                settled = true;
            } else {
                active = true;
            }
        }
        if let Some((_, _, at)) = self.agent.toast
            && at.elapsed() >= Duration::from_secs(4)
        {
            self.agent.toast = None;
            settled = true;
        }
        if settled {
            self.request_redraw();
        }
        active
    }

    /// 【Winc Agent】【编辑分栏】根据可用净宽 available 返回对话宽度，右侧文件保留用户调整的宽度。
    pub(in crate::app) fn workspace_chat_width(&self, available: f32) -> f32 {
        let editor = self.agent.workspace_ui.editor_width.unwrap_or((available * 0.44).round());
        available - editor
    }

    /// 【Winc Agent】【分栏复位】双击分隔条时仅重置当前模式的宽度，无参数和返回值。
    pub(super) fn reset_agent_divider(&mut self) {
        if self.agent_workspace_mode() {
            self.agent.workspace_ui.editor_width = None;
        } else {
            self.agent.width = super::DEFAULT_AGENT_WIDTH;
            self.state.agent_width = Some(self.agent.width);
        }
        self.relayout();
        self.request_redraw();
    }

    /// 拖动 Agent 停靠栏与编辑区之间的分隔条调整宽度（兼容左侧与右侧停靠方向）。
    pub(in crate::app) fn drag_agent_divider(&mut self, x: f32, anchor: f32, start_width: f32) {
        let avail_w = self.layout.editor.w + self.layout.agent.w;
        let max_w = (avail_w - AGENT_EDITOR_MIN_WIDTH).max(MIN_AGENT_WIDTH);
        let workspace = self.agent_workspace_mode();
        let delta = if workspace || self.agent.dock_left {
            x - anchor
        } else {
            anchor - x
        };
        let new_w = (start_width + delta).clamp(MIN_AGENT_WIDTH, max_w);
        if workspace {
            self.agent.workspace_ui.editor_width = Some(avail_w - new_w);
        } else {
            self.agent.width = new_w;
            self.state.agent_width = Some(new_w);
        }
        self.relayout();
        self.request_redraw();
    }

    /// 切换是否选中并聚焦 Agent 面板。
    pub(crate) fn focus_agent(&mut self) {
        if !self.agent.open {
            self.open_agent();
        } else {
            self.agent.workspace_ui.usage = None;
            self.focus = self.agent_content_focus();
            self.reset_blink();
            self.request_redraw();
        }
    }
}
