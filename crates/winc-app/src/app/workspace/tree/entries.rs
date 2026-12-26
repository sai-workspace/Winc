//! 【文件树】【新建文件与目录】

use super::*;

impl App {
    /// 在文件树中插入一行用于输入名字，`folder` 为 `true` 时新建目录，否则新建文件。
    ///
    /// 该行插在目标目录子树的第一行，缩进比目标目录深一级；目标目录尚未展开时先展开。
    /// 没有打开目录时在状态栏提示。
    pub(in crate::app) fn start_new_entry(&mut self, folder: bool) {
        let kind = if folder {
            EntryKind::Dir
        } else {
            EntryKind::File
        };
        self.open_new_entry(kind, TextField::default(), None, None, None);
    }

    /// 在当前文件所在目录（焦点在文件树时为当前选中项所在目录）中新建文件。
    pub(in crate::app) fn start_new_file_in_current_folder(&mut self) {
        if self.editor.workspace.is_none() {
            self.flash(winc_i18n::t!("workspace-open-folder-first"));
            return;
        }
        let active = (self.focus != Focus::Tree)
            .then(|| self.active_tree_path())
            .flatten()
            .filter(|p| {
                self.editor
                    .workspace
                    .as_ref()
                    .is_some_and(|ws| ws.folder_of(p).is_some())
            });
        self.show_files();
        match active {
            Some(path) => {
                self.reveal_path_then(&path, path.parent().map(Path::to_path_buf));
                self.request_redraw();
            }
            None => self.start_new_entry(false),
        }
    }

    /// 在当前目录树所属的工作区根目录中新建文件。
    pub(in crate::app) fn start_new_file_in_root(&mut self) {
        let Some(ws) = self.editor.workspace.as_ref() else {
            self.flash(winc_i18n::t!("workspace-open-folder-first"));
            return;
        };
        let root = ws
            .current_path()
            .and_then(|p| ws.folder_of(p))
            .or_else(|| self.active_tree_path().and_then(|p| ws.folder_of(&p)))
            .unwrap_or(ws.root.as_path())
            .to_path_buf();
        self.show_files();
        self.open_new_entry(
            EntryKind::File,
            TextField::default(),
            None,
            None,
            Some(root),
        );
    }

    /// 与新建文件相同，插入一行用于输入名字，新文件的内容为 `contents`（粘贴的文本或图片）。
    ///
    /// 输入框中填好建议的名字 `name`，并选中扩展名之前的部分，直接键入即替换主名；
    /// 按 `↩` 用该名字新建。
    pub(in crate::app) fn start_pasted_entry(&mut self, name: String, contents: Vec<u8>) {
        self.open_new_entry(
            EntryKind::File,
            name_field(&name),
            Some(contents),
            None,
            None,
        );
    }

    /// 把未命名的文档 `id` 的标签拖到文件树中的目录 `dir` 上：与新建文件相同，在 `dir` 中插入一行
    /// 用于输入名字，填好另存时默认的名字（见 [`App::save_name`]）并选中主名；按 `↩` 在该目录中
    /// 新建文件，文档保存到其中。
    pub(in crate::app) fn start_save_entry(&mut self, id: DocumentId, dir: PathBuf) {
        let name = self.save_name(id);
        self.open_new_entry(
            EntryKind::File,
            name_field(&name),
            None,
            Some((id, dir)),
            None,
        );
    }

    /// 插入输入名字的那一行：新建 `kind`，输入框为 `field`，新文件的内容为 `contents`；`save` 为
    /// （另存的文档，所在的目录），`explicit_dir` 为指定目录，都没有时在选中行所在目录中新建。
    pub(super) fn open_new_entry(
        &mut self,
        kind: EntryKind,
        field: TextField,
        contents: Option<Vec<u8>>,
        save: Option<(DocumentId, PathBuf)>,
        explicit_dir: Option<PathBuf>,
    ) {
        self.bars.goto_input = None;
        let Some(ws) = self.editor.workspace.as_mut() else {
            self.flash(winc_i18n::t!("workspace-open-folder-first"));
            return;
        };

        let (save, dir) = match save {
            Some((id, dir)) => (Some(id), dir),
            None => (None, explicit_dir.unwrap_or_else(|| ws.target_dir())),
        };
        let at = (dir != ws.root).then(|| ws.row_of(&dir)).flatten();
        // 目标目录被排除或过滤掉时在文件树中没有行，输入行无处插入。
        if at.is_none() && dir != ws.root {
            self.flash(winc_i18n::t!("workspace-tree-folder-hidden"));
            return;
        }

        // 目标目录还处于收起状态时先展开：走带动画的路径，使输入行随子行一起露出。
        if let Some(at) = at.filter(|&at| !ws.rows()[at].expanded) {
            self.set_dir_expanded(at, Some(true));
        }

        self.panels.tree.scroll_x = 0.0;
        self.panels.name_input = Some(NameInput {
            dir,
            kind,
            field,
            error: None,
            rename: None,
            contents,
            save,
        });
        self.set_focus(Focus::Prompt);
        self.ime.field_preedit.clear();
        if let Some((index, depth)) = self.name_input_row() {
            self.scroll_tree_to_slot(index, depth, false);
        }
        self.relayout();
        self.request_redraw();
    }

    /// 关闭文件树中输入名字的那一行，不新建也不改名。
    pub(in crate::app) fn close_name_input(&mut self) {
        self.panels.name_input = None;
        self.ime.field_preedit.clear();
        // 焦点不能留在已经不存在的输入框上；跳转条同样使用 `Focus::Prompt`，
        // 跳转条打开时保持焦点不变。
        if self.focus == Focus::Prompt && self.bars.goto_input.is_none() {
            self.set_focus(Focus::Tree);
        }
        self.relayout();
        self.request_redraw();
    }

    /// 焦点是否仍在名字输入框或文件树上。
    ///
    /// 名字在后台提交完成时按它判断：焦点已移到别处则保持不变。
    pub(in crate::app) fn name_input_holds_focus(&self) -> bool {
        matches!(self.focus, Focus::Prompt | Focus::Tree)
    }

    /// 在后台提交的名字完成时能否移动焦点或恢复输入行：焦点没有移到别处，也没有开始新的输入。
    pub(in crate::app) fn name_input_resumable(&self) -> bool {
        self.name_input_holds_focus()
            && self.panels.name_input.is_none()
            && self.bars.goto_input.is_none()
    }

    /// 其他输入部件要获得焦点时调用（跳转条、查找条、快速打开、搜索面板、设置）。
    ///
    /// 文件树中正在输入的名字与点击其他位置时一样先提交；提交失败（名字不合法）则放弃。
    /// 跳转条与名字输入共用 `Focus::Prompt`，按键只会输入到其中一个里，因此两者不能同时打开。
    pub(in crate::app) fn finish_name_input(&mut self) {
        if self.panels.name_input.is_some() {
            self.submit_name_input();
        }
        if self.panels.name_input.is_some() {
            self.close_name_input();
        }
    }

    /// 返回文件树中输入名字那一行在窗口中的矩形；不在可见范围内时返回 `None`。
    pub(in crate::app) fn name_input_rect(&self) -> Option<Rect> {
        let (index, _) = self.name_input_row()?;
        let tree = self.layout.tree;
        let scroll = winc_layout::drawn_scroll(self.panels.tree.scroll);
        let y = tree.y + index as f32 * TREE_ROW - scroll;
        let rect = Rect::new(tree.x, y, tree.w, TREE_ROW);
        (rect.bottom() > tree.y && rect.y < tree.bottom()).then_some(rect)
    }

    /// 提交输入的名字（新建或改名）。
    ///
    /// 失败时输入行保留，原因显示在名字右边。
    pub(in crate::app) fn submit_name_input(&mut self) {
        let Some(entry) = self.panels.name_input.take() else {
            return;
        };
        if entry.rename.is_some() {
            self.submit_rename(entry);
            return;
        }
        let input = entry.field.text().to_owned();

        if input.trim().is_empty() {
            self.close_name_input();
            return;
        }

        let Some(root) = self.folder_root(&entry.dir) else {
            self.flash(winc_i18n::t!("workspace-open-folder-first"));
            self.relayout();
            self.request_redraw();
            return;
        };
        let (dir, name, contents) = (entry.dir.clone(), input.clone(), entry.contents.clone());
        let kind = match contents {
            Some(_) => EntryKind::File,
            None => entry.kind,
        };
        let saves = entry.save.is_some();
        let create = move || {
            let contents = contents.as_deref().unwrap_or(&[]);
            let path = winc_editor::create_at(&root, &dir, &name, kind, contents)?;
            // 远端的文件由后台的保存写入文档的内容，保存之前要核对文件的信息并取得适用的设置。
            let (found, config) = match saves && winc_backend::is_remote(&path) {
                true => (
                    winc_backend::fs::metadata(&path).ok(),
                    editorconfig::lookup(&path),
                ),
                false => Default::default(),
            };
            Ok((path, found, config))
        };
        let at = entry.dir.clone();
        self.file_work(&at, create, move |app, created| {
            app.entry_created(entry, &input, created);
        });
    }

    /// 新建完成：成功时更新文件树并打开新建的文件，失败时恢复输入行并显示原因。
    pub(in crate::app) fn entry_created(
        &mut self,
        mut entry: NameInput,
        input: &str,
        created: std::io::Result<(PathBuf, Option<winc_backend::fs::Metadata>, FileConfig)>,
    ) {
        match created {
            Ok((path, found, config)) => {
                if let Some(ws) = &mut self.editor.workspace {
                    ws.created(&path);
                    if let Some(index) = ws.selected {
                        self.scroll_tree_to(index, false);
                    }
                }

                // 提交期间焦点已移到别处时保持不变。
                if self.name_input_resumable() {
                    let focus = if entry.kind == EntryKind::Dir {
                        Focus::Tree
                    } else {
                        Focus::Editor
                    };
                    self.set_focus(focus);
                }

                // 打开文件会移走焦点，使另一个尚未输入完的名字提前提交。
                let activate = self.panels.name_input.is_none() && self.bars.goto_input.is_none();
                if let Some(id) = entry.save {
                    // 新建的空文件由文档的内容写入：新建时已确认名字没有被占用。
                    let saved = match winc_backend::is_remote(&path) {
                        true => self.save_to_remote(id, path.clone(), found.as_ref(), config),
                        false => self.save_document(id, Some(path.clone())),
                    };
                    if saved
                        && activate
                        && let Some(index) = self.editor.index_of(id)
                    {
                        self.activate_tab(index);
                    }
                } else if activate && entry.kind == EntryKind::File {
                    self.open_path(&path);
                }

                // 一次可能创建多级目录（例如 `a/b/c.rs`），文件表从新建的最上一级开始更新。
                let top = input
                    .trim()
                    .trim_matches('/')
                    .split('/')
                    .next()
                    .map(|first| entry.dir.join(first));
                self.picker_touched(top.into_iter().collect());
            }
            // 焦点已移到别处：放弃这次输入，只提示原因。
            Err(e) if !self.name_input_resumable() => self.flash(e.to_string()),
            Err(e) => {
                entry.error = Some(e.to_string());
                self.panels.name_input = Some(entry);
                self.set_focus(Focus::Prompt);
            }
        }

        self.relayout();
        self.request_redraw();
    }

    /// 在工具栏的「⋯」下方弹出系统菜单，列出收起的工具。
    pub(in crate::app) fn open_tree_tools_menu(&mut self) {
        let Some(more) = self.hits.tree_more else {
            return;
        };
        self.open_button_menu(
            crate::app::input::context_menu::MenuButton::TreeMore,
            crate::app::input::context_menu::MenuTarget::TreeTools,
            crate::app::input::context_menu::menu_below(more),
        );
    }

    /// 执行文件树工具栏上的工具 `tool`。
    pub(in crate::app) fn run_tree_tool(&mut self, tool: TreeTool) {
        match tool {
            TreeTool::NewFile => self.start_new_entry(false),
            TreeTool::NewFolder => self.start_new_entry(true),
            TreeTool::Refresh => {
                self.rescan_tree(|_| {});
                self.picker_invalidate();
            }
            TreeTool::CollapseAll => {
                if let Some(ws) = &mut self.editor.workspace {
                    ws.collapse_all();
                    self.panels.tree.motion = None;
                    self.panels.tree.scroll = 0.0;
                    self.panels.tree.scroll_x = 0.0;
                }
            }
            TreeTool::Locate => self.locate_active_in_tree(),
        }

        self.request_redraw();
    }
}
