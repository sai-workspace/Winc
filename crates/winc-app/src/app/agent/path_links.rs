//! 【Winc Agent】【高性能本地路径识别与存在性探测缓存】
//! 面向助手 Markdown 排版前 AST 增强阶段设计：
//! 1. 纯字节/字符单遍 `O(N)` 词法快筛，零正则表达式、零回溯，普通段落无 `/` 或 `\` 时数纳秒跳过；
//! 2. 内置有界 TTL `PathProbeCache`（含工作区顶层文件名内存集与单次排版 `MAX_NEW_STATS_PER_LAYOUT` 上限），
//!    确保流式回复与 60fps 滚动场景下零卡顿、零 syscall 风暴；
//! 3. 支持绝对路径、相对路径、`~/` 家目录路径、Windows 盘符路径、`file://` URI 及 `:line` / `#Lline` 行号定位。

#![allow(
    clippy::disallowed_methods,
    reason = "Agent 内置/本机路径探测缓存仅针对本机文件系统执行带配额的快速元数据检查"
)]

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winc_preview::markdown::{Block, Inline, Run, Style};

/// 写入 `Inline::links` 的内部本地路径协议前缀（仅由 Agent 视图消费，避免与外部网页 URL 混淆）。
pub(crate) const LOCAL_PATH_SCHEME: &str = "winc-path://";

/// 已存在路径的探测缓存有效期（秒）。
const HIT_PROBE_TTL: Duration = Duration::from_secs(15);
/// 不存在路径的探测缓存有效期（秒，短 TTL 便于工具刚生成文件后快速生效）。
const MISS_PROBE_TTL: Duration = Duration::from_secs(5);
/// 顶层目录文件名集合的缓存有效期（秒，用于零 syscall 过滤单段行内代码标识符）。
const TOP_DIR_TTL: Duration = Duration::from_secs(10);
/// 探测缓存最大条目上限，超限时清空防止长会话内存膨胀。
const MAX_PROBE_CACHE_ENTRIES: usize = 4096;
/// 单条消息一次排版允许发出的最大新磁盘 `metadata` 次数，严防恶意超长消息阻塞渲染线程。
const MAX_NEW_STATS_PER_LAYOUT: usize = 64;

/// 路径存在性探测结果分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeKind {
    File,
    Dir,
    Missing,
}

/// 单条探测缓存项。
#[derive(Debug, Clone, Copy)]
struct CachedProbe {
    kind: ProbeKind,
    checked_at: Instant,
}

/// 进程内有界 TTL 本地路径存在性探测缓存（随 `AgentMarkdownCache` 持有）。
#[derive(Default)]
pub(crate) struct PathProbeCache {
    entries: HashMap<PathBuf, CachedProbe>,
    /// 缓存当前工作区根目录的直接子项名称，使无斜杠的行内代码（如 `` `Cargo.toml` ``）可零 syscall 快判。
    top_dir_cwd: PathBuf,
    top_dir_names: HashSet<OsString>,
    top_dir_checked_at: Option<Instant>,
    /// 纪元号：工作区磁盘变化时自增以使旧排版缓存按需重验路径。
    pub(crate) epoch: u64,
}

impl PathProbeCache {
    /// 清空全部探测结果并自增纪元号（在磁盘文件变更或切换会话时调用）。
    pub(crate) fn invalidate(&mut self) {
        self.entries.clear();
        self.top_dir_names.clear();
        self.top_dir_checked_at = None;
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// 检查给定路径的存在性类型（命中缓存直接返回，否则在预算允许范围内执行单次 `metadata`）。
    ///
    /// 参数:
    /// - `path`: 已补全的绝对路径
    /// - `now`: 当前单调时间戳
    /// - `budget`: 本次排版剩余的新磁盘探测配额
    ///
    /// 返回:
    /// - 路径存在类型；若超配额未探测则返回 `ProbeKind::Missing`
    fn probe(&mut self, path: &Path, now: Instant, budget: &mut usize) -> ProbeKind {
        if let Some(cached) = self.entries.get(path) {
            let ttl = if cached.kind == ProbeKind::Missing {
                MISS_PROBE_TTL
            } else {
                HIT_PROBE_TTL
            };
            if now.saturating_duration_since(cached.checked_at) <= ttl {
                return cached.kind;
            }
        }
        if *budget == 0 {
            return ProbeKind::Missing;
        }
        *budget -= 1;

        let kind = match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => ProbeKind::File,
            Ok(meta) if meta.is_dir() => ProbeKind::Dir,
            _ => ProbeKind::Missing,
        };
        if self.entries.len() >= MAX_PROBE_CACHE_ENTRIES {
            self.entries.clear();
        }
        self.entries
            .insert(path.to_path_buf(), CachedProbe { kind, checked_at: now });
        kind
    }

    /// 零 syscall 快判单个无斜杠文件名是否位于工作区根目录顶层（每 10 秒最多一次 `read_dir`）。
    ///
    /// 参数:
    /// - `cwd`: 当前工作区目录
    /// - `name`: 候选单段文件名
    /// - `now`: 当前单调时间戳
    ///
    /// 返回:
    /// - 若该名称存在于工作区顶层目录条目中返回 `true`
    fn has_top_level_entry(&mut self, cwd: &Path, name: &str, now: Instant) -> bool {
        if cwd.as_os_str().is_empty() {
            return false;
        }
        let fresh = self.top_dir_cwd == cwd
            && self
                .top_dir_checked_at
                .is_some_and(|t| now.saturating_duration_since(t) <= TOP_DIR_TTL);
        if !fresh {
            self.top_dir_cwd = cwd.to_path_buf();
            self.top_dir_names.clear();
            if let Ok(rd) = std::fs::read_dir(cwd) {
                for entry in rd.flatten().take(4096) {
                    self.top_dir_names.insert(entry.file_name());
                }
            }
            self.top_dir_checked_at = Some(now);
        }
        self.top_dir_names.contains(std::ffi::OsStr::new(name))
    }
}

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

/// 【Winc Agent】【增强 Markdown AST 本地路径】原地扫描全部非围栏代码块，将真实存在的本地文件路径
/// 与显式 `file://` 链接统一标记为等宽强调色可点击链接。
///
/// 参数:
/// - `blocks`: 已由 `winc_preview::markdown::parse` 解析的顶层块切片
/// - `cwd`: 当前 Agent 工作区根目录
/// - `cache`: 进程内路径探测缓存
pub(crate) fn enrich_markdown_blocks(
    blocks: &mut [Block],
    cwd: &Path,
    cache: &mut PathProbeCache,
) {
    let now = Instant::now();
    let mut budget = MAX_NEW_STATS_PER_LAYOUT;
    for block in blocks {
        enrich_block(block, cwd, cache, now, &mut budget);
    }
}

/// 递归遍历单个 Markdown 块并增强其包含的 `Inline` 节点（跳过围栏 `Block::Code` 与公式块）。
fn enrich_block(
    block: &mut Block,
    cwd: &Path,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) {
    match block {
        Block::Paragraph(inline) | Block::Heading(_, inline) => {
            enrich_inline(inline, cwd, cache, now, budget);
        }
        Block::Quote(_, inner) | Block::Footnote(_, inner) => {
            for b in inner {
                enrich_block(b, cwd, cache, now, budget);
            }
        }
        Block::List(_, items) => {
            for item in items {
                for b in &mut item.blocks {
                    enrich_block(b, cwd, cache, now, budget);
                }
            }
        }
        Block::Table(_, rows, _) => {
            for row in rows {
                for cell in row {
                    enrich_inline(cell, cwd, cache, now, budget);
                }
            }
        }
        Block::Details {
            summary, blocks, ..
        } => {
            enrich_inline(summary, cwd, cache, now, budget);
            for b in blocks {
                enrich_block(b, cwd, cache, now, budget);
            }
        }
        Block::Code { .. } | Block::Math(..) | Block::Rule(_) => {}
    }
}

/// 对单个 `Inline` 的既有链接、行内代码与普通正文执行单遍 O(N) 本地路径识别与样式注记。
fn enrich_inline(
    inline: &mut Inline,
    cwd: &Path,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) {
    // 1. 归一化已有的 Markdown 显式本地文件链接（如 `[notes.md](file:///.../notes.md#L10-L20)`）
    for link in &mut inline.links {
        if let Some((resolved, line)) = resolve_explicit_link_target(link, cwd, cache, now, budget) {
            *link = encode_local_path_url(&resolved, line);
        }
    }

    if inline.text.is_empty() || inline.runs.is_empty() {
        return;
    }

    // 2. 逐 run 扫描：行内代码直接整体判别，普通正文仅在包含 `/` 或 `\` 时切分候选词
    let text = inline.text.clone();
    let old_runs = std::mem::take(&mut inline.runs);
    let mut new_runs = Vec::with_capacity(old_runs.len() + 4);
    let mut start = 0usize;

    for run in old_runs {
        let end = run.end.min(text.len());
        if end <= start {
            continue;
        }
        let slice = &text[start..end];

        if run.style.link != 0 || run.style.has(Style::MATH) {
            push_merged_run(&mut new_runs, end, run.style);
        } else if run.style.has(Style::CODE) {
            if let Some((resolved, line)) =
                resolve_candidate_file(slice.trim(), true, cwd, cache, now, budget)
            {
                let link_id = append_link(&mut inline.links, &resolved, line);
                let mut st = run.style;
                st.link = link_id;
                push_merged_run(&mut new_runs, end, st);
            } else {
                push_merged_run(&mut new_runs, end, run.style);
            }
        } else if slice.as_bytes().iter().any(|&b| b == b'/' || b == b'\\') {
            enrich_plain_slice(
                slice,
                start,
                run.style,
                cwd,
                cache,
                now,
                budget,
                &mut inline.links,
                &mut new_runs,
            );
        } else {
            push_merged_run(&mut new_runs, end, run.style);
        }
        start = end;
    }

    inline.runs = new_runs;
}

/// 在包含斜杠的普通正文片段中执行 O(N) 切词，仅对真实存在的本地文件路径拆出等宽链接 run。
#[allow(clippy::too_many_arguments)]
fn enrich_plain_slice(
    slice: &str,
    base_offset: usize,
    base_style: Style,
    cwd: &Path,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
    links: &mut Vec<String>,
    out_runs: &mut Vec<Run>,
) {
    let mut cursor = 0usize;
    let mut emitted = 0usize;
    let bytes = slice.as_bytes();

    while cursor < bytes.len() {
        // 1. 跳过非路径边界分隔符（空白、CJK 字符与外围标点）
        let ch = slice[cursor..].chars().next().unwrap();
        if is_token_boundary(ch) {
            cursor += ch.len_utf8();
            continue;
        }

        // 2. 扫描至下一个边界字符，拿到候选词切片
        let tok_start = cursor;
        while cursor < bytes.len() {
            let c = slice[cursor..].chars().next().unwrap();
            if is_token_boundary(c) {
                break;
            }
            cursor += c.len_utf8();
        }
        let raw_tok = &slice[tok_start..cursor];
        let (trim_l, trim_r) = trim_surrounding_punct(raw_tok);
        let cand_start = tok_start + trim_l;
        let cand_end = cursor - trim_r;
        if cand_end <= cand_start {
            continue;
        }
        let cand = &slice[cand_start..cand_end];
        if !cand.as_bytes().iter().any(|&b| b == b'/' || b == b'\\') {
            continue;
        }

        // 3. 命中真实本地文件时切分出等宽链接样式段
        if let Some((resolved, line)) = resolve_candidate_file(cand, false, cwd, cache, now, budget)
        {
            if cand_start > emitted {
                push_merged_run(out_runs, base_offset + cand_start, base_style);
            }
            let link_id = append_link(links, &resolved, line);
            let mut link_style = base_style;
            link_style.flags |= Style::CODE;
            link_style.link = link_id;
            push_merged_run(out_runs, base_offset + cand_end, link_style);
            emitted = cand_end;
        }
    }

    if emitted < slice.len() {
        push_merged_run(out_runs, base_offset + slice.len(), base_style);
    }
}

/// 解析显式 Markdown 链接目标（支持 `file://` URI 与相对/绝对本地路径）。
fn resolve_explicit_link_target(
    raw_url: &str,
    cwd: &Path,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) -> Option<(PathBuf, Option<usize>)> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(LOCAL_PATH_SCHEME) {
        return None;
    }

    // 1. 解析标准 `file://` URI（兼容 `#L10-L20` 与 `%20` 百分号编码）
    if let Some(after_scheme) = trimmed.strip_prefix("file://") {
        let (raw_path, line) = split_path_and_line(after_scheme);
        let stripped = raw_path
            .strip_prefix("localhost")
            .unwrap_or(raw_path);
        let decoded = percent_decode_path(stripped);
        let normalized = normalize_file_uri_path(&decoded);
        let pb = PathBuf::from(&normalized);
        let kind = cache.probe(&pb, now, budget);
        if matches!(kind, ProbeKind::File | ProbeKind::Dir) {
            return Some((pb, line));
        }
        return None;
    }

    // 2. 排除网络协议链接（http/https/mailto 等）
    if trimmed.contains("://") || trimmed.starts_with("mailto:") {
        return None;
    }

    // 3. 常规无协议相对或绝对本地文件链接
    resolve_candidate_file(trimmed, true, cwd, cache, now, budget)
}

/// 按词法快筛规则与探测缓存校验候选词是否指向磁盘上真实存在的本地文件。
///
/// 参数:
/// - `raw`: 候选路径文本（可含 `:line` / `#Lline`）
/// - `allow_bare_filename`: 是否允许无斜杠单段文件名（行内代码允许，普通正文禁止）
/// - `cwd`: 当前工作区根目录
/// - `cache`: 探测缓存
/// - `now`: 当前单调时间
/// - `budget`: 本次排版剩余探测配额
///
/// 返回:
/// - 命中真实本地文件时返回 `(绝对路径, 可选 1-based 行号)`
fn resolve_candidate_file(
    raw: &str,
    allow_bare_filename: bool,
    cwd: &Path,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) -> Option<(PathBuf, Option<usize>)> {
    if raw.len() < 2 || raw.len() > 512 {
        return None;
    }
    if raw.bytes().any(is_disallowed_path_byte) {
        return None;
    }
    if raw.contains("://") || raw.starts_with("mailto:") {
        return None;
    }

    // 1. 剥离尾部可选 `:line(:col)` 或 `#Lline(-Lend)` 定位后缀
    let (path_part, line) = split_path_and_line(raw);
    if path_part.len() < 2 || path_part.ends_with('/') || path_part.ends_with('\\') {
        return None;
    }
    // 跳过形如 `2026/12/09` 或 `12/24` 的纯数字日期/分数串
    if path_part
        .bytes()
        .all(|b| b.is_ascii_digit() || b == b'/' || b == b'-' || b == b'.')
    {
        return None;
    }

    // 2. 按路径形态分类构造绝对目标，并在未触盘前淘汰斜杠命令与明显代码标识符
    let resolved = if let Some(rest) = path_part.strip_prefix("~/") {
        if rest.is_empty() {
            return None;
        }
        home_dir()?.join(rest)
    } else if is_windows_drive_path(path_part) {
        PathBuf::from(path_part)
    } else if path_part.starts_with('/') {
        // 根目录单斜杠词（如 `/goal`、`/tree`、`/compact`）直接 0-syscall 淘汰
        let slash_count = path_part.bytes().filter(|&b| b == b'/').count();
        if slash_count < 2 || path_part.starts_with("//") {
            return None;
        }
        PathBuf::from(path_part)
    } else if path_part.contains('/') || path_part.contains('\\') {
        if cwd.as_os_str().is_empty() {
            return None;
        }
        cwd.join(path_part)
    } else if allow_bare_filename {
        if !looks_like_bare_filename(path_part) {
            return None;
        }
        if !cache.has_top_level_entry(cwd, path_part, now) {
            return None;
        }
        cwd.join(path_part)
    } else {
        return None;
    };

    // 3. 查询有界 TTL 探测缓存，仅对真实存在的文件（含指向文件的符号链接）启用点击样式
    if cache.probe(&resolved, now, budget) == ProbeKind::File {
        Some((resolved, line))
    } else {
        None
    }
}

/// 拆分路径尾部可选的行号后缀（支持 `:42`、`:42:10`、`:42-60`、`#L42`、`#L42-L60`、`#L42C10`）。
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

/// 解析 `#L42`、`#L42-L60`、`#L42C5` 格式的片段行号。
fn parse_line_fragment(frag: &str) -> Option<usize> {
    let rest = frag.strip_prefix('L').or_else(|| frag.strip_prefix('l'))?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    parse_line_number(&digits)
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
fn is_disallowed_path_byte(b: u8) -> bool {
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
fn is_token_boundary(c: char) -> bool {
    c.is_whitespace()
        || c >= '\u{2E80}'
        || matches!(
            c,
            '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '"' | '\'' | '`' | ',' | ';' | '|'
        )
}

/// 剥离候选词首尾粘连的英文句点、冒号或引号，同时保留 `:123` 行号后缀。
fn trim_surrounding_punct(tok: &str) -> (usize, usize) {
    let mut left = 0usize;
    for c in tok.chars() {
        if matches!(c, ':' | '.' | '!' | '?') && !tok[left..].starts_with("./") && !tok[left..].starts_with("../") {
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
fn is_windows_drive_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 4 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

/// 判断单段无斜杠名称是否形如带扩展名的文件名（如 `Cargo.toml`、`README.md`）。
fn looks_like_bare_filename(s: &str) -> bool {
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
fn percent_decode_path(input: &str) -> String {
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
fn normalize_file_uri_path(decoded: &str) -> String {
    let b = decoded.as_bytes();
    if b.len() >= 4 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        decoded[1..].to_owned()
    } else {
        decoded.to_owned()
    }
}

/// 追加或复用 `Inline::links` 中的目标链接并返回 1-based `Style::link` 索引。
fn append_link(links: &mut Vec<String>, resolved: &Path, line: Option<usize>) -> u16 {
    let url = encode_local_path_url(resolved, line);
    if let Some(idx) = links.iter().position(|existing| existing == &url) {
        return u16::try_from(idx + 1).unwrap_or(u16::MAX);
    }
    links.push(url);
    u16::try_from(links.len()).unwrap_or(u16::MAX)
}

/// 向新 run 列表追加一段样式（与上一段样式完全相同时原地合并终点，减少排版碎片）。
fn push_merged_run(runs: &mut Vec<Run>, end: usize, style: Style) {
    if let Some(last) = runs.last_mut()
        && last.style == style
    {
        last.end = end;
        return;
    }
    runs.push(Run { end, style });
}
