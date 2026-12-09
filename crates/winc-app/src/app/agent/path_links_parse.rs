//! 【Winc Agent】【本地路径词法与行号解析辅助】
//! 零 I/O、零正则的纯字节/字符工具集：
//! - 内部 `winc-path://` 链接编解码；
//! - 路径尾部行号（`:line` / `:line:col` / `#Lline`）与紧邻括号行号说明（如 `（工作区 L416-461）`）解析；
//! - Windows 盘符路径、家目录 `~/`、`file://` 百分号解码与边界分隔符判定。

use std::path::{Path, PathBuf};

/// 写入 `Inline::links` 的内部本地路径协议前缀（仅由 Agent 视图消费，避免与外部网页 URL 混淆）。
pub(crate) const LOCAL_PATH_SCHEME: &str = "winc-path://";

/// 将本地路径与可选 1-based 行号编码为内部链接 URL。
///
/// 参数:
/// - `path`: 已解析的规范本地路径
/// - `line`: 可选 1-based 目标行号
///
/// 返回:
/// - 带 `winc-path://` 前缀的内部链接字符串
pub(crate) fn encode_local_path_url(path: &Path, line: Option<usize>) -> String {
    format!("{LOCAL_PATH_SCHEME}{}|{}", line.unwrap_or(0), path.display())
}

/// 解析内部 `winc-path://` 链接字符串，提取本地路径与可选 1-based 行号。
///
/// 参数:
/// - `url`: `Item::Link` 携带的链接地址
///
/// 返回:
/// - 成功返回 `(本地路径字符串, 可选 1-based 行号)`，非内部本地路径链接返回 `None`
pub(crate) fn decode_local_path_url(url: &str) -> Option<(String, Option<usize>)> {
    let rest = url.strip_prefix(LOCAL_PATH_SCHEME)?;
    let (line_str, path) = rest.split_once('|')?;
    if path.is_empty() {
        return None;
    }
    let line = line_str.parse::<usize>().ok().filter(|&n| n > 0);
    Some((path.to_owned(), line))
}

/// 拆分路径尾部可选的行号后缀（支持 `:42`、`:42:10`、`:42-60`、`#L42`、`#L42-L60`、`#L42C10`）。
///
/// 参数:
/// - `raw`: 候选路径原始文本
///
/// 返回:
/// - `(剥离行号后的路径切片, 可选 1-based 起始行号)`
pub(crate) fn split_path_and_line(raw: &str) -> (&str, Option<usize>) {
    if let Some((head, frag)) = raw.rsplit_once('#')
        && !head.is_empty()
        && let Some(line) = parse_line_fragment(frag)
    {
        return (head, Some(line));
    }

    // 处理 `:line` 或 `:line:col`（保留 Windows 盘符 `C:` 冒号）
    let min_colon = if is_windows_drive_path(raw) { 2 } else { 0 };
    if let Some(colon1) = raw.rfind(':')
        && colon1 > min_colon
    {
        let tail1 = &raw[colon1 + 1..];
        if let Some(n1) = parse_line_number(tail1) {
            let head1 = &raw[..colon1];
            if let Some(colon2) = head1.rfind(':')
                && colon2 > min_colon
                && let Some(n2) = parse_line_number(&head1[colon2 + 1..])
            {
                return (&head1[..colon2], Some(n2));
            }
            return (head1, Some(n1));
        }
    }
    (raw, None)
}

/// 从行内代码路径紧邻的括号或冒号后缀中提取起始 1-based 行号（零堆分配，支持 `（工作区 L416-461）`、`(L42)`、`（第 42 行）`、`:42`）。
///
/// 参数:
/// - `after`: 紧跟在行内代码 run 之后的同一段落文本切片
///
/// 返回:
/// - 命中合法行号说明时返回 `Some(1-based 起始行号)`
pub(super) fn peek_trailing_line_hint(after: &str) -> Option<usize> {
    let trimmed = after.trim_start_matches([' ', '\t']);
    // 1. 紧邻冒号行号：`:416` / `:416-461` / `:416:10`
    if let Some(rest) = trimmed.strip_prefix(':') {
        return parse_leading_line_digits(rest);
    }
    // 2. 紧邻中英文括号说明：`（工作区 L416-461）` / `(L416)` / `（第 416 行）`
    let inner = trimmed
        .strip_prefix('(')
        .and_then(|s| s.split_once(')').map(|(a, _)| a))
        .or_else(|| {
            trimmed
                .strip_prefix('（')
                .and_then(|s| s.split_once('）').map(|(a, _)| a))
        })?;
    if inner.is_empty() || inner.len() > 48 {
        return None;
    }
    let bytes = inner.as_bytes();
    for (i, ch) in inner.char_indices() {
        if matches!(ch, 'L' | 'l') {
            let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
            if prev_ok
                && let Some(n) = parse_leading_line_digits(&inner[i + 1..])
            {
                return Some(n);
            }
            // 兼容英文 `line 416` / `lines 416-461`（零分配 ASCII 不区分大小写前缀匹配）
            if prev_ok && inner.len() > i + 5 {
                let tail = &inner[i..];
                let kw_len = if tail.len() >= 6 && tail[..6].eq_ignore_ascii_case("lines ") {
                    Some(6)
                } else if tail.len() >= 5 && tail[..5].eq_ignore_ascii_case("line ") {
                    Some(5)
                } else {
                    None
                };
                if let Some(kl) = kw_len
                    && let Some(n) = parse_leading_line_digits(tail[kl..].trim_start())
                {
                    return Some(n);
                }
            }
        }
        if ch == '第' {
            let rest = inner[i + ch.len_utf8()..].trim_start();
            let digit_end = rest
                .as_bytes()
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digit_end > 0
                && rest[digit_end..].contains('行')
                && let Some(n) = parse_line_number(&rest[..digit_end])
            {
                return Some(n);
            }
        }
    }
    None
}

/// 零堆分配提取字符串开头的连续 ASCII 数字并解析为合法 1-based 行号。
fn parse_leading_line_digits(s: &str) -> Option<usize> {
    let end = s
        .as_bytes()
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    parse_line_number(&s[..end])
}

/// 解析 `#L42`、`#L42-L60`、`#L42C5` 格式的片段行号。
fn parse_line_fragment(frag: &str) -> Option<usize> {
    let rest = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'))?;
    parse_leading_line_digits(rest)
}

/// 解析合法的 1-based 行号（兼容 `42-60` 范围形式取起始行）。
fn parse_line_number(raw: &str) -> Option<usize> {
    let head = raw.split_once('-').map_or(raw, |(a, _)| a);
    if head.is_empty() || head.len() > 7 || !head.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    head.parse::<usize>().ok().filter(|&n| n > 0)
}

/// 判断字节是否属于绝不应出现在本地路径中的空白或控制/语法符号。
pub(super) fn is_disallowed_path_byte(b: u8) -> bool {
    b <= 0x20
        || matches!(
            b,
            b'*' | b'?'
                | b'<'
                | b'>'
                | b'|'
                | b'"'
                | b'\''
                | b'`'
                | b';'
                | b'='
                | b'$'
                | b'{'
                | b'}'
                | b'('
                | b')'
                | b','
        )
}

/// 判断字符是否为普通正文扫描时的路径词边界（空白、中文与常见成对标点）。
pub(super) fn is_token_boundary(c: char) -> bool {
    c.is_whitespace()
        || c >= '\u{2E80}'
        || matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | '`' | ',' | ';' | '|'
        )
}

/// 剥离候选词首尾粘连的英文句点、冒号或感叹/问号，同时保留 `./` 与 `../` 相对前缀。
pub(super) fn trim_surrounding_punct(tok: &str) -> (usize, usize) {
    let mut left = 0usize;
    for c in tok.chars() {
        if matches!(c, ':' | '.' | '!' | '?')
            && !tok[left..].starts_with("./")
            && !tok[left..].starts_with("../")
        {
            left += c.len_utf8();
        } else {
            break;
        }
    }
    let mut right = 0usize;
    let body = &tok[left..];
    for c in body.chars().rev() {
        if matches!(c, '.' | ':' | '!' | '?') {
            right += c.len_utf8();
        } else {
            break;
        }
    }
    (left, right)
}

/// 判断字符串是否符合 Windows 盘符路径（`C:\...` 或 `C:/...`）。
pub(super) fn is_windows_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 4 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

/// 判断路径是否属于显式绝对/家目录/Windows 盘符路径形态（用于允许目录可点击及预采集消息上下文根目录）。
pub(super) fn resolve_explicit_abs_path(path_part: &str) -> Option<PathBuf> {
    if let Some(rest) = path_part.strip_prefix("~/") {
        if rest.is_empty() {
            return None;
        }
        return Some(home_dir()?.join(rest));
    }
    if is_windows_drive_path(path_part) {
        return Some(PathBuf::from(path_part));
    }
    if path_part.starts_with('/') {
        let slash_count = path_part.bytes().filter(|&b| b == b'/').count();
        if slash_count < 2 || path_part.starts_with("//") {
            return None;
        }
        return Some(PathBuf::from(path_part));
    }
    None
}

/// 提取相对路径去除前导 `./` 后的首段目录或文件名；若以 `../` 开头则返回 `None`。
///
/// 参数:
/// - `rel`: 相对路径切片
///
/// 返回:
/// - 首段非空名称切片（用于命中工作区顶层目录内存集实现零 syscall 过滤）
pub(super) fn relative_first_segment(mut rel: &str) -> Option<&str> {
    while let Some(rest) = rel.strip_prefix("./").or_else(|| rel.strip_prefix(".\\")) {
        rel = rest;
    }
    if rel.starts_with("../") || rel.starts_with("..\\") || rel.is_empty() {
        return None;
    }
    let seg = rel.split(['/', '\\']).next().unwrap_or("");
    (!seg.is_empty()).then_some(seg)
}

/// 判断路径末段是否明显为带常见扩展名的文件（用于在目录预扫阶段零 syscall 跳过文件绝对路径）。
pub(super) fn last_segment_looks_like_file(path_part: &str) -> bool {
    let last = path_part
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path_part);
    let Some((stem, ext)) = last.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && !ext.is_empty()
        && ext.len() <= 8
        && ext.bytes().all(|b| b.is_ascii_alphabetic())
}

/// 判断单段无斜杠名称是否形如带扩展名的文件名（如 `Cargo.toml`、`README.md`）。
pub(super) fn looks_like_bare_filename(s: &str) -> bool {
    let Some((stem, ext)) = s.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && !ext.is_empty()
        && ext.len() <= 10
        && ext.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// 获取当前用户家目录（跨平台支持 `HOME` 与 `USERPROFILE`）。
pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// 展开 `~/` 前缀路径为完整绝对路径；非家目录路径保持不变。
pub(crate) fn expand_tilde_path(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Some(home) = home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

/// 对 `file://` URI 路径执行 UTF-8 百分号解码。
pub(super) fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((h << 4) | l);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// 兼容 Windows `file:///C:/...` 去除前导斜杠。
pub(super) fn normalize_file_uri_path(decoded: &str) -> String {
    let b = decoded.as_bytes();
    if b.len() >= 4 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        decoded[1..].to_owned()
    } else {
        decoded.to_owned()
    }
}
