//! 【Winc Agent】【Shell 语法着色与结果解析】为终端命令卡片提供轻量零依赖 Shell 词法着色
//! （命令、参数、路径、字符串、运算符、数字）以及标准命令包装输出解析（退出码胶囊、耗时提取与行级语义着色）。

use cpui_render::Color;

use crate::theme::Palette;

/// Shell 命令行词法分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShellTokenKind {
    Prompt,
    Command,
    Flag,
    Operator,
    StringLit,
    Path,
    Number,
    Plain,
}

/// Shell 输出行语义分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OutputLineKind {
    Error,
    Success,
    Warning,
    DiffAdd,
    DiffDel,
    Meta,
    Normal,
}

/// 经过元信息提炼后的 Shell 执行输出结构。
pub(super) struct ParsedShellOutput {
    /// 解析出的进程退出码（如 `Some(0)`、`Some(101)`）。
    pub(super) exit_code: Option<i32>,
    /// 经过清洗的核心正文输出行。
    pub(super) body_lines: Vec<String>,
}

/// 将单行 `$ command ...` 拆分为带语法着色类别的切片序列（零拷贝保留全部空白）。
pub(super) fn tokenize_shell_line(line: &str) -> Vec<(&str, ShellTokenKind)> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut out = Vec::new();
    let mut expect_cmd = false;

    while i < len {
        // 1. 保留空白片段
        if bytes[i].is_ascii_whitespace() {
            let start = i;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push((&line[start..i], ShellTokenKind::Plain));
            continue;
        }
        // 2. 开头提示符 `$`
        if i == 0 && bytes[i] == b'$' && (len == 1 || bytes[1].is_ascii_whitespace()) {
            out.push((&line[0..1], ShellTokenKind::Prompt));
            i = 1;
            expect_cmd = true;
            continue;
        }
        // 3. 单/双引号字符串字面量
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && quote == b'"' && i + 1 < len {
                    i += 1;
                    if let Some(ch) = line[i..].chars().next() {
                        i += ch.len_utf8();
                    }
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                if let Some(ch) = line[i..].chars().next() {
                    i += ch.len_utf8();
                } else {
                    break;
                }
            }
            out.push((&line[start..i], ShellTokenKind::StringLit));
            expect_cmd = false;
            continue;
        }
        // 4. Shell 管道与逻辑连接运算符
        if let Some(op_len) = match_shell_operator(&bytes[i..]) {
            let tok = &line[i..i + op_len];
            let resets = matches!(tok, "&&" | "||" | "|" | ";");
            out.push((tok, ShellTokenKind::Operator));
            i += op_len;
            if resets {
                expect_cmd = true;
            }
            continue;
        }
        // 5. 常规词元：按 UTF-8 字符步进，避免在中文/非 ASCII 字节中间切片触发 panic
        let start = i;
        while i < len
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'"'
            && bytes[i] != b'\''
            && match_shell_operator(&bytes[i..]).is_none()
        {
            if let Some(ch) = line[i..].chars().next() {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        let tok = &line[start..i];
        let kind = if expect_cmd {
            expect_cmd = false;
            if tok.contains('=') && !tok.starts_with('-') {
                expect_cmd = true;
                ShellTokenKind::Flag
            } else {
                ShellTokenKind::Command
            }
        } else if tok == "!" || tok.starts_with('-') {
            ShellTokenKind::Flag
        } else if tok.chars().all(|c| c.is_ascii_digit()) {
            ShellTokenKind::Number
        } else if tok.contains('/') || tok.starts_with('.') || tok.starts_with('~') {
            ShellTokenKind::Path
        } else {
            ShellTokenKind::Plain
        };
        out.push((tok, kind));
    }
    out
}

/// 将 Shell 词法类别映射至当前 Winc 主题调色板颜色。
pub(super) fn shell_token_color(p: &Palette, kind: ShellTokenKind) -> Color {
    match kind {
        ShellTokenKind::Prompt => p.accent,
        ShellTokenKind::Command => p.syntax_function,
        ShellTokenKind::Flag => p.syntax_property,
        ShellTokenKind::Operator => p.syntax_keyword,
        ShellTokenKind::StringLit => p.syntax_string,
        ShellTokenKind::Path => p.syntax_builtin,
        ShellTokenKind::Number => p.syntax_number,
        ShellTokenKind::Plain => p.text,
    }
}

/// 零堆分配提取命令输出中的退出码（供折叠态命令卡片徽标与失败着色使用，避免全量克隆输出行）。
///
/// 参数:
/// - `raw`: 原始工具输出文本
///
/// 返回:
/// - 解析出的进程退出码（未包含退出码包装行时返回 `None`）
pub(super) fn extract_exit_code_fast(raw: &str) -> Option<i32> {
    let mut exit_code = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed
            .strip_prefix("Command exited with code ")
            .or_else(|| trimmed.strip_prefix("Exited with code "))
        {
            let digits = rest.trim().trim_end_matches('.');
            if let Ok(code) = digits.parse::<i32>() {
                exit_code = Some(code);
            }
        }
    }
    exit_code
}

/// 解析命令执行输出中的时间戳、退出码与核心终端正文。
pub(super) fn parse_shell_output(raw: &str) -> ParsedShellOutput {
    let mut exit_code = None;
    let mut cleaned = Vec::new();
    let mut saw_wrapper = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Created At:") || trimmed.starts_with("Completed At:") {
            saw_wrapper = true;
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("Command exited with code ")
            .or_else(|| trimmed.strip_prefix("Exited with code "))
        {
            saw_wrapper = true;
            let digits = rest.trim().trim_end_matches('.');
            if let Ok(code) = digits.parse::<i32>() {
                exit_code = Some(code);
            }
            continue;
        }
        if trimmed == "Command output:" {
            saw_wrapper = true;
            continue;
        }
        if saw_wrapper && cleaned.is_empty() && trimmed.is_empty() {
            continue;
        }
        cleaned.push(line.to_owned());
    }
    while cleaned.last().is_some_and(|l| l.trim().is_empty()) {
        cleaned.pop();
    }

    ParsedShellOutput {
        exit_code,
        body_lines: cleaned,
    }
}

/// 判定单行 Shell 输出的语义着色类别（避免把折行 CLI 参数如 `-semantic` 误判为红字 Diff 删除行）。
pub(super) fn classify_output_line(line: &str) -> OutputLineKind {
    let t = line.trim();
    let low = t.to_ascii_lowercase();
    if (line.starts_with("+ ") || line.starts_with("+\t")) && !t.starts_with("+++") {
        return OutputLineKind::DiffAdd;
    }
    if (line.starts_with("- ") || line.starts_with("-\t")) && !t.starts_with("---") {
        return OutputLineKind::DiffDel;
    }
    if low.starts_with("error")
        || low.contains("error[")
        || low.contains("failed") && !low.contains("0 failed")
        || low.contains("panic")
        || low.contains("command not found")
        || low.contains("permission denied")
    {
        return OutputLineKind::Error;
    }
    if low.starts_with("warning") || low.contains("warning:") {
        return OutputLineKind::Warning;
    }
    if low.contains("0 failed")
        || low.ends_with("... ok")
        || low.starts_with("finished ")
        || low == "deleted"
        || low == "ok"
        || low.contains("passed")
    {
        return OutputLineKind::Success;
    }
    if low.starts_with("compiling ")
        || low.starts_with("checking ")
        || low.starts_with("running ")
    {
        return OutputLineKind::Meta;
    }
    OutputLineKind::Normal
}

/// 返回输出行语义分类对应的主题颜色。
pub(super) fn output_line_color(p: &Palette, kind: OutputLineKind) -> Color {
    match kind {
        OutputLineKind::Error | OutputLineKind::DiffDel => p.error,
        OutputLineKind::Success | OutputLineKind::DiffAdd => p.git_added,
        OutputLineKind::Warning => p.warning,
        OutputLineKind::Meta => p.syntax_function,
        OutputLineKind::Normal => p.text_muted,
    }
}

/// 匹配 Shell 运算符片段长度（按字节前缀匹配，安全兼容多字节 UTF-8 输入）。
fn match_shell_operator(rest: &[u8]) -> Option<usize> {
    const OPS: &[&[u8]] = &[
        b"2>&1", b"&&", b"||", b">>", b"<<", b"|", b";", b">", b"<",
    ];
    for op in OPS {
        if rest.starts_with(op) {
            return Some(op.len());
        }
    }
    None
}
