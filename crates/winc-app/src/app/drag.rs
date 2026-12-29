//! 鼠标拖动过程中保存的目标与几何状态。

use super::{AuxTab, DocumentId, Rect, Scrollbar, diff, git, terminal};

/// 正在进行的鼠标拖动。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Drag {
    None,
    /// 拖选三栏合并只读一侧的文字。
    MergeSelectSide {
        side: usize,
        unit: crate::app::diff::SelectUnit,
        origin: (usize, usize),
    },
    /// 拖动设置卡片的标题行；`grab` 是按下处相对卡片左上角的位置。
    SettingsCard {
        grab: (f32, f32),
    },
    /// 拖动在文件中查找的对话框的标题行；`grab` 是按下处相对对话框左上角的位置。
    SearchDialog {
        grab: (f32, f32),
    },
    /// 拖动在文件中查找的对话框的边缘：拖动的边、按下的位置和按下时对话框的位置。
    SearchDialogEdge {
        edge: (i8, i8),
        from: (f32, f32),
        rect: Rect,
    },
    /// 拖选文字。
    ///
    /// `by_word` 表示双击后按词扩展；`origin` 是起点（按词时是起始词的范围）。
    Select {
        by_word: bool,
        origin: (usize, usize),
    },
    /// 无修饰键的单击拖选：按住 `⇧⌥`（IDEA 方案中也可以只按 `⌥`）时改为从按下处框选一列，松开后
    /// 回到普通拖选。
    ///
    /// `origin` 是按下处的字符偏移，`units` 是按下处的（行，显示列），`columns` 表示当前是否
    /// 处于列选择。
    SelectSwitch {
        origin: usize,
        units: (usize, usize),
        columns: bool,
        /// 触控板可能延迟抬起。切入列选择前等待指针确实离开按修饰键时的位置。
        pending: Option<(f32, f32)>,
    },
    /// 拖选整行：三击或点击行号栏后，按整行扩大选区；`line` 是按下的那一行。
    SelectLine {
        line: usize,
    },
    /// 列选择：`⇧⌥` 拖动或中键拖动；`anchor` 是按下处的（行，显示列）。
    Columns {
        anchor: (usize, usize),
    },
    /// 等待区分多光标单击和拖选。按下时保留原选区，避免快捷键作用到尚未确认的光标。
    AltClick {
        origin: (f32, f32),
        pos: usize,
        shift: bool,
    },
    /// `⌥` 拖动：添加一个选区，按 `unit` 扩展，`origin` 是按下时选中的范围（字符偏移）。
    AddSelect {
        unit: diff::SelectUnit,
        origin: (usize, usize),
    },
    /// 在选中的文字上按下（见 `App::press_on_selection`）：`press` 是按下处的窗口坐标，`at` 是
    /// 没有拖动就松开时放置光标的位置（字符偏移），`moving` 表示已越过阈值、正在拖动文字。
    MoveText {
        press: (f32, f32),
        at: usize,
        moving: bool,
    },
    Splitter {
        start_x: f32,
        start_width: f32,
    },
    /// 在日志详情中拖选文字（`App::drag_log_text`）。
    LogText,
    /// 在十六进制视图中拖选字节（`App::drag_hex`）。
    Hex,
    /// 在 Markdown 预览中拖选文字（`App::drag_markdown`）。
    MarkdownText,
    /// 拖动 Markdown 预览中块的把手，调整块在原文中的先后（`App::drag_markdown_block`）。
    MarkdownBlock,
    /// 拖动预览中图片的把手调整大小（`App::drag_image_resize`）。
    ImageResize,
    /// 仅在按下时所在的页面节点内扩展选区。
    PageText {
        doc: DocumentId,
        code: Option<u64>,
    },
    /// 在插件页面的画布上按住按键，拖动可以离开画布。
    PageCanvas,
    /// 拖动插件页面动画的进度条。
    PageScrub {
        doc: DocumentId,
        rect: Rect,
    },
    /// 拖动插件页面中的滑钮，记录完整轨道和所选滑钮。
    PageSlider {
        doc: DocumentId,
        rect: Rect,
        high: bool,
    },
    /// 在表格中拖选单元格（`App::drag_table`）。
    TableCells,
    /// 拖动图片预览中的图片（`App::drag_picture`）；`at` 是上一次的鼠标位置（窗口坐标）。
    Picture {
        at: (f32, f32),
    },
    /// 在终端中拖选文字。
    TerminalSelect,
    /// 终端中的程序启用了鼠标上报：按住参数所示的按键拖动，松开时上报。
    TerminalMouse(winc_pty::input::Button),
    /// 拖动编辑区与终端面板之间的间距：按下时的坐标与面板当时的尺寸。
    ///
    /// 面板位于下方时为纵坐标和高度，位于右侧时为横坐标和宽度。
    TerminalDivider {
        /// 此次拖动所调整的停靠面板。
        dock: terminal::Dock,
        start: f32,
        size: f32,
    },
    /// 拖动编辑区与插件面板之间的间距：按下时的横坐标和面板当时的宽度（逻辑像素）。
    PluginPanelDivider {
        start: f32,
        size: f32,
    },
    /// 拖动 Git 面板的上沿：按下时的纵坐标、面板当时的高度（逻辑像素）。
    GitPanelDivider {
        start: f32,
        size: f32,
    },
    /// 按住辅助标签（或文件树下方大纲的标题行）准备拖到另一个辅助栏：按下时的位置；拖出一段
    /// 距离后 `moving` 为真，松开时放进鼠标下的辅助栏（见 [`App::aux_drop_at`]）。
    AuxTab {
        tab: AuxTab,
        from: (f32, f32),
        moving: bool,
    },
    /// 拖动大纲标题行的上沿：按下时的纵坐标、符号列表当时的高度（逻辑像素）。
    OutlineDivider {
        start: f32,
        size: f32,
    },
    /// 拖动「已打开」标题行的上沿：按下时的纵坐标、列表当时的高度（逻辑像素）。
    OpenEditorsDivider {
        start: f32,
        size: f32,
    },
    /// 拖动文件树下方一个插件收缩栏的上沿：第几栏、按下时的纵坐标、页面当时的高度（逻辑像素）。
    SectionDivider {
        index: usize,
        start: f32,
        size: f32,
    },
    /// 拖动提交视图中提交历史、工作树或储藏区域的上沿分隔线：区域、按下时纵坐标、区域当时的高度
    /// （逻辑像素）。
    CommitDrawerDivider {
        drawer: git::commit::CommitDrawer,
        start: f32,
        size: f32,
    },
    /// 拖动分栏预览中间的分隔线：按下时的坐标（左右分栏为横坐标，上下分栏为纵坐标）、在前的
    /// 一边（左边或上边）当时的宽度或高度（逻辑像素）。
    SplitDivider {
        start: f32,
        first: f32,
    },
    /// 拖动 Markdown 钉住目录的右边缘：按下时的横坐标、目录当时的宽度（逻辑像素）。
    MarkdownTocDivider {
        start: f32,
        size: f32,
    },
    /// 拖动编辑区窗格之间的第 `index` 道分隔线。
    PaneDivider {
        index: usize,
    },
    /// 拖动拆分的终端标签中的第 `index` 条分隔线（见 `App::drag_terminal_split`）。
    TerminalSplit {
        index: usize,
    },
    /// 拖动终端分栏之间的第 `index` 条分隔线（见 `App::drag_terminal_group_split`）。
    TerminalGroupSplit {
        index: usize,
    },
    /// 拖动第 `group` 栏竖向终端列表的左边缘：按下时的横坐标、列表当时的宽度（逻辑像素）。
    TerminalListEdge {
        group: usize,
        start: f32,
        size: f32,
    },
    /// 拖动日志标签中列表与详情之间的分隔线：按下时的横坐标、详情栏当时的宽度。
    LogDivider {
        start_x: f32,
        start_width: f32,
    },
    /// 拖动日志标签中分支面板的右边缘：按下时的横坐标、面板当时的宽度。
    LogBranches {
        start_x: f32,
        start_width: f32,
    },
    /// 拖动差异左侧文件栏的右边缘：按下时的横坐标、文件栏当时的宽度。
    DiffFiles {
        start_x: f32,
        start_width: f32,
    },
    /// 拖动并排差异的连接带，记录拖动基准的横坐标和左侧文字区宽度（逻辑像素）。
    DiffSplit {
        start_x: f32,
        start_left: f32,
    },
    /// 拖动日志列表里作者一列的左边缘：按下时的横坐标、作者一列当时的宽度。
    LogColumn {
        start_x: f32,
        start_width: f32,
    },
    /// 拖动日志列表里独立分支列的左边缘：按下时的横坐标、独立分支列当时的宽度。
    LogRefsColumn {
        start_x: f32,
        start_width: f32,
    },
    /// 拖动调试面板子栏之间的分隔条（0 为调用栈与变量之间，1 为变量与输出之间）。
    DebugSplitter(usize),
    /// 拖动缩略图的滑块；指针在纵坐标 `from`（逻辑像素）时，滚动位置是 `scroll`。
    Minimap {
        from: f32,
        scroll: f64,
    },
    /// 拖动滚动条。
    ///
    /// `grab` 是按下点到滑块起点（顶边或左边）的距离（像素）。
    Scrollbar {
        bar: Scrollbar,
        grab: f32,
    },
    /// 在当前持有焦点的输入框中拖选文字。
    Field,
    /// 在差异右侧拖选：`unit` 为扩展单位（字、词或行），`origin` 为按下时选中的范围
    /// （右侧文档中的字符偏移）；`add` 为 `true` 时表示 `⌥` 拖动，只修改主选区并保留其余光标。
    DiffSelect {
        unit: diff::SelectUnit,
        origin: (usize, usize),
        add: bool,
    },
    /// 在差异右侧进行列选择（`⇧⌥` 拖动、中键拖动）；`anchor` 是按下处的（行，显示列）。
    DiffColumns {
        anchor: (usize, usize),
    },
    /// 在差异右侧按下，继续拖动时转为 [`Drag::DiffColumns`]。
    DiffColumnClick {
        origin: (f32, f32),
        anchor: (usize, usize),
    },
    /// 在差异的只读一侧拖选；`unit`、`origin` 的含义同 [`Drag::DiffSelect`]，
    /// 位置按第 `side` 侧的文本计算。
    DiffSelectRead {
        side: usize,
        unit: diff::SelectUnit,
        origin: (usize, usize),
    },
    /// 拖动右侧 Agent 停靠栏与编辑区之间的分隔条，记录按下时的横坐标与起始宽度。
    AgentDivider {
        anchor: f32,
        start_width: f32,
    },
    /// 在 Agent 助手回复正文中拖选文本。
    AgentText,
    /// 在 Agent 内置图片查看器画布中按住左键拖拽平移图片。
    AgentImagePan {
        anchor: (f32, f32),
        start_pan: (f32, f32),
    },
    /// 在模型选择器「排序」视图中按住左键纵向拖拽调整模型顺序。
    AgentModelOrder,
}

impl Drag {
    /// 等待后续位移确认的多光标或列选择，键盘操作优先于尚未结束的点击。
    pub(super) fn pending_selection(self) -> bool {
        matches!(
            self,
            Self::AltClick { .. }
                | Self::SelectSwitch {
                    pending: Some(_),
                    ..
                }
        )
    }

    /// 是否为编辑区中的文本拖动：拖选、按行或列选择、添加选区、拖动文字。
    pub(super) fn on_text(self) -> bool {
        matches!(
            self,
            Drag::Select { .. }
                | Drag::SelectSwitch { .. }
                | Drag::SelectLine { .. }
                | Drag::Columns { .. }
                | Drag::AltClick { .. }
                | Drag::AddSelect { .. }
                | Drag::MoveText { .. }
        )
    }
}
