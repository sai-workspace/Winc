//! 侧栏的显示与隐藏、文件树的展开、滚动与定位，以及在文件树中新建文件和目录。
//!
//! 拖动项目见 `tree_drag.rs`，工具栏按钮的收起动画见 `tool_fold.rs`；滚动时固定在顶部的各级目录
//! 由 [`StickyRow`] 描述。

mod entries;
mod rows;

use winc_editor::editorconfig::{self, FileConfig};
use winc_editor::{EXPAND_DIRS, Workspace};
use winc_i18n::t;

use super::*;
use winc_layout::tree_row_slot;

/// 文件树中正在输入名字的那一行：新建文件或目录，或给已有的项改名。
pub struct NameInput {
    /// 新建时所在的目录。
    pub dir: PathBuf,
    /// 新建的是文件还是目录。
    pub kind: EntryKind,
    /// 名字输入框。
    pub field: TextField,
    /// 上一次提交失败的原因，显示在名字右边。
    pub error: Option<String>,
    /// 改名时为（原路径，该项是目录时是否已展开）；新建时为 `None`。
    pub rename: Option<(PathBuf, bool)>,
    /// 把文本或图片粘贴为新文件时要写入的内容；新建空文件、目录或改名时为 `None`。
    pub contents: Option<Vec<u8>>,
    /// 把标签拖到文件树上另存的未命名文档：新建成功后文档保存到新文件，不另开标签；其余情况为
    /// `None`。
    pub save: Option<DocumentId>,
}

/// 返回文件树的最大滚动位置（逻辑像素）。
///
/// 末尾多留一行：滚到底时最后一行下方还有一行高度的空白。内容不足一屏时为负数。
pub(crate) fn tree_max_scroll(tree: Rect, rows: usize) -> f32 {
    (rows as f32 + 1.0) * TREE_ROW - tree.h
}

/// 滚动时固定在文件树顶部的目录层数上限（层，取自调参）。
///
/// 实际层数还受 `App::tree_sticky_max` 限制：不超过文件树高度的 40%，避免固定行占去过多的显示空间。
const STICKY_MAX: usize = 7;

/// 固定在文件树顶部的一个目录。
///
/// 往下滚动时，顶部固定的各行是当前可见文件所在的各级目录；单击即可收起该目录，无需滚动回去查找。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StickyRow {
    /// 目录在文件树条目中的序号（从 0 起）。
    pub index: usize,
    /// 嵌套层级（从 0 起）。
    ///
    /// 未被向上推时，该层就是固定区域中从上数的第几行（从 0 起）。
    pub level: usize,
    /// 绘制位置。
    ///
    /// 该目录的最后几行即将滚出可见区域时，该目录会被下面的行向上推，可能有一部分
    /// 落在文件树之外。
    pub rect: Rect,
}

/// 文件树中某个纵坐标对应的槽位内容。
enum TreeSlot {
    /// 文件树条目，参数为条目序号（从 0 起）。
    Entry(usize),
    /// 新建时插进来输入名字的那一行。
    Inserted,
    /// 收起动画里正在收回的子行。
    Removed,
    /// 没有内容（空白）。
    Empty,
}

/// 侧栏的显示动画：从露出比例 `from` 开始，朝 `Sidebar::visible` 对应的一端过渡。
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct SidebarMotion {
    /// 起始的露出比例：0 为隐藏，1 为完全展开。
    pub(in crate::app) from: f32,
    /// 动画的时钟。
    pub(in crate::app) clock: Clock,
}

/// 目录展开或收起的动画：子行从父行下方逐渐露出（或逐渐收回），下方的行随之移动，
/// 父行的箭头同时转向。
#[derive(Debug, Clone)]
pub struct TreeMotion {
    /// 展开或收起的目录是文件树的第几个条目（从 0 起）。
    ///
    /// 该目录之前的行不受影响，序号不变。
    pub parent: usize,
    /// 子行（连同展开着的子目录里的行）的行数。
    pub count: usize,
    /// 是否为展开；`false` 表示收起。
    pub expanding: bool,
    /// 收起时移除的子行，动画期间仍然绘制。
    ///
    /// 展开时为空，子行已经在文件树里。
    pub removed: Vec<Entry>,
    /// 动画的时钟。
    pub(in crate::app) clock: Clock,
}

impl TreeMotion {
    /// 返回子行已露出的比例：0 表示完全收起，1 表示完全展开。
    pub fn reveal(&self) -> f32 {
        let eased = self.clock.progress();
        if self.expanding { eased } else { 1.0 - eased }
    }

    /// 返回子行在绘制时占用的槽位范围 `[起, 止)`，按展开后的样子计数；收起时包括正在收回的行。
    pub fn block(&self) -> (usize, usize) {
        (self.parent + 1, self.parent + 1 + self.count)
    }

    /// 返回尚未显示的子行所占的高度（逻辑像素）：其下方的行向上收起相应高度。
    pub fn hidden(&self) -> f32 {
        (1.0 - self.reveal()) * self.count as f32 * TREE_ROW
    }
}

impl App {
    /// 返回侧栏露出的比例：0 为隐藏，1 为完全展开，动画中介于两者之间。
    pub(in crate::app) fn sidebar_shown(&self) -> f32 {
        let target = if self.panels.sidebar.visible {
            1.0
        } else {
            0.0
        };
        let Some(motion) = self.panels.sidebar.motion else {
            return target;
        };
        motion.clock.between(motion.from, target)
    }

    /// 侧栏是否处于显示状态（动画的目标状态）。
    pub(crate) fn sidebar_open(&self) -> bool {
        if self.agent_workspace_mode() {
            return self.layout.agent_navigation.w > 0.0;
        }
        self.panels.sidebar.visible
    }

    /// 带动画地显示或隐藏侧栏。
    ///
    /// 动画中途反向时从当前位置继续。
    pub(in crate::app) fn set_sidebar(&mut self, visible: bool) {
        if self.agent_workspace_mode() {
            self.set_agent_tools(visible);
            return;
        }
        if visible == self.panels.sidebar.visible {
            return;
        }

        if !visible {
            self.blur_sidebar_page();
        }
        let from = self.sidebar_shown();
        self.panels.sidebar.visible = visible;
        self.panels.sidebar.motion = self
            .clock(SIDEBAR_ANIMATION)
            .map(|clock| SidebarMotion { from, clock });
        self.relayout();
        self.request_redraw();
    }

    /// 窗口建好时按现场恢复侧栏的开关：启动时恢复的目录在窗口创建之前打开。
    ///
    /// 侧栏直接到位，没有收起动画。
    pub(in crate::app) fn restore_sidebar_for_window(&mut self) {
        let Some(session) = self.current_session() else {
            return;
        };
        let sections = session.sections.clone();
        let (hidden, outline_open) = (session.sidebar_hidden, session.outline_open);
        if hidden {
            self.panels.sidebar.visible = false;
            self.panels.sidebar.motion = None;
        }
        self.panels.outline.restore(outline_open);
        self.panels.sections.restore(&sections);
    }

    /// 焦点是否在侧栏里（文件树、搜索面板、提交视图或插件的侧栏页面）。
    pub(in crate::app) fn focus_in_sidebar(&self) -> bool {
        matches!(
            self.focus,
            Focus::Tree
                | Focus::TreeFilter
                | Focus::GlobalQuery
                | Focus::GlobalReplace
                | Focus::GlobalInclude
                | Focus::GlobalExclude
                | Focus::Results
                | Focus::CommitMessage
                | Focus::CommitList
                | Focus::SidebarPage
                | Focus::SectionPage(_)
        ) || (self.focus == Focus::Outline && !self.outline_docked())
            || (self.focus == Focus::PageField
                && self.keyboard_page().is_some_and(|doc| {
                    let home = self.page_home_focus(doc);
                    matches!(home, Focus::SidebarPage | Focus::SectionPage(_))
                }))
    }

    /// 展开或收起文件树里第 `index` 行的目录，带动画。
    ///
    /// `expand` 为 `None` 时切换。
    pub(in crate::app) fn set_dir_expanded(&mut self, index: usize, expand: Option<bool>) {
        let Some(ws) = &mut self.editor.workspace else {
            return;
        };
        let Some(entry) = ws.rows().get(index) else {
            return;
        };
        let expanding = expand.unwrap_or(!entry.expanded);

        if entry.kind != EntryKind::Dir || entry.expanded == expanding {
            return;
        }
        // 还没有读过的目录先在后台读好再展开：它可能很大，或在很慢的磁盘上。
        if let Some(fetch) = ws.fetch_to_expand(index, false).filter(|_| expanding) {
            let path = entry.path.clone();
            return self.fetch_dirs_then(fetch, move |app, _| {
                if let Some(row) = app.collapsed_row(&path) {
                    app.change_dir(row, true, |ws| ws.toggle(row));
                }
            });
        }
        self.change_dir(index, expanding, |ws| ws.toggle(index));
    }

    /// 返回文件树中收起着的目录 `path` 所在的行；它已展开、已不在树中时返回 `None`。
    fn collapsed_row(&self, path: &Path) -> Option<usize> {
        let ws = self.editor.workspace.as_ref()?;
        let row = ws.row_of(path)?;
        let entry = &ws.rows()[row];
        (entry.path == path && entry.kind == EntryKind::Dir && !entry.expanded).then_some(row)
    }

    /// 递归展开或收起文件树里第 `index` 行的目录（`⌥` 单击），带动画：收起的目录展开到底，展开
    /// 的目录连同各级子目录一起收起。目录太多只展开了一部分时提示。
    pub(in crate::app) fn toggle_dir_recursively(&mut self, index: usize) {
        let Some(entry) = self
            .editor
            .workspace
            .as_ref()
            .and_then(|w| w.rows().get(index))
        else {
            return;
        };
        if entry.kind != EntryKind::Dir {
            return;
        }
        if entry.expanded {
            return self.change_dir(index, false, |ws| ws.collapse_recursively(index));
        }
        // 各级目录在后台找出并读好再展开：要遍历磁盘。
        let path = entry.path.clone();
        let workspace = self.editor.workspace.as_ref();
        let Some(fetch) = workspace.and_then(|ws| ws.fetch_to_expand(index, true)) else {
            return;
        };
        self.fetch_dirs_then(fetch, move |app, expansion| {
            let Some(row) = app.collapsed_row(&path) else {
                return;
            };
            app.change_dir(row, true, |ws| ws.expand_dirs(row, expansion.dirs));
            if expansion.limited {
                app.flash(t!("workspace-tree-expand-limit", count = EXPAND_DIRS));
            }
        });
    }

    /// 用 `change` 展开（`expanding` 为真）或收起第 `index` 行的目录，播放子行露出或收起的动画。
    fn change_dir(&mut self, index: usize, expanding: bool, change: impl FnOnce(&mut Workspace)) {
        let Some(ws) = &mut self.editor.workspace else {
            return;
        };
        let Some(entry) = ws.rows().get(index) else {
            return;
        };

        // 收起前先保存子行：`index + 1..entry.end` 是它展开后的全部子孙。
        let removed: Vec<Entry> = if expanding {
            Vec::new()
        } else {
            ws.rows()[index + 1..entry.end].to_vec()
        };
        change(ws);
        // 动画只覆盖这个目录的子行。过滤或合并目录时，整棵树的行数变化可能还包括其他行。
        let count = if expanding {
            ws.rows().get(index).map_or(0, |row| row.end - index - 1)
        } else {
            removed.len()
        };

        self.panels.tree.motion = self.clock(TREE_ANIMATION).map(|clock| TreeMotion {
            parent: index,
            count,
            expanding,
            removed,
            clock,
        });
        // 展开或收起的可能是链接目录：它们各自监视。
        self.watch_extra_folders();
        self.request_redraw();
    }

    /// 让文件树和提交视图的改动列表按设置合并或逐级显示连续的单子目录。
    pub(in crate::app) fn apply_compact_folders(&mut self) {
        let compact = self.config.compact_folders != Some(false);
        if let Some(ws) = &mut self.editor.workspace {
            ws.set_compact(compact);
        }
        self.git.commit.set_compact(compact);
        self.request_redraw();
    }

    /// 让文件树按当前视图状态显示或隐藏以 `.` 开头的隐藏文件与目录。
    pub(in crate::app) fn apply_hidden_files(&mut self) {
        let hide = self.state.hide_hidden_files;
        if let Some(ws) = &mut self.editor.workspace {
            ws.set_hide_hidden(hide);
        }
        self.panels.tree.motion = None;
        self.clamp_tree_scroll();
        self.request_redraw();
    }

    /// 切换文件树是否显示以 `.` 开头的隐藏文件与目录（仅视图层，不修改 `files.exclude`）。
    pub(in crate::app) fn toggle_hidden_files(&mut self) {
        let next = !self.state.hide_hidden_files;
        self.update_state(move |state| state.hide_hidden_files = next);
        self.apply_hidden_files();
    }

    /// 文件树按设置（`tree.showDetails`）读出各文件的大小和修改时间；开始显示时在后台重读已缓存
    /// 的目录补齐。
    pub(in crate::app) fn apply_tree_details(&mut self) {
        let details = self.tree_details();
        let Some(ws) = &mut self.editor.workspace else {
            return;
        };
        if ws.set_details(details) {
            self.rescan_tree(|_| {});
        }
    }

    /// 鼠标停在文件上时是否显示它的大小和修改时间（`tree.showDetails`）。
    pub(crate) fn tree_details(&self) -> bool {
        self.config.tree_show_details == Some(true)
    }

    /// 文件树第 `index` 行的文件的详情：大小和修改时间（本机时区，精确到分钟），读不到的一项
    /// 不写；不显示详情、这一行是目录或两项都读不到时返回 `None`。
    pub(crate) fn tree_details_of(&self, index: usize) -> Option<String> {
        let ws = self
            .editor
            .workspace
            .as_ref()
            .filter(|_| self.tree_details())?;
        let entry = ws.rows().get(index).filter(|e| e.kind == EntryKind::File)?;
        let size = entry.size.map(winc_preview::image::size_label);
        let time = entry.modified.map(|at| {
            let (y, mo, d, h, mi, _) = crate::system::local_time_at(at.secs);
            format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}")
        });
        match (size, time) {
            (Some(size), Some(time)) => {
                Some(t!("workspace-tip-file-details", size = size, time = time))
            }
            (Some(only), None) | (None, Some(only)) => Some(only),
            (None, None) => None,
        }
    }

    /// 让文件树按设置排序（`tree.sortOrder`）；需要补齐修改时间时在后台重读已缓存的目录。
    pub(in crate::app) fn apply_tree_sort_order(&mut self) {
        let order = self.config.tree_sort_order.unwrap_or_default();
        let Some(ws) = &mut self.editor.workspace else {
            return;
        };
        if ws.sort_order() == order {
            return;
        }
        let needs_rescan = ws.set_sort_order(order);
        if needs_rescan {
            self.rescan_tree(|_| {});
        }
        self.panels.tree.motion = None;
        self.clamp_tree_scroll();
        self.request_redraw();
    }

    /// 返回第 `index` 行里横坐标 `x` 处合并显示的目录；不在其中时返回 `None`。
    pub(in crate::app) fn tree_segment_at(&self, index: usize, x: f32) -> Option<PathBuf> {
        self.hits
            .tree_segments
            .iter()
            .find(|(row, left, right, _)| *row == index && (*left..*right).contains(&x))
            .map(|(.., path)| path.clone())
    }

    /// 按鼠标现在的位置更新悬停的合并目录；同一行内换到另一级时悬停目标不变，要在这里请求重画。
    pub(in crate::app) fn track_tree_segment(&mut self) {
        if self.hits.tree_segments.is_empty() && self.panels.tree.hover_segment.is_none() {
            return;
        }
        let (x, y) = self.pointer.mouse;
        let segment = matches!(self.hover_at(x, y), Hover::TreeRow(_))
            .then(|| self.tree_row_at(y))
            .flatten()
            .and_then(|row| self.tree_segment_at(row, x));
        if segment != self.panels.tree.hover_segment {
            self.panels.tree.hover_segment = segment;
            self.request_redraw();
        }
    }

    /// 通过命令或顶栏按钮切换侧栏的显示。
    ///
    /// 显示或隐藏时保留终端及其输入框的焦点。其他情况下，显示时焦点交给当前侧栏视图，
    /// 隐藏时焦点回到编辑区。
    pub(in crate::app) fn toggle_sidebar(&mut self) {
        if self.agent_workspace_mode() {
            self.set_agent_navigation(!self.sidebar_open());
            return;
        }
        self.set_sidebar(!self.panels.sidebar.visible);
        self.remember_session();
        if self.focus.in_terminal() {
            return;
        }
        let focus = match (self.panels.sidebar.visible, self.panels.sidebar.view) {
            (true, SidebarView::Files) => Focus::Tree,
            (true, SidebarView::Search) => Focus::GlobalQuery,
            (true, SidebarView::Commit) => self.commit_view_focus(),
            (true, SidebarView::Agent) => Focus::Agent(crate::app::AgentFocus::Panel),
            (true, SidebarView::Plugin(_)) => Focus::SidebarPage,
            (false, _) => Focus::Editor,
        };
        self.set_focus(focus);
    }

    /// 切换、打开文件时是否在文件树中定位该文件（`tree.autoReveal`，默认是）。
    pub(in crate::app) fn auto_reveal(&self) -> bool {
        self.config.tree_auto_reveal != Some(false)
    }

    /// 按设置（[`App::auto_reveal`]）在文件树中定位当前文件；关闭时文件树保持不动。
    pub(in crate::app) fn auto_reveal_active(&mut self) {
        if self.auto_reveal() {
            self.reveal_active();
        }
    }

    /// 恢复标签之后按设置（[`App::auto_reveal`]）在文件树中展开并选中当前文件，不滚动：此时
    /// 文件树可能尚未排版。
    pub(crate) fn reveal_restored(&mut self) {
        if !self.auto_reveal() {
            return;
        }
        let current = self.editor.active().and_then(|doc| doc.path.clone());
        if let (Some(file), Some(workspace)) = (current, &mut self.editor.workspace) {
            workspace.reveal(&file);
        }
    }

    /// 显示文件树并在其中定位当前文件（工具栏「定位当前文件」和同名命令），不受
    /// [`App::auto_reveal`] 影响。未打开文件、未打开目录或当前文件不在打开的目录中时，在状态栏
    /// 说明原因，文件树保持不动。
    pub(in crate::app) fn locate_active_in_tree(&mut self) {
        let Some(path) = self.active_tree_path() else {
            self.flash(winc_i18n::t!("workspace-no-open-file"));
            return;
        };
        let Some(workspace) = &self.editor.workspace else {
            self.flash(winc_i18n::t!("workspace-sidebar-no-folder"));
            return;
        };
        if workspace.folder_of(&path).is_none() {
            self.flash(winc_i18n::t!("workspace-file-outside-folders"));
            return;
        }
        self.show_files();
        self.reveal_path(&path);
    }

    /// 当前标签在文件树中对应的路径：打开时选用的写法（[`Document::opened_path`]）仍在打开的
    /// 目录中且指向该文档时使用该写法，否则使用文档路径；差异标签使用对应的磁盘文件
    /// （[`DiffView::disk_path`]），文件页面使用所示的文件。都没有时返回 `None`。
    ///
    /// [`Document::opened_path`]: winc_editor::Document::opened_path
    /// [`DiffView::disk_path`]: winc_editor::diff_view::DiffView::disk_path
    fn active_tree_path(&self) -> Option<PathBuf> {
        let doc = self.editor.active()?;
        if let Some(path) = doc.opened_path.as_deref()
            && let Some(ws) = &self.editor.workspace
            && ws.folder_of(path).is_some()
            && doc.path.as_ref() == Some(&self.editor.document_path(path))
        {
            return Some(path.to_path_buf());
        }
        let disk = || doc.diff.as_deref().and_then(|view| view.disk_path());
        let page = || self.plugin_page_file(doc.id);
        doc.path
            .as_deref()
            .or_else(disk)
            .or_else(page)
            .map(Path::to_path_buf)
    }

    /// 在文件树里展开并选中当前文件。
    ///
    /// 差异标签自身没有路径，取其对应的磁盘文件（[`DiffView::disk_path`]）；没有对应的磁盘
    /// 文件时保持原有的选中。
    ///
    /// [`DiffView::disk_path`]: winc_editor::diff_view::DiffView::disk_path
    pub(super) fn reveal_active(&mut self) {
        if let Some(path) = self.active_tree_path() {
            self.reveal_path(&path);
        }
    }

    /// 在文件树里展开并选中 `path`，滚到能看见的地方。
    ///
    /// 它的上级目录里有还没有读过的时先在后台读好；期间又定位了别的路径时不再定位它。
    pub(in crate::app) fn reveal_path(&mut self, path: &Path) {
        self.reveal_path_then(path, None);
    }

    /// 同 [`Self::reveal_path`]，选中之后在目录 `new_file` 中新建文件。
    fn reveal_path_then(&mut self, path: &Path, new_file: Option<PathBuf>) {
        let reveal = self.next_reveal();
        if let Some(dir) = new_file {
            self.new_file_once_revealed(dir);
        }
        let workspace = self.editor.workspace.as_ref();
        match workspace.and_then(|ws| ws.fetch_to_reveal(path)) {
            Some(fetch) => {
                let path = path.to_path_buf();
                self.fetch_dirs_then(fetch, move |app, _| {
                    if app.is_latest_reveal(reveal) {
                        app.reveal_now(&path);
                    }
                });
            }
            None => self.reveal_now(path),
        }
    }

    /// 在文件树里展开并选中 `path`，滚到能看见的地方；所在的目录还要等后台读时读好后再滚。
    fn reveal_now(&mut self, path: &Path) {
        let Some(ws) = &mut self.editor.workspace else {
            return;
        };
        ws.reveal(path);
        let waiting = ws.awaits_reveal();
        if waiting {
            self.scroll_once_revealed();
        }
        self.scroll_to_selected_row();
        if !waiting {
            self.start_revealed_new_file();
        }
    }

    /// 定位完成后插入 [`Self::reveal_path_then`] 要求的新建文件的输入行。等待期间焦点已离开
    /// 文件树时不插入。
    pub(in crate::app) fn start_revealed_new_file(&mut self) {
        let dir = self.take_revealed_new_file();
        if dir.is_some() && self.focus == Focus::Tree {
            self.open_new_entry(EntryKind::File, TextField::default(), None, None, dir);
        }
    }

    /// 把文件树滚到能看见选中的那一行，横向也是；没有选中时不动。
    pub(in crate::app) fn scroll_to_selected_row(&mut self) {
        let Some(ws) = &self.editor.workspace else {
            return;
        };
        let depth = ws.selected.map(|index| ws.rows()[index].depth);

        // 侧栏显示搜索时文件树不在屏幕上，只展开、选中，切回文件树时再滚动到该处。
        if self.panels.sidebar.view == SidebarView::Search {
            return;
        }

        if let Some(index) = ws.selected {
            self.scroll_tree_to(index, true);
        }

        // 被展开的行可能在很深的层级，横向也滚动到能看到它的位置。
        if let Some(depth) = depth {
            self.reveal_tree_column(depth);
        }
    }

    /// 横向滚动到能看见第 `depth` 级缩进，右边至少留出 40 逻辑像素（取自调参）用于显示名字。
    fn reveal_tree_column(&mut self, depth: usize) {
        let tree = self.layout.tree;
        let indent = depth as f32 * TREE_INDENT;

        if indent < self.panels.tree.scroll_x {
            self.panels.tree.scroll_x = indent;
        } else if indent + TREE_ROW > self.panels.tree.scroll_x + tree.w - 40.0 {
            self.panels.tree.scroll_x = indent + TREE_ROW - tree.w + 40.0;
        }

        self.panels.tree.scroll_x = self.panels.tree.scroll_x.max(0.0);
    }

    /// 行数变化之后（刷新、删除、切回文件树）把纵向滚动位置限制回有效范围。
    ///
    /// 绘制时也会限制（那里还要计入动画）；这里先限制一次，使下一帧绘制之前的点击和悬停
    /// 按正确的行计算。
    pub(in crate::app) fn clamp_tree_scroll(&mut self) {
        let rows = self.editor.workspace.as_ref().map_or(0, |w| w.rows().len());
        self.panels.tree.scroll = self
            .panels
            .tree
            .scroll
            .clamp(0.0, self.tree_max_scroll(rows));
    }

    /// 与自由函数 [`tree_max_scroll`] 相同，但结果不小于 0。
    pub(super) fn tree_max_scroll(&self, rows: usize) -> f32 {
        tree_max_scroll(self.layout.tree, rows).max(0.0)
    }

    /// 返回横向最大滚动位置（逻辑像素）：最宽的一行超出文件树宽度的部分。
    ///
    /// 滑块按同一个宽度计算，因此滑块拖到头时正好滚到头。
    pub(in crate::app) fn tree_max_scroll_x(&self) -> f32 {
        (self.panels.tree.content_w - self.layout.tree.w).max(0.0)
    }

    /// 内容变化之后把横向滚动位置限制回有效范围；目录展开、收起和刷新后调用。
    pub(crate) fn clamp_tree_scroll_x(&mut self) {
        self.panels.tree.scroll_x = self
            .panels
            .tree
            .scroll_x
            .clamp(0.0, self.tree_max_scroll_x());
    }
}

/// 文件树的界面状态：滚动位置、工具栏与行的命中区域、展开收起与拖动的过程。
pub struct TreeState {
    /// 鼠标所在文件树行的名字显示不全时，叠加在编辑区上方绘制的区域，以及该行的序号。
    pub(crate) overflow: Option<(Rect, usize)>,
    /// 文件树的纵向滚动量（逻辑像素）。
    pub(crate) scroll: f32,
    /// 文件树的横向滚动量；缩进、图标和名字整体向左移动。
    pub(crate) scroll_x: f32,
    /// 文件树中最宽一行的内容宽度，横向滚动范围和滑块据此计算；绘制时测量。
    pub(crate) content_w: f32,
    /// 鼠标所在的合并显示目录；鼠标不在合并显示的目录上时为 `None`。
    pub(crate) hover_segment: Option<PathBuf>,
    /// 文件树各行名字的过渡状态。
    pub(crate) labels: crate::app::workspace::tree_label::TreeLabels,
    /// 文件树中连续键入的字符与最后一次键入的时刻，用于跳到名称以这些字符开头的行
    /// （`App::on_key_tree`）。
    pub(crate) typed: Option<(String, std::time::Instant)>,
    /// 文件树上方的过滤框；关着时为 `None`（见 `App::open_tree_filter`）。
    pub(crate) filter: Option<TextField>,
    /// 目录展开、收起的动画。
    pub(crate) motion: Option<TreeMotion>,
    /// 在文件树中按住的项；拖动该项可移动到其他目录。
    pub(crate) drag: Option<crate::app::workspace::tree_drag::TreeDrag>,
    /// 正在后台重读的、文件树中被其他程序修改的目录。
    pub(in crate::app) scans: crate::app::workspace::watch::TreeScans,
    /// 正在后台进行的复制（拖入、粘贴）。
    pub(in crate::app) copies: crate::app::workspace::copying::Copies,
    /// 测试中代替系统拖放：最近一次拖出窗口的各项。
    #[cfg(test)]
    pub(crate) dragged_out: Vec<PathBuf>,
}

impl Default for TreeState {
    fn default() -> Self {
        Self {
            overflow: None,
            scroll: 0.0,
            scroll_x: 0.0,
            content_w: 0.0,
            hover_segment: None,
            labels: Default::default(),
            typed: None,
            filter: None,
            motion: None,
            drag: None,
            scans: Default::default(),
            copies: Default::default(),
            #[cfg(test)]
            dragged_out: Vec::new(),
        }
    }
}

/// 返回填好名字 `name` 的输入框，选中扩展名之前的部分：直接键入即替换主名。
fn name_field(name: &str) -> TextField {
    let mut field = TextField::default();
    field.set_text(name);
    let stem = name.rfind('.').filter(|&dot| dot > 0).unwrap_or(name.len());
    field.set_caret(0, false);
    field.set_caret(stem, true);
    field
}
