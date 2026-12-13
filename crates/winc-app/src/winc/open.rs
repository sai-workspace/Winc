//! 【窗口管理】【处理启动参数、文件定位和独立窗口创建】

use super::*;

impl Winc {
    /// 新启动的 `winc` 把 `targets` 交给了整个应用，按 [`Self::open_targets`] 打开。
    ///
    /// 正在退出时不收，新进程自己打开。
    pub(super) fn launched(
        &mut self,
        event_loop: &ActiveEventLoop,
        launch: crate::instance::Launch,
        answer: std::sync::mpsc::Sender<bool>,
    ) {
        // 答复发不出去：新进程等不及，已经自己打开了。
        if self.quitting.is_some() || answer.send(true).is_err() {
            let _ = answer.send(false);
            return;
        }
        if !launch.folders.is_empty() {
            self.add_folders(event_loop, &launch.folders, launch.token);
            return;
        }
        // 不带目标再次启动：macOS 上切到当前窗口，与点击程序坞图标相同；其他系统上新建窗口。
        let empty = launch.targets.is_empty() && launch.diffs.is_empty();
        if empty && !cfg!(target_os = "macos") {
            self.new_window(event_loop, None, launch.token, true);
            if let Some(app) = self.active_key().and_then(|key| self.by_key(key)) {
                app.raise();
            }
            return;
        }
        let crate::instance::Launch {
            targets,
            diffs,
            merges,
            token,
            wait,
            ..
        } = launch;
        let key = self.open_targets(event_loop, &targets, (&diffs, &merges), token);
        // 对方在等这些标签关闭：通道交给打开它们的窗口，没有窗口时随即丢弃。
        if let Some(app) = key.filter(|_| wait).and_then(|key| self.by_key(key)) {
            app.wait_for_tabs(&targets, answer);
        }
    }

    /// 把 `--add` 的目录 `folders` 加到当前窗口（最近使用的本机窗口，见 [`Self::local_window`]）。
    ///
    /// 当前窗口开着目录时都加为附加目录；没有开目录时用第一个目录打开项目、其余加入其中，当前
    /// 窗口不是空白窗口时为此新建窗口。远端窗口不接收本机目录。
    pub(super) fn add_folders(
        &mut self,
        event_loop: &ActiveEventLoop,
        folders: &[PathBuf],
        mut token: Option<String>,
    ) {
        // 新进程已检查过，这里只防住不合规的消息。
        let mut folders = folders.iter().filter(|path| {
            path.is_absolute() && !winc_backend::is_remote(path) && winc_backend::fs::is_dir(path)
        });
        let current = self.local_window();
        let app = |key| {
            self.windows
                .iter()
                .find(|slot| slot.key == key)
                .map(|slot| &slot.app)
        };
        let key = match current {
            Some(key) if app(key).is_some_and(|app| app.editor.root().is_some()) => Some(key),
            _ => {
                let Some(root) = folders.next() else {
                    return;
                };
                match current.filter(|&key| app(key).is_some_and(App::is_blank)) {
                    Some(key) => {
                        if let Some(app) = self.by_key(key) {
                            app.open_folder_now(root);
                        }
                        Some(key)
                    }
                    None => self.new_window(event_loop, Some(root.clone()), token.take(), true),
                }
            }
        };
        let Some(key) = key else {
            return;
        };
        self.activate(key);
        if let Some(app) = self.by_key(key) {
            app.set_activation(token);
            for folder in folders {
                app.add_folder(folder);
            }
            app.raise();
        }
    }

    /// 系统交来了要打开的 `targets`（拖到程序坞的图标上、文件管理器里的「打开方式」、`winc://`
    /// 链接），和之后启动的 `winc` 交来的一样按 [`Self::open_targets`] 打开。
    ///
    /// 正在退出时不理会。
    pub(super) fn opened(&mut self, event_loop: &ActiveEventLoop, targets: &[Target]) {
        if self.quitting.is_some() {
            return;
        }
        let targets = targets.iter().map(|target| Target {
            path: crate::instance::absolute(&target.path),
            ..target.clone()
        });
        self.open_targets(event_loop, &targets.collect::<Vec<_>>(), (&[], &[]), None);
    }

    /// 把 `targets` 和要比较的文件 `diffs` 开在合适的窗口里（窗口见 [`Self::window_for`]，要比较
    /// 的文件按右侧的文件选窗口），开始三路合并 `merges`（结果文件已在 `targets` 中），并把该窗口
    /// 切到前台。
    ///
    /// `token` 是新启动的 winc 交来的激活令牌（见 [`App::set_activation`]）。返回打开它们的窗口；
    /// 打开远端项目时返回 `None`。
    pub(super) fn open_targets(
        &mut self,
        event_loop: &ActiveEventLoop,
        targets: &[Target],
        (diffs, merges): (&[crate::cli::Diff], &[crate::cli::Merge]),
        mut token: Option<String>,
    ) -> Option<WindowKey> {
        if let Some(open) = crate::cli::remote_open(targets) {
            self.open_remote(event_loop, open, token);
            return None;
        }
        let rights = diffs.iter().map(|diff| Target::path(diff.right.clone()));
        let chosen: Vec<Target> = targets.iter().cloned().chain(rights).collect();
        let key = match self.window_for(&chosen) {
            Ok(key) => key,
            Err(folder) => {
                self.new_window(event_loop, folder, token.take(), true);
                self.active_key()?
            }
        };
        self.activate(key);
        if let Some(app) = self.by_key(key) {
            app.set_activation(token);
            app.open_files(targets);
            app.open_diffs(diffs);
            app.start_merges(merges);
        }
        Some(key)
    }

    /// 打开 `ssh://` 参数指定的远端项目 `open`：开着该目录的窗口、停在开始页上的空窗口或新建的
    /// 窗口在后台连接并打开它（见 [`App::open_remote`]）。远端的路径在界面线程上不查询。
    ///
    /// `token` 同 [`Self::open_targets`]。
    fn open_remote(
        &mut self,
        event_loop: &ActiveEventLoop,
        open: crate::cli::RemoteOpen,
        mut token: Option<String>,
    ) {
        let found = self.shared.window_with(&open.folder, None);
        let key = match found.or_else(|| self.blank_window()) {
            Some(key) => key,
            None => {
                self.new_window(event_loop, None, token.take(), true);
                let Some(key) = self.active_key() else {
                    return;
                };
                key
            }
        };
        self.activate(key);
        if let Some(app) = self.by_key(key) {
            app.set_activation(token);
            app.open_remote(open);
        }
    }

    /// 选出打开 `targets` 的窗口；返回 `Err(目录)` 时由调用方新建窗口，在其中打开该目录。
    ///
    /// - 有目录：开着它的窗口；没有时用停在开始页上的空窗口，在其中打开目录。
    /// - 只有本机的文件：开着其所在目录的窗口，其次是本机窗口（见 [`Self::local_window`]），
    ///   不打开文件所在的目录。设置了 `editor.openFilesInNewWindow` 时其次只考虑没有打开目录的
    ///   本机窗口。没有这样的窗口时返回 `Err(None)`。
    /// - 只有远端主机上的文件：开着其所在目录的窗口，其次是当前窗口。
    /// - 没有目标：当前窗口。
    fn window_for(&mut self, targets: &[Target]) -> Result<WindowKey, Option<PathBuf>> {
        use crate::app::workspace::project::{is_project, project_folders};
        // 项目文件与目录一样独占窗口，按其第一个目录查找窗口。
        let opens_folder = |path: &Path| winc_backend::fs::is_dir(path) || is_project(path);
        let folder = targets
            .iter()
            .find(|t| opens_folder(&t.path))
            .map(|t| t.path.clone());
        let file = targets
            .iter()
            .find(|t| !opens_folder(&t.path))
            .map(|t| t.path.clone());
        let root = |folder: &Path| match project_folders(folder) {
            Ok(project) if is_project(folder) => project.root,
            _ => folder.to_path_buf(),
        };
        // 本机的文件在远端主机的窗口中打开时，标题和文件树都指向远端，保存却写到本机。
        let local = file
            .as_deref()
            .filter(|file| !winc_backend::is_remote(file));
        if let (None, Some(file)) = (&folder, local) {
            let inside = self.shared.window_containing(file);
            let apart = self
                .windows
                .first()
                .is_some_and(|slot| slot.app.config.open_files_in_new_window == Some(true));
            let fallback = || match apart {
                true => self.recent_local(|app| app.editor.root().is_none()),
                false => self.local_window(),
            };
            return inside.or_else(fallback).ok_or(None);
        }
        let key = match (&folder, &file) {
            (Some(folder), _) => self.shared.window_with(&root(folder), None),
            (None, Some(file)) => {
                (self.shared.window_containing(file)).or(self.active_editor_key())
            }
            (None, None) => self.active_editor_key(),
        };
        if let Some(key) = key {
            return Ok(key);
        }
        let Some(key) = self.blank_window() else {
            return Err(folder);
        };
        if let (Some(folder), Some(app)) = (&folder, self.by_key(key)) {
            app.open_folder_now(folder);
        }
        Ok(key)
    }

    /// 本机的窗口（不是 [`App::is_remote_window`]），当前窗口优先，其次是最近成为当前窗口的；
    /// 没有时返回 `None`。
    fn local_window(&self) -> Option<WindowKey> {
        self.recent_local(|_| true)
    }

    /// 满足 `keep` 的本机窗口，当前窗口优先，其次是最近成为当前窗口的。没有时返回 `None`。
    fn recent_local(&self, keep: impl Fn(&App) -> bool) -> Option<WindowKey> {
        let active = self.active_key();
        let local = (self.windows.iter()).filter(|slot| {
            !slot.app.is_settings_window() && !slot.app.is_remote_window() && keep(&slot.app)
        });
        let recent = local.max_by_key(|slot| (Some(slot.key) == active, slot.active_at));
        recent.map(|slot| slot.key)
    }

    /// 什么都没开（见 [`App::is_blank`]）的窗口，当前窗口优先；没有时返回 `None`。
    fn blank_window(&self) -> Option<WindowKey> {
        let active = self.active_key();
        let blank = |slot: &&Slot| !slot.app.is_settings_window() && slot.app.is_blank();
        let blanks = self.windows.iter().filter(blank);
        blanks
            .min_by_key(|slot| Some(slot.key) != active)
            .map(|slot| slot.key)
    }

    /// 返回接收设置窗口所打开文件的主编辑窗口：优先取最近活跃且可见的编辑窗口，否则新建（或恢复隐藏窗口）。
    pub(super) fn editor_window_for_settings(
        &mut self,
        event_loop: &ActiveEventLoop,
    ) -> Option<WindowKey> {
        self.recent_editor_key(true)
            .or_else(|| self.new_window(event_loop, None, None, true))
    }

    /// 打开或聚焦全局单例的独立「设置」窗口；临时打开模式无法新建窗口时回退到当前窗口内浮层。
    pub(super) fn open_settings_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        target: SettingsTarget,
    ) -> Option<WindowKey> {
        if let Some(key) = self
            .windows
            .iter()
            .find(|slot| slot.app.is_settings_window() && !slot.app.window.hidden)
            .map(|slot| slot.key)
        {
            if let Some(app) = self.by_key(key) {
                app.open_settings_local(target);
                app.raise();
            }
            self.activate(key);
            return Some(key);
        }
        let Some(template) = self.template.clone() else {
            let key = self.active_key()?;
            if let Some(app) = self.by_key(key) {
                app.open_settings_local(target);
            }
            return Some(key);
        };
        let from = self.active_editor_key().or_else(|| self.active_key());
        let (config, fonts) = from
            .and_then(|key| {
                let slot = self.windows.iter().find(|s| s.key == key)?;
                Some((slot.app.config.clone(), Some(slot.app.fonts())))
            })
            .unwrap_or_default();
        let fonts = match fonts.map_or_else(|| FontSystem::new(&font_set(&config)), Ok) {
            Ok(fonts) => fonts,
            Err(e) => {
                eprintln!("winc: 无法初始化设置窗口渲染：{e}");
                return None;
            }
        };
        let (key, proxy) = self.reserve();
        let mut app = App::new(
            Editor::default(),
            proxy,
            Bench::off(),
            config,
            fonts,
            template.themes,
        );
        app.window.settings_only = true;
        app.store.config_path = template.config_path;
        winc_config::state_writer::flush();
        app.state = (template.state_path.as_deref())
            .map(State::load_from)
            .unwrap_or_default();
        app.store.state_path = template.state_path;
        app.backup.root = template.backup_root;
        self.add(key, app);
        self.activate(key);
        let app = self.by_key(key)?;
        app.open_settings_local(target);
        app.resumed(event_loop);
        app.raise();
        self.refresh_shared();
        Some(key)
    }

    /// 新建一个窗口；带 `folder` 时在里面打开它。
    ///
    /// 目录已经开在某个窗口里时切到那个窗口；关着的窗口（macOS 上关掉了最后一个窗口）先拿来用。
    /// 当前窗口处于全屏时，新窗口同样进入全屏。`cascade` 为真时新窗口相对当前窗口往右下错开，
    /// 否则用目录记下的大小和位置。`token` 同 [`Self::open_targets`]。
    pub(super) fn new_window(
        &mut self,
        event_loop: &ActiveEventLoop,
        folder: Option<PathBuf>,
        token: Option<String>,
        cascade: bool,
    ) -> Option<WindowKey> {
        let folder = folder.map(|f| winc_editor::given_path(&f));
        if let Some(key) = folder
            .as_ref()
            .and_then(|f| self.shared.window_with(f, None))
        {
            if let Some(app) = self.by_key(key) {
                app.set_activation(token);
                app.raise();
            }
            return Some(key);
        }
        let Some(template) = self.template.clone() else {
            if let Some(app) = self.active_key().and_then(|key| self.by_key(key)) {
                app.flash(winc_i18n::t!("cmd-one-off-no-new-window"));
            }
            return None;
        };
        // 当前窗口处于全屏时，新窗口同样进入全屏。
        let fullscreen = (self.windows.iter())
            .find(|slot| Some(slot.key) == self.active_key())
            .is_some_and(|slot| slot.app.is_fullscreen());
        // 关着的窗口在开始页上，拿来用，不再建一个。
        let hidden = self
            .windows
            .iter()
            .find(|s| s.app.window.hidden)
            .map(|s| s.key);
        if let Some(key) = hidden {
            if let Some(app) = self.by_key(key) {
                match &folder {
                    Some(folder) => app.open_folder_now(folder),
                    None => app.show_startup_view(),
                }
                app.set_activation(token);
                app.raise();
                if fullscreen {
                    app.enter_fullscreen();
                }
            }
            self.activate(key);
            self.refresh_shared();
            return Some(key);
        }

        // 配置用当前窗口的（和配置文件一样，各窗口之间已同步），最近列表重新读。
        let from = self.active_key().and_then(|key| {
            let slot = self.windows.iter().find(|s| s.key == key)?;
            let app = &slot.app;
            let from = app.cascade_from().filter(|_| cascade);
            Some((app.config.clone(), from, Some(app.fonts())))
        });
        let (config, cascade, fonts) = from.unwrap_or_default();
        // 同一进程中新开的窗口复用来源窗口的字体和字形缓存，两者配置相同，无需重新加载。
        let fonts = match fonts.map_or_else(|| FontSystem::new(&font_set(&config)), Ok) {
            Ok(fonts) => fonts,
            Err(e) => {
                eprintln!("winc: 无法初始化渲染：{e}");
                return None;
            }
        };
        let mut editor = Editor::default();
        editor.tab_width = config.tab_width.unwrap_or(editor.tab_width);
        let (key, proxy) = self.reserve();
        let mut app = App::new(editor, proxy, Bench::off(), config, fonts, template.themes);
        app.watch_git_output();
        app.store.config_path = template.config_path;
        // 新窗口从文件读状态：先等其他窗口提交的修改写完。
        winc_config::state_writer::flush();
        app.state = (template.state_path.as_deref())
            .map(State::load_from)
            .unwrap_or_default();
        app.vim_restore_history();
        app.git.commit.set_flat(!app.state.commit_tree);
        let sort = crate::app::CommitSort::from_key(&app.state.commit_sort);
        app.git.commit.set_sort(sort);
        app.restore_panel_width();
        app.editor.diff_unified = app.config.diff_inline == Some(true);
        (app.editor).set_align_columns(app.config.align_columns != Some(false));
        (app.editor).set_render_controls(app.render_control_characters());
        app.editor.diff_collapse = app.config.diff_collapse_unchanged != Some(false);
        app.editor.diff_indent_heuristic = app.config.diff_indent_heuristic != Some(false);
        app.apply_preview_state();
        app.store.state_path = template.state_path;
        app.backup.root = template.backup_root;
        app.opening.cascade = cascade;
        app.opening.fullscreen = fullscreen;
        self.add(key, app);
        self.activate(key);
        let app = self.by_key(key)?;
        match &folder {
            Some(folder) => app.open_folder_now(folder),
            None => app.show_startup_view(),
        }
        app.set_activation(token);
        app.resumed(event_loop);
        self.refresh_shared();
        Some(key)
    }
}
