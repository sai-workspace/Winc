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
            UserEvent::ProjectIconSaved(result) => self.project_icon_saved(result),
            UserEvent::BrowserOpened(result, dirty) => self.browser_opened(result, dirty),
            #[cfg(all(unix, not(target_os = "macos")))]
            UserEvent::PickFailed(kind, error) => self.pick_failed(kind, error.as_deref()),
            UserEvent::Searched => self.poll_global(),
            UserEvent::Definitions => {
                self.poll_definitions();
                self.poll_lsp_places();
            }
            UserEvent::Lsp(wake) => self.poll_lsp(Some(wake)),
            UserEvent::LspTask(task) => self.lsp_task(*task),
            UserEvent::LspInstallChecked(result) => self.lsp_installed(&result),
            UserEvent::ConfigChecked(id, checked) => self.config_checked(id, checked, false),
            UserEvent::Agent => self.poll_agent(),
            UserEvent::FilesChanged => self.files_changed(),
            UserEvent::GitQuestion => self.poll_git_questions(),
            UserEvent::RemoteQuestion => self.poll_remote_questions(),
            UserEvent::CopyError(text) => self.set_clipboard(text, false),
            UserEvent::RemoteStage => self.remote_stage_changed(),
            UserEvent::RemoteHealth => self.request_redraw(),
            UserEvent::RemoteClosed(target) => self.remote_closed(&target),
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
            UserEvent::GitPushConfirmed(intent, never) => self.push_confirmed(intent, never),
            UserEvent::GitShowLog => self.git_show_log(),
            UserEvent::GitOutput => self.refresh_git_output(),
            UserEvent::GitProgress => self.clone_progressed(),
            UserEvent::GitCommitStageAll(ok, never) => self.stage_all_confirmed(ok, never),
            UserEvent::GitCommitAndPush(stages) => {
                self.agree_stage_all(stages);
                self.git_commit_and_push();
            }
            UserEvent::GitCommitAndSync(stages) => {
                self.agree_stage_all(stages);
                self.git_commit_and_sync();
            }
            UserEvent::GitUndoCommit => self.undo_last_commit(),
            UserEvent::ReplaceAllConfirmed(total) => self.replace_all_confirmed(total),
            UserEvent::RunApproved(config) => self.approved_run(*config),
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
                crate::windows::FileDrag::Dropped(paths) => {
                    for path in &paths {
                        self.drop_file(path);
                    }
                }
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
            | UserEvent::RefreshPlugins => {}
            UserEvent::PluginRootEntries(entries) => self.receive_plugin_root(*entries),
            UserEvent::PluginLargeSelection(selection) => {
                self.receive_large_plugin_selection(selection)
            }
            UserEvent::PluginIcons(icons) => self.receive_plugin_icons(icons),
            UserEvent::PluginCommandFinished(done) => self.finish_background_plugin_command(*done),
            UserEvent::PluginCommandOutput => self.drain_plugin_output(),
            UserEvent::PluginSecrets(done) => self.receive_plugin_secrets(*done),
            UserEvent::ProjectPlugins(project) => self.project_plugins_loaded(*project),
            UserEvent::SnippetFiles(files) => self.snippet_files_loaded(*files),
            UserEvent::PluginSyntaxChanged => self.plugin_syntax_changed(),
            UserEvent::PluginApproved(approval) => self.approve_plugin(*approval),
            UserEvent::PluginPrepared(prepared) => self.plugin_found(*prepared),
            UserEvent::PluginReplace(prepared) => self.install_plugin(*prepared),
            UserEvent::PluginRemove(folder) => self.remove_plugin(folder),
            UserEvent::PluginOperation(result) => self.plugin_operation(*result),
            UserEvent::PluginRegistryLoaded(id, outcome) => {
                self.plugin_registry_loaded(id, *outcome)
            }
            UserEvent::PluginGitFinished(id, outcome) => self.plugin_git_finished(id, *outcome),
            UserEvent::PluginUpdatesChecked(report) => self.plugin_updates_checked(*report),
            UserEvent::PluginUpdateNext => self.next_plugin_update(),
            UserEvent::PluginDoc(event) => self.plugin_doc_event(*event),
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
            UserEvent::NativeText(text) => {
                if self.takes_text() {
                    self.on_ime(winit::event::Ime::Commit(text));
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
                if self.overlays.native_menu == Some(id) {
                    self.overlays.native_menu = None;
                    if self.popup().is_none() {
                        self.overlays.menu_button = None;
                    }
                    // 系统跟踪菜单时收走了这次按下的松开：它保持的布局到此结束。
                    self.end_pane_hold_after_press();
                    self.request_redraw();
                }
            }
            #[cfg(target_os = "macos")]
            UserEvent::CommandMenu(tag) => self.run_command_menu(tag),
            #[cfg(not(target_os = "macos"))]
            UserEvent::CommandMenu(_) => {}
            UserEvent::Delete(paths, permanent) => self.delete_entries(&paths, permanent),
            UserEvent::DeleteTheme(path) => self.delete_theme(&path),
            UserEvent::Formatted => self.poll_formatting(),
            UserEvent::HttpDone => self.poll_http(),
            UserEvent::ToolChoice(answer) => self.answer_tool_choice(*answer),
            UserEvent::GitTrust(root, fingerprint, trusted) => {
                self.answer_git_trust(&root, fingerprint, trusted);
            }
            UserEvent::FormatterReady => self.formatter_ready(),
            UserEvent::ToolsProbed => self.tools_probed(),
            UserEvent::StdinRead => self.poll_stdin(),
            UserEvent::ReopenEncoding(id, encoding) => self.reopen_with_encoding(id, encoding),
            UserEvent::ShowHex(id) => self.show_hex_now(id),
            UserEvent::ImageReady => self.poll_images(),
            // 帧由定时处理统一接收，暂停期间无需重绘。
            UserEvent::GifReady => {}
            UserEvent::Terminal => self.poll_terminal(),
        }
    }

    /// 在事件循环空闲之前处理到期的提示、光标闪烁、动画和后台轮询。
    ///
    /// 返回本窗口下一次唤醒的时刻；无需唤醒时返回 `None`。应用层取各窗口中最早的时刻（见
    /// [`crate::winc`]）。窗口何时退出由应用层决定，本窗口只设置 `Closing::quit_requested`。
    pub(crate) fn tick(&mut self) -> Option<Instant> {
        let now = Instant::now();
        // 启动时系统交来的文件和目录在首次空闲之前打开，之后才能确定窗口仍然为空。
        if self.window.handle.is_some() {
            self.open_startup_terminal();
        }
        self.track_navigation();
        self.enforce_tab_limit();
        self.check_lsp_rename();
        self.sync_debug_breakpoints();
        self.discover_tick();

        if self.status.until.is_some_and(|t| now >= t) {
            self.status.message = None;
            self.status.until = None;
            self.request_redraw();
        }

        let notice_due = self.notice_tick(now);

        if self
            .git
            .commit
            .committed
            .as_ref()
            .is_some_and(|(_, t)| now >= *t)
        {
            self.git.commit.committed = None;
            self.request_redraw();
        }

        let committed = self.git.commit.committed.as_ref().map(|(_, t)| *t);
        let mut wake = [
            self.status.until,
            notice_due,
            committed,
            self.hint_tick(now),
            self.touch_tick(now),
        ]
        .into_iter()
        .flatten()
        .min();

        let resize = self.terminal_resize_tick(now);
        earliest(&mut wake, resize);
        let find = self.terminal_find_wake(now);
        earliest(&mut wake, find);
        let held = self.terminal_held_input_tick(now);
        earliest(&mut wake, held);
        let mapping = self.vim_tick(now);
        earliest(&mut wake, mapping);
        earliest(&mut wake, self.gif_tick(now));
        let pdf_tools = self.pdf_tools_tick(now);
        earliest(&mut wake, pdf_tools);
        let copied = self.markdown_copied_tick(now);
        earliest(&mut wake, copied);
        let chord = self.chord_tick(now);
        earliest(&mut wake, chord);
        // 当前标签正在读取且保留上一帧未绘制时，到期仍未读取完成则绘制「正在读取」。
        if self.disk.loads.held {
            match self.holding_frame(now) {
                Some(until) => earliest(&mut wake, Some(until)),
                None => {
                    self.disk.loads.held = false;
                    self.request_redraw();
                }
            }
        }
        earliest(&mut wake, self.reading_tick(now));
        earliest(&mut wake, self.terminal_settle_tick(now));
        earliest(&mut wake, self.auto_save_tick(now));
        let copying = self.copy_tick(now);
        earliest(&mut wake, copying);
        if self.step_agent_animation() {
            earliest(&mut wake, Some(now + self.frame.frame_interval));
        }
        earliest(&mut wake, self.tick_agent_async_turns(now));
        // 1. 【Winc Agent】【会话时间】到期后由新一帧根据可见行重新安排唤醒
        if let Some(at) = self.hits.agent.sidebar_time_refresh {
            if now >= at {
                self.hits.agent.sidebar_time_refresh = None;
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }
        if let Some((_, _, at)) = self.agent.toast {
            earliest(&mut wake, Some(at + std::time::Duration::from_secs(4)));
        }
        if self.git_trust_due() {
            self.check_git_trust();
        }

        // 鼠标在标题指示条上停留满 `TOC_HOVER_DELAY`：展开标题列表。
        if let Some(since) = self.preview.markdown.toc_rest
            && !self.preview.markdown.toc_shown
        {
            let at = since + winc_theme::TOC_HOVER_DELAY;
            if now >= at {
                self.preview.markdown.toc_shown = true;
                self.preview.markdown.toc_close = None;
                self.preview.markdown.toc_fade = self.clock(animation::TOC_FADE);
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        let delay = self.tooltip_delay();
        let tooltip_at = self.overlays.tooltip.since.map(|since| since + delay);

        if self.pointer.hover.has_tooltip()
            && !self.overlays.tooltip.shown
            && self.popup().is_none()
            && !self.overlays.has_native_menu()
            && let Some(at) = tooltip_at
        {
            if now >= at {
                self.overlays.tooltip.shown = true;
                self.request_inline_blame_preview(now);
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        // 后台线程唤醒界面的事件经过节流，被丢弃的最后一批结果要等到下一个有匹配的文件或搜索
        // 结束才会送达。因此搜索进行中按 `GLOBAL_POLL` 的间隔主动收取结果，
        // 避免列表长时间停留在不完整的状态。
        if self.panels.global.engine.is_running() {
            self.poll_global();
            earliest(&mut wake, Some(now + GLOBAL_POLL));
        }

        // 全局搜索的条件变化后，延迟 `SEARCH_DELAY` 到达 `global.due` 再开始搜索，合并连续的输入。
        if let Some(due) = self.panels.global.due {
            if now >= due {
                self.run_global_search();
            } else {
                earliest(&mut wake, Some(due));
            }
        }

        // 方向键浏览结果的防抖到期时打开最后选中的匹配。
        earliest(&mut wake, self.poll_browse(now));
        earliest(&mut wake, self.poll_search_dialog(now));

        // 开启闪烁时才定时唤醒，并要求窗口有焦点且可见、焦点位于可输入位置、当前文档可以编辑文字
        // （或光标在差异里）、没有进行中的输入法组字；图片预览和无法打开的文件不显示光标。关闭闪烁
        // 或离上次输入超过 `BLINK_STOP` 后光标保持亮起；Vim 的普通与可视模式块状光标同样闪烁。
        let typing = self.takes_text() || self.vim_caret().is_some();

        // 焦点在终端时由程序的指定或 `terminal.cursorBlinking` 决定是否闪烁，其余位置由
        // `editor.cursorBlinking` 决定。
        let blinks = if self.focus == Focus::Terminal {
            (self.terminal.tab()).is_none_or(|tab| self.terminal_cursor(tab.cursor).1)
        } else {
            self.config.cursor_blinking != Some(false)
        };
        let blinking = blinks && now.duration_since(self.blink.epoch) < BLINK_STOP;

        if !self.window.focused {
            // 窗口没有焦点时不显示光标（终端的光标改为绘制空心框），
            // 也不停留在失焦前所处的闪烁相位。
            if self.blink.visible {
                self.blink.visible = false;
                self.request_redraw();
            }
        } else if !self.unseen() && typing && blinking && self.ime.preedit.is_empty() {
            let phase = now.duration_since(self.blink.epoch).as_millis() / BLINK.as_millis();
            let visible = phase.is_multiple_of(2);

            if visible != self.blink.visible {
                self.blink.visible = visible;
                self.request_blink_redraw();
            }

            earliest(
                &mut wake,
                Some(self.blink.epoch + BLINK * (phase as u32 + 1)),
            );
        } else if !self.blink.visible {
            self.blink.visible = true;
            self.request_redraw();
        }

        earliest(&mut wake, self.tree_drag_tick(now));
        #[cfg(all(unix, not(target_os = "macos")))]
        earliest(&mut wake, self.xim_tick(now));

        earliest(&mut wake, self.file_hover_tick(now));

        earliest(&mut wake, self.window_frame_tick(now));
        earliest(&mut wake, self.window_resize_tick(now));

        earliest(&mut wake, self.backup_tick(now));

        earliest(&mut wake, self.tab_drag_tick(now));

        earliest(&mut wake, self.changes_tick(now));

        earliest(&mut wake, self.git_status_tick(now));
        earliest(&mut wake, self.git_coalesce_tick(now));

        earliest(&mut wake, self.sync_outline(now));

        earliest(&mut wake, self.blame_tick(now));

        earliest(&mut wake, self.auto_fetch_tick(now));
        earliest(&mut wake, self.plugin_update_tick(now));

        // 停止绘制后处理空闲的呈现缓冲（每块与窗口大小相同）：
        // 标记为可清除或释放，无需等到下一次绘制。
        if let Some(renderer) = &mut self.frame.renderer
            && let Some(at) = renderer.purgeable_at()
        {
            if at <= Instant::now() {
                renderer.make_idle_purgeable();
                // macOS 分批回收呈现缓冲，备用缓冲和仍在使用的缓冲可能有下一次回收期限。
                earliest(&mut wake, renderer.purgeable_at().filter(|&next| next > at));
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        earliest(&mut wake, self.unseen_reclaim_tick(now));

        earliest(&mut wake, self.scrollbar_tick(now));

        earliest(&mut wake, self.settings_scroll_tick(now));

        earliest(&mut wake, self.bench_wheel_tick(now));

        earliest(&mut wake, self.format_progress_tick(now));

        earliest(&mut wake, self.log_tick(now));
        earliest(&mut wake, self.definition_tick(now));
        earliest(&mut wake, self.lsp_feature_tick(now));

        if let Some(at) = self.frame.next_frame {
            if now >= at {
                self.frame.next_frame = None;
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        if self.frame.dirty
            && !self.unseen()
            && let Some(window) = &self.window.handle
        {
            window.request_redraw();
        }

        wake
    }

    /// 在事件循环结束前收尾：等待后台保存完成，停止格式化，补写同意退出后的修改，记录会话状态。
    pub(crate) fn prepare_exit(&mut self) {
        // 等待后台保存的大文件写完，避免留下写入不完整的临时文件。
        self.wait_for_saves();
        self.cancel_all_formatting();
        // 同意退出后不再定时写备份，但其他窗口仍在询问期间本窗口的文档可能再被修改，因此按当前
        // 内容再写一次备份，使下次启动恢复最新内容。未经询问直接退出时（未保存的内容均已有
        // 备份，或系统注销、关机）同样按当前内容写一次，不丢失最近的修改。
        if self.backup_pending() {
            self.back_up_for_quit();
        }
        self.remember_window();
        self.vim_persist();
        self.save_session();
        self.shutdown_debugging();
    }

    /// 退出前是否需要询问用户：开了关闭前确认，存在退出时不会写入备份的未保存文档
    /// （[`App::kept_on_quit`]），或终端中有程序在运行（[`App::terminal_busy`]）。
    ///
    /// macOS 上为假时 `⌘Q`、注销和关机直接退出，退出前在 [`App::prepare_exit`] 中写入备份；为真时
    /// 取消本次退出，回到事件循环询问，注销和关机也随之中断。
    pub(crate) fn asks_before_quit(&self) -> bool {
        self.config.confirm_close == Some(true)
            || self.terminal_busy()
            || !self.unsaved_on_quit().is_empty()
    }

    /// 返回退出后会丢失的修改：有未保存的修改、退出时又不写入备份的各个文档，及其内容的
    /// 版本号。
    ///
    /// 应用层在窗口同意退出时记下，退出前再比较：其间又修改过的文档需要重新询问。
    pub(crate) fn unsaved_on_quit(&self) -> Vec<(DocumentId, u64)> {
        let lost = |d: &&winc_editor::Document| d.is_dirty() && !self.kept_on_quit(d);
        let documents = self.editor.documents.iter().filter(lost);
        documents.map(|d| (d.id, d.revision)).collect()
    }
}

/// 将 `at` 并入下一次唤醒的时间，取两者中较早的一个；`at` 为 `None` 时不变。
fn earliest(wake: &mut Option<Instant>, at: Option<Instant>) {
    *wake = (*wake).into_iter().chain(at).min();
}
