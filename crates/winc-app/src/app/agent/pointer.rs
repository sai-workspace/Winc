//! Agent 面板、侧栏线程列表、补全弹窗、浮层与 Ctrl/Cmd+K 内联编辑的鼠标交互逻辑。

use winc_agent::acp::GoalCommandOp;

use super::modals::AgentModal;
use super::{AgentHit, App, Focus, MIN_AGENT_WIDTH};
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
    pub(in crate::app) fn agent_pointer_target_at(&self, x: f32, y: f32) -> Option<AgentPointerTarget> {
        // 1. 浮层（Connect / Picker / Tree / Goal / Inspector）置顶阻断全部底层区域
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
                self.handle_agent_hit_click(hit, x, y);
            }
            AgentPointerTarget::Divider => {
                if self.click_count(x, y) == 2 {
                    self.agent.width = super::DEFAULT_AGENT_WIDTH;
                    self.state.agent_width = Some(super::DEFAULT_AGENT_WIDTH);
                    self.relayout();
                    self.request_redraw();
                } else {
                    self.pointer.drag = Drag::AgentDivider {
                        anchor: x,
                        start_width: self.layout.agent.w.max(MIN_AGENT_WIDTH),
                    };
                }
            }
            AgentPointerTarget::ModalBody => {
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                if self.field_at(x, y) == Some(Focus::Agent(super::AgentFocus::Modal)) {
                    self.click_field(x, y);
                }
                self.request_redraw();
            }
            AgentPointerTarget::CompletionBody => self.focus_agent_completion_body(),
            AgentPointerTarget::InlineEditBody => {
                self.focus = Focus::Agent(super::AgentFocus::InlineEdit);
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
                    self.focus = Focus::Agent(super::AgentFocus::Panel);
                    self.request_redraw();
                }
            }
        }
    }

    /// 派发并执行具体 [`AgentHit`] 控件点击。
    pub(in crate::app) fn handle_agent_hit_click(&mut self, hit: AgentHit, x: f32, y: f32) {
        if self.agent.child_view.is_some() && self.handle_child_view_timeline_toggle(hit) {
            return;
        }
        match hit {
            AgentHit::AgentTab(idx) => {
                self.activate_agent_tab_at(idx);
            }
            AgentHit::AgentTabClose(idx) => {
                self.close_agent_tab_at(idx);
            }
            AgentHit::HeaderThreadSwitcher => {
                self.open_agent_picker(super::AgentPickerKind::Session);
            }
            AgentHit::HeaderNewThread => self.new_agent_thread(),
            AgentHit::HeaderTree => self.execute_agent_input_text("/tree".into()),
            AgentHit::HeaderGoal | AgentHit::GoalTurnBadge(_) => self.open_agent_goal_modal(),
            AgentHit::HeaderDockSide => self.toggle_agent_dock_side(),
            AgentHit::HideWelcomeEditor => self.set_agent_hide_welcome(true),
            AgentHit::HeaderShowWelcome => self.set_agent_hide_welcome(false),
            AgentHit::HeaderClose => self.close_agent(),
            AgentHit::HeaderAutoFollow => {
                self.agent.auto_follow = !self.agent.auto_follow;
                if self.agent.auto_follow {
                    self.agent.timeline_scroll = self.agent.timeline_max_scroll;
                }
                self.request_redraw();
            }
            AgentHit::OverviewTick(idx) => self.jump_to_agent_overview_tick(idx),
            AgentHit::StickyUserPrompt => self.jump_to_agent_sticky_prompt(),
            AgentHit::StickyFoldCollapse => self.collapse_agent_sticky_fold(),
            AgentHit::ThreadSelect(idx) | AgentHit::RecentResume(idx) => {
                let rows = self.agent_thread_rows();
                if let Some(row) = rows.get(idx) {
                    let tab_key = row.tab_key.clone();
                    let sid = row.session_id.clone();
                    let backend = row.backend.clone();
                    let cwd = row.cwd.clone();
                    self.open_agent();
                    if let Some(key) = tab_key {
                        self.activate_agent_tab_by_key(&key);
                    } else {
                        self.switch_or_resume_agent_thread_for_backend(
                            &sid,
                            Some(&backend),
                            (!cwd.trim().is_empty()).then_some(cwd.as_str()),
                        );
                    }
                }
            }
            AgentHit::ThreadClose(idx) => {
                self.close_agent_thread_at_row(idx);
            }
            AgentHit::SidebarFilterInput => {
                self.focus = Focus::Agent(super::AgentFocus::SidebarFilter);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::SidebarFilterClear => {
                self.agent.sidebar_filter.set_text("");
                self.agent.thread_list_scroll = 0.0;
                self.agent.thread_list_scroll_target = None;
                self.request_redraw();
            }
            AgentHit::SidebarBackendFilter(slot) => {
                self.agent.sidebar_backend_filter = match slot {
                    1 => Some("builtin".to_owned()),
                    2 => Some("agy".to_owned()),
                    3 => Some("codex".to_owned()),
                    4 => Some("claude".to_owned()),
                    _ => None,
                };
                self.agent.thread_list_scroll = 0.0;
                self.agent.thread_list_scroll_target = None;
                self.request_redraw();
            }
            AgentHit::SidebarAddWorkspace => self.trigger_agent_add_workspace(),
            AgentHit::SidebarWorkspaceToggle(idx) => {
                let items = self.agent_workspace_items();
                if let Some(ws) = items.get(idx) {
                    let key = super::workspaces::normalize_ws_key(&ws.path.to_string_lossy());
                    if !self.agent.collapsed_workspaces.remove(&key) {
                        self.agent.collapsed_workspaces.insert(key);
                    }
                    self.request_redraw();
                }
            }
            AgentHit::SidebarWorkspaceNewThread(idx) => {
                let items = self.agent_workspace_items();
                if let Some(ws) = items.get(idx) {
                    self.open_agent();
                    self.new_agent_thread_in_workspace(ws.path.clone());
                }
            }
            AgentHit::SidebarWorkspaceShowMore(idx) => {
                let items = self.agent_workspace_items();
                if let Some(ws) = items.get(idx) {
                    let key = super::workspaces::normalize_ws_key(&ws.path.to_string_lossy());
                    let now_all = if self.agent.expanded_all_workspaces.remove(&key) {
                        false
                    } else {
                        self.agent.expanded_all_workspaces.insert(key);
                        true
                    };
                    if idx == 0 {
                        self.agent.sidebar_show_all_project = now_all;
                    }
                    self.request_redraw();
                }
            }
            AgentHit::SidebarProjectToggle => {
                self.agent.sidebar_project_expanded = !self.agent.sidebar_project_expanded;
                if let Some(first) = self.agent_workspace_items().first() {
                    let key = super::workspaces::normalize_ws_key(&first.path.to_string_lossy());
                    if self.agent.sidebar_project_expanded {
                        self.agent.collapsed_workspaces.remove(&key);
                    } else {
                        self.agent.collapsed_workspaces.insert(key);
                    }
                }
                self.request_redraw();
            }
            AgentHit::SidebarShowMore => {
                self.agent.sidebar_show_all_project = !self.agent.sidebar_show_all_project;
                if let Some(first) = self.agent_workspace_items().first() {
                    let key = super::workspaces::normalize_ws_key(&first.path.to_string_lossy());
                    if self.agent.sidebar_show_all_project {
                        self.agent.expanded_all_workspaces.insert(key);
                    } else {
                        self.agent.expanded_all_workspaces.remove(&key);
                    }
                }
                self.request_redraw();
            }
            AgentHit::SidebarChatsToggle => {
                self.agent.sidebar_chats_expanded = !self.agent.sidebar_chats_expanded;
                self.request_redraw();
            }
            AgentHit::PinnedHudTab(tab) => {
                let next = if self.agent.pinned_hud_tab == Some(tab) {
                    None
                } else {
                    Some(tab)
                };
                self.agent.pinned_hud_tab = next;
                self.agent.plan_expanded = next == Some(0);
                self.agent.files_strip_expanded = next == Some(1);
                self.request_redraw();
            }
            AgentHit::TogglePlan => {
                self.agent.plan_expanded = !self.agent.plan_expanded;
                self.agent.pinned_hud_tab = self.agent.plan_expanded.then_some(0);
                if self.agent.plan_expanded {
                    self.agent.files_strip_expanded = false;
                }
                self.request_redraw();
            }
            AgentHit::ToggleFilesStrip => {
                self.agent.files_strip_expanded = !self.agent.files_strip_expanded;
                self.agent.pinned_hud_tab = self.agent.files_strip_expanded.then_some(1);
                if self.agent.files_strip_expanded {
                    self.agent.plan_expanded = false;
                }
                self.request_redraw();
            }
            AgentHit::ThoughtToggle(entry_id) => {
                let was_model_expanded = self.collapse_expanded_thought_display(entry_id);
                let removed = self.agent.expanded_thoughts.remove(&entry_id);
                if !removed && !was_model_expanded {
                    self.agent.expanded_thoughts.insert(entry_id);
                }
                self.agent.timeline_scroll_target = None;
                self.request_redraw();
            }
            AgentHit::ThoughtCollapse(entry_id) => {
                self.agent.expanded_thoughts.remove(&entry_id);
                self.collapse_expanded_thought_display(entry_id);
                self.agent.timeline_scroll_target = None;
                self.request_redraw();
            }
            AgentHit::ToolToggle(entry_id) | AgentHit::ToolCollapse(entry_id) => {
                if !self.agent.expanded_tools.remove(&entry_id) {
                    self.agent.expanded_tools.insert(entry_id);
                }
                self.request_redraw();
            }
            AgentHit::ToolOutputExpand(entry_id) => {
                if self.agent.expanded_full_outputs.remove(&entry_id) {
                    self.agent.fold_state.reset_to_preview(entry_id);
                } else {
                    self.agent.expanded_full_outputs.insert(entry_id);
                    self.agent.fold_state.reveal_all(entry_id);
                }
                self.request_redraw();
            }
            AgentHit::ToolOutputStep(entry_id) => {
                self.agent.fold_state.reveal_step(entry_id);
                self.request_redraw();
            }
            AgentHit::ToolOutputPreview(entry_id) => {
                self.agent.expanded_full_outputs.remove(&entry_id);
                self.agent.fold_state.reset_to_preview(entry_id);
                self.request_redraw();
            }
            AgentHit::ToolReadFullFile(entry_id) => {
                self.agent.expanded_full_outputs.insert(entry_id);
                self.agent.fold_state.enable_full_file(entry_id);
                self.request_redraw();
            }
            AgentHit::TurnChangesToggle(turn_id) => {
                self.agent.fold_state.toggle_turn_changes(turn_id);
                self.request_redraw();
            }
            AgentHit::TurnWorkToggle(turn_id) => {
                self.agent.fold_state.toggle_turn_work(turn_id);
                self.request_redraw();
            }
            AgentHit::PlanEntryToggle(entry_id) => {
                if !self.agent.expanded_plans.remove(&entry_id) {
                    self.agent.expanded_plans.insert(entry_id);
                }
                self.request_redraw();
            }
            AgentHit::ReadGroupToggle(group_id) => {
                if !self.agent.expanded_read_groups.remove(&group_id) {
                    self.agent.expanded_read_groups.insert(group_id);
                }
                self.request_redraw();
            }
            AgentHit::ToolDiffOpen(idx) => {
                if let Some(diff) = self.hits.agent.tool_diffs.get(idx).cloned() {
                    self.open_agent_diff(&diff);
                }
            }
            AgentHit::ToolOpenFile(idx) => {
                if let Some((path, line)) = self.hits.agent.file_targets.get(idx).cloned() {
                    self.open_agent_location(&path, line);
                }
            }
            AgentHit::ToolOpenUrl(idx) => self.open_agent_url_target(idx),
            AgentHit::CodeCopy(cid) => {
                if let Some(code) = self.hits.agent.code_text(cid) {
                    self.copy_agent_text(&code);
                }
            }
            AgentHit::CodeInsert(cid) => {
                if let Some(code) = self.hits.agent.code_text(cid) {
                    self.insert_code_into_active_editor(&code);
                }
            }
            AgentHit::NoticeCopy(eid) => {
                if let Some(text) = self.hits.agent.assistant_text(eid) {
                    self.copy_agent_text(&text);
                }
            }
            AgentHit::ImagePreview(idx) => {
                if let Some(key) = self.hits.agent.image_keys.get(idx).cloned() {
                    if !key.starts_with("entry:") {
                        self.open_agent_location(&key, None);
                    } else {
                        self.agent.push_toast("图像缓存已就绪", false);
                    }
                }
            }
            AgentHit::QueuedRemove(idx) => {
                if idx < self.agent.prompt_queue.len() {
                    self.agent.prompt_queue.remove(idx);
                    self.request_redraw();
                }
            }
            AgentHit::QueuedSteer(idx) => {
                if let Some(next) = self.agent.prompt_queue.remove(idx) {
                    if !next.pushed_to_transcript {
                        self.agent
                            .transcript
                            .push_user(next.display_text.clone(), next.image_chips.clone());
                    }
                    self.dispatch_agent_prompt_with_chips(
                        next.text,
                        next.display_text,
                        next.images,
                        next.image_chips,
                    );
                }
            }
            AgentHit::EmptyConnectCta => self.open_agent_connect_wizard(),
            AgentHit::EmptyStarter(idx) => {
                let text = match idx {
                    0 => "梳理当前代码库核心架构、关键入口与模块职责划分。",
                    1 => "审查当前未提交的 Git 改动，指出潜在风险与改进点。",
                    _ => "定位当前构建或测试中的错误并直接修复验证。",
                };
                self.agent.composer.set_text(text);
                self.agent
                    .composer
                    .set_caret(self.agent.composer.text().len(), false);
                self.focus = Focus::Agent(super::AgentFocus::Composer);
                self.on_agent_composer_changed();
            }
            AgentHit::PermissionOption(idx) => self.answer_agent_permission(Some(idx)),
            AgentHit::ElicitationOption(idx) => self.elicitation_toggle_option(idx),
            AgentHit::ElicitationCustomInput => {
                if let Some(el) = &mut self.agent.elicitation {
                    el.editing_custom = true;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::ElicitationPrev => self.step_agent_elicitation(-1),
            AgentHit::ElicitationNext => self.step_agent_elicitation(1),
            AgentHit::ElicitationSubmit => self.submit_agent_elicitation(true),
            AgentHit::ElicitationCancel => self.submit_agent_elicitation(false),
            AgentHit::ComposerInput => {
                self.focus = Focus::Agent(super::AgentFocus::Composer);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::ComposerExpandToggle => self.toggle_agent_composer_expanded(),
            AgentHit::ComposerExpandPaste(idx) => self.expand_composer_pasted_block(idx),
            AgentHit::ComposerRemovePaste(idx) => self.remove_composer_pasted_block(idx),
            AgentHit::ComposerAttachContext => self.pick_agent_attachment(),
            AgentHit::ComposerToggleAutoAttach => {
                self.agent.auto_attach_active = !self.agent.auto_attach_active;
                self.request_redraw();
            }
            AgentHit::ComposerRemoveContext(idx) => {
                if idx < self.agent.attached_contexts.len() {
                    self.agent.attached_contexts.remove(idx);
                    self.request_redraw();
                }
            }
            AgentHit::ComposerPreviewImage(idx) => self.open_composer_image(idx),
            AgentHit::ComposerRemoveImage(idx) => self.remove_composer_image_at(idx),
            AgentHit::UserImageOpen(entry_id, idx) => self.open_user_bubble_image(entry_id, idx),
            AgentHit::ComposerPickWorkspace => self.open_agent_workspace_picker(),
            AgentHit::ComposerGitBranch => {}
            AgentHit::ComposerCodeMode => self.open_agent_codemode_modal(),
            AgentHit::ComposerPickMode => self.open_agent_picker(super::AgentPickerKind::Mode),
            AgentHit::ComposerPickModel => self.open_agent_picker(super::AgentPickerKind::Model),
            AgentHit::ComposerPickEffort => self.open_agent_picker(super::AgentPickerKind::Effort),
            AgentHit::ComposerContextMeter => self.open_agent_context_window(),
            AgentHit::ComposerSubmit => {
                if self.agent.busy {
                    self.agent_steer_now();
                } else {
                    self.submit_agent_composer();
                }
            }
            AgentHit::ComposerStop => self.cancel_agent_turn(),
            AgentHit::CompletionItem(idx) => self.activate_agent_completion_item(idx),
            AgentHit::ModalBackdrop | AgentHit::ModalClose => {
                let _ = self.close_agent_modal();
            }
            AgentHit::Connect(action) => self.handle_agent_connect_hit(action, x, y),
            AgentHit::PickerItem(idx) => self.commit_agent_picker_selection(Some(idx)),
            AgentHit::PickerItemClose(idx) => self.close_agent_picker_session_tab(idx),
            AgentHit::PickerBackendTab(idx) => {
                let tabs = self.agent_route_tabs();
                if let Some(tab) = tabs.get(idx) {
                    let spec = tab.spec_id.clone();
                    let active = tab.active;
                    let _ = self.close_agent_modal();
                    if !active {
                        self.switch_agent_backend(&spec);
                    }
                }
            }
            AgentHit::PickerAddProvider => {
                let _ = self.close_agent_modal();
                self.open_agent_route_hub();
            }
            AgentHit::PickerSearchField
            | AgentHit::PickerAddWorkspace
            | AgentHit::PickerEffortOption(_)
            | AgentHit::PickerContextOption(_)
            | AgentHit::PickerContextCustomToggle
            | AgentHit::PickerContextInput
            | AgentHit::PickerContextApply => {
                self.handle_agent_picker_control_hit(hit, x, y);
            }
            AgentHit::TreeItem(row_idx) => {
                let double = self.click_count(x, y) >= 2;
                let mut navigate: Option<(String, bool)> = None;
                if let Some(AgentModal::Tree(tree)) = &mut self.agent.modal {
                    let rows = tree.display_rows();
                    if let Some(row) = rows.get(row_idx) {
                        match row {
                            super::modals::TreeDisplayRow::ToolGroup { group_id, .. } => {
                                let gid = group_id.clone();
                                tree.selected = row_idx;
                                tree.toggle_tool_group(&gid);
                            }
                            super::modals::TreeDisplayRow::Node { node_idx, .. } => {
                                let same = tree.selected == row_idx;
                                tree.selected = row_idx;
                                if same
                                    && double
                                    && let Some(node) = tree.snapshot.nodes.get(*node_idx)
                                {
                                    navigate = Some((node.id.clone(), tree.fork_mode));
                                }
                            }
                        }
                    }
                }
                if let Some((id, fork)) = navigate {
                    self.act_agent_tree_node(&id, fork);
                    return;
                }
                self.request_redraw();
            }
            AgentHit::TreeToggleAllTools => {
                if let Some(AgentModal::Tree(tree)) = &mut self.agent.modal {
                    tree.toggle_all_tools();
                    self.request_redraw();
                }
            }
            AgentHit::TreeSummarizeToggle => {
                if let Some(AgentModal::Tree(tree)) = &mut self.agent.modal {
                    tree.fork_mode = !tree.fork_mode;
                    self.request_redraw();
                }
            }
            AgentHit::TreeConfirm => {
                if let Some(AgentModal::Tree(tree)) = &self.agent.modal
                    && let Some(id) = tree.selected_node_id()
                {
                    let fork = tree.fork_mode;
                    self.act_agent_tree_node(&id, fork);
                }
            }
            AgentHit::GoalField(idx) => {
                if let Some(AgentModal::Goal(g)) = &mut self.agent.modal {
                    g.focused_field = idx as usize;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::GoalAutoToggle => {
                if let Some(AgentModal::Goal(g)) = &mut self.agent.modal {
                    g.auto_continue = !g.auto_continue;
                    self.request_redraw();
                }
            }
            AgentHit::GoalStart => self.submit_agent_goal(GoalCommandOp::Set {
                objective: String::new(),
                token_budget: None,
            }),
            AgentHit::GoalPause => {
                self.submit_agent_goal(GoalCommandOp::UpdateStatus(
                    winc_agent::acp::ThreadGoalStatus::Paused,
                ));
            }
            AgentHit::GoalResume => {
                self.submit_agent_goal(GoalCommandOp::UpdateStatus(
                    winc_agent::acp::ThreadGoalStatus::Active,
                ));
            }
            AgentHit::GoalStop => self.submit_agent_goal(GoalCommandOp::Clear),
            AgentHit::InspectorTab(show_tools) => {
                if let Some(AgentModal::Inspector(ins)) = &mut self.agent.modal
                    && ins.show_tools != show_tools
                {
                    ins.show_tools = show_tools;
                    ins.scroll = 0.0;
                    self.request_redraw();
                }
            }
            AgentHit::InspectorCopy => {
                if let Some(AgentModal::Inspector(ins)) = &self.agent.modal {
                    let text = if ins.show_tools {
                        let mut out = String::new();
                        for t in &ins.snapshot.direct_tools {
                            out.push_str(&format!(
                                "- {} [{} · ~{} toks]\n  {}\n",
                                t.name, t.namespace, t.estimated_tokens, t.description
                            ));
                        }
                        for t in &ins.snapshot.deferred_tools {
                            out.push_str(&format!("- {} [{}]\n", t.name, t.namespace));
                        }
                        out
                    } else {
                        ins.snapshot.system_prompt.clone()
                    };
                    self.copy_agent_text(&text);
                }
            }
            AgentHit::ContextViewMode(_)
            | AgentHit::ContextFilter(_)
            | AgentHit::ContextTile(_)
            | AgentHit::ContextRow(_)
            | AgentHit::ContextDetail(_)
            | AgentHit::ContextExpandAll => {
                let _ = self.handle_agent_context_hit(hit);
            }
            AgentHit::SkillsSearchField
            | AgentHit::SkillsSourceFilter(_)
            | AgentHit::SkillsDefaultExposure(..)
            | AgentHit::SkillsItemExposure(..)
            | AgentHit::SkillsItemReset(_)
            | AgentHit::SkillsResetAll
            | AgentHit::SkillsReload => {
                self.handle_agent_skills_hit(hit, x, y);
            }
            AgentHit::JevField(_)
            | AgentHit::JevToggleRouting
            | AgentHit::JevToggleAudit
            | AgentHit::JevSave
            | AgentHit::JevResetDefaults => {
                self.handle_agent_jev_hit(hit, x, y);
            }
            AgentHit::AcpConfig(action) => self.handle_agent_acp_hit(action, x, y),
            AgentHit::PromptConfig(action) => self.handle_agent_prompt_config_hit(action, x, y),
            AgentHit::Memory(action) => self.handle_agent_memory_hit(action, x, y),
            AgentHit::CodeMode(action) => self.handle_agent_codemode_hit(action, x, y),
            AgentHit::SidebarBot(idx) => self.click_agent_sidebar_bot(idx),
            AgentHit::Personal(action) => self.handle_agent_personal_hit(action, x, y),
            AgentHit::HeaderPersonalHub => {
                let tab = if self.agent.personal_inbox_pending > 0 {
                    super::personal_panel::PersonalHubTab::Inbox
                } else {
                    super::personal_panel::PersonalHubTab::Bots
                };
                self.open_agent_personal_hub(tab);
            }
            AgentHit::ImageViewer(action) => self.handle_agent_image_viewer_hit(action, x, y),
            AgentHit::UserBubble(_)
            | AgentHit::UserEdit(_)
            | AgentHit::HistoryEditInput
            | AgentHit::HistoryEditAttach
            | AgentHit::HistoryEditPreviewImage(_)
            | AgentHit::HistoryEditRemoveImage(_)
            | AgentHit::HistoryEditCancel
            | AgentHit::HistoryEditSubmit => {
                self.handle_agent_history_edit_hit(hit, x, y);
            }
            AgentHit::UserBubbleToggle(entry_id) => {
                self.agent.fold_state.toggle_user_bubble(entry_id);
                self.agent.timeline_scroll_target = None;
                self.request_redraw();
            }
            AgentHit::UserBubbleCopy(entry_id) => {
                if let Some(entry) = self
                    .agent
                    .transcript
                    .entries
                    .iter()
                    .find(|e| e.id == entry_id)
                {
                    let text = entry.text.clone();
                    self.copy_agent_text(&text);
                }
            }
            AgentHit::InlineEditApply => self.submit_agent_inline_edit(),
            AgentHit::InlineEditCancel => self.close_agent_inline_edit(),
            AgentHit::InlineEditInput => {
                self.focus = Focus::Agent(super::AgentFocus::InlineEdit);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::WorkerDetailOpen(_)
            | AgentHit::WorkerPermAllow(_)
            | AgentHit::WorkerPermDeny
            | AgentHit::WorkerMerge(_)
            | AgentHit::WorkerCancel
            | AgentHit::WorkerClose => {
                self.handle_agent_worker_hit(hit);
            }
            AgentHit::Btw(action) => self.handle_agent_btw_hit(action, x, y),
            AgentHit::ChildView(action) => self.handle_agent_child_view_hit(action),
            AgentHit::SettingsSubpageStartSession => self.start_session_for_embedded_inspector(),
        }
    }
}
