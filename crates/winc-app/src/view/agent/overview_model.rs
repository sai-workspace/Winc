//! 【Winc Agent】【左侧消息跳转数据模型】负责用户消息轮次概览提取、Markdown 摘要清理、
//! 关联文件标签收集、刻度均匀分布几何计算及 28% 视口阅读锚点激活判定。

use serde_json::Value;
use winc_agent::transcript::{Entry, EntryKind, Transcript, format_duration};

/// 预览卡片标题（用户消息摘要）最大字符数。
const MAX_TITLE_CHARS: usize = 56;
/// 预览卡片正文（助手回复摘要）最大字符数。
const MAX_SUMMARY_CHARS: usize = 160;
/// 预览卡片底部最多展示的关联文件标签数。
const MAX_TAGS: usize = 4;

/// 概览轨道中单轮对话的运行状态语义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OverviewTurnStatus {
    /// 当前轮次正在执行或流式输出。
    Running,
    /// 当前轮次已正常完成。
    Completed,
    /// 当前轮次出现错误提示或失败。
    Failed,
}

/// 左侧消息跳转轨道中单轮用户消息的概览条目。
#[derive(Debug, Clone)]
pub(super) struct OverviewTurnItem {
    /// 从 1 开始的轮次序号。
    pub(super) turn_index: usize,
    /// 该轮用户气泡在时间线内容坐标系中的精确顶部纵坐标（逻辑像素）。
    pub(super) content_top: f32,
    /// 该轮执行状态。
    pub(super) status: OverviewTurnStatus,
    /// 去除 Markdown 标记后的用户消息单行标题。
    pub(super) title: String,
    /// 去除 Markdown 标记后的助手回复多行预览正文。
    pub(super) summary: String,
    /// 该轮耗时短文案（如 `20s`，有记录时展示）。
    pub(super) duration: Option<String>,
    /// 关联的去重文件名标签（至多 4 项）。
    pub(super) tags: Vec<String>,
    /// 超出展示上限的其余关联文件数量。
    pub(super) hidden_tag_count: usize,
}

/// 按固定优选间距计算轨道内居中排列的单个刻度纵坐标。
///
/// 参数:
/// - `index`: 当前刻度序号（从 0 起）
/// - `count`: 刻度总数
/// - `track_height`: 轨道内部可用高度（逻辑像素）
/// - `preferred_gap`: 相邻刻度之间的优选间距
///
/// 返回:
/// - 相对轨道顶部内缩起点的纵坐标偏移
pub(super) fn evenly_spaced_position(
    index: usize,
    count: usize,
    track_height: f32,
    preferred_gap: f32,
) -> f32 {
    if count <= 1 {
        return track_height.max(0.0) / 2.0;
    }
    let safe_h = track_height.max(0.0);
    let safe_idx = index.min(count - 1);
    let gap = preferred_gap.max(0.0).min(safe_h / (count - 1) as f32);
    let group_h = gap * (count - 1) as f32;
    (safe_h - group_h) / 2.0 + safe_idx as f32 * gap
}

/// 计算预览卡片为避免超出时间线上下边界所需的垂直平移像素。
///
/// 参数:
/// - `top`: 卡片初始顶边
/// - `bottom`: 卡片初始底边
/// - `bounds_top`: 可视区顶边
/// - `bounds_bottom`: 可视区底边
/// - `margin`: 距离边界的最小留白
///
/// 返回:
/// - 需要叠加的纵坐标平移量（正值向下、负值向上）
pub(super) fn preview_viewport_shift(
    top: f32,
    bottom: f32,
    bounds_top: f32,
    bounds_bottom: f32,
    margin: f32,
) -> f32 {
    let overflow_bottom = bottom - (bounds_bottom - margin);
    let overflow_top = (bounds_top + margin) - top;
    if overflow_bottom <= 0.0 && overflow_top <= 0.0 {
        return 0.0;
    }
    if overflow_bottom > 0.0 && overflow_top > 0.0 {
        return (overflow_top - overflow_bottom) / 2.0;
    }
    if overflow_bottom > 0.0 {
        -overflow_bottom
    } else {
        overflow_top
    }
}

/// 按视口上部 28% 位置为基准，解析当前正在阅读的轮次索引。
///
/// 参数:
/// - `items`: 按时间线顺序排列的轮次概览条目
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `viewport_h`: 时间线可视高度
///
/// 返回:
/// - 当前激活的轮次下标（保证位于有效范围或 0）
pub(super) fn resolve_active_index(
    items: &[OverviewTurnItem],
    scroll: f32,
    viewport_h: f32,
) -> usize {
    if items.is_empty() {
        return 0;
    }
    let anchor = scroll + viewport_h * 0.28;
    let mut best = 0usize;
    let mut found = false;
    for (idx, item) in items.iter().enumerate() {
        if item.content_top <= anchor && (!found || item.content_top >= items[best].content_top) {
            best = idx;
            found = true;
        }
    }
    best
}

/// 从会话条目与本帧排版锚点中汇总全部用户消息轮次的概览条目。
///
/// 参数:
/// - `entries`: 当前会话条目切片
/// - `anchors`: 本帧排版得到的 `(用户条目 ID, content_top)` 锚点
/// - `transcript`: 对话记录（用于读取耗时与完成态）
/// - `busy`: 当前会话是否仍在执行流式响应
///
/// 返回:
/// - 按时间线顺序排列的用户消息概览条目列表
pub(super) fn collect_overview_items(
    entries: &[Entry],
    anchors: &[(u64, f32)],
    transcript: &Transcript,
    busy: bool,
) -> Vec<OverviewTurnItem> {
    let mut items = Vec::new();
    let mut i = 0usize;
    while i < entries.len() {
        if !matches!(entries[i].kind, EntryKind::User { .. }) {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        while end < entries.len() && !matches!(entries[end].kind, EntryKind::User { .. }) {
            end += 1;
        }
        let slice = &entries[i..end];
        let is_last_turn = end >= entries.len();
        let user_entry = &slice[0];
        let Some(content_top) = anchors
            .iter()
            .find_map(|&(eid, top)| (eid == user_entry.id).then_some(top))
        else {
            i = end;
            continue;
        };

        // 1. 提取用户标题（支持纯图片消息兜底）
        let img_count = match &user_entry.kind {
            EntryKind::User { images } => images.len(),
            _ => 0,
        };
        let summarized = super::user_rich_parse::summarize_user_text(&user_entry.text);
        let cleaned_user = strip_markdown_summary(&summarized, MAX_TITLE_CHARS);
        let title = if !cleaned_user.is_empty() {
            cleaned_user
        } else if img_count > 0 {
            format!("[图片 ×{img_count}]")
        } else {
            "未命名请求".to_owned()
        };

        // 2. 检索该轮最终助手正文、错误提示与耗时
        let final_asst = slice
            .iter()
            .rev()
            .find(|e| matches!(e.kind, EntryKind::Assistant { .. }) && !e.text.trim().is_empty());
        let error_notice = slice
            .iter()
            .rev()
            .find(|e| matches!(e.kind, EntryKind::Notice { is_error: true }));
        let last_tool_title = slice.iter().rev().find_map(|e| match &e.kind {
            EntryKind::Tool { title, name, .. } => {
                let s = if title.trim().is_empty() { name } else { title };
                (!s.trim().is_empty()).then_some(s.as_str())
            }
            _ => None,
        });

        let status = if is_last_turn && busy {
            OverviewTurnStatus::Running
        } else if error_notice.is_some() && final_asst.is_none() {
            OverviewTurnStatus::Failed
        } else {
            OverviewTurnStatus::Completed
        };

        let summary = if let Some(asst) = final_asst {
            strip_markdown_summary(&asst.text, MAX_SUMMARY_CHARS)
        } else if status == OverviewTurnStatus::Running {
            last_tool_title
                .map(|t| format!("正在执行：{}", strip_markdown_summary(t, 80)))
                .unwrap_or_else(|| "正在生成回复…".to_owned())
        } else if let Some(err) = error_notice {
            strip_markdown_summary(&err.text, MAX_SUMMARY_CHARS)
        } else if let Some(tool) = last_tool_title {
            strip_markdown_summary(tool, MAX_SUMMARY_CHARS)
        } else {
            String::new()
        };

        let duration = final_asst
            .and_then(|e| transcript.turn_elapsed.get(&e.id))
            .map(|d| format_duration(*d));
        let (tags, hidden_tag_count) = collect_turn_file_tags(slice);

        items.push(OverviewTurnItem {
            turn_index: items.len() + 1,
            content_top,
            status,
            title,
            summary,
            duration,
            tags,
            hidden_tag_count,
        });
        i = end;
    }
    items
}

/// 清理 Markdown 语法标记并压缩空白，生成适合概览卡片展示的纯文本摘要。
///
/// 参数:
/// - `raw`: 原始 Markdown 文本
/// - `max_chars`: 最大字符数（含省略号）
///
/// 返回:
/// - 清理并截断后的单行纯文本
pub(super) fn strip_markdown_summary(raw: &str, max_chars: usize) -> String {
    if raw.trim().is_empty() || max_chars == 0 {
        return String::new();
    }
    let mut cleaned = String::with_capacity(raw.len().min(512));
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") || is_table_separator(trimmed) {
            continue;
        }
        let body = strip_line_prefix(trimmed);
        let inline = strip_inline_markdown(body);
        if !inline.is_empty() {
            if !cleaned.is_empty() {
                cleaned.push(' ');
            }
            cleaned.push_str(&inline);
        }
        // 提前止损，避免极长历史回复造成无效扫描
        if cleaned.chars().count() > max_chars + 32 {
            break;
        }
    }

    let normalized: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let total = normalized.chars().count();
    if total <= max_chars {
        return normalized;
    }
    if max_chars == 1 {
        return "…".to_owned();
    }
    let mut out: String = normalized.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

/// 判断一行文本是否为 Markdown 表格分隔行（如 `| --- | :---: |`）。
fn is_table_separator(line: &str) -> bool {
    let stripped = line.trim_matches('|').trim();
    !stripped.is_empty()
        && stripped.contains("---")
        && stripped
            .chars()
            .all(|c| matches!(c, '-' | ':' | '|' | ' ' | '\t'))
}

/// 移除行首的标题、引用或列表前缀符号。
fn strip_line_prefix(line: &str) -> &str {
    let mut s = line.trim_start();
    if let Some(rest) = s.strip_prefix('#') {
        s = rest.trim_start_matches('#').trim_start();
    }
    if let Some(rest) = s.strip_prefix('>') {
        s = rest.trim_start();
    }
    if let Some(rest) = s
        .strip_prefix("- ")
        .or_else(|| s.strip_prefix("* "))
        .or_else(|| s.strip_prefix("+ "))
    {
        return rest.trim_start();
    }
    let digits = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0
        && let Some(after) = s.get(digits..)
        && let Some(rest) = after.strip_prefix(". ").or_else(|| after.strip_prefix(") "))
    {
        return rest.trim_start();
    }
    s
}

/// 移除行内链接语法与强调/代码装饰符，保留可读文本内容。
fn strip_inline_markdown(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let is_img = chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '[';
        if is_img || chars[i] == '[' {
            let label_start = if is_img { i + 2 } else { i + 1 };
            if let Some(close_bracket) = chars[label_start..].iter().position(|&c| c == ']') {
                let bracket_idx = label_start + close_bracket;
                if bracket_idx + 1 < chars.len()
                    && chars[bracket_idx + 1] == '('
                    && let Some(close_paren) =
                        chars[bracket_idx + 2..].iter().position(|&c| c == ')')
                {
                    for &c in &chars[label_start..bracket_idx] {
                        if !matches!(c, '*' | '~' | '`') {
                            out.push(c);
                        }
                    }
                    i = bracket_idx + 2 + close_paren + 1;
                    continue;
                }
            }
        }
        match chars[i] {
            '*' | '~' | '`' => {}
            '|' => out.push(' '),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// 从单轮条目中收集去重后的关联文件名标签（优先改动文件，其次工具入参与用户 `@` 文件引用）。
///
/// 参数:
/// - `slice`: 单轮对话的全部条目切片
///
/// 返回:
/// - `(前 MAX_TAGS 个文件名标签, 其余隐藏标签计数)`
fn collect_turn_file_tags(slice: &[Entry]) -> (Vec<String>, usize) {
    let mut seen = Vec::<String>::new();
    let mut push_path = |raw: &str| {
        if let Some(name) = extract_file_basename(raw)
            && !seen.iter().any(|existing| existing == &name)
        {
            seen.push(name);
        }
    };

    // 1. 优先采集工具 Diff 涉及的改动文件与入参文件字段
    for entry in slice {
        if let EntryKind::Tool { diffs, raw_input, .. } = &entry.kind {
            for diff in diffs {
                push_path(&diff.path);
            }
            if let Some(input) = raw_input {
                visit_file_arg_paths(input, "", &mut push_path);
            }
        }
    }

    // 2. 补充采集用户消息中通过 `@` 引用的文件
    if let Some(user) = slice.first() {
        for token in user.text.split_whitespace() {
            if let Some(path) = token.strip_prefix('@') {
                let clean = path
                    .trim_matches(|c: char| matches!(c, ',' | ';' | ')' | ']' | '"' | '\''));
                push_path(clean);
            }
        }
    }

    let hidden = seen.len().saturating_sub(MAX_TAGS);
    seen.truncate(MAX_TAGS);
    (seen, hidden)
}

/// 递归遍历工具 JSON 入参，仅从文件路径语义字段提取路径值。
fn visit_file_arg_paths(value: &Value, key: &str, on_path: &mut impl FnMut(&str)) {
    match value {
        Value::String(s) => {
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "file"
                    | "files"
                    | "file_path"
                    | "file_paths"
                    | "filename"
                    | "path"
                    | "paths"
                    | "source"
                    | "target"
            ) {
                on_path(s);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                visit_file_arg_paths(item, key, on_path);
            }
        }
        Value::Object(map) => {
            for (k, v) in map {
                visit_file_arg_paths(v, k, on_path);
            }
        }
        _ => {}
    }
}

/// 从路径文本中提取带后缀或常见工程文件名的末尾 basename。
fn extract_file_basename(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .strip_prefix("file://")
        .unwrap_or(raw.trim())
        .trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return None;
    }
    let base = trimmed.rsplit(['/', '\\']).next()?.trim();
    if base.is_empty() || base.len() > 64 || base.contains(char::is_whitespace) {
        return None;
    }
    let has_ext = base
        .rsplit_once('.')
        .is_some_and(|(stem, ext)| !stem.is_empty() && !ext.is_empty() && ext.len() <= 10);
    let known = matches!(base, "Dockerfile" | "Makefile" | "Justfile" | "LICENSE" | "README");
    (has_ext || known).then(|| base.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_rail_geometry_markdown_strip_and_active_resolution_match_spec() {
        // 1. 均匀间距分布：少量居中、大量等比压缩
        assert!((evenly_spaced_position(0, 1, 100.0, 14.0) - 50.0).abs() < 0.01);
        let y0 = evenly_spaced_position(0, 3, 140.0, 14.0);
        let y1 = evenly_spaced_position(1, 3, 140.0, 14.0);
        let y2 = evenly_spaced_position(2, 3, 140.0, 14.0);
        assert!((y1 - y0 - 14.0).abs() < 0.01);
        assert!((y2 - y1 - 14.0).abs() < 0.01);
        assert!(((y0 + y2) / 2.0 - 70.0).abs() < 0.01);
        let dense_last = evenly_spaced_position(29, 30, 140.0, 14.0);
        assert!((dense_last - 140.0).abs() < 0.01);

        // 2. 视口防裁切平移
        assert_eq!(preview_viewport_shift(100.0, 220.0, 40.0, 600.0, 8.0), 0.0);
        assert!((preview_viewport_shift(20.0, 140.0, 40.0, 600.0, 8.0) - 28.0).abs() < 0.01);
        assert!((preview_viewport_shift(510.0, 630.0, 40.0, 600.0, 8.0) + 38.0).abs() < 0.01);

        // 3. Markdown 摘要清理与中文字符安全截断
        let md = "### **标题**\n- 查看 [overview_rail.rs](file:///tmp/overview_rail.rs) 的 `draw_overview_rail`\n| 列1 | 列2 |\n| --- | --- |\n| 值A | 值B |";
        let clean = strip_markdown_summary(md, 120);
        assert!(!clean.contains("###") && !clean.contains("**") && !clean.contains("```"));
        assert!(clean.contains("overview_rail.rs"));
        assert!(clean.contains("draw_overview_rail"));
        assert!(!clean.contains("---"));
        let short = strip_markdown_summary("这是一段用于测试中文字符安全截断的文本内容", 8);
        assert_eq!(short.chars().count(), 8);
        assert!(short.ends_with('…'));

        // 4. 28% 视口锚点激活判定
        let items: Vec<OverviewTurnItem> = [16.0_f32, 340.0, 720.0, 1180.0]
            .into_iter()
            .enumerate()
            .map(|(i, top)| OverviewTurnItem {
                turn_index: i + 1,
                content_top: top,
                status: OverviewTurnStatus::Completed,
                title: format!("T{i}"),
                summary: String::new(),
                duration: None,
                tags: Vec::new(),
                hidden_tag_count: 0,
            })
            .collect();
        assert_eq!(resolve_active_index(&items, 0.0, 500.0), 0);
        assert_eq!(resolve_active_index(&items, 260.0, 500.0), 1);
        assert_eq!(resolve_active_index(&items, 650.0, 500.0), 2);
        assert_eq!(resolve_active_index(&items, 1100.0, 500.0), 3);
    }
}
