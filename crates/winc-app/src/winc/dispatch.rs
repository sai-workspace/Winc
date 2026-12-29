//! 【窗口管理】【处理跨窗口请求并同步配置、焦点和窗口状态】

use super::*;

impl Winc {
    /// 处理完一个事件后的收尾：同步设置、移除已关闭的窗口、`--wait` 等待结束时开始退出、推进
    /// 退出流程，最后刷新共用的状态。没有要本层做的事时记下开着的窗口（见
    /// [`Self::record_windows`]）。
    ///
    /// 返回窗口要本层做的事，和是否该结束事件循环。
    pub(super) fn settle(&mut self) -> (Vec<Request>, bool) {
        self.deliver_lsp();
        self.sync_config();
        self.drop_closed();
        for slot in &mut self.windows {
            slot.app.finish_waiting();
        }
        let exit = self.advance_quit();
        self.refresh_shared();
        // 菜单栏的命令菜单随当前窗口的键位、语言和模块开关变化，菜单项的快捷键让出当前窗口
        // 中组合键即将按下的按键。
        #[cfg(target_os = "macos")]
        match self.active_key().and_then(|key| self.by_key(key)) {
            Some(app) => {
                app.sync_command_menus();
                app.sync_chord_menu_keys();
            }
            None => App::clear_chord_menu_keys(),
        }
        let mut requests = std::mem::take(&mut *self.shared.requests.borrow_mut());
        // 移动、拖动不用事件循环，在这里就告诉各窗口；发起移动的窗口已经更新过，再做一次没有
        // 变化。放下之后切到放下的窗口：移动前的确认、之后的操作都在那里进行。
        let mut dropped = None;
        requests.retain(|request| match request {
            Request::LspProjectsExcluded(from, roots) => {
                for slot in &mut self.windows {
                    if Some(slot.key) != *from {
                        slot.app.receive_lsp_project_exclusions(roots);
                    }
                }
                false
            }
            Request::PluginGrantsChanged(from) => {
                self.sync_plugin_grants(*from);
                false
            }
            Request::RiskFeedLoaded(from) => {
                for slot in &mut self.windows {
                    if Some(slot.key) != *from {
                        slot.app.refresh_plugins();
                    }
                }
                false
            }
            Request::PluginMessage(message) => {
                self.deliver_plugin_message(message);
                false
            }
            Request::RestartCodePlugin(plugin) => {
                for slot in &mut self.windows {
                    if !slot.app.is_settings_window() {
                        slot.app.code_restart(plugin);
                    }
                }
                false
            }
            Request::ProgramsInstalled(from, folder) => {
                for slot in &mut self.windows {
                    if Some(slot.key) != *from {
                        slot.app.receive_programs_installed(folder);
                    }
                }
                false
            }
            Request::Recent(from, change) => {
                for slot in &mut self.windows {
                    if Some(slot.key) != *from {
                        slot.app.receive_recent_change(change);
                    }
                }
                false
            }
            Request::Moved(from, to) => {
                for slot in &mut self.windows {
                    slot.app.moved_elsewhere(from, to);
                }
                false
            }
            Request::DragOver(to, paths, copy) => {
                self.drag_over(*to, paths, *copy);
                false
            }
            Request::DropOn(to, paths, copy) => {
                self.drag_over(None, &[], false);
                if let Some(app) = self.by_key(*to) {
                    app.drop_dragged_in(paths.clone(), *copy);
                    dropped = Some(*to);
                }
                false
            }
            _ => true,
        });
        requests.extend(dropped.map(|key| Request::Focus(key, None)));
        self.flush_plugin_fs_ops();
        // 启动时恢复的窗口经请求建立：请求都做完后再记，不会只记下一部分窗口。
        if requests.is_empty() && !exit {
            self.record_windows();
        }
        (requests, exit)
    }

    /// 各窗口处理语言服务器交给它们的事件。
    ///
    /// 一个窗口的处理可能产生交给其他窗口的事件（例如释放一个 URI），重复到没有新事件为止，
    /// 次数不超过窗口数加 1。
    pub(super) fn deliver_lsp(&mut self) {
        for _ in 0..=self.windows.len() {
            let mut delivered = false;
            for slot in &mut self.windows {
                if self.shared.lsp.borrow().has_mail(Some(slot.key)) {
                    slot.app.receive_lsp();
                    delivered = true;
                }
            }
            if !delivered {
                return;
            }
        }
    }

    /// 文件树中拖动的各项 `paths` 此刻经过的窗口变为 `to`（`copy` 为是否按着 `⌥`）：之前经过的
    /// 窗口不再标出落点，`to` 按光标此刻的位置标出。
    fn drag_over(&mut self, to: Option<WindowKey>, paths: &[PathBuf], copy: bool) {
        if let Some(left) = self.dragged_over.filter(|key| Some(*key) != to)
            && let Some(app) = self.by_key(left)
        {
            app.drag_left();
        }
        self.dragged_over = to;
        if let Some(app) = to.and_then(|key| self.by_key(key)) {
            app.drag_over(paths, copy);
        }
    }

    /// 某个窗口改了设置（[`App::config_rev`] 变了）：把它的配置发给其他窗口。
    fn sync_config(&mut self) {
        let changed = self
            .windows
            .iter()
            .position(|s| s.app.store.config_rev != s.config_rev);
        let Some(from) = changed else {
            return;
        };
        let config = self.windows[from].app.config.clone();
        // 一并同步配置文件的内容：该窗口写入失败时，未写入的项在之后任一窗口写回时仍算作修改。
        let saved = self.windows[from].app.store.saved_config.clone();
        let kept = self.windows[from].app.vim_kept();
        for (i, slot) in self.windows.iter_mut().enumerate() {
            if i != from {
                slot.app.store.saved_config = saved.clone();
                slot.app.vim_sync_kept(kept.clone());
                slot.app.adopt_config(config.clone());
            }
            slot.config_rev = slot.app.store.config_rev;
        }
        self.sync_plugin_watch();
    }

    /// 关掉（隐藏）的窗口在还有别的窗口时去掉：macOS 上只有最后一个窗口关掉时留着，点程序坞
    /// 时带着开始页回来。
    ///
    /// 关掉之前目录的现场、未保存内容的备份都已记下，语言服务器的关闭握手由各窗口共用的
    /// [`Shared::lsp`] 完成。
    fn drop_closed(&mut self) {
        // 独立设置窗口关闭后总是直接移除，不留在隐藏槽位里。
        self.windows
            .retain(|slot| !(slot.app.is_settings_window() && slot.app.window.hidden));
        if self
            .windows
            .iter()
            .filter(|slot| !slot.app.is_settings_window())
            .all(|slot| slot.app.window.hidden)
        {
            return;
        }
        self.windows.retain(|slot| !slot.app.window.hidden);
    }

    /// 刷新共用的状态里各窗口的目录、已打开文档的路径和窗口个数。
    ///
    /// 每个事件之后都调用（包括鼠标移动），目录没变时不重建列表。
    pub(super) fn refresh_shared(&mut self) {
        let editors = self
            .windows
            .iter()
            .filter(|slot| !slot.app.is_settings_window())
            .count();
        self.shared.count.set(editors);
        let windows =
            || (self.windows.iter()).filter_map(|slot| Some((slot.key, slot.app.system_window()?)));
        let same = {
            let known = self.shared.windows.borrow();
            known.len() == windows().count()
                && (known.iter().zip(windows()))
                    .all(|((k, w), (key, window))| *k == key && w.as_ptr() == Arc::as_ptr(window))
        };
        if !same {
            let fresh = windows().map(|(key, window)| (key, Arc::downgrade(window)));
            *self.shared.windows.borrow_mut() = fresh.collect();
        }
        let roots = || {
            self.windows.iter().filter_map(|slot| {
                let root = slot.app.editor.root()?;
                Some((slot.key, root))
            })
        };
        let same = {
            let known = self.shared.roots.borrow();
            known.len() == roots().count()
                && known
                    .iter()
                    .zip(roots())
                    .all(|((k, r), (key, root))| *k == key && r == root)
        };
        if !same {
            let fresh = roots().map(|(key, root)| (key, root.to_path_buf()));
            *self.shared.roots.borrow_mut() = fresh.collect();
        }
        let extra = || {
            self.windows.iter().flat_map(|slot| {
                let workspace = slot.app.editor.workspace.as_ref();
                let folders = workspace.map_or(&[][..], |w| w.extra_folders());
                folders.iter().map(move |folder| (slot.key, folder))
            })
        };
        let same = {
            let known = self.shared.extra.borrow();
            known.len() == extra().count()
                && (known.iter().zip(extra()))
                    .all(|((k, f), (key, folder))| *k == key && f == folder)
        };
        if !same {
            let fresh = extra().map(|(key, folder)| (key, folder.clone()));
            *self.shared.extra.borrow_mut() = fresh.collect();
        }
        self.refresh_projects();
        // 逐项比较，没有变化时不分配内存；耗时与各窗口打开的文档数成正比。
        let documents = || {
            self.windows.iter().flat_map(|slot| {
                let text = (slot.app.editor.documents.iter()).filter_map(|doc| doc.path.as_deref());
                let pages = slot.app.open_page_files();
                text.chain(pages).map(move |path| (slot.key, path))
            })
        };
        let same = {
            let known = self.shared.documents.borrow();
            known.len() == documents().count()
                && (known.iter().zip(documents()))
                    .all(|((k, p), (key, path))| *k == key && p == path)
        };
        if !same {
            let fresh = documents().map(|(key, path)| (key, path.to_path_buf()));
            *self.shared.documents.borrow_mut() = fresh.collect();
        }
        let same = {
            let known = self.shared.dirty_plugin_pages.borrow();
            let mut cur = (self.windows.iter())
                .flat_map(|s| s.app.dirty_plugin_pages().map(move |id| (s.key, id)));
            known.iter().all(|(k, p)| cur.next() == Some((*k, p))) && cur.next().is_none()
        };
        if !same {
            *self.shared.dirty_plugin_pages.borrow_mut() = (self.windows.iter())
                .flat_map(|s| s.app.dirty_plugin_pages().map(move |id| (s.key, id.into())))
                .collect();
        }
    }

    /// 在处理完事件后执行窗口记录的请求；返回 `true` 时结束事件循环。
    ///
    /// 执行请求期间（如在新建窗口中打开目录）产生的请求进入下一轮处理。
    pub(super) fn after_event(&mut self, event_loop: &ActiveEventLoop) {
        loop {
            let (requests, exit) = self.settle();
            if exit {
                event_loop.exit();
                return;
            }
            if requests.is_empty() {
                return;
            }
            for request in requests {
                match request {
                    Request::NewWindow(folder) => {
                        self.new_window(event_loop, folder, None, true);
                    }
                    Request::NewWindowFile(file) => {
                        if let Some(key) = self.new_window_for_content(event_loop, None, None, true)
                            && let Some(app) = self.by_key(key)
                        {
                            app.open_path(&file);
                        }
                    }
                    Request::OpenSettings(target) => {
                        self.open_settings_window(event_loop, target);
                    }
                    Request::OpenBotChat(id) => {
                        if let Some(key) = self.editor_window_for_settings(event_loop)
                            && let Some(app) = self.by_key(key)
                        {
                            app.bind_agent_active_bot(Some(&id));
                            app.raise();
                            self.activate(key);
                        }
                    }
                    Request::GitUntrust(target) => {
                        for slot in &mut self.windows {
                            if !slot.app.is_settings_window() {
                                slot.app.apply_git_untrust(target.as_deref());
                            }
                        }
                    }
                    Request::LspFromSettings(settings, editor, action) => {
                        self.lsp_from_settings(Some(event_loop), settings, editor, action);
                    }
                    Request::InEditor(request) => self.in_editor(event_loop, request),
                    Request::OpenOutside(file) => {
                        self.open_targets(
                            event_loop,
                            &[Target::path(file)],
                            (&[], &[]),
                            None,
                            None,
                        );
                    }
                    Request::MoveToNewWindow(from, documents) => {
                        self.move_to_new_window(event_loop, from, documents);
                    }
                    Request::CopyToNewWindow(documents) => {
                        self.copy_to_new_window(event_loop, documents);
                    }
                    Request::PickTabWindow(from, ids) => self.pick_tab_window(from, ids),
                    Request::MoveTabs(from, to, tabs) => self.move_tabs(from, to, tabs),
                    Request::RestoreWindow(folder) => {
                        self.new_window(event_loop, Some(folder), None, false);
                    }
                    Request::Focus(key, token) => {
                        if let Some(app) = self.by_key(key) {
                            if token.is_some() {
                                app.set_activation(token);
                            }
                            app.raise();
                        }
                        self.activate(key);
                    }
                    // 已在 `settle` 里处理。
                    Request::Recent(..)
                    | Request::LspProjectsExcluded(..)
                    | Request::PluginGrantsChanged(..)
                    | Request::RiskFeedLoaded(..)
                    | Request::RestartCodePlugin(..)
                    | Request::ProgramsInstalled(..)
                    | Request::Moved(..)
                    | Request::PluginMessage(..)
                    | Request::DragOver(..)
                    | Request::DropOn(..) => {}
                }
            }
        }
    }
}
