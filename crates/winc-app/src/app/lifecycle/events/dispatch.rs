//! 【窗口】【事件分发】管理焦点、后台事件和下一次唤醒时间。

use super::*;

impl App {
    /// 把焦点移到 `focus`，并核对焦点与输入框的对应。
    ///
    /// `App` 的实际焦点只在这里改写，绘制后台窗格时临时隐藏。
    pub(in crate::app) fn set_focus(&mut self, focus: Focus) {
        // 1. 【Winc Agent】【文件定位】从侧栏再次打开活动文件时，文档标识不变，仍需恢复编辑区
        let reveal = self.agent_workspace_mode()
            && !self.agent.workspace_ui.editor
            && focus == Focus::Editor
            && self.focus_in_sidebar()
            && self.editor.active.is_some();
        self.focus = focus;
        if reveal {
            self.agent.workspace_ui.editor = true;
            if self.layout.window.w < 620.0 {
                self.set_agent_tools(false);
            } else {
                self.relayout();
            }
        }
        self.settle_focus();
    }

    /// 绘制后台窗格时隐藏光标。临时的绘制状态不能触发失焦处理，否则会提交前台正在输入的名字。
    pub(in crate::app) fn draw_background_pane(&mut self, draw: impl FnOnce(&mut App)) {
        let focus = std::mem::replace(&mut self.focus, Focus::Tree);
        self.panes.drawing_background = true;
        draw(self);
        self.panes.drawing_background = false;
        self.focus = focus;
    }

    /// 核对焦点与输入框，两者必须对应：开着的输入框持有焦点，持有焦点的输入框仍然开着。
    ///
    /// 焦点移走时，文件树里输入名字的一行和终端标签的改名框随之收尾；输入框已不在时，焦点
    /// 回到文件树和终端。日志已不显示时，日志的输入框把焦点交还编辑区。每个事件处理完之后
    /// 也核对一次，兜住后台任务的完成。焦点离开编辑区时，插件命令输出的卡片随之收起。
    pub(in crate::app) fn settle_focus(&mut self) {
        if self.panels.name_input.is_some() && !self.name_input_holds_focus() {
            self.finish_name_input();
        }
        if self.terminal.rename.is_some() && self.focus != Focus::TerminalRename {
            self.finish_terminal_rename(true);
        }
        if self.tabs.rename.is_some() && self.focus != Focus::TabRename {
            self.finish_tab_rename(true);
        }
        let prompt = self.panels.name_input.is_some() || self.bars.goto_input.is_some();
        if self.focus == Focus::Prompt && !prompt {
            self.focus = Focus::Tree;
        }
        if self.focus == Focus::TerminalRename && self.terminal.rename.is_none() {
            self.focus = Focus::Terminal;
        }
        if matches!(self.focus, Focus::LogFilter | Focus::LogBranchSearch) && !self.log_active() {
            self.focus = Focus::Editor;
        }
        self.settle_command_popup();
        self.sync_ime_focus_change();
    }

    /// 按下的修饰键变为 `state`：按下新的修饰键时收起悬停卡片，指针在语言提示卡片上或其中有
    /// 选区时保留。
    pub(in crate::app) fn modifiers_changed(&mut self, state: winit::keyboard::ModifiersState) {
        if !state.difference(self.pointer.modifiers).is_empty() && !self.lsp_tip_held() {
            self.dismiss_hover_card();
        }
        self.pointer.modifiers = state;
    }

    /// 窗口获得或失去焦点时的处理：光标闪烁、检查磁盘上的改动、自动保存等。
    pub(in crate::app) fn focus_changed(&mut self, focused: bool) {
        self.window.focused = focused;
        // 其他窗口可能改过候选窗的位置，下一帧重新设置。
        self.ime.last_area = None;
        if !focused && self.plugins.is_some() {
            self.page_interaction(None);
            self.report_page_focus();
        }
        self.update_foreground(focused);
        // 离开窗口时停止录制按键，菜单项的快捷键随之恢复，不影响别的窗口和应用。
        if !focused {
            self.cancel_touch();
            self.set_recording(false);
            self.frame.after_paint = None;
        }

        if focused {
            self.check_disk();
            self.reset_blink();
            self.terminal_window_focused();
            // 其他 winc 窗口可能修改了最近列表，重新读取后开始页和项目菜单显示最新内容。
            self.reload_state();
            self.refresh_plugin_secrets();
        } else {
            self.cancel_chord();
            self.dismiss_command_popup();
            // 离开窗口时关掉窗口内画出来的菜单：回来时它已经不对应当前看到的位置。
            self.dismiss_popup();
            self.close_tab_switch();
            self.auto_save_all();
            #[cfg(target_os = "macos")]
            self.withdraw_selection();
            // Vim 的历史与大写标记随之写入状态文件，进程意外中止时不丢失本次运行的内容。
            self.vim_persist();
            self.window.session_due = true;
            self.hand_tree_drag_out();
            self.drop_drags();
        }

        self.request_redraw();
    }

    /// 收到按键、输入法或鼠标按下时调用：记为失去焦点而系统窗口其实持有焦点时，按获得焦点
    /// 处理。
    ///
    /// 这些输入只发给持有焦点的窗口。系统的焦点事件缺失或顺序颠倒时（见 `Focused` 的处理），
    /// 窗口会一直按失去焦点处理，编辑区不显示光标。没有系统窗口时按持有焦点处理。
    pub(in crate::app) fn notice_focus_from_input(&mut self) {
        let key = self.window.handle.as_ref().is_none_or(|w| w.has_focus());
        if !self.window.focused && key {
            self.focus_changed(true);
        }
    }

    /// 处理送回事件循环的事件 `event`。
    ///
    /// 提示框由窗口自行绘制时，选中按钮的事件同样直接交给此处。
    pub(in crate::app) fn handle_event(&mut self, event: UserEvent) {
        match event {
            UserEvent::ThemeImportReady => self.finish_theme_import(),
            UserEvent::FontSamplesRead => self.request_redraw(),
            UserEvent::Picked(kind, path) => self.on_picked(kind, path),
            UserEvent::PluginFiles(ask, result) => self.plugin_files_picked(&ask, result),
            UserEvent::ProjectIconSaved(result) => self.project_icon_saved(result),
            UserEvent::BrowserOpened(result, dirty) => self.browser_opened(result, dirty),
            UserEvent::TerminalLinkResolved(path, is_dir) => {
                self.open_terminal_resolved(path, is_dir);
            }
            UserEvent::ProjectConfigReady(path, result) => {
                self.project_config_ready(path, result);
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            UserEvent::PickFailed(kind, error) => self.pick_failed(kind, error.as_deref()),
            UserEvent::Searched => {
                self.poll_global();
                if self.search_dialog.preview.is_loading()
                    || self.overlays.picker.preview.0.is_loading()
                {
                    self.request_redraw();
                }
            }
            UserEvent::Definitions => {
                self.poll_definitions();
                self.poll_lsp_places();
            }
            UserEvent::Lsp(wake) => self.poll_lsp(Some(wake)),
            UserEvent::LspTask(task) => self.lsp_task(*task),
            UserEvent::LspInstallChecked(result) => self.lsp_installed(&result),
            UserEvent::ConfigChecked(id, checked) => self.config_checked(id, checked, false),
            UserEvent::ConfigReread(reread) => self.config_reread(*reread),
            UserEvent::Agent => self.poll_agent(),
            UserEvent::FilesChanged => self.files_changed(),
            UserEvent::GitQuestion => self.poll_git_questions(),
            UserEvent::RemoteQuestion => self.poll_remote_questions(),
            UserEvent::CopyError(text) => self.set_clipboard(text, false),
            UserEvent::RemoteStage => self.remote_stage_changed(),
            UserEvent::RemoteHealth => self.request_redraw(),
            UserEvent::RemoteClosed(target) => self.check_remote(Some(&target)),
            UserEvent::PortForwarded(done) => self.port_forwarded(*done),
            UserEvent::RemoteShells => {
                self.relayout();
                self.request_redraw();
            }
            UserEvent::ReleaseNotes(notes) => self.show_release_notes(notes),
            done @ (UserEvent::GitStatus
            | UserEvent::GitContent
            | UserEvent::GitCombined
            | UserEvent::GitCommit
            | UserEvent::GitBase
            | UserEvent::GitOperated
            | UserEvent::TerminalEnvironment
            | UserEvent::RemoteConnected
            | UserEvent::RemoteListed
            | UserEvent::VimPathsListed
            | UserEvent::FolderListed
            | UserEvent::LinkFolderListed
            | UserEvent::WatcherStarted
            | UserEvent::FormatPlanned
            | UserEvent::ToolsPlanned
            | UserEvent::FileWorked
            | UserEvent::GitMergeSides
            | UserEvent::GitLog
            | UserEvent::GitBlame
            | UserEvent::Latex
            | UserEvent::Reread
            | UserEvent::TreeScanned
            | UserEvent::RunConfigsLoaded
            | UserEvent::ProjectConfigRead
            | UserEvent::ProjectIconRead
            | UserEvent::TabsResolved(..)
            | UserEvent::TabsPrepared
            | UserEvent::Saved
            | UserEvent::Loaded
            | UserEvent::HexCopied
            | UserEvent::Counted
            | UserEvent::BackedUp
            | UserEvent::Replaced
            | UserEvent::Wrapped
            | UserEvent::Compared
            | UserEvent::FilesCompared
            | UserEvent::RelatedFound) => self.finished(done),
            UserEvent::Rediffed => self.poll_rediffs(),
            UserEvent::HexFetched => self.request_redraw(),
            UserEvent::Outline => self.poll_outline(),
            UserEvent::GitRollback(paths, to) => self.git_rollback(paths, to),
            UserEvent::GitResolveConflicts(root, paths, side) => {
                self.resolve_conflicts(root, paths, side);
            }
            UserEvent::GitDiscardChecked(paths) => self.git_discard_checked(paths),
            UserEvent::GitSkip => {
                self.run_branch_command(crate::app::input::context_menu::MenuCommand::GitSkip);
            }
            UserEvent::GitAbort => {
                self.run_branch_command(crate::app::input::context_menu::MenuCommand::GitAbort);
            }
            UserEvent::GitSwitchBranch(branch, stash) => self.switch_branch(branch, stash),
            UserEvent::GitForcePush => self.run_git_sync(true),
            UserEvent::GitForcePushDialog => self.submit_forced_push(),
            UserEvent::GitCommitTodo(ok) => self.todo_confirmed(ok),
            UserEvent::GitSyncConfirmed(never) => self.sync_confirmed(never),
            UserEvent::GitShowLog => self.git_show_log(),
            UserEvent::GitOutput => self.refresh_git_output(),
            UserEvent::GitProgress => self.clone_progressed(),
            UserEvent::GitCommitStageAll(ok, never) => self.stage_all_confirmed(ok, never),
            UserEvent::GitCommitUnmarked(agreed) => self.unmarked_confirmed(agreed),
            UserEvent::GitCommitAndPush(stages) => {
                self.agree_stage_all(stages);
                self.git_commit_and_push();
            }
            UserEvent::GitCommitAndSync(stages) => {
                self.agree_stage_all(stages);
                self.git_commit_and_sync();
            }
            UserEvent::GitUndoCommit => self.undo_last_commit(),
            UserEvent::ReplaceAllConfirmed(version, replacement) => {
                self.replace_all_confirmed(version, replacement)
            }
            UserEvent::ClearListedBookmarks(first, digest) => {
                self.clear_listed_bookmarks(first, digest)
            }
            UserEvent::RunApproved(plan) => {
                let (entry, stages) = *plan;
                self.approved_run(entry, stages);
            }
            UserEvent::Debug => self.poll_debug(),
            UserEvent::DebugApproved(entry) => self.approved_debug(*entry),
            UserEvent::DebugDrafted(drafted) => self.debug_drafted(&drafted),
            UserEvent::DebugDraftApproved(draft) => self.add_debug_draft(*draft),
            UserEvent::DebugDraftAdded(added) => self.debug_draft_added(&added),
            UserEvent::TerminalClose(id, whole) => self.confirmed_terminal_close(id, whole),
            UserEvent::TerminalRestart(id) => self.confirmed_terminal_restart(id),
            UserEvent::PythonEnvironment(venv, load) => {
                self.answered_python_environment(venv, load)
            }
            UserEvent::ShellCommandDone(done) => self.shell_command_done(done),
            UserEvent::TerminalShells(shells) => {
                self.terminal.shells = shells;
                self.request_redraw();
            }
            UserEvent::TerminalPaste(id, text) => self.confirmed_terminal_paste(id, text),
            UserEvent::TerminalUploaded(id, result) => self.terminal_uploaded(id, result),
            UserEvent::TerminalImageSaved(id, result) => self.terminal_image_saved(id, result),
            UserEvent::TerminalQuit(ok) => match self.closing.confirming.take() {
                Some(request) if ok => self.request_close(request),
                Some(CloseRequest::Quit) => super::super::closing::quit_abandoned(),
                _ => {}
            },
            UserEvent::CloseConfirmed(ok) => self.close_confirmed(ok),
            UserEvent::ClearRecent => self.clear_recent(),
            UserEvent::RecentChecked(change) => self.change_recent(change),
            UserEvent::StateStored(request, state, lsp_ticket) => {
                self.state_stored(request, *state, lsp_ticket);
            }
            UserEvent::LatexRc(approved) => {
                let (doc, dir, text) = *approved;
                self.latex_rc_approved(doc, &dir, &text);
            }
            UserEvent::GitLogConfirmed(root, op) => {
                if self.git.root.as_ref() == Some(&root) {
                    self.run_log_confirmed(op);
                }
            }
            UserEvent::GitRestoreFile(root, rev, path) => self.restore_file_from(root, rev, path),
            UserEvent::GitRemoveWorktree(path, branch) => self.remove_worktree_now(&path, branch),
            UserEvent::GitOpenWorktree(path, new, remember) => {
                self.open_worktree_chosen(&path, new, remember);
            }
            UserEvent::FolderDropAsk(path, into) => self.ask_folder_drop(&path, into),
            UserEvent::FolderDropped(path, into, add, remember) => {
                self.folder_drop_chosen(&path, into, add, remember);
            }
            UserEvent::Indexed => self.picker_indexed(),
            UserEvent::QuitRequested => self.ask_quit(),
            UserEvent::SaveChoice(choice) => self.answer_save_prompt(choice),
            UserEvent::Overwrite(id, choice) => self.answer_overwrite(id, choice),
            UserEvent::PluginCommandOverwrite(id, choice) => {
                self.answer_plugin_command_overwrite(id, choice);
            }
            UserEvent::PluginCommandConfirmed(run) => self.answer_plugin_command_confirm(run),
            UserEvent::PluginNearest(done) => {
                self.receive_plugin_nearest(*done);
            }
            UserEvent::PluginRequires(done) => {
                self.receive_plugin_requires(*done);
            }
            #[cfg(windows)]
            UserEvent::FileDrag(drag) => match drag {
                crate::windows::FileDrag::Hovered => self.hover_file(),
                crate::windows::FileDrag::Cancelled => self.end_file_hover(),
                crate::windows::FileDrag::Dropped(paths, at) => self.drop_files(&paths, at),
            },
            #[cfg(windows)]
            UserEvent::TitleBarNewFile => {
                if self.config.new_file_on_double_click == Some(true)
                    && !self.settings.open
                    && !self.touch_intercepted()
                {
                    self.new_file();
                }
            }
            UserEvent::FolderItem(path) => self.open_path(&path),
            // 提示框对应的窗口可能已经关闭：找不到目标窗口时不打开。
            UserEvent::FocusFolder(path) => _ = self.focus_window_with(&path),
            // 应用层在将事件分发给窗口之前已处理。
            UserEvent::Launched(_, answer) => {
                let _ = answer.send(false);
            }
            UserEvent::Opened(_)
            | UserEvent::NewWindow
            | UserEvent::UpdateFound(_)
            | UserEvent::UpdateTick
            | UserEvent::UpdateState(_)
            | UserEvent::SystemThemeChanged(_)
            | UserEvent::WindowControlsChanged(_)
            | UserEvent::ThemesLoaded(..)
            | UserEvent::PluginsLoaded(..)
            | UserEvent::PluginOperation(..)
            | UserEvent::PluginFsOperation(..)
            | UserEvent::OfficialPlugin(..)
            | UserEvent::RefreshPlugins => {}
            UserEvent::PluginRootEntries(entries) => self.receive_plugin_root(*entries),
            UserEvent::PluginLargeSelection(selection) => {
                self.receive_large_plugin_selection(selection)
            }
            UserEvent::PluginIcons(icons) => self.receive_plugin_icons(icons),
            UserEvent::PluginCommandFinished(done) => self.finish_background_plugin_command(*done),
            UserEvent::PluginCommandOutput => self.drain_plugin_output(),
            UserEvent::CodePlugin(plugin) => self.code_wake(&plugin),
            UserEvent::CodePluginStarted(started) => self.code_started(*started),
            UserEvent::PluginSecrets(done) => self.receive_plugin_secrets(*done),
            UserEvent::ProjectPlugins(project) => self.project_plugins_loaded(*project),
            UserEvent::SnippetFiles(files) => self.snippet_files_loaded(*files),
            UserEvent::PluginSyntaxChanged => self.plugin_syntax_changed(),
            UserEvent::PluginApproved(approval) => self.approve_plugin(*approval),
            UserEvent::PluginPrepared(prepared) => self.plugin_found(*prepared),
            UserEvent::PluginReplace(prepared) => self.install_plugin(*prepared),
            UserEvent::PluginRemove(folder) => self.remove_plugin(folder),
            UserEvent::PluginRegistryLoaded(id, outcome) => {
                self.plugin_registry_loaded(id, *outcome)
            }
            UserEvent::PluginGitFinished(id, outcome) => self.plugin_git_finished(id, *outcome),
            UserEvent::PluginUpdatesChecked(report) => self.plugin_updates_checked(*report),
            UserEvent::PluginUpdateNext => self.next_plugin_update(),
            UserEvent::PluginDoc(event) => self.plugin_doc_event(*event),
            UserEvent::RiskFeedLoaded => self.risk_feed_loaded(),
            UserEvent::PluginReportFinished(result) => self.plugin_report_finished(result),
            UserEvent::PluginRiskConfirmed(proceed) => self.confirm_plugin_risk(*proceed),
            UserEvent::InstallDeprecated(id, commit) => self.install_deprecated(&id, &commit),
            UserEvent::CommunityPluginsAllowed => self.allow_community_plugins(),
            UserEvent::CommunityPluginsLoaded(id, outcome) => {
                self.community_plugins_loaded(id, *outcome);
            }
            UserEvent::Move(paths, dir, never_ask) => self.confirm_move(&paths, &dir, never_ask),
            UserEvent::OpenFolderIn(path, new_window, never_ask) => {
                self.open_folder_in(&path, new_window, never_ask);
            }
            UserEvent::AttachFolder(path) => self.add_folder(&path),
            UserEvent::OpenFolderWithUntitled(path) => self.open_first_folder(&path),
            UserEvent::Pasted(done, failure, copying) => {
                self.copy_finished(&copying);
                self.pasted_into_tree(done, failure);
            }
            UserEvent::Downloaded(outcome, copying) => {
                let canceled = self.copy_finished(&copying);
                self.downloaded(outcome, canceled);
            }
            UserEvent::PromptCopied(prompt) => self.prompt_copied(prompt),
            UserEvent::Copied(copies, failures, copying) => {
                self.copy_finished(&copying);
                self.copied_into_tree(copies, failures);
            }
            UserEvent::Reopen => self.reopen_window(),
            #[cfg(target_os = "macos")]
            UserEvent::OfferMoveToApplications => self.offer_move_to_applications(),
            #[cfg(target_os = "macos")]
            UserEvent::MoveToApplications(accept, never) => {
                self.answer_move_to_applications(accept, never);
            }
            // 只有 macOS 发出这两个事件。
            #[cfg(not(target_os = "macos"))]
            UserEvent::OfferMoveToApplications | UserEvent::MoveToApplications(..) => {}
            #[cfg(target_os = "macos")]
            UserEvent::RepositionTrafficLights => {
                if let Some(lights) = &self.link.traffic_lights
                    && lights.windowed()
                {
                    self.place_traffic_lights();
                }
            }
            UserEvent::TrafficLightsMoved => {
                // 退出全屏时，最后一次大小改变发生在系统结束全屏状态之前，过渡结束时须再次读取。
                self.sync_fullscreen();
                self.sync_window_corners();
                #[cfg(target_os = "macos")]
                self.finish_hiding();
                self.relayout();
                self.request_redraw();
            }
            // `⌘,` 由菜单项接管，不进入按键处理；设置已打开时再次触发则在此处关闭设置。窗口已
            // 关闭时先重新显示窗口。
            UserEvent::OpenSettings if self.settings.open && !self.window.hidden => {
                self.close_settings()
            }
            UserEvent::OpenSettings => {
                self.show_window();
                self.open_settings();
            }
            #[cfg(target_os = "macos")]
            UserEvent::NativeText(text) => self.insert_native_text(text),
            #[cfg(target_os = "macos")]
            UserEvent::DirectTouch(touch) => self.on_touch(touch),
            #[cfg(target_os = "macos")]
            UserEvent::LookUp => {
                if let (Some((text, (x, y), size)), Some(window)) =
                    (self.look_up_target(), &self.window.handle)
                {
                    let zoom = self.zoom();
                    crate::macos::show_definition(window, &text, (x * zoom, y * zoom), size * zoom);
                }
            }
            UserEvent::InstallShellCommand => self.install_shell_command(),
            UserEvent::OpenReleaseNotes => {
                self.open_release_notes(crate::release_notes::Scope::All);
            }
            // 编号为所弹出菜单中的序号，按记录的菜单查找对应的命令。
            UserEvent::MenuCommand(tag) => {
                let command = self.overlays.context_menu.as_ref().and_then(|menu| {
                    input::context_menu::MenuEntry::command_at(&menu.entries, tag)
                });
                if let Some(command) = command {
                    self.run_menu_command(command);
                }
            }
            #[cfg(target_os = "macos")]
            UserEvent::NativeMenuClosed(id) => {
                if self.overlays.end_native_menu(id) {
                    // 系统跟踪菜单时收走了这次按下的松开：它保持的布局到此结束。
                    self.end_pane_hold_after_press();
                    self.request_redraw();
                }
            }
            #[cfg(target_os = "macos")]
            UserEvent::CommandMenu(tag) => self.run_command_menu(tag),
            #[cfg(not(target_os = "macos"))]
            UserEvent::CommandMenu(_) => {}
            UserEvent::Delete(paths, permanent) => {
                // 询问期间工作区可能发生变化，不能再删除已移出工作区或成为根目录的项目。
                if paths.iter().all(|p| self.can_delete_entry(p)) {
                    self.delete_entries(paths, permanent);
                }
            }
            UserEvent::DeleteTheme(path) => self.delete_theme(&path),
            UserEvent::DeleteAgentSession {
                backend,
                session_id,
                title,
            } => self.delete_agent_session(&backend, &session_id, &title),
            UserEvent::DeleteAgentSessions { targets } => self.delete_agent_sessions(&targets),
            UserEvent::DeleteLocalProvider { path, id } => self.delete_local_provider(&path, &id),
            UserEvent::Formatted => self.poll_formatting(),
            UserEvent::HttpDone => self.poll_http(),
            UserEvent::ToolChoice(answer) => self.answer_tool_choice(*answer),
            UserEvent::GitTrust(root, fingerprint, trusted) => {
                self.answer_git_trust(&root, fingerprint, trusted);
            }
            UserEvent::FormatterReady => {
                // Windows 上打开设置时环境连同 `PATH` 一起重新读取，按旧的 `PATH` 所做的检查作废。
                if cfg!(windows) && self.settings.open {
                    self.reset_lsp_settings();
                }
                self.formatter_ready();
            }
            UserEvent::ToolsProbed => self.tools_probed(),
            UserEvent::StdinRead => self.poll_stdin(),
            UserEvent::ReopenEncoding(id, encoding) => self.reopen_with_encoding(id, encoding),
            UserEvent::ShowHex(id) => self.show_hex_now(id),
            UserEvent::ImageReady => self.poll_images(),
            // 帧由定时处理统一接收，暂停期间无需重绘。
            UserEvent::GifReady => {}
            // 输入法的消息由定时处理统一接收。
            #[cfg(all(unix, not(target_os = "macos")))]
            UserEvent::InputMethod => {}
            UserEvent::Terminal => self.poll_terminal(),
        }
    }
}
