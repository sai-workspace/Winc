//! 应用主体：`App` 的状态、窗口和事件循环。
//!
//! 各项功能的方法按主题分在子模块里：子模块只读取和修改 `App` 的字段，不持有自己的长期状态；
//! `view/` 读取这些状态绘制一帧。事件从 `winit` 的事件循环进入，经 `keyboard`、`mouse` 转成
//! [`Action`](winc_keymap::Action)，或直接修改状态。

pub(crate) mod agent;
pub(crate) mod animation;
pub(crate) mod bar_buttons;
pub(crate) mod debug;
pub(crate) mod diff;
mod drag;
pub(crate) mod editor;
mod events;
mod fields;
mod focus;
pub(crate) mod git;
pub(crate) mod hits;
mod hover;
mod input;
mod lifecycle;
pub(crate) mod lsp;
pub(crate) mod plugins;
pub(crate) mod preview;
mod release_notes;
pub(crate) mod remote;
pub(crate) mod scroll;
#[cfg(any(target_os = "macos", target_os = "linux", test))]
mod selected;
mod settings;
pub(crate) mod setup;
#[cfg(test)]
mod snapshot;
mod status;
pub(crate) mod terminal;
pub(crate) mod tickets;
pub(crate) mod vim;
pub(crate) mod workspace;

pub use agent::AgentFocus;
pub use animation::Clock;
use animation::{
    EXIT_FADE, FOLD_ANIMATION, PICKER_ANIMATION, POPUP_IN, POPUP_OUT, SIDEBAR_ANIMATION, TAB_SLIDE,
    TREE_ANIMATION,
};
pub(crate) use bar_buttons::BarButtonId;
pub(crate) use diff::{DIFF_TEXT_PAD, DiffParts, DiffTarget, HunkKind, diff_parts};
pub(in crate::app) use drag::Drag;
pub use editor::PromptKind;
pub use editor::conflict::{ConflictAction, OverwriteChoice};
pub use editor::editing::BraceKey;
pub use editor::find::SearchHistorySource;
pub use editor::folding::FoldMotion;
pub(crate) use editor::folding::fold_column;
pub use editor::format::{FormatState, ToolAnswer};
pub use editor::hint::NameHint;
pub(crate) use editor::scrollbar::{Reveal, ScrollArea, Scrollbars, ThumbLook};
pub use editor::sticky::StickyRow;
pub(crate) use editor::sticky::{place_sticky_rows, sticky_limit};
pub use events::UserEvent;
pub use focus::Focus;
pub(crate) use git::branch::picker::{GitAnchor, PickerPart};
pub(crate) use git::changes::{ChangeTarget, MARK_W, mark_x, ruler_rows};
pub(crate) use git::commit::{
    ActionStrip, COMMIT_ROW, CardState, CommitDrawer, CommitGroup, CommitLabels, CommitName,
    CommitOverflow, CommitParts, CommitRow, CommitRows, CommitScope, CommitSort, CommitTarget,
    DRAWER_TOP, HistoryLine, HistoryTarget, MESSAGE_LINE, MESSAGE_PAD, OtherGroup, OtherRow,
    OtherRows, PeekView, StashLine, SyncState, WorktreeLine,
};
pub use hover::Hover;
#[cfg(test)]
pub(crate) use input::context_menu::MenuLabel;
pub(crate) use input::context_menu::{
    CHECK_COLUMN, FontSample, FontSamples, GRID_COLS, ICON_COLUMN, MenuIcon, POPUP_PAD, PopupCell,
    PopupLevel, PopupMenu, PopupRow, folder_level, grid_below, grid_from_below,
};
pub use input::context_menu::{ContextMenu, MenuButton, MenuCommand};
pub use input::palette::palette;
pub(crate) use lifecycle::alert::{AlertButton, AlertKey, AlertPart, AlertParts, InAppAlert};
#[cfg(windows)]
pub(crate) use lifecycle::appearance::windows_desktop_text_settings;
use lifecycle::appearance::{
    editor_font_weight, font_specs, forced_theme, terminal_font_weight, ui_font_weight,
    unusable_font,
};
pub(crate) use lifecycle::appearance::{font_set, font_system_from_preload, new_font_system};
#[cfg(test)]
pub(crate) use lifecycle::backup::restore_at_launch;
pub(crate) use lifecycle::backup::{Prepared, prepare_restore, restore_launch, restore_prepared};
pub use lifecycle::closing::{CloseRequest, SaveChoice, SavePrompt};
pub(crate) use lifecycle::notice::NoticeHit;
pub use lifecycle::notice::{Notice, NoticeAction, NoticeButton, NoticeKey, NoticeKind};
pub use lifecycle::one_off::TabWait;
pub(crate) use lifecycle::title_bar::resize_cursor;
pub use lifecycle::title_bar::{WindowControl, WindowControls};
pub(crate) use lifecycle::wallpaper::Layer as WallpaperLayer;
use lifecycle::window::frame_interval;
pub(crate) use plugins::rulers;
pub(crate) use scroll::ScrollTarget;
pub(crate) use settings::about::UpdateAction;
pub(crate) use settings::shortcuts::KeyEdit;
pub(crate) use settings::{
    CommunityInlineReadme, exclude_text, fallback_encodings_text, rulers_text,
};
pub use settings::{DialogCache, SettingsState};
pub(crate) use status::install_extension_languages;
pub(crate) use status::language_picker::LanguageRow;
pub use status::motion::{StatusEntry, StatusKey, StatusMotion, StatusRow};
pub use status::status_bar::{StatusItem, indent_label};
pub(crate) use workspace::aux_tabs::AuxTab;
pub use workspace::file_drop::DropZone;
pub use workspace::files::{Pick, PlaceholderAction, TabBar, TabHit};
pub(crate) use workspace::global::ResultOverflow;
pub use workspace::global::{GlobalSearch, ResultRow};
pub use workspace::open_editors::OpenEditorTarget;
pub(crate) use workspace::outline::{
    OUTLINE_GAP, OUTLINE_TOP, has_children as outline_has_children,
};
pub use workspace::outline::{OutlineKind, OutlineState, OutlineTarget};
pub use workspace::picker::{
    PICKER_ICON_X, PICKER_MAX_ROWS, PICKER_PAD, PICKER_ROW, PICKER_TEXT_X, PlacesGhost,
};
pub use workspace::recent::RecentChange;
pub(crate) use workspace::recent::{Parent, Recent, parents, recent_host};
pub use workspace::session::StartAction;
pub use workspace::tab_drag::{TabDrag, TabSlide};
pub use workspace::tool_fold::ToolFold;
use workspace::tree::SidebarMotion;
pub(crate) use workspace::tree::tree_max_scroll;
pub use workspace::tree::{NameInput, TreeMotion};
pub use workspace::tree_drag::TreeDrag;
pub use workspace::tree_label::{LabelCause, LabelView, TreeLabels};

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, mpsc};
// 只在 macOS 的系统回调（⌘Q 前是否询问）中读写。
#[cfg(target_os = "macos")]
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::ModifiersState;
use winit::window::{CursorIcon, Theme, Window, WindowId};

use cpui_render::{
    Font, FontError, FontSet, FontSpec, FontStack, FontSystem, FontWeight, Metrics, Rect, Renderer,
};
use winc_core::text::{self, MAX_LINE_BYTES, MAX_LINE_CHARS};
use winc_core::{Lines, Selection};
use winc_editor::{COPY_LIMIT, Command, DocumentId, Editor, Entry, EntryKind, FileIndex, Search};

use winc_config::{Config, Session, State, ThemeChoice, resolve_font_list};

use crate::bench::{Bench, Next};
use crate::field::{TextField, Unit};
use crate::view;
use winc_layout::{
    Layout, PanelButton, RowAction, Scrollbar, SearchButton, Setting, SettingControl,
    SettingsLayout, SettingsPage, SettingsPart, SidebarView, THEME_CHOICES, TreeTool,
    scroll_content_height, scroll_to_show,
};
use winc_theme::*;

/// 交给逐个执行的线程的一个任务（见 [`App::spawn_ordered_then`]）。
type OrderedTask = Box<dyn FnOnce() + Send>;

/// 一次鼠标按下的记录，用于识别连击。
#[derive(Debug, Clone, Copy)]
struct Click {
    /// 按下的时刻。
    at: Instant,
    /// 按下位置的横坐标（逻辑像素）。
    x: f32,
    /// 按下位置的纵坐标（逻辑像素）。
    y: f32,
    /// 连击次数：1 为单击，2 为双击选词，3 为三击选行。
    count: u8,
}

/// 光标闪烁的半周期，即显示与隐藏各持续的时间。
///
/// 取自调参：半周期为 530 ms 时闪烁清晰可辨，且不显得跳动。
const BLINK: Duration = Duration::from_millis(530);
/// 光标停止闪烁、保持显示之前的无输入时长。
///
/// 闪烁停止后不再定时重绘，窗口长时间无变化时不再按 `BLINK` 的间隔唤醒事件循环。
const BLINK_STOP: Duration = Duration::from_secs(10);
/// 两次按下判定为连击的最大间隔。
///
/// 400 ms 不得短于系统双击间隔的常见设置，否则正常的双击会被判定为两次单击。
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
/// 全局搜索进行中，界面主动收取一次结果的间隔。
///
/// 取自调参：结果每 100 ms 并入界面一次时，搜索期间的输入仍能及时响应。
const GLOBAL_POLL: Duration = Duration::from_millis(100);

/// 「只显示匹配的行」的缓存键，各项依次为：文档、版本号、匹配的行数、已搜索到的位置、是否有查询。
type FilterKey = (DocumentId, u64, usize, usize, bool);

/// 同时固定的高亮的最大数量（个），等于高亮调色板的颜色数。
///
/// 超出时移除最早的一个并沿用其颜色，同一屏中的颜色互不相同。
pub(crate) const WORD_HIGHLIGHT_COUNT: usize = 6;

/// 固定高亮的一个查找内容：编辑区与差异两栏中，各处字面相同的文字铺上同一种颜色。
#[derive(PartialEq, Eq)]
pub(crate) struct WordHighlight {
    /// 要标注的文字。
    pub chars: Vec<char>,
    /// 是否只标注完整的词：由光标所在的词生成时为真，由选中的文字生成时为假。
    pub whole_word: bool,
}

/// 应用状态：编辑器、界面状态、绘制时记录的几何，以及窗口和事件循环的句柄。
///
/// 各功能的事件处理方法分布在 `app/` 的子模块中，均只读写本结构的字段。
pub struct App {
    /// 本帧绘制时记录的可点击范围与位置。
    pub hits: hits::Hits,
    // 编辑器、配置和历史
    /// 打开的文档、工作区、光标和选区。
    pub editor: Editor,
    pub(crate) snippet: Option<Box<editor::snippet::Session>>,
    /// 本窗口的语言服务器和文档同步状态。
    pub(crate) lsp: lsp::Manager,
    /// 终端面板（终端模块）。
    pub(crate) terminal: terminal::TerminalPanel,
    /// 当前目录的运行配置。
    pub(crate) run: terminal::run::RunConfigs,
    /// 调试会话和调试面板（调试模块）。
    pub(crate) debug: debug::Debugger,
    /// 远端目录的项目配置（排除规则和格式化设置）。
    pub(crate) remote_projects: workspace::exclude::RemoteProjects,
    /// 当前生效的配置。
    pub config: Config,
    /// 本窗口的插件状态，模块关闭时为空。
    pub(crate) plugins: Option<Box<plugins::Plugins>>,
    /// 插件命令运行记录与机密缓存。
    pub(crate) plugin_runtime: plugins::PluginRuntime,
    /// 等插件读好之后换成文件页面的文本标签。
    pub(crate) page_waits: plugins::file_pages::PageWaits,
    /// 配置与状态文件的写回：文件的路径、配置文件当前的内容和配置的版本号。
    pub(crate) store: settings::Store,
    /// 最近打开的目录和各目录的现场。
    pub state: State,
    /// 未保存内容的备份，用于退出后恢复。
    pub backup: lifecycle::backup::BackupState,
    /// 临时打开（`--wait`、`-`）时需要等待的标签和标准输入的读取状态。
    pub(crate) one_off: lifecycle::one_off::OneOff,
    /// 测试和测量中请求打开终端的目录；此时不真正打开终端。
    pub opened_terminal: Option<PathBuf>,

    // 外观
    /// 主题选择、共享主题列表与背景图状态。
    pub(crate) appearance: lifecycle::appearance::AppearanceState,
    /// 当前主题的颜色。
    pub palette: Arc<Palette>,
    /// 界面字体和等宽字体的字体、字号。
    pub fonts: ViewFonts,
    /// 各字体的行高、基线等尺寸和字符格的宽度（逻辑像素），随字体设置和缩放比例更新。
    pub(crate) metrics: lifecycle::TextMetrics,

    // 焦点、鼠标和键盘
    /// 键盘焦点所在的区域。
    pub focus: Focus,
    /// 鼠标与修饰键的状态：位置、悬停与拖动的目标、按下时所在的控件。
    pub(crate) pointer: input::Pointer,
    /// 触摸手势、两段组合键与连按修饰键的状态。
    pub(crate) input: input::InputState,
    /// 系统窗口及其状态。
    pub window: lifecycle::window::WindowState,

    // 光标和输入法
    /// 光标闪烁的状态。
    pub blink: animation::Blink,
    /// 输入法的状态。
    pub ime: input::keyboard::ImeState,

    // 布局，以及绘制时记录、点击时使用的几何
    /// 上一帧的布局：各区域的位置与大小，点击时据此确定点击目标。
    pub layout: Layout,
    /// 标签栏的标签和滚动状态。
    pub tabs: TabBar,
    /// 按最近使用切换标签页的列表和记录。
    pub(crate) tab_switch: workspace::tab_switch::TabSwitch,
    /// 编辑区的各个窗格在界面上的位置和状态。
    pub(crate) panes: workspace::panes::PaneUi,
    /// 差异视图的界面状态。
    pub diff: diff::DiffState,
    /// 状态栏的界面状态。
    pub status: status::StatusState,
    /// 编辑区跨帧复用的缓存和待采用的计算结果。
    pub(crate) caches: editor::EditorCaches,
    /// 各类预览的状态：图片、表格、分栏、Markdown 与 PDF。
    pub(crate) preview: preview::PreviewState,
    /// 界面各处出现、消失与折叠的过渡动画。
    pub(crate) motion: animation::Motions,
    /// 更新日志的状态：待显示的更新提示、所在的标签和要显示的版本范围。
    pub(crate) release_notes: release_notes::ReleaseNotes,
    /// 状态栏键路径的缓存与扫描记录。
    pub key_path: status::breadcrumb::KeyPath,
    /// 侧栏及其中的面板：文件树、搜索、大纲，以及文件树中的重命名和拖入。
    pub(crate) panels: workspace::Panels,
    /// 滚动的状态：滚轮与触控板的输入、平滑滚动的过渡、惯性滚动和滚动条的显示。
    pub(crate) scroll: scroll::ScrollState,

    // 侧栏和文件树
    /// 跳转：位置历史、后台的定义查找和名字旁的提示。
    pub(crate) jumps: editor::Jumps,
    /// 覆盖在界面之上的浮层：右键菜单、快速打开、对话框、提示框和悬停提示。
    pub(crate) overlays: input::Overlays,
    /// 编辑区水平滚动条的内容宽度（逻辑像素），绘制时更新；没有水平滚动条时为 0。
    pub text_content_w: f32,
    /// 启动时新建的未命名文件；是否仍可替换见 [`App::startup_file_index`]。
    startup_file: Option<winc_editor::DocumentId>,

    // 编辑区
    /// 剪贴板。
    pub(crate) clipboard: editor::clipboard::Clipboard,
    /// Vim 模式的状态；Vim 模式关闭时为 `None`。
    pub(crate) vim: Option<Box<vim::VimState>>,

    // 查找条和跳转条
    /// 编辑区顶部的输入条：查找条与跳转条。
    pub(crate) bars: editor::InputBars,
    /// 阅读时固定的词或短选区及其颜色编号，按标记时间从早到晚排列。
    pub(crate) word_highlights: Vec<(usize, WordHighlight)>,
    /// 在文件中查找的对话框。
    pub(crate) search_dialog: workspace::search_dialog::SearchDialog,

    // 快速打开
    /// 与磁盘的同步：目录的监视，以及文件在后台的读取、保存和改动。
    pub(crate) disk: workspace::DiskState,
    /// 本窗口最近关闭的标签、最近切换到的文件和最近使用的命令。
    pub(crate) history: workspace::History,
    /// 「首次设置」中快捷键一页的状态。
    pub(crate) setup: setup::SetupKeys,

    /// 设置浮层：当前页、分类和各输入框。
    pub settings: SettingsState,

    /// 保存时格式化和修复的状态。
    pub format: FormatState,
    /// `.http` 请求文件中正在发送的请求和各文档的请求行。
    pub(crate) http: editor::http::HttpState,
    /// 远端文件的十六进制视图在后台读取的要复制的字节。
    pub(crate) hex_copy: editor::hex::HexCopy,
    /// Git 模块：仓库状态、文件树装饰，以及提交、日志、追溯、分支、合并各视图的状态。
    ///
    /// 模块关闭时为空。
    pub git: git::GitState,
    /// 远程模块：正在进行的连接。
    pub remote: remote::RemoteState,
    /// 桌面 Agent 模块：对话流、并行线程、后端宿主持有器与面板状态。
    pub agent: agent::AgentState,

    // 右键菜单、关闭和退出
    /// 删除文件使用的函数：正常运行时移到废纸篓，测试中替换为直接删除，避免写入用户的废纸篓。
    pub trash: fn(&Path) -> std::io::Result<()>,
    /// 关闭与退出流程的状态。
    pub closing: lifecycle::closing::Closing,
    /// 退出前是否需要询问用户（各窗口共用同一个值，见 [`crate::winc::Shared::ask_on_quit`]）。
    pub(crate) ask_on_quit: Arc<AtomicBool>,

    // 状态栏消息和悬停提示
    /// 文件已从磁盘删除、自动保存因此未写入且已提示过用户的文档；失去焦点时不再重复提示。
    deleted_told: HashSet<DocumentId>,
    /// 自动保存的时机：焦点是否离开编辑区，停止输入后何时保存。
    auto_save_watch: workspace::files::AutoSaveWatch,
    /// 右上角的提示栈。
    pub notices: lifecycle::notice::Notices,

    // 窗口和事件循环
    /// 帧的绘制与呈现：渲染器、下一帧的安排和测量。
    pub(crate) frame: lifecycle::FrameState,
    /// 本窗口与应用层的联系：事件代理、窗口编号和各窗口共用的状态。
    pub(crate) link: lifecycle::AppLink,
    /// 创建窗口时使用一次的参数：位置、是否全屏、共用的字形缓存和激活令牌。
    pub(crate) opening: lifecycle::Opening,
}

impl App {
    /// 请求在下一帧重绘本窗口。
    ///
    /// 文件树的可见行变化后都会请求重绘：其中尚未读取的目录在此交给后台（[`App::fetch_tree`]）。
    pub(crate) fn request_redraw(&mut self) {
        self.frame.incremental.damage = lifecycle::damage::FrameDamage::Full;
        self.frame.dirty = true;
        self.fetch_tree();
    }

    /// 在后台线程上执行 `job`，完成后发送事件 `done` 唤醒界面线程处理结果（[`App::finished`]）。
    ///
    /// 测试中没有事件循环：在当前线程上执行 `job`，之后直接调用 [`App::finished`] 处理结果。
    ///
    /// 打开的目录在远端主机上时改用单独的线程（[`App::spawn_blocking_then`]）：这时的任务大多
    /// 要等待网络，耗时没有上限，放进线程池会占住池中的线程，各窗口的本机任务只能排队。
    fn spawn_then(&mut self, done: UserEvent, job: impl FnOnce() + Send + 'static) {
        if self.editor.root().is_some_and(winc_backend::is_remote) {
            return self.spawn_blocking_then(done, job);
        }
        match self.link.proxy.clone() {
            Some(proxy) => winc_editor::background::spawn(move || {
                job();
                let _ = proxy.send_event(done);
            }),
            None => {
                winc_backend::remote::allow_blocking(job);
                self.finished(done);
            }
        }
    }

    /// 在单独创建的线程上执行 `job`，完成后发送事件 `done`；其余行为同 [`App::spawn_then`]。
    ///
    /// 用于运行子进程并等待其结束、耗时没有上限的任务
    /// （[`winc_editor::background::spawn_blocking`]）。
    ///
    /// 测试中没有事件循环：在当前线程上执行 `job`，之后直接调用 [`App::finished`] 处理结果。
    fn spawn_blocking_then(&mut self, done: UserEvent, job: impl FnOnce() + Send + 'static) {
        match self.link.proxy.clone() {
            Some(proxy) => winc_editor::background::spawn_blocking(move || {
                job();
                let _ = proxy.send_event(done);
            }),
            None => {
                winc_backend::remote::allow_blocking(job);
                self.finished(done);
            }
        }
    }

    /// 在本窗口改动远端文件的线程上执行 `job`，完成后发送事件 `done`；其余行为同
    /// [`App::spawn_then`]。
    ///
    /// 这个线程按提交的顺序逐个执行：保存与改名、移动、删除不会交错，先发起的保存一定在随后
    /// 的改名之前写完。线程在第一次使用时创建，窗口关闭时结束。
    fn spawn_ordered_then(&mut self, done: UserEvent, job: impl FnOnce() + Send + 'static) {
        let Some(proxy) = self.link.proxy.clone() else {
            winc_backend::remote::allow_blocking(job);
            self.finished(done);
            return;
        };
        let task: OrderedTask = Box::new(move || {
            job();
            let _ = proxy.send_event(done);
        });
        let task = match &self.disk.ordered {
            Some(queue) => match queue.send(task) {
                Ok(()) => return,
                // 线程已经结束：重新创建。
                Err(mpsc::SendError(task)) => task,
            },
            None => task,
        };
        let (queue, tasks) = mpsc::channel::<OrderedTask>();
        let worker = std::thread::Builder::new()
            .name("winc-remote".into())
            .spawn(move || tasks.into_iter().for_each(|task| task()));
        // 线程无法创建时退回单独的线程：任务仍然执行，只是不再保证先后。
        self.disk.ordered = None;
        if worker.is_err() {
            winc_editor::background::spawn_blocking(task);
        } else if let Err(mpsc::SendError(task)) = queue.send(task) {
            winc_editor::background::spawn_blocking(task);
        } else {
            self.disk.ordered = Some(queue);
        }
    }

    /// 处理后台任务完成事件 `done`（见 [`App::spawn_then`]）对应的结果。
    ///
    /// 事件循环与测试中就地运行的任务都经由此处，事件与结果处理函数的对应关系只在此处定义。
    fn finished(&mut self, done: UserEvent) {
        match done {
            UserEvent::GitStatus => self.poll_git(),
            UserEvent::GitContent => self.poll_git_content(),
            UserEvent::GitCombined => self.poll_combined(),
            UserEvent::GitCommit => self.poll_commit(),
            UserEvent::GitBase => self.poll_bases(),
            UserEvent::GitOperated => self.poll_branch_ops(),
            UserEvent::RemoteConnected => self.poll_remote(),
            UserEvent::TerminalEnvironment => self.relayout(),
            UserEvent::RemoteListed => self.poll_remote_listings(),
            UserEvent::VimPathsListed => self.poll_vim_paths(),
            UserEvent::FolderListed => self.poll_folder_levels(),
            UserEvent::LinkFolderListed => self.poll_link_folders(),
            UserEvent::WatcherStarted => self.poll_watchers(),
            UserEvent::FormatPlanned => self.poll_formatting(),
            UserEvent::ToolsPlanned => self.poll_tool_plans(),
            UserEvent::ThemeImportReady => self.finish_theme_import(),
            UserEvent::FontSamplesRead => self.request_redraw(),
            UserEvent::FileWorked => self.poll_file_work(),
            UserEvent::GitMergeSides => self.poll_merge_sides(),
            UserEvent::GitLog => self.poll_log(),
            UserEvent::GitBlame => self.poll_blame(),
            UserEvent::Latex => self.poll_latex(),
            UserEvent::Reread => self.poll_rereads(),
            UserEvent::TreeScanned => self.poll_tree_scans(),
            UserEvent::RunConfigsLoaded => self.poll_run_configs(),
            UserEvent::ProjectConfigRead => self.poll_remote_projects(),
            UserEvent::ProjectIconRead => self.poll_project_icon(),
            UserEvent::TabsPrepared => self.poll_prepared_tabs(),
            UserEvent::TabsResolved(to, tabs) => {
                if let Some(from) = self.link.key {
                    self.link
                        .shared
                        .request(crate::winc::Request::MoveTabs(from, to, tabs));
                }
            }
            UserEvent::Saved => self.poll_saves(),
            UserEvent::Loaded => self.poll_loads(),
            UserEvent::HexCopied => self.poll_hex_copy(),
            UserEvent::Counted => self.poll_words(),
            UserEvent::BackedUp => self.collect_backups(false),
            UserEvent::Replaced => self.poll_replace_all(),
            UserEvent::Wrapped => self.poll_wraps(),
            UserEvent::Compared => self.poll_compares(),
            UserEvent::FilesCompared => self.poll_file_compares(),
            UserEvent::RelatedFound => self.poll_related_file(),
            other => debug_assert!(false, "{other:?} 不是后台任务做完的事件"),
        }
    }

    /// 返回本窗口的系统窗口编号；窗口尚未创建时为 `None`。
    pub(crate) fn window_id(&self) -> Option<winit::window::WindowId> {
        self.window.handle.as_ref().map(|w| w.id())
    }

    /// 返回系统窗口；还没有创建（测试中）时返回 `None`。
    pub(crate) fn system_window(&self) -> Option<&Arc<winit::window::Window>> {
        self.window.handle.as_ref()
    }

    /// 返回鼠标位置（逻辑像素）。
    pub(crate) fn mouse(&self) -> (f32, f32) {
        self.pointer.mouse
    }

    /// 是否正在用鼠标拖动（拖选文字、拖动分隔条等）。
    pub(crate) fn dragging(&self) -> bool {
        self.pointer.drag != Drag::None
    }

    /// 是否按下主修饰键：macOS 上为 ⌘，其他系统上为 Ctrl（用于单击多选、比较、打开链接）。
    pub(crate) fn command_held(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        }
    }

    /// 是否按住了「临时在新窗口打开」的修饰键（`⌘`/`Ctrl` 或 `⌥`/`Alt`）。
    pub(crate) fn new_window_held(&self) -> bool {
        self.command_held() || self.pointer.modifiers.alt_key()
    }

    /// 设置悬停目标。
    ///
    /// 目标是带提示的按钮时记录悬停开始的时刻，悬停足够久后才显示提示。
    pub(super) fn set_hover(&mut self, hover: Hover) {
        // 窗口内的提示框或菜单覆盖在上方时，下方的部件均不视为悬停（`hover_at` 同样如此）。
        let hover = if self.modal_open() {
            Hover::None
        } else {
            hover
        };
        if hover == self.pointer.hover {
            return;
        }

        // 鼠标进入标题指示条时开始计时，满 `TOC_HOVER_DELAY` 后由 `tick` 展开标题列表；
        // 在指示条与列表之间移动不重新计时。
        let toc = |h: Hover| {
            matches!(
                h,
                Hover::MarkdownToc(_) | Hover::Scrollbar(Scrollbar::MarkdownToc)
            )
        };
        if toc(hover) != toc(self.pointer.hover) {
            // 鼠标离开时收起已展开的列表。
            if self.preview.markdown.toc_shown {
                self.preview.markdown.toc_close = self.clock(animation::TOC_FADE);
            }
            self.preview.markdown.toc_rest = toc(hover).then(Instant::now);
            self.preview.markdown.toc_shown = false;
            let glow = self.clock(animation::TOC_GLOW);
            self.preview.markdown.toc_glow = glow.map(|clock| (toc(hover), clock));
        }
        if self.move_history_card(self.pointer.hover, hover) {
            self.pointer.hover = hover;
            self.request_redraw();
            return;
        }
        if hover != self.pointer.hover {
            self.leave_tooltip();
        }
        self.pointer.hover = hover;
        if let Hover::InlineBlame(line) = hover {
            self.request_inline_blame_message(line);
        }
        let dismissed =
            self.overlays.tooltip.lsp_dismissed && matches!(hover, Hover::LspDiagnostic(_));
        let recent_row = matches!(hover, Hover::PickerRow(_)) && self.overlays.picker.folders();
        // 行尾追溯卡片只由鼠标移动开始计时（见 `App::restart_blame_hover`）：标注随光标移到静止的
        // 指针下时不弹出，并记录起始坐标过滤点击后的微抖。
        let inline_blame = matches!(hover, Hover::InlineBlame(_));
        let dismissed = dismissed || inline_blame;
        self.overlays.tooltip.blame_anchor = inline_blame.then_some(self.mouse());
        let tipped = hover.has_tooltip() || recent_row || self.page_tip().is_some();
        self.overlays.tooltip.since = (tipped && !dismissed).then(Instant::now);
        self.overlays.tooltip.pointer_x = self.mouse().0;
        self.overlays.tooltip.shown = false;
        self.request_redraw();
    }

    /// 立即取消待显示和已显示的悬停提示（点击鼠标、弹出菜单等交互时调用）。
    pub(in crate::app) fn dismiss_tooltip(&mut self) {
        self.overlays.tooltip.since = None;
        self.overlays.tooltip.shown = false;
        self.overlays.tooltip.leaving = None;
    }

    /// 结束所有进行中的拖动。
    ///
    /// 按住鼠标时切换到其他应用不会收到松开事件；若不结束拖动，切回后即使未按键，
    /// 移动鼠标时分隔条、选区、滚动条和标签仍会跟随移动。
    fn drop_drags(&mut self) {
        if let Some(alert) = &mut self.overlays.alert {
            alert.armed = None;
        }
        self.cancel_tree_drag();
        self.cancel_commit_drag();
        self.cancel_tab_drag();
        self.cancel_terminal_tab_drag();
        self.cancel_markdown_block_drag();
        self.end_lsp_tip_drag();
        self.end_pointer_drag();
        self.pointer.deferred_press = None;
        self.pointer.close_pressed = None;
        self.pointer.control_pressed = None;
        self.pointer.settings_plugin_pressed = None;
        self.pointer.expand_tab = None;
        self.end_pane_hold_after_press();
    }

    fn reset_blink(&mut self) {
        self.clear_ime_empty_wait();
        self.blink.epoch = Instant::now();
        self.blink.visible = true;
    }

    /// 在每帧绘制之前推进搜索：继续搜索一个时间片（上一帧之后按键时查过的这一帧不再续查）；
    /// 等待中的跳转已有结果时执行跳转，并按搜索结果过滤行。
    pub(in crate::app) fn advance_search(&mut self) {
        self.sync_document_find();
        self.bars.search.begin_frame();
        self.preview.table_search.begin_frame();
        self.search_frame();
        self.preview.table_search.end_frame();
        self.bars.search.end_frame();
    }

    /// 当前标签在这一帧的查找，见 [`Self::advance_search`]。
    fn search_frame(&mut self) {
        // 查找条关闭时也可能有等待中的跳转：⌘G、F3 在大文件中一个时间片内没有搜到下一处；
        // Vim 层的查找在查找条关闭时同样高亮匹配。
        let searching =
            self.bars.find.open || self.bars.find.pending_jump.is_some() || self.vim_highlights();
        if searching && let Some((id, _)) = self.update_diff_find() {
            self.advance_find_jump(id);
            self.apply_line_filter();
            self.follow_find_viewport();
            return;
        }
        // 表格中的查找按单元格推进，与文本查找互不干扰。
        if self.table_find_subject()
            && (self.bars.find.open || self.preview.table_search.has_pending())
        {
            self.advance_table_search();
            return;
        }
        // 焦点在预览上时查找预览的文字。
        let preview = searching && self.markdown_focused() && self.markdown_find_doc().is_some();
        let doc = if preview {
            self.preview.markdown.find_doc.as_ref()
        } else {
            self.editor.active()
        };
        match doc {
            Some(doc) if searching => {
                self.bars.search.update(doc);

                self.advance_find_jump(doc.id);
            }
            // 标签全部关闭时，等待中的跳转作废；否则会一直按「尚未搜完」处理，每帧都继续绘制。
            None => self.bars.find.pending_jump = None,
            Some(_) => {}
        }
        self.apply_line_filter();
        if searching {
            self.follow_find_viewport();
        }
    }
}
