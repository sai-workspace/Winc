//! 【Winc Agent】【探索与读取工具语义解析】参考 `agy-tui/src/ui/rows/read_preview.rs` 与 `read_group.rs`，
//! 负责识别读取、检索、查找、目录浏览工具的语义类型、目标路径、行号区间、源码预览行及探索组去重摘要。

use serde_json::Value;
use winc_agent::transcript::{Entry, EntryKind, ToolLabelStyle};

use crate::app::App;
use crate::view::agent::tool_card::shorten_workspace_in_text;

/// 探索/读取家族的细分操作类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::view::agent) enum ExploreKind {
    /// 读取单个文件内容（`read_file` / `read` / `view_file` 等）
    Read,
    /// 代码内容搜索（`grep` / `search_code` / `fast_context` / `semble_search`）
    Search,
    /// 按路径或模式查找文件（`glob` / `find_files` / `find`）
    Find,
    /// 列出目录内容（`ls` / `list_dir`）
    List,
}

/// 单行带行号的源码预览记录。
#[derive(Debug, Clone)]
pub(super) struct ReadPreviewLine {
    pub(super) line_no: usize,
    pub(super) text: String,
}

/// 结构化读取预览内容（含行号切片与截断提示）。
#[derive(Debug, Clone)]
pub(super) struct ReadPreview {
    pub(super) lines: Vec<ReadPreviewLine>,
    pub(super) notices: Vec<String>,
}

/// 探索组内单个去重后的展示目标及其最新失败态。
#[derive(Debug, Clone)]
pub(super) struct ReadGroupItem {
    pub(super) label: String,
    pub(super) failed: bool,
}

/// 连续探索/读取聚合组的 TUI 风格汇总快照。
#[derive(Debug, Clone)]
pub(super) struct ReadGroupSummary {
    /// 按首次出现顺序去重后的目标列表（同一文件若后续重读成功则清除失败标记）
    pub(super) items: Vec<ReadGroupItem>,
    /// 组内原始工具调用总次数
    pub(super) total_count: usize,
    /// 组内处于失败/错误/取消状态的条数
    pub(super) failed_count: usize,
    /// 是否仍有条目处于运行或等待态
    pub(super) any_running: bool,
    /// 组内是否全部为纯文件读取（用于区分 `N 次读取` 与 `N 次探索`）
    pub(super) all_reads: bool,
}

/// 判断工具名称与语义类别属于探索/读取家族的哪一细分类型。
///
/// 参数:
/// - `name`: 原始工具名称
/// - `kind`: 归一化工具类别
///
/// 返回:
/// - 对应的 `ExploreKind`
pub(in crate::view::agent) fn classify_explore_kind(name: &str, kind: &str) -> ExploreKind {
    let n = name.trim().to_ascii_lowercase();
    let k = kind.trim().to_ascii_lowercase();
    if matches!(n.as_str(), "ls" | "list_dir" | "list_directory") {
        return ExploreKind::List;
    }
    if matches!(
        n.as_str(),
        "glob" | "find" | "find_files" | "find_by_name" | "list_files"
    ) {
        return ExploreKind::Find;
    }
    if k == "read"
        || matches!(
            n.as_str(),
            "read_file"
                | "read"
                | "view_file"
                | "cat"
                | "read_resource"
                | "view_image"
                | "inspect_image"
        )
    {
        return ExploreKind::Read;
    }
    ExploreKind::Search
}

/// 判断单条工具调用是否归属探索/读取卡片路由。
pub(in crate::view::agent) fn is_explore_or_read_tool(name: &str, kind: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    let k = kind.trim().to_ascii_lowercase();
    if matches!(n.as_str(), "web_search" | "search_web" | "websearch") {
        return false;
    }
    matches!(k.as_str(), "read" | "search" | "explore")
        || matches!(
            n.as_str(),
            "read_file"
                | "read"
                | "view_file"
                | "view_file_outline"
                | "view_code_item"
                | "cat"
                | "read_resource"
                | "view_image"
                | "inspect_image"
                | "ls"
                | "list_dir"
                | "list_directory"
                | "list_files"
                | "list_resources"
                | "glob"
                | "find"
                | "find_files"
                | "find_by_name"
                | "grep"
                | "grep_search"
                | "ripgrep"
                | "rg"
                | "search"
                | "search_code"
                | "fast_context"
                | "semble_search"
        )
}

/// 返回探索/读取工具在当前状态与语言风格下的动词前缀（如 `读取` / `正在读取` / `搜索` / `目录`）。
pub(super) fn explore_verb(kind: ExploreKind, status: &str, style: ToolLabelStyle) -> &'static str {
    let running = is_status_running(status);
    match (style, kind, running) {
        (ToolLabelStyle::Semantic, ExploreKind::Read, true) => "Reading",
        (ToolLabelStyle::Semantic, ExploreKind::Read, false) => "Read",
        (ToolLabelStyle::Semantic, ExploreKind::Search, true) => "Searching",
        (ToolLabelStyle::Semantic, ExploreKind::Search, false) => "Search",
        (ToolLabelStyle::Semantic, ExploreKind::Find, true) => "Finding",
        (ToolLabelStyle::Semantic, ExploreKind::Find, false) => "Find",
        (ToolLabelStyle::Semantic, ExploreKind::List, true) => "Listing",
        (ToolLabelStyle::Semantic, ExploreKind::List, false) => "List",
        (_, ExploreKind::Read, true) => "正在读取",
        (_, ExploreKind::Read, false) => "读取",
        (_, ExploreKind::Search, true) => "正在搜索",
        (_, ExploreKind::Search, false) => "搜索",
        (_, ExploreKind::Find, true) => "正在查找",
        (_, ExploreKind::Find, false) => "查找",
        (_, ExploreKind::List, true) => "正在浏览",
        (_, ExploreKind::List, false) => "目录",
    }
}

/// 判断工具状态是否为运行/排队态。
pub(super) fn is_status_running(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "in_progress" | "running" | "pending"
    )
}

/// 判断工具状态是否为失败/错误/取消态。
pub(super) fn is_status_failed(status: &str) -> bool {
    matches!(
        status.trim().to_ascii_lowercase().as_str(),
        "failed" | "error" | "cancelled"
    )
}

/// 从工具入参或标题中提取目标文件/目录路径（自动解码 `file://` URI）。
///
/// 参数:
/// - `title`: 工具展示标题
/// - `raw_input`: 可选结构化入参 JSON
///
/// 返回:
/// - 解析出的路径字符串
pub(super) fn extract_read_path(title: &str, raw_input: Option<&Value>) -> Option<String> {
    if let Some(inp) = raw_input {
        for key in [
            "Path",
            "path",
            "AbsolutePath",
            "FilePath",
            "file_path",
            "filePath",
            "ImagePath",
            "image_path",
            "target_file",
            "DirectoryPath",
            "directory",
            "dir",
            "uri",
            "Uri",
        ] {
            if let Some(p) = inp.get(key).and_then(Value::as_str) {
                let raw = p.trim();
                let decoded = if raw.len() >= 7 && raw[..7].eq_ignore_ascii_case("file://") {
                    winc_agent::paths::parse_file_uri(raw)
                        .map(|pb| pb.to_string_lossy().into_owned())
                        .unwrap_or_else(|| raw.to_owned())
                } else {
                    raw.to_owned()
                };
                if !decoded.is_empty() {
                    return Some(decoded);
                }
            }
        }
    }
    let mut cleaned = title.trim();
    for prefix in [
        "Read ", "Reading ", "File ", "View ", "List ", "读取 ", "读取 · ", "目录 ", "目录 · ",
    ] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest.trim();
            break;
        }
    }
    let cleaned = cleaned
        .split_once(" (")
        .map_or(cleaned, |(head, _)| head.trim());
    if !cleaned.is_empty()
        && (cleaned.contains('/') || cleaned.contains('\\') || cleaned.contains('.'))
    {
        Some(cleaned.to_owned())
    } else {
        None
    }
}

/// 从搜索或查找工具入参中提取检索词或通配模式。
pub(super) fn extract_search_query(title: &str, raw_input: Option<&Value>) -> Option<String> {
    if let Some(inp) = raw_input {
        for key in [
            "query",
            "Query",
            "pattern",
            "Pattern",
            "regex",
            "glob",
            "search_term",
            "text",
        ] {
            if let Some(s) = inp.get(key).and_then(Value::as_str) {
                let t = s.trim();
                if !t.is_empty() {
                    return Some(t.to_owned());
                }
            }
        }
    }
    let mut cleaned = title.trim();
    for prefix in [
        "Grep ", "Search ", "Find ", "Glob ", "搜索 ", "搜索 · ", "查找 ", "查找 · ",
    ] {
        if let Some(rest) = cleaned.strip_prefix(prefix) {
            cleaned = rest.trim();
            break;
        }
    }
    (!cleaned.is_empty()).then(|| cleaned.to_owned())
}

/// 提取路径末尾的文件名或目录名（如 `crates/winc-app/src/view/agent/rows.rs` -> `rows.rs`）。
pub(super) fn file_basename(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['\\', '/']);
    trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_owned()
}

/// 提取相对路径末尾最多两级父目录提示（如 `crates/winc-app/src/view/agent/rows.rs` -> `view/agent`）。
pub(super) fn compact_parent_dir(rel_path: &str) -> Option<String> {
    let trimmed = rel_path.trim().trim_end_matches(['\\', '/']);
    let parts: Vec<&str> = trimmed
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() <= 1 {
        return None;
    }
    let dirs = &parts[..parts.len() - 1];
    let keep = dirs.len().min(2);
    Some(dirs[dirs.len() - keep..].join("/"))
}

/// 提取读取入参请求的起止行号 `(start_line, end_line)`。
pub(super) fn extract_requested_read_range(
    raw_input: Option<&Value>,
) -> (Option<usize>, Option<usize>) {
    let Some(inp) = raw_input else {
        return (None, None);
    };
    let get_usize = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| inp.get(*k).and_then(Value::as_u64))
            .map(|v| v as usize)
            .filter(|&v| v > 0)
    };
    let start = get_usize(&["StartLine", "start_line", "startLine", "offset"]);
    let end = get_usize(&["EndLine", "end_line", "endLine"]).or_else(|| {
        let limit = get_usize(&["limit", "Limit", "max_lines"])?;
        Some(start.unwrap_or(1).saturating_add(limit.saturating_sub(1)))
    });
    (start, end)
}

/// 解析读取工具返回的文本输出为带行号源码预览结构（兼容 JSON 页输出、带行号行与纯源码）。
///
/// 参数:
/// - `output`: 工具输出文本
/// - `raw_input`: 可选结构化入参 JSON（提供起始行号兜底）
///
/// 返回:
/// - 成功解析出源码行时返回 `Some(ReadPreview)`
pub(super) fn parse_read_preview(output: &str, raw_input: Option<&Value>) -> Option<ReadPreview> {
    let normalized = output.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. 兼容内置内核 `sai` text-page JSON 结构
    if trimmed.starts_with('{')
        && let Ok(val) = serde_json::from_str::<Value>(trimmed)
        && let Some(content) = val.get("content").and_then(Value::as_str)
    {
        let content_norm = content.replace("\r\n", "\n").replace('\r', "\n");
        let offset = val
            .get("offset")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .max(1) as usize;
        let mut lines = Vec::new();
        for (i, raw_line) in content_norm.lines().enumerate() {
            if let Some((no, rest)) = split_read_numbered_line(raw_line) {
                lines.push(ReadPreviewLine {
                    line_no: no,
                    text: rest.to_owned(),
                });
            } else {
                lines.push(ReadPreviewLine {
                    line_no: offset + i,
                    text: raw_line.to_owned(),
                });
            }
        }
        let mut notices = Vec::new();
        if val.get("truncated").and_then(Value::as_bool) == Some(true)
            && let Some(next) = val.get("next").and_then(Value::as_u64)
        {
            notices.push(format!("后续内容起始行：{next}"));
        }
        if !lines.is_empty() {
            return Some(ReadPreview { lines, notices });
        }
    }

    // 2. 识别带行号文本（`N\tcode` / `N: code` / `N | code`）
    let mut numbered = Vec::new();
    let mut notices = Vec::new();
    let mut saw_trailing_notice = false;
    let mut valid_numbered = true;
    for (idx, line) in trimmed.lines().enumerate() {
        if let Some((no, rest)) = split_read_numbered_line(line) {
            if saw_trailing_notice {
                valid_numbered = false;
                break;
            }
            numbered.push(ReadPreviewLine {
                line_no: no,
                text: rest.to_owned(),
            });
        } else if idx == 0 && (line.starts_with("Showing lines ") || line.starts_with("File: ")) {
            notices.push(line.to_owned());
        } else if !numbered.is_empty() {
            saw_trailing_notice = true;
            if !line.trim().is_empty() {
                notices.push(line.to_owned());
            }
        } else {
            valid_numbered = false;
            break;
        }
    }
    if valid_numbered && !numbered.is_empty() {
        return Some(ReadPreview {
            lines: numbered,
            notices,
        });
    }

    // 3. 回退为纯源码文本并按请求起始行号补齐行号
    let (req_start, _) = extract_requested_read_range(raw_input);
    let base = req_start.unwrap_or(1);
    let lines: Vec<ReadPreviewLine> = normalized
        .lines()
        .enumerate()
        .map(|(i, l)| ReadPreviewLine {
            line_no: base + i,
            text: l.to_owned(),
        })
        .collect();
    (!lines.is_empty()).then_some(ReadPreview {
        lines,
        notices: Vec::new(),
    })
}

/// 构建读取预览并按需支持「查看完整本地文件」模式（参考 `agy-tui/src/ui/rows/read_preview.rs`）。
///
/// 参数:
/// - `output`: 工具输出文本
/// - `raw_path`: 可选本地文件路径
/// - `raw_input`: 可选结构化入参
/// - `full_file`: 是否已开启查看本地完整文件模式
///
/// 返回:
/// - `(ReadPreview, 是否可进一步点击查看完整文件)`
pub(super) fn build_read_preview_with_full_file(
    output: &str,
    raw_path: Option<&str>,
    raw_input: Option<&Value>,
    full_file: bool,
) -> Option<(ReadPreview, bool)> {
    // 1. 已开启「查看完整文件」时优先直接加载本机源文件（上限 256KB 防大文件卡顿）
    if full_file
        && let Some(p) = raw_path
        && let Some(full) = load_local_file_preview(p)
    {
        return Some((full, false));
    }
    let preview = parse_read_preview(output, raw_input)?;
    let can_view_full = raw_path.is_some_and(|p| local_file_has_more_lines(p, &preview));
    Some((preview, can_view_full))
}

/// 读取本机文本文件构造完整带行号预览（仅限 256KB 以内 UTF-8 源码文件）。
#[allow(
    clippy::disallowed_methods,
    reason = "读取工具预览仅在本机本地路径存在时提供快捷展开，远端路径自动回退工具输出"
)]
fn load_local_file_preview(path: &str) -> Option<ReadPreview> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 256 * 1024 {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    let norm = content.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<ReadPreviewLine> = norm
        .lines()
        .enumerate()
        .map(|(i, l)| ReadPreviewLine {
            line_no: i + 1,
            text: l.to_owned(),
        })
        .collect();
    (!lines.is_empty()).then_some(ReadPreview {
        lines,
        notices: Vec::new(),
    })
}

/// 检测本地文件是否比当前工具返回片段拥有更多行或局部起始偏移（用于决定是否展示「查看完整文件」）。
#[allow(
    clippy::disallowed_methods,
    reason = "读取工具预览仅在本机本地路径存在时判断是否可查看完整文件"
)]
fn local_file_has_more_lines(path: &str, preview: &ReadPreview) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > 256 * 1024 {
        return false;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    let total_lines = content.lines().count();
    let starts_after_first = preview.lines.first().is_some_and(|l| l.line_no > 1);
    total_lines > preview.lines.len() || (starts_after_first && total_lines > 0)
}

/// 生成读取工具顶栏的行号区间微标（如 `L42`、`1–120`、`L10+`）。
pub(super) fn read_header_range_badge(output: &str, raw_input: Option<&Value>) -> Option<String> {
    if let Some(preview) = parse_read_preview(output, raw_input)
        && let (Some(first), Some(last)) = (preview.lines.first(), preview.lines.last())
    {
        return Some(if first.line_no == last.line_no {
            format!("L{}", first.line_no)
        } else {
            format!("{}–{}", first.line_no, last.line_no)
        });
    }
    match extract_requested_read_range(raw_input) {
        (Some(s), Some(e)) if s == e => Some(format!("L{s}")),
        (Some(s), Some(e)) => Some(format!("{s}–{e}")),
        (Some(s), None) => Some(format!("L{s}+")),
        _ => None,
    }
}

/// 为搜索、查找与目录浏览工具生成克制的结果数量微标（按语言风格区分 `14 处`/`14 matches` 等）。
pub(super) fn search_result_badge(
    output: &str,
    kind: ExploreKind,
    style: ToolLabelStyle,
) -> Option<String> {
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return None;
    }
    let count = trimmed
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with("...") && !t.starts_with("Showing ")
        })
        .count();
    if count == 0 {
        return None;
    }
    Some(match (style, kind) {
        (ToolLabelStyle::Semantic, ExploreKind::Search) => {
            if count == 1 {
                "1 match".to_owned()
            } else {
                format!("{count} matches")
            }
        }
        (ToolLabelStyle::Semantic, ExploreKind::Find | ExploreKind::List) => {
            if count == 1 {
                "1 item".to_owned()
            } else {
                format!("{count} items")
            }
        }
        (ToolLabelStyle::Semantic, ExploreKind::Read) => format!("{count} lines"),
        (_, ExploreKind::Search) => format!("{count} 处"),
        (_, ExploreKind::Find | ExploreKind::List) => format!("{count} 项"),
        (_, ExploreKind::Read) => format!("{count} 行"),
    })
}

/// 汇总连续探索/读取工具组，生成与 TUI `read_group.rs` 对齐的去重目标清单与失败态统计。
///
/// 参数:
/// - `app`: 应用状态（用于缩短工作区路径）
/// - `entries`: 组内连续工具条目切片
///
/// 返回:
/// - 汇总后的 `ReadGroupSummary`
pub(super) fn summarize_read_group(app: &App, entries: &[&Entry]) -> ReadGroupSummary {
    let mut items: Vec<ReadGroupItem> = Vec::with_capacity(entries.len());
    let mut failed_count = 0usize;
    let mut any_running = false;
    let mut all_reads = true;

    for entry in entries {
        let EntryKind::Tool {
            name,
            title,
            kind,
            status,
            raw_input,
            ..
        } = &entry.kind
        else {
            continue;
        };
        let exp_kind = classify_explore_kind(name, kind);
        if exp_kind != ExploreKind::Read {
            all_reads = false;
        }
        let failed = is_status_failed(status);
        if failed {
            failed_count += 1;
        } else if is_status_running(status) {
            any_running = true;
        }
        let label = compact_entry_target(app, exp_kind, name, title, raw_input.as_ref());
        if label.is_empty() {
            continue;
        }
        if let Some(existing) = items.iter_mut().find(|it| it.label == label) {
            // 同一目标后续若重读成功，则清除先前的失败标红
            existing.failed = failed;
        } else {
            items.push(ReadGroupItem { label, failed });
        }
    }

    ReadGroupSummary {
        items,
        total_count: entries.len(),
        failed_count,
        any_running,
        all_reads,
    }
}

/// 为单条探索/读取条目提炼紧凑目标标签（文件名、检索词或相对目录名）。
pub(super) fn compact_entry_target(
    app: &App,
    exp_kind: ExploreKind,
    name: &str,
    title: &str,
    raw_input: Option<&Value>,
) -> String {
    match exp_kind {
        ExploreKind::Read | ExploreKind::List => {
            if let Some(path) = extract_read_path(title, raw_input) {
                let rel = shorten_workspace_in_text(app, &path);
                let base = file_basename(&rel);
                if !base.is_empty() {
                    return base;
                }
                return rel;
            }
        }
        ExploreKind::Search | ExploreKind::Find => {
            if let Some(q) = extract_search_query(title, raw_input) {
                let compact = shorten_workspace_in_text(app, &q);
                let trimmed = compact.trim();
                if !trimmed.is_empty() {
                    return if exp_kind == ExploreKind::Search && !trimmed.starts_with('"') {
                        format!("\"{trimmed}\"")
                    } else {
                        trimmed.to_owned()
                    };
                }
            }
        }
    }
    let clean = shorten_workspace_in_text(app, title.trim());
    if clean.is_empty() || clean.eq_ignore_ascii_case(name) {
        name.to_owned()
    } else {
        clean
    }
}

/// 拆分带行号前缀的输出行（支持 `N\tcode`、`N: code`、`N | code`）。
fn split_read_numbered_line(line: &str) -> Option<(usize, &str)> {
    let trimmed_start = line.trim_start_matches(' ');
    let (num_str, rest) = trimmed_start
        .split_once('\t')
        .or_else(|| trimmed_start.split_once(": "))
        .or_else(|| trimmed_start.split_once(" | "))?;
    let num_str = num_str.trim();
    if num_str.is_empty() || !num_str.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let no = num_str.parse::<usize>().ok()?;
    Some((no, rest))
}
