//! 用户配置和项目配置：读入、校验、写回，以及配置文件的位置。
//!
//! 每一项设置的键名和读写规则由 `fields` 模块给出。

mod auto_pairs;
mod completion;
pub use completion::ConfigFile;
use completion::Hint;
mod display;
mod edit;
mod fields;
pub use edit::{Backup, CommandConflict, Saved, move_server_options, server_settings_span};
mod options;
mod persistence;
mod plugins;
mod proxy;
mod remote_host;
mod transfer;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::files::config_dir;
use crate::json::Json;
use crate::{
    ConfigProblem,
    problem::{self, Problems},
};
use fields::*;
use winc_i18n::{LocaleChoice, t};

pub use auto_pairs::{AutoPair, AutoPairs};
pub use display::{
    BackgroundFit, BracketGuides, CursorStyle, RenderWhitespace, SmoothCaret, SplitPosition,
    TextWidth,
};
pub use fields::add_settings_sections;
pub use options::*;
pub use plugins::plugins_dir;
pub use remote_host::{ForwardPort, RemoteHost};
pub use transfer::{Imported, export_config, import_config};

/// [`Config::format_commands`]、[`Config::fix_commands`] 中表示这种语言不用工具的值，配置文件中
/// 写作 `false`。
pub const NO_TOOL: &str = "";
/// `lsp.select` 中表示使用项目目录中找到的服务器的值。
pub const ENVIRONMENT_SELECT: &str = "environment";

/// 用户配置。
///
/// 每一项都是可选的，`None`（集合类型为空）表示用户没写过，使用默认值。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    /// 编辑区等宽字体，可以是字体名（如 `Menlo`），也可以是字体文件路径。
    pub editor_font: Option<String>,
    /// 编辑区字号（点）。
    ///
    /// 可用范围见 [`Config::EDITOR_SIZE_RANGE`]。
    pub editor_size: Option<f32>,
    /// 编辑区行高与字号之比；未设置时为 20/13，即 13 号字配 20 像素的行高。
    ///
    /// 行高为字号乘该值后取整到整像素，随字号一同缩放。可用范围见 [`Config::LINE_HEIGHT_RANGE`]。
    pub editor_line_height: Option<f32>,
    /// 编辑区等宽文字的字重，默认为 400，与界面字重无关；终端未设置 `terminal.fontWeight` 时
    /// 同样使用该字重。
    ///
    /// 可用范围见 [`Config::FONT_WEIGHT_RANGE`]。
    pub editor_font_weight: Option<u16>,
    /// 字体支持时把 `->`、`===` 等相邻的符号画成连写的字形，默认为否。
    pub editor_font_ligatures: Option<bool>,
    /// 编辑区等宽文字启用的 OpenType 字体特性（如 `ss01, zero, -calt, cv01=2`）；
    /// 终端未设置 `terminal.fontFeatures` 时同样继承此设置。
    pub editor_font_features: Option<String>,
    /// 代码注释是否使用斜体，默认为是。
    pub editor_italic_comments: Option<bool>,
    /// 按住 Ctrl（macOS 为 ⌘）滚动滚轮时是否缩放编辑区、终端、Markdown 预览、PDF 和图片，
    /// 默认为是。关闭后按住修饰键滚动仍是滚动。
    pub wheel_zoom: Option<bool>,
    /// 发送 `.http` 请求后是否把响应显示在请求文件旁边的窗格里（没有分屏时向右拆分），默认为否，
    /// 响应在当前窗格的标签中显示。
    pub http_split_response: Option<bool>,
    /// 单击定义、实现、用法等位置浮窗中的一项时是否在旁边的窗格打开，默认为否。
    pub open_places_beside: Option<bool>,
    /// 前台窗格最多同时打开的标签数；超出时关闭最久没有使用的、没有未保存修改且未固定的标签。
    /// 0 或未设置为不限制。可用范围见 [`Config::MAX_TABS_RANGE`]。
    pub max_tabs: Option<usize>,
    /// 界面字体（文件树、标签、状态栏）。
    pub ui_font: Option<String>,
    /// 界面字号（点）。
    ///
    /// 可用范围见 [`Config::UI_SIZE_RANGE`]。
    pub ui_size: Option<f32>,
    /// 界面缩放（百分比）：整个窗口（界面、编辑区和终端）按此比例放大或缩小，叠加在系统的
    /// 显示缩放之上。
    ///
    /// 可用范围见 [`Config::ZOOM_RANGE`]。
    pub ui_zoom: Option<u16>,
    /// 界面文字的字重，默认为 400（各字体自身的字重）；范围见 [`Config::FONT_WEIGHT_RANGE`]。
    /// 编辑区和终端的字重分别由 `editor.fontWeight`、`terminal.fontWeight` 设置。
    pub ui_font_weight: Option<u16>,
    /// 窗口背景图片的路径；没写时没有背景图。
    pub ui_background_image: Option<String>,
    /// 背景图片在底色之上的不透明度（百分比），默认为 15；范围见
    /// [`Config::BACKGROUND_OPACITY_RANGE`]。
    pub ui_background_opacity: Option<f32>,
    /// 背景图片的显示方式，默认为填充。
    pub ui_background_fit: Option<BackgroundFit>,
    /// 是否用系统的标题栏（配置中的 `"titleBarStyle": "native"`）。
    ///
    /// 写成 `"custom"` 或没写时，窗口按钮在 winc 的顶栏中绘制。只影响 macOS 以外的平台。
    pub ui_native_title_bar: Option<bool>,
    /// 是否播放界面的过渡动画（面板、弹出层、列表的变化）。
    ///
    /// 没写时跟随系统的「减弱动态效果」设置；系统没有该设置或未读取时为是。
    pub ui_animations: Option<bool>,
    /// 制表符的显示宽度（空格数）；文件用制表符缩进时，也是每级缩进的宽度。
    ///
    /// 空格缩进的宽度不取此值，按文件内容判断，判断不出时用语言的默认缩进。
    ///
    /// 可用范围见 [`Config::TAB_WIDTH_RANGE`]。
    pub tab_width: Option<usize>,
    /// 按 Tab 键缩进时是否使用空格替代制表符（`editor.insertSpaces`）；未设置时按语言默认值。
    pub insert_spaces: Option<bool>,
    /// 什么时候自动保存修改，默认不保存。
    pub auto_save: Option<AutoSave>,
    /// 热退出：退出时不逐个询问是否保存，未保存的内容在下次启动时恢复，默认为开。
    pub hot_exit: Option<bool>,
    /// 关闭标签时是否不询问保存、直接放弃未保存的修改，默认为否。不影响退出和关闭窗口。
    pub close_without_saving: Option<bool>,
    /// 关闭窗口或退出前是否先确认，默认为否。
    pub confirm_close: Option<bool>,
    /// macOS 上关闭最后一个窗口时是否退出应用，默认为否（应用留在程序坞中）；其他平台上关闭
    /// 最后一个窗口总是退出。
    pub quit_on_last_window_close: Option<bool>,
    /// 没有打开目录的窗口在关闭最后一个标签后是否随之关闭，默认为否（回到开始页）。打开了目录的
    /// 窗口不受影响。
    pub close_when_empty: Option<bool>,
    /// 启动时打开上次退出时打开的目录和标签，没有打开目录时恢复当时的文件标签，默认为开。
    ///
    /// 关闭后每次启动都显示开始页；命令行指定了目录或文件时仍然打开。
    pub restore_folder: Option<bool>,
    /// 启动或新建窗口且无可恢复的目录和标签时打开的页面，默认为开始页。
    pub startup_view: Option<StartupView>,
    /// 打开的目录是否记入最近列表，默认为是。
    ///
    /// 关闭后打开目录不再加入最近列表，已有的记录保留。上次的目录、现场和别名仍然记下，
    /// 启动时的恢复不受影响。
    pub record_recent_folders: Option<bool>,
    /// 打开的文件是否记入最近列表，默认为是。关闭后打开文件不再加入最近列表，已有的记录保留。
    pub record_recent_files: Option<bool>,
    /// 新建的未命名文件的语言（语言的标识，如 `markdown`）；未设置时为纯文本。
    pub default_language: Option<String>,
    /// 用户指定的文件类型（`editor.extensionLanguages`），按文件名、模式、扩展名的顺序匹配，
    /// 优先于窗口和内置规则。
    /// 键为扩展名（`rs`）、文件名（`tsconfig.json`）或模式（`*.local.json`、`.vscode/*.json`），
    /// 值为语言标识。模式从路径末尾逐段匹配，`*` 和 `?` 分别匹配任意多个字符和一个字符，
    /// `**` 匹配零个或多个目录。
    pub extension_languages: BTreeMap<String, String>,
    /// 向空的未命名纯文本文档粘贴时是否按内容识别语言，默认为是。
    pub detect_language_on_paste: Option<bool>,
    /// 是否可以拖动选中的文字来移动或复制（`editor.dragAndDrop`），默认为是。
    pub drag_and_drop: Option<bool>,
    /// 按字符组控制括号和引号的自动配对。
    pub auto_pairs: AutoPairs,
    /// 把目录拖进已打开目录的窗口时怎样处理，默认每次询问。
    pub drop_folder: Option<FolderDrop>,
    /// 「在文件中查找」打开在哪里；没写时按键位方案：`idea` 为对话框，否则为侧栏。
    pub find_in_files: Option<SearchStyle>,
    /// 已经打开了目录的窗口里再打开另一个目录时，`true` 在新窗口打开，`false` 在此窗口打开
    /// （替换当前目录）；没写时每次询问。
    ///
    /// 提示框上勾选「不再询问」后写入当时的选择，可在设置中修改或恢复为每次询问。
    pub open_folder_in_new_window: Option<bool>,
    /// 从窗口外（系统、命令行、「打开」面板）打开不在任何窗口目录中的文件时，是否不加入当前
    /// 窗口，改在没有打开目录的窗口或新窗口中打开，默认为否。在某个窗口目录中的文件总是在该窗口
    /// 打开。
    pub open_files_in_new_window: Option<bool>,
    /// 滚动时，把已滚出可视区域的函数、类、标题的开头行固定在编辑区顶部，默认为开。
    pub sticky_scroll: Option<bool>,
    /// 自动换行：按编辑区宽度把长行断开显示（不修改文件），默认为否。
    pub word_wrap: Option<bool>,
    /// CSV、TSV 按列对齐显示（不修改文件），默认为开；关闭时按原文排布，仍按列着色。
    pub align_columns: Option<bool>,
    /// 超长行显示全部内容，而不是只显示开头的一部分，默认为否。
    pub whole_lines: Option<bool>,
    /// 在编辑区右侧显示缩略图，默认为否。
    pub minimap: Option<bool>,
    /// 在行号栏标出未保存的修改（与已保存的版本比较），默认为否；文件在 Git 仓库的 `HEAD` 中
    /// 时以 Git 的改动标记为准。
    pub mark_unsaved_changes: Option<bool>,
    /// 鼠标滚轮每滚一格平滑地滑到位，而不是立即跳到，默认为是。
    pub smooth_scrolling: Option<bool>,
    /// 鼠标滚轮每格滚动距离的倍数，默认为 1。
    pub mouse_wheel_scroll_sensitivity: Option<f32>,
    /// 光标移动时滑到新位置的方式，默认为不播放动画。
    pub smooth_caret_movement: Option<SmoothCaret>,
    /// 编辑区和差异视图中光标的形状，默认为竖线；开启 Vim 模式时只用于插入模式。
    pub cursor_style: Option<CursorStyle>,
    /// 编辑区和输入框的光标是否闪烁，默认为是；终端光标由 `terminal_cursor_blinking` 决定。
    pub cursor_blinking: Option<bool>,
    /// 显示大纲（当前文件的函数、类型、标题），默认为是。
    pub outline: Option<bool>,
    /// 大纲的位置：侧栏文件树的下方（默认），或编辑区下方、右侧的辅助栏中的一个标签。配置中
    /// 写作 `editor.outlinePosition`，取值为 `sidebar`、`bottom` 或 `right`。
    pub outline_position: Option<OutlinePosition>,
    /// 显示「已打开」面板（当前打开的所有标签页），默认为否。
    pub open_editors: Option<bool>,
    /// 「已打开」的位置：侧栏文件树的下方（默认），或编辑区下方、右侧的辅助栏中的一个标签。
    /// 配置中写作 `editor.openEditorsPosition`，取值为 `sidebar`、`bottom` 或 `right`。
    pub open_editors_position: Option<OutlinePosition>,
    /// 何时显示空格和制表符，默认为选中时。
    pub render_whitespace: Option<RenderWhitespace>,
    /// 在行尾标出该行的换行符（LF、CRLF 或 CR），默认为否。
    pub render_line_endings: Option<bool>,
    /// 用标签标出不可见的控制字符（如 VT、FS、STX 等），默认为是。
    pub render_control_characters: Option<bool>,
    /// 在错误和警告所在行的行尾显示说明，并为该行铺一层浅色，默认为否。
    pub inline_diagnostics: Option<bool>,
    /// 悬停卡片优先放在所在行的上方，上方放不下时放在下方，默认为否。
    pub hover_above: Option<bool>,
    /// 指针停在图片路径上时预览本地或工作区中的图片，默认为否。
    pub preview_images_on_hover: Option<bool>,
    /// 在颜色字面量（`#rrggbb`、`rgb()`、`hsl()` 等）之前显示该颜色的色块，默认为是。
    pub color_decorators: Option<bool>,
    /// 显示长行参考线的列：每一项 N 在第 N 列之后（距行首 N 个字符宽处）画一条竖线；为空时不显示。
    ///
    /// 各项的可用范围见 [`Config::RULER_RANGE`]。
    pub editor_rulers: Vec<usize>,
    /// 括号对着色（彩虹括号）：按嵌套层级为配对的括号着色，未配对的括号以错误色标出；默认为是。
    pub bracket_pair_colorization: Option<bool>,
    /// 自定义按词移动与双击选词的分词符集合；未设置或为空时使用内置规则。
    pub word_separators: Option<String>,
    /// 编辑区缩进参考线：`true` 显示全部，`"active"` 只显示光标所在块，`false` 不显示；默认为全部。
    pub indent_guides: Option<BracketGuides>,
    /// 竖向括号对引导线：`false` 不显示，`"active"` 只显示光标所在的括号对，`true` 显示所有
    /// 括号对；默认为不显示。
    pub bracket_pair_guides: Option<BracketGuides>,
    /// 横向括号对引导线：取值同 [`Config::bracket_pair_guides`]，默认为 `"active"`。
    ///
    /// 只在竖向引导线显示时生效：竖向为 `false` 时不绘制任何括号对引导线。
    pub bracket_pair_guides_horizontal: Option<BracketGuides>,
    /// 是否用更深的激活色高亮光标所在的括号对，默认为是。
    pub highlight_active_bracket_pair: Option<bool>,
    /// 差异单栏显示：新旧内容上下排列，默认为否（左右并排）。
    pub diff_inline: Option<bool>,
    /// 并排的差异在每处改动较短的一侧留空，使未更改的行左右始终在同一排，默认为否（只在视口中线
    /// 附近对齐）；单栏显示时不起作用。
    pub diff_align_unchanged: Option<bool>,
    /// 差异中较长的未更改内容折叠为一行，默认为是，关闭后差异打开时就是全部展开的。
    pub diff_collapse_unchanged: Option<bool>,
    /// 差异按缩进启发式切分纯新增/纯删除，默认为是（与 `git diff --indent-heuristic` 一致）。
    pub diff_indent_heuristic: Option<bool>,
    /// 在行号栏显示行号，默认为是，关闭后折叠箭头、书签和改动标记仍然显示。
    pub line_numbers: Option<bool>,
    /// 显示窗口底部的状态栏，默认为是。
    pub status_bar: Option<bool>,
    /// 编辑器的标签按文件名加宽、显示完整的文件名，默认为是，关闭后标签有最大宽度，过长的文件名
    /// 截短。
    pub full_tab_names: Option<bool>,
    /// 在标签栏最左侧显示后退和前进按钮，默认为是。
    pub tab_bar_navigation: Option<bool>,
    /// 在编辑器标签页上显示关闭按钮，默认为是。
    pub tab_action_close_visibility: Option<bool>,
    /// 双击编辑器的标签时关闭该标签，不再用于保留预览标签，默认为否。
    pub close_tab_on_double_click: Option<bool>,
    /// 单击当前标签时开始重命名其文件，默认为是，关闭后仍可在标签菜单中选择「重命名…」。
    pub rename_on_tab_click: Option<bool>,
    /// 双击标签栏的空白处时新建未命名文件，默认为否；为否时与标题栏的其余空白处一样，按系统
    /// 设置缩放或最小化窗口。
    pub new_file_on_double_click: Option<bool>,
    /// 新窗口沿用上次关闭时的大小和位置，默认为是。
    pub restore_window: Option<bool>,
    /// 配色：`auto` 跟随系统，`dark` 或 `light` 强制指定。
    pub theme: Option<ThemeChoice>,
    /// 浅色外观时用的主题（主题的名字，如 `paper`）；没写时用默认的。
    pub light_theme: Option<String>,
    /// 深色外观时用的主题（主题的名字，如 `ember`）；没写时用默认的。
    pub dark_theme: Option<String>,
    /// 界面语言：`auto` 跟随系统的首选语言，或语言标签（如 `en-US`）指定一种语言。
    pub language: Option<LocaleChoice>,
    /// Markdown 预览是否联网加载网址的图片（README 里的徽章、截图），默认为是。
    pub markdown_remote_images: Option<bool>,
    /// Markdown 预览正文的最大宽度，默认为 [`TextWidth::Standard`]。
    pub markdown_text_width: Option<TextWidth>,
    /// Markdown 预览中比正文宽的表格是否限制在正文宽度以内，默认为否：占用两侧留白。为是时
    /// 单元格在正文宽度内折行，仍放不下的列在表格内横向滚动。
    pub markdown_fit_tables: Option<bool>,
    /// 分栏时预览的位置。配置中写作 `markdown.splitPreviewPosition`，取值为 `right`、
    /// `left`、`bottom` 或 `top`，默认为右侧。
    pub split_preview_position: Option<SplitPosition>,
    /// Markdown 预览正文的字体，写法同 [`Config::editor_font`]；未设置时与界面字体相同。
    pub markdown_font: Option<String>,
    /// Markdown 预览正文的字号（点）；未设置时随编辑区字号按比例变化。
    ///
    /// 可用范围见 [`Config::EDITOR_SIZE_RANGE`]。
    pub markdown_size: Option<f32>,
    /// Markdown 预览是否显示行号，默认为是：可编辑的预览在左侧写原文行号，其余预览在代码块中
    /// 写从 1 起的行号。
    pub markdown_line_numbers: Option<bool>,
    /// Markdown 预览中段落、列表项里的单个换行是否按空格连接（严格换行），默认为否：保留原文的
    /// 换行。为是时行尾两个空格或反斜杠才换行。
    pub markdown_strict_breaks: Option<bool>,
    /// Markdown 预览中文件开头的 front matter 是否排成一键一行的两列表，默认为否：键作表头、值在
    /// 第二行。
    pub markdown_front_vertical: Option<bool>,
    /// Markdown 预览左侧是否显示标题目录（每个标题一条横线，鼠标停留时展开为标题列表），默认为是。
    pub markdown_outline: Option<bool>,
    /// Markdown 预览是否为标题显示层级编号（1、1.1、1.1.1），默认为否：标题、标题目录和
    /// `[TOC]` 目录中显示，原文不变。
    pub markdown_number_headings: Option<bool>,
    /// Markdown 预览是否允许拖动块和列表项调整顺序，默认为否。
    pub markdown_drag: Option<bool>,
    /// Markdown 文件的源代码是否也使用写作快捷键（标题、列表、链接等），默认为是；可编辑的
    /// 预览总是使用。
    pub markdown_shortcuts: Option<bool>,
    /// 编辑 Markdown 时是否淡化光标所在段落以外的文字（专注模式），默认为否。
    pub markdown_focus: Option<bool>,
    /// 编辑 Markdown 时是否让光标所在的行停在编辑区中间（打字机模式），默认为否。
    pub markdown_typewriter: Option<bool>,
    /// 可编辑的预览中用鼠标选中文字后是否显示格式工具栏，默认为是。
    pub markdown_selection_toolbar: Option<bool>,
    /// 编译 LaTeX 的程序：完整路径或 `PATH` 里的程序名；未设置时自动查找。
    pub latex_path: Option<String>,
    /// 编辑 LaTeX 时是否淡化光标所在段落以外的文字（专注模式），默认为否。
    pub latex_focus: Option<bool>,
    /// 粘贴、拖入 Markdown 的图片的目录，相对文档所在的目录，`${filename}` 表示文档主名；未设置
    /// 时为文档所在的目录。
    pub markdown_image_folder: Option<String>,
    /// 粘贴图片的文件名（不含扩展名），`${filename}` 表示文档主名，`${date}` 表示粘贴时刻，
    /// 未设置时为 `image`。
    pub markdown_image_name: Option<String>,
    /// 是否定时检查更新（启动后 5 秒、之后每天一次），默认为是。
    ///
    /// 关闭后仍可从菜单「检查更新…」手动检查。
    pub update_auto_check: Option<bool>,
    /// 是否发送轻量匿名统计（每天最多一次，只含随机标识、版本、系统环境与启动耗时区间，不含个人
    /// 数据、路径或文档内容），默认为是。
    ///
    /// 关闭后停止后续上报并保留本地随机标识，重新开启时继续复用，不会重复计入新安装；设置环境
    /// 变量 `DO_NOT_TRACK=1` 或 `WINC_TELEMETRY=0` 同样禁用。
    pub telemetry_enabled: Option<bool>,
    /// 在文件树里拖动文件或目录时是否先确认，默认为是。
    ///
    /// 提示框上勾选「不再询问」后写成 `false`，可在设置中重新打开。
    pub confirm_drag_and_drop: Option<bool>,
    /// 在文件树中将本机文件或目录移到废纸篓前是否先确认，默认为是。永久删除始终确认。
    pub confirm_delete: Option<bool>,
    /// 文件树、Git 改动列表和历史提交的文件列表是否把连续的单子目录合并显示为一行；未设置时合并。
    pub compact_folders: Option<bool>,
    /// 在文件树中单击文件时是否在预览标签中打开；未设置时为否。
    pub preview_on_click: Option<bool>,
    /// 切换、打开文件时是否在文件树中展开并选中该文件；未设置时为是。
    pub tree_auto_reveal: Option<bool>,
    /// 文件树的排序方式，默认为按名称排序。
    pub tree_sort_order: Option<TreeSortOrder>,
    /// 复制完整路径时用的分隔符，默认保持原样。
    pub copy_path_separator: Option<PathSeparator>,
    /// 复制相对路径时用的分隔符，默认保持原样。
    pub copy_relative_path_separator: Option<PathSeparator>,
    /// 鼠标停在文件树的文件上时是否显示它的大小和修改时间；未设置时不显示。
    pub tree_show_details: Option<bool>,
    /// 在文件树的仓库根目录旁显示分支，悬停时显示改动文件数和上游差异，默认为是。
    pub tree_show_git_status: Option<bool>,
    /// 滚动文件树时是否将上级目录固定在顶部，默认为是。
    pub tree_sticky_scroll: Option<bool>,
    /// 是否显示文件树的缩进参考线，默认为是。
    pub tree_show_indent_guides: Option<bool>,
    /// 侧栏中放不下的名称在悬停时是否展开；关闭时改用提示框。未设置时展开。
    pub ui_expand_long_names: Option<bool>,
    /// 「在外部终端中打开」使用的终端程序；未设置时使用系统默认的终端程序。
    pub external_terminal: Option<String>,
    /// 是否开启 Vim 模式，默认为否。
    pub vim_enabled: Option<bool>,
    /// Vim 模式下无名寄存器与系统剪贴板的同步方式；未设置时只有 `"+`、`"*` 使用系统剪贴板。
    pub vim_clipboard: Option<VimClipboard>,
    /// Vim 模式下 `/`、`?` 是否使用查找条，默认为否（使用 Vim 的查找输入条）。
    pub vim_find_bar: Option<bool>,
    /// Vim 模式下查找是否忽略大小写，默认为否。
    pub vim_ignore_case: Option<bool>,
    /// Vim 模式下忽略大小写时，模式中有大写字母是否改为区分大小写，默认为否。
    pub vim_smart_case: Option<bool>,
    /// Vim 模式下光标与窗口上下边缘之间保留的行数，默认为 0。
    ///
    /// 可用范围见 [`Config::VIM_SCROLL_OFF_RANGE`]。
    pub vim_scroll_off: Option<usize>,
    /// Vim 模式下按键归属的改写：按键的名字（小写，如 `ctrl+f`）与是否交给 Vim 层处理。
    ///
    /// 按名字排序；没有列出的按键按默认的规则决定归属。
    pub vim_handle_keys: Vec<(String, bool)>,
    /// Vim 模式下是否显示相对行号，默认为否。
    pub vim_relative_number: Option<bool>,
    /// Vim 模式下复制之后高亮被复制范围的毫秒数，默认为 150，0 表示不高亮。
    ///
    /// 可用范围见 [`Config::VIM_YANK_HIGHLIGHT_RANGE`]。
    pub vim_yank_highlight: Option<u32>,
    /// Vim 模式下映射等待后续按键的毫秒数，默认为 1000。
    ///
    /// 可用范围见 [`Config::VIM_TIMEOUT_LEN_RANGE`]。
    pub vim_timeout_len: Option<u32>,
    /// Vim 模式下映射中 `<Leader>` 代表的按键（按键记法），默认为反斜杠。
    pub vim_leader: Option<String>,
    /// Vim 模式下的映射，按配置文件中的顺序。
    pub vim_keys: Vec<VimMapping>,
    /// 是否启用终端模块（编辑区下方的终端面板），默认为否。
    pub terminal_enabled: Option<bool>,
    /// 终端的等宽字体，写法同 [`Config::editor_font`]；未设置时与编辑区相同。
    pub terminal_font: Option<String>,
    /// 终端的字号（点）；未设置时用编辑区的默认字号，不随编辑区字号变化。
    ///
    /// 可用范围同 [`Config::EDITOR_SIZE_RANGE`]。
    pub terminal_size: Option<f32>,
    /// 终端行高与字号之比；未设置时为 20/13，即 13 号字配 20 像素的行高。
    ///
    /// 行高为字号乘该值后取整到整像素。可用范围同 [`Config::LINE_HEIGHT_RANGE`]。
    pub terminal_line_height: Option<f32>,
    /// 终端文字的字重；未设置时跟随编辑区字重（[`Config::editor_font_weight`]）。
    ///
    /// 可用范围见 [`Config::FONT_WEIGHT_RANGE`]。
    pub terminal_font_weight: Option<u16>,
    /// 终端文字启用的 OpenType 字体特性（写法同 [`Config::editor_font_features`]）；
    /// 未设置时跟随编辑区字体特性。
    pub terminal_font_features: Option<String>,
    /// 程序未指定时使用的终端光标形状，默认为方块。
    pub terminal_cursor_style: Option<CursorStyle>,
    /// 终端的外观配色（`auto` 跟随主题、`light` 浅色、`dark` 深色），默认跟随主题。
    pub terminal_theme: Option<ThemeChoice>,
    /// 程序未指定时终端光标是否闪烁，默认为是。
    pub terminal_cursor_blinking: Option<bool>,
    /// 终端回滚缓冲的行数。
    ///
    /// 可用范围见 [`Config::SCROLLBACK_RANGE`]，默认 10000 行。
    pub terminal_scrollback: Option<u32>,
    /// 终端中视为 Meta（按键前加 `ESC`）的 ⌥ 键，默认为左侧；只在 macOS 上生效。
    pub option_as_meta: Option<OptionAsMeta>,
    /// 终端的对比度保护：字与底色的对比度低于设定值时把字调亮或调暗，0 表示关闭。
    ///
    /// 可用范围见 [`Config::CONTRAST_RANGE`]，默认 3。
    pub terminal_minimum_contrast: Option<f32>,
    /// 终端运行的程序和参数，以空白分隔（如 `wsl.exe -d Ubuntu`）。未设置时运行系统默认的 shell；
    /// 打开的目录位于 WSL 发行版中时进入对应的发行版。
    pub terminal_shell: Option<String>,
    /// 列在本机 shell 菜单中的自定义 shell：名称和启动命令，命令写法同 `terminal_shell`。
    pub terminal_shells: BTreeMap<String, String>,
    /// 没有打开目录时新终端的启动目录：绝对路径，或以 `~` 开头、相对于用户主目录的路径。未设置、
    /// 写法不符或目录不存在时从用户主目录启动。打开了目录时新终端从该目录启动。
    pub terminal_start_folder: Option<String>,
    /// 终端是否自动注入 shell 集成（命令块与项目内 Python 环境），默认为是。
    pub terminal_shell_integration: Option<bool>,
    /// 命令失败时是否在输出指向的代码行上标出报错，默认为否。
    pub terminal_mark_errors: Option<bool>,
    /// 关闭还有程序在运行的终端标签前是否先确认，默认为是。
    pub terminal_confirm_close: Option<bool>,
    /// 重新打开目录时，是否恢复上次的终端标签和工作目录，默认为是；关闭时从当前项目目录启动新终端。
    pub terminal_restore_session: Option<bool>,
    /// 重新打开目录时，终端是否先显示上次最近的输出，默认为是。输出保存在状态文件旁。
    pub terminal_restore_output: Option<bool>,
    /// 用户自己没设提示符时，终端里换成 winc 的提示符（目录、Git 分支、上一条命令的成败），ls 带
    /// 颜色，zsh 的补全用菜单；默认为是。
    pub terminal_prompt: Option<bool>,
    /// 内置终端中的 `git` 是否在本应用中编辑提交信息等文件（设置 `GIT_EDITOR`），默认为否。
    pub terminal_git_editor: Option<bool>,
    /// 终端里选中文字（拖选、双击、三击）松开时自动复制，默认为否。
    pub terminal_copy_on_select: Option<bool>,
    /// 在终端里右键单击的作用，默认为弹出菜单。
    pub terminal_right_click: Option<TerminalRightClick>,
    /// 终端里把粗体的前 8 种颜色画成对应的亮色，供依赖粗体表示亮色的程序使用，默认为否。
    pub terminal_bold_is_bright: Option<bool>,
    /// 默认终端面板是否放在编辑区右边（配置里的 `"position": "right"`）；否则（`"bottom"` 或
    /// 没写）放在下面。新终端和终端按钮使用默认面板，另一侧面板中的终端位置不变。
    pub terminal_right: Option<bool>,
    /// 是否在面板右侧使用竖向列表管理终端，默认为否。
    pub terminal_vertical_tabs: Option<bool>,
    /// 暂停终端内容增强的快捷键，保留终端管理和复制、粘贴；默认关闭。
    pub terminal_application_priority: Option<bool>,
    /// 是否启用远程模块（经 `ssh` 打开其他主机上的目录），默认为否。
    pub remote_enabled: Option<bool>,
    /// 是否允许把远程连接的 SSH 登录密码保存在系统的凭据存储中，默认为否；关闭时清除已保存的。
    pub remote_remember_passwords: Option<bool>,
    /// 远端目录挂载在本机的位置（SSHFS、Samba 映射的盘符等）：键是远端目录的显示写法
    /// `目标:/路径`（如 `devbox:/home/me`），值是本机上对应的目录（如 `Z:\`）。
    ///
    /// 远端的文件在这些目录之内时，「在文件管理器中显示」「用默认应用打开」改为对本机上
    /// 对应的位置执行；默认没有。键已规范：路径中没有空段、`.` 和 `..`。
    pub remote_local_folders: BTreeMap<String, String>,
    /// 远端的仓库没有设置提交者的姓名或邮箱时，是否用本机 Git 配置中的补上，默认为否。
    pub remote_git_identity: Option<bool>,
    /// 所有远端主机默认的安装目录（如 `~/.local/share/winc-server`），放服务程序和其下 `shell`
    /// 中的 shell 集成脚本，单台主机在 `remote.hosts` 中的 `serverDir` 优先；未设置时使用
    /// `~/.winc-server`。
    pub remote_server_dir: Option<String>,
    /// 所有远端主机默认的环境变量，与单台主机在 `remote.hosts` 中的 `env` 合并，同名时以
    /// 单台主机的为准。
    pub remote_env: BTreeMap<String, String>,
    /// 各台远端主机的设置，键是连接时输入的主机写法，见 [`RemoteHost`]。
    pub remote_hosts: BTreeMap<String, RemoteHost>,
    /// 不记入最近列表的远端主机模式（`remote.ignoreRecentHosts`）：支持主机名、完整连接目标或含
    /// `*`、`?` 通配符的模式（如 `*@cloud-dev.example`、`sandbox.example`、`*.ephemeral.example`），
    /// 按 ASCII 不区分大小写匹配。
    pub remote_ignore_recent_hosts: Vec<String>,
    /// 键位方案：`idea`、`vscode` 或 `eclipse`；没写时用 `idea`。
    pub keymap: Option<String>,
    /// 改过的快捷键：命令名 → 按键写法的数组，空数组表示不设快捷键。
    pub shortcuts: BTreeMap<String, Vec<String>>,
    /// 是否启用 Git 模块（文件状态、分支、变更视图），默认为否。
    pub git_enabled: Option<bool>,
    /// 发布、推送或同步分支前是否先确认目标远程仓库，默认为是。
    ///
    /// 提示框上勾选「不再询问」后写成 `false`，可在设置中重新打开。
    pub git_confirm_push: Option<bool>,
    /// 是否允许把通过验证的 HTTP(S) 密码保存在系统的凭据存储中，默认为是；关闭时清除已保存的。
    pub git_remember_credentials: Option<bool>,
    /// 是否信任所有仓库的配置，默认为否：仓库配置中有会让 `git` 运行命令的设置或钩子时，
    /// 先询问用户是否信任。
    pub git_trust_all_repositories: Option<bool>,
    /// 联网的命令（`git`、检查更新、网络图片）是否跟随系统的代理设置，默认为是；环境里已有代理
    /// 变量或 `git` 自己配置了代理时以它们为准。
    pub system_proxy: Option<bool>,
    /// 联网命令使用的自定义代理地址。无效地址只保留供修改，不用于联网。
    pub network_proxy: Option<String>,
    /// 用户自己的 `git` 命令是否使用代理设置，默认为是，关闭时这些命令不设代理。
    pub network_proxy_git: Option<bool>,
    /// 提交信息的 AI 请求是否使用代理设置，默认为是。
    pub network_proxy_ai: Option<bool>,
    /// 是否在光标所在行的末尾淡淡地显示最后修改这一行的作者、时间和提交说明，默认为是。
    pub git_inline_blame: Option<bool>,
    /// 鼠标悬停在行尾追溯信息上弹出提交详情卡片的延迟（毫秒），默认见
    /// [`Config::GIT_INLINE_BLAME_HOVER_DELAY`]，可用范围见
    /// [`Config::GIT_INLINE_BLAME_HOVER_DELAY_RANGE`]。
    pub git_inline_blame_hover_delay: Option<u64>,
    /// 是否在提交视图的更改下方列出最近的提交和提交图，默认为否。
    pub git_commit_history: Option<bool>,
    /// 是否在提交视图中显示各文件和各组的增删行数，默认为是。
    pub git_line_counts: Option<bool>,
    /// 是否定时在后台获取远程仓库的更新，默认为否：获取会连接远程，需要认证的远程可能每次都
    /// 要求操作。
    pub git_auto_fetch: Option<bool>,
    /// 打开 Git 日志时是否默认显示全部分支并自动定位到当前分支 HEAD，默认为是。
    pub git_log_all_branches: Option<bool>,
    /// 自建平台的域名（小写）→ 平台（`github`、`gitlab`、`bitbucket`、`gitea`），决定提交、分支的
    /// 网页链接怎么写；没写的域名按名字判断。
    pub git_forges: BTreeMap<String, String>,
    /// 提交视图的更改列表是否按目录树显示，默认为否（平铺显示）。
    pub git_commit_tree: Option<bool>,
    /// 提交视图是否使用暂存区视图（按暂存区分组，提交暂存区的内容），默认为否，用勾选决定提交的
    /// 内容。
    pub git_staging_area: Option<bool>,
    /// 暂存区视图中没有暂存任何内容时，提交前是否询问暂存全部更改，默认为是。
    pub git_confirm_commit_all: Option<bool>,
    /// 点击提交视图中的文件时，是否在「未提交的更改」标签中连续显示所有更改并定位到该文件，默认
    /// 为否，打开这个文件的差异。
    pub git_combined_diff: Option<bool>,
    /// 在打开的目录下查找仓库的层数，默认见 [`Config::REPOSITORY_SCAN_DEPTH`]，可用范围见
    /// [`Config::REPOSITORY_SCAN_DEPTH_RANGE`]。
    pub repository_scan_depth: Option<usize>,
    /// 忽略的 Git 仓库路径（`git.ignoredRepositories`），支持绝对路径和 `.gitignore` 写法的相对模式；
    /// 项目配置中的规则追加在用户配置之后。
    pub git_ignored_repositories: Vec<String>,
    /// 新建工作树的存放目录，按仓库分开：`<目录>/<仓库名>/<分支名>`。
    ///
    /// 开头的 `~/` 指仓库所在系统（本机或 WSL 发行版）中用户的主目录，相对路径相对于主工作树。
    /// 未设置，或者该目录与仓库不在同一系统中时，存放在仓库旁边的 `<仓库名>.worktrees` 中。
    pub git_worktree_root: Option<String>,
    /// `git` 程序：完整路径，或在 `PATH` 里查找的程序名；未设置时在 `PATH` 里找 `git`。只用于
    /// 本机的仓库。
    pub git_path: Option<String>,
    /// 点击工作树时在哪个窗口打开它，默认每次询问。
    pub git_open_worktree: Option<WorktreeOpen>,
    /// 拉取、同步时怎样并入上游的提交，默认按 Git 的配置。
    pub git_pull: Option<PullMode>,
    /// 日志和文件历史显示在哪里，默认在窗口底部的 Git 面板中。
    pub git_log_placement: Option<LogPlacement>,
    /// 新建工作树时复制过去的被忽略的文件（gitignore 写法的 glob，如 `.env*`），默认不复制。
    pub git_worktree_copy: Vec<String>,
    /// 是否在提交视图中用模型生成提交信息，默认为否；模型在 `ai` 一节中设置。
    pub git_generate_commit_message: Option<bool>,
    /// 调用模型的接口协议，默认 [`AiProtocol::ChatCompletions`]。
    pub ai_protocol: Option<AiProtocol>,
    /// 接口地址，包含版本路径（如 `/v1`）；未设置时使用协议的官方地址。
    pub ai_base_url: Option<String>,
    /// 模型名；未设置时不调用模型。
    pub ai_model: Option<String>,
    /// 随请求发送的推理强度，可用的值由模型决定；未设置时不发送。
    pub ai_reasoning_effort: Option<String>,
    /// 写在配置文件中的接口密钥。设置页把密钥保存在系统凭据存储中，那里没有时才使用本项；不需要
    /// 认证的接口（如本地部署的模型）两处都不设置。
    pub ai_api_key: Option<String>,
    /// 等待模型响应的最长时间（秒），默认 [`Config::AI_TIMEOUT`]，可用范围见
    /// [`Config::AI_TIMEOUT_RANGE`]。
    pub ai_timeout: Option<u64>,
    /// 是否验证模型服务的证书，默认验证。
    pub ai_verify_certificate: Option<bool>,
    /// 请求模型服务时附加的请求头（名称 → 值），名称相同（不分大小写）时代替内置的请求头。
    pub ai_headers: BTreeMap<String, String>,
    /// 文件树、快速打开、全局搜索和目录监视排除的条目（`files.exclude`），按 `.gitignore`
    /// 的写法；为 `None` 时使用默认的名单（`winc_search::DEFAULT_EXCLUDE`）。项目配置中的规则
    /// 追加在用户配置之后。
    pub files_exclude: Option<Vec<String>>,
    /// 新建文件的默认保存编码与打开非 UTF-8 文件时的首选解码编码（`files.encoding`，默认 `UTF-8`）。
    pub files_encoding: Option<String>,
    /// 打开非 UTF-8 文件时按顺序尝试无损解码的候选编码列表（`files.fallbackEncodings`）。
    pub files_fallback_encodings: Option<Vec<String>>,
    /// 保存时是否删除行尾空白（`files.trimTrailingWhitespace`），默认为否；Markdown 文件不删，
    /// `.editorconfig` 写了的以它为准。
    pub files_trim_trailing_whitespace: Option<bool>,
    /// 保存时是否在文件末尾补一个换行（`files.insertFinalNewline`），默认为否；`.editorconfig`
    /// 写了的以它为准。
    pub files_insert_final_newline: Option<bool>,
    /// 保存时先格式化，默认为否。
    pub format_on_save: Option<bool>,
    /// 保存时不格式化的语言（语言的 id）；手动格式化（`⇧⌥F`）仍然生效。
    pub format_on_save_exclude: Vec<String>,
    /// 各语言的格式化命令，键是语言的 id。
    ///
    /// 没写的语言自动选择工具，值为 [`NO_TOOL`] 的语言不格式化。
    pub format_commands: BTreeMap<String, String>,
    /// 保存时先修复（在格式化之前），默认为否。
    pub fix_on_save: Option<bool>,
    /// 保存时由语言服务器整理导入（在修复之后、格式化之前），默认为否。
    pub organize_imports_on_save: Option<bool>,
    /// 保存时按 LSP 代码操作类别执行的操作（`format.codeActionsOnSave`）：顶层字符串项作用于全部
    /// 语言，顶层对象项按语言 id 覆盖（如 `"javascript": { "source.removeUnusedImports.ts": "explicit" }`）。
    pub code_actions_on_save: CodeActionsOnSave,
    /// 各语言的修复命令，键是语言的 id。
    ///
    /// 没写的语言自动选择工具，值为 [`NO_TOOL`] 的语言不修复。
    pub fix_commands: BTreeMap<String, String>,
    /// 是否启用智能 Agent 侧栏与工作区集成，默认为否。
    pub agent_enabled: Option<bool>,
    /// Agent 输入框是否用 Enter 直接发送（Shift+Enter 换行），默认为是。
    pub agent_submit_with_enter: Option<bool>,
    /// 发送消息时是否自动附加焦点文件路径和光标行号，默认开启。
    pub agent_auto_attach_active: Option<bool>,
    /// 是否将 `ai.*` 配置自动桥接为 Agent 的默认供应商，默认为是。
    pub agent_bridge_winc_ai: Option<bool>,
    /// Agent 默认后端（如 `builtin` / `agy` / `codex` / `claude`）。
    pub agent_backend: Option<String>,
    /// 用量统计页的 Token 显示单位，未选择时跟随界面语言。
    pub agent_usage_unit: Option<TokenUnit>,
    /// 语言服务器的代码操作、悬停提示等。
    /// 是否启用语言服务器。没有写明时，有插件或设置提供服务器即启用。
    pub lsp_enabled: Option<bool>,
    /// 是否启用插件模块，默认为否。
    pub plugins_enabled: Option<bool>,
    /// 是否启用调试。没有写明时，有插件或设置提供调试适配器即启用。调试在终端中运行程序，须同时启用
    /// 终端模块。
    pub debug_enabled: Option<bool>,
    /// 各调试适配器在本机的命令，键是调试配置中 `type` 的值。
    pub debug_adapters: BTreeMap<String, String>,
    /// 插件是否启用，按插件标识保存。项目中的值只在当前项目生效。
    pub plugins_active: BTreeMap<String, bool>,
    /// 插件设置的用户值，按插件和设置标识保存。
    pub plugins_settings: BTreeMap<String, BTreeMap<String, Json>>,
    /// 开发插件的本机目录。
    pub plugins_dev: Vec<PathBuf>,
    /// 是否定期检查从 Git 安装的插件有无更新，默认为是。
    pub plugins_check_updates: Option<bool>,
    /// 是否为所有项目直接启动找到的语言服务器，不再询问，默认为否；为否时只直接启动用户为该
    /// 项目启用过的服务器。
    pub lsp_auto_start: Option<bool>,
    /// 是否显示语言服务器的内联提示（类型、参数名等），默认为是。
    pub lsp_inlay_hints: Option<bool>,
    /// 是否在状态栏显示问题面板的开关，默认为否。
    pub lsp_problems: Option<bool>,
    /// 语言服务器初始化握手的最长等待秒数，默认 15 秒，范围见
    /// [`Config::LSP_INITIALIZE_TIMEOUT_RANGE`]。
    pub lsp_initialize_timeout: Option<u64>,
    /// 按语言标识指定的语言服务器命令，同时运行的多个服务器按顺序排列。列表为空的语言不启动
    /// 服务器，配置文件中写作 `false`。
    ///
    /// 第一项为主服务器：只能取一个结果的请求先交给它。
    pub lsp_commands: BTreeMap<String, Vec<crate::LspCommand>>,
    /// 项目按语言选用的服务器程序名（只在项目配置中读取）。
    pub lsp_select: BTreeMap<String, String>,
    /// 各语言服务器的设置，键是服务器的程序名（不含扩展名，如 `rust-analyzer`）。
    pub lsp_servers: BTreeMap<String, LspServer>,
    /// 窗口的标识色（`window.color`，只在项目配置中读取），用 `0xRRGGBB` 保存。
    pub window_color: Option<u32>,
}

/// 一个语言服务器的设置（`lsp.servers` 中的一项）。内容按服务器自己的文档书写，原样交给服务器。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LspServer {
    /// 服务器查询的设置（`workspace/configuration`），按服务器文档中的完整结构书写，例如
    /// `{"rust-analyzer": {"check": {"command": "clippy"}}}`。修改后通知运行中的服务器。
    pub settings: Option<Json>,
    /// 初始化请求中的 `initializationOptions`。修改后重新启动服务器。
    pub initialization_options: Option<Json>,
    /// 仅用户配置可授权手动保存时执行的服务器命令。逐项精确匹配，默认不执行。
    pub commands_on_save: Vec<String>,
    /// 启动服务器时加上的环境变量。修改后重新启动服务器。
    pub env: BTreeMap<String, String>,
}

/// 返回用户级配置文件的路径；无法确定用户目录时返回 `None`。
///
/// - macOS：`~/Library/Application Support/winc/config.json`
/// - Linux：`$XDG_CONFIG_HOME/winc/config.json`，未设置时为 `~/.config/winc/config.json`
/// - Windows：`%APPDATA%\winc\config.json`，未设置时使用 `HOME` 环境变量指向的目录；便携版放在
///   便携数据目录中（见 [`crate::files::portable_dir`]）
///
/// 不读取系统级配置（如 `/etc/winc/config.json`）：只支持用户级配置。
pub fn config_path() -> Option<PathBuf> {
    let dir = config_dir()?;
    Some(dir.join("config.json"))
}

/// 返回用户主题目录的路径，无法确定用户配置目录时返回 `None`。
///
/// 主题存放在 [`config_path`] 对应目录下的 `themes` 子目录中，便携版使用便携数据目录。
pub fn themes_dir() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("themes"))
}

/// 返回项目配置文件的路径：`root`（打开的目录）下的 `.winc/config.json`。
pub fn project_config_path(root: &Path) -> PathBuf {
    root.join(".winc").join("config.json")
}

#[cfg(test)]
mod tests;
