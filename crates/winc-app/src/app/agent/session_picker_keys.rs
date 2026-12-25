//! 【Winc Agent】【会话选择器按键】处理多选、全选与批量删除快捷键。

use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::{AgentModal, AgentPickerKind, App};

impl App {
    /// 处理会话选择器的多选与删除快捷键。
    ///
    /// 参数:
    /// - `event`: 当前键盘事件。
    /// - `base`: 规范化后的按键字符。
    /// - `cmd`: 当前平台的主修饰键是否按下。
    ///
    /// 返回:
    /// - 快捷键属于会话选择器时返回 true。
    pub(crate) fn handle_agent_session_picker_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) -> bool {
        let Some(AgentModal::Picker(picker)) = self.agent.modal.as_ref() else {
            return false;
        };
        if picker.kind != AgentPickerKind::Session {
            return false;
        }

        // 1. 主修饰键加 A 勾选当前筛选结果中的全部冷历史会话
        if cmd && base == "a" {
            self.toggle_all_agent_picker_session_selection();
            return true;
        }

        let ctrl = self.pointer.modifiers.control_key();
        match &event.logical_key {
            Key::Named(NamedKey::Space) if picker.filter.text().is_empty() || cmd || ctrl => {
                let selected = picker.selected;
                self.toggle_agent_picker_session_selection(selected);
                true
            }
            Key::Named(NamedKey::Delete) => {
                self.confirm_delete_agent_picker_selected();
                true
            }
            _ => false,
        }
    }
}
