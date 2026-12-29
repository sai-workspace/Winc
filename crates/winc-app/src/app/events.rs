//! 应用事件循环消息类型。
use crate::app::RecentChange;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use super::{
    DocumentId, OverwriteChoice, Pick, SaveChoice, ToolAnswer, WindowControls, debug, git, lsp,
    plugins, remote, settings, terminal, workspace,
};
use winc_config::State;
use winc_theme::Themes;
use winit::window::Theme;

/// 后台线程和系统回调（面板、菜单、提示框）送回事件循环的事件。
#[derive(Debug)]
pub enum UserEvent {
    /// 已在后台解析待移动文档的路径。
    TabsResolved(crate::winc::WindowKey, Vec<crate::winc::MovingTab>),
    /// 语言服务器有事件等待本窗口处理。
    Lsp(u64),
    /// 后台完成服务器查找、项目估算或进程采样。
    LspTask(Box<lsp::Background>),
    /// 终端安装结束后，在原主机重新检查语言服务器。
    LspInstallChecked(lsp::Installed),

    /// 打开或另存为面板已关闭；取消时路径为 `None`。
    Picked(Pick, Option<PathBuf>),
    /// 插件请求的打开面板已关闭：选中的路径，取消时为空，面板不可用时为原因（没有桌面门户时
    /// 原因为 `None`）。
    PluginFiles(
        Box<crate::app::plugins::code::FilesAsk>,
        Result<Vec<PathBuf>, Option<String>>,
    ),
    /// 后台启动浏览器的结果以及打开网页时是否有未保存的修改。
    BrowserOpened(std::io::Result<()>, bool),
    /// 后台检查远端终端链接是否为目录的结果。
    TerminalLinkResolved(PathBuf, bool),
    /// 后台准备远端项目配置文件（`.winc/config.json`）的结果：成功时指示是否为新建，失败时为原因。
    ProjectConfigReady(PathBuf, Result<bool, String>),
    /// 全局搜索产生了新结果，或已搜索完成。
    Searched,
    /// 快速打开的文件索引已建好。
    Indexed,
    /// macOS 上按下 ⌘Q（或程序坞中的「退出」）。
    ///
    /// 系统侧的退出已被取消，由事件循环按关闭窗口的规则处理。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    QuitRequested,
    /// 菜单栏的「设置…」（或 ⌘,）被触发；设置已打开时关闭设置。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    OpenSettings,
    /// macOS 输入法未通过键盘事件派发的文本。
    #[cfg(target_os = "macos")]
    NativeText(String),
    /// `AppKit` 直接触屏接触点，位置为内容视图内的物理像素。
    #[cfg(target_os = "macos")]
    DirectTouch(winit::event::Touch),
    /// macOS 上在指针处查询释义（三指轻点）。
    #[cfg(target_os = "macos")]
    LookUp,
    /// 菜单栏的「更新日志」被触发。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    OpenReleaseNotes,
    /// 菜单栏的「安装 winc 命令…」被触发。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    InstallShellCommand,
    /// macOS 上全屏过渡中红绿灯的位置发生变化（见 `crate::macos::TrafficLights`），
    /// 需要重新计算布局并重绘。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    TrafficLightsMoved,
    /// 窗口外观变化后重新摆放红绿灯。
    #[cfg(target_os = "macos")]
    RepositionTrafficLights,
    /// 询问是否将应用移到「应用程序」文件夹（见 `crate::macos::install`）；在窗口显示后处理，
    /// 提示框依附于窗口。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    OfferMoveToApplications,
    /// 「移到「应用程序」文件夹」提示框中的选择：是否移动，以及是否勾选「不再询问」。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    MoveToApplications(bool, bool),
    /// 选择面板无法打开：参数为对应的选择与原因（没有桌面门户时原因为 `None`）。
    ///
    /// 仅出现在通过桌面门户选择文件的平台上。
    #[cfg(all(unix, not(target_os = "macos")))]
    PickFailed(Pick, Option<String>),
    /// 后台已取回更新日志（整理好的 Markdown）；请求失败或内容格式不符时为 `None`。
    ReleaseNotes(Option<String>),
    /// 后台检查更新发现了新版本（参数为版本号），或状态栏上的更新提示需要收起（`None`）。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    UpdateFound(Option<String>),
    /// 定时检查更新的时刻已到；设置中开启自动检查时执行检查。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    UpdateTick,
    /// 应用内更新的状态发生变化。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    UpdateState(crate::winc::UpdateState),
    /// X11、Wayland 上系统的深浅色外观变了（见 `crate::color_scheme`），或 Windows 上系统设置
    /// 变化后读到了当前的外观。门户通知全部窗口，Windows 只通知收到消息的窗口。
    #[cfg_attr(
        not(any(windows, all(unix, not(target_os = "macos")))),
        allow(dead_code)
    )]
    SystemThemeChanged(Theme),
    /// 其他程序把文件拖进窗口的进展，由窗口自己的放下目标发出（见 `crate::windows::FileDrop`）。
    #[cfg(windows)]
    FileDrag(crate::windows::FileDrag),
    /// Windows 顶栏标签区空白处双击，开启 `editor.newFileOnDoubleClick` 时新建未命名文件。
    #[cfg(windows)]
    TitleBarNewFile,
    /// X11 输入法的消息已到达（见 `crate::x11::xim`）。
    #[cfg(all(unix, not(target_os = "macos")))]
    InputMethod,
    /// Linux 上桌面的窗口按钮排布变了，参数是新的排布（见 `crate::gnome`）。
    #[cfg_attr(not(all(unix, not(target_os = "macos"))), allow(dead_code))]
    WindowControlsChanged(WindowControls),
    /// 后台读取主题目录的开始时刻、主题列表和读取中遇到的问题。
    ThemesLoaded(Instant, Box<(Themes, Vec<String>)>),
    /// 后台已读取本机插件目录（含启动时刻与刷新序号）。
    PluginsLoaded(Instant, u64, Arc<plugins::PluginCatalog>),
    /// 本机插件目录需要重新读取。
    RefreshPlugins,
    /// 后台安装标识为首项的官方插件的结果，末项为失败时是否提示用户。
    OfficialPlugin(&'static str, plugins::OfficialOutcome, bool),
    /// 后台插件命令已结束。
    PluginCommandFinished(Box<plugins::background::PluginCommandFinished>),
    /// 后台插件命令运行途中有了待写入输出记录的行。
    PluginCommandOutput,
    /// 代码插件的进程有消息等待处理，值为插件标识。
    CodePlugin(String),
    /// 后台已启动代码插件的进程，或确认无法启动。
    CodePluginStarted(Box<plugins::code::CodeStarted>),
    /// 凭据线程已完成插件机密设置的读写。
    PluginSecrets(Box<plugins::secrets::SecretsDone>),
    /// 项目根目录的名称表已读出。
    PluginRootEntries(Box<plugins::RootEntries>),
    /// 大文件的主选区已读出。
    PluginLargeSelection(plugins::LargeSelection),
    /// 插件按钮的图标已栅格化。
    PluginIcons(plugins::IconResult),
    /// 后台已读取当前项目中的插件设置。
    ProjectPlugins(Box<plugins::ProjectPlugins>),
    /// 后台已读出用户或项目的片段文件。
    SnippetFiles(Box<plugins::SnippetFiles>),
    /// 窗口中的插件词法状态已改变。
    PluginSyntaxChanged,
    /// 用户已确认插件的权限。
    PluginApproved(Box<plugins::PluginApproval>),
    /// 后台已检查选中的安装来源。
    PluginPrepared(Box<Result<plugins::PluginFound, String>>),
    /// 用户已确认替换已安装的插件。
    PluginReplace(Box<plugins::InstallPlugin>),
    /// 用户已确认移除插件。
    PluginRemove(PathBuf),
    /// 后台已完成插件目录中的操作。
    PluginOperation(Box<Result<plugins::PluginOperation, String>>),
    /// 后台已完成加锁的插件目录操作（完成后释放对应插件的 FS 锁）。
    PluginFsOperation(String, Box<Result<plugins::PluginOperation, String>>),
    /// 安装前重新取得的索引，先应用撤销记录，再下载归档。
    PluginRegistryLoaded(u64, Box<plugins::CommunityOutcome>),
    /// 后台已完成插件 Git 仓库克隆和校验。
    PluginGitFinished(u64, Box<plugins::PluginGitOutcome>),
    /// 用户已同意从 Winc 官方获取插件列表。
    CommunityPluginsAllowed,
    /// 后台已完成插件安全风险清单的拉取与验签。
    RiskFeedLoaded,
    /// 后台已完成插件举报提交。
    PluginReportFinished(Result<(), String>),
    /// 用户在安全风险警告弹窗中选择继续执行原操作。
    PluginRiskConfirmed(Box<plugins::RiskProceed>),
    /// 用户确认安装指定的已弃用版本。
    InstallDeprecated(String, String),
    /// 后台已完成社区插件列表的获取和解析。
    CommunityPluginsLoaded(u64, Box<plugins::CommunityOutcome>),
    /// 后台已完成从 Git 安装的插件的更新检查。
    PluginUpdatesChecked(Box<plugins::PluginUpdateReport>),
    /// 「全部更新」中的一个插件已结束，开始下一个。
    PluginUpdateNext,
    /// 社区插件仓库的说明已取回，或要在阅读标签中显示插件的更新日志。
    PluginDoc(Box<plugins::PluginDocEvent>),
    /// 已读取导入主题的扩展清单或配色文件。
    ThemeImportReady,
    /// 字体菜单中的一批字体名已读出字形。
    FontSamplesRead,
    /// 右键菜单中选中一项，参数是 `AppKit` 菜单项的编号（`tag`）。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    MenuCommand(isize),
    /// 延后弹出的 macOS 系统菜单（右键菜单或目录菜单）已关闭，参数是弹出时分配的序号。
    #[cfg(target_os = "macos")]
    NativeMenuClosed(u64),
    /// 菜单栏的命令菜单中选中一项，参数是菜单项的编号（见 `App::run_command_menu`）。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    CommandMenu(isize),
    /// 删除确认框中确认了删除，参数是要删除的各个路径，以及是否不经废纸篓直接删除。
    Delete(Vec<PathBuf>, bool),
    /// 已确认移到回收站的用户主题文件。等待确认时主题列表可能已经重新排序。
    DeleteTheme(PathBuf),
    /// 已确认删除的本机历史会话：后端标识、会话 ID 与展示标题。
    DeleteAgentSession {
        backend: String,
        session_id: String,
        title: String,
    },
    /// 已确认批量删除的本机历史会话，条目依次为后端、会话 ID 与标题。
    DeleteAgentSessions {
        targets: Vec<(String, String, String)>,
    },
    /// 已确认移除的本地模型供应商。
    DeleteLocalProvider { path: PathBuf, id: String },
    /// 「要保存修改吗」提示框中的一个按钮被点击。
    SaveChoice(SaveChoice),
    /// 状态栏路径的目录菜单中选中了一个文件。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    FolderItem(PathBuf),
    /// 文件树拖动后确认了「移动」：第一个参数中的各个路径移入第二个参数指定的目录；
    /// 勾选「不再询问」时第三个参数为 `true`。
    Move(Vec<PathBuf>, PathBuf, bool),
    /// 「要在哪里打开」提示框中做了选择：目录、是否在新窗口打开、是否勾选了「不再询问」。
    OpenFolderIn(PathBuf, bool, bool),
    /// 「要在哪里打开」提示框中选择了「添加到此项目」：该目录加入当前项目。
    AttachFolder(PathBuf),
    /// 「是否移入未命名文档」提示框中选择了「移入」：在此窗口打开目录，未命名文档随之移入。
    OpenFolderWithUntitled(PathBuf),
    /// 后台格式化已有结果。
    Formatted,
    /// 后台发送的 `.http` 请求已有结果。
    HttpDone,
    /// Agent 后台运行时或供应商探测回传事件。
    Agent,
    /// 提示框中回答了是否允许运行项目自带的格式化工具。
    ToolChoice(Box<ToolAnswer>),
    /// 确认框中同意运行参数所指的运行配置。
    RunApproved(Box<(terminal::run::RunEntry, Vec<Vec<terminal::run::RunEntry>>)>),
    /// 调试适配器有消息等待处理。
    Debug,
    /// 确认框中同意按参数所指的调试配置开始调试。
    DebugApproved(Box<debug::DebugEntry>),
    /// 后台生成了调试配置，尚未写入文件。
    DebugDrafted(debug::Drafted),
    /// 确认框中同意生成调试配置。
    DebugDraftApproved(Box<debug::Draft>),
    /// 后台把调试配置加到了配置文件，或没有成功。
    DebugDraftAdded(debug::Added),
    /// 提示框中回答了是否信任 Git 仓库（第一个参数）指纹为第二个参数的配置。
    GitTrust(PathBuf, u64, bool),
    /// 已取得用户 shell 的环境，格式化工具在其 `PATH` 中查找。
    FormatterReady,
    /// 后台已查完一批 WSL 或远端格式化工具。
    ToolsProbed,
    /// 后台查找定义有新进展。
    Definitions,
    /// 已打开目录中有文件被外部修改。
    FilesChanged,
    /// 后台读到一段标准输入（`winc -`）。
    StdinRead,
    /// 新启动的 `winc` 进程交来要打开的目录、文件及其激活令牌（见 [`crate::instance`]）。
    ///
    /// 由应用层决定切换到哪个窗口或新建窗口，并经通道答复是否接收；该事件不会分发到窗口。
    Launched(Box<crate::instance::Launch>, std::sync::mpsc::Sender<bool>),
    /// 系统交来要打开的文件和目录（拖到程序坞图标上、文件管理器中的「打开方式」、
    /// `winc://` 链接）。
    ///
    /// 处理方式同 [`UserEvent::Launched`]：由应用层决定在哪个窗口打开。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Opened(Vec<crate::cli::Target>),
    /// 程序坞菜单中选择了「新建窗口」。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    NewWindow,
    /// 提示框中选择切换到已打开参数所指目录的另一个窗口。
    FocusFolder(PathBuf),
    /// 保存磁盘上已被修改的文档时，提示框上选择了是否覆盖。
    Overwrite(DocumentId, OverwriteChoice),
    /// 插件命令准备保存时，用户已回应覆盖提示。
    PluginCommandOverwrite(DocumentId, OverwriteChoice),
    /// 用户已回答插件命令的运行确认，参数为是否运行。
    PluginCommandConfirmed(bool),
    /// 已在后台查找插件命令引用的最近目录。
    PluginNearest(Box<plugins::nearest::NearestFound>),
    /// 已在后台查找插件需要的程序。
    PluginRequires(Box<plugins::requires::RequiresFound>),
    /// 用户确认放弃未保存的修改，按指定编码重新打开文档。
    ReopenEncoding(DocumentId, winc_editor::Encoding),
    /// 用户确认放弃未保存的修改，改按十六进制查看文档。
    ShowHex(DocumentId),
    /// 后台完成了一张图片的解码，或一个 SVG 的绘制。
    ImageReady,
    /// 后台已处理一帧 GIF，唤醒事件循环以检查显示时刻。
    GifReady,
    /// 粘贴到文件树中的文件已在后台复制完成：复制好的新路径、失败的原因（没有失败时为 `None`），
    /// 以及这次复制。
    Pasted(Vec<PathBuf>, Option<String>, Arc<winc_editor::Copying>),
    /// 远端的各项已下载到本机：下载的结果，以及这次复制。
    Downloaded(
        winc_editor::paste::DownloadOutcome,
        Arc<winc_editor::Copying>,
    ),
    /// 拖进文件树的文件和目录已在后台复制完成：各个副本的路径、复制失败的说明，以及这次复制。
    Copied(Vec<PathBuf>, Vec<String>, Arc<winc_editor::Copying>),
    /// 文件树中选中的文件已在后台整理成提示词，待写入剪贴板。
    PromptCopied(Result<winc_editor::Prompt, workspace::PromptCopyError>),
    /// 窗口已关闭时点击了程序坞中的图标（macOS）：重新显示窗口。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Reopen,
    /// 后台的 `git status` 已返回结果。
    GitStatus,
    /// 后台已取得某个文件在 Git 中的版本，可以打开差异。
    GitContent,
    /// 后台比较完了「未提交的更改」标签中的一段。
    GitCombined,
    /// 后台已重新比较完一个差异标签。
    Rediffed,
    /// 后台已提取完大纲的符号。
    Outline,
    /// 后台的提交、回滚已完成，或已取得上一次提交的信息。
    GitCommit,
    /// 确认框中已确认的回滚：要回滚的文件和回滚的目标。
    GitRollback(Vec<PathBuf>, crate::app::git::commit::RollbackTo),
    /// 确认框中已确认的冲突批量解决：仓库根目录、冲突文件列表和采用的一侧。
    GitResolveConflicts(PathBuf, Vec<PathBuf>, winc_editor::git::ConflictSide),
    /// 确认框中已确认的恢复文件：仓库的根目录、版本和文件的路径。
    GitRestoreFile(PathBuf, String, PathBuf),
    /// 确认框中已确认的放弃勾上的更改：变更列表中的这些文件。
    GitDiscardChecked(Vec<PathBuf>),
    /// 确认框中确认中止进行中的合并、变基等操作。
    GitAbort,
    /// 确认框里选了跳过：跳过变基、拣选等操作停着的这个提交。
    GitSkip,
    /// 提示框中选择切换到参数中的分支；为 `true` 时先储藏未提交的更改，否则把更改带到新分支。
    GitSwitchBranch(winc_editor::git::Branch, bool),
    /// 确认框中确认强制推送当前分支。
    GitForcePush,
    /// 确认框中确认推送对话框的强制推送。
    GitForcePushDialog,
    /// 新增 TODO 的确认框：仍然提交（`true`）或取消。
    GitCommitTodo(bool),
    /// 暂存全部更改的确认框：暂存并提交（第一项为 `true`）或取消；第二项为勾选了「不再询问」。
    GitCommitStageAll(bool, bool),
    /// 没有冲突标记的冲突文件的确认框：按工作区里的版本提交这些文件，或取消（`None`）。
    GitCommitUnmarked(Option<Vec<PathBuf>>),
    /// 确认同步当前分支，参数表示是否勾选「不再询问」。
    GitSyncConfirmed(bool),
    /// 推送的确认框里选了「查看提交」：打开 Git 日志。
    GitShowLog,
    /// Git 输出有了新的内容：开着的输出标签继续显示。
    GitOutput,
    /// 正在进行的克隆报告了新的进度。
    GitProgress,
    /// 提示框中确认提交已勾选的文件并推送；为 `true` 时提示框说明过要暂存全部更改。
    GitCommitAndPush(bool),
    /// 「提交并同步」的提示框确认了；参数同上。
    GitCommitAndSync(bool),
    /// 提示框中确认撤销上一次提交。
    GitUndoCommit,
    /// 后台已取得某个文件在 `HEAD` 中的内容（行号栏改动标记的基准）。
    GitBase,
    /// 后台的分支操作（获取、拉取、推送、签出等）已完成。
    GitOperated,
    /// 后台的 Git 操作发来了输入请求。
    GitQuestion,
    /// 后台到远端主机的连接已建立或已失败。
    RemoteConnected,
    /// 用户在错误的详情中选择了复制原文。
    CopyError(String),
    /// 远程选择面板在后台读好了一个目录。
    RemoteListed,
    /// 后台为 Vim 命令行的补全列出了远端的路径。
    VimPathsListed,
    /// 后台为目录菜单读好了一个远端目录。
    FolderListed,
    /// 后台为链接地址的补全读好了一个目录。
    LinkFolderListed,
    /// 后台启动好了对一个目录的监视，或者没能启动。
    WatcherStarted,
    /// 到远端主机的连接意外中断。
    RemoteClosed(winc_backend::Target),
    /// 后台把远端主机上的端口转发到了本机，或者没能转发。
    PortForwarded(Box<remote::ports::Forwarded>),
    /// 一台远端主机的集成脚本和 shell 列表已经准备完；各窗口都收到。
    RemoteShells,
    /// 后台的文件操作（新建、改名、移动、删除）已完成。
    FileWorked,
    /// 后台为一次格式化选好了工具。
    FormatPlanned,
    /// 后台为设置的格式化页算出了工具选择。
    ToolsPlanned,
    /// 连接远端主机的 `ssh` 发来了输入请求。
    RemoteQuestion,
    /// 后台到远端主机的连接到达了新的阶段。
    RemoteStage,
    /// 远端主机有无响应的状况变了：状态栏的连接按钮随之重绘。
    RemoteHealth,
    /// 后台已读取三栏合并的两侧。
    GitMergeSides,
    /// 后台已取得日志的一批提交、一个提交的详情或一个文件的差异。
    GitLog,
    /// 从图形界面启动时，已取得首次启动终端所需的登录环境。
    TerminalEnvironment,
    /// 终端的辅助进程发来了消息。
    Terminal,
    /// 确认框中确认关闭参数所指的终端（其中仍有程序在运行）：为真时关掉它所在的整个标签。
    TerminalClose(u16, bool),
    /// 确认框中确认重新启动参数所指的终端标签（伪终端已断开，其中的程序可能仍在运行）。
    TerminalRestart(u16),
    /// 提示框中回答了是否为终端加载第一个参数所指的 Python 环境。
    PythonEnvironment(PathBuf, bool),
    /// 需要授权的 `winc` 命令安装或卸载已结束。
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    ShellCommandDone(crate::shell_command::Done),
    /// 本机可用 shell 的检测已完成。
    TerminalShells(Vec<terminal::shells::ShellChoice>),
    /// 退出或关闭窗口前的确认结果（终端中有程序在运行）：用户确认时为真，取消时为假。
    TerminalQuit(bool),
    /// 关闭前确认（`confirm_close`）的结果：用户确认时为真，取消时为假。
    CloseConfirmed(bool),
    /// 确认框中确认把文字粘贴到指定的终端标签（多行文字，且程序未开启括号粘贴）。
    TerminalPaste(u16, String),
    /// 要粘贴到远端终端标签的图片或文件已在后台传到那台主机：标签，那里的路径或失败的原因。
    TerminalUploaded(u16, Result<Vec<String>, String>),
    /// 要粘贴到本机终端标签的图片已在后台存为文件：标签，文件的路径或失败的原因。
    TerminalImageSaved(u16, Result<PathBuf, String>),
    /// 确认框中确认日志中对一个提交的操作（签出该提交、硬重置）。
    GitLogConfirmed(PathBuf, git::log::LogConfirmed),
    /// 确认框中确认移除参数所指的工作树；第二个参数是一并删除的分支（勾选「同时删除分支」时）。
    GitRemoveWorktree(PathBuf, Option<String>),
    /// 提示框中选定了打开工作树的方式：目录、是否在新窗口、是否记住。
    GitOpenWorktree(PathBuf, bool, bool),
    /// 拖放结束后询问拖入的目录怎样处理：目录，以及落在文件树上时的目标目录。
    FolderDropAsk(PathBuf, Option<PathBuf>),
    /// 对拖入目录的询问的答复：目录、文件树上的目标目录、是否加为附加目录（否则按落点处理）、
    /// 是否记住这个选择。
    FolderDropped(PathBuf, Option<PathBuf>, bool, bool),
    /// 确认清空最近列表。
    ClearRecent,
    /// 启动时在后台查出了已不存在的最近目录和文件。
    RecentChecked(RecentChange),
    /// 后台已计算完一个文档的逐行追溯。
    GitBlame,
    /// 后台已编译完一个 LaTeX 文档。
    Latex,
    /// 确认框中同意运行项目的 `latexmkrc`：要重新编译的文档，文件所在的目录和内容。
    LatexRc(Box<(DocumentId, PathBuf, String)>),
    /// 后台读好了运行配置。
    RunConfigsLoaded,
    /// 后台读好了远端目录的项目配置。
    ProjectConfigRead,
    /// 后台读好了当前目录的项目图标。
    ProjectIconRead,
    /// 后台保存了用户选择的项目图标；失败时为原因。
    ProjectIconSaved(Result<(), String>),
    /// 后台检查完刚打开的配置文档。
    ConfigChecked(DocumentId, Box<settings::diagnostics::Checked>),
    /// 后台重新读取了用户配置文件。
    ConfigReread(Box<settings::diagnostics::Reread>),
    /// 后台读好了恢复标签要用的备份和文件信息。
    TabsPrepared,
    /// 状态文件读写完毕：本窗口请求号、状态及成功时的共享许可序号。
    StateStored(u64, Box<State>, Option<u64>),
    /// 后台已检查或重读被其他程序修改的文件。
    Reread,
    /// 后台已重读文件树中被其他程序修改的目录。
    TreeScanned,
    /// 后台已保存一个大文件。
    Saved,
    /// 后台已读取一个刚打开的文件。
    Loaded,
    /// 远端文件的十六进制视图在后台取回了一块。
    HexFetched,
    /// 远端文件的十六进制视图在后台读完了要复制的字节。
    HexCopied,
    /// 后台已数好 Markdown 文档的字数。
    Counted,
    /// 后台已写入一批热退出备份。
    BackedUp,
    /// 跨文件替换已在后台写回全部未打开的文件。
    Replaced,
    /// 大文件的后台断行已完成。
    Wrapped,
    /// 当前文档与剪贴板、已保存的版本的比较已在后台完成。
    Compared,
    /// 文件树中两个文件的比较已在后台完成。
    FilesCompared,
    /// 后台已找出与当前文件相关的下一个文件。
    RelatedFound,
    /// 确认框上确认了全部替换；参数为弹出确认框时的结果版本号和替换文字。
    ReplaceAllConfirmed(u64, String),
    /// 确认清空书签列表时，核对发起列出的文档和弹出确认框时的书签摘要。
    ClearListedBookmarks(DocumentId, u64),
}
