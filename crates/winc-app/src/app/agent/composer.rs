//! Agent 多行输入器交互、发送/即时插话（Steer）、发送队列与剪贴板图片粘贴。

use winc_agent::acp::{AcpCommand, ImagePayload};
use winc_agent::completion::rewrite_skill_mentions_for_backend;
use winc_agent::transcript::ImageChip;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::composer_atoms::attached_images_to_payloads_and_chips;
use super::composer_paste::expand_pasted_placeholders;
use super::{AgentModal, App, Focus, QueuedPrompt};

impl App {
    /// 当输入框文字、光标变化时同步原子占位文本/缩略图并刷新三触发（`/`、`#`、`@`）补全菜单。
    pub(crate) fn on_agent_composer_changed(&mut self) {
        self.sync_composer_atoms_and_images();
        self.refresh_agent_completion();
        self.request_redraw();
    }

    /// 输入框按下 Enter 时的动作：优先采纳补全弹窗项，否则按配置直接发送或插入换行。
    pub(crate) fn agent_composer_enter(&mut self, shift_or_alt: bool) {
        if self.agent.child_view.is_none()
            && let Some(menu) = &self.agent.completion_menu
            && let Some(item) = menu.items.get(self.agent.completion_selected).cloned()
        {
            if item.command_name.is_some()
                && menu.replace_start == 0
                && !self.agent.composer.text().contains(' ')
            {
                let cmd = item.insert_text.trim().to_string();
                self.agent.composer.set_text("");
                self.agent.completion_menu = None;
                self.execute_agent_input_text(cmd);
                return;
            }
            self.accept_agent_completion();
            return;
        }
        let submit = self.agent.submit_with_enter(&self.config);
        if (submit && !shift_or_alt) || (!submit && shift_or_alt) {
            self.submit_agent_composer();
        } else {
            self.agent.composer.insert("\n");
            self.on_agent_composer_changed();
        }
    }

    /// 显式触发发送当前输入内容（包括附加文本上下文、图片、斜杠指令或正常提示词）。
    pub(crate) fn submit_agent_composer(&mut self) {
        if self.agent.child_view.is_some() {
            self.submit_child_worker_text();
            return;
        }
        let raw_draft = self.agent.composer.text().to_string();
        let raw_text = expand_pasted_placeholders(&raw_draft, &self.agent.pasted_blocks);
        let trimmed = raw_text.trim().to_string();
        let has_images = !self.agent.attached_images.is_empty();
        let has_contexts = !self.agent.attached_contexts.is_empty();

        if trimmed.is_empty() && !has_images && !has_contexts {
            return;
        }
        self.remember_agent_input_history(&raw_text);

        // 1. 纯斜杠指令不携带图片/上下文并立即走指令分发
        if trimmed.starts_with('/') && !has_images && !has_contexts {
            self.agent.composer.set_text("");
            self.agent.pasted_blocks.clear();
            self.agent.next_paste_seq = 0;
            self.agent.composer_expanded = false;
            self.agent.completion_menu = None;
            self.execute_agent_input_text(trimmed);
            return;
        }

        // 2. 拼接附件上下文前缀（同步保留展示用文件/诊断引用）并展开 `#skill` 虚拟路径提示
        let (prompt_body, display_text) = self.build_prompt_and_display_with_attachments(&raw_text);
        let cwd = self.agent_cwd();
        let is_builtin = self.active_agent_is_builtin();
        let skills = self.agent.completion.skills_for(&cwd);
        let rewritten = rewrite_skill_mentions_for_backend(
            &prompt_body,
            skills,
            &self.agent.available_commands,
            is_builtin,
        );
        let (images, image_chips) =
            attached_images_to_payloads_and_chips(std::mem::take(&mut self.agent.attached_images));
        self.agent.next_image_seq = 0;
        self.agent.composer_committed_atoms.clear();
        self.agent.pasted_blocks.clear();
        self.agent.next_paste_seq = 0;
        self.agent.composer_expanded = false;

        self.agent.composer.set_text("");
        self.agent.completion_menu = None;
        self.send_or_queue_agent_prompt_with_chips(rewritten, display_text, images, image_chips);
    }

    /// 按忙闲状态与 `QueuedMode` 决定直接发送、实时 Steer 或入队等待。
    pub(crate) fn send_or_queue_agent_prompt(
        &mut self,
        prompt_text: String,
        display_text: String,
        images: Vec<ImagePayload>,
    ) {
        let chips = images
            .iter()
            .enumerate()
            .map(|(i, img)| ImageChip {
                label: super::composer_atoms::image_placeholder_label(i + 1),
                path: None,
                mime_type: Some(img.mime_type.clone()),
                base64_data: Some(img.base64_data.clone()),
                expanded: true,
            })
            .collect();
        self.send_or_queue_agent_prompt_with_chips(prompt_text, display_text, images, chips);
    }

    /// 携带已组装好的用户气泡 `ImageChip` 发送或排队提示词，确保用户气泡实时渲染全部图片。
    pub(crate) fn send_or_queue_agent_prompt_with_chips(
        &mut self,
        prompt_text: String,
        display_text: String,
        images: Vec<ImagePayload>,
        image_chips: Vec<ImageChip>,
    ) {
        self.ensure_agent_started();
        if self.agent.busy && self.agent.queued_mode == winc_agent::QueuedMode::Queue {
            self.agent.prompt_queue.push_back(QueuedPrompt {
                text: prompt_text,
                display_text,
                images,
                image_chips,
                pushed_to_transcript: false,
            });
            self.agent
                .push_toast("已加入待发送队列（Shift+Enter 可插话引导）", false);
            self.request_redraw();
            return;
        }

        // 实时发送或空闲发包时将文本与真实图片芯片一同写入用户气泡并投递给后端；忙碌时标记为并发插话
        super::steer::push_user_or_steer(
            &mut self.agent,
            display_text.clone(),
            image_chips.clone(),
        );
        self.agent.auto_follow = true;
        self.dispatch_agent_prompt_with_chips(prompt_text, display_text, images, image_chips);
    }

    /// 立即引导（Live Steer）：即使当前模式为 `Queue`，也将输入直接作为引导指令发出。
    pub(crate) fn agent_steer_now(&mut self) {
        if self.agent.child_view.is_some() {
            self.submit_child_worker_text();
            return;
        }
        let raw_draft = self.agent.composer.text().to_string();
        let raw_text = expand_pasted_placeholders(&raw_draft, &self.agent.pasted_blocks);
        let trimmed = raw_text.trim();
        if self.agent.attached_images.is_empty()
            && self.agent.attached_contexts.is_empty()
            && trimmed.split_whitespace().next().is_some_and(|cmd| {
                ["/bg-tools", "/bg", "/btw"].iter().any(|s| cmd.eq_ignore_ascii_case(s))
            })
        {
            let cmd = trimmed.to_owned();
            self.agent.composer.set_text("");
            self.agent.pasted_blocks.clear();
            self.agent.next_paste_seq = 0;
            self.agent.composer_expanded = false;
            self.agent.completion_menu = None;
            self.execute_agent_input_text(cmd);
            return;
        }
        if trimmed.is_empty()
            && self.agent.attached_images.is_empty()
            && self.agent.attached_contexts.is_empty()
        {
            // 若输入框为空且队列有待发条，立刻弹出首条触发引导
            if let Some(next) = self.agent.prompt_queue.pop_front() {
                if !next.pushed_to_transcript {
                    super::steer::push_user_or_steer(
                        &mut self.agent,
                        next.display_text.clone(),
                        next.image_chips.clone(),
                    );
                }
                self.dispatch_agent_prompt_with_chips(
                    next.text,
                    next.display_text,
                    next.images,
                    next.image_chips,
                );
            }
            return;
        }
        let (body, display_text) = self.build_prompt_and_display_with_attachments(&raw_text);
        let cwd = self.agent_cwd();
        let is_builtin = self.active_agent_is_builtin();
        let skills = self.agent.completion.skills_for(&cwd);
        let rewritten = rewrite_skill_mentions_for_backend(
            &body,
            skills,
            &self.agent.available_commands,
            is_builtin,
        );
        let (images, image_chips) =
            attached_images_to_payloads_and_chips(std::mem::take(&mut self.agent.attached_images));
        self.agent.next_image_seq = 0;
        self.agent.composer_committed_atoms.clear();
        self.agent.pasted_blocks.clear();
        self.agent.next_paste_seq = 0;
        self.agent.composer_expanded = false;
        self.agent.composer.set_text("");
        self.agent.completion_menu = None;
        super::steer::push_user_or_steer(
            &mut self.agent,
            display_text.clone(),
            image_chips.clone(),
        );
        self.dispatch_agent_prompt_with_chips(rewritten, display_text, images, image_chips);
    }

    /// 停止当前正在执行的模型回合。
    pub(crate) fn cancel_agent_turn(&mut self) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::Cancel { session_id: sid });
        }
        self.agent.push_toast("正在中断当前执行…", false);
        self.request_redraw();
    }

    /// 尝试从系统剪贴板粘贴图片进 Agent 输入框（插入缩略图并打入 `[图片 #N]` 占位文本），返回是否消费了粘贴动作。
    pub(crate) fn paste_image_into_agent(&mut self) -> bool {
        let Some(png) = self.clipboard.png() else {
            return false;
        };
        let _ = self.insert_composer_image(&png, "image/png", None, "剪贴板图片");
        true
    }

    /// 撤销并取回队列中的最后一条待发提示词放回输入框继续编辑。
    pub(crate) fn pop_queued_prompt_to_composer(&mut self) {
        if let Some(item) = self.agent.prompt_queue.pop_back() {
            self.agent.composer.set_text(&item.display_text);
            self.on_agent_composer_changed();
        }
    }

    /// 【Winc Agent】【输入历史】记录用户提交的纯文本正文并同步到共享偏好文件。
    pub(crate) fn remember_agent_input_history(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let mut history_text = text.to_owned();
        for image in &self.agent.attached_images {
            history_text = history_text.replace(&image.label, "");
        }
        if history_text.trim().is_empty() {
            return;
        }
        self.agent.composer.remember_text(&history_text);
        self.agent.input_history = self
            .agent
            .composer
            .history_entries_for_persistence();
        self.agent.prefs.input_history = self.agent.input_history.clone();
        self.agent.prefs.save();
    }

    /// 统一分派来自 `Agent*` 焦点域的键盘交互事件（多行输入框、补全弹窗、模态浮层与内联编辑）。
    pub(in crate::app) fn on_key_agent_focus(
        &mut self,
        event: &KeyEvent,
        base: &str,
        cmd: bool,
    ) {
        let shift = self.pointer.modifiers.shift_key();
        let alt = self.pointer.modifiers.alt_key();
        let Focus::Agent(af) = self.focus else {
            return;
        };
        match af {
            super::AgentFocus::InlineEdit => match &event.logical_key {
                Key::Named(NamedKey::Escape) => self.close_agent_inline_edit(),
                Key::Named(NamedKey::Enter) => self.submit_agent_inline_edit(),
                _ => self.on_key_field(event, base, cmd),
            },
            super::AgentFocus::HistoryEdit => self.on_key_agent_history_edit(event, base, cmd),
            super::AgentFocus::SidebarFilter => match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if !self.agent.sidebar_filter.text().is_empty() {
                        self.agent.sidebar_filter.set_text("");
                        self.agent.thread_list_scroll = 0.0;
                        self.request_redraw();
                    } else {
                        self.focus = Focus::Agent(super::AgentFocus::Panel);
                    }
                }
                _ => self.on_key_field(event, base, cmd),
            },
            super::AgentFocus::Composer => match &event.logical_key {
                Key::Named(NamedKey::Escape) if self.exit_child_agent_view() => {}
                Key::Named(NamedKey::Escape) => {
                    if !self.dismiss_agent_completion() {
                        if self.agent.busy {
                            self.cancel_agent_turn();
                        } else {
                            self.focus = Focus::Editor;
                        }
                    }
                }
                Key::Named(NamedKey::ArrowUp) if self.agent.completion_menu.is_some() => {
                    self.move_agent_completion(-1);
                }
                Key::Named(NamedKey::ArrowUp)
                    if self.agent.child_view.is_none()
                        && self.agent.composer.text().is_empty() =>
                {
                    if !self.agent.prompt_queue.is_empty() {
                        self.pop_queued_prompt_to_composer();
                    } else {
                        self.agent.composer.recall(true);
                        self.on_agent_composer_changed();
                    }
                }
                Key::Named(NamedKey::ArrowLeft)
                    if self.agent.child_view.is_none()
                        && self.agent.composer.text().trim().is_empty() =>
                {
                    self.execute_agent_input_text("/tree".into());
                }
                Key::Named(NamedKey::ArrowDown) if self.agent.completion_menu.is_some() => {
                    self.move_agent_completion(1);
                }
                Key::Named(NamedKey::Tab) if self.agent.completion_menu.is_some() => {
                    self.accept_agent_completion();
                }
                Key::Named(NamedKey::Enter) => {
                    self.agent_composer_enter(shift || alt);
                }
                Key::Named(NamedKey::Backspace) if !cmd && !alt => {
                    if !self.composer_try_atomic_delete(false) {
                        self.on_key_field(event, base, cmd);
                    }
                }
                Key::Named(NamedKey::Delete) if !cmd && !alt => {
                    if !self.composer_try_atomic_delete(true) {
                        self.on_key_field(event, base, cmd);
                    }
                }
                Key::Named(NamedKey::ArrowLeft) if !cmd && !alt => {
                    if !self.composer_try_atomic_arrow(false, shift) {
                        self.on_key_field(event, base, cmd);
                    }
                }
                Key::Named(NamedKey::ArrowRight) if !cmd && !alt => {
                    if !self.composer_try_atomic_arrow(true, shift) {
                        self.on_key_field(event, base, cmd);
                    }
                }
                _ if cmd && base == "c"
                    && self.agent.composer.selected_text().is_empty()
                    && self.has_agent_text_selection() =>
                {
                    let _ = self.copy_agent_text_selection();
                }
                _ if cmd && base == "v" => {
                    // Shift+V 强制原样直贴不折叠；常规 Cmd/Ctrl+V 优先图片，其次按阈值折叠大段文本
                    if self.agent.child_view.is_none() && !shift && self.paste_image_into_agent() {
                        return;
                    }
                    if !self.paste_text_into_agent_composer(!shift) {
                        self.on_key_field(event, base, cmd);
                    }
                }
                _ => self.on_key_field(event, base, cmd),
            },
            super::AgentFocus::Modal => {
                if self.handle_agent_elicitation_key(event, base, cmd, shift) {
                    return;
                }
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal
                            && st.profile_back()
                        {
                            self.request_redraw();
                            return;
                        }
                        if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal
                            && p.on_escape()
                        {
                            self.request_redraw();
                            return;
                        }
                        if self.handle_agent_connect_escape() {
                            return;
                        }
                        if self.handle_agent_context_escape() {
                            return;
                        }
                        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
                            if st.editor.is_some() {
                                self.memory_modal_cancel_editor();
                                return;
                            }
                            if st.confirm_delete.is_some() {
                                self.memory_modal_cancel_delete();
                                return;
                            }
                        }
                        let _ = self.close_agent_modal();
                        return;
                    }
                    Key::Named(NamedKey::Delete)
                        if matches!(
                            &self.agent.modal,
                            Some(AgentModal::Picker(picker))
                                if picker.kind == super::modals::AgentPickerKind::Session
                                    && picker.filter.text().is_empty()
                        ) =>
                    {
                        if self.confirm_delete_agent_picker_selected() {
                            return;
                        }
                    }
                    Key::Named(NamedKey::Enter)
                        if matches!(self.agent.modal, Some(AgentModal::Memory(ref st)) if st.editor.is_some()) =>
                    {
                        let is_body = matches!(
                            &self.agent.modal,
                            Some(AgentModal::Memory(st))
                                if st.focused == super::memory_panel::MemoryFocusField::EditorBody
                        );
                        if is_body {
                            self.edit_field(|f| f.insert("\n"));
                        } else if !shift {
                            if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
                                st.focused = super::memory_panel::MemoryFocusField::EditorBody;
                            }
                            self.reset_blink();
                            self.request_redraw();
                        }
                        return;
                    }
                    Key::Named(NamedKey::Enter)
                        if matches!(self.agent.modal, Some(AgentModal::PromptConfig(_))) =>
                    {
                        let is_base = matches!(
                            &self.agent.modal,
                            Some(AgentModal::PromptConfig(st))
                                if st.focused
                                    == super::prompt_config_panel::PromptConfigField::BasePrompt
                        );
                        if is_base {
                            self.edit_field(|f| f.insert("\n"));
                        } else if !shift {
                            if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                                st.focused =
                                    super::prompt_config_panel::PromptConfigField::BasePrompt;
                            }
                            self.reset_blink();
                            self.request_redraw();
                        }
                        return;
                    }
                    Key::Named(NamedKey::Enter) if cmd && matches!(&self.agent.modal, Some(AgentModal::Connect(st)) if st.editor.is_some()) => {
                        if matches!(
                            &self.agent.modal,
                            Some(AgentModal::Connect(st))
                                if st.editor.as_ref().is_some_and(|ed| ed.model_settings.is_some())
                        ) {
                            self.connect_save_model_settings();
                        } else {
                            self.connect_save_editor(true);
                        }
                        return;
                    }
                    _ if cmd && base == "s" && matches!(&self.agent.modal, Some(AgentModal::Connect(st)) if st.editor.is_some()) => {
                        self.connect_save_editor(false);
                        return;
                    }
                    Key::Named(NamedKey::Enter) if !shift => {
                        match &self.agent.modal {
                            Some(AgentModal::Connect(_)) => {
                                self.handle_agent_connect_enter();
                                return;
                            }
                            Some(AgentModal::ModelPicker(p)) => {
                                match p.on_enter() {
                                    super::model_picker::ModelPickerEnterAction::SubmitCustomContext => {
                                        self.submit_agent_model_custom_context();
                                    }
                                    super::model_picker::ModelPickerEnterAction::CommitSelectedModel => {
                                        self.commit_agent_model_selection(None);
                                    }
                                }
                                return;
                            }
                            Some(AgentModal::Picker(_)) => {
                                self.commit_agent_picker_selection(None);
                                return;
                            }
                            Some(AgentModal::Tree(_)) => {
                                let mut nav: Option<(String, bool)> = None;
                                if let Some(AgentModal::Tree(t)) = &mut self.agent.modal {
                                    let rows = t.display_rows();
                                    match rows.get(t.selected) {
                                        Some(super::modals::TreeDisplayRow::ToolGroup {
                                            group_id,
                                            ..
                                        }) => {
                                            let gid = group_id.clone();
                                            t.toggle_tool_group(&gid);
                                        }
                                        Some(super::modals::TreeDisplayRow::Node {
                                            node_idx,
                                            ..
                                        }) => {
                                            if let Some(node) = t.snapshot.nodes.get(*node_idx) {
                                                nav = Some((node.id.clone(), t.fork_mode));
                                            }
                                        }
                                        None => {}
                                    }
                                }
                                if let Some((id, fork)) = nav {
                                    self.act_agent_tree_node(&id, fork);
                                } else {
                                    self.request_redraw();
                                }
                                return;
                            }
                            Some(AgentModal::Goal(_)) => {
                                self.submit_agent_goal(winc_agent::acp::GoalCommandOp::Set {
                                    objective: String::new(),
                                    token_budget: None,
                                });
                                return;
                            }
                            Some(AgentModal::Jev(_)) => {
                                self.save_agent_jev_modal();
                                return;
                            }
                            Some(AgentModal::AcpConfig(st)) => {
                                if st.focused == super::acp_panel::AcpFormField::Env {
                                    self.edit_field(|f| f.insert("\n"));
                                } else {
                                    self.save_agent_acp_modal(false);
                                }
                                return;
                            }
                            Some(AgentModal::CodeMode(_)) => {
                                self.save_agent_codemode_modal();
                                return;
                            }
                            Some(AgentModal::PersonalHub(st)) => {
                                if st.profile.multiline() && st.profile.focus == Some(false) && !cmd {
                                    self.edit_field(|f| f.insert("\n"));
                                } else if let Some(action) = st.enter_action() {
                                    self.handle_agent_personal_hit(action, 0.0, 0.0);
                                }
                                return;
                            }
                            Some(AgentModal::Btw(_)) => {
                                self.submit_agent_btw_input();
                                return;
                            }
                            _ => {}
                        }
                    }
                    Key::Named(NamedKey::Tab) => {
                        if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal
                            && p.on_tab()
                        {
                            self.request_redraw();
                            return;
                        }
                        if let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal {
                            st.step_field(shift);
                            self.request_redraw();
                            return;
                        }
                        if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
                            st.focused = st.focused.step(shift);
                            self.reset_blink();
                            self.request_redraw();
                            return;
                        }
                        if let Some(AgentModal::Connect(st)) = &mut self.agent.modal
                            && let Some(ed) = &mut st.editor
                        {
                            ed.step_focus(shift);
                            self.reset_blink();
                            self.request_redraw();
                            return;
                        }
                        if let Some(AgentModal::AcpConfig(st)) = &mut self.agent.modal {
                            st.step_focus(shift);
                            self.reset_blink();
                            self.request_redraw();
                            return;
                        }
                        if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                            st.focused = st.focused.toggle();
                            self.reset_blink();
                            self.request_redraw();
                            return;
                        }
                        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal
                            && st.editor.is_some()
                        {
                            st.focused = match st.focused {
                                super::memory_panel::MemoryFocusField::EditorName => {
                                    super::memory_panel::MemoryFocusField::EditorBody
                                }
                                _ => super::memory_panel::MemoryFocusField::EditorName,
                            };
                            self.reset_blink();
                            self.request_redraw();
                            return;
                        }
                    }
                    Key::Named(NamedKey::ArrowUp)
                        if self.pointer.modifiers.alt_key()
                            && self.move_agent_model_order_selected(-1) =>
                    {
                        return;
                    }
                    Key::Named(NamedKey::ArrowDown)
                        if self.pointer.modifiers.alt_key()
                            && self.move_agent_model_order_selected(1) =>
                    {
                        return;
                    }
                    Key::Named(NamedKey::ArrowUp) if self.step_agent_modal_cursor(-1) => {
                        return;
                    }
                    Key::Named(NamedKey::ArrowDown) if self.step_agent_modal_cursor(1) => {
                        return;
                    }
                    _ if cmd
                        && base == "s"
                        && matches!(self.agent.modal, Some(AgentModal::PromptConfig(_))) =>
                    {
                        self.save_agent_prompt_config_modal();
                        return;
                    }
                    _ if cmd
                        && base == "s"
                        && matches!(self.agent.modal, Some(AgentModal::CodeMode(_))) =>
                    {
                        self.save_agent_codemode_modal();
                        return;
                    }
                    _ if cmd
                        && base == "s"
                        && matches!(self.agent.modal, Some(AgentModal::Memory(ref st)) if st.editor.is_some()) =>
                    {
                        self.memory_modal_save_editor();
                        return;
                    }
                    _ => {
                        if self.handle_agent_image_viewer_key(&event.logical_key, base, shift) {
                            return;
                        }
                    }
                }
                if self.agent_modal_focused_field_mut().is_some() {
                    self.on_key_field(event, base, cmd);
                }
            }
            super::AgentFocus::Panel => match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if self.has_agent_text_selection() {
                        self.clear_agent_text_selection();
                    } else if self.exit_child_agent_view() {
                        // 已从子 Agent 视图返回主会话
                    } else if !self.close_agent_modal() {
                        self.focus = Focus::Editor;
                    }
                }
                _ if cmd && base == "c" => {
                    let _ = self.copy_agent_text_selection();
                }
                _ if cmd && base == "a" => {
                    let _ = self.select_all_agent_assistant_entry();
                }
                Key::Named(NamedKey::PageUp) => {
                    if let Some(cv) = &mut self.agent.child_view {
                        cv.auto_follow = false;
                        cv.scroll = (cv.scroll - 260.0).max(0.0);
                    } else {
                        self.agent.auto_follow = false;
                        self.agent.timeline_scroll = (self.agent.timeline_scroll - 260.0).max(0.0);
                    }
                    self.request_redraw();
                }
                Key::Named(NamedKey::PageDown) => {
                    if let Some(cv) = &mut self.agent.child_view {
                        cv.scroll = (cv.scroll + 260.0).min(cv.max_scroll);
                        cv.auto_follow = cv.scroll >= cv.max_scroll - 2.0;
                    } else {
                        self.agent.timeline_scroll = (self.agent.timeline_scroll + 260.0)
                            .min(self.agent.timeline_max_scroll);
                        self.agent.auto_follow =
                            self.agent.timeline_scroll >= self.agent.timeline_max_scroll - 2.0;
                    }
                    self.request_redraw();
                }
                _ => {}
            },
        }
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
                AgentModal::Goal(g) => {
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
                AgentModal::PersonalHub(st) => st.contains_field_point(x, y),
                AgentModal::Btw(st) => st.contains_field_point(x, y),
                _ => false,
            };
            return hit.then_some(Focus::Agent(super::AgentFocus::Modal));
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
