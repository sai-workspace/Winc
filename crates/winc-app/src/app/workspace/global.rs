//! 侧栏的全局搜索面板：条件输入、后台搜索、结果列表和跨文件替换。
//!
//! [`GlobalSearch`] 保存输入框、选项、折叠状态和选中的行；搜索交给 [`ProjectSearch`] 在后台
//! 进行，结果按版本号增量更新到列表。替换前先在 [`ReplacePreview`] 中确认，再改写文件或已打开
//! 的文档。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use cpui_render::Rect;
use winc_editor::{
    DocumentId, LineMatch, ProjectSearch, Query, ReplacePreview, ReplacedFiles, untitled_id,
};
use winc_i18n::t;

use super::*;
use crate::app::animation::Presence;
use crate::app::input::context_menu::MenuCommand;
use winc_layout::{PanelButton, PanelParts, PanelTool, RowAction, SidebarView};

mod export;
mod motion;
mod navigation;
mod open;
mod panel;
mod replace;
mod tree;

pub(in crate::app::workspace) use export::{EXPORT_MAX_FILE_BYTES, EXPORT_MAX_TOTAL_BYTES};
pub use motion::ResultMotion;
use replace::ReplaceTally;
pub(crate) use tree::{ResultLayout, ResultTree};

/// 搜索条件变化之后到开始搜索之间的等待时间。
///
/// 取 300 ms：连续键入时只在停顿之后搜索一次，避免每输入一个字符就重新搜索整个目录。
pub const SEARCH_DELAY: Duration = Duration::from_millis(300);

/// 用方向键浏览结果时打开匹配的防抖间隔。
pub const BROWSE_DELAY: Duration = Duration::from_millis(75);

/// 结果列表中的一行：目录（以树形显示时），文件，或文件中的一处匹配。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultRow {
    /// 目录行，参数为目录在树中的序号（见 [`ResultTree::dirs`]）。
    Dir(usize),
    /// 文件行，参数为文件在结果中的序号（从 0 起）。
    File(usize),
    /// 文件中的一处匹配，参数依次为文件序号和该文件内的匹配序号（均从 0 起）。
    Match(usize, usize),
}

impl ResultRow {
    /// 返回这一行所属文件在结果中的序号；目录行为 `None`。
    pub fn file(self) -> Option<usize> {
        match self {
            ResultRow::File(f) | ResultRow::Match(f, _) => Some(f),
            ResultRow::Dir(_) => None,
        }
    }
}

/// 未打开文件的后台替换任务，通道送回所属搜索的起始版本和各个真实文件的替换结果。
type RowReplace = (Arc<ReplacedFiles>, RowReceiver);
type RowReceiver = mpsc::Receiver<(u64, Vec<Result<usize, String>>)>;
/// 全局搜索面板的状态。
pub struct GlobalSearch {
    /// 后台项目搜索引擎，同时保存搜索结果。
    pub engine: ProjectSearch,
    /// 最近一次整体搜索开始时的结果版本号，局部刷新时保持不变。
    search_start: u64,
    /// 查找输入框。
    pub query: TextField,
    /// 替换输入框。
    pub replace: TextField,
    /// 「包含」文件的 glob 输入框。
    pub include: TextField,
    /// 「排除」文件的 glob 输入框。
    pub exclude: TextField,
    /// 是否区分大小写。
    pub case_sensitive: bool,
    /// 是否全字匹配。
    pub whole_word: bool,
    /// 是否按正则表达式搜索。
    pub regex: bool,
    /// 「查找引用」临时覆盖为区分大小写+全字匹配前用户的原始搜索选项；下次打开普通全局搜索时恢复。
    pub(crate) saved_options: Option<(bool, bool, bool)>,
    /// 是否也搜索被忽略的文件。
    pub include_ignored: bool,
    /// 是否只在打开的文件（包括未命名的文档）中搜索，见 `App::open_search_documents`。
    pub open_only: bool,
    /// 「包含」里的文件掩码是否暂不应用：输入框里的文字保留，再打开即恢复。
    pub mask_off: bool,
    /// 查找、替换输入框的文字折成的行数。
    pub field_lines: (usize, usize),
    /// 输入框高度的过渡：开始时查找、替换输入框的高度和时钟；不在过渡时为 `None`。
    pub field_motion: Option<(f32, f32, crate::app::animation::Clock)>,
    /// 替换行是否展开。
    pub replace_open: bool,
    /// 「包含」「排除」输入框是否展开。
    pub details_open: bool,
    /// 替换行展开、收起的动画。
    pub(in crate::app) replace_fx: Presence,
    /// 「包含」「排除」两行展开、收起的动画。
    pub(in crate::app) details_fx: Presence,
    /// 是否已记录初始的展开状态。
    ///
    /// 第一帧只记录两行是否展开，不播放动画：恢复上次会话时两行已处于展开状态。
    fx_primed: bool,
    /// 目录、文件折叠或展开的动画；不在动画中时为 `None`。
    pub motion: Option<ResultMotion>,
    /// 已折叠的目录和文件（绝对路径）。
    pub collapsed: HashSet<PathBuf>,
    /// 结果的显示方式：列表或树形，每帧绘制前按状态文件和设置更新（`App::sync_result_rows`）。
    pub(crate) layout: ResultLayout,
    /// 以树形显示时结果排成的树；以列表显示时为 `None`。
    pub(crate) tree: Option<ResultTree>,
    /// 结果列表的纵向滚动位置（逻辑像素）。
    pub scroll: f32,
    /// 选中的一行：文件路径和该文件中第几处匹配（`None` 表示文件行）；目录行是目录的路径。
    ///
    /// 按路径记录，搜索过程中陆续插入的文件不会使选中的行变成别的。
    pub selected: Option<(PathBuf, Option<usize>)>,
    /// 条件变化后开始搜索的时刻。
    pub due: Option<Instant>,
    /// 方向键浏览结果的防抖：截止时刻，以及其间是否换过选中项、到时需要打开。
    pub browse: Option<(Instant, bool)>,
    /// 正在后台写回磁盘的跨文件替换：接收统计结果的通道。
    replacing: Option<mpsc::Receiver<ReplaceTally>>,
    /// 正在后台替换的未打开文件：记录路径与接收通道，防止同一文件并发读写或与全部替换冲突。
    row_replacing: Vec<RowReplace>,
    /// 已写完的单行替换，指向同一个真实文件的其他结果尚未重新搜索。
    row_replaced: Vec<Arc<ReplacedFiles>>,
    /// 正在后台查找这些结果：`row_replaced` 中参与查找的前几项，以及接收过时结果的路径的通道。
    outdated: Option<(usize, mpsc::Receiver<Vec<PathBuf>>)>,
    /// 展开后的结果行；结果、显示方式或折叠状态变化时重新生成。
    rows: Vec<ResultRow>,
    /// 生成 `rows` 时结果的版本号和显示方式。
    rows_key: Option<(u64, ResultLayout)>,
    /// 替换预览用的正则，按搜索条件和替换文字缓存。
    preview: Option<(Query, String, ReplacePreview)>,
    /// 鼠标停着的文件行名字放不下时，这一行写全名（每帧绘制前计算）。
    pub(crate) overflow: Option<ResultOverflow>,
    /// 各文件行名字随鼠标展开、收回的过渡，与文件树相同，按文件路径区分。
    pub(crate) names: crate::app::TreeLabels,
    /// 「在编辑器中打开结果」生成的标签页对应的跳转表。
    pub(crate) result_editors: HashMap<DocumentId, SearchEditorLinks>,
}

/// 结果标签页对应的逐行跳转表。
///
/// 绑定创建时的文档版本号：文档被编辑后行号可能偏移，不再继续按旧行号跳转。
#[derive(Debug, Clone)]
pub(crate) struct SearchEditorLinks {
    pub revision: u64,
    pub lines: Vec<Option<SearchEditorTarget>>,
}

/// 结果标签页中一行对应的原始位置。
#[derive(Debug, Clone)]
pub(crate) struct SearchEditorTarget {
    /// 原始文件的路径；未命名文档为结果中的键。
    pub path: PathBuf,
    /// 原始文件中的行号（从 0 起）；为 `None` 时是文件分组标题行，只打开文件本身。
    pub line: Option<usize>,
    /// 结果行中原文起点的字符偏移（含行号前缀）；使用截断预览时为 `None`。
    pub text_col: Option<usize>,
}

impl Default for GlobalSearch {
    fn default() -> Self {
        Self {
            engine: ProjectSearch::default(),
            search_start: 0,
            query: TextField::multiline().keeping_tabs(),
            replace: TextField::multiline().keeping_tabs(),
            include: TextField::default(),
            exclude: TextField::default(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            saved_options: None,
            include_ignored: false,
            open_only: false,
            mask_off: false,
            field_lines: (0, 0),
            field_motion: None,
            replace_open: false,
            details_open: false,
            replace_fx: Presence::default(),
            details_fx: Presence::default(),
            fx_primed: false,
            motion: None,
            collapsed: HashSet::new(),
            layout: ResultLayout::default(),
            tree: None,
            scroll: 0.0,
            selected: None,
            due: None,
            browse: None,
            replacing: None,
            row_replacing: Vec::new(),
            row_replaced: Vec::new(),
            outdated: None,
            rows: Vec::new(),
            rows_key: None,
            preview: None,
            overflow: None,
            names: crate::app::TreeLabels::default(),
            result_editors: HashMap::new(),
        }
    }
}

/// 搜索结果中写全名的文件行，见 [`GlobalSearch::overflow`]。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResultOverflow {
    /// 第几个结果行（[`GlobalSearch::rows`] 的下标）。
    pub index: usize,
    /// 伸出侧栏的那一段；全名在侧栏里写得下、只需让开按钮时为 `None`。
    pub spill: Option<Rect>,
    /// 跟在全名之后的「替换」（替换行展开时才有）和「从结果中移除」按钮的终点位置。
    pub actions: (Option<Rect>, Rect),
}

/// 查找、替换输入框最多显示的行数（取自调参）；更长的文字在框内滚动。
const FIELD_MAX_LINES: usize = 6;
/// 查找、替换输入框每多一行增加的高度（逻辑像素），与折行的行高相同。
const FIELD_LINE: f32 = 20.0;

impl GlobalSearch {
    /// 返回查找、替换输入框当前的高度，过渡途中是过渡到的位置。
    pub(crate) fn field_heights(&self) -> (f32, f32) {
        let (query, replace) = self.settled_field_heights();
        self.field_motion
            .map_or((query, replace), |(from_q, from_r, clock)| {
                (clock.between(from_q, query), clock.between(from_r, replace))
            })
    }

    /// 返回查找、替换输入框按行数应有的高度。
    pub(crate) fn settled_field_heights(&self) -> (f32, f32) {
        let height = |lines: usize| {
            let extra = lines.clamp(1, FIELD_MAX_LINES) - 1;
            winc_layout::PANEL_FIELD + extra as f32 * FIELD_LINE
        };
        (height(self.field_lines.0), height(self.field_lines.1))
    }

    /// 「包含」里有文件掩码且正在应用。
    pub fn mask_applied(&self) -> bool {
        !self.mask_off && !self.include.text().is_empty()
    }

    /// 返回由输入框和选项组成的当前搜索条件。
    pub fn current_query(&self) -> Query {
        Query {
            text: self.query.text().to_owned(),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            include_ignored: self.include_ignored,
            include: if self.mask_off {
                String::new()
            } else {
                self.include.text().to_owned()
            },
            exclude: self.exclude.text().to_owned(),
            required: String::new(),
        }
    }

    /// 返回展开后的结果行。
    pub fn rows(&self) -> &[ResultRow] {
        &self.rows
    }

    /// 结果（后台新增文件、替换、移除）或显示方式变化时重新生成结果行。
    pub fn sync_rows(&mut self) {
        if self.rows_key != Some((self.engine.version(), self.layout)) {
            self.rebuild_rows();
        }
    }

    /// 返回替换行展开的比例：0 为收起，1 为完全展开，介于两者之间表示动画进行中。
    pub fn replace_share(&self) -> f32 {
        self.replace_fx.share(self.replace_open)
    }

    /// 返回「包含」「排除」两行展开的比例：0 为收起，1 为完全展开，介于两者之间表示动画进行中；
    /// 比例的计算方式与 [`Self::replace_share`] 相同。
    pub fn details_share(&self) -> f32 {
        self.details_fx.share(self.details_open)
    }

    /// 替换行或「包含」「排除」两行是否正在展开或收起。
    pub fn rows_moving(&self) -> bool {
        self.replace_fx.moving() || self.details_fx.moving()
    }

    /// 折叠状态变化后重新生成结果行。
    ///
    /// 进行中的折叠动画按旧的结果行绘制，因此重新生成结果行时同时取消该动画。
    pub fn rebuild_rows(&mut self) {
        self.motion = None;
        let key = (self.engine.version(), self.layout);
        // 树只在结果或显示方式变了时重排：折叠时目录的序号不变，动画沿用旧的结果行。
        if self.rows_key != Some(key) {
            self.sync_tree();
        }
        self.rows_key = Some(key);
        self.rows.clear();

        if self.tree.is_some() {
            self.push_tree_rows();
        } else {
            for (f, file) in self.engine.results.iter().enumerate() {
                self.rows.push(ResultRow::File(f));

                if !self.collapsed.contains(&file.path) {
                    self.rows
                        .extend((0..file.matches.len()).map(|m| ResultRow::Match(f, m)));
                }
            }
        }
        // 结果大幅减少（清空、更换查找内容）后不保留上一次的容量；结果陆续送达、行数增长时
        // 不收缩。
        if self.rows.len() * 4 < self.rows.capacity() {
            self.rows.shrink_to_fit();
        }
    }

    /// 返回选中的那一行在结果行中的序号；没有选中时返回 `None`。
    pub fn selected_row(&self) -> Option<usize> {
        let (path, m) = self.selected.as_ref()?;
        let row = match self.engine.results.iter().position(|r| &r.path == path) {
            Some(f) => match m {
                Some(m) => ResultRow::Match(f, *m),
                None => ResultRow::File(f),
            },
            None => {
                let dirs = &self.tree.as_ref()?.dirs;
                ResultRow::Dir(dirs.iter().position(|d| &d.path == path)?)
            }
        };
        self.rows.iter().position(|&r| r == row)
    }

    /// 选中第 `index` 个结果行；`index` 超出范围时清除选中。
    pub fn select_row(&mut self, index: usize) {
        self.selected = self.rows.get(index).and_then(|&row| {
            let path = self.row_path(row)?.to_path_buf();
            Some(match row {
                ResultRow::Match(_, m) => (path, Some(m)),
                ResultRow::Dir(_) | ResultRow::File(_) => (path, None),
            })
        });
    }

    /// 能折叠的各行的路径：文件，以树形显示时还有目录。
    fn foldable_paths(&self) -> impl Iterator<Item = &PathBuf> {
        let dirs = self.tree.as_ref().map_or(&[][..], |t| &t.dirs[..]);
        (self.engine.results.iter().map(|f| &f.path)).chain(dirs.iter().map(|d| &d.path))
    }

    /// 是否所有文件（以树形显示时还有目录）都已折叠；没有结果时为 `false`。
    pub fn all_collapsed(&self) -> bool {
        !self.engine.results.is_empty() && self.foldable_paths().all(|p| self.collapsed.contains(p))
    }

    /// 返回替换预览；搜索条件或替换文字变化时才重新编译正则。
    ///
    /// 还没有搜索过（没有查询条件）时返回 `None`。
    pub fn preview(&mut self) -> Option<&ReplacePreview> {
        let query = self.engine.query()?;
        let replacement = self.replace.text();
        let stale = self
            .preview
            .as_ref()
            .is_none_or(|(q, r, _)| q != query || r != replacement);

        if stale {
            let preview = ReplacePreview::new(query, replacement);
            self.preview = Some((query.clone(), replacement.to_owned(), preview));
        }

        self.preview.as_ref().map(|(_, _, p)| p)
    }

    /// 返回上一次 [`GlobalSearch::preview`] 算好的替换预览，不检查是否过时。
    ///
    /// 绘制结果列表时每帧先调用一次 `preview` 更新，各行再用它读出，不必每行比较一遍条件。
    pub fn cached_preview(&self) -> Option<&ReplacePreview> {
        self.preview.as_ref().map(|(_, _, p)| p)
    }
}

impl App {
    /// 把第 `index` 个结果行从结果中移除（不改文件），用于全部替换前排除不想修改的位置；目录行
    /// 移除其中的各个文件。
    pub(in crate::app) fn dismiss_row(&mut self, index: usize) {
        let Some(&row) = self.panels.global.rows().get(index) else {
            return;
        };
        let g = &mut self.panels.global;
        match row {
            ResultRow::Match(f, m) => {
                let path = g.engine.results[f].path.clone();
                g.engine.remove_match(&path, m);
            }
            ResultRow::Dir(_) | ResultRow::File(_) => {
                let paths: Vec<_> = (g.row_files(row).into_iter())
                    .map(|f| g.engine.results[f].path.clone())
                    .collect();
                g.engine.remove_files(&paths);
            }
        }

        self.after_results_changed(index);
    }

    /// 处理 `paths` 中的文件在磁盘上的变化（被其他程序修改或删除）。
    ///
    /// 只重新搜索结果中包含的文件，已删除的从结果中移除。不在结果中的文件（包括新建的文件
    /// 和内容改变后才匹配的文件）不处理，需要时由用户手动重新搜索。重新搜索在后台进行，搜完
    /// 由 [`Self::poll_global`] 更新结果列表；整体搜索进行中时不处理，规则见
    /// [`winc_editor::ProjectSearch::refresh_files`]。
    /// 查找对话框的结果中有这些文件时只记下结果已过时，再次打开时重新搜索。
    pub(in crate::app::workspace) fn results_touched(&mut self, paths: &[PathBuf]) {
        let dialog = &mut self.search_dialog;
        if !dialog.outdated && !dialog.engine.results.is_empty() {
            let changed: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
            let results = &dialog.engine.results;
            dialog.outdated = results.iter().any(|f| changed.contains(f.path.as_path()));
        }
        // 切换分支时一次可能变化上千个文件，结果中也可能有上千个文件：用集合查找，避免逐对比较。
        let in_results: HashSet<&Path> = self
            .panels
            .global
            .engine
            .results
            .iter()
            .map(|f| f.path.as_path())
            .collect();
        let touched: Vec<PathBuf> = paths
            .iter()
            .filter(|p| in_results.contains(p.as_path()))
            .cloned()
            .collect();
        if touched.is_empty() {
            return;
        }
        let files: Vec<_> = touched
            .into_iter()
            .map(|path| {
                let rope = self.dirty_rope(&path);
                (path, rope)
            })
            .collect();
        self.panels.global.engine.refresh_files(files);
        self.request_redraw();
    }

    /// 结果行数变化之后：重新生成结果行，并选中原位置（序号 `index`，超出时取最后一行）上的行。
    pub(super) fn after_results_changed(&mut self, index: usize) {
        self.panels.global.rebuild_rows();
        let rows = self.panels.global.rows().len();

        if rows == 0 {
            self.panels.global.selected = None;
        } else {
            self.panels.global.select_row(index.min(rows - 1));
        }

        self.clamp_results_scroll();
        self.request_redraw();
    }
}

#[cfg(test)]
#[test]
fn open_search_results_in_editor_preserves_full_lines_and_deduplicates_matches() {
    use winc_editor::{FileResult, LineMatch};

    let dir = tempfile::tempdir().unwrap();
    let app_log = dir.path().join("app.log");
    let long_tail = format!("{} status=500", "x".repeat(200));
    let full_line = format!("ERROR: upstream ERROR {long_tail}");
    std::fs::write(&app_log, format!("{}{full_line}\n", "\n".repeat(11))).unwrap();

    let mut app = App::for_test(
        winc_editor::Editor::default(),
        winc_config::Config::default(),
    );
    app.panels.global.query.set_text("ERROR");
    app.panels.global.engine.results = vec![
        FileResult {
            path: app_log,
            relative: "logs/app.log".into(),
            matches: vec![
                LineMatch {
                    line: 11,
                    cols: 0..5,
                    preview: "ERROR: upstream ERROR xxx…".into(),
                    highlight: 0..5,
                },
                LineMatch {
                    line: 11,
                    cols: 16..21,
                    preview: "ERROR: upstream ERROR xxx…".into(),
                    highlight: 16..21,
                },
            ],
            lossy: false,
        },
        FileResult {
            path: dir.path().join("missing.log"),
            relative: "logs/missing.log".into(),
            matches: vec![LineMatch {
                line: 4,
                cols: 0..5,
                preview: "ERROR: fallback preview".into(),
                highlight: 0..5,
            }],
            lossy: false,
        },
    ];

    app.open_search_results_in_editor();
    let doc = app.editor.active().unwrap();
    assert!(!doc.readonly);
    assert!(!doc.is_dirty());
    assert_eq!(
        doc.name(),
        t!("workspace-search-editor-title", query = "ERROR")
    );
    let summary = t!(
        "workspace-search-summary",
        files = 2usize,
        total = 3usize,
        more = ""
    );
    let text = doc.text().substring(0, doc.text().end_pos());
    assert_eq!(
        text,
        format!(
            "# {summary} — ERROR\n\nlogs/app.log:\n  12: {full_line}\n\nlogs/missing.log:\n   5: ERROR: fallback preview\n"
        )
    );
}
