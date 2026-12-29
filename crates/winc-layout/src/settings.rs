//! 设置卡片的几何：分类、各项设置的行和控件、快捷键一页。

use super::*;

use std::borrow::Cow;

use winc_config::AutoPair;
use winc_i18n::t;

mod about;
mod card;
mod choices;
mod controls;
mod descriptions;
mod header;
mod keys;
mod listed;
mod membership;
mod names;
mod nav;
mod pages;
mod parts;
mod plugins;
mod required;
pub use plugins::{
    CommunityAction, CommunityPluginRow, CommunityView, DETAIL_PAD_X, DETAIL_PAD_Y,
    PLUGIN_SETTING_INDENT, PROVIDES_GAP, PluginFilePageLine, PluginInputsListed, PluginKeyLine,
    PluginKeysListed, PluginPageRow, PluginRunsListed, PluginShownLine, PluginValueRow,
    ProvidesLine, ProvidesValue, plugin_category_label, plugin_check_rect, plugin_detail_lines,
    plugin_header_menu_rect, plugin_row_menu_rect, plugin_search_rect, provides_layout,
    shown_lines,
};
pub use plugins::{InstalledDetailTab, MarketDetailTab, PluginSplit, PluginTab};

pub use about::*;
pub use card::*;
pub use choices::*;
pub use controls::*;
pub use keys::*;
pub use listed::*;
pub use pages::*;
pub use parts::*;
pub use required::*;

/// 一页中的一组设置项，共用一块底色，可以带标题。
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// 组标题；为 `None` 时不显示标题。
    pub title: Option<&'static str>,
    /// 组内的设置项，从上到下排列。
    pub items: Vec<Setting>,
}

/// 一个设置项。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Setting {
    /// 主题。
    Theme,
    /// 浅色外观时用的主题。
    LightTheme,
    /// 深色外观时用的主题。
    DarkTheme,
    /// 界面语言。
    #[default]
    Language,
    /// 编辑区字体。
    EditorFont,
    /// 编辑区字号。
    EditorSize,
    /// 编辑区行高与字号之比（`editor.lineHeight`）。
    EditorLineHeight,
    /// 编辑区字重（`editor.fontWeight`）。
    EditorFontWeight,
    /// 编辑区和终端的连字（`editor.fontLigatures`）。
    EditorLigatures,
    /// 代码注释使用斜体（`editor.italicComments`）。
    ItalicComments,
    /// 按住 Ctrl（macOS 为 ⌘）滚动滚轮时缩放（`editor.wheelZoom`）。
    WheelZoom,
    /// 在请求文件旁边的窗格里显示 HTTP 响应（`editor.httpResponseBeside`）。
    HttpResponseBeside,
    /// 单击位置浮窗中的一项时在旁边的窗格打开（`editor.openPlacesBeside`）。
    OpenPlacesBeside,
    /// Tab 宽度。
    TabWidth,
    /// 按 Tab 键时使用空格替代制表符（`editor.insertSpaces`）。
    InsertSpaces,
    /// 标签数量上限（`editor.maxTabs`）。
    MaxTabs,
    /// 自动保存。
    AutoSave,
    /// 热退出：退出时不逐个询问是否保存，下次打开时恢复未保存的修改。
    HotExit,
    /// 关闭标签时不询问保存，直接放弃未保存的修改（`editor.closeWithoutSaving`）。
    CloseWithoutSaving,
    /// 关闭窗口或退出前先确认。
    ConfirmClose,
    /// macOS 上关闭最后一个窗口时退出应用（`editor.quitOnLastWindowClose`）。
    QuitOnLastWindowClose,
    /// 没有打开目录的窗口关闭最后一个标签后随之关闭（`editor.closeWhenEmpty`）。
    CloseWhenEmpty,
    /// 启动时打开上次退出时打开的目录和标签。
    RestoreFolder,
    /// 启动且无可恢复的内容时打开的页面（`editor.startupView`）。
    StartupView,
    /// 打开的目录记入最近列表（`editor.recordRecentFolders`）。
    RecordRecentFolders,
    /// 打开的文件记入最近列表（`editor.recordRecentFiles`）。
    RecordRecentFiles,
    /// 新建文件的默认语言（`editor.defaultLanguage`）。
    DefaultLanguage,
    /// 粘贴时按内容识别语言（`editor.detectLanguageOnPaste`）。
    DetectLanguageOnPaste,
    /// 拖动选中的文字来移动或复制（`editor.dragAndDrop`）。
    DragAndDrop,
    /// 某组括号或引号的自动配对开关。
    AutoPair(AutoPair),
    /// 粘滞滚动：滚动时在编辑区顶部钉住当前所在的函数、类和标题。
    StickyScroll,
    /// 编辑区光标的形状（`editor.cursorStyle`）。
    CursorStyle,
    /// 光标是否闪烁（`editor.cursorBlinking`）。
    CursorBlinking,
    /// 光标移动时滑到新位置的方式。
    SmoothCaret,
    /// Vim 模式。
    VimMode,
    /// Vim 模式下无名寄存器与系统剪贴板的同步方式。
    VimClipboard,
    /// Vim 模式下 `/`、`?` 使用查找条。
    VimFindBar,
    /// Vim 模式下的相对行号。
    VimRelativeNumber,
    /// Vim 模式下复制之后高亮被复制的范围。
    VimYankHighlight,
    /// 「快捷键冲突」一组中的一行：`Ctrl` 与这个字符的组合交给 Vim 还是编辑器
    /// （`vim.handleKeys`）。
    VimKey(char),
    /// 自动换行。
    WordWrap,
    /// 长行参考线所在的列（`editor.rulers`）。
    EditorRulers,
    /// 自定义按词移动与双击选词的分词符集合（`editor.wordSeparators`）。
    WordSeparators,
    /// 在行尾标出换行符（`editor.renderLineEndings`）。
    RenderLineEndings,
    /// 用标签标出不可见的控制字符（`editor.renderControlCharacters`）。
    RenderControlCharacters,
    /// 在颜色字面量之前显示色块（`editor.colorDecorators`）。
    ColorDecorators,
    /// 在错误和警告所在行的行尾显示说明并为该行着色（`editor.inlineDiagnostics`）。
    InlineDiagnostics,
    /// 悬停卡片优先显示在所在行的上方（`editor.hoverAbove`）。
    HoverAbove,
    /// 指针停在图片路径上时显示预览（`editor.previewImagesOnHover`）。
    PreviewImagesOnHover,
    /// CSV、TSV 按列对齐显示。
    AlignColumns,
    /// 超长行显示全部内容（`wholeLines`）。
    WholeLines,
    /// 编辑区右侧的缩略图。
    Minimap,
    /// 在行号栏标出未保存的修改（`editor.markUnsavedChanges`）。
    UnsavedChanges,
    /// 大纲：当前文件的符号列表。
    Outline,
    /// 大纲的位置：侧栏文件视图的底部，或编辑区右侧（`editor.outlinePosition`）。
    OutlinePosition,
    /// 已打开的编辑器：当前打开的所有标签页列表（`editor.openEditors`）。
    OpenEditors,
    /// 「已打开」的位置：侧栏文件视图底部，或辅助栏标签（`editor.openEditorsPosition`）。
    OpenEditorsPosition,
    /// 显示行号。
    LineNumbers,
    /// 差异单栏显示。
    DiffInline,
    /// 并排的差异中未更改的行左右始终在同一排（`editor.diffAlignUnchanged`）。
    DiffAlign,
    /// 差异中折叠较长的未更改内容。
    DiffCollapse,
    /// 差异按缩进启发式切分纯新增/纯删除（`editor.diffIndentHeuristic`）。
    DiffIndentHeuristic,
    /// 何时显示空格和制表符。
    RenderWhitespace,
    /// 按嵌套层级为括号对着色的彩虹括号（`editor.bracketPairColorization`）。
    BracketColorization,
    /// 编辑区缩进参考线（`editor.indentGuides`）。
    IndentGuides,
    /// 竖向括号对引导线（`editor.bracketPairGuides`）。
    BracketGuides,
    /// 横向括号对引导线（`editor.bracketPairGuidesHorizontal`）。
    BracketGuidesHorizontal,
    /// 用激活色高亮光标所在的括号对（`editor.highlightActiveBracketPair`）。
    HighlightActiveBracketPair,
    /// 显示状态栏。
    StatusBar,
    /// 编辑器的标签按文件名加宽，不截短文件名。
    FullTabNames,
    /// 在标签栏最左侧显示后退和前进按钮（`editor.tabBarNavigation`）。
    TabBarNavigation,
    /// 在编辑器标签页上显示关闭按钮（`editor.tabActionCloseVisibility`）。
    TabActionCloseVisibility,
    /// 双击编辑器的标签时关闭该标签（`editor.closeTabOnDoubleClick`）。
    CloseTabOnDoubleClick,
    /// 单击当前标签时重命名其文件（`editor.renameOnTabClick`）。
    RenameOnTabClick,
    /// 双击标签栏的空白处新建未命名文件（`editor.newFileOnDoubleClick`）。
    NewFileOnDoubleClick,
    /// 记住窗口大小和位置。
    RestoreWindow,
    /// 窗口中已打开目录时再打开另一个目录的默认位置（`editor.openFolderInNewWindow`）。
    OpenFolderInNewWindow,
    /// 从窗口外打开的不在任何窗口目录中的文件不加入当前窗口（`editor.openFilesInNewWindow`）。
    OpenFilesInNewWindow,
    /// 播放界面的过渡动画。
    Animations,
    /// 鼠标滚轮和 Windows 触控板平滑滚动（`editor.smoothScrolling`）。
    SmoothScrolling,
    /// 鼠标滚轮每格滚动距离的倍数（`editor.mouseWheelScrollSensitivity`）。
    MouseWheelSpeed,
    /// 窗口的背景图片（`ui.backgroundImage`）。
    BackgroundImage,
    /// 背景图片的显示方式（`ui.backgroundFit`）。
    BackgroundFit,
    /// 背景图片的不透明度（`ui.backgroundOpacity`）。
    BackgroundOpacity,
    /// 文件树把连续的单子目录合并显示为一行。
    CompactFolders,
    /// 文件树的排序方式（`tree.sortOrder`）。
    TreeSortOrder,
    /// 复制完整路径的分隔符（`tree.copyPathSeparator`）。
    CopyPathSeparator,
    /// 复制相对路径的分隔符（`tree.copyRelativePathSeparator`）。
    CopyRelativePathSeparator,
    /// 鼠标停在文件树的文件上时显示大小和修改时间（`tree.showDetails`）。
    TreeDetails,
    /// 文件树在仓库根目录旁显示 Git 状态（`tree.showGitStatus`）。
    TreeGitStatus,
    /// 滚动文件树时将上级目录固定在顶部（`tree.stickyScroll`）。
    TreeStickyScroll,
    /// 显示文件树的缩进参考线（`tree.showIndentGuides`）。
    TreeIndentGuides,
    /// 侧栏中放不下的名称悬停时是否展开（`ui.expandLongNames`）。
    ExpandLongNames,
    /// 文件树、快速打开和全局搜索排除的条目（`files.exclude`）。
    FilesExclude,
    /// 新建文件的默认编码与非 UTF-8 文件的首选解码编码（`files.encoding`）。
    FilesEncoding,
    /// 打开非 UTF-8 文件时按顺序尝试无损解码的候选编码列表（`files.fallbackEncodings`）。
    FilesFallbackEncodings,
    /// 切换、打开文件时在文件树中定位该文件。
    AutoReveal,
    /// 在文件树中拖动移动文件或目录前确认（`tree.confirmDragAndDrop`）。
    ConfirmDragAndDrop,
    /// 在文件树中移到废纸篓前确认（`tree.confirmDelete`）。
    ConfirmDelete,
    /// 预览标签：在文件树中单击文件时在预览标签中打开。
    PreviewOnClick,
    /// Markdown 预览联网加载网址的图片。
    RemoteImages,
    /// Markdown 预览正文的最大宽度（`markdown.textWidth`）。
    TextWidth,
    /// Markdown 预览中比正文宽的表格限制在正文宽度以内（`markdown.fitTablesToTextWidth`）。
    MarkdownFitTables,
    /// 分栏模式下预览所在的一侧。
    SplitPreviewPosition,
    /// Markdown 预览正文的字体（`markdown.font`）。
    MarkdownFont,
    /// Markdown 预览正文的字号（`markdown.size`）。
    MarkdownSize,
    /// Markdown 预览显示行号（`markdown.lineNumbers`）。
    MarkdownLineNumbers,
    /// Markdown 预览中段落里的单个换行按空格连接（`markdown.strictLineBreaks`）。
    MarkdownStrictBreaks,
    /// Markdown 预览中的 front matter 一键一行排成两列（`markdown.frontVertical`）。
    MarkdownFrontVertical,
    /// Markdown 预览左侧显示标题目录（`markdown.outline`）。
    MarkdownOutline,
    /// Markdown 预览为标题显示层级编号（`markdown.numberHeadings`）。
    MarkdownNumberHeadings,
    /// Markdown 预览显示块把手：拖动排序、在上下插入新块（`markdown.drag`）。
    MarkdownDrag,
    /// Markdown 文件的源代码也使用写作快捷键（`markdown.shortcuts`）。
    MarkdownShortcuts,
    /// 编辑 Markdown 时淡化光标所在段落以外的文字（`markdown.focusMode`）。
    MarkdownFocus,
    /// 编辑 Markdown 时光标所在的行停在中间（`markdown.typewriterMode`）。
    MarkdownTypewriter,
    /// 选中文字后显示格式工具栏（`markdown.selectionToolbar`）。
    MarkdownSelectionToolbar,
    /// 粘贴的图片保存到的目录，相对于 Markdown 文件（`markdown.imageFolder`）。
    MarkdownImageFolder,
    /// 粘贴的图片的文件名（`markdown.imageName`）。
    MarkdownImageName,
    /// 编译 LaTeX 的程序（`latex.path`）。
    LatexPath,
    /// 编辑 LaTeX 时淡化光标所在段落以外的文字（`latex.focusMode`）。
    LatexFocus,
    /// 定时检查更新。
    CheckUpdates,
    /// 联网命令的代理方式和地址（`network.systemProxy`、`network.proxy`）。
    Proxy,
    /// 用户自己的 `git` 命令是否使用代理（`network.proxyGit`）。
    ProxyGit,
    /// 提交信息的 AI 请求是否使用代理（`network.proxyAi`）。
    ProxyAi,
    /// 是否发送轻量匿名统计（`telemetry.enabled`）。
    Telemetry,
    /// 「关于」页的版本号，只读。
    Version,
    /// 「关于」页的更新状态和「检查更新」按钮。
    Updates,
    /// 「关于」页的「更新日志」：在阅读标签中打开，列出各版的更改。
    ReleaseNotes,
    /// 「关于」页的官网链接。
    Website,
    /// 「关于」页的源代码仓库（GitHub）链接。
    Repository,
    /// 「关于」页的社区群组（Telegram）链接。
    Community,
    /// 「关于」页的 Discord 邀请链接。
    Discord,
    /// 「关于」页的赞助页链接。
    Sponsor,
    /// 「关于」页的开源许可：许可证名称，链接到许可证全文。
    License,
    /// 界面字体。
    UiFont,
    /// 界面字号。
    UiSize,
    /// 全部文字的字重。
    FontWeight,
    /// 界面缩放（`ui.zoom`）：整个窗口按同一比例放大或缩小。
    Zoom,
    /// 用系统的标题栏和边框，而不是由应用在顶栏中绘制窗口按钮（macOS 以外的平台）。
    SystemTitleBar,
    /// 保存时删除行尾空白（`files.trimTrailingWhitespace`）。
    TrimTrailingWhitespace,
    /// 保存时在文件末尾补换行（`files.insertFinalNewline`）。
    InsertFinalNewline,
    /// 保存时格式化。
    FormatOnSave,
    /// 保存时修复问题。
    FixOnSave,
    /// 保存时整理导入。
    OrganizeImportsOnSave,
    /// 保存时跳过的语言。
    SkipOnSave,
    /// 某种语言（语言 id）的格式化命令。
    FormatCommand(&'static str),
    /// 为所有项目直接启动语言服务器，不再询问。
    LspAutoStart,
    /// 显示语言服务器的内联提示。
    LspInlayHints,
    /// 在状态栏显示问题面板的开关。
    LspProblems,
    /// 语言服务器初始化超时（秒）。
    LspInitializeTimeout,
    /// 某种语言（语言 id）的第几个语言服务器（从 0 起，0 为主服务器）的命令。
    LspCommand(&'static str, usize),
    /// 某种语言（语言 id）的修复命令。
    FixCommand(&'static str),
    /// 格式化工具一组下面的「添加语言…」。
    AddLanguage,
    /// 修复工具一组下面的「添加语言…」。
    AddFixLanguage,
    /// 深色（`true`）或浅色主题列表下面的「新建主题」。
    NewTheme(bool),
    /// 选择 VS Code 配色来源。
    ImportTheme,
    /// 待导入主题的代码示例。
    ThemePreview,
    /// 保存为新的主题（同名时另存）。
    SaveTheme,
    /// 替换预览中已有的同名主题。
    ReplaceTheme,
    /// 放弃预览。
    CancelTheme,
    /// 新建终端时运行的 shell（`terminal.shell`）。
    TerminalShell,
    /// 没有打开目录时新终端的启动目录（`terminal.startFolder`）。
    TerminalStartFolder,
    /// 终端面板的位置：编辑区下方或右侧。
    TerminalPosition,
    /// 终端标签的位置：顶部或右侧。
    TerminalTabPosition,
    /// 终端字体。
    TerminalFont,
    /// 终端字号。
    TerminalSize,
    /// 终端行高与字号之比（`terminal.lineHeight`）。
    TerminalLineHeight,
    /// 终端字重（`terminal.fontWeight`）。
    TerminalFontWeight,
    /// 终端默认光标形状（`terminal.cursorStyle`）。
    TerminalCursorStyle,
    /// 终端外观配色（跟随主题 / 浅色 / 深色）。
    TerminalTheme,
    /// 终端默认光标是否闪烁（`terminal.cursorBlinking`）。
    TerminalCursorBlinking,
    /// 终端中选中文字时自动复制。
    TerminalCopyOnSelect,
    /// 在终端里右键单击的作用（`terminal.rightClick`）。
    TerminalRightClick,
    /// 关闭仍有程序运行的终端标签前确认。
    TerminalConfirmClose,
    /// 重新打开目录时恢复上次的终端标签与工作目录（`terminal.restoreSession`）。
    TerminalRestoreSession,
    /// 重新打开目录时终端先显示上次的输出（`terminal.restoreOutput`）。
    TerminalRestoreOutput,
    /// 用户未设置提示符时使用 winc 的提示符。
    TerminalPrompt,
    /// 内置终端中的 `git` 在本应用中编辑提交信息（`terminal.gitEditor`）。
    TerminalGitEditor,
    /// 注入 shell 集成，按命令分块。
    TerminalShellIntegration,
    /// 命令失败时标出输出指向的代码行（`terminal.markErrors`）。
    TerminalMarkErrors,
    /// 暂停内容增强的快捷键，保留终端管理和复制、粘贴。
    TerminalApplicationPriority,
    /// 终端中用作 Meta 键的 ⌥（只在 macOS 上列出）。
    TerminalOptionAsMeta,
    /// Git 模块的开关。
    GitModule,
    /// 发布、推送或同步分支前确认（`git.confirmPush`）。
    GitConfirmPush,
    /// 允许记住 HTTP(S) 密码（`git.rememberCredentials`）。
    GitRememberCredentials,
    /// 信任所有仓库的配置（`git.trustAllRepositories`）。
    GitTrustAllRepositories,
    /// 已信任的单个 Git 仓库（`Listed::git_trusted_repos` 下标），右侧带「撤销」按钮。
    GitTrustedRepo(usize),
    /// 清除全部已信任的 Git 仓库。
    GitClearTrustedRepos,
    /// 光标所在行末尾的追溯提示（`git.inlineBlame`）。
    GitInlineBlame,
    /// 行尾 Git Blame 悬浮卡片显示延迟（毫秒）。
    GitInlineBlameHoverDelay,
    /// 提交视图中的提交历史（`git.commitHistory`）。
    GitCommitHistory,
    /// 提交视图中的增删行数（`git.lineCounts`）。
    GitLineCounts,
    /// 定时在后台获取（`git.autoFetch`）。
    GitAutoFetch,
    /// Git 历史默认列出全部分支。
    GitLogAllBranches,
    /// 提交视图的更改列表按目录排成树；记在状态文件里，与「⋯」菜单中的是同一个开关。
    GitTree,
    /// 提交视图显示暂存区（`git.stagingArea`）；关闭时用勾选决定提交的内容。
    GitStagingArea,
    /// 暂存区为空时，提交全部更改前确认（`git.confirmCommitAll`）。
    GitConfirmCommitAll,
    /// 点击提交视图中的文件时在「未提交的更改」标签中查看（`git.combinedDiff`）；与差异标题栏
    /// 和「未提交的更改」工具栏上的按钮是同一个开关。
    GitCombinedDiff,
    /// 点击工作树时在哪个窗口打开它（`git.openWorktree`）。
    GitOpenWorktree,
    /// 日志和文件历史显示在 Git 面板中还是编辑区的标签中（`git.logPlacement`）。
    GitLogPlacement,
    /// 在打开的目录下查找仓库的层数（`git.repositoryScanDepth`）。
    GitScanDepth,
    /// 拉取、同步时合并还是变基（`git.pull`）。
    GitPullMode,
    /// 把目录拖进已打开目录的窗口时怎样处理（`dropFolder`）。
    DropFolder,
    /// 「在文件中查找」打开在侧栏还是对话框中。
    FindInFiles,
    /// `git` 程序的路径（`git.path`）；未设置时在 `PATH` 里查找。
    GitPath,
    /// 是否在提交视图中用模型生成提交信息（`git.generateCommitMessage`）。
    GitGenerateCommitMessage,
    /// 模型服务的地址（`ai.baseUrl`）；未设置时使用协议的官方地址。
    AiBaseUrl,
    /// 模型服务的密钥，保存在系统凭据存储中；没有保存时使用配置文件中的 `ai.apiKey`。
    AiApiKey,
    /// 模型服务的接口协议（`ai.protocol`）。
    AiProtocol,
    /// 调用的模型（`ai.model`）；未设置时无法调用模型。
    AiModel,
    /// 推理强度（`ai.reasoningEffort`）；未设置时使用模型的默认值。
    AiReasoningEffort,
    /// 生成提交信息的提示词：内置的，或配置目录中的自定义文件。
    AiCommitPrompt,
    /// 等待模型响应的最长时间（`ai.timeout`，秒）。
    AiTimeout,
    /// 验证模型服务的证书（`ai.verifyCertificate`）。
    AiVerifyCertificate,
    /// 常驻显示 Agent 侧栏与状态栏入口（`agent.enabled`）。
    AgentEnabled,
    /// 在 Agent 对话框按 Enter 直接发送消息（`agent.submitWithEnter`）。
    AgentSubmitWithEnter,
    /// 发送消息时自动附加焦点文件路径和光标行号。
    AgentAutoAttachActive,
    /// 将 Winc AI 接口、密钥与模型共享给内置 Agent 内核（`agent.bridgeWincAi`）。
    AgentBridgeWincAi,
    /// 打开 Agent API 供应商接入与 ACP 路由管理面板（`/connect`）。
    AgentConnect,
    /// 打开 Agent 内置提示词配置面板（`/prompt-config`）。
    AgentPromptConfig,
    /// 打开 Agent Code Mode 持久 JS 沙箱配置面板（`/codemode`）。
    AgentCodeMode,
    /// 打开 Agent Web 网络搜索多供应商配置面板（/web）。
    AgentWebSearch,
    /// 打开当前会话的系统提示词与工具暴露只读审查面板（`/system-prompt`）。
    AgentSystemPrompt,
    /// 在设置框架内嵌管理 Personal Bots、Needs You 收件箱与 Up Next 计划（`/bots`）。
    AgentPersonalBots,
    /// 「请求头」一组中名为该值的请求头（`ai.headers` 中的一项），右侧填写值。
    AiHeader(&'static str),
    /// 「请求头」一组末尾的「添加请求头…」：按「名称: 值」填写一项。
    AddAiHeader,
    /// 终端模块的开关。
    TerminalModule,
    /// 远程模块的开关。
    RemoteModule,
    /// 插件模块的开关。
    PluginsModule,
    /// 一个内置调试适配器在本机的命令（`debug.adapters` 中的一项）。
    DebugAdapter(&'static str),
    /// 选择安装来源。
    InstallPlugin,
    /// 插件列表的筛选框，供键盘导航定位。
    PluginSearch,
    /// 插件列表顶部的分类筛选按钮。
    PluginCategory,
    /// 插件列表顶部的可用更新数与「全部更新」按钮。
    PluginUpdateAll,
    /// 定期检查从 Git 安装的插件有无更新（`plugins.checkUpdates`）。
    PluginCheckUpdates,
    /// 第几项已安装的插件。
    Plugin(usize),
    /// 插件设置页的名称、状态与开关。
    PluginHeader(usize),
    /// 插件设置页的操作菜单，供键盘导航定位。
    PluginActions(usize),
    /// 插件设置页返回列表的路径段，供键盘导航定位。
    PluginBreadcrumb,
    /// 指定插件设置的恢复默认按钮，供键盘导航定位。
    PluginReset(usize, usize, winc_config::plugin::SettingType),
    /// 恢复指定插件的全部全局设置。
    PluginResetAll(usize),
    /// 插件全局设置的生效范围。
    PluginGlobalScope,
    /// 当前项目是否使用单独的插件设置。
    PluginOwnSettings(usize),
    /// 插件记住值所属的项目。
    PluginProject,
    /// 插件设置页中的一条问题说明。
    PluginProblem(usize, usize),
    /// 插件设置页「需要的程序」一组中的一行（插件序号与行序号）。
    PluginRequired(usize, usize),
    /// 插件设置页的详细说明。
    PluginDetails(usize),
    /// 插件设置页「提供」一组：插件提供的各类贡献及启动的程序。
    PluginProvides(usize),
    /// 插件设置页「后台命令」一组中一个正在运行的命令（插件序号与运行编号），带「停止」按钮。
    PluginRun(usize, u64),
    /// 插件设置页「后台命令」一组中的输出记录，带「查看」按钮。
    PluginLog(usize),
    /// 插件设置页「按钮与命令」一组中的一行：插件与行的序号。
    PluginShown(usize, usize),
    /// 插件设置页「打开文件」一组的一行：插件序号，行号。开关控制是否用这个页面打开匹配的文件。
    PluginFilePage(usize, usize),
    /// 插件设置所在的插件、设置序号、类型与这一行所在的页：插件页或语言服务器页。
    PluginValue(usize, usize, winc_config::plugin::SettingType, SettingsPage),
    /// 插件记住的运行时输入为空时的提示行。
    PluginRememberedEmpty(usize),
    /// 插件记住的一条运行时输入（插件序号与列表序号）。
    PluginRememberedValue(usize, usize),
    /// 打开插件记住值编辑对话框的按钮。
    PluginEditInputs(usize),
    /// 清除当前项目插件记住值的按钮。
    PluginForgetInputs(usize),
    /// 插件设置页「快捷键」一组标题下方的说明，参数为插件是否未开启。
    PluginKeysNote(bool),
    /// 插件设置页「按钮与命令」一组标题下方的说明：插件未开启的原因。
    PluginShownNote,
    /// 插件设置页「快捷键」一组中的一行（插件序号与组内的行序号）。
    PluginKey(usize, usize),
    /// 没有安装插件时的说明。
    PluginsEmpty,
    /// 没有安装插件时的入门操作。
    PluginStarter,
    /// 请求加载插件列表。
    CommunityLoad,
    /// 刷新插件列表。
    CommunityRefresh,
    /// 插件列表加载中或空列表提示。
    CommunityStatus,
    /// 插件列表加载失败与重试按钮。
    CommunityRetry,
    /// 官方列表中的第几项插件。
    CommunityPlugin(usize),
    /// 读取 GitHub 仓库说明所用的令牌，保存在系统凭据存储中。
    GithubToken,
    /// 允许记住远程连接的 SSH 登录密码（`remote.rememberPasswords`）。
    RemoteRememberPasswords,
    /// 在远端主机上提交时，主机上没有的 Git 用户名和邮箱取本机的设置（`remote.gitIdentity`）。
    RemoteGitIdentity,
    /// 所有远端主机默认的服务程序安装目录（`remote.serverDir`）。
    RemoteServerDir,
    /// 所有远端主机默认的环境变量（`remote.env` 中的一项），右侧填写值。
    RemoteEnv(&'static str),
    /// 「默认环境变量」一组末尾的「添加变量…」：按「名称=值」填写一项。
    AddRemoteEnv,
    /// 打开的目录所在主机上终端默认使用的 shell（`remote.hosts` 中这台主机的 `shell`）。
    HostShell,
    /// 打开的目录所在主机上服务程序的安装目录（这台主机的 `serverDir`）。
    HostServerDir,
    /// 「环境变量」一组中名为该值的变量（这台主机的 `env` 中的一项），右侧填写值。
    HostEnv(&'static str),
    /// 「环境变量」一组末尾的「添加变量…」：按「名称=值」填写一项。
    AddHostEnv,
    /// 资源管理器的右键菜单（Windows），记在注册表里。
    ExplorerMenu,
    /// 把 Winc 列为各文件类型的候选程序（Windows 上由安装程序装在当前用户之下时）。
    FileAssociations,
    /// 登记 Winc 并打开 Windows 的「默认应用」设置页（Windows）。
    DefaultApps,
    /// 打开全局配置文件（`config.json`）。
    OpenConfig,
    /// 打开或新建当前项目的配置文件（`.winc/config.json`）。
    OpenProjectConfig,
    /// 导出设置。
    ExportSettings,
    /// 用导出的文件替换当前的配置。
    ImportSettings,
    /// 键位方案；只在搜索结果中作为一行列出，「快捷键」页顶部另有一份。
    Keymap,
    /// 搜索结果中名称或按键与搜索内容相符的命令：点击后在「快捷键」页中查看。
    KeyMatches,
    /// 「快捷键」页顶部的搜索框。
    ///
    /// 该页没有设置项，选中这一项即表示停留在该页。
    KeySearch,
}

impl Setting {
    /// 名称或说明中是否含有 `query`；`query` 须已去掉首尾空白并转为小写，比较时不区分大小写。
    pub fn matches(self, query: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(query);
        has(self.label()) || self.description().is_some_and(|text| has(&text))
    }

    /// 返回搜索 `query` 时列出的设置项，顺序与搜索结果中从上到下的顺序相同（见
    /// [`search_sections`]）；键盘上下移动按此顺序进行。
    pub fn found(query: &str, listed: &Listed, modules: Modules) -> Vec<Setting> {
        (search_sections(query, listed, modules).into_iter())
            .flat_map(|section| section.items)
            .collect()
    }

    /// 返回列出的各页（见 [`SettingsPage::listed`]）的全部设置项，顺序为从第一页到最后一页、
    /// 每页从上到下。
    ///
    /// 键盘上下移动按此顺序进行，越过一页的首尾时切换到相邻页。
    pub fn all(listed: &Listed, modules: Modules) -> Vec<Setting> {
        SettingsPage::listed(modules)
            .flat_map(|page| match page {
                // 「快捷键」页没有设置项，移动到该页即选中该页的搜索框。
                SettingsPage::Keys => vec![Setting::KeySearch],
                page => page
                    .sections(listed)
                    .into_iter()
                    .flat_map(|section| section.items)
                    .collect(),
            })
            .collect()
    }
}
