//! 【Winc Agent】【右键菜单执行调度】处理顶栏标签、侧栏工作区/线程、全部输入框、
//! 输入台托盘胶囊、待发排队条与悬浮 HUD（Goal / Plan / Worker）的右键指令，并分派时间线与图片指令。

use std::path::PathBuf;

use super::{AgentMenuCommand, AgentMenuTarget};
use crate::app::agent::sessions::ThreadStatusKind;
use crate::app::agent::{AgentFocus, AgentHit};
use crate::app::input::context_menu::MenuCommand;
use crate::app::{App, Focus};
use crate::field::TextField;

impl App {
    /// 统一执行来自 [`MenuTarget::Agent`] 的右键菜单命令。
    ///
    /// 参数:
    /// - `target`: 触发菜单时的 Agent 目标上下文
    /// - `command`: 用户选中的菜单命令（全局通用命令或 Agent 专属命令）
    pub(in crate::app) fn run_agent_context_command(
        &mut self,
        target: AgentMenuTarget,
        command: MenuCommand,
    ) {
        match target {
            AgentMenuTarget::Tab { tab_idx, .. } => self.run_agent_tab_menu(tab_idx, command),
            AgentMenuTarget::Workspace { ws_idx } => {
                self.run_agent_workspace_menu(ws_idx, command);
            }
            AgentMenuTarget::ThreadRow { row_idx } => {
                self.run_agent_thread_row_menu(row_idx, command);
            }
            AgentMenuTarget::InputField(af) => self.run_agent_input_field_menu(af, command),
            AgentMenuTarget::ComposerWorkspace => self.run_composer_workspace_menu(command),
            AgentMenuTarget::ComposerBranch => self.run_composer_branch_menu(command),
            AgentMenuTarget::AttachedContext(idx) => {
                self.run_attached_context_menu(idx, command);
            }
            AgentMenuTarget::PastedBlock(idx) => self.run_pasted_block_menu(idx, command),
            AgentMenuTarget::QueuedPrompt(idx) => self.run_queued_prompt_menu(idx, command),
            AgentMenuTarget::HudGoal => self.run_hud_goal_menu(command),
            AgentMenuTarget::HudPlan => self.run_hud_plan_menu(command),
            AgentMenuTarget::HudWorkers { worker_idx } => {
                self.run_hud_workers_menu(worker_idx, command);
            }
            AgentMenuTarget::InspectorCard => {
                if command == MenuCommand::Agent(AgentMenuCommand::CopyInspector) {
                    self.handle_agent_hit_click(AgentHit::InspectorCopy, 0.0, 0.0);
                }
            }
            AgentMenuTarget::ConnectModel(model_id) => {
                use super::AgentMenuCommand as Cmd;
                match command {
                    MenuCommand::Agent(Cmd::ConnectModelSettings) => {
                        self.connect_open_model_settings(&model_id);
                    }
                    MenuCommand::Agent(Cmd::TestConnectModel) => {
                        self.connect_test_model(&model_id);
                    }
                    MenuCommand::Agent(Cmd::CopyConnectModelId) => {
                        self.copy_agent_text(&model_id);
                    }
                    MenuCommand::Agent(Cmd::CopyFullConnectModelId) => {
                        let (provider_id, base_url) = match self.agent.modal.as_ref() {
                            Some(crate::app::agent::AgentModal::Connect(st)) => st
                                .editor
                                .as_ref()
                                .map(|ed| {
                                    (
                                        ed.provider_id.text().trim().to_owned(),
                                        ed.base_url.text().trim().to_owned(),
                                    )
                                })
                                .unwrap_or_default(),
                            _ => (String::new(), String::new()),
                        };
                        let provider_id = if provider_id.is_empty() {
                            winc_agent::kernel::discovery::match_score::derive_provider_id_from_url(
                                &base_url,
                            )
                        } else {
                            provider_id
                        };
                        let full_id = if provider_id.is_empty() {
                            model_id
                        } else {
                            format!("{provider_id}/{model_id}")
                        };
                        self.copy_agent_text(&full_id);
                    }
                    _ => {}
                }
            }
            // 时间线正文、用户消息、工具卡片、文件引用、思考、通知、图片与空白区委托至独立模块
            other => self.run_agent_timeline_context_command(other, command),
        }
    }

    /// 执行顶栏 Agent 标签页右键命令。
    fn run_agent_tab_menu(&mut self, tab_idx: usize, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        let tabs = self.agent_open_tabs();
        let tab = tabs.get(tab_idx).cloned();

        match command {
            Global::Agent(Cmd::NewThread) => self.new_agent_thread(),
            Global::Agent(Cmd::SwitchMode { to_agent }) => self.set_agent_workspace_mode(to_agent),
            Global::Agent(Cmd::CopyTitle) => {
                if let Some(t) = tab
                    && !t.title.trim().is_empty()
                {
                    self.copy_agent_text(&t.title);
                }
            }
            Global::Agent(Cmd::CopySessionId) => {
                if let Some(t) = tab
                    && !t.session_id.trim().is_empty()
                {
                    self.copy_agent_text(&t.session_id);
                }
            }
            Global::Agent(Cmd::OpenTree) => {
                if tab.as_ref().is_some_and(|t| t.is_active) {
                    self.execute_agent_input_text("/tree".into());
                }
            }
            Global::OpenInTerminal => {
                if let Some(t) = tab
                    && !t.cwd.trim().is_empty()
                {
                    self.open_in_terminal(Some(&PathBuf::from(t.cwd)));
                }
            }
            Global::Reveal => {
                if let Some(t) = tab
                    && !t.cwd.trim().is_empty()
                {
                    self.reveal_in_file_manager(&PathBuf::from(t.cwd));
                }
            }
            Global::CopyPath => {
                if let Some(t) = tab
                    && !t.cwd.trim().is_empty()
                {
                    self.copy_agent_text(&t.cwd);
                }
            }
            Global::Close => self.close_agent_tab_at(tab_idx),
            Global::CloseOthers => {
                if let Some(keep_key) = tab.and_then(|t| t.tab_key) {
                    self.close_other_agent_tabs(&keep_key);
                }
            }
            Global::CloseRight => {
                if let Some(pivot_key) = tab.and_then(|t| t.tab_key) {
                    self.close_agent_tabs_right(&pivot_key);
                }
            }
            Global::CloseAll => self.close_all_agent_tabs(),
            _ => {}
        }
    }

    /// 关闭除 `keep_key` 外的全部 Agent 并行标签页。
    fn close_other_agent_tabs(&mut self, keep_key: &str) {
        let to_close: Vec<String> = self
            .ordered_open_tab_keys()
            .into_iter()
            .filter(|k| k != keep_key)
            .collect();
        for key in to_close {
            self.close_agent_tab_by_key(&key);
        }
    }

    /// 关闭位于 `pivot_key` 右侧的全部 Agent 并行标签页。
    fn close_agent_tabs_right(&mut self, pivot_key: &str) {
        let ordered = self.ordered_open_tab_keys();
        let Some(pos) = ordered.iter().position(|k| k == pivot_key) else {
            return;
        };
        for key in ordered.into_iter().skip(pos + 1) {
            self.close_agent_tab_by_key(&key);
        }
    }

    /// 关闭全部 Agent 标签页并重置为一条空白新对话。
    fn close_all_agent_tabs(&mut self) {
        let ordered = self.ordered_open_tab_keys();
        for key in ordered {
            self.close_agent_tab_by_key(&key);
        }
    }

    /// 执行侧栏工作区目录行右键命令。
    fn run_agent_workspace_menu(&mut self, ws_idx: usize, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        let items = self.agent_workspace_items();
        let Some(ws) = items.get(ws_idx).cloned() else {
            return;
        };

        match command {
            Global::Agent(Cmd::NewThreadInWorkspace) => {
                self.open_agent();
                self.new_agent_thread_in_workspace(ws.path);
            }
            Global::Agent(Cmd::SwitchWorkspace) => {
                self.open_agent();
                self.switch_agent_workspace(ws.path);
            }
            Global::OpenInTerminal => self.open_in_terminal(Some(&ws.path)),
            Global::Reveal => self.reveal_in_file_manager(&ws.path),
            Global::CopyPath => self.copy_agent_text(&ws.path.to_string_lossy()),
            Global::Agent(Cmd::ToggleExpand) => {
                let hit = if ws_idx == 0 {
                    AgentHit::SidebarProjectToggle
                } else {
                    AgentHit::SidebarWorkspaceToggle(ws_idx)
                };
                self.handle_agent_hit_click(hit, 0.0, 0.0);
            }
            Global::Agent(Cmd::RemoveWorkspace) => self.remove_agent_workspace(&ws.path),
            _ => {}
        }
    }

    /// 执行侧栏线程/历史对话行右键命令。
    fn run_agent_thread_row_menu(&mut self, row_idx: usize, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        let rows = self.agent_thread_rows();
        let Some(row) = rows.get(row_idx).cloned() else {
            return;
        };

        match command {
            Global::Agent(Cmd::OpenThread) => {
                self.handle_agent_hit_click(AgentHit::ThreadSelect(row_idx), 0.0, 0.0);
            }
            Global::Agent(Cmd::NewThreadInWorkspace) if !row.cwd.trim().is_empty() => {
                self.open_agent();
                self.new_agent_thread_in_workspace(PathBuf::from(&row.cwd));
            }
            Global::Agent(Cmd::CopyTitle) if !row.title.trim().is_empty() => {
                self.copy_agent_text(&row.title);
            }
            Global::Agent(Cmd::CopySessionId) if !row.session_id.trim().is_empty() => {
                self.copy_agent_text(&row.session_id);
            }
            Global::CopyPath if !row.cwd.trim().is_empty() => {
                self.copy_agent_text(&row.cwd);
            }
            Global::OpenInTerminal if !row.cwd.trim().is_empty() => {
                self.open_in_terminal(Some(&PathBuf::from(&row.cwd)));
            }
            Global::Close => self.close_agent_thread_at_row(row_idx),
            Global::CloseOthers => {
                if let Some(key) = row.tab_key {
                    self.close_other_agent_tabs(&key);
                }
            }
            Global::Agent(Cmd::DeleteSession)
                if row.tab_key.is_none()
                    && !row.is_child()
                    && row.status == ThreadStatusKind::Inactive
                    && !row.session_id.trim().is_empty() =>
            {
                self.confirm_delete_agent_session(&row.backend, &row.session_id, &row.title);
            }
            Global::Agent(Cmd::SelectSession) => {
                self.toggle_sidebar_session_selection_at_row(row_idx);
            }
            _ => {}
        }
    }

    /// 执行 Agent 各类文本输入框的右键编辑与剪贴板命令。
    fn run_agent_input_field_menu(&mut self, af: AgentFocus, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        self.focus = Focus::Agent(af);
        match command {
            Global::Agent(Cmd::Undo) => self.edit_field(TextField::undo),
            Global::Agent(Cmd::Redo) => self.edit_field(TextField::redo),
            Global::Cut => self.copy_field(true),
            Global::Copy => self.copy_field(false),
            Global::Paste => match af {
                AgentFocus::Composer => {
                    if !self.paste_image_into_agent() && !self.paste_text_into_agent_composer(true)
                    {
                        self.paste();
                    }
                }
                AgentFocus::HistoryEdit => {
                    if !self.paste_image_into_history_edit() {
                        self.paste();
                    }
                }
                _ => self.paste(),
            },
            Global::PastePlain if af == AgentFocus::Composer => {
                if !self.paste_text_into_agent_composer(false) {
                    self.paste();
                }
            }
            Global::SelectAll => self.edit_field(|f| {
                f.select_all();
                false
            }),
            Global::Agent(Cmd::ClearInput) => {
                self.edit_field(|f| {
                    if f.text().is_empty() {
                        return false;
                    }
                    f.set_text("");
                    true
                });
                if af == AgentFocus::Composer {
                    self.agent.pasted_blocks.clear();
                }
            }
            Global::Agent(Cmd::AttachFile) if af == AgentFocus::Composer => {
                self.handle_agent_hit_click(AgentHit::ComposerAttachContext, 0.0, 0.0);
            }
            Global::Agent(Cmd::AttachActiveEditor) if af == AgentFocus::Composer => {
                self.attach_active_editor_context();
            }
            Global::Agent(Cmd::ToggleComposerExpand) if af == AgentFocus::Composer => {
                self.handle_agent_hit_click(AgentHit::ComposerExpandToggle, 0.0, 0.0);
            }
            _ => {}
        }
    }

    /// 执行输入台顶部工作区胶囊右键命令。
    fn run_composer_workspace_menu(&mut self, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        let cwd = self.agent_cwd();
        match command {
            Global::Agent(Cmd::ChooseWorkspace) => self.open_agent_workspace_picker(),
            Global::Agent(Cmd::NewThreadInWorkspace) if !cwd.trim().is_empty() => {
                self.new_agent_thread_in_workspace(PathBuf::from(&cwd));
            }
            Global::OpenInTerminal if !cwd.trim().is_empty() => {
                self.open_in_terminal(Some(&PathBuf::from(&cwd)));
            }
            Global::Reveal if !cwd.trim().is_empty() => {
                self.reveal_in_file_manager(&PathBuf::from(&cwd));
            }
            Global::CopyPath if !cwd.trim().is_empty() => self.copy_agent_text(&cwd),
            _ => {}
        }
    }

    /// 执行输入台顶部 Git 分支胶囊右键命令。
    fn run_composer_branch_menu(&mut self, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::CopyBranchName) => {
                if let Some(br) = self.agent_active_git_branch() {
                    self.copy_agent_text(&br.label);
                }
            }
            Global::OpenInTerminal => {
                let cwd = self.agent_cwd();
                if !cwd.trim().is_empty() {
                    self.open_in_terminal(Some(&PathBuf::from(cwd)));
                }
            }
            _ => {}
        }
    }

    /// 执行输入台已附加上下文胶囊右键命令。
    fn run_attached_context_menu(&mut self, idx: usize, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::OpenToolFile) => {
                if let Some(ctx) = self.agent.attached_contexts.get(idx).cloned() {
                    let path = ctx.label.split(':').next().unwrap_or(&ctx.label).trim();
                    let line = ctx.line_range.map(|(a, _)| a);
                    if !path.is_empty() {
                        self.open_agent_location(path, line);
                    }
                }
            }
            Global::CopyPath => {
                if let Some(ctx) = self.agent.attached_contexts.get(idx) {
                    let path = ctx
                        .label
                        .split(':')
                        .next()
                        .unwrap_or(&ctx.label)
                        .trim()
                        .to_owned();
                    self.copy_agent_text(&path);
                }
            }
            Global::Agent(Cmd::RemoveContext) => {
                self.handle_agent_hit_click(AgentHit::ComposerRemoveContext(idx), 0.0, 0.0);
            }
            Global::Agent(Cmd::ClearContexts) => {
                self.agent.attached_contexts.clear();
                self.request_redraw();
            }
            _ => {}
        }
    }

    /// 执行大段粘贴折叠胶囊右键命令。
    fn run_pasted_block_menu(&mut self, idx: usize, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::ExpandPastedBlock) => {
                self.handle_agent_hit_click(AgentHit::ComposerExpandPaste(idx), 0.0, 0.0);
            }
            Global::Agent(Cmd::CopyPastedBlock) => {
                if let Some(block) = self.agent.pasted_blocks.get(idx) {
                    let text = block.content.clone();
                    self.copy_agent_text(&text);
                }
            }
            Global::Agent(Cmd::RemovePastedBlock) => {
                self.handle_agent_hit_click(AgentHit::ComposerRemovePaste(idx), 0.0, 0.0);
            }
            _ => {}
        }
    }

    /// 执行输入台上方排队待发消息行右键命令。
    fn run_queued_prompt_menu(&mut self, idx: usize, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::SteerQueued) => {
                self.handle_agent_hit_click(AgentHit::QueuedSteer(idx), 0.0, 0.0);
            }
            Global::Agent(Cmd::PopQueuedToComposer) => {
                if idx < self.agent.prompt_queue.len()
                    && let Some(item) = self.agent.prompt_queue.remove(idx)
                {
                    let prev = self.agent.composer.text().trim_end().to_owned();
                    let next = if prev.is_empty() {
                        item.display_text
                    } else {
                        format!("{prev}\n{}", item.display_text)
                    };
                    self.agent.composer.set_text(&next);
                    self.agent.composer.set_caret(next.len(), false);
                    self.on_agent_composer_changed();
                    self.focus = Focus::Agent(AgentFocus::Composer);
                    self.request_redraw();
                }
            }
            Global::Agent(Cmd::CopyQueued) => {
                if let Some(item) = self.agent.prompt_queue.get(idx) {
                    let text = item.display_text.clone();
                    self.copy_agent_text(&text);
                }
            }
            Global::Agent(Cmd::RemoveQueued) => {
                self.handle_agent_hit_click(AgentHit::QueuedRemove(idx), 0.0, 0.0);
            }
            Global::Agent(Cmd::ClearQueue) => {
                self.agent.prompt_queue.clear();
                self.request_redraw();
            }
            _ => {}
        }
    }

    /// 执行悬浮 HUD 长程目标胶囊右键命令。
    fn run_hud_goal_menu(&mut self, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::ToggleHudDetail) => {
                self.handle_agent_hit_click(AgentHit::PinnedHudTab(3), 0.0, 0.0);
            }
            Global::Agent(Cmd::GoalConfig) => self.open_agent_goal_modal(),
            Global::Agent(Cmd::GoalPause) => {
                self.handle_agent_hit_click(AgentHit::GoalPause, 0.0, 0.0);
            }
            Global::Agent(Cmd::GoalResume) => {
                self.handle_agent_hit_click(AgentHit::GoalResume, 0.0, 0.0);
            }
            Global::Agent(Cmd::GoalStop) => {
                self.handle_agent_hit_click(AgentHit::GoalStop, 0.0, 0.0);
            }
            Global::Agent(Cmd::CopyGoal) => {
                if let Some(goal) = &self.agent.current_goal {
                    let text = goal.objective.clone();
                    self.copy_agent_text(&text);
                }
            }
            _ => {}
        }
    }

    /// 执行悬浮 HUD 执行计划胶囊右键命令。
    fn run_hud_plan_menu(&mut self, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::ToggleHudDetail) => {
                self.handle_agent_hit_click(AgentHit::TogglePlan, 0.0, 0.0);
            }
            Global::Agent(Cmd::CopyPlan) => {
                let md = self
                    .agent
                    .transcript
                    .latest_plan
                    .iter()
                    .map(|it| {
                        let mark = match it.status.as_str() {
                            "completed" => "x",
                            "in_progress" => "-",
                            _ => " ",
                        };
                        format!("- [{mark}] {}", it.content)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                if !md.is_empty() {
                    self.copy_agent_text(&md);
                }
            }
            _ => {}
        }
    }

    /// 执行悬浮 HUD Worker 胶囊与条目右键命令。
    fn run_hud_workers_menu(&mut self, worker_idx: Option<usize>, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::ToggleHudDetail) => {
                self.handle_agent_hit_click(AgentHit::PinnedHudTab(2), 0.0, 0.0);
            }
            Global::Agent(Cmd::WorkerDetail) => {
                if let Some(idx) = worker_idx {
                    self.open_agent_worker_detail(idx);
                }
            }
            Global::Agent(Cmd::WorkerCancel) => {
                if let Some(idx) = worker_idx
                    && let Some(wid) = self
                        .agent
                        .managed_workers
                        .get(idx)
                        .map(|w| w.summary.worker_id.clone())
                    && let Some(parent) = self.active_worker_parent_session_id()
                    && let Some(host) = &self.agent.host
                {
                    host.cancel_worker(&parent, wid);
                    self.request_redraw();
                }
            }
            Global::Agent(Cmd::WorkerClose) => {
                if let Some(idx) = worker_idx
                    && let Some(wid) = self
                        .agent
                        .managed_workers
                        .get(idx)
                        .map(|w| w.summary.worker_id.clone())
                    && let Some(parent) = self.active_worker_parent_session_id()
                    && let Some(host) = &self.agent.host
                {
                    host.close_worker(&parent, wid);
                    self.request_redraw();
                }
            }
            _ => {}
        }
    }
}
