//! 侧栏的全局搜索面板：条件输入、后台搜索、结果列表和跨文件替换。
//!
//! [`GlobalSearch`] 保存输入框、选项、折叠状态和选中的行；搜索交给 [`ProjectSearch`] 在后台
//! 进行，结果按版本号增量更新到列表。替换前先在 [`ReplacePreview`] 中确认，再改写文件或已打开
//! 的文档。

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use cpui_render::Rect;
use winc_core::text::line_slice;
use winc_editor::{
    LineMatch, ProjectSearch, Query, ReplacePreview, replace_in_document, replace_in_file,
    untitled_id,
};
use winc_i18n::t;

use super::*;
use crate::app::animation::Presence;
use crate::app::input::context_menu::MenuCommand;
use crate::layout::{PanelButton, PanelParts, PanelTool, RowAction, SidebarView};

mod motion;
mod navigation;
mod panel;
mod replace;
mod open;
mod tree;

pub use motion::ResultMotion;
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

/// 跨文件替换的统计。
#[derive(Debug, Default)]
struct ReplaceTally {
    /// 有替换的文件数。
    files: usize,
    /// 替换的总处数。
    count: usize,
    /// 有替换且已打开的文件数：替换在文档中进行，尚未保存。
    opened: usize,
    /// 替换失败的文件，每项是文件名和原因（显示给用户的文字）。
    failed: Vec<String>,
}

impl ReplaceTally {
    /// 记录文件 `path` 的替换结果：成功时为替换的处数，失败时为原因；`open` 表示文件已打开。
    fn add(&mut self, path: &Path, result: Result<usize, String>, open: bool) {
        match result {
            Ok(n) => {
                self.files += usize::from(n > 0);
                self.count += n;
                self.opened += usize::from(open && n > 0);
            }
            Err(e) => {
                let name = winc_editor::display_name(path);
                let message = t!("workspace-replace-failed-file", name = name, error = e);
                self.failed.push(message);
            }
        }
    }
}

/// 全局搜索面板的状态。
pub struct GlobalSearch {
    /// 后台项目搜索引擎，同时保存搜索结果。
    pub engine: ProjectSearch,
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
    /// 正在后台写回磁盘的跨文件替换：接收统计结果的通道，以及开始替换时结果列表中的总处数。
    replacing: Option<(mpsc::Receiver<ReplaceTally>, usize)>,
    /// 正在后台替换的单个未打开文件：每个文件一个通道，接收路径和替换的处数（或失败的原因）。
    row_replacing: Vec<mpsc::Receiver<(PathBuf, Result<usize, String>)>>,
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
}

impl Default for GlobalSearch {
    fn default() -> Self {
        Self {
            engine: ProjectSearch::default(),
            query: TextField::multiline().keeping_tabs(),
            replace: TextField::multiline().keeping_tabs(),
            include: TextField::default(),
            exclude: TextField::default(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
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
            rows: Vec::new(),
            rows_key: None,
            preview: None,
            overflow: None,
            names: crate::app::TreeLabels::default(),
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
            crate::layout::PANEL_FIELD + extra as f32 * FIELD_LINE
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
