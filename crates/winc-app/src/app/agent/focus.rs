//! 【焦点收口】【Agent 工作区子焦点与输入编辑分派】
//! 将原散落于上游 `app.rs`、`fields.rs`、`actions.rs` 与 `keyboard.rs` 中的 Agent 多焦点
//! 判断、输入框索引、编辑后联动与复制粘贴逻辑统一收拢在本模块，最小化上游合并冲突面。

use super::AgentModal;
use crate::app::{App, Focus};
use crate::field::TextField;
use winc_keymap::Action;

/// Agent 工作区细分键盘焦点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentFocus {
    /// Agent 面板的时间线或头部交互区域。
    Panel,
    /// Agent 多行对话输入器。
    Composer,
    /// Agent 对话模态弹窗或粘性审批表单内的输入框。
    Modal,
    /// 编辑器 `Ctrl/Cmd+K` 内联快速编辑浮条输入框。
    InlineEdit,
    /// Agent 历史用户消息就地编辑卡片输入框。
    HistoryEdit,
    /// 左侧边栏/最大化双栏中的 Agent 会话筛选输入框。
    SidebarFilter,
}

impl AgentFocus {
    /// 判断该 Agent 子焦点是否位于文本输入框内（控制光标闪烁、输入法与剪贴板行为）。
    ///
    /// 返回:
    /// - `true` 表示当前为文本输入框；`false` 表示非输入区域（如时间线）
    pub const fn is_field(self) -> bool {
        !matches!(self, Self::Panel)
    }

    /// 判断该 Agent 子焦点是否归属于 Agent 面板内部（不含编辑器上方的内联快速编辑浮条）。
    ///
    /// 返回:
    /// - `true` 表示属于 Agent 面板内部焦点
    pub const fn in_panel(self) -> bool {
        !matches!(self, Self::InlineEdit)
    }
}

impl App {
    /// 【Winc Agent】【恢复焦点】无参数，返回用量页、可见问答或当前会话应接收键盘事件的区域。
    pub(super) fn agent_content_focus(&self) -> Focus {
        let read_only = self.agent.workspace_ui.usage.is_some()
            || (self.agent.child_view.is_some() && self.interactive_child_worker().is_none());
        Focus::Agent(if read_only {
            AgentFocus::Panel
        } else if self.agent.child_view.is_none() && self.agent.elicitation.is_some() {
            AgentFocus::Modal
        } else {
            AgentFocus::Composer
        })
    }

    /// 按 Agent 子焦点返回当前持有焦点的可变文本输入框引用。
    ///
    /// 参数:
    /// - `focus`: 当前 Agent 子焦点
    ///
    /// 返回:
    /// - 存在对应输入框时返回 `Some(&mut TextField)`，否则返回 `None`
    pub(in crate::app) fn agent_focused_field_mut(
        &mut self,
        focus: AgentFocus,
    ) -> Option<&mut TextField> {
        match focus {
            AgentFocus::Panel => None,
            AgentFocus::Composer => Some(&mut self.agent.composer),
            AgentFocus::SidebarFilter => Some(&mut self.agent.sidebar_filter),
            AgentFocus::InlineEdit => self.agent.inline_edit.as_mut().map(|s| &mut s.input),
            AgentFocus::HistoryEdit => self.agent.history_edit.as_mut().map(|s| &mut s.field),
            AgentFocus::Modal => self.agent_modal_focused_field_mut(),
        }
    }

    /// Agent 输入框文本变化后的状态联动处理。
    ///
    /// 参数:
    /// - `focus`: 刚发生编辑的 Agent 子焦点
    pub(in crate::app) fn on_agent_field_edited(&mut self, focus: AgentFocus) {
        match focus {
            AgentFocus::Composer => self.on_agent_composer_changed(),
            AgentFocus::SidebarFilter => {
                self.agent.thread_list_scroll = 0.0;
                self.agent.thread_list_scroll_target = None;
                self.agent.filtered_collapsed_workspaces.clear();
                self.agent.filtered_chats_collapsed = false;
            }
            AgentFocus::Modal => match self.agent.modal.as_mut() {
                Some(AgentModal::ModelPicker(p)) => p.on_field_edited(),
                Some(AgentModal::Picker(p)) => p.sync_filter(),
                Some(AgentModal::Skills(st)) => st.scroll = 0.0,
                Some(AgentModal::Memory(st)) => {
                    st.status_note = None;
                    if st.focused == super::memory_panel::MemoryFocusField::Search {
                        st.selected = 0;
                        st.list_scroll = 0.0;
                        st.sync_selected_preview();
                    }
                }
                Some(AgentModal::Jev(st)) => st.status_note = None,
                Some(AgentModal::AcpConfig(st)) => st.status_note = None,
                Some(AgentModal::PromptConfig(st)) => st.status_note = None,
                Some(AgentModal::CodeMode(st)) => st.status_note = None,
                Some(AgentModal::Web(st)) => st.status_note = None,
                Some(AgentModal::PersonalHub(st)) => st.status_note = None,
                Some(AgentModal::Btw(st)) => st.status_note = None,
                Some(AgentModal::Connect(st)) => {
                    if let Some(settings) =
                        st.editor.as_mut().and_then(|ed| ed.model_settings.as_mut())
                    {
                        if settings
                            .error
                            .as_ref()
                            .is_some_and(|(field, _)| *field == settings.focused)
                        {
                            settings.error = None;
                        }
                        settings.reveal_focus = true;
                        return;
                    }
                    st.status_note = None;
                    if let Some(ed) = &mut st.editor {
                        ed.error = None;
                        if matches!(
                            ed.focused,
                            super::ConnectFormField::ProviderId
                                | super::ConnectFormField::BaseUrl
                                | super::ConnectFormField::ApiKey
                                | super::ConnectFormField::Request(_)
                        ) {
                            ed.clear_test_feedback();
                        }
                    } else {
                        st.scroll = 0.0;
                    }
                }
                _ => {}
            },
            AgentFocus::HistoryEdit => self.on_agent_history_edit_changed(),
            AgentFocus::Panel | AgentFocus::InlineEdit => {}
        }
    }

    /// 尝试在当前 Agent 子焦点下消费剪贴板/选区/撤销重做类快捷键动作。
    ///
    /// 参数:
    /// - `focus`: 当前 Agent 子焦点
    /// - `action`: 待执行的键位动作
    ///
    /// 返回:
    /// - `true` 表示动作已被 Agent 焦点域消费；`false` 表示交还主路由继续分发
    pub(in crate::app) fn try_run_agent_focus_action(
        &mut self,
        focus: AgentFocus,
        action: Action,
    ) -> bool {
        use Action::*;

        // 1. 焦点在 Agent 面板时间线时：复制与全选作用于 AI 回复拖选文本
        if focus == AgentFocus::Panel {
            if self.agent.workspace_ui.usage.is_some() {
                return matches!(action, Copy | TerminalCopy | SelectAll);
            }
            return match action {
                Copy | TerminalCopy => {
                    let _ = self.copy_agent_text_selection();
                    true
                }
                SelectAll => {
                    let _ = self.select_all_agent_assistant_entry();
                    true
                }
                _ => false,
            };
        }

        // 2. 焦点在 Agent 各类输入框时：优先处理弹窗 Ctrl/Cmd+S 保存、图片粘贴与跨区文本复制
        if focus == AgentFocus::Modal && action == Save {
            if matches!(&self.agent.modal, Some(AgentModal::Connect(st)) if st.editor.as_ref().is_some_and(|ed| ed.model_settings.is_some()))
            {
                self.connect_save_model_settings();
                return true;
            }
            if matches!(&self.agent.modal, Some(AgentModal::Connect(st)) if st.editor.is_some()) {
                self.connect_save_editor(false);
                return true;
            }
            if matches!(&self.agent.modal, Some(AgentModal::PersonalHub(st)) if st.profile.focus.is_some() && st.profile.section!=super::personal_panel::Section::Archive)
            {
                use super::personal_panel::{PersonalHit, Preference};
                self.handle_agent_personal_hit(PersonalHit::Profile(Preference::Save), 0.0, 0.0);
                return true;
            }
            if matches!(self.agent.modal, Some(AgentModal::PromptConfig(_))) {
                self.save_agent_prompt_config_modal();
                return true;
            }
            if matches!(self.agent.modal, Some(AgentModal::CodeMode(_))) {
                self.save_agent_codemode_modal();
                return true;
            }
            if matches!(self.agent.modal, Some(AgentModal::Web(_))) {
                self.save_agent_web_modal();
                return true;
            }
            if matches!(self.agent.modal, Some(AgentModal::Memory(ref st)) if st.editor.is_some()) {
                self.memory_modal_save_editor();
                return true;
            }
        }
        if !matches!(
            action,
            Copy | Cut | Paste | TerminalCopy | TerminalPaste | SelectAll | Undo | Redo
        ) {
            return false;
        }
        if action == Paste && focus == AgentFocus::Composer && self.paste_image_into_agent() {
            return true;
        }
        if action == Paste
            && focus == AgentFocus::HistoryEdit
            && self.paste_image_into_history_edit()
        {
            return true;
        }
        if matches!(action, Paste | TerminalPaste)
            && focus == AgentFocus::Modal
            && self.try_connect_smart_paste()
        {
            return true;
        }
        if action == Copy
            && focus == AgentFocus::Composer
            && self.agent.composer.selected_text().is_empty()
            && self.copy_agent_text_selection()
        {
            return true;
        }
        match action {
            Copy | TerminalCopy => self.copy_field(false),
            Cut => self.copy_field(true),
            Paste | TerminalPaste => self.paste(),
            SelectAll => self.edit_field(|field| {
                field.select_all();
                false
            }),
            Undo => self.edit_field(TextField::undo),
            _ => self.edit_field(TextField::redo),
        }
        true
    }
}

/// 辅助函数：构造 `Focus::Agent(focus)`。
///
/// 参数:
/// - `focus`: Agent 子焦点
///
/// 返回:
/// - 对应的顶层 [`Focus`] 枚举值
#[allow(dead_code)]
pub(crate) const fn agent_focus(focus: AgentFocus) -> Focus {
    Focus::Agent(focus)
}
