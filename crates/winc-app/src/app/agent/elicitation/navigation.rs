//! 【Winc Agent】【问答导航】统一鼠标、键盘和多题核对的状态切换。

use super::{App, ElicitationFieldKind, ElicitationModalState, Focus};
use crate::app::AgentFocus;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

impl ElicitationModalState {
    /// 【Winc Agent】【作答方式】返回当前题是否可以自行输入答案。
    pub(crate) fn accepts_text(&self) -> bool {
        !self.summary
            && !self.is_review()
            && self
                .current_field()
                .is_some_and(|field| !matches!(field.kind, ElicitationFieldKind::Boolean { .. }))
    }

    /// 【Winc Agent】【可选题】返回当前题是否允许清空并跳过。
    pub(crate) fn can_skip(&self) -> bool {
        !self.is_review()
            && !self.summary
            && self.current_field().is_some_and(|f| {
                !f.required
                    && !matches!(
                        f.kind,
                        ElicitationFieldKind::Boolean { .. }
                            | ElicitationFieldKind::MultiSelect {
                                min_items: Some(1..),
                                ..
                            }
                    )
            })
    }

    /// 【Winc Agent】【核对答案】按原选项顺序返回第 index 题的答案，未填写时返回空串。
    pub(crate) fn answer_text(&self, index: usize) -> String {
        let selected = &self.selections[index];
        let text = self.custom_inputs[index].text().trim();
        let mut words = Vec::new();
        match &self.req.fields[index].kind {
            ElicitationFieldKind::Boolean { default } => {
                let yes = if selected.is_empty() {
                    *default
                } else {
                    selected.contains(&0)
                };
                return if yes { "是" } else { "否" }.into();
            }
            ElicitationFieldKind::SingleSelect(opts)
            | ElicitationFieldKind::MultiSelect { options: opts, .. } => {
                words.extend(
                    opts.iter()
                        .enumerate()
                        .filter(|(i, _)| selected.contains(i))
                        .map(|(_, o)| o.label.as_str()),
                );
            }
            _ => {}
        }
        if !text.is_empty() {
            words.push(text);
        }
        words.join("、")
    }
}

impl App {
    /// 【Winc Agent】【切题】按从零开始的 step 定位题目，题目总数对应核对页，保留各题草稿。
    pub(crate) fn show_question_step(&mut self, step: usize) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        let count = el.req.fields.len();
        if step > count || (step == count && count < 2) || el.is_review() {
            return;
        }
        el.summary = step == count;
        el.scroll = 0.0;
        el.reveal_cursor = false;
        if !el.summary {
            el.field_index = step;
        }
        el.editing_custom = el.accepts_text()
            && (ElicitationModalState::field_prefers_text_input(el.current_field())
                || !el.custom_inputs[el.field_index].text().trim().is_empty());
        if self.agent.modal.is_none() {
            self.focus = Focus::Agent(AgentFocus::Modal);
            self.reset_blink();
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【下一步】多题先进入核对页，单题或核对页按原表单规则提交。
    pub(crate) fn advance_question(&mut self) {
        let Some(el) = &self.agent.elicitation else {
            return;
        };
        if el.summary || el.req.fields.len() <= 1 || el.is_review() {
            self.submit_agent_elicitation(true);
        } else if let Err((index, msg)) = el.validate_field(el.field_index) {
            self.show_question_step(index);
            self.agent.push_toast(msg, true);
        } else {
            self.show_question_step(el.field_index + 1);
        }
    }

    /// 【Winc Agent】【跳过】清除可选题答案并前进，必填题和审批不能跳过。
    pub(crate) fn skip_question(&mut self) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        if !el.can_skip() {
            return;
        }
        el.selections[el.field_index].clear();
        el.custom_inputs[el.field_index].set_text("");
        self.advance_question();
    }

    /// 【Winc Agent】【自填答案】切换到自填行，单选题同步清除原选项。
    pub(crate) fn focus_question_input(&mut self) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        if !el.accepts_text() {
            return;
        }
        let index = el.field_index;
        if matches!(
            el.req.fields[index].kind,
            ElicitationFieldKind::SingleSelect(_)
        ) {
            el.selections[index].clear();
        }
        el.editing_custom = true;
        el.cursors[index] = el.custom_option_index(index);
        self.focus = Focus::Agent(AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 【Winc Agent】【选择答案】按 `option_idx` 切换预设选项，普通多题单选完成后自动前进。
    pub(crate) fn elicitation_toggle_option(&mut self, option_idx: usize) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        let index = el.field_index;
        let count = el.custom_option_index(index);
        if el.summary || option_idx > count {
            return;
        }
        if option_idx == count {
            self.focus_question_input();
            return;
        }
        let multi = matches!(
            el.req.fields[index].kind,
            ElicitationFieldKind::MultiSelect { .. }
        );
        el.editing_custom = false;
        el.cursors[index] = option_idx;
        el.reveal_cursor = true;
        if multi {
            if !el.selections[index].remove(&option_idx) {
                el.selections[index].insert(option_idx);
            }
        } else {
            el.custom_inputs[index].set_text("");
            el.selections[index].clear();
            el.selections[index].insert(option_idx);
        }
        if !multi && !el.is_review() && el.req.fields.len() > 1 {
            self.show_question_step(index + 1);
            return;
        }
        if self.agent.modal.is_none() {
            self.focus = Focus::Agent(AgentFocus::Modal);
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【问答键盘】接收 event、键名 base、组合键 cmd 和 shift，返回按键是否由卡片处理。
    pub(crate) fn handle_agent_elicitation_key(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
        shift: bool,
    ) -> bool {
        if self.agent.modal.is_some() {
            return false;
        }
        if self.question_shortcut(&event.logical_key, base, cmd, shift, event.repeat) {
            return true;
        }
        if self
            .agent
            .elicitation
            .as_ref()
            .is_some_and(|el| el.editing_custom)
        {
            self.on_key_field(event, base, cmd);
            return true;
        }
        false
    }

    /// 【Winc Agent】【问答快捷键】根据逻辑键 key、键名 base、修饰键 cmd 和 shift 及重复标志 repeat 处理导航，返回是否消费按键。
    pub(in crate::app) fn question_shortcut(
        &mut self,
        key: &Key,
        base: &str,
        cmd: bool,
        shift: bool,
        repeat: bool,
    ) -> bool {
        let Some(el) = &mut self.agent.elicitation else {
            return false;
        };
        let index = el.field_index;
        let count = el.req.fields.len();
        let options = el.custom_option_index(index);
        let step = if el.summary { count } else { index };
        let editing = el.editing_custom;
        // 【Winc Agent】【防止连续提交】长按回车不能从答题直接越过核对页
        match key {
            Key::Named(NamedKey::Enter | NamedKey::Escape | NamedKey::Tab) if repeat => {
                return true;
            }
            Key::Named(NamedKey::Escape) if el.summary => self.show_question_step(index),
            Key::Named(NamedKey::Escape) if editing && options > 0 => {
                el.editing_custom = false;
                self.request_redraw();
            }
            Key::Named(NamedKey::Escape) => self.submit_agent_elicitation(false),
            Key::Named(NamedKey::Tab) if count > 1 => {
                self.show_question_step((step + if shift { count } else { 1 }) % (count + 1));
            }
            Key::Named(NamedKey::Tab) if options > 0 && el.accepts_text() => {
                if editing {
                    el.editing_custom = false;
                    el.cursors[index] = 0;
                    el.reveal_cursor = true;
                    self.request_redraw();
                } else {
                    self.focus_question_input();
                }
            }
            Key::Named(NamedKey::Enter) if !shift => self.advance_question(),
            _ if editing => return false,
            Key::Named(NamedKey::Space) if repeat => return true,
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp) if !el.summary && options > 0 => {
                let slots = options + usize::from(el.accepts_text());
                let delta = if *key == Key::Named(NamedKey::ArrowUp) {
                    slots - 1
                } else {
                    1
                };
                el.cursors[index] = (el.cursors[index] + delta) % slots;
                el.reveal_cursor = true;
                self.request_redraw();
            }
            Key::Named(NamedKey::Space) if !el.summary && options > 0 => {
                let cursor = el.cursors[index];
                self.elicitation_toggle_option(cursor);
            }
            _ if !cmd && !shift && base.len() == 1 && matches!(base.as_bytes()[0], b'1'..=b'9') => {
                if repeat {
                    return true;
                }
                let target = (base.as_bytes()[0] - b'1') as usize;
                if el.summary && target < count {
                    self.show_question_step(target);
                } else if !el.summary && target < options {
                    self.elicitation_toggle_option(target);
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }
}
