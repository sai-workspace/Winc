//! 【Winc 工作区】【会话持久化】保存窗口、标签和最近目录，维护磁盘状态同步。

use super::*;

impl App {
    /// 退出前调用：记录当前目录的现场，以及下次启动时要打开的目录。
    ///
    /// 没有打开目录（例如 macOS 上先关闭了窗口），或设置中关掉了「恢复上次的会话」时，
    /// 下次启动显示开始页；只是 `last` 指向的目录正开在另一个窗口里时不清，那是它记下的。
    /// 目录的现场仍然记下，以后打开它时恢复标签和未保存的内容。
    pub(in crate::app) fn save_session(&mut self) {
        let reopen = self.config.restore_folder != Some(false);
        let root = self.session_key();
        let open = self.link.shared.open_roots();
        self.update_state(move |state| match root {
            Some(root) if reopen => state.last = Some(root),
            _ if !reopen => state.last = None,
            _ => {
                if (state.last.as_ref()).is_some_and(|last| !open.contains(last)) {
                    state.last = None;
                }
            }
        });
        self.remember_session();
    }

    /// 退出时记下没有打开目录的窗口中的标签，下次启动时恢复（见 `State::standalone`）；打开了
    /// 目录或没有可记的标签时返回 `None`。
    ///
    /// 远端主机上的文件不记：启动时恢复它们要先连上主机。`check` 的含义见
    /// [`Self::record_session`]。
    pub(crate) fn standalone_session(&self, check: bool) -> Option<Session> {
        if self.session_key().is_some() {
            return None;
        }
        let tabs = self.session_tabs(false, check);
        (!tabs.tabs.is_empty()).then(|| Session {
            tabs: tabs.tabs,
            active: tabs.active,
            languages: tabs.languages,
            encodings: tabs.encodings,
            page_tabs: tabs.pages,
            ..Session::default()
        })
    }

    /// 返回记入现场的标签（见 [`Self::session_tab`]）、当前标签在其中的位置、各文档对应的
    /// 位置、标签上手动选过的语言和编码，以及其中的文件页面标签。`remote` 为假时不含远端主机上
    /// 的文件，`check` 为假时不核对文件是否还在磁盘上。
    fn session_tabs(&self, remote: bool, check: bool) -> SessionTabs {
        let mut out = SessionTabs::default();
        for (i, doc) in self.editor.documents.iter().enumerate() {
            let exists = |path: &Path| !check || winc_backend::fs::is_file(path);
            let Some(tab) = self.session_tab_with(doc, exists) else {
                continue;
            };
            if let winc_config::Tab::File(path) = &tab {
                if !remote && winc_backend::is_remote(path) {
                    continue;
                }
                if let Some((plugin, page)) = self.session_page(doc.id) {
                    let tab = out.tabs.len();
                    out.pages.push(winc_config::PageTab { tab, plugin, page });
                }
                // 未命名文档的语言记在备份中。
                if let Some(language) = doc.chosen_language() {
                    out.languages.push((path.clone(), language.id.to_owned()));
                }
                if let Some(key) = doc.chosen_encoding().and_then(winc_editor::Encoding::key) {
                    out.encodings.push((path.clone(), key.to_owned()));
                }
            }
            if self.editor.active == Some(i) {
                out.active = Some(out.tabs.len());
            }
            out.slots.push((doc.id, out.tabs.len()));
            out.tabs.push(tab);
        }
        out
    }

    /// 记录当前目录的现场，以及各文件此刻的位置（见 `places`）；没有打开目录时只记后者。
    ///
    /// 现场的内容包括：有路径且仍在磁盘上的标签、有备份的未保存内容、书签、折叠的块、大纲里
    /// 收起的符号，以及当前标签。
    pub(in crate::app) fn remember_session(&mut self) {
        self.record_session(true);
    }

    /// 同 [`Self::remember_session`]。`check` 为假时用于运行期间的反复记录：不访问磁盘，标签的文件
    /// 是否还在由恢复时判断，最近打开的文件留到以后写入，已有的现场留在列表中原来的位置，因此
    /// 内容不变时状态文件也不变。
    pub(crate) fn record_session(&mut self, check: bool) {
        // 上次的标签还没有恢复：这时记下的现场是空的，会盖掉要恢复的那一份。
        if self.restoring_tabs() {
            return;
        }
        let places = self.places_now();
        let edited_previews: Vec<_> = self
            .preview_tabs()
            .filter_map(|id| self.editor.index_of(id))
            .filter(|&index| self.editor.documents[index].history.has_changes())
            .collect();
        for index in edited_previews {
            self.forget_preview_tab(self.editor.documents[index].id);
            self.queue_recent_file(index);
        }
        let files = match check {
            true => self.take_recent_files(),
            false => Vec::new(),
        };
        let Some(folder) = self.session_key() else {
            if !places.is_empty() || !files.is_empty() {
                self.update_state(move |state| {
                    places::record(state, &places);
                    state.remember_files(&files);
                });
            }
            return;
        };

        let SessionTabs {
            tabs,
            active,
            slots,
            languages,
            encodings,
            pages: page_tabs,
        } = self.session_tabs(true, check);
        let panes = self.session_panes(&slots);

        let terminal = self.terminal_session_with_tabs(&slots);
        let aux = self.aux_session();
        let (run, run_folder) = self.session_run();
        let workspace = self.editor.workspace.as_ref();
        // 第 0 项是打开的目录。
        let mut folders = workspace.map_or_else(Vec::new, |ws| ws.listed_folders().split_off(1));
        let mut project = workspace.and_then(|ws| ws.project().map(Path::to_path_buf));
        // 单独打开着一组中的打开的目录：这一组保持原样。
        if self.disk.solo
            && folders.is_empty()
            && let Some(session) = self.state.session_for(&folder)
        {
            folders = session.folders.clone();
            project = session.project.clone();
        }
        let sidebar_hidden = !self.ide_sidebar_visible();
        let outline_open = self.panels.outline.open;
        let open_editors = self.panels.open_editors.visible;
        let sections = self.panels.sections.session();
        let locked = (self.editor.documents.iter()).filter(|doc| doc.is_locked());
        let readonly = locked.filter_map(|doc| doc.path.clone()).collect();
        let readonly_all = self.editor.all_locked();
        let pinned = (self.editor.documents.iter())
            .filter(|doc| doc.is_pinned())
            .filter_map(|doc| {
                doc.path
                    .as_deref()
                    .or_else(|| self.plugin_page_file(doc.id))
            })
            .map(Path::to_path_buf)
            .collect();
        let marks = self.editor.all_bookmarks();
        let marked = |lines: fn(&winc_editor::Bookmarks) -> &[usize]| {
            (marks.iter())
                .filter(|(_, marks)| !lines(marks).is_empty())
                .map(|(path, marks)| (path.clone(), lines(marks).to_vec()))
                .collect()
        };
        let bookmarks = marked(winc_editor::Bookmarks::lines);
        let breakpoints = marked(winc_editor::Bookmarks::breakpoints);
        let outline = self.outline_session(&folder);
        let folds = self.editor.all_folds().into_iter().collect();
        let earlier = self.state.session_for(&folder).and_then(|s| s.window);
        let window = self.window_frame_now().or(earlier);
        let lsp_origins = self.lsp.session_origins(&self.editor);
        let recent_files = if self.records_recent_files() {
            self.history
                .files
                .iter()
                .filter(|path| self.folder_root(path).is_some())
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        self.update_state(move |state| {
            places::record(state, &places);
            state.remember_files(&files);
            // 仓库列表的调整在做出时已写入（`App::change_repository_edits`），可能来自其他窗口：
            // 沿用状态文件中的记录。
            let repositories = (state.session_for(&folder)).map(|s| s.repositories.clone());
            let repositories = repositories.unwrap_or_default();
            // 选择的 Python 解释器在选择时已写入（`App::choose_python`），同样沿用。
            let previous = state.session_for(&folder);
            let python = previous.and_then(|s| s.python.clone());
            // 组名在起名时已写入（`State::set_recent_alias`），同样沿用；只剩一个目录或有项目
            // 文件时不再是组名。
            let grouped = project.is_none() && !folders.is_empty();
            let name = previous.and_then(|s| s.name.clone()).filter(|_| grouped);
            let session = Session {
                folder,
                tabs,
                active,
                bookmarks,
                breakpoints,
                outline,
                folds,
                terminal,
                run,
                run_folder,
                python,
                folders,
                name,
                project,
                readonly,
                pinned,
                languages,
                encodings,
                readonly_all,
                sidebar_hidden,
                outline_open,
                open_editors,
                sections,
                window,
                panes,
                repositories,
                aux,
                page_tabs,
                lsp_origins,
                recent_files,
            };
            let mut saved = state.sessions.iter_mut();
            match saved.find(|saved| !check && saved.folder == session.folder) {
                Some(saved) => *saved = session,
                None => state.set_session(session),
            }
        });
    }

    /// 最近列表中的目录已不存在（删除、移动，或者外接磁盘未挂载）：从列表中移除并提示。
    pub(in crate::app) fn forget_missing_recent(&mut self, folder: &Path) {
        let gone = folder.to_path_buf();
        self.update_state(move |state| state.forget(&gone));
        self.notify(
            NoticeKind::Warning,
            winc_i18n::t!(
                "workspace-recent-missing",
                path = winc_editor::display_path(folder, None)
            ),
        );
    }

    /// 修改状态（最近目录、各目录的现场）并写入状态文件；失败时在标准错误输出原因。
    ///
    /// 内存中的状态立即修改；文件由后台重新读出、在其上做同一个修改再写回（见
    /// [`State::update`]），不会盖掉别的 winc 进程刚写入的内容，写完后内存中的状态换成文件里
    /// 的（[`App::state_stored`]）。测试和测量时没有状态文件，只改内存；没有事件循环时当场写。
    pub(crate) fn update_state(
        &mut self,
        change: impl FnOnce(&mut State) + Clone + Send + 'static,
    ) {
        self.store_state(change, Vec::new());
    }

    pub(in crate::app) fn update_lsp_state(
        &mut self,
        roots: Vec<PathBuf>,
        change: impl FnOnce(&mut State) + Clone + Send + 'static,
    ) {
        self.store_state(change, roots);
    }

    fn store_state(
        &mut self,
        change: impl FnOnce(&mut State) + Clone + Send + 'static,
        roots: Vec<PathBuf>,
    ) {
        let Some(path) = self.store.state_path.clone() else {
            change(&mut self.state);
            return;
        };
        // 恢复损坏的状态文件时，不写回当前窗口持有的旧许可。
        let policy = &self.link.shared.lsp_policy;
        policy.recover_into(&mut self.state.lsp);
        let ticket = policy.ticket();
        let failed = (!roots.is_empty()).then(|| policy.failed_writes.clone());
        let persisted = move |result: &std::io::Result<()>| {
            if result.is_err()
                && let Some(failed) = &failed
            {
                failed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(roots);
            }
            result.is_ok().then_some(ticket)
        };
        let Some(proxy) = self.link.proxy.clone() else {
            // 没有事件循环时统一回调类型，避免为每种修改生成一份同步读写逻辑。
            let change: Box<dyn FnOnce(&mut State)> = Box::new(change);
            let (state, result) = State::update(&path, &self.state, change);
            if let Some(ticket) = persisted(&result) {
                self.observe_lsp_state(ticket, &state.lsp);
            }
            let changed = system_recents_changed(&self.state, &state);
            self.state = state;
            report_state_error(&result);
            if changed {
                self.sync_system_recents();
            }
            return;
        };
        let current = self.state.clone();
        change.clone()(&mut self.state);
        if system_recents_changed(&current, &self.state) {
            self.sync_system_recents();
        }
        self.store.state_requests += 1;
        let request = self.store.state_requests;
        winc_config::state_writer::update(path, current, change, move |state, result| {
            report_state_error(result);
            let stored =
                UserEvent::StateStored(request, Box::new(state.clone()), persisted(result));
            let _ = proxy.send_event(stored);
        });
    }

    /// 在后台重新读出状态文件：其他 winc 进程可能修改了最近列表。读不出来时保留内存中的状态。
    pub(crate) fn reload_state(&mut self) {
        let Some(path) = self.store.state_path.clone() else {
            return;
        };
        let ticket = self.link.shared.lsp_policy.ticket();
        let Some(proxy) = self.link.proxy.clone() else {
            if let Ok(Some(state)) = State::read(&path) {
                self.state_stored(self.store.state_requests, state, Some(ticket));
            }
            return;
        };
        self.store.state_requests += 1;
        let request = self.store.state_requests;
        winc_config::state_writer::reload(path, move |state| {
            let _ = proxy.send_event(UserEvent::StateStored(
                request,
                Box::new(state),
                Some(ticket),
            ));
        });
    }

    /// 后台读写完了状态文件：内存中的状态换成文件里的，其中有其他 winc 进程写入的内容。
    ///
    /// 之后又提交过读写时不换：文件里还没有那些修改，等最后一次的结果。
    pub(in crate::app) fn state_stored(
        &mut self,
        request: u64,
        state: State,
        lsp_ticket: Option<u64>,
    ) {
        // 共享许可用自己的顺序；窗口之后的普通状态写入失败时也须采用这次成功回读。
        if let Some(ticket) = lsp_ticket {
            self.observe_lsp_state(ticket, &state.lsp);
        }
        if request != self.store.state_requests {
            return;
        }
        let alias_changed = self
            .session_path()
            .is_some_and(|path| state.recent_alias(path) != self.state.recent_alias(path));
        let recent_changed = alias_changed || state.recent_display_changed(&self.state);
        let system_changed = system_recents_changed(&self.state, &state);
        let plugins_changed = self.plugins_wanted() && self.state.plugin_approvals_changed(&state);
        let changelists_changed = self.state.changelists != state.changelists;
        let history_changed = self.state.search_history != state.search_history;
        self.adopt_state(state);
        if history_changed {
            if self.state.search_history.is_empty() {
                self.clear_search_history_fields();
            } else {
                self.sync_search_history_fields();
            }
        }
        if changelists_changed {
            self.sync_changelists();
        }
        if plugins_changed {
            self.refresh_plugins();
        }
        if system_changed {
            self.sync_system_recents();
        }
        if recent_changed {
            self.refresh_recent_view();
        }
        self.request_redraw();
    }

    /// 同步另一窗口的插件授权与视图开关，并作废先于本次同步发出的旧回读请求。
    pub(crate) fn adopt_plugin_approvals(&mut self, source: &State) {
        self.store.state_requests += 1;
        self.state.adopt_plugin_approvals(source);
    }

    /// 把最近打开的目录和文件交给系统：macOS 的最近文档列表（程序坞菜单）、Windows 的任务栏
    /// 跳转列表。没有状态文件（测试、测量）时不做任何事，其他平台没有对应的入口。
    pub(in crate::app) fn sync_system_recents(&self) {
        // 远端主机上的目录和文件不交给系统：系统的最近列表只能打开本机路径。
        #[cfg(any(target_os = "macos", windows))]
        let local = |paths: &[PathBuf]| -> Vec<PathBuf> {
            let local = paths.iter().filter(|path| !winc_backend::is_remote(path));
            local.cloned().collect()
        };
        #[cfg(any(target_os = "macos", windows))]
        let (folders, files) = (local(&self.state.recent), local(&self.state.recent_files));
        #[cfg(target_os = "macos")]
        if self.store.state_path.is_some() {
            let exists = |path: &Path| winc_backend::fs::exists(path);
            let (folders, files) = crate::recents::dock_entries(&folders, &files, exists);
            crate::macos::sync_recent_documents(&folders, &files);
        }
        #[cfg(windows)]
        if let Some(path) = &self.store.state_path {
            crate::windows::sync_jump_list(&folders, &files, path);
        }
    }
}

/// 交给系统的最近目录或最近文件（见 [`App::sync_system_recents`]）是否变化。
fn system_recents_changed(previous: &State, next: &State) -> bool {
    previous.recent != next.recent || previous.recent_files != next.recent_files
}

/// 状态文件没能写入时在标准错误输出原因。
fn report_state_error(result: &std::io::Result<()>) {
    if let Err(e) = result {
        eprintln!("winc: 无法记下最近打开的目录：{e}");
    }
}

/// 记入现场的标签，见 [`App::session_tabs`]。
#[derive(Default)]
struct SessionTabs {
    tabs: Vec<winc_config::Tab>,
    active: Option<usize>,
    /// 各个文档对应 `tabs` 中的位置。
    slots: Vec<(DocumentId, usize)>,
    languages: Vec<(PathBuf, String)>,
    encodings: Vec<(PathBuf, String)>,
    pages: Vec<winc_config::PageTab>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adopt_plugin_approvals_copies_file_pages_off_and_ignores_stale_reload() {
        let mut app = App::for_test(winc_editor::Editor::default(), Config::default());
        let stale = app.state.clone();
        let stale_req = app.store.state_requests;

        let mut source = app.state.clone();
        source.set_file_page_on("acme.csv", "grid", false);
        app.adopt_plugin_approvals(&source);
        assert!(!app.state.file_page_on("acme.csv", "grid"));

        app.state_stored(stale_req, stale, None);
        assert!(!app.state.file_page_on("acme.csv", "grid"));
    }
}
