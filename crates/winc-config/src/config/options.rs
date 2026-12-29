//! 配置项的可选值及其序列化名称。

use std::collections::BTreeMap;

/// 终端里哪一边的 ⌥ 当 Meta 用；另一边仍然输入 `å`、`∑` 这类字符。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionAsMeta {
    /// 左边的 ⌥。
    Left,
    /// 右边的 ⌥。
    Right,
    /// 两边都是。
    Both,
    /// 两边都不当 Meta 用。
    None,
}

impl OptionAsMeta {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [OptionAsMeta; 4] = [
        OptionAsMeta::Left,
        OptionAsMeta::Right,
        OptionAsMeta::Both,
        OptionAsMeta::None,
    ];

    /// 返回该变体在配置文件里的写法。
    pub fn name(self) -> &'static str {
        match self {
            OptionAsMeta::Left => "left",
            OptionAsMeta::Right => "right",
            OptionAsMeta::Both => "both",
            OptionAsMeta::None => "none",
        }
    }
}

/// 在终端里右键单击的作用。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalRightClick {
    /// 弹出终端的菜单。
    #[default]
    Menu,
    /// 有所选内容时复制并取消选择，否则粘贴；按住 ⌥（Alt）时仍弹出菜单。
    CopyOrPaste,
}

impl TerminalRightClick {
    /// 全部选项，顺序与设置中菜单的顺序一致。
    pub const ALL: [TerminalRightClick; 2] =
        [TerminalRightClick::Menu, TerminalRightClick::CopyOrPaste];
}

/// Vim 模式下无名寄存器与系统剪贴板的同步方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VimClipboard {
    /// 只有 `"+`、`"*` 使用系统剪贴板。
    #[default]
    Register,
    /// 复制时同时写入系统剪贴板。
    Yank,
    /// 无名寄存器与系统剪贴板同步。
    Always,
}

impl VimClipboard {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Register, Self::Yank, Self::Always];
}

/// 什么时候自动保存有修改的文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoSave {
    /// 不自动保存。
    #[default]
    Off,
    /// 切换标签、编辑区失去焦点（例如切到终端）或窗口失去焦点时保存。
    OnFocusChange,
    /// 停止输入一段时间后保存，切换焦点时也保存。
    AfterDelay,
}

impl AutoSave {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Off, Self::OnFocusChange, Self::AfterDelay];
}

/// 「在文件中查找」打开在哪里。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchStyle {
    /// 侧栏的搜索面板。
    Sidebar,
    /// 浮在窗口中的对话框。
    Dialog,
}

impl SearchStyle {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 2] = [Self::Sidebar, Self::Dialog];
}

/// 把目录拖进已打开目录的窗口时怎样处理。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FolderDrop {
    /// 每次询问。
    #[default]
    Ask,
    /// 加为窗口的附加目录。
    Add,
    /// 不添加，按落点处理：落在编辑区时打开该目录，落在文件树上时复制进目标目录。
    Open,
}

impl FolderDrop {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Ask, Self::Add, Self::Open];
}

/// 保存时代码操作的触发时机（`format.codeActionsOnSave` 的值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeActionOnSave {
    /// 仅手动保存时执行（`"explicit"`）。
    Explicit,
    /// 手动保存与自动保存时都执行（`"always"`）。
    Always,
    /// 禁用该操作（`"never"`），可覆盖全局或旧开关。
    Never,
}

impl CodeActionOnSave {
    /// 配置中的写法。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Always => "always",
            Self::Never => "never",
        }
    }

    /// 按配置中的写法解析；不认识的返回 `None`。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "explicit" => Some(Self::Explicit),
            "always" => Some(Self::Always),
            "never" => Some(Self::Never),
            _ => None,
        }
    }
}

/// `format.codeActionsOnSave`：全局按操作类别配置，以及按语言 id 覆盖。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodeActionsOnSave {
    /// 适用于全部语言的代码操作类别 → 触发时机。
    pub global: BTreeMap<String, CodeActionOnSave>,
    /// 按语言 id 覆盖：语言 id →（代码操作类别 → 触发时机）。
    pub languages: BTreeMap<String, BTreeMap<String, CodeActionOnSave>>,
}

impl CodeActionsOnSave {
    /// 既没有全局项也没有语言覆盖。
    pub fn is_empty(&self) -> bool {
        self.global.is_empty() && self.languages.is_empty()
    }

    /// 合并用户配置与项目配置在 `language` 下生效的 `codeActionsOnSave` 映射：
    /// 用户全局 → 用户语言覆盖 → 项目全局 → 项目语言覆盖，后者覆盖前者。
    pub fn resolve(
        user: &Self,
        project: Option<&Self>,
        language: &str,
    ) -> BTreeMap<String, CodeActionOnSave> {
        let mut merged = user.global.clone();
        if let Some(overrides) = user.languages.get(language) {
            merged.extend(overrides.iter().map(|(k, &v)| (k.clone(), v)));
        }
        if let Some(project) = project {
            merged.extend(project.global.iter().map(|(k, &v)| (k.clone(), v)));
            if let Some(overrides) = project.languages.get(language) {
                merged.extend(overrides.iter().map(|(k, &v)| (k.clone(), v)));
            }
        }
        merged
    }
}

/// 把配置中写的编码名（不区分大小写、容忍常见别名如 `utf8`、`gb2312`、`shift-jis`、`latin1`）
/// 规范化为 `Encoding::from_key` 接受的标准名称；不认识的返回 `None`。
pub fn canonical_encoding(input: &str) -> Option<&'static str> {
    let key: String = input
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match key.as_str() {
        "utf8" => Some("UTF-8"),
        "utf8bom" | "utf8withbom" => Some("UTF-8 BOM"),
        "utf16le" => Some("UTF-16LE"),
        "utf16be" => Some("UTF-16BE"),
        "gb18030" => Some("gb18030"),
        "gbk" | "gb2312" | "cp936" | "windows936" => Some("GBK"),
        "big5" | "cp950" => Some("Big5"),
        "shiftjis" | "sjis" | "cp932" | "windows31j" => Some("Shift_JIS"),
        "eucjp" => Some("EUC-JP"),
        "euckr" | "cp949" => Some("EUC-KR"),
        "windows1252" | "cp1252" | "latin1" | "iso88591" => Some("windows-1252"),
        "macintosh" | "macroman" => Some("macintosh"),
        "windows1250" | "cp1250" => Some("windows-1250"),
        "windows1251" | "cp1251" => Some("windows-1251"),
        "koi8r" => Some("KOI8-R"),
        "windows1253" | "cp1253" => Some("windows-1253"),
        "windows1254" | "cp1254" | "iso88599" => Some("windows-1254"),
        "windows1255" | "cp1255" => Some("windows-1255"),
        "windows1256" | "cp1256" => Some("windows-1256"),
        "windows1257" | "cp1257" => Some("windows-1257"),
        "windows1258" | "cp1258" => Some("windows-1258"),
        "windows874" | "cp874" | "iso885911" => Some("windows-874"),
        _ => None,
    }
}

/// 规范化 `files.fallbackEncodings` 中使用的非 UTF-8 候选编码名称；UTF-8/UTF-16 与不认识的名称返回 `None`。
pub fn canonical_fallback_encoding(input: &str) -> Option<&'static str> {
    let canonical = canonical_encoding(input)?;
    if matches!(canonical, "UTF-8" | "UTF-8 BOM" | "UTF-16LE" | "UTF-16BE") {
        return None;
    }
    Some(canonical)
}

/// 大纲的位置（`editor.outlinePosition`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutlinePosition {
    /// 侧栏文件树的下方。
    #[default]
    Sidebar,
    /// 编辑区下方的辅助栏中的一个标签。
    Bottom,
    /// 编辑区右侧的辅助栏中的一个标签。早先的版本中这个取值是编辑区右侧单独的一栏，现在由
    /// 右侧的辅助栏代替。
    Right,
}

impl OutlinePosition {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Sidebar, Self::Bottom, Self::Right];

    /// 配置中的写法。
    pub fn key(self) -> &'static str {
        match self {
            Self::Sidebar => "sidebar",
            Self::Bottom => "bottom",
            Self::Right => "right",
        }
    }
}

/// 文件树的排序方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TreeSortOrder {
    /// 目录在前，同类按名称自然排序。
    #[default]
    Name,
    /// 目录在前，同类按修改时间倒序（最近修改的在前），时间相同时按名称自然排序。
    Modified,
    /// 目录在前（按名称自然排序），随后文件按扩展名自然排序（不区分大小写，无扩展名的空扩展名
    /// 组在前），同组按名称自然排序。
    Type,
}

impl TreeSortOrder {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Name, Self::Modified, Self::Type];
}

/// 复制路径时用的分隔符。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PathSeparator {
    /// 保持路径原有的分隔符：本机的路径和 Windows 主机上的绝对路径用系统的写法，其他远端和 WSL
    /// 路径用 `/`。
    #[default]
    Auto,
    /// 全部写成 `/`。
    Slash,
    /// 全部写成 `\`。
    Backslash,
}

impl PathSeparator {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Auto, Self::Slash, Self::Backslash];

    /// 把 `path` 里的分隔符换成这种写法；自动时原样返回。
    pub fn apply(self, path: &str) -> String {
        match self {
            Self::Auto => path.to_owned(),
            Self::Slash => path.replace('\\', "/"),
            Self::Backslash => path.replace('/', "\\"),
        }
    }
}

/// 启动或新建窗口且无可恢复的内容时打开的页面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupView {
    /// 开始页。
    #[default]
    StartPage,
    /// 一个未命名文件。
    NewFile,
    /// 编辑区中的一个终端。
    Terminal,
}

impl StartupView {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::StartPage, Self::NewFile, Self::Terminal];
}

/// 拉取当前分支时怎样并入上游的提交。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PullMode {
    /// 按 Git 的配置（`branch.<分支>.rebase`、`pull.rebase`），都没有配置时合并。
    #[default]
    Config,
    /// 合并（`git pull --no-rebase`）。
    Merge,
    /// 把本地提交变基到上游之上（`git pull --rebase`）。
    Rebase,
}

impl PullMode {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Config, Self::Merge, Self::Rebase];

    /// 是否变基；按 Git 配置时为 `None`。
    pub fn rebase(self) -> Option<bool> {
        match self {
            Self::Config => None,
            Self::Merge => Some(false),
            Self::Rebase => Some(true),
        }
    }
}

/// 【Winc Agent】【用量单位】统计页面缩写 Token 数量时使用的进位方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenUnit {
    /// 每四位进位，显示万、亿等单位。
    Chinese,
    /// 每三位进位，显示 K、M、B 等单位。
    International,
}

/// 调用模型的接口协议：请求的路径、认证的请求头、请求和响应的写法都随协议而定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiProtocol {
    /// `POST /chat/completions`，`Authorization: Bearer` 认证。
    #[default]
    ChatCompletions,
    /// `POST /responses`，`Authorization: Bearer` 认证。
    Responses,
    /// `POST /messages`，`x-api-key` 认证。
    Messages,
    /// `POST /interactions`，`x-goog-api-key` 认证。
    Interactions,
}

impl AiProtocol {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 4] = [
        Self::ChatCompletions,
        Self::Responses,
        Self::Messages,
        Self::Interactions,
    ];

    /// 返回配置文件中的写法。
    pub fn key(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chatCompletions",
            Self::Responses => "responses",
            Self::Messages => "messages",
            Self::Interactions => "interactions",
        }
    }

    /// 返回协议的名称，用于设置中的显示。
    pub fn name(self) -> &'static str {
        match self {
            Self::ChatCompletions => "Chat Completions",
            Self::Responses => "Responses",
            Self::Messages => "Messages",
            Self::Interactions => "Interactions",
        }
    }

    /// 返回未设置接口地址时使用的官方地址。
    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::ChatCompletions | Self::Responses => "https://api.openai.com/v1",
            Self::Messages => "https://api.anthropic.com/v1",
            Self::Interactions => "https://generativelanguage.googleapis.com/v1beta",
        }
    }
}

/// 日志和文件历史显示在哪里。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogPlacement {
    /// 窗口底部、侧栏和编辑区下方的 Git 面板。
    #[default]
    Panel,
    /// 编辑区的标签。
    Editor,
}

impl LogPlacement {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 2] = [Self::Panel, Self::Editor];
}

/// 点击工作树时在哪个窗口打开它。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorktreeOpen {
    /// 每次询问。
    #[default]
    Ask,
    /// 在新窗口中打开，当前窗口不变。
    NewWindow,
    /// 在当前窗口中打开，替换当前打开的目录。
    CurrentWindow,
}

impl WorktreeOpen {
    /// 全部取值，按设置菜单中的顺序排列。
    pub const ALL: [Self; 3] = [Self::Ask, Self::NewWindow, Self::CurrentWindow];
}

/// Vim 模式下映射生效的模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimMapMode {
    /// 普通模式。
    Normal,
    /// 可视模式。
    Visual,
    /// 插入模式。
    Insert,
    /// 已输入操作符、等待动作时。
    Operator,
}

impl VimMapMode {
    /// 各模式及其在配置文件中的写法。
    pub const NAMES: [(Self, &'static str); 4] = [
        (Self::Normal, "normal"),
        (Self::Visual, "visual"),
        (Self::Insert, "insert"),
        (Self::Operator, "operator"),
    ];
}

/// Vim 模式下的一条映射。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VimMapping {
    /// 生效的模式。
    pub mode: VimMapMode,
    /// 左侧的按键，按键记法。
    pub keys: String,
    /// 右侧：按键记法，或命令的英文名或界面上的名称。
    pub to: String,
}

/// 配色方案的选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeChoice {
    /// 跟随系统的浅色或深色外观。
    Auto,
    /// 强制使用深色配色。
    Dark,
    /// 强制使用浅色配色。
    Light,
}

impl ThemeChoice {
    /// 全部选项（跟随 / 浅色 / 深色）。
    pub const ALL: [ThemeChoice; 3] = [ThemeChoice::Auto, ThemeChoice::Light, ThemeChoice::Dark];
}
