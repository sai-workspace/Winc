//! 应用这一层：进程里的所有窗口。
//!
//! 每个窗口一个 [`App`]（打开的目录、文档、界面状态等），本层实现 `winit` 的
//! [`ApplicationHandler`]，按窗口把事件分下去：窗口事件按 [`WindowId`]，后台任务和系统回调
//! 送回的按发出它的窗口（[`WindowKey`]），属于整个应用的事件交给当前窗口。每处理完一个事件，
//! 本层统一办理跨窗口的事情：新建窗口、切到前台（[`Request`]）、同步设置、去掉关掉的窗口。

mod dispatch;
mod open;
mod plugin_messages;
mod plugin_runs;
mod plugin_watch;
mod quit;
mod requests;
mod settings;
pub use settings::{EditorRequest, LspSettingsAction};
mod tab_windows;
pub use tab_windows::MovingTab;
mod theme_watch;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopClosed, EventLoopProxy};
use winit::window::{Window, WindowId};

use winc_config::State;
use winc_editor::Editor;

use crate::app::{App, UserEvent, font_set};
use crate::bench::Bench;
use crate::cli::Target;
use crate::instance::{AppLock, Listener};
pub(crate) use plugin_messages::PluginMessage;
use quit::Quitting;
pub use requests::{Handoff, MovedTab, Request, SettingsTarget};
use winc_theme::Themes;

/// 窗口在本进程里的编号：建 [`App`] 时就定下（那时系统窗口还没建，没有 [`WindowId`]），
/// 后台任务送回的事件靠它找回自己的窗口。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowKey(u32);

/// 事件交给谁。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recipient {
    /// 发出它的那个窗口。
    Window(WindowKey),
    /// 当前窗口：菜单栏、⌘Q、程序坞这些属于整个应用的。
    Active,
}

/// 送回事件循环的事件和它的收件窗口。
#[derive(Debug)]
pub struct Envelope {
    /// 交给哪个窗口。
    pub to: Recipient,
    /// 事件本身。
    pub event: UserEvent,
}

/// 一个窗口用的事件循环代理：发出的事件都带着收件窗口，用法和 `EventLoopProxy` 一样。
#[derive(Debug, Clone)]
pub struct WindowProxy {
    to: Recipient,
    inner: EventLoopProxy<Envelope>,
}

impl WindowProxy {
    /// 把 `event` 送回事件循环，交给这个代理的收件窗口。
    ///
    /// 事件循环已经结束时原样还回来。
    ///
    /// # Errors
    ///
    /// 事件循环已经结束时返回 [`EventLoopClosed`]，里面是没送出去的事件。
    pub fn send_event(&self, event: UserEvent) -> Result<(), EventLoopClosed<UserEvent>> {
        let envelope = Envelope { to: self.to, event };
        self.inner
            .send_event(envelope)
            .map_err(|EventLoopClosed(envelope)| EventLoopClosed(envelope.event))
    }

    /// 同一个事件循环、交给当前窗口的代理：菜单栏、⌘Q、程序坞的回调用它。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn active(&self) -> WindowProxy {
        WindowProxy {
            to: Recipient::Active,
            inner: self.inner.clone(),
        }
    }
}

/// 应用内更新的状态，设置的「关于」页显示。
///
/// macOS 上由 Sparkle 更新（`macos/updates.rs`），其他平台以 AppImage 运行或由安装包安装时由
/// 应用自己更新（`updates.rs`），其他安装方式同样检查、只提醒；没有配置更新通道时总是
/// [`UpdateState::Off`]。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// 当前版本不检查更新：没有配置更新通道、应用包中没有 Sparkle（例如 `cargo run`），或者
    /// 平台不支持。
    #[default]
    Off,
    /// 可以检查，这次运行还没有检查过。
    Idle,
    /// 正在检查。
    Checking,
    /// 上次检查时已是最新版本。
    Latest,
    /// 上次检查找到了新版本（版本号）。
    Found(String),
    /// 上次检查失败（各通道都连不上、appcast 签名不对……），带着知道的原因。
    Failed(Option<crate::web::Failure>),
    /// 正在下载找到的新版本（版本号，已下载的百分比 0 到 100）；macOS 上这一段交给 Sparkle，由它
    /// 显示进度。
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Downloading(String, u8),
    /// 新版本（版本号）已经装好（Windows 上为已下载，退出时安装），重新启动后生效。
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Ready(String),
    /// 下载或安装失败（原因）；状态栏上仍提示有新版本，点击后重新下载。
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    InstallFailed(String),
}

/// 文件树里复制的远端文件（[`Shared::remote_copy`]）。
///
/// 复制时系统剪贴板里写入 `text`；粘贴时剪贴板里仍是这段文字才取 `paths`，被其他程序或别的
/// 复制替换后不再取，也就不会把替换后的内容当成这次复制的文件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCopy {
    /// 复制的各项（虚拟路径）。
    pub paths: Vec<PathBuf>,
    /// 复制时写进系统剪贴板的文字：各项在远端主机上的路径，每行一个。粘贴到终端、聊天窗口时
    /// 得到的就是这些路径。
    pub text: String,
}

impl RemoteCopy {
    /// 剪贴板里读到的文字 `text` 是否还是复制时写入的那段（Windows 上换行可能读回为 `\r\n`）。
    pub fn holds(&self, text: &str) -> bool {
        text == self.text || text.replace("\r\n", "\n") == self.text
    }
}

type PluginFsOp = (
    Option<WindowKey>,
    String,
    Box<dyn FnOnce() -> Result<crate::app::plugins::PluginOperation, String> + Send>,
);

#[derive(Default)]
struct PendingPluginFs(RefCell<Vec<PluginFsOp>>);

impl std::fmt::Debug for PendingPluginFs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PendingPluginFs")
            .field(&self.0.borrow().len())
            .finish()
    }
}

/// 各窗口共用的一点状态：窗口通过它知道别的窗口开着什么、请本层做事、共用剪切的文件。
///
/// 只在界面线程上用。配置、主题、最近列表不在这里：每个窗口各存一个副本，由 [`Winc`]
/// 同步（见 [`Winc::sync_config`]）。
#[derive(Debug, Default)]
pub struct Shared {
    /// 本次运行中已经给出启用提示的项目和服务器。
    pub(crate) lsp_asked: RefCell<std::collections::HashSet<String>>,
    /// 各窗口共用的语言服务器进程：每个根目录和命令只启动一个进程。
    pub(crate) lsp: Rc<RefCell<crate::app::lsp::Hub>>,
    /// 各窗口共同使用的语言服务器许可。
    pub(crate) lsp_policy: crate::app::lsp::Policy,
    /// 各窗口共用的官方插件安装进度。
    pub(crate) official: crate::app::plugins::OfficialInstalls,
    /// 各窗口共用的保存后命令运行记录。
    pub(crate) plugin_save_runs: RefCell<crate::app::plugins::save_commands::SaveRuns>,
    /// 各窗口打开的目录；每处理完一个事件刷新一次。
    roots: RefCell<Vec<(WindowKey, PathBuf)>>,
    /// 各窗口加入工作区的附加目录；与 `roots` 一同刷新。
    extra: RefCell<Vec<(WindowKey, PathBuf)>>,
    /// 各窗口打开的项目文件；每处理完一个事件刷新一次。
    projects: RefCell<Vec<(WindowKey, PathBuf)>>,
    /// 各窗口已打开文档的路径（各窗口文档记录的写法，见 `Editor::document_path`）；每处理完
    /// 一个事件刷新一次。
    documents: RefCell<Vec<(WindowKey, PathBuf)>>,
    /// 各窗口中尚未保存的插件文件页面所属插件；每处理完一个事件刷新一次。
    dirty_plugin_pages: RefCell<Vec<(WindowKey, String)>>,
    pending_plugin_fs: PendingPluginFs,
    /// 正在执行目录替换/删除的插件及其引用计数，期间禁止重新启动进程。
    fs_locked_plugins: RefCell<std::collections::HashMap<String, usize>>,
    /// 窗口的个数（含关着、等着从程序坞叫回来的窗口）。
    count: Cell<usize>,
    requests: RefCell<Vec<Request>>,
    /// 文件树里剪切的各项：剪贴板里还是这些文件时，粘贴到文件树是把它们移过去（之后清掉）。
    ///
    /// 在一个窗口里剪切、到另一个窗口里粘贴也是移动，所以各窗口共用。
    pub cut_files: RefCell<Vec<PathBuf>>,
    /// 文件树里复制或剪切的远端文件。系统剪贴板的文件列表只能放本机文件，这些文件记在这里，
    /// 系统剪贴板里写的是它们在远端主机上的路径（见 [`RemoteCopy`]）。
    ///
    /// 在一个窗口里复制、到另一个窗口里粘贴也要认得，所以各窗口共用。
    pub remote_copy: RefCell<Option<RemoteCopy>>,
    /// 剪贴板的写入序号（见 `Clipboard::share_writes`）：在一个窗口中复制的内容使其他窗口中
    /// 尚未完成的复制图片失效，所以各窗口共用。
    pub clipboard_writes: Arc<AtomicU64>,
    /// 最近一次连接时在后台读好的远端项目文件；界面线程上不读取远端文件（见
    /// `App::folder_target`）。
    ///
    /// 项目可能在新窗口中打开，新窗口同样要用，所以各窗口共用。
    pub(crate) remote_project: RefCell<Option<crate::app::workspace::project::ProjectFolders>>,
    /// 退出前是否需要询问用户：有窗口存在未保存的文档，或者终端中有程序在运行。
    ///
    /// `AppKit` 的 `⌘Q` 回调读取该值，决定直接退出还是回到事件
    /// 循环询问。
    pub ask_on_quit: Arc<AtomicBool>,
    /// 后台检查更新找到的新版本号；各窗口的状态栏都提示该版本号，点击提示后打开更新窗口。
    pub update: RefCell<Option<String>>,
    /// 应用内更新的状态。
    pub update_state: RefCell<UpdateState>,
    /// 最近生成的窗口背景图层：各窗口共用同一张，没有窗口使用时释放。
    pub wallpaper: RefCell<std::rc::Weak<crate::app::WallpaperLayer>>,
    /// 各窗口的系统窗口；窗口增减时刷新。查询光标下是哪个窗口时用。
    windows: RefCell<Vec<(WindowKey, Weak<Window>)>>,
    /// 进程是否以失败状态退出（见 [`Shared::fail_on_exit`]）。
    failed: Cell<bool>,
    /// 测试中代替系统的查询：光标下最上层的窗口；为 `None` 时照常查询（测试中没有系统窗口）。
    #[cfg(test)]
    pub cursor_window: Cell<Option<WindowKey>>,
}

/// 返回 `path` 解开符号链接后的路径。路径不存在时（例如 `winc 新目录/新文件.txt`）解开最近
/// 一个存在的上级目录，再拼上其余部分；都无法解开时原样返回。
pub(crate) fn real_path(path: &Path) -> PathBuf {
    let real = |path: &Path| winc_config::files::canonicalize(path).ok();
    let found = path
        .ancestors()
        .find_map(|up| Some(real(up)?.join(path.strip_prefix(up).ok()?)));
    found.unwrap_or_else(|| path.to_path_buf())
}

impl Shared {
    /// WSL 发行版中的文件 `path`（`\\wsl.localhost\…`）位于经连接打开的目录中时，返回它在该连接上的
    /// 路径，使它与从文件树打开的是同一个文档。`window` 有值时只看该窗口的目录。
    ///
    /// 没有连接、文件不在打开的目录中，以及 `path` 是目录或项目文件时返回 `None`。
    pub(crate) fn wsl_project_file(
        &self,
        path: &Path,
        window: Option<WindowKey>,
    ) -> Option<PathBuf> {
        let place = winc_editor::wsl::locate_here(path)?;
        let target = winc_backend::Target::wsl(&place.distro)?;
        let file = winc_backend::virtual_path(&target, place.path.as_bytes());
        let (roots, extra) = (self.roots.borrow(), self.extra.borrow());
        let inside = (roots.iter().chain(extra.iter())).any(|(key, root)| {
            window.is_none_or(|window| window == *key) && file.starts_with(root)
        });
        let opens = inside
            && winc_backend::remote::is_connected(&target)
            && winc_config::project_kind(path).is_none()
            && !winc_backend::fs::is_dir(path);
        opens.then_some(file)
    }

    /// 首次从启动状态取得许可；之后所有窗口共用同一份内存状态。
    pub(crate) fn lsp_policy(&self, state: &State) -> &RefCell<winc_config::LspState> {
        self.lsp_policy.state(&state.lsp)
    }

    /// 记下事件循环结束后进程以失败状态退出，例如 `--wait` 没有可等的标签。
    pub fn fail_on_exit(&self) {
        self.failed.set(true);
    }

    /// 事件循环结束后进程是否以失败状态退出（见 [`Shared::fail_on_exit`]）。
    pub fn fails_on_exit(&self) -> bool {
        self.failed.get()
    }

    /// 除 `except` 以外开着目录 `folder` 的窗口。
    ///
    /// 窗口记着的是打开时给的路径；写法不同时按真实路径比较（经过符号链接打开的、macOS 上
    /// `/var` 和 `/private/var`），见 [`winc_editor::same_folder`]。
    pub fn window_with(&self, folder: &Path, except: Option<WindowKey>) -> Option<WindowKey> {
        let roots = self.roots.borrow();
        let real = winc_config::files::canonicalize(folder).ok();
        let same = |root: &Path| {
            root == folder
                || real.as_ref().is_some_and(|real| {
                    winc_config::files::canonicalize(root).is_ok_and(|r| r == *real)
                })
        };
        let found = roots
            .iter()
            .find(|(key, root)| Some(*key) != except && same(root));
        found.map(|(key, _)| *key)
    }

    /// 各窗口开着的目录，连同它们规范化后的路径（[`Self::window_with`] 认作同一个目录的写法），
    /// 以及打开的项目文件：现场以项目文件为键（见 `App::session_key`）。
    pub fn open_roots(&self) -> Vec<PathBuf> {
        let roots = self.roots.borrow();
        let real = |root: &PathBuf| winc_config::files::canonicalize(root).ok();
        let roots = roots
            .iter()
            .flat_map(|(_, root)| [Some(root.clone()), real(root)]);
        let projects = self.projects.borrow();
        let projects = projects.iter().map(|(_, project)| project.clone());
        roots.flatten().chain(projects).collect()
    }

    /// 开着包含 `path` 的目录（打开的目录或加入工作区的附加目录）的窗口；有几个时（嵌套的
    /// 目录）取最里面的一个。
    pub fn window_containing(&self, path: &Path) -> Option<WindowKey> {
        let (roots, extra) = (self.roots.borrow(), self.extra.borrow());
        // 写法不同时按真实路径比较。
        let real = real_path(path);
        let inside = roots.iter().chain(extra.iter()).filter(|(_, root)| {
            path.starts_with(root)
                || winc_config::files::canonicalize(root).is_ok_and(|r| real.starts_with(r))
        });
        let deepest = inside.max_by_key(|(_, root)| root.components().count());
        deepest.map(|(key, _)| *key)
    }

    /// 返回光标所在位置最上层的、`except` 以外的本进程窗口；光标下是其他应用的窗口、桌面，或
    /// 平台不支持查询时返回 `None`。
    ///
    /// 只在 macOS 和 Windows 上查询：X11 上光标下的顶层窗口是窗口管理器的外框，Wayland 不提供
    /// 光标的全局位置。耗时与窗口数成正比，每个窗口一次系统调用。
    pub fn window_at_cursor(&self, except: Option<WindowKey>) -> Option<WindowKey> {
        #[cfg(test)]
        if let Some(key) = self.cursor_window.get() {
            return (Some(key) != except).then_some(key);
        }
        #[cfg(target_os = "macos")]
        let topmost = crate::macos::topmost_at_cursor;
        #[cfg(windows)]
        let topmost = crate::windows::topmost_at_cursor;
        #[cfg(not(any(target_os = "macos", windows)))]
        let topmost = |_: &Window| false;
        let windows = self.windows.borrow();
        let found = windows.iter().find(|(key, window)| {
            Some(*key) != except && window.upgrade().is_some_and(|window| topmost(&window))
        });
        found.map(|(key, _)| *key)
    }

    /// 除 `except` 以外是否有窗口打开了 `path`；按各窗口文档记录的路径逐字比较，不访问磁盘。
    ///
    /// 耗时与各窗口打开的文档数成正比。
    pub fn opened_elsewhere(&self, path: &Path, except: Option<WindowKey>) -> bool {
        let documents = self.documents.borrow();
        documents
            .iter()
            .any(|(key, open)| Some(*key) != except && open == path)
    }

    /// 是否还有别的窗口。
    pub fn others(&self) -> bool {
        self.count.get() > 1
    }

    /// 除 `except` 以外是否有窗口持有指定插件（`None` 表示任意插件）的未保存文件页面。
    pub(crate) fn has_other_dirty_plugin_page(
        &self,
        except: Option<WindowKey>,
        plugin: Option<&str>,
    ) -> bool {
        self.dirty_plugin_pages
            .borrow()
            .iter()
            .any(|(key, id)| Some(*key) != except && plugin.is_none_or(|p| p == id))
    }

    /// 登记一个须先在所有窗口停止指定插件进程再执行的安装或移除操作。
    pub(crate) fn queue_plugin_fs_op(
        &self,
        from: Option<WindowKey>,
        plugin: String,
        work: Box<dyn FnOnce() -> Result<crate::app::plugins::PluginOperation, String> + Send>,
    ) {
        self.pending_plugin_fs
            .0
            .borrow_mut()
            .push((from, plugin, work));
    }

    /// 记录请求 `request`，由 [`Winc`] 在处理完当前事件后执行。
    pub fn request(&self, request: Request) {
        self.requests.borrow_mut().push(request);
    }
}

/// 新建窗口使用的共享状态：配置和状态文件的位置、备份目录及主题列表。
///
/// 临时打开（`--wait`、`-`）和测量时没有，不能新建窗口。
#[derive(Debug, Clone)]
pub struct Template {
    /// 配置文件。
    pub config_path: Option<PathBuf>,
    /// 状态文件（最近目录、各目录的现场）。
    pub state_path: Option<PathBuf>,
    /// 未保存内容的备份目录。
    pub backup_root: Option<PathBuf>,
    /// 各窗口共享的主题列表。
    pub(crate) themes: Arc<Themes>,
}

/// 一个窗口和本层为它记下的东西。
struct Slot {
    key: WindowKey,
    app: App,
    /// 上次看到的配置版本（[`App::config_rev`]）：变了就是这个窗口改了设置，发给其他窗口。
    config_rev: u64,
    /// 最近一次成为当前窗口时的序号（见 [`Winc::activate`]）；从未成为当前窗口时为 0。
    active_at: u64,
}

/// 整个应用：所有窗口，和当前是哪个（最近获得焦点或按下鼠标的）。
pub struct Winc {
    /// 事件循环的代理；测试中没有事件循环，为 `None`。
    proxy: Option<EventLoopProxy<Envelope>>,
    /// 所有窗口，以及本层为它们记下的东西。
    windows: Vec<Slot>,
    /// 最近一个获得焦点或按下鼠标的窗口；属于整个应用的事件交给它。
    active: Option<WindowKey>,
    /// 窗口成为当前窗口的次数，用作 [`Slot::active_at`] 的序号。
    activations: u64,
    /// 下一个窗口的编号（[`WindowKey`] 的序号，从 0 起递增）。
    next_key: u32,
    /// 各窗口共用的状态，每个 [`App`] 都持有同一个副本的引用。
    shared: Rc<Shared>,
    /// 新建窗口用的配置和文件位置；不能新建窗口时为 `None`。
    template: Option<Template>,
    /// 用户主题目录的监视；不能新建窗口或无法监视时为 `None`。
    theme_watcher: Option<theme_watch::ThemeWatcher>,
    /// 上一次读取主题目录时的问题，内容不变时不重复提示。
    theme_problems: Vec<String>,
    plugin_watcher: Option<plugin_watch::PluginWatch>,
    plugin_catalog: Option<Arc<crate::app::plugins::PluginCatalog>>,
    /// 正在进行的退出：当前在问的窗口和还没问的窗口；没有在退出时为 `None`。
    quitting: Option<Quitting>,
    /// 现场已经记下、窗口已经隐藏，进程只在等语言服务器退出（见 [`Winc::leave_screen`]）。
    left_screen: bool,
    /// 等之后启动的 `winc` 交来的目录和文件（见 `instance`）；持有锁时在整个应用的套接字上
    /// 等，否则只等本进程终端中的 `winc --wait`。不能新建窗口时没有。
    launches: Option<(Listener, Option<AppLock>)>,
    /// 文件树中拖动的各项此刻经过的其他窗口（见 [`Request::DragOver`]）；没有时为 `None`。
    dragged_over: Option<WindowKey>,
    /// 运行期间上一次记入状态文件的窗口目录与无目录窗口现场（见 [`Winc::record_windows`]）。
    recorded_windows: Option<quit::RecordedWindows>,
}

impl Winc {
    /// 事件循环结束后进程是否以失败状态退出（见 [`Shared::fail_on_exit`]）。
    pub fn fails_on_exit(&self) -> bool {
        self.shared.fails_on_exit()
    }

    /// 创建还没有窗口的应用；`proxy` 是事件循环的代理（测试中为 `None`），`template` 是新建
    /// 窗口用的（没有时不能新建窗口）。
    pub fn new(proxy: Option<EventLoopProxy<Envelope>>, template: Option<Template>) -> Winc {
        Winc {
            proxy,
            windows: Vec::new(),
            active: None,
            activations: 0,
            next_key: 0,
            shared: Rc::default(),
            template,
            theme_watcher: None,
            theme_problems: Vec::new(),
            plugin_watcher: None,
            plugin_catalog: None,
            quitting: None,
            left_screen: false,
            launches: None,
            dragged_over: None,
            recorded_windows: None,
        }
    }

    /// 开始等待之后启动的 `winc`（见 `instance`）。
    ///
    /// `lock` 是启动时已拿到的整个应用的锁（见 [`crate::instance::claim`]）。没有时，`shared`
    /// 为真则再尝试获取。持有锁时在整个应用的套接字上等，否则只在本进程自己的套接字上等本进程
    /// 终端中的 `winc --wait`。不能新建窗口（临时打开、测量）或没有事件循环时不等。
    pub fn listen_for_launches(&mut self, shared: bool, lock: Option<AppLock>) {
        let (Some(_), Some(proxy)) = (&self.template, self.proxy.clone()) else {
            return;
        };
        let open = move |launch, answer| {
            let event = UserEvent::Launched(Box::new(launch), answer);
            let _ = proxy.send_event(Envelope {
                to: Recipient::Active,
                event,
            });
        };
        let lock = lock.or_else(|| shared.then(AppLock::acquire).flatten());
        let listener = match lock {
            Some(_) => Listener::bind_app(open),
            None => Listener::bind_own(open),
        };
        self.launches = listener.map(|listener| {
            listener.advertise();
            (listener, lock)
        });
    }

    /// 启动时把上次退出时其他窗口开着的目录 `folders` 也各开一个窗口（还在的），最后把第一个
    /// 窗口（上次的当前窗口）切回前台。远端的目录此时没有连接，无法判断是否还在，由窗口在后台
    /// 连接后打开。
    ///
    /// 第一个窗口在开始页上时（上次的当前窗口没开目录），第一个目录就开在它里面，不多留一个空
    /// 窗口。它有单独打开的文件或正在连接远端目录时不占用。新窗口在事件循环开始以后建。
    pub fn restore_windows(&mut self, folders: &[PathBuf]) {
        let Some(slot) = self.windows.first_mut() else {
            return;
        };
        let first = slot.key;
        let root = slot.app.editor.root().map(Path::to_path_buf);
        let mut folders = folders
            .iter()
            .filter(|f| {
                let opens = match winc_backend::locate(f) {
                    Some(at) => slot.app.target_allowed(&at.target),
                    None => {
                        winc_backend::fs::is_dir(f) || crate::app::workspace::project::is_project(f)
                    }
                };
                opens && Some(*f) != root.as_ref()
            })
            .collect::<Vec<_>>()
            .into_iter()
            .peekable();
        if slot.app.is_blank()
            && !slot.app.is_remote_window()
            && let Some(folder) = folders.next()
        {
            slot.app.open_folder_now(folder);
        }
        if folders.peek().is_none() {
            return;
        }
        for folder in folders {
            self.shared.request(Request::RestoreWindow(folder.clone()));
        }
        self.shared.request(Request::Focus(first, None));
    }

    /// 为下一个窗口取一个编号和发事件用的代理；建好 [`App`] 以后用 [`Winc::add`] 加进来。
    ///
    /// 没有事件循环（测试中）时没有代理。
    pub fn reserve(&mut self) -> (WindowKey, Option<WindowProxy>) {
        let key = WindowKey(self.next_key);
        self.next_key += 1;
        let proxy = self.proxy.as_ref().map(|inner| WindowProxy {
            to: Recipient::Window(key),
            inner: inner.clone(),
        });
        (key, proxy)
    }

    /// 加入编号为 `key` 的窗口，接上共用的状态；第一个窗口同时是当前窗口。
    pub fn add(&mut self, key: WindowKey, mut app: App) {
        if let Some(source) = self.active_key().and_then(|key| self.by_key(key)) {
            app.config_notice(source.user_config_problems());
            app.inherit_config(source);
        }
        app.link.key = Some(key);
        app.link.shared = Rc::clone(&self.shared);
        self.shared.lsp_policy(&app.state);
        if app.plugins_wanted()
            && let Some(catalog) = &self.plugin_catalog
        {
            app.receive_plugins(Some(Arc::clone(catalog)));
        }
        app.ask_on_quit = Arc::clone(&self.shared.ask_on_quit);
        (app.clipboard).share_writes(Arc::clone(&self.shared.clipboard_writes));
        self.active.get_or_insert(key);
        let config_rev = app.store.config_rev;
        self.windows.push(Slot {
            key,
            app,
            config_rev,
            active_at: 0,
        });
        self.refresh_shared();
    }

    /// 编号为 `key` 的窗口。
    fn by_key(&mut self, key: WindowKey) -> Option<&mut App> {
        let found = self.windows.iter_mut().find(|slot| slot.key == key);
        found.map(|slot| &mut slot.app)
    }

    /// 系统窗口为 `id` 的窗口的编号。
    fn key_of(&self, id: WindowId) -> Option<WindowKey> {
        let found = self
            .windows
            .iter()
            .find(|slot| slot.app.window_id() == Some(id));
        found.map(|slot| slot.key)
    }

    /// 事件 `to` 指的窗口：当前窗口不在了（关掉了）时交给第一个。
    fn recipient(&mut self, to: Recipient) -> Option<&mut App> {
        let key = match to {
            Recipient::Window(key) => key,
            Recipient::Active => self.active_key()?,
        };
        self.by_key(key)
    }

    /// 把 `key` 设为当前窗口，并记下这次成为当前窗口的序号。
    fn activate(&mut self, key: WindowKey) {
        self.shared.lsp.borrow_mut().focus(Some(key));
        self.active = Some(key);
        self.activations += 1;
        if let Some(slot) = self.windows.iter_mut().find(|slot| slot.key == key) {
            slot.active_at = self.activations;
        }
    }

    /// 当前窗口；已经关掉时取第一个窗口。
    fn active_key(&self) -> Option<WindowKey> {
        let alive = |key: &WindowKey| self.windows.iter().any(|slot| slot.key == *key);
        self.active
            .filter(alive)
            .or(self.windows.first().map(|slot| slot.key))
    }

    /// 最近活跃的主编辑窗口（排除独立设置窗口）；`visible_only` 为真时仅匹配未隐藏窗口。
    pub(super) fn recent_editor_key(&self, visible_only: bool) -> Option<WindowKey> {
        let active = self.active_key();
        self.windows
            .iter()
            .filter(|slot| {
                !slot.app.is_settings_window() && (!visible_only || !slot.app.window.hidden)
            })
            .max_by_key(|slot| (Some(slot.key) == active, slot.active_at))
            .map(|slot| slot.key)
    }

    /// 最近活跃的主编辑窗口（含隐藏窗口）。
    pub(super) fn active_editor_key(&self) -> Option<WindowKey> {
        self.recent_editor_key(false)
    }

    /// 各窗口下一次要醒来的时刻里最早的一个。
    fn next_wake(&mut self) -> Option<Instant> {
        let lsp = self.shared.lsp.borrow_mut().stop_idle(Instant::now());
        self.deliver_lsp();
        let wakes = self.windows.iter_mut().filter_map(|slot| slot.app.tick());
        wakes.chain(lsp).min()
    }
}

impl ApplicationHandler<Envelope> for Winc {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        for slot in &mut self.windows {
            slot.app.resumed(event_loop);
        }
        self.sync_plugin_watch();
        self.after_event(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, envelope: Envelope) {
        match envelope.event {
            UserEvent::Launched(launch, answer) => self.launched(event_loop, *launch, answer),
            UserEvent::Opened(targets) => self.opened(event_loop, &targets),
            // 程序坞菜单在别的应用位于前台时也能用，新建后还要把窗口切到前台。
            UserEvent::NewWindow => {
                let key = self.new_window(event_loop, None, None, true);
                if let Some(app) = key.and_then(|key| self.by_key(key)) {
                    app.raise();
                }
            }
            UserEvent::UpdateFound(version) => {
                *self.shared.update.borrow_mut() = version;
                for slot in &mut self.windows {
                    slot.app.request_redraw();
                }
            }
            UserEvent::UpdateState(state) => {
                let failed = match &state {
                    UpdateState::InstallFailed(error) => Some(error.clone()),
                    _ => None,
                };
                let already_failed = matches!(
                    *self.shared.update_state.borrow(),
                    UpdateState::InstallFailed(_)
                );
                *self.shared.update_state.borrow_mut() = state;
                if let Some(error) = failed
                    && !already_failed
                    && let Some(app) = self.active_editor_key().and_then(|key| self.by_key(key))
                {
                    app.notify(
                        crate::app::NoticeKind::Error,
                        winc_i18n::t!("settings-updates-install-failed", error = error.as_str()),
                    );
                }
                for slot in &mut self.windows {
                    slot.app.request_redraw();
                }
            }
            // Windows 的每个窗口都会收到系统广播，门户则只发一次。
            UserEvent::SystemThemeChanged(theme) if cfg!(windows) => {
                if let Some(app) = self.recipient(envelope.to) {
                    app.system_theme_changed(theme);
                }
            }
            UserEvent::SystemThemeChanged(theme) => {
                for slot in &mut self.windows {
                    slot.app.system_theme_changed(theme);
                }
            }
            UserEvent::WindowControlsChanged(controls) => {
                for slot in &mut self.windows {
                    slot.app.set_window_controls(controls.clone());
                }
            }
            // 语言服务器由各窗口共用：取出事件后在收尾时交给各窗口。
            UserEvent::Lsp(wake) => self.shared.lsp.borrow_mut().drain(Some(wake)),
            UserEvent::LspInstallChecked(result) => self.lsp_install_checked(envelope.to, &result),
            UserEvent::PluginCommandFinished(done) => {
                self.plugin_command_finished(event_loop, envelope.to, done);
            }
            UserEvent::PluginsLoaded(started, seq, catalog) => {
                self.apply_plugins(started, seq, catalog)
            }
            UserEvent::RefreshPlugins => drop(self.refresh_plugin_watch()),
            UserEvent::OfficialPlugin(id, outcome, notify) => {
                self.official_plugin_checked(envelope.to, id, outcome, notify);
            }
            UserEvent::PluginOperation(result) => {
                self.deliver_plugin_operation(envelope.to, None, *result);
            }
            UserEvent::PluginFsOperation(plugin, result) => {
                self.deliver_plugin_operation(envelope.to, Some(&plugin), *result);
            }
            UserEvent::ThemesLoaded(started, loaded) => {
                self.apply_theme_reload(started, loaded.0, loaded.1);
            }
            // 连接由各窗口共用，每个窗口都处理。
            UserEvent::RemoteShells => {
                for slot in &mut self.windows {
                    slot.app.user_event(event_loop, UserEvent::RemoteShells);
                }
            }
            // 设置是各窗口同步的，看哪个窗口都一样。
            UserEvent::UpdateTick => {
                let on = self
                    .windows
                    .first()
                    .is_some_and(|slot| slot.app.config.update_auto_check != Some(false));
                #[cfg(target_os = "macos")]
                if on {
                    crate::macos::check_for_updates(false);
                }
                #[cfg(not(target_os = "macos"))]
                if on
                    && !matches!(
                        *self.shared.update_state.borrow(),
                        UpdateState::InstallFailed(_)
                    )
                {
                    crate::updates::check();
                }
            }
            UserEvent::PluginSecrets(done) => self.secrets_done(event_loop, envelope.to, done),
            event => {
                // 发出事件的窗口已经关掉了：后台任务的结果没有窗口接收，直接丢弃。
                if let Some(app) = self.recipient(envelope.to) {
                    app.user_event(event_loop, event);
                }
            }
        }
        self.after_event(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(key) = self.key_of(id) else {
            return;
        };
        // 右键菜单可以在没有焦点的窗口上弹出，菜单项选中的结果交给当前窗口：按下鼠标的窗口
        // 也算当前窗口，菜单的结果才回到弹出它的那个窗口。
        if matches!(
            event,
            WindowEvent::Focused(true)
                | WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                }
        ) {
            self.activate(key);
        }
        // 光标同一时刻只位于一个窗口上：某个窗口在光标处位于最上层并收到移动时，其余仍认为光标
        // 在内的窗口按光标离开处理。被遮挡的窗口不一定再收到移动或离开事件。
        if matches!(event, WindowEvent::CursorMoved { .. })
            && self.by_key(key).is_some_and(|app| app.under_cursor())
        {
            for slot in &mut self.windows {
                if slot.key != key && slot.app.cursor_inside() {
                    slot.app.cursor_left();
                }
            }
        }
        if let Some(app) = self.by_key(key) {
            app.window_event(event_loop, id, event);
        }
        self.after_event(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let wake = self.next_wake();
        let ask = self.windows.iter().any(|slot| slot.app.asks_before_quit());
        self.shared.ask_on_quit.store(ask, Ordering::Relaxed);
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // 隐藏窗口时已经记过现场的不再写入：其间启动的新进程可能已经更新状态文件。
        if !self.left_screen {
            self.record_exit();
        }
        winc_backend::remote::stop_port_forwards();
    }
}

#[cfg(test)]
mod tests;
