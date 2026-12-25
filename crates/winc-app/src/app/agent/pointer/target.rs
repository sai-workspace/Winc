//! Agent 区域鼠标目标识别与按下事件处理。

use super::super::{AgentFocus, MIN_AGENT_WIDTH};
use super::{AgentHit, App, Focus};
use crate::app::Drag;

/// Agent 区域命中的高层次鼠标交互目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum AgentPointerTarget {
    /// 命中具体的交互按钮、输入区或开关控件。
    Hit(AgentHit),
    /// 命中编辑区与右侧 Agent 停靠栏之间的可拖动分隔条。
    Divider,
    /// 命中 Agent 模态弹窗主体区域内空白处（阻塞下层点击穿透）。
    ModalBody,
    /// 命中补全弹窗卡片空白处。
    CompletionBody,
    /// 命中 Ctrl/Cmd+K 内联编辑浮条空白处。
    InlineEditBody,
    /// 命中 Agent 面板其余内容空白区域（聚集 `Focus::Agent(AgentFocus::Panel)` 或阻止下层编辑器响应）。
    PanelBody,
}

impl App {
    /// 判断窗口坐标 `(x, y)` 是否命中 Agent 浮层、内联编辑条或右侧停靠面板内的交互元素。
    pub(in crate::app) fn agent_pointer_target_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<AgentPointerTarget> {
        // 1. 浮层（Connect / Picker / Tree / Goal / Inspector）置顶阻断全部底层区域
        if self.hub_page().is_some() {
            if let Some(hit) = self.hits.agent.hit_at(x, y) {
                return Some(AgentPointerTarget::Hit(hit));
            }
            return self
                .layout
                .agent
                .contains(x, y)
                .then_some(AgentPointerTarget::ModalBody);
        }
        if self.agent.modal.is_some() {
            if let Some(hit) = self.hits.agent.hit_at(x, y)
                && hit.is_modal_hit()
            {
                return Some(AgentPointerTarget::Hit(hit));
            }
            if self.hits.agent.modal_card.is_some_and(|r| r.contains(x, y)) {
                return Some(AgentPointerTarget::ModalBody);
            }
            return Some(AgentPointerTarget::Hit(AgentHit::ModalBackdrop));
        }

        // 2. 编辑器 Ctrl/Cmd+K 内联编辑浮条
        if self.agent.inline_edit.is_some()
            && self
                .hits
                .agent
                .inline_edit_card
                .is_some_and(|r| r.contains(x, y))
        {
            if let Some(hit) = self.hits.agent.hit_at(x, y)
                && matches!(
                    hit,
                    AgentHit::InlineEditApply
                        | AgentHit::InlineEditCancel
                        | AgentHit::InlineEditInput
                )
            {
                return Some(AgentPointerTarget::Hit(hit));
            }
            return Some(AgentPointerTarget::InlineEditBody);
        }

        // 3. 输入栏补全弹窗（/、#、@）
        if self.agent.completion_menu.is_some()
            && self
                .hits
                .agent
                .completion_card
                .is_some_and(|r| r.contains(x, y))
        {
            if let Some(hit) = self.hits.agent.hit_at(x, y)
                && matches!(hit, AgentHit::CompletionItem(_))
            {
                return Some(AgentPointerTarget::Hit(hit));
            }
            return Some(AgentPointerTarget::CompletionBody);
        }

        // 4. 侧栏与主面板内部的显式命中区域（靠后的元素优先级最高）
        if let Some(hit) = self.hits.agent.hit_at(x, y) {
            return Some(AgentPointerTarget::Hit(hit));
        }

        // 5. 右侧停靠栏可拖动分隔条
        if self.layout.agent_divider.w > 0.0 && self.layout.agent_divider.contains(x, y) {
            return Some(AgentPointerTarget::Divider);
        }

        // 6. Agent 面板卡片空白区域
        if self.layout.agent.w > 0.0 && self.layout.agent.contains(x, y) {
            return Some(AgentPointerTarget::PanelBody);
        }

        None
    }

    /// 处理鼠标中键点击 Agent 标签或侧栏打开线程（直接关闭对应会话标签，与编辑区/终端标签一致）。
    ///
    /// 参数:
    /// - `x`: 窗口逻辑横坐标
    /// - `y`: 窗口逻辑纵坐标
    ///
    /// 返回:
    /// - 命中并执行了 Agent 标签关闭时返回 `true`
    pub(in crate::app) fn agent_middle_click(&mut self, x: f32, y: f32) -> bool {
        let Some(hit) = self.hits.agent.hit_at(x, y) else {
            return false;
        };
        match hit {
            AgentHit::AgentTab(idx) | AgentHit::AgentTabClose(idx) => {
                self.close_agent_tab_at(idx);
                true
            }
            AgentHit::ThreadSelect(idx) | AgentHit::ThreadClose(idx) => {
                self.close_agent_thread_at_row(idx);
                true
            }
            _ => false,
        }
    }

    /// 响应一次来自 [`AgentPointerTarget`] 的鼠标左键按下事件。
    pub(in crate::app) fn press_agent_target(
        &mut self,
        target: AgentPointerTarget,
        x: f32,
        y: f32,
    ) {
        match target {
            AgentPointerTarget::Hit(hit) => {
                self.agent.text_selection = None;
                if self.try_toggle_sidebar_session_selection(hit) {
                    self.request_redraw();
                    return;
                }
                self.handle_agent_hit_click(hit, x, y);
            }
            AgentPointerTarget::Divider => {
                if self.click_count(x, y) == 2 {
                    self.reset_agent_divider();
                } else {
                    self.pointer.drag = Drag::AgentDivider {
                        anchor: x,
                        start_width: self.layout.agent.w.max(MIN_AGENT_WIDTH),
                    };
                }
            }
            AgentPointerTarget::ModalBody => {
                self.focus = Focus::Agent(AgentFocus::Modal);
                if self.field_at(x, y) == Some(Focus::Agent(AgentFocus::Modal)) {
                    self.click_field(x, y);
                }
                self.request_redraw();
            }
            AgentPointerTarget::CompletionBody => self.focus_agent_completion_body(),
            AgentPointerTarget::InlineEditBody => {
                self.focus = Focus::Agent(AgentFocus::InlineEdit);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentPointerTarget::PanelBody => {
                self.agent.pinned_hud_tab = None;
                if self.focus_agent_history_edit_card_at(x, y) {
                    return;
                }
                if !self.press_agent_assistant_text(x, y) {
                    self.clear_agent_text_selection();
                    self.focus = Focus::Agent(AgentFocus::Panel);
                    self.request_redraw();
                }
            }
        }
    }
}
