//! 【鼠标】【交互目标】点击、悬停与拖动使用的目标类型。

use super::*;

/// 窗口中某一点上最上层的可交互目标，见 [`App::target_at`]。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::app) enum Target {
    /// 在文件中查找的对话框中的部位。
    SearchDialog(crate::app::workspace::search_dialog::DialogPart),
    /// 辅助栏的「搜索」标签中的部位。
    SearchDock(crate::app::workspace::search_dialog::DialogPart),
    /// 遮挡下方但此处没有按钮的区域：提示条、卡片的空白处，以及前台以外窗格的标签栏控件。
    ///
    /// 点击时不做任何操作，也不传给下方的部件。
    Blocked,
    /// 提示条上没有按钮的部位，参数是提示的编号；点击时不做任何操作，悬停时推迟提示到期。
    Notice(u64),
    /// 提示条上的按钮，参数是提示的编号。
    NoticeButton(u64, crate::app::NoticeButton),
    /// 提示条上的关闭按钮，参数是提示的编号。
    NoticeClose(u64),
    Change(crate::app::ChangeTarget),
    Merge(crate::app::git::merge::MergeTarget),
    Conflict(crate::app::editor::conflict::ConflictAction),
    /// 快速打开面板内。
    Picker,
    TreeMore,
    /// 滚动条，以及按下时抓住滑块的位置。
    Scrollbar(Scrollbar, f32),
    /// 侧栏中由视图切换、项目名、分支、搜索和提交面板处理的区域，参数为悬停目标。
    Panel(Hover),
    /// PDF 预览缩略图栏中的一页，参数为点击后正文滚动到的位置（逻辑像素）。
    PdfThumb(f32),
    /// 图片标签右下角的 GIF 播放与暂停按钮。
    GifToggle,
    /// PDF 预览右下角工具栏上的按钮。
    PdfTool(crate::app::preview::pdf::PdfTool),
    /// LaTeX 预览右上角的编译状态：点击列出各处错误。
    LatexStatus,
    /// 行号栏里 LaTeX 编译出错的红点：悬停说明错误，点击把光标移到这一行。
    LatexProblem(usize),
    /// 按住 ⌘ 点击编译出的 PDF：回到源码。
    LatexSource,
    /// 跳转条，或正在输入名称的行。
    Prompt,
    /// 文件树上方的按名称筛选框。
    TreeFilter,
    Search,
    Splitter,
    TreeTool(winc_layout::TreeTool),
    ProjectName,
    SidebarButton,
    /// 标签栏最左端的「后退」（`false`）或「前进」（`true`）按钮。
    TabNav(bool),
    NewTab,
    /// 标签栏无法容纳全部标签时显示在最右端的「⌄」。
    TabList,
    /// 打开预览提供者列表。
    PreviewProviders,
    /// 标签栏右端「源代码 / 分栏 / 预览」三段切换中的一段。
    Preview(winc_editor::PreviewMode),
    /// 栏上的内置按钮或插件按钮。
    BarButton(crate::app::BarButtonId),
    /// Markdown 预览中的链接，参数为其在本帧 `links` 中的下标。
    MarkdownLink(usize),
    /// 链接地址补全列表的一行，参数为行号。
    Suggest(usize),
    /// 格式工具栏中的按钮。
    SelectionTool(crate::app::preview::markdown::toolbar::Tool),
    MarkdownToc(crate::app::preview::markdown::TocTarget),
    /// Markdown 预览中可以选择文字的区域；参数为鼠标下的链接或带标题的图片。
    MarkdownText(Option<MarkdownTip>),
    /// Markdown 预览中可拖动单元的把手。
    MarkdownHandle(crate::app::preview::markdown::drag::Element),
    /// Markdown 预览中拖动把手上方或下方的插入块按钮。
    MarkdownInsert(
        crate::app::preview::markdown::drag::Element,
        crate::app::preview::markdown::drag::InsertSide,
    ),
    /// 可编辑的预览中图片的把手。
    ImageHandle,
    /// 标签，参数为标签下标与是否位于关闭按钮上。
    Tab(usize, bool),
    /// 概览标尺上的改动，参数为改动块的序号。
    RulerChange(usize),
    /// 诊断卡片中的「快速修复」。
    LspFix,
    /// 诊断卡片中的复制按钮。
    LspCopy,
    /// 语言提示卡片及其与所附一行之间的空隙，参数为卡片在本帧命中范围中的序号。
    LspTip(usize),
    /// 状态栏路径中的一段，参数为段号（从 0 起）。
    Crumb(usize),
    /// 状态栏右侧的一项。
    Status(crate::app::StatusItem),
    /// 状态栏中被截短的消息：悬停时提示全文，点击时不做任何操作。
    StatusMessage,
    /// 顶栏空白处，按下后拖动窗口。
    TitleBar,
    /// 应用绘制的标题栏上的窗口按钮。
    WindowControl(WindowControl),
    /// 可拖动以改变窗口大小的边缘，参数为方向。
    ResizeEdge(winit::window::ResizeDirection),
    /// 文件树（含向右展开显示全名的区域），参数为鼠标所在的行。
    Tree(Option<usize>),
    Placeholder(crate::app::PlaceholderAction),
    /// 插件页面中的按钮，参数是按钮在本帧命中范围中的序号。
    PluginPage(usize),
    Diff(crate::app::DiffTarget),
    Log(crate::app::git::log::LogTarget),
    Start(crate::app::StartAction),
    Sticky(crate::app::editor::sticky::StickyRow),
    /// 折叠处，参数为行号（从 0 起）。
    Folded(usize),
    /// 超长行截断说明中的「显示整行」，参数为行号（从 0 起）。
    LongLine(usize),
    /// 逐行追溯的标注，参数为行号（从 0 起）。
    Blame(usize),
    /// 行尾当前行追溯的标注，参数为行号（从 0 起）。
    InlineBlame(usize),
    /// 行尾追溯卡片上按钮以外的部分。
    BlameCard,
    /// 行尾追溯卡片中的「查看提交」，参数为行号。
    BlameOpen(usize),
    /// 行号栏上标出的改动，参数为改动块的序号。
    ChangeMark(usize),
    /// `.http` 文件行号栏中发送请求的按钮，参数为请求行的行号（从 0 起）。
    HttpRun(usize),
    /// 插件在行尾或行号栏显示的标注。
    PluginNote(crate::app::plugins::code::NoteKey),
    /// 行号栏（包含折叠箭头）。
    Gutter,
    /// 行号栏左侧设置断点的位置，参数是行（从 0 起）。
    Breakpoint(usize),
    /// 日志详情中的文字。
    LogText,
    Editor,
    /// 图片或 SVG 的预览区域。
    Picture,
    /// 分栏时的表格：点击后键盘作用于表格。只看预览时表格位于编辑区，属于 [`Target::Editor`]。
    Table,
    /// 终端面板。
    Terminal,
    /// 编辑区与指定停靠面板之间的间距。
    TerminalDivider(crate::app::terminal::Dock),
    /// 编辑区与插件面板之间的间距。
    PluginPanelDivider,
    /// Git 面板中可点击的位置。
    GitPanel(crate::app::git::panel::PanelHit),
    /// 文件视图中大纲标题行的上沿。
    OutlineDivider,
    /// 文件视图中「已打开」标题行的上沿。
    OpenEditorsDivider,
    /// 文件树下方第几个插件收缩栏的上沿。
    SectionDivider(usize),
    /// 提交视图中工作树或储藏区域的上沿分隔线。
    CommitDrawerDivider(crate::app::git::commit::CommitDrawer),
    /// 分栏预览中间的分隔线。
    SplitDivider,
    /// 编辑区窗格之间的第几道分隔线。
    PaneDivider(usize),
    /// 拆分的终端标签中第几条分隔线。
    TerminalSplit(usize),
    /// 终端分栏之间的第几条分隔线。
    TerminalGroupSplit(usize),
    /// 第几栏竖向终端列表的左边缘。
    TerminalListEdge(usize),
    /// 编辑区右侧的缩略图。
    Minimap,
    /// 终端面板标签栏上的按钮。
    TerminalHeader(crate::app::terminal::HeaderHit),
    /// 「未提交的更改」标签上的段头、按钮。
    Combined(crate::app::git::combined::CombinedHit),
    /// 「未提交的更改」标签里没有可点的东西的地方。
    CombinedBody,
    /// 终端中命令块的色带与吸顶的命令行。
    TerminalBlock(crate::app::terminal::BlockHit),
    /// Agent 工作区面板、分隔条、补全浮窗与模态浮层。
    Agent(AgentPointerTarget),
    None,
}

/// Markdown 预览正文区域悬停时附带的提示目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum MarkdownTip {
    /// 可编辑的预览中鼠标下的链接（单击放置光标，`⌘`/`Ctrl` 单击才打开）。
    Link(usize),
    /// 带有 `title` 属性的图片。
    Image(usize),
}
