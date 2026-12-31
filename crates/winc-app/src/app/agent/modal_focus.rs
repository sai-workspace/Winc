//! Agent 弹窗的列表游标移动与输入区域焦点命中。

use super::App;
use super::modals::AgentModal;
use crate::app::Focus;

impl App {
    /// 【Winc Agent】【移动焦点】按 reverse 指定方向切换浮层字段，返回本次 Tab 是否已处理。
    pub(super) fn step_modal_field(&mut self, reverse: bool) -> bool {
        match &mut self.agent.modal {
            Some(AgentModal::Goal(st)) if !st.confirming => {
                st.focused_field = (st.focused_field + if reverse { 2 } else { 1 }) % 3;
            }
            Some(AgentModal::ModelPicker(p)) => {
                if !p.on_tab() {
                    return false;
                }
            }
            Some(AgentModal::PersonalHub(st)) => st.step_field(reverse),
            Some(AgentModal::Jev(st)) => st.focused = st.focused.step(reverse),
            Some(AgentModal::Web(st)) => st.focused = st.focused.step(reverse),
            Some(AgentModal::Connect(st)) => {
                let Some(ed) = &mut st.editor else {
                    return false;
                };
                ed.step_focus(reverse);
            }
            Some(AgentModal::AcpConfig(st)) => st.step_focus(reverse),
            Some(AgentModal::PromptConfig(st)) => st.focused = st.focused.toggle(),
            Some(AgentModal::Memory(st)) if st.editor.is_some() => {
                use super::memory_panel::MemoryFocusField::{EditorBody, EditorName};
                st.focused = if st.focused == EditorName {
                    EditorBody
                } else {
                    EditorName
                };
            }
            _ => return false,
        }
        self.reset_blink();
        self.request_redraw();
        true
    }
    /// 移动当前列表类 Agent 浮层的激活行游标。
    pub(in crate::app) fn step_agent_modal_cursor(&mut self, delta: isize) -> bool {
        match &mut self.agent.modal {
            Some(AgentModal::ModelPicker(p)) => {
                if p.step(delta) {
                    self.request_redraw();
                }
                true
            }
            Some(AgentModal::Picker(p)) => {
                if p.step(delta) {
                    self.request_redraw();
                }
                true
            }
            Some(AgentModal::Connect(st)) => {
                let handled = st.step(delta);
                if handled {
                    self.request_redraw();
                }
                handled
            }
            Some(AgentModal::Tree(t)) => {
                t.step_selection(delta);
                self.request_redraw();
                true
            }
            Some(AgentModal::Memory(_)) => self.memory_modal_step_selection(delta),
            _ => false,
        }
    }

    /// 检测坐标 `(x, y)` 是否落在一个可见的 Agent 输入文本框内，返回其对应 `Focus` 域。
    pub(in crate::app) fn agent_field_at(&self, x: f32, y: f32) -> Option<Focus> {
        if let Some(modal) = &self.agent.modal {
            let hit = match modal {
                AgentModal::Connect(st) => st.contains_field_point(x, y),
                AgentModal::ModelPicker(p) => p.contains_field_point(x, y),
                AgentModal::Picker(p) => p.contains_field_point(x, y),
                AgentModal::Goal(g) if !g.confirming => {
                    g.objective.view.area.contains(x, y)
                        || g.token_budget.view.area.contains(x, y)
                        || g.max_turns.view.area.contains(x, y)
                }
                AgentModal::Skills(st) => st.filter.view.area.contains(x, y),
                AgentModal::Memory(st) => st.contains_field_point(x, y),
                AgentModal::Jev(st) => st.contains_field_point(x, y),
                AgentModal::AcpConfig(st) => st.contains_field_point(x, y),
                AgentModal::PromptConfig(st) => st.contains_field_point(x, y),
                AgentModal::CodeMode(st) => st.contains_field_point(x, y),
                AgentModal::Web(st) => st.contains_field_point(x, y),
                AgentModal::PersonalHub(st) => st.contains_field_point(x, y),
                AgentModal::Btw(st) => st.contains_field_point(x, y),
                _ => false,
            };
            return hit.then_some(Focus::Agent(super::AgentFocus::Modal));
        }
        if self.agent.workspace_ui.usage.is_some() && self.layout.agent.contains(x, y) {
            return None;
        }
        if let Some(el) = &self.agent.elicitation
            && let Some(tf) = el.custom_inputs.get(el.field_index)
            && tf.view.area.contains(x, y)
        {
            return Some(Focus::Agent(super::AgentFocus::Modal));
        }
        if let Some(inline) = &self.agent.inline_edit
            && inline.input.view.area.contains(x, y)
        {
            return Some(Focus::Agent(super::AgentFocus::InlineEdit));
        }
        if let Some(edit) = &self.agent.history_edit
            && edit.field.view.area.contains(x, y)
        {
            return Some(Focus::Agent(super::AgentFocus::HistoryEdit));
        }
        if self.agent.open
            && self.layout.agent.w > 0.0
            && (self.agent.child_view.is_none() || self.interactive_child_worker().is_some())
            && self.agent.composer.view.area.contains(x, y)
        {
            return Some(Focus::Agent(super::AgentFocus::Composer));
        }
        if ((self.panels.sidebar.visible
            && self.panels.sidebar.view == winc_layout::SidebarView::Agent)
            || (self.agent.open && self.agent.maximized))
            && self.agent.sidebar_filter.view.area.contains(x, y)
        {
            return Some(Focus::Agent(super::AgentFocus::SidebarFilter));
        }
        None
    }
}
