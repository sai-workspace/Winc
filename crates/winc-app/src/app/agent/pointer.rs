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
    /// 命中 Agent 面板其余内容空白区域（聚集 `Focus::Agent` 或阻止下层编辑器响应）。
    PanelBody,
}

impl App {
    /// 判断窗口坐标 `(x, y)` 是否命中 Agent 浮层、内联编辑条或右侧停靠面板内的交互元素。
    pub(in crate::app) fn agent_pointer_target_at(&self, x: f32, y: f32) -> Option<AgentPointerTarget> {
        // 1. 浮层（Connect / Picker / Tree / Goal / Inspector）置顶阻断全部底层区域
        if self.agent.modal.is_some() {
            if let Some(hit) = self.hits.agent.hit_at(x, y)
                && is_modal_hit(hit)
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

    /// 响应一次来自 [`AgentPointerTarget`] 的鼠标左键按下事件。
    pub(in crate::app) fn press_agent_target(
        &mut self,
        target: AgentPointerTarget,
        x: f32,
        y: f32,
    ) {
        match target {
            AgentPointerTarget::Hit(hit) => self.handle_agent_hit_click(hit, x, y),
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
                self.focus = Focus::AgentModal;
                if self.field_at(x, y) == Some(Focus::AgentModal) {
                    self.click_field(x, y);
                }
                self.request_redraw();
            }
            AgentPointerTarget::CompletionBody => {
                self.focus = Focus::AgentComposer;
                self.request_redraw();
            }
            AgentPointerTarget::InlineEditBody => {
                self.focus = Focus::AgentInlineEdit;
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentPointerTarget::PanelBody => {
                self.focus = Focus::Agent;
                self.request_redraw();
            }
        }
    }

    /// 派发并执行具体 [`AgentHit`] 控件点击。
    pub(in crate::app) fn handle_agent_hit_click(&mut self, hit: AgentHit, x: f32, y: f32) {
        match hit {
            AgentHit::HeaderThreadSwitcher => {
                self.open_agent_picker(super::AgentPickerKind::Session);
            }
            AgentHit::HeaderNewThread => self.new_agent_thread(),
            AgentHit::HeaderTree => self.execute_agent_input_text("/tree".into()),
            AgentHit::HeaderConnect => self.open_agent_connect_wizard(),
            AgentHit::HeaderGoal => self.open_agent_goal_modal(),
            AgentHit::HeaderInspector => self.execute_agent_input_text("/system-prompt".into()),
            AgentHit::HeaderMaximize => self.toggle_agent_maximize(),
            AgentHit::HeaderClose => self.close_agent(),
            AgentHit::HeaderAutoFollow => {
                self.agent.auto_follow = !self.agent.auto_follow;
                if self.agent.auto_follow {
                    self.agent.timeline_scroll = self.agent.timeline_max_scroll;
                }
                self.request_redraw();
            }
            AgentHit::ThreadSelect(idx) | AgentHit::RecentResume(idx) => {
                let rows = self.agent_thread_rows();
                if let Some(row) = rows.get(idx) {
                    let sid = row.session_id.clone();
                    self.open_agent();
                    self.switch_or_resume_agent_thread(&sid);
                }
            }
            AgentHit::ThreadClose(idx) => {
                self.close_agent_thread_at_row(idx);
            }
            AgentHit::SidebarFilterInput => {
                self.focus = Focus::AgentSidebarFilter;
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::SidebarFilterClear => {
                self.agent.sidebar_filter.set_text("");
                self.agent.thread_list_scroll = 0.0;
                self.request_redraw();
            }
            AgentHit::TogglePlan => {
                self.agent.plan_expanded = !self.agent.plan_expanded;
                self.request_redraw();
            }
            AgentHit::ToggleFilesStrip => {
                self.agent.files_strip_expanded = !self.agent.files_strip_expanded;
                self.request_redraw();
            }
            AgentHit::OpenChangedDiff(idx) => {
                if let Some(diff) = self.agent.changed_files.get(idx).cloned() {
                    self.open_agent_diff(&diff);
                }
            }
            AgentHit::ThoughtToggle(entry_id) => {
                if !self.agent.expanded_thoughts.remove(&entry_id) {
                    self.agent.expanded_thoughts.insert(entry_id);
                }
                self.request_redraw();
            }
            AgentHit::ToolToggle(entry_id) => {
                if !self.agent.expanded_tools.remove(&entry_id) {
                    self.agent.expanded_tools.insert(entry_id);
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
            AgentHit::AssistantCopy(eid) | AgentHit::NoticeCopy(eid) => {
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
                    self.agent
                        .transcript
                        .push_user(next.display_text.clone(), Vec::new());
                    self.dispatch_agent_prompt(next.text, next.display_text, next.images);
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
                self.focus = Focus::AgentComposer;
                self.on_agent_composer_changed();
            }
            AgentHit::PermissionOption(idx) => self.answer_agent_permission(Some(idx)),
            AgentHit::ElicitationOption(idx) => self.elicitation_toggle_option(idx),
            AgentHit::ElicitationCustomInput => {
                if let Some(el) = &mut self.agent.elicitation {
                    el.editing_custom = true;
                }
                self.focus = Focus::AgentModal;
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::ElicitationPrev => self.step_agent_elicitation(-1),
            AgentHit::ElicitationNext => self.step_agent_elicitation(1),
            AgentHit::ElicitationSubmit => self.submit_agent_elicitation(true),
            AgentHit::ElicitationCancel => self.submit_agent_elicitation(false),
            AgentHit::ComposerInput => {
                self.focus = Focus::AgentComposer;
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::ComposerAttachContext => self.attach_active_editor_context(),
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
            AgentHit::ComposerRemoveImage(idx) => {
                if idx < self.agent.attached_images.len() {
                    self.agent.attached_images.remove(idx);
                    self.request_redraw();
                }
            }
            AgentHit::ComposerPickMode => self.open_agent_picker(super::AgentPickerKind::Mode),
            AgentHit::ComposerPickModel => self.open_agent_picker(super::AgentPickerKind::Model),
            AgentHit::ComposerPickEffort => self.open_agent_picker(super::AgentPickerKind::Effort),
            AgentHit::ComposerContextMeter => {
                let used = self.agent.transcript.context_used;
                let win = self.agent.transcript.context_window;
                if win > 0 {
                    let pct = ((used as f64 / win as f64) * 100.0).clamp(0.0, 100.0).round() as u32;
                    self.agent.push_toast(
                        format!(
                            "上下文占用：{} / {} tokens（{pct}%）",
                            format_compact_tokens(used),
                            format_compact_tokens(win)
                        ),
                        false,
                    );
                    self.request_redraw();
                }
            }
            AgentHit::ComposerSubmit => {
                if self.agent.busy {
                    self.agent_steer_now();
                } else {
                    self.submit_agent_composer();
                }
            }
            AgentHit::ComposerStop => self.cancel_agent_turn(),
            AgentHit::CompletionItem(idx) => {
                self.agent.completion_selected = idx;
                self.agent_composer_enter(false);
            }
            AgentHit::ModalBackdrop | AgentHit::ModalClose => {
                let _ = self.close_agent_modal();
            }
            AgentHit::ConnectPreset(idx) => self.connect_pick_preset(idx),
            AgentHit::ConnectField(field) => {
                if let Some(AgentModal::Connect(wiz)) = &mut self.agent.modal
                    && let super::ConnectStep::EditForm { focused, .. } = &mut wiz.step
                {
                    *focused = field;
                }
                self.focus = Focus::AgentModal;
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::ConnectProtocolToggle => self.connect_cycle_protocol(),
            AgentHit::ConnectBack => self.connect_go_back(),
            AgentHit::ConnectNext => {
                if let Some(AgentModal::Connect(wiz)) = &self.agent.modal {
                    match &wiz.step {
                        super::ConnectStep::ChoosePreset { selected, .. } => {
                            let i = *selected;
                            self.connect_pick_preset(i);
                        }
                        super::ConnectStep::EditForm { .. } => self.submit_connect_form(),
                        super::ConnectStep::SelectModels { .. } => self.commit_connect_selection(),
                        super::ConnectStep::Fetching { .. } => {}
                    }
                }
            }
            AgentHit::ConnectSave => self.commit_connect_selection(),
            AgentHit::ConnectModel(idx) => self.connect_toggle_model(idx),
            AgentHit::PickerItem(idx) => self.commit_agent_picker_selection(Some(idx)),
            AgentHit::TreeItem(idx) => {
                let double = self.click_count(x, y) >= 2;
                if let Some(AgentModal::Tree(tree)) = &mut self.agent.modal
                    && idx < tree.snapshot.nodes.len()
                {
                    let same = tree.selected == idx;
                    tree.selected = idx;
                    if same && double {
                        let id = tree.snapshot.nodes[idx].id.clone();
                        let fork = tree.fork_mode;
                        self.act_agent_tree_node(&id, fork);
                        return;
                    }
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
                    && let Some(node) = tree.snapshot.nodes.get(tree.selected)
                {
                    let id = node.id.clone();
                    let fork = tree.fork_mode;
                    self.act_agent_tree_node(&id, fork);
                }
            }
            AgentHit::GoalField(idx) => {
                if let Some(AgentModal::Goal(g)) = &mut self.agent.modal {
                    g.focused_field = idx as usize;
                }
                self.focus = Focus::AgentModal;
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
            AgentHit::InspectorToggleTools => {
                if let Some(AgentModal::Inspector(ins)) = &mut self.agent.modal {
                    ins.show_tools = !ins.show_tools;
                    ins.scroll = 0.0;
                    self.request_redraw();
                }
            }
            AgentHit::InlineEditApply => self.submit_agent_inline_edit(),
            AgentHit::InlineEditCancel => self.close_agent_inline_edit(),
            AgentHit::InlineEditInput => {
                self.focus = Focus::AgentInlineEdit;
                self.click_field(x, y);
                self.request_redraw();
            }
        }
    }

    /// 处理鼠标滚轮在 Agent 时间线、侧栏线程列表或模态窗内的滚动，返回是否已消费。
    pub(in crate::app) fn agent_wheel(&mut self, origin: (f32, f32), _dx: f32, dy: f32) -> bool {
        let (x, y) = origin;
        // 1. 模态浮层内滚轮滚动（Inspector / Tree / Picker / Connect 模型列表）
        if let Some(modal) = &mut self.agent.modal
            && self.hits.agent.modal_card.is_some_and(|r| r.contains(x, y))
        {
            match modal {
                AgentModal::Inspector(ins) => {
                    ins.scroll = (ins.scroll - dy * 28.0).max(0.0);
                    self.request_redraw();
                }
                AgentModal::Tree(tree) => {
                    let total = tree.snapshot.nodes.len();
                    if total > 1 {
                        let step = if dy < 0.0 { 2isize } else { -2isize };
                        let next = (tree.scroll as isize + step).clamp(0, (total - 1) as isize) as usize;
                        tree.scroll = next;
                        self.request_redraw();
                    }
                }
                AgentModal::Picker(picker) => {
                    let count = picker.filtered_indices().len();
                    if count > 0 {
                        let step = if dy < 0.0 { 1isize } else { -1isize };
                        let max_idx = count.saturating_sub(1) as isize;
                        picker.selected = (picker.selected as isize + step).clamp(0, max_idx) as usize;
                        self.request_redraw();
                    }
                }
                AgentModal::Connect(wiz) => {
                    if let super::ConnectStep::SelectModels {
                        models,
                        selected_idx,
                        ..
                    } = &mut wiz.step
                        && !models.is_empty()
                    {
                        let step = if dy < 0.0 { 1isize } else { -1isize };
                        let max_idx = models.len().saturating_sub(1) as isize;
                        *selected_idx = (*selected_idx as isize + step).clamp(0, max_idx) as usize;
                        self.request_redraw();
                    }
                }
                _ => {}
            }
            return true;
        }
        // 2. 左侧并行线程栏与主侧栏 Agent 视图滚轮滚动
        if self.hits.agent.thread_list_rect.w > 0.0
            && self.hits.agent.thread_list_rect.contains(x, y)
        {
            let max = self.agent.thread_list_max_scroll;
            if max > 0.0 {
                let next = (self.agent.thread_list_scroll - dy * 32.0).clamp(0.0, max);
                self.agent.thread_list_scroll = next;
                self.request_redraw();
            }
            return true;
        }
        // 3. 主对话时间线滚轮滚动
        if self.agent.open
            && self.layout.agent.w > 0.0
            && self.layout.agent.contains(x, y)
            && self.hits.agent.timeline_rect.contains(x, y)
        {
            let max = self.agent.timeline_max_scroll;
            if max > 0.0 {
                let next = (self.agent.timeline_scroll - dy * 32.0).clamp(0.0, max);
                self.agent.timeline_scroll = next;
                self.agent.auto_follow = next >= max - 2.0;
                self.request_redraw();
            }
            return true;
        }
        false
    }

    /// 检测坐标 `(x, y)` 是否命中 Agent 时间线右侧滚动条轨道，命中时返回 `(Scrollbar, grab)`。
    pub(in crate::app) fn agent_scrollbar_at(
        &self,
        x: f32,
        y: f32,
        hit_margin: f32,
    ) -> Option<(crate::layout::Scrollbar, f32)> {
        if !self.agent.open {
            return None;
        }
        let track = self.hits.agent.scrollbar_track;
        if track.w <= 0.0
            || track.h <= 0.0
            || !track.contains(x, y)
            || x < track.right() - hit_margin
            || self.agent.timeline_max_scroll <= 0.0
        {
            return None;
        }
        let content = self.agent.timeline_max_scroll + track.h;
        let thumb = crate::layout::scrollbar_thumb(track, self.agent.timeline_scroll, content)?;
        let grab = if (thumb.y..=thumb.bottom()).contains(&y) {
            y - thumb.y
        } else {
            thumb.h / 2.0
        };
        Some((crate::layout::Scrollbar::AgentTimeline, grab))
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
                    super::ConnectStep::SelectModels { filter, .. } => filter.view.area.contains(x, y),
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

    /// 判断悬停的 Agent 控件是否应切换为手形可点击指针样式。
    pub(in crate::app) fn agent_hit_is_pointer(hit: AgentHit) -> bool {
        !matches!(
            hit,
            AgentHit::ComposerInput
                | AgentHit::SidebarFilterInput
                | AgentHit::InlineEditInput
                | AgentHit::ElicitationCustomInput
                | AgentHit::ConnectField(_)
                | AgentHit::GoalField(_)
                | AgentHit::ModalBackdrop
        )
    }
}

/// 将 Token 数格式化为紧凑人类可读字符串（如 `42.0k`、`1.0M`）。
fn format_compact_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}k", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

/// 判断命中的控件是否归属浮层本身（模态框打开期间只有此类控件响应）。
fn is_modal_hit(hit: AgentHit) -> bool {
    matches!(
        hit,
        AgentHit::ModalBackdrop
            | AgentHit::ModalClose
            | AgentHit::ConnectPreset(_)
            | AgentHit::ConnectField(_)
            | AgentHit::ConnectProtocolToggle
            | AgentHit::ConnectBack
            | AgentHit::ConnectNext
            | AgentHit::ConnectSave
            | AgentHit::ConnectModel(_)
            | AgentHit::PickerItem(_)
            | AgentHit::TreeItem(_)
            | AgentHit::TreeSummarizeToggle
            | AgentHit::TreeConfirm
            | AgentHit::GoalField(_)
            | AgentHit::GoalAutoToggle
            | AgentHit::GoalStart
            | AgentHit::GoalPause
            | AgentHit::GoalResume
            | AgentHit::GoalStop
            | AgentHit::InspectorToggleTools
    )
}
