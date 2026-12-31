//! 【Winc Agent】【右键菜单条目构建】按 [`AgentMenuTarget`] 生成贴合上下文的原生菜单项与启用态，
//! 复用 Winc 通用命令（剪贴板/路径/终端/关闭）并补充 Agent 全场景高频能力。

use winc_agent::kernel::goal::display;
use winc_agent::transcript::EntryKind;

use super::timeline_ops::{
    extract_tool_input_text, extract_tool_primary_path, image_has_local_path,
};
use super::{AgentImageMenuSource, AgentMenuCommand, AgentMenuTarget};
use crate::app::App;
use crate::app::agent::AgentFocus;
use crate::app::agent::ide_bridge::AttachedContextKind;
use crate::app::agent::sessions::ThreadStatusKind;
use crate::app::input::context_menu::{MenuCommand, MenuEntry};

/// 构造单条 Agent 专属菜单项。
fn item(cmd: AgentMenuCommand, enabled: bool) -> MenuEntry {
    MenuEntry::Item(MenuCommand::Agent(cmd), enabled)
}

impl App {
    /// 根据命中的 [`AgentMenuTarget`] 构建完整的右键菜单项列表。
    ///
    /// 参数:
    /// - `target`: 命中的 Agent 界面目标
    ///
    /// 返回:
    /// - 供原生弹出菜单渲染的 [`MenuEntry`] 列表
    pub(in crate::app) fn build_agent_context_menu(
        &mut self,
        target: &AgentMenuTarget,
    ) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        match target {
            AgentMenuTarget::Tab { tab_idx, .. } => self.build_tab_menu(*tab_idx),
            AgentMenuTarget::Workspace { ws_idx } => self.build_workspace_menu(*ws_idx),
            AgentMenuTarget::ThreadRow { row_idx } => self.build_thread_row_menu(*row_idx),
            AgentMenuTarget::AssistantText { entry_id, code_id } => {
                self.build_assistant_text_menu(*entry_id, *code_id)
            }
            AgentMenuTarget::UserMessage {
                entry_id,
                from_sticky,
            } => self.build_user_message_menu(*entry_id, *from_sticky),
            AgentMenuTarget::ToolCard { entry_id } => self.build_tool_card_menu(*entry_id),
            AgentMenuTarget::FileRef { path, diff_idx, .. } => {
                let resolved = self.resolve_agent_path(path);
                #[allow(
                    clippy::disallowed_methods,
                    reason = "Agent 文件引用右键菜单仅对本机存在的文件启用附加到对话上下文"
                )]
                let is_file = resolved.is_file();
                let in_ws = self.relative_path(&resolved).is_some();
                let in_agent_cwd = {
                    let cwd = self.agent_cwd();
                    !cwd.trim().is_empty() && resolved.starts_with(cwd)
                };
                let mut menu = Vec::new();
                if diff_idx.is_some() {
                    menu.push(item(Cmd::OpenToolDiff, true));
                }
                menu.extend([
                    item(Cmd::OpenToolFile, true),
                    Item(Global::OpenWithDefaultApp, true),
                    item(Cmd::AttachFileToComposer, is_file),
                    Separator,
                    Item(Global::CopyPath, true),
                    Item(Global::CopyRelativePath, in_ws || in_agent_cwd),
                    Separator,
                    Item(Global::RevealInTree, in_ws),
                    Item(Global::Reveal, true),
                ]);
                menu
            }
            AgentMenuTarget::Thought { entry_id } => {
                let has_text = self
                    .agent
                    .transcript
                    .entries
                    .iter()
                    .find(|e| e.id == *entry_id)
                    .is_some_and(|e| !e.text.trim().is_empty());
                vec![
                    item(Cmd::ToggleExpand, true),
                    item(Cmd::CopyThought, has_text),
                ]
            }
            AgentMenuTarget::Notice { entry_id, is_error } => {
                let has_text = self
                    .agent
                    .transcript
                    .entries
                    .iter()
                    .find(|e| e.id == *entry_id)
                    .is_some_and(|e| !e.text.trim().is_empty());
                let mut menu = vec![item(Cmd::CopyNotice, has_text)];
                if *is_error {
                    menu.push(item(Cmd::AskAgentFixError, has_text));
                }
                menu
            }
            AgentMenuTarget::Image(src) => self.build_image_menu(*src),
            AgentMenuTarget::ConnectModel(_) => vec![
                item(Cmd::ConnectModelSettings, true),
                item(Cmd::TestConnectModel, true),
                item(Cmd::CopyConnectModelId, true),
                item(Cmd::CopyFullConnectModelId, true),
            ],
            AgentMenuTarget::TimelineBlank => self.build_timeline_blank_menu(),
            AgentMenuTarget::InputField(af) => self.build_input_field_menu(*af),
            AgentMenuTarget::ComposerWorkspace => {
                let has_cwd = !self.agent_cwd().trim().is_empty();
                vec![
                    item(Cmd::ChooseWorkspace, true),
                    item(Cmd::NewThreadInWorkspace, has_cwd),
                    Separator,
                    Item(Global::OpenInTerminal, has_cwd),
                    Item(Global::Reveal, has_cwd),
                    Item(Global::CopyPath, has_cwd),
                ]
            }
            AgentMenuTarget::ComposerBranch => {
                let has_br = self.agent_active_git_branch().is_some();
                let has_cwd = !self.agent_cwd().trim().is_empty();
                vec![
                    item(Cmd::CopyBranchName, has_br),
                    Item(Global::OpenInTerminal, has_cwd),
                ]
            }
            AgentMenuTarget::AttachedContext(idx) => {
                let ctx = self.agent.attached_contexts.get(*idx);
                let is_file = ctx.is_some_and(|c| c.kind != AttachedContextKind::Diagnostics);
                let has_many = self.agent.attached_contexts.len() > 1;
                let mut menu = Vec::new();
                if is_file {
                    menu.push(item(Cmd::OpenToolFile, true));
                    menu.push(Item(Global::CopyPath, true));
                    menu.push(Separator);
                }
                menu.push(item(Cmd::RemoveContext, ctx.is_some()));
                if has_many {
                    menu.push(item(Cmd::ClearContexts, true));
                }
                menu
            }
            AgentMenuTarget::PastedBlock(idx) => {
                let exists = self.agent.pasted_blocks.get(*idx).is_some();
                vec![
                    item(Cmd::ExpandPastedBlock, exists),
                    item(Cmd::CopyPastedBlock, exists),
                    Separator,
                    item(Cmd::RemovePastedBlock, exists),
                ]
            }
            AgentMenuTarget::QueuedPrompt(idx) => {
                let exists = self.agent.prompt_queue.get(*idx).is_some();
                let has_many = self.agent.prompt_queue.len() > 1;
                let mut menu = vec![
                    item(Cmd::SteerQueued, exists),
                    item(Cmd::PopQueuedToComposer, exists),
                    item(Cmd::CopyQueued, exists),
                    Separator,
                    item(Cmd::RemoveQueued, exists),
                ];
                if has_many {
                    menu.push(item(Cmd::ClearQueue, true));
                }
                menu
            }
            AgentMenuTarget::HudGoal => self.build_hud_goal_menu(),
            AgentMenuTarget::HudPlan => {
                let has_plan = !self.agent.transcript.latest_plan.is_empty();
                vec![
                    item(Cmd::ToggleHudDetail, has_plan),
                    item(Cmd::CopyPlan, has_plan),
                ]
            }
            AgentMenuTarget::HudWorkers { worker_idx } => {
                if let Some(idx) = *worker_idx {
                    let worker = self.agent.managed_workers.get(idx);
                    let busy = worker.is_some_and(|w| w.busy);
                    vec![
                        item(Cmd::WorkerDetail, worker.is_some()),
                        Separator,
                        item(Cmd::WorkerCancel, busy),
                        item(Cmd::WorkerClose, worker.is_some()),
                    ]
                } else {
                    vec![item(Cmd::ToggleHudDetail, true)]
                }
            }
            AgentMenuTarget::InspectorCard => vec![item(Cmd::CopyInspector, true)],
            AgentMenuTarget::WebLink { url, entry_id } => {
                let can_open = crate::system::openable_url(url);
                let mut menu = vec![
                    Item(Global::OpenWithDefaultApp, can_open),
                    Item(Global::CopyLinkUrl, !url.trim().is_empty()),
                ];
                if entry_id.is_some() {
                    menu.push(Separator);
                    menu.push(item(Cmd::CopyToolOutput, true));
                }
                menu
            }
        }
    }

    /// 构建顶栏 Agent 标签页右键菜单。
    fn build_tab_menu(&self, tab_idx: usize) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        let tabs = self.agent_open_tabs();
        let tab = tabs.get(tab_idx);
        let has_title = tab.is_some_and(|t| !t.title.trim().is_empty());
        let has_sid = tab.is_some_and(|t| !t.session_id.trim().is_empty());
        let has_cwd = tab.is_some_and(|t| !t.cwd.trim().is_empty());
        let can_tree = tab.is_some_and(|t| t.is_active && t.backend == "builtin");
        let switch_mode = item(
            Cmd::SwitchMode {
                to_agent: !self.agent_workspace_mode(),
            },
            true,
        );
        if tab.is_some_and(|t| t.is_child()) {
            return vec![
                switch_mode,
                Separator,
                item(Cmd::CopyTitle, has_title),
                item(Cmd::CopySessionId, has_sid),
                Separator,
                Item(Global::Close, true),
            ];
        }
        let count = self.ordered_open_tab_keys().len();

        vec![
            item(Cmd::NewThread, true),
            switch_mode,
            Separator,
            item(Cmd::CopyTitle, has_title),
            item(Cmd::CopySessionId, has_sid),
            item(Cmd::OpenTree, can_tree),
            Separator,
            Item(Global::OpenInTerminal, has_cwd),
            Item(Global::Reveal, has_cwd),
            Item(Global::CopyPath, has_cwd),
            Separator,
            Item(Global::Close, tab.is_some()),
            Item(Global::CloseOthers, count > 1),
            Item(Global::CloseRight, tab_idx + 1 < count),
            Item(Global::CloseAll, count > 1),
        ]
    }

    /// 构建侧栏工作区目录行右键菜单。
    fn build_workspace_menu(&self, ws_idx: usize) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        let items = self.agent_workspace_items();
        let Some(ws) = items.get(ws_idx) else {
            return Vec::new();
        };
        let can_remove = self.can_remove_agent_workspace(&ws.path);
        vec![
            item(Cmd::NewThreadInWorkspace, true),
            item(Cmd::SwitchWorkspace, !ws.active),
            Separator,
            Item(Global::OpenInTerminal, true),
            Item(Global::Reveal, true),
            Item(Global::CopyPath, true),
            Separator,
            item(Cmd::ToggleExpand, true),
            item(Cmd::RemoveWorkspace, can_remove),
        ]
    }

    /// 构建侧栏打开中线程或历史对话行右键菜单。
    fn build_thread_row_menu(&self, row_idx: usize) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        let rows = self.agent_thread_rows();
        let Some(row) = rows.get(row_idx) else {
            return Vec::new();
        };
        let has_title = !row.title.trim().is_empty();
        let has_sid = !row.session_id.trim().is_empty();
        let has_cwd = !row.cwd.trim().is_empty();
        if row.is_child() {
            return vec![
                item(Cmd::OpenThread, true),
                item(Cmd::CopyTitle, has_title),
                item(Cmd::CopySessionId, has_sid),
                Separator,
                Item(Global::Close, self.child_tab_is_open(row)),
            ];
        }
        let is_open = row.tab_key.is_some();
        let open_count = self.ordered_open_tab_keys().len();

        let mut menu = vec![
            item(Cmd::OpenThread, true),
            item(Cmd::NewThreadInWorkspace, has_cwd),
            Separator,
            item(Cmd::CopyTitle, has_title),
            item(Cmd::CopySessionId, has_sid),
            Item(Global::CopyPath, has_cwd),
            Item(Global::OpenInTerminal, has_cwd),
        ];
        if is_open {
            menu.extend([
                Separator,
                Item(Global::Close, true),
                Item(Global::CloseOthers, open_count > 1),
            ]);
        } else if row.status == ThreadStatusKind::Inactive && !row.session_id.trim().is_empty() {
            // 仅未激活的历史冷会话允许多选与删除，已打开标签先走关闭流程
            menu.extend([
                Separator,
                item(Cmd::SelectSession, true),
                item(Cmd::DeleteSession, true),
            ]);
        }
        menu
    }

    /// 构建助手回复正文（及可选代码块卡片）右键菜单。
    fn build_assistant_text_menu(
        &self,
        entry_id: Option<u64>,
        code_id: Option<u64>,
    ) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        let has_sel = self.has_agent_text_selection();
        let has_reply = entry_id.is_some_and(|id| self.hits.agent.assistant_text(id).is_some())
            || entry_id.is_some_and(|id| {
                self.agent
                    .transcript
                    .entries
                    .iter()
                    .any(|e| e.id == id && !e.text.trim().is_empty())
            });
        let can_select = entry_id.is_some() || !self.hits.agent.assistant_boxes.is_empty();
        let mut menu = vec![
            Item(Global::Copy, has_sel),
            Item(Global::SelectAll, can_select),
            item(Cmd::CopyFullReply, has_reply),
            item(Cmd::QuoteToComposer, has_sel || has_reply),
        ];
        if let Some(cid) = code_id
            && self.hits.agent.code_text(cid).is_some()
        {
            menu.extend([
                Separator,
                item(Cmd::CopyCodeBlock, true),
                item(Cmd::InsertCodeBlock, self.editor.active().is_some()),
            ]);
        }
        menu.extend([
            Separator,
            item(
                Cmd::CopyTranscript,
                !self.agent.transcript.entries.is_empty(),
            ),
            item(
                Cmd::ScrollToBottom,
                self.agent.timeline_max_scroll > 1.0
                    && self.agent.timeline_scroll < self.agent.timeline_max_scroll - 1.0,
            ),
        ]);
        menu
    }

    /// 构建用户消息气泡与顶部吸顶提问栏右键菜单。
    fn build_user_message_menu(&self, entry_id: u64, from_sticky: bool) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuEntry::Separator;

        let entry = self
            .agent
            .transcript
            .entries
            .iter()
            .find(|e| e.id == entry_id);
        let has_text = entry.is_some_and(|e| !e.text.trim().is_empty())
            || (from_sticky && self.hits.agent.sticky_prompt_text.is_some());
        let can_edit = self.can_edit_agent_history() && entry.is_some();
        let is_long = entry.is_some_and(|e| e.text.lines().count() > 8 || e.text.len() > 360);

        let mut menu = Vec::new();
        if from_sticky {
            menu.push(item(Cmd::JumpToPrompt, true));
            menu.push(Separator);
        }
        menu.extend([
            item(Cmd::CopyUserMessage, has_text),
            item(Cmd::EditUserMessage, can_edit),
            item(Cmd::ReuseToComposer, has_text),
        ]);
        if is_long || self.agent.fold_state.is_user_bubble_expanded(entry_id) {
            menu.push(Separator);
            menu.push(item(Cmd::ToggleExpand, entry.is_some()));
        }
        menu
    }

    /// 构建工具调用卡片右键菜单。
    fn build_tool_card_menu(&self, entry_id: u64) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        let entry = self
            .agent
            .transcript
            .entries
            .iter()
            .find(|e| e.id == entry_id);
        let Some(entry) = entry else {
            return Vec::new();
        };
        let EntryKind::Tool { output, diffs, .. } = &entry.kind else {
            return Vec::new();
        };
        let has_input = extract_tool_input_text(entry).is_some();
        let has_output = !output.trim().is_empty();
        let primary_path = extract_tool_primary_path(entry);
        let has_diff = !diffs.is_empty();

        let mut menu = vec![
            item(Cmd::ToggleExpand, true),
            Separator,
            item(Cmd::CopyToolInput, has_input),
            item(Cmd::CopyToolOutput, has_output),
        ];
        if has_diff || primary_path.is_some() {
            menu.push(Separator);
            if has_diff {
                menu.push(item(Cmd::OpenToolDiff, true));
            }
            if primary_path.is_some() {
                menu.push(item(Cmd::OpenToolFile, true));
                menu.push(item(Cmd::AttachFileToComposer, true));
                menu.push(Item(Global::CopyPath, true));
                menu.push(Item(Global::Reveal, true));
            }
        }
        menu
    }

    /// 构建各类 Agent 图片缩略图与内置图片查看器右键菜单。
    fn build_image_menu(&self, src: AgentImageMenuSource) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        let has_local = image_has_local_path(self, src);
        let mut menu = Vec::new();
        if src != AgentImageMenuSource::Viewer {
            menu.push(item(Cmd::ViewImage, true));
            menu.push(Separator);
        }
        menu.extend([
            Item(Global::CopyImage, true),
            Item(Global::OpenWithDefaultApp, true),
            Item(Global::Reveal, has_local),
            Item(Global::CopyPath, has_local),
        ]);
        match src {
            AgentImageMenuSource::Composer(_) | AgentImageMenuSource::HistoryEdit(_) => {
                menu.push(Separator);
                menu.push(item(Cmd::RemoveImage, true));
            }
            AgentImageMenuSource::Viewer => {
                menu.extend([
                    Separator,
                    item(Cmd::ImageFit, true),
                    item(Cmd::ImageActualSize, true),
                    item(Cmd::ImageRotateLeft, true),
                    item(Cmd::ImageRotateRight, true),
                ]);
            }
            _ => {}
        }
        menu
    }

    /// 构建时间线空白区右键菜单。
    fn build_timeline_blank_menu(&self) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuEntry::Separator;

        let has_entries = !self.agent.transcript.entries.is_empty();
        let has_cards = self
            .agent
            .transcript
            .entries
            .iter()
            .any(|e| matches!(e.kind, EntryKind::Thought { .. } | EntryKind::Tool { .. }));
        let can_top = self.agent.timeline_scroll > 1.0;
        let can_bottom = self.agent.timeline_max_scroll > 1.0
            && self.agent.timeline_scroll < self.agent.timeline_max_scroll - 1.0;
        let is_builtin = self.active_agent_is_builtin();

        vec![
            item(Cmd::CopyTranscript, has_entries),
            Separator,
            item(Cmd::ExpandAllCards, has_cards),
            item(Cmd::CollapseAllCards, has_cards),
            Separator,
            item(Cmd::ScrollToTop, can_top),
            item(Cmd::ScrollToBottom, can_bottom),
            item(Cmd::ToggleAutoFollow, true),
            Separator,
            item(Cmd::NewThread, true),
            item(Cmd::OpenTree, is_builtin),
            item(Cmd::OpenContext, is_builtin),
        ]
    }

    /// 构建全部 Agent 文本输入框的通用右键菜单（主输入台额外提供原样粘贴、附件与高度展开）。
    fn build_input_field_menu(&mut self, af: AgentFocus) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;
        use MenuEntry::{Item, Separator};

        let (has_text, has_sel, masked) = self
            .agent_focused_field_mut(af)
            .map(|f| {
                (
                    !f.text().is_empty(),
                    !f.selected_text().is_empty(),
                    f.is_masked(),
                )
            })
            .unwrap_or((false, false, false));

        let mut menu = vec![
            item(Cmd::Undo, true),
            item(Cmd::Redo, true),
            Separator,
            Item(Global::Cut, has_sel && !masked),
            Item(Global::Copy, has_sel && !masked),
            Item(Global::Paste, true),
        ];
        if af == AgentFocus::Composer {
            menu.push(Item(Global::PastePlain, true));
        }
        menu.extend([
            Separator,
            Item(Global::SelectAll, has_text),
            item(Cmd::ClearInput, has_text),
        ]);
        if af == AgentFocus::Composer {
            menu.extend([
                Separator,
                item(Cmd::AttachFile, true),
                item(
                    Cmd::AttachActiveEditor,
                    self.editor.active().is_some_and(|doc| doc.shows_text()),
                ),
                item(Cmd::ToggleComposerExpand, true),
            ]);
        }
        menu
    }

    /// 构建右上角悬浮 HUD 长程目标胶囊右键菜单。
    fn build_hud_goal_menu(&self) -> Vec<MenuEntry> {
        use AgentMenuCommand as Cmd;
        use MenuEntry::Separator;

        let Some(goal) = &self.agent.current_goal else {
            return vec![item(Cmd::GoalConfig, true)];
        };
        let mut menu = vec![
            item(Cmd::ToggleHudDetail, true),
            item(Cmd::GoalConfig, true),
            item(Cmd::CopyGoal, !goal.objective.trim().is_empty()),
        ];
        if let Some(next) = display::toggle(goal.status) {
            menu.push(Separator);
            menu.push(item(
                if next.is_active() {
                    Cmd::GoalResume
                } else {
                    Cmd::GoalPause
                },
                true,
            ));
        }
        menu.push(Separator);
        menu.push(item(Cmd::GoalStop, true));
        menu
    }
}
