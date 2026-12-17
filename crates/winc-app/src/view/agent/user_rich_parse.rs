//! 【Winc Agent】【用户消息富文本与附件引用解析器】
//! 专职解析用户输入与会话回放中的结构化上下文引用和内联语义令牌：
//! 1. 提取会话恢复/发包中的 `<selection>`、`<file_context>`、`<lsp_diagnostics>` 与 `<active_editor>` XML 块为干净胶囊；
//! 2. 切分正文内的 `@file`（含 `:line` / `:start-end` 与带空格引号 `@"..."`）、`#skill`、`[LSP 诊断 (...)]` 与 `[图片 #N]`；
//! 3. 提供输入台实时内联高亮区间扫描（`find_composer_highlight_spans`）与吸顶条/概览轨道单行净化摘要（`summarize_user_text`）。

use crate::app::agent::composer_atoms::{
    ComposerAtomKind, ComposerAtomSpan, find_composer_atom_spans,
};

/// 顶部上下文附件胶囊类别（源自 `<selection>` / `<file_context>` / `<lsp_diagnostics>` 回放块）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UserAttachmentKind {
    /// 编辑器选中代码片段引用。
    Selection,
    /// 编辑器文件上下文引用。
    File,
    /// 编辑器 LSP 诊断集合引用。
    Diagnostics,
}

/// 解析自用户消息前置 XML 块的单个结构化上下文胶囊。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UserAttachmentChip {
    pub(super) kind: UserAttachmentKind,
    /// 胶囊主文案（如 `entry_rows.rs` 或 `LSP 诊断 (3)`）。
    pub(super) label: String,
    /// 可选行号/区间后缀（如 `:10-25`）。
    pub(super) line_suffix: Option<String>,
    /// 点击在编辑器中打开的目标路径（不含行号后缀）。
    pub(super) open_path: Option<String>,
    /// 点击打开文件后跳转的 1 基起始行号。
    pub(super) open_line: Option<usize>,
}

/// 用户气泡单行正文切分后的内联富文本令牌。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InlineToken {
    /// 普通文本片段。
    Text(String),
    /// `@file`、`@file:10-25` 或 `@"path with spaces"` 文件引用胶囊。
    File {
        /// 紧凑展示名称（通常为文件名或 `父目录/mod.rs`）。
        display_name: String,
        /// 可选行号后缀（如 `:12-28`）。
        line_suffix: Option<String>,
        /// 用于打开文件与识别语言图标的路径（不含行号）。
        path: String,
        /// 可选 1 基行号。
        line_no: Option<usize>,
    },
    /// `#skill-name` 技能引用胶囊。
    Skill {
        /// 去掉前导 `#` 后的技能名称。
        name: String,
    },
    /// `[LSP 诊断 (N)]` 诊断引用胶囊。
    Diagnostics {
        /// 胶囊展示文本（如 `LSP 诊断 (3)`）。
        label: String,
    },
    /// `[图片 #N]` 图片占位引用胶囊（对应底部缩略图下标）。
    ImageRef {
        /// 原始标签（如 `图片 #1`）。
        label: String,
        /// 对应的 0 基图片下标。
        index: usize,
    },
}

/// 解析后的结构化用户消息（顶部上下文胶囊 + 清理后的正文段落）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedUserMessage {
    pub(super) attachments: Vec<UserAttachmentChip>,
    pub(super) body: String,
}

/// 解析用户消息原文，将 XML 上下文包装块剥离为 [`UserAttachmentChip`] 并保留干净的用户正文。
///
/// 参数:
/// - `raw`: `Entry.text` 原始字符串
///
/// 返回:
/// - 结构化 [`ParsedUserMessage`]
pub(super) fn parse_user_message(raw: &str) -> ParsedUserMessage {
    let mut attachments: Vec<UserAttachmentChip> = Vec::new();
    let mut active_editor_chip: Option<UserAttachmentChip> = None;
    let mut rest = raw;

    // 1. 循环剥离消息头部成对或自闭合的内置上下文 XML 标签块
    loop {
        let trimmed = rest.trim_start();
        if let Some((chip, after)) =
            consume_paired_xml_block(trimmed, "selection", UserAttachmentKind::Selection)
                .or_else(|| {
                    consume_paired_xml_block(trimmed, "file_context", UserAttachmentKind::File)
                })
                .or_else(|| {
                    consume_paired_xml_block(
                        trimmed,
                        "lsp_diagnostics",
                        UserAttachmentKind::Diagnostics,
                    )
                })
        {
            if !attachments
                .iter()
                .any(|c| c.label == chip.label && c.line_suffix == chip.line_suffix)
            {
                attachments.push(chip);
            }
            rest = after;
            continue;
        }
        if let Some((chip, after)) = consume_active_editor_tag(trimmed) {
            active_editor_chip = Some(chip);
            rest = after;
            continue;
        }
        rest = trimmed;
        break;
    }

    // 2. 若仅有自动附带的 `<active_editor>` 且正文为空，保留其为参考文件胶囊
    if attachments.is_empty()
        && rest.trim().is_empty()
        && let Some(chip) = active_editor_chip
    {
        attachments.push(chip);
    }

    ParsedUserMessage {
        attachments,
        body: rest.trim_end().to_owned(),
    }
}

/// 提取适合吸顶用户提示条与左侧概览轨道的单行净化摘要（绝不泄露原始 XML 块）。
///
/// 参数:
/// - `raw`: `Entry.text` 原始字符串
///
/// 返回:
/// - 单行紧凑展示摘要
pub(super) fn summarize_user_text(raw: &str) -> String {
    let parsed = parse_user_message(raw);
    let body_line: String = parsed.body.split_whitespace().collect::<Vec<_>>().join(" ");
    if !body_line.is_empty() {
        return body_line;
    }
    if !parsed.attachments.is_empty() {
        return parsed
            .attachments
            .iter()
            .map(|c| match &c.line_suffix {
                Some(suf) => format!("@{}{suf}", c.label),
                None if c.kind == UserAttachmentKind::Diagnostics => format!("[{}]", c.label),
                None => format!("@{}", c.label),
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    String::new()
}

/// 将单行用户正文切分为普通文本与 `@file`、`#skill`、`[LSP 诊断]`、`[图片 #N]` 富文本令牌序列。
///
/// 参数:
/// - `line`: 单行正文（不含换行符）
/// - `image_count`: 当前用户气泡附带的图片数量（用于识别可点击 `[图片 #N]`）
///
/// 返回:
/// - 有序内联令牌列表
pub(super) fn tokenize_user_line(line: &str, image_count: usize) -> Vec<InlineToken> {
    let mut tokens: Vec<InlineToken> = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut plain_start = 0usize;

    let flush_plain = |tokens: &mut Vec<InlineToken>, src: &str, from: usize, to: usize| {
        if from < to {
            tokens.push(InlineToken::Text(src[from..to].to_owned()));
        }
    };

    while i < bytes.len() {
        let b = bytes[i];
        // 1. 识别 `@"quoted path"` 或 `@path/to/file.rs:10-25`
        if b == b'@'
            && preceded_by_mention_boundary(line, i)
            && let Some((tok, end)) = parse_file_mention_at(line, i)
        {
            flush_plain(&mut tokens, line, plain_start, i);
            tokens.push(tok);
            i = end;
            plain_start = end;
            continue;
        }

        // 2. 识别 `#skill-name`（排除 Markdown 标题 `# 标题`、`##` 与纯数字编号 `#1306`）
        if b == b'#'
            && preceded_by_mention_boundary(line, i)
            && let Some((tok, end)) = parse_skill_mention_at(line, i)
        {
            flush_plain(&mut tokens, line, plain_start, i);
            tokens.push(tok);
            i = end;
            plain_start = end;
            continue;
        }

        // 3. 识别 `[LSP 诊断 (...)]` 与 `[图片 #N]`
        if b == b'['
            && let Some((tok, end)) = parse_bracket_mention_at(line, i, image_count)
        {
            flush_plain(&mut tokens, line, plain_start, i);
            tokens.push(tok);
            i = end;
            plain_start = end;
            continue;
        }

        let step = line[i..].chars().next().map_or(1, char::len_utf8);
        i += step;
    }

    flush_plain(&mut tokens, line, plain_start, bytes.len());
    tokens
}

/// 扫描多行输入框正文，返回供 `draw_area_field_highlighted` 使用的有序无重叠语义高亮区间。
///
/// 参数:
/// - `text`: 输入框完整正文
/// - `image_labels`: 当前附加图片的 `[图片 #N]` 标签切片
/// - `committed_tokens`: 已由补全或文件选择器提交的原子令牌
///
/// 返回:
/// - 按 `start` 升序排列的 [`ComposerAtomSpan`] 向量
pub(super) fn find_composer_highlight_spans(
    text: &str,
    image_labels: &[String],
    pasted_labels: &[String],
    committed_tokens: &[String],
) -> Vec<ComposerAtomSpan> {
    let mut spans = find_composer_atom_spans(text, image_labels, pasted_labels, committed_tokens);
    let overlaps = |list: &[ComposerAtomSpan], s: usize, e: usize| {
        list.iter().any(|it| s < it.end && e > it.start)
    };

    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'@'
            && preceded_by_mention_boundary(text, i)
            && let Some((_, end)) = parse_file_mention_at(text, i)
        {
            if !overlaps(&spans, i, end) {
                spans.push(ComposerAtomSpan {
                    start: i,
                    end,
                    kind: ComposerAtomKind::File,
                });
            }
            i = end;
            continue;
        }
        if b == b'#'
            && preceded_by_mention_boundary(text, i)
            && let Some((_, end)) = parse_skill_mention_at(text, i)
        {
            if !overlaps(&spans, i, end) {
                spans.push(ComposerAtomSpan {
                    start: i,
                    end,
                    kind: ComposerAtomKind::Skill,
                });
            }
            i = end;
            continue;
        }
        let step = text[i..].chars().next().map_or(1, char::len_utf8);
        i += step;
    }

    spans.sort_by_key(|s| s.start);
    spans
}

/// 从 `path:10-25` 或 `path:42` 中拆分干净的文件路径、1 基起始行号与展示用行号后缀。
///
/// 参数:
/// - `raw`: 可能带有 `:line` 或 `:start-end` 后缀的路径字符串
///
/// 返回:
/// - `(纯路径, 可选1基行号, 可选展示行号后缀)`
pub(super) fn split_path_and_line_range(raw: &str) -> (String, Option<usize>, Option<String>) {
    let trimmed = raw.trim();
    if let Some((head, tail)) = trimmed.rsplit_once(':')
        && !head.is_empty()
        && !(head.len() == 1 && head.as_bytes()[0].is_ascii_alphabetic())
    {
        if let Some((a, b)) = tail.split_once('-')
            && let (Ok(start), Ok(end)) = (a.parse::<usize>(), b.parse::<usize>())
            && start > 0
            && end >= start
        {
            return (
                head.to_owned(),
                Some(start),
                Some(format!(":{start}-{end}")),
            );
        }
        if let Ok(line) = tail.parse::<usize>()
            && line > 0
        {
            return (head.to_owned(), Some(line), Some(format!(":{line}")));
        }
    }
    (trimmed.to_owned(), None, None)
}

/// 为文件路径生成紧凑高辨识度的胶囊短名（对 `mod.rs` / `index.*` / `lib.rs` / `main.rs` 附带一级父目录）。
///
/// 参数:
/// - `path`: 规范化文件路径（不含行号）
///
/// 返回:
/// - 胶囊展示用短名
pub(super) fn compact_file_display_name(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let trimmed = norm.trim_end_matches('/');
    let mut segs = trimmed.rsplit('/').filter(|s| !s.is_empty());
    let Some(base) = segs.next() else {
        return path.to_owned();
    };
    let generic_base = matches!(
        base.to_ascii_lowercase().as_str(),
        "mod.rs"
            | "lib.rs"
            | "main.rs"
            | "index.ts"
            | "index.tsx"
            | "index.js"
            | "index.jsx"
            | "init.py"
            | "__init__.py"
    );
    if generic_base && let Some(parent) = segs.next() {
        return format!("{parent}/{base}");
    }
    base.to_owned()
}

fn consume_paired_xml_block<'a>(
    input: &'a str,
    tag: &str,
    kind: UserAttachmentKind,
) -> Option<(UserAttachmentChip, &'a str)> {
    let open_prefix = format!("<{tag} ");
    if !input.starts_with(&open_prefix) {
        return None;
    }
    let open_end = input.find('>')?;
    let header = &input[open_prefix.len()..open_end];
    let close_tag = format!("</{tag}>");
    let close_pos = input[open_end + 1..].find(&close_tag)?;
    let after = &input[open_end + 1 + close_pos + close_tag.len()..];

    let ref_val = extract_xml_attr(header, "ref")?;
    let chip = if kind == UserAttachmentKind::Diagnostics {
        UserAttachmentChip {
            kind,
            label: ref_val,
            line_suffix: None,
            open_path: None,
            open_line: None,
        }
    } else {
        let (clean_path, line_no, line_suffix) = split_path_and_line_range(&ref_val);
        UserAttachmentChip {
            kind,
            label: compact_file_display_name(&clean_path),
            line_suffix,
            open_path: Some(clean_path),
            open_line: line_no,
        }
    };
    Some((chip, after))
}

fn consume_active_editor_tag(input: &str) -> Option<(UserAttachmentChip, &str)> {
    if !input.starts_with("<active_editor ") {
        return None;
    }
    let end = input.find("/>")?;
    let header = &input["<active_editor ".len()..end];
    let file = extract_xml_attr(header, "file")?;
    let line = extract_xml_attr(header, "cursor_line").and_then(|s| s.parse::<usize>().ok());
    let chip = UserAttachmentChip {
        kind: UserAttachmentKind::File,
        label: compact_file_display_name(&file),
        line_suffix: line.map(|l| format!(":{l}")),
        open_path: Some(file),
        open_line: line,
    };
    Some((chip, &input[end + 2..]))
}

fn extract_xml_attr(header: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=\"");
    let start = header.find(&needle)? + needle.len();
    let end = header[start..].find('"')?;
    Some(header[start..start + end].to_owned())
}

fn parse_file_mention_at(line: &str, start: usize) -> Option<(InlineToken, usize)> {
    let bytes = line.as_bytes();
    let (raw_body, end) = if bytes.get(start + 1) == Some(&b'"') {
        // 带空格引号路径：`@"path with spaces/a.md"` 或 `@"path/a.md":10-20`
        let close_rel = line[start + 2..].find('"')?;
        let mut e = start + 2 + close_rel + 1;
        let quoted_inner = &line[start + 2..start + 2 + close_rel];
        let mut combined = quoted_inner.to_owned();
        if bytes.get(e) == Some(&b':') {
            let mut tail_end = e + 1;
            while tail_end < bytes.len()
                && (bytes[tail_end].is_ascii_digit() || bytes[tail_end] == b'-')
            {
                tail_end += 1;
            }
            if tail_end > e + 1 {
                combined.push_str(&line[e..tail_end]);
                e = tail_end;
            }
        }
        (combined, e)
    } else {
        let mut e = start + 1;
        while e < bytes.len() {
            let ch = line[e..].chars().next()?;
            if ch.is_whitespace() || is_mention_stop_punct(ch) {
                break;
            }
            e += ch.len_utf8();
        }
        // 剥离末尾孤立句号或冒号（如 `@src/main.rs.` 或 `@src/main.rs:`）
        while e > start + 1 {
            let last = line[start + 1..e].chars().next_back()?;
            if matches!(last, '.' | ':') {
                e -= last.len_utf8();
            } else {
                break;
            }
        }
        (line[start + 1..e].to_owned(), e)
    };

    if raw_body.trim().is_empty() {
        return None;
    }
    let (path, line_no, line_suffix) = split_path_and_line_range(&raw_body);
    if path.is_empty() {
        return None;
    }
    let display_name = compact_file_display_name(&path);
    Some((
        InlineToken::File {
            display_name,
            line_suffix,
            path,
            line_no,
        },
        end,
    ))
}

fn parse_skill_mention_at(line: &str, start: usize) -> Option<(InlineToken, usize)> {
    let bytes = line.as_bytes();
    let mut e = start + 1;
    while e < bytes.len() {
        let ch = line[e..].chars().next()?;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | ':' | '/') {
            e += ch.len_utf8();
        } else {
            break;
        }
    }
    let body = &line[start + 1..e];
    if body.is_empty()
        || !body
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        || !body.chars().any(|c| c.is_ascii_alphabetic())
    {
        return None;
    }
    // 要求右侧由空白、行尾或标点定界，避免截断复合串
    if e < bytes.len() {
        let next = line[e..].chars().next()?;
        if !next.is_whitespace() && !is_mention_stop_punct(next) {
            return None;
        }
    }
    Some((
        InlineToken::Skill {
            name: body.to_owned(),
        },
        e,
    ))
}

fn parse_bracket_mention_at(
    line: &str,
    start: usize,
    image_count: usize,
) -> Option<(InlineToken, usize)> {
    let close_rel = line[start + 1..].find(']')?;
    let end = start + 1 + close_rel + 1;
    let inner = line[start + 1..start + 1 + close_rel].trim();
    if inner.starts_with("LSP 诊断") {
        return Some((
            InlineToken::Diagnostics {
                label: inner.to_owned(),
            },
            end,
        ));
    }
    if image_count > 0
        && let Some(seq) =
            crate::app::agent::composer_atoms::parse_image_placeholder_seq(&line[start..end])
        && seq >= 1
        && seq <= image_count
    {
        return Some((
            InlineToken::ImageRef {
                label: inner.to_owned(),
                index: seq - 1,
            },
            end,
        ));
    }
    None
}

fn preceded_by_mention_boundary(text: &str, pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    text[..pos].chars().next_back().is_some_and(|ch| {
        ch.is_whitespace()
            || matches!(
                ch,
                '(' | '['
                    | '{'
                    | '（'
                    | '【'
                    | '「'
                    | '《'
                    | '，'
                    | '。'
                    | '、'
                    | '：'
                    | '；'
                    | ','
                    | ';'
                    | ':'
            )
    })
}

fn is_mention_stop_punct(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。'
            | '！'
            | '？'
            | '；'
            | '、'
            | '（'
            | '）'
            | '【'
            | '】'
            | '《'
            | '》'
            | '「'
            | '」'
            | '“'
            | '”'
            | ','
            | ';'
            | '!'
            | '?'
            | ')'
            | ']'
            | '}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 【Winc Agent】【图片引用】验证繁体标记对应的缩略图及越界处理，无参数和返回值。
    #[test]
    fn traditional_chinese_image_reference_respects_attachment_count() {
        assert!(matches!(
            tokenize_user_line("[圖片 #2]", 2).as_slice(),
            [InlineToken::ImageRef { index: 1, .. }]
        ));
        assert!(parse_bracket_mention_at("[圖片 #2]", 0, 1).is_none());
    }

    #[test]
    fn parses_xml_context_blocks_and_generates_clean_summary() {
        let raw = "<selection ref=\"crates/winc-app/src/app/agent/mod.rs:12-28\" lines=\"12-28\">\nfn foo() {}\n</selection>\n\n请帮我检查这段代码";
        let parsed = parse_user_message(raw);
        assert_eq!(parsed.attachments.len(), 1);
        assert_eq!(parsed.attachments[0].kind, UserAttachmentKind::Selection);
        assert_eq!(parsed.attachments[0].label, "agent/mod.rs");
        assert_eq!(parsed.attachments[0].line_suffix.as_deref(), Some(":12-28"));
        assert_eq!(
            parsed.attachments[0].open_path.as_deref(),
            Some("crates/winc-app/src/app/agent/mod.rs")
        );
        assert_eq!(parsed.attachments[0].open_line, Some(12));
        assert_eq!(parsed.body, "请帮我检查这段代码");
        assert_eq!(summarize_user_text(raw), "请帮我检查这段代码");

        let only_file =
            "<file_context ref=\"src/main.rs:40\" lines=\"1-80\">\nfn main() {}\n</file_context>";
        assert_eq!(summarize_user_text(only_file), "@src/main.rs:40");
    }

    #[test]
    fn tokenizes_file_and_skill_mentions_without_email_or_heading_false_positives() {
        let line = "请用 #code-review 检查 @src/view/agent/entry_rows.rs:10-25，参考 @\"docs/my guide.md\"，联系 dev@example.com #1306";
        let tokens = tokenize_user_line(line, 0);
        assert!(tokens.iter().any(|t| matches!(
            t,
            InlineToken::Skill { name } if name == "code-review"
        )));
        assert!(tokens.iter().any(|t| matches!(
            t,
            InlineToken::File {
                display_name,
                line_suffix,
                path,
                line_no
            } if display_name == "entry_rows.rs"
                && line_suffix.as_deref() == Some(":10-25")
                && path == "src/view/agent/entry_rows.rs"
                && *line_no == Some(10)
        )));
        assert!(tokens.iter().any(|t| matches!(
            t,
            InlineToken::File {
                display_name,
                path,
                ..
            } if display_name == "my guide.md" && path == "docs/my guide.md"
        )));
        // 邮箱与纯数字 Issue 编号保留为普通文本
        assert!(
            !tokens.iter().any(
                |t| matches!(t, InlineToken::File { path, .. } if path.contains("example.com"))
            )
        );
        assert!(
            !tokens
                .iter()
                .any(|t| matches!(t, InlineToken::Skill { name } if name == "1306"))
        );
    }
}
