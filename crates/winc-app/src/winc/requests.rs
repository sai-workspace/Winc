//! 【窗口管理】【窗口请求】定义窗口间传递的操作和文档交接数据。

use super::*;

/// 打开独立设置窗口时的目标位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsTarget {
    /// 打开设置（如已打开则切到前台）。
    Default,
    /// 打开并切到指定分类页。
    Page(winc_layout::SettingsPage),
    /// 打开并定位到指定设置项。
    Setting(winc_layout::Setting),
    /// 打开并切到指定插件详情页。
    Plugin(usize),
    /// 打开插件市场，并以给出的文字搜索。
    Marketplace(String),
    /// 打开「快捷键」页并直接开始编辑指定命令的快捷键。
    Shortcut(winc_keymap::RowId),
}

/// 窗口要本层代做的事：新建窗口、切换到其他窗口等窗口自身无法完成的操作，先记录下来，
/// 由 [`Winc`] 在处理完当前事件后执行。
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// 新建一个窗口；带目录时在里面打开它，目录已经开在某个窗口里时切到那个窗口。
    NewWindow(Option<PathBuf>),
    /// 新建一个窗口并在其中打开指定文件。
    NewWindowFile(PathBuf),
    /// 打开或聚焦全局单例的独立「设置」窗口。
    OpenSettings(SettingsTarget),
    /// 设置窗口撤销了某个（或全部）Git 仓库的信任，同步通知所有打开的编辑窗口立即生效。
    GitUntrust(Option<PathBuf>),
    /// 从独立设置窗口把语言服务器操作交给编辑窗口。
    LspFromSettings(WindowKey, Option<WindowKey>, LspSettingsAction),
    /// 从独立设置窗口把操作交给最近活跃的主编辑窗口。
    InEditor(EditorRequest),
    /// 【Agent】【打开对话】独立设置窗口将 Bot 标识交给主编辑窗口。
    OpenBotChat(String),
    /// 「打开」面板选中了不在本窗口目录中的文件，按 [`Winc::window_for`] 另选窗口打开它。
    OpenOutside(PathBuf),
    /// 新建一个窗口，把窗口 `.0` 交出的文档 `.1` 放进去；不能新建窗口时交还窗口 `.0`。
    MoveToNewWindow(WindowKey, Handoff),
    /// 新建一个窗口，把复制出的文档副本放进去。
    CopyToNewWindow(Handoff),
    /// 在来源窗口列出可接收所选文档的其他编辑器窗口。
    PickTabWindow(WindowKey, Vec<winc_editor::DocumentId>),
    /// 将来源窗口中仍然打开的文档移入目标窗口。
    MoveTabs(WindowKey, WindowKey, Vec<MovingTab>),
    /// 启动时为上次开着的目录新建窗口：用该目录记下的大小和位置，不相对当前窗口错开。
    RestoreWindow(PathBuf),
    /// 把窗口 `.0` 切到前台（它开着要打开的目录）；有激活令牌 `.1` 时凭它切换（Wayland）。
    Focus(WindowKey, Option<String>),
    /// 窗口 `.0` 修改了最近列表（见 `App::change_recent`）：其他窗口做同样的修改。
    Recent(Option<WindowKey>, crate::app::RecentChange),
    /// 通知其他窗口更新语言服务器项目的自动启动例外。
    LspProjectsExcluded(Option<WindowKey>, Vec<PathBuf>),
    /// 窗口 `.0` 修改了插件权限批准或来源记录，立即同步到其他窗口。
    PluginGrantsChanged(Option<WindowKey>),
    /// 窗口 `.0` 已加载新的插件安全风险清单，立即刷新其他窗口以停用被封禁插件。
    RiskFeedLoaded(Option<WindowKey>),
    /// 独立设置窗口请求所有编辑窗口重启指定代码插件。
    RestartCodePlugin(String),
    /// 窗口 `.0` 中的安装命令在目录 `.1` 所在的主机上运行结束：其他窗口刷新查找程序所用的
    /// `PATH`，并重新查找插件页的程序。
    ProgramsInstalled(Option<WindowKey>, PathBuf),
    /// 文件或目录从 `.0` 移到了 `.1`（在一个窗口剪切、到另一个窗口粘贴）：各窗口里打开的
    /// 文件、最近的文件、文件树跟着更新。
    Moved(PathBuf, winc_backend::fs::Destination),
    /// 文件树中拖动的各项 `.1` 此刻经过窗口 `.0`，`.2` 为是否按着 `⌥` 复制：该窗口标出落点。
    /// `.0` 为 `None` 时不在任何其他窗口上，之前经过的窗口不再标出落点。
    DragOver(Option<WindowKey>, Vec<PathBuf>, bool),
    /// 在窗口 `.0` 上松开了文件树中拖动的各项 `.1`，`.2` 为是否按着 `⌥` 复制：由该窗口按落点
    /// 放下（见 [`App::drop_dragged_in`]）。
    DropOn(WindowKey, Vec<PathBuf>, bool),
    /// 把插件的消息交给它在其他窗口中的进程。
    PluginMessage(PluginMessage),
}

/// 移到其他窗口的一个文档，和对它的标签的 `--wait` 等待。
pub struct MovedTab {
    pub(crate) document: winc_editor::Document,
    pub(crate) wait: crate::app::TabWait,
}

/// 从一个窗口移到另一个窗口的文档（见 [`Request::MoveToNewWindow`]）。
///
/// 文档不能复制：各份请求共享同一批文档，由接收的窗口取走一次。两份相等当且仅当是同一批。
#[derive(Clone)]
pub struct Handoff(Rc<RefCell<Vec<MovedTab>>>);

impl Handoff {
    /// 交出 `documents`。
    pub fn new(documents: Vec<MovedTab>) -> Handoff {
        Handoff(Rc::new(RefCell::new(documents)))
    }

    /// 取走交出的文档；再取时为空。
    pub fn take(&self) -> Vec<MovedTab> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

impl std::fmt::Debug for Handoff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Handoff")
            .field(&self.0.borrow().len())
            .finish()
    }
}

impl PartialEq for Handoff {
    fn eq(&self, other: &Handoff) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Handoff {}
