//! 【Winc Agent】【历史消息就地编辑键盘与补全交互】承接 `AgentFocus::HistoryEdit` 下的按键分发：
//! 1. 完整支持 `/` 命令、`@` 工作区/外部文件与 `#` 技能补全浮窗的 `↑`/`↓`/`Tab`/`Enter`/`Esc` 交互；
//! 2. 补全开启时允许逐字退格与方向键编辑查询词，关闭时保留 `[图片 #N]` / `@path` / `#skill` 整块原子删除与光标跳过；
//! 3. 文本或光标变更时同步刷新图片占位、原子集合与三触发符补全菜单。

use unicode_segmentation::UnicodeSegmentation;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::App;
use super::composer_atoms::find_composer_atom_spans;
use crate::field::Unit;

impl App {
    /// 当历史消息就地编辑框正文或光标变化时，同步图片/原子集合并刷新 `/` `#` `@` 补全菜单。
    pub(crate) fn on_agent_history_edit_changed(&mut self) {
        self.sync_history_edit_atoms_and_images();
        self.refresh_agent_completion();
        self.request_redraw();
    }

    /// 历史消息就地编辑框按下 Enter（或点击补全候选行）时的统一动作：
    /// 优先采纳/执行补全浮窗中的选中项，否则按配置提交分叉重发或插入换行。
    ///
    /// 参数:
    /// - `shift_or_alt`: 是否按下了 Shift 或 Alt 修饰键
    pub(crate) fn agent_history_edit_enter(&mut self, shift_or_alt: bool) {
        // 1. 补全浮窗打开时优先消费 Enter：行首独立 `/` 命令直接关闭编辑并执行，其余采纳进编辑框
        if let Some(menu) = &self.agent.completion_menu
            && let Some(item) = menu.items.get(self.agent.completion_selected).cloned()
        {
            let text_no_space = self
                .agent
                .history_edit
                .as_ref()
                .is_some_and(|st| !st.field.text().contains(' '));
            if item.command_name.is_some() && menu.replace_start == 0 && text_no_space {
                let cmd = item.insert_text.trim().to_string();
                self.cancel_agent_history_edit();
                self.execute_agent_input_text(cmd);
                return;
            }
            self.accept_agent_completion();
            return;
        }

        // 2. 无补全菜单时按配置提交或插入换行
        let submit = self.agent.submit_with_enter(&self.config);
        if (submit && !shift_or_alt) || (!submit && shift_or_alt) {
            self.submit_agent_history_edit();
        } else if let Some(st) = &mut self.agent.history_edit {
            st.field.insert("\n");
            self.on_agent_history_edit_changed();
        }
    }

    /// 处理焦点位于历史消息就地编辑框时的按键事件（补全导航/采纳、Enter 分叉重发、Esc 收起与原子删除）。
    ///
    /// 参数:
    /// - `event`: 键盘事件
    /// - `base`: 归一化主键字符
    /// - `cmd`: 是否按下主修饰键（Ctrl/Cmd）
    pub(in crate::app) fn on_key_agent_history_edit(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        let shift = self.pointer.modifiers.shift_key();
        let alt = self.pointer.modifiers.alt_key();
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                if !self.dismiss_agent_completion() {
                    self.cancel_agent_history_edit();
                }
            }
            Key::Named(NamedKey::ArrowUp) if self.agent.completion_menu.is_some() => {
                self.move_agent_completion(-1);
            }
            Key::Named(NamedKey::ArrowDown) if self.agent.completion_menu.is_some() => {
                self.move_agent_completion(1);
            }
            Key::Named(NamedKey::Tab) if self.agent.completion_menu.is_some() => {
                self.accept_agent_completion();
            }
            Key::Named(NamedKey::Enter) => {
                self.agent_history_edit_enter(shift || alt);
            }
            Key::Named(NamedKey::Backspace) if !cmd && !alt => {
                if !self.history_edit_try_atomic_delete(false) {
                    self.on_key_field(event, base, cmd);
                    self.on_agent_history_edit_changed();
                }
            }
            Key::Named(NamedKey::Delete) if !cmd && !alt => {
                if !self.history_edit_try_atomic_delete(true) {
                    self.on_key_field(event, base, cmd);
                    self.on_agent_history_edit_changed();
                }
            }
            Key::Named(NamedKey::ArrowLeft) if !cmd && !alt => {
                if !self.history_edit_try_atomic_arrow(false, shift) {
                    self.on_key_field(event, base, cmd);
                }
                self.refresh_agent_completion();
                self.request_redraw();
            }
            Key::Named(NamedKey::ArrowRight) if !cmd && !alt => {
                if !self.history_edit_try_atomic_arrow(true, shift) {
                    self.on_key_field(event, base, cmd);
                }
                self.refresh_agent_completion();
                self.request_redraw();
            }
            _ if cmd && base == "v" => {
                if !self.paste_image_into_history_edit() {
                    self.on_key_field(event, base, cmd);
                    self.on_agent_history_edit_changed();
                }
            }
            _ => {
                self.on_key_field(event, base, cmd);
                self.on_agent_history_edit_changed();
            }
        }
    }

    /// 在历史消息编辑框中执行 `[图片 #N]` / `@path` / `#skill` 原子退格与前向删除。
    fn history_edit_try_atomic_delete(&mut self, forward: bool) -> bool {
        let Some(st) = &mut self.agent.history_edit else {
            return false;
        };
        let (sel_from, sel_to) = st.field.selection();
        if sel_from != sel_to {
            return false;
        }
        let caret = st.field.caret();
        // 补全菜单开启且光标位于当前触发词内时，允许逐字退格修正查询词
        if let Some(menu) = &self.agent.completion_menu
            && caret > menu.replace_start
        {
            return false;
        }
        let text = st.field.text();
        let bytes = text.as_bytes();
        let labels: Vec<String> = st.images.iter().map(|i| i.label.clone()).collect();
        let spans = find_composer_atom_spans(text, &labels, &[], &st.committed_atoms);
        let target: Option<(usize, usize)> = if !forward {
            spans.into_iter().find_map(|sp| {
                if sp.start < caret && caret <= sp.end {
                    Some((sp.start, sp.end))
                } else if sp.end + 1 == caret && bytes.get(sp.end) == Some(&b' ') {
                    Some((sp.start, caret))
                } else {
                    None
                }
            })
        } else {
            spans.into_iter().find_map(|sp| {
                if sp.start <= caret && caret < sp.end {
                    let end = if bytes.get(sp.end) == Some(&b' ') {
                        sp.end + 1
                    } else {
                        sp.end
                    };
                    Some((sp.start, end))
                } else {
                    None
                }
            })
        };
        let Some((del_start, del_end)) = target else {
            return false;
        };
        st.field.set_caret(del_start, false);
        st.field.set_caret(del_end, true);
        st.field.delete(Unit::Char, false);
        self.on_agent_history_edit_changed();
        true
    }

    /// 在历史消息编辑框中左右方向键跨越原子元素时整块跳过（补全浮窗打开时放行逐字移动）。
    fn history_edit_try_atomic_arrow(&mut self, forward: bool, shift: bool) -> bool {
        if shift || self.agent.completion_menu.is_some() {
            return false;
        }
        let Some(st) = &mut self.agent.history_edit else {
            return false;
        };
        let (sel_from, sel_to) = st.field.selection();
        if sel_from != sel_to {
            return false;
        }
        let text = st.field.text();
        let caret = st.field.caret();
        let labels: Vec<String> = st.images.iter().map(|i| i.label.clone()).collect();
        let spans = find_composer_atom_spans(text, &labels, &[], &st.committed_atoms);
        if !forward {
            if caret == 0 {
                return false;
            }
            let prev = text[..caret]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i);
            if let Some(sp) = spans.into_iter().find(|s| prev >= s.start && prev < s.end) {
                st.field.set_caret(sp.start, false);
                self.request_redraw();
                return true;
            }
        } else if caret < text.len()
            && let Some(sp) = spans
                .into_iter()
                .find(|s| caret >= s.start && caret < s.end)
        {
            st.field.set_caret(sp.end, false);
            self.request_redraw();
            return true;
        }
        false
    }
}
