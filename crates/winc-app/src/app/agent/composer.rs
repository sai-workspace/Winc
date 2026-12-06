//! Agent 多行输入器交互、发送/即时插话（Steer）、发送队列与剪贴板图片粘贴。

use winc_agent::acp::{AcpCommand, ImagePayload};
use winc_agent::completion::rewrite_skill_mentions_for_backend;
use winit::event::KeyEvent;
use winit::keyboard::{Key, NamedKey};

use super::{AgentModal, App, Focus, QueuedPrompt};
use super::ide_bridge::AttachedImage;

impl App {
    /// 当输入框文字、光标变化时刷新三触发（`/`、`#`、`@`）补全菜单与视图尺寸。
    pub(crate) fn on_agent_composer_changed(&mut self) {
        self.refresh_agent_completion();
        self.request_redraw();
    }

    /// 输入框按下 Enter 时的动作：优先采纳补全弹窗项，否则按配置直接发送或插入换行。
    pub(crate) fn agent_composer_enter(&mut self, shift_or_alt: bool) {
        if let Some(menu) = &self.agent.completion_menu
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
        let raw_text = self.agent.composer.text().to_string();
        let trimmed = raw_text.trim().to_string();
        let has_images = !self.agent.attached_images.is_empty();
        let has_contexts = !self.agent.attached_contexts.is_empty();

        if trimmed.is_empty() && !has_images && !has_contexts {
            return;
        }

        // 1. 纯斜杠指令不携带图片/上下文并立即走指令分发
        if trimmed.starts_with('/') && !has_images && !has_contexts {
            self.agent.composer.set_text("");
            self.agent.completion_menu = None;
            self.execute_agent_input_text(trimmed);
            return;
        }

        // 2. 拼接附件上下文前缀并展开 `#skill` 虚拟路径提示
        let prompt_body = self.build_prompt_with_attachments(&raw_text);
        let cwd = self.agent_cwd();
        let is_builtin = self.active_agent_is_builtin();
        let skills = self.agent.completion.skills_for(&cwd);
        let rewritten = rewrite_skill_mentions_for_backend(
            &prompt_body,
            skills,
            &self.agent.available_commands,
            is_builtin,
        );
        let images: Vec<ImagePayload> = self
            .agent
            .attached_images
            .drain(..)
            .map(|img| ImagePayload {
                mime_type: img.mime_type,
                base64_data: img.base64_data,
            })
            .collect();

        self.agent.composer.set_text("");
        self.agent.completion_menu = None;
        self.send_or_queue_agent_prompt(rewritten, raw_text, images);
    }

    /// 按忙闲状态与 `QueuedMode` 决定直接发送、实时 Steer 或入队等待。
    pub(crate) fn send_or_queue_agent_prompt(
        &mut self,
        prompt_text: String,
        display_text: String,
        images: Vec<ImagePayload>,
    ) {
        self.ensure_agent_started();
        if self.agent.busy && self.agent.queued_mode == winc_agent::QueuedMode::Queue {
            self.agent.prompt_queue.push_back(QueuedPrompt {
                text: prompt_text,
                display_text,
                images,
            });
            self.agent
                .push_toast("已加入待发送队列（Shift+Enter 可插话引导）", false);
            self.request_redraw();
            return;
        }

        // 实时发送或空闲发包时记录用户气泡并投递给后端
        self.agent.transcript.push_user(display_text.clone(), Vec::new());
        self.agent.auto_follow = true;
        self.dispatch_agent_prompt(prompt_text, display_text, images);
    }

    /// 立即引导（Live Steer）：即使当前模式为 `Queue`，也将输入直接作为引导指令发出。
    pub(crate) fn agent_steer_now(&mut self) {
        let raw_text = self.agent.composer.text().to_string();
        if raw_text.trim().is_empty() && self.agent.attached_images.is_empty() {
            // 若输入框为空且队列有待发条，立刻弹出首条触发引导
            if let Some(next) = self.agent.prompt_queue.pop_front() {
                self.agent
                    .transcript
                    .push_user(next.display_text.clone(), Vec::new());
                self.dispatch_agent_prompt(next.text, next.display_text, next.images);
            }
            return;
        }
        let body = self.build_prompt_with_attachments(&raw_text);
        let cwd = self.agent_cwd();
        let is_builtin = self.active_agent_is_builtin();
        let skills = self.agent.completion.skills_for(&cwd);
        let rewritten = rewrite_skill_mentions_for_backend(
            &body,
            skills,
            &self.agent.available_commands,
            is_builtin,
        );
        let images: Vec<ImagePayload> = self
            .agent
            .attached_images
            .drain(..)
            .map(|img| ImagePayload {
                mime_type: img.mime_type,
                base64_data: img.base64_data,
            })
            .collect();
        self.agent.composer.set_text("");
        self.agent.completion_menu = None;
        self.agent.transcript.push_user(raw_text.clone(), Vec::new());
        self.dispatch_agent_prompt(rewritten, raw_text, images);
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

    /// 尝试从系统剪贴板粘贴图片进 Agent 输入框附件胶囊（自动执行安全分辨率与体积收敛），返回是否消费了粘贴动作。
    pub(crate) fn paste_image_into_agent(&mut self) -> bool {
        let Some(png) = self.clipboard.png() else {
            return false;
        };
        if self.agent.attached_images.len() >= 8 {
            self.agent.push_toast("单条消息最多附加 8 张图片", true);
            return true;
        }
        let norm = winc_agent::normalize_image_for_llm(&png, "image/png");
        let b64 = winc_agent::encode_base64(&norm.bytes);
        let idx = self.agent.attached_images.len() + 1;
        let preview = winc_preview::image::decode_bytes(&norm.bytes).ok();
        let toast = match (norm.resized, norm.orig_dims, norm.final_dims) {
            (true, Some((ow, oh)), Some((fw, fh))) => {
                format!("已附加剪贴板图片（{ow}×{oh} 自动缩放至 {fw}×{fh}）")
            }
            _ => "已从剪贴板附加图片".to_owned(),
        };
        self.agent.attached_images.push(AttachedImage {
            label: format!("image-{idx}.png"),
            mime_type: norm.mime_type,
            base64_data: b64,
            thumb: preview,
        });
        self.agent.push_toast(toast, false);
        self.request_redraw();
        true
    }

    /// 撤销并取回队列中的最后一条待发提示词放回输入框继续编辑。
    pub(crate) fn pop_queued_prompt_to_composer(&mut self) {
        if let Some(item) = self.agent.prompt_queue.pop_back() {
            self.agent.composer.set_text(&item.display_text);
            self.on_agent_composer_changed();
        }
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
        match self.focus {
            Focus::AgentInlineEdit => match &event.logical_key {
                Key::Named(NamedKey::Escape) => self.close_agent_inline_edit(),
                Key::Named(NamedKey::Enter) => self.submit_agent_inline_edit(),
                _ => self.on_key_field(event, base, cmd),
            },
            Focus::AgentSidebarFilter => match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if !self.agent.sidebar_filter.text().is_empty() {
                        self.agent.sidebar_filter.set_text("");
                        self.agent.thread_list_scroll = 0.0;
                        self.request_redraw();
                    } else {
                        self.focus = Focus::Agent;
                    }
                }
                _ => self.on_key_field(event, base, cmd),
            },
            Focus::AgentComposer => match &event.logical_key {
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
                    if self.agent.composer.text().is_empty()
                        && !self.agent.prompt_queue.is_empty() =>
                {
                    self.pop_queued_prompt_to_composer();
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
                _ if cmd && base == "c"
                    && self.agent.composer.selected_text().is_empty()
                    && self.has_agent_text_selection() =>
                {
                    let _ = self.copy_agent_text_selection();
                }
                _ if cmd && base == "v" => {
                    if !self.paste_image_into_agent() {
                        self.on_key_field(event, base, cmd);
                    }
                }
                _ => self.on_key_field(event, base, cmd),
            },
            Focus::AgentModal => {
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        let _ = self.close_agent_modal();
                        return;
                    }
                    Key::Named(NamedKey::Enter) if !shift => {
                        match &self.agent.modal {
                            Some(AgentModal::Connect(wiz)) => match &wiz.step {
                                super::ConnectStep::ChoosePreset { selected, .. } => {
                                    let idx = *selected;
                                    self.connect_pick_preset(idx);
                                    return;
                                }
                                super::ConnectStep::EditForm { .. } => {
                                    self.submit_connect_form();
                                    return;
                                }
                                super::ConnectStep::SelectModels { .. } => {
                                    self.commit_connect_selection();
                                    return;
                                }
                                _ => {}
                            },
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
                            _ => {}
                        }
                    }
                    Key::Named(NamedKey::ArrowUp) if self.step_agent_modal_cursor(-1) => {
                        return;
                    }
                    Key::Named(NamedKey::ArrowDown) if self.step_agent_modal_cursor(1) => {
                        return;
                    }
                    _ => {}
                }
                if self.agent_modal_focused_field_mut().is_some() {
                    self.on_key_field(event, base, cmd);
                }
            }
            Focus::Agent => match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if self.has_agent_text_selection() {
                        self.clear_agent_text_selection();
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
                    self.agent.auto_follow = false;
                    self.agent.timeline_scroll = (self.agent.timeline_scroll - 260.0).max(0.0);
                    self.request_redraw();
                }
                Key::Named(NamedKey::PageDown) => {
                    self.agent.timeline_scroll = (self.agent.timeline_scroll + 260.0)
                        .min(self.agent.timeline_max_scroll);
                    self.agent.auto_follow =
                        self.agent.timeline_scroll >= self.agent.timeline_max_scroll - 2.0;
                    self.request_redraw();
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// 移动当前列表类 Agent 浮层的激活行游标。
    fn step_agent_modal_cursor(&mut self, delta: isize) -> bool {
        match &mut self.agent.modal {
            Some(AgentModal::Picker(p)) => {
                if !p.items.is_empty() {
                    let q = p.filter.text().trim().to_ascii_lowercase();
                    let count = p
                        .items
                        .iter()
                        .filter(|i| {
                            q.is_empty()
                                || i.label.to_ascii_lowercase().contains(&q)
                                || i.detail.to_ascii_lowercase().contains(&q)
                                || i.id.to_ascii_lowercase().contains(&q)
                        })
                        .count();
                    if count > 0 {
                        p.selected = (p.selected as isize + delta).rem_euclid(count as isize) as usize;
                        self.request_redraw();
                    }
                }
                true
            }
            Some(AgentModal::Tree(t)) => {
                t.step_selection(delta);
                self.request_redraw();
                true
            }
            Some(AgentModal::Connect(w)) => {
                if let super::ConnectStep::ChoosePreset { presets, selected } = &mut w.step
                    && !presets.is_empty()
                {
                    let count = presets.len() as isize;
                    *selected = (*selected as isize + delta).rem_euclid(count) as usize;
                    self.request_redraw();
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// 检测坐标 `(x, y)` 是否落在一个可见的 Agent 输入文本框内，返回其对应 `Focus` 域。
    pub(in crate::app) fn agent_field_at(&self, x: f32, y: f32) -> Option<Focus> {
        if let Some(modal) = &self.agent.modal {
            let hit = match modal {
                AgentModal::Connect(wiz) => match &wiz.step {
                    super::ConnectStep::EditForm {
                        provider_id,
                        base_url,
                        api_key,
                        manual_model,
                        ..
                    } => {
                        provider_id.view.area.contains(x, y)
                            || base_url.view.area.contains(x, y)
                            || api_key.view.area.contains(x, y)
                            || manual_model.view.area.contains(x, y)
                    }
                    super::ConnectStep::SelectModels { filter, .. } => {
                        filter.view.area.contains(x, y)
                    }
                    _ => false,
                },
                AgentModal::Picker(p) => p.shows_search() && p.filter.view.area.contains(x, y),
                AgentModal::Goal(g) => {
                    g.objective.view.area.contains(x, y)
                        || g.token_budget.view.area.contains(x, y)
                        || g.max_turns.view.area.contains(x, y)
                }
                _ => false,
            };
            return hit.then_some(Focus::AgentModal);
        }
        if let Some(el) = &self.agent.elicitation
            && let Some(tf) = el.custom_inputs.get(el.field_index)
            && tf.view.area.contains(x, y)
        {
            return Some(Focus::AgentModal);
        }
        if let Some(inline) = &self.agent.inline_edit
            && inline.input.view.area.contains(x, y)
        {
            return Some(Focus::AgentInlineEdit);
        }
        if self.agent.open
            && self.layout.agent.w > 0.0
            && self.agent.composer.view.area.contains(x, y)
        {
            return Some(Focus::AgentComposer);
        }
        if ((self.panels.sidebar.visible
            && self.panels.sidebar.view == crate::layout::SidebarView::Agent)
            || (self.agent.open && self.agent.maximized))
            && self.agent.sidebar_filter.view.area.contains(x, y)
        {
            return Some(Focus::AgentSidebarFilter);
        }
        None
    }
}
