//! 【Winc Agent】【高性能本地路径识别与 AST 链接增强】
//! 面向助手 Markdown 排版前 AST 增强阶段设计：
//! 1. 纯字节/字符单遍 `O(N)` 词法快筛，零正则表达式、零回溯，普通段落无斜杠且无行内代码时零拷贝直接跳过；
//! 2. 结合 `PathProbeCache` 的有界 TTL 探测缓存、多根顶层目录内存集与单次排版 `MAX_NEW_STATS_PER_LAYOUT` 上限，
//!    确保流式回复与 60fps 滚动场景下零卡顿、零 syscall 风暴；
//! 3. 支持绝对路径、相对路径、`~/` 家目录路径、Windows 盘符路径、`file://` URI、显式绝对目录、
//!    同消息提及目录及多工作区回退解析，并兼容 `:line`、`#Lline` 与紧邻括号行号说明。

use std::path::{Path, PathBuf};
use std::time::Instant;

use winc_preview::markdown::{Block, Inline, Run, Style};

pub(crate) use super::path_links_cache::PathProbeCache;
use super::path_links_cache::ProbeKind;
pub(crate) use super::path_links_parse::{
    decode_local_path_url, encode_local_path_url, expand_tilde_path,
};
use super::path_links_parse::{
    LOCAL_PATH_SCHEME, is_disallowed_path_byte, is_token_boundary, last_segment_looks_like_file,
    looks_like_bare_filename, normalize_file_uri_path, peek_trailing_line_hint,
    percent_decode_path, relative_first_segment, resolve_explicit_abs_path, split_path_and_line,
    trim_surrounding_punct,
};

/// 单条消息一次排版允许发出的最大新磁盘 `metadata` 次数，严防恶意超长消息阻塞渲染线程。
const MAX_NEW_STATS_PER_LAYOUT: usize = 32;
/// 预采集消息内显式绝对目录的独立探测配额上限，避免大量伪路径挤占主遍历配额。
const MAX_DIR_PREPROBES_PER_LAYOUT: usize = 8;
/// 单条消息用于回退解析相对路径的最大上下文根目录数量（当前 `cwd` + 消息提及目录 + 额外工作区）。
const MAX_CONTEXT_ROOTS: usize = 6;

/// 【Winc Agent】【增强 Markdown AST 本地路径】原地扫描全部非围栏代码块，将真实存在的本地文件路径、
/// 显式绝对目录与 `file://` 链接统一标记为等宽强调色可点击链接。
///
/// 参数:
/// - `blocks`: 已由 `winc_preview::markdown::parse` 解析的顶层块切片
/// - `cwd`: 当前 Agent 工作区根目录
/// - `cache`: 进程内路径探测缓存
#[cfg(test)]
pub(crate) fn enrich_markdown_blocks(
    blocks: &mut [Block],
    cwd: &Path,
    cache: &mut PathProbeCache,
) {
    enrich_markdown_blocks_with_roots(blocks, cwd, &[], cache);
}

/// 【Winc Agent】【多根目录增强 Markdown AST 本地路径】在 `cwd` 之外同时纳入消息内提及的真实绝对目录
/// 与已登记的额外工作区目录作为相对路径回退解析根，确保跨仓库引用（如先说明 `D:\Code\Repo` 再给相对路径）均可点击打开。
///
/// 参数:
/// - `blocks`: 已解析的顶层 Markdown 块切片
/// - `cwd`: 当前 Agent 活跃工作区根目录
/// - `extra_roots`: 额外候选工作区根目录列表（如编辑器根目录与侧栏已添加工作区）
/// - `cache`: 进程内路径探测缓存
pub(crate) fn enrich_markdown_blocks_with_roots(
    blocks: &mut [Block],
    cwd: &Path,
    extra_roots: &[PathBuf],
    cache: &mut PathProbeCache,
) {
    let now = Instant::now();
    let mut dir_budget = MAX_DIR_PREPROBES_PER_LAYOUT;
    let mut budget = MAX_NEW_STATS_PER_LAYOUT;

    // 1. 组装有序去重的上下文根目录表：优先级为 当前 cwd > 本条消息提及的真实绝对目录 > 其余已登记工作区 > 本会话历史已验证目录
    let mut roots: Vec<PathBuf> = Vec::with_capacity(MAX_CONTEXT_ROOTS);
    if !cwd.as_os_str().is_empty() {
        roots.push(cwd.to_path_buf());
    }
    for block in blocks.iter() {
        collect_mentioned_dirs_in_block(block, cache, now, &mut dir_budget, &mut roots);
    }
    for root in extra_roots {
        push_unique_root(&mut roots, root.clone());
    }
    for dir in cache.discovered_dirs() {
        push_unique_root(&mut roots, dir.clone());
    }

    // 2. 逐块执行本地路径识别与可点击样式注记
    for block in blocks {
        enrich_block(block, cwd, &roots, cache, now, &mut budget);
    }
}

/// 向根目录表追加去重后的目录路径（受 `MAX_CONTEXT_ROOTS` 上限约束）。
fn push_unique_root(roots: &mut Vec<PathBuf>, dir: PathBuf) {
    if dir.as_os_str().is_empty() || roots.len() >= MAX_CONTEXT_ROOTS {
        return;
    }
    if !roots.iter().any(|existing| existing == &dir) {
        roots.push(dir);
    }
}

/// 轻量预扫描单个块中显式出现的绝对/盘符/家目录路径，将真实存在的目录纳入相对路径回退根表。
fn collect_mentioned_dirs_in_block(
    block: &Block,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
    roots: &mut Vec<PathBuf>,
) {
    if roots.len() >= MAX_CONTEXT_ROOTS || *budget == 0 {
        return;
    }
    match block {
        Block::Paragraph(inline) | Block::Heading(_, inline) => {
            collect_mentioned_dirs_in_inline(inline, cache, now, budget, roots);
        }
        Block::Quote(_, inner) | Block::Footnote(_, inner) => {
            for b in inner {
                collect_mentioned_dirs_in_block(b, cache, now, budget, roots);
            }
        }
        Block::List(_, items) => {
            for item in items {
                for b in &item.blocks {
                    collect_mentioned_dirs_in_block(b, cache, now, budget, roots);
                }
            }
        }
        Block::Table(_, rows, _) => {
            for row in rows {
                for cell in row {
                    collect_mentioned_dirs_in_inline(cell, cache, now, budget, roots);
                }
            }
        }
        Block::Details {
            summary, blocks, ..
        } => {
            collect_mentioned_dirs_in_inline(summary, cache, now, budget, roots);
            for b in blocks {
                collect_mentioned_dirs_in_block(b, cache, now, budget, roots);
            }
        }
        Block::Code { .. } | Block::Math(..) | Block::Rule(_) => {}
    }
}

/// 在单个 `Inline` 中预探测显式绝对/盘符/家目录路径并收集真实存在的目录。
fn collect_mentioned_dirs_in_inline(
    inline: &Inline,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
    roots: &mut Vec<PathBuf>,
) {
    if inline.text.is_empty() || !inline.text.as_bytes().iter().any(|&b| b == b'/' || b == b'\\') {
        return;
    }
    let mut start = 0usize;
    for run in &inline.runs {
        let end = run.end.min(inline.text.len());
        if end <= start {
            continue;
        }
        let slice = &inline.text[start..end];
        start = end;
        if run.style.has(Style::MATH) || !slice.as_bytes().iter().any(|&b| b == b'/' || b == b'\\') {
            continue;
        }
        if run.style.has(Style::CODE) {
            try_record_explicit_dir(slice.trim(), cache, now, budget, roots);
        } else {
            let bytes = slice.as_bytes();
            let mut cursor = 0usize;
            while cursor < bytes.len() && roots.len() < MAX_CONTEXT_ROOTS {
                let ch = slice[cursor..].chars().next().unwrap();
                if is_token_boundary(ch) {
                    cursor += ch.len_utf8();
                    continue;
                }
                let tok_start = cursor;
                while cursor < bytes.len() {
                    let c = slice[cursor..].chars().next().unwrap();
                    if is_token_boundary(c) {
                        break;
                    }
                    cursor += c.len_utf8();
                }
                let raw_tok = &slice[tok_start..cursor];
                let (tl, tr) = trim_surrounding_punct(raw_tok);
                if tok_start + tl < cursor - tr {
                    try_record_explicit_dir(
                        &slice[tok_start + tl..cursor - tr],
                        cache,
                        now,
                        budget,
                        roots,
                    );
                }
            }
        }
    }
}

/// 若候选词形如显式绝对/盘符/家目录路径且磁盘探测为目录，则加入上下文根目录表（复用探测缓存）。
fn try_record_explicit_dir(
    raw: &str,
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
    roots: &mut Vec<PathBuf>,
) {
    if raw.len() < 3
        || raw.len() > 512
        || raw.contains("://")
        || raw.bytes().any(is_disallowed_path_byte)
    {
        return;
    }
    let (path_part, _) = split_path_and_line(raw);
    let cleaned = path_part.trim_end_matches(['/', '\\']);
    // 跳过末段明显带源码/文档扩展名的绝对文件路径（如 `/tmp/a.txt`），避免预扫阶段浪费目录 stat
    if last_segment_looks_like_file(cleaned) {
        return;
    }
    let Some(abs) = resolve_explicit_abs_path(cleaned) else {
        return;
    };
    if !unix_root_top_segment_allowed(cleaned, cache, now) {
        return;
    }
    if cache.probe(&abs, now, budget) == ProbeKind::Dir {
        push_unique_root(roots, abs.clone());
        cache.record_discovered_dir(abs, MAX_CONTEXT_ROOTS);
    }
}

/// 递归遍历单个 Markdown 块并增强其包含的 `Inline` 节点（跳过围栏 `Block::Code` 与公式块）。
fn enrich_block(
    block: &mut Block,
    cwd: &Path,
    roots: &[PathBuf],
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) {
    match block {
        Block::Paragraph(inline) | Block::Heading(_, inline) => {
            enrich_inline(inline, cwd, roots, cache, now, budget);
        }
        Block::Quote(_, inner) | Block::Footnote(_, inner) => {
            for b in inner {
                enrich_block(b, cwd, roots, cache, now, budget);
            }
        }
        Block::List(_, items) => {
            for item in items {
                for b in &mut item.blocks {
                    enrich_block(b, cwd, roots, cache, now, budget);
                }
            }
        }
        Block::Table(_, rows, _) => {
            for row in rows {
                for cell in row {
                    enrich_inline(cell, cwd, roots, cache, now, budget);
                }
            }
        }
        Block::Details {
            summary, blocks, ..
        } => {
            enrich_inline(summary, cwd, roots, cache, now, budget);
            for b in blocks {
                enrich_block(b, cwd, roots, cache, now, budget);
            }
        }
        Block::Code { .. } | Block::Math(..) | Block::Rule(_) => {}
    }
}

/// 对单个 `Inline` 的既有链接、行内代码与普通正文执行单遍 O(N) 本地路径识别与样式注记。
fn enrich_inline(
    inline: &mut Inline,
    cwd: &Path,
    roots: &[PathBuf],
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) {
    // 1. 归一化已有的 Markdown 显式本地文件链接（如 `[notes.md](file:///.../notes.md#L10-L20)`）
    for link in &mut inline.links {
        if let Some((resolved, line)) =
            resolve_explicit_link_target(link, cwd, roots, cache, now, budget)
        {
            *link = encode_local_path_url(&resolved, line);
        }
    }

    if inline.text.is_empty() || inline.runs.is_empty() {
        return;
    }
    // 普通无斜杠且无行内代码的纯文本段落零拷贝直接跳过
    let has_slash = inline.text.as_bytes().iter().any(|&b| b == b'/' || b == b'\\');
    let has_code = inline
        .runs
        .iter()
        .any(|r| r.style.link == 0 && !r.style.has(Style::MATH) && r.style.has(Style::CODE));
    if !has_slash && !has_code {
        return;
    }

    // 2. 逐 run 扫描：行内代码直接整体判别（并支持拾取紧邻括号行号），普通正文仅含斜杠时切分候选词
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
            if let Some((resolved, mut line, is_file)) =
                resolve_candidate_path(slice.trim(), true, cwd, roots, cache, now, budget)
            {
                if is_file && line.is_none() {
                    line = peek_trailing_line_hint(&text[end..]);
                }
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
                roots,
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

/// 在包含斜杠的普通正文片段中执行 O(N) 切词，仅对真实存在的本地文件或显式绝对目录拆出等宽链接 run。
#[allow(clippy::too_many_arguments)]
fn enrich_plain_slice(
    slice: &str,
    base_offset: usize,
    base_style: Style,
    cwd: &Path,
    roots: &[PathBuf],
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

        // 3. 命中真实本地文件或显式绝对目录时切分出等宽链接样式段
        if let Some((resolved, line, _)) =
            resolve_candidate_path(cand, false, cwd, roots, cache, now, budget)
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
    roots: &[PathBuf],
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
        let stripped = raw_path.strip_prefix("localhost").unwrap_or(raw_path);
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

    // 3. 常规无协议相对或绝对本地路径链接
    resolve_candidate_path(trimmed, true, cwd, roots, cache, now, budget)
        .map(|(p, line, _)| (p, line))
}

/// 按词法快筛规则与多根目录探测缓存校验候选词是否指向磁盘上真实存在的本地文件或显式绝对目录。
///
/// 参数:
/// - `raw`: 候选路径文本（可含 `:line` / `#Lline`）
/// - `allow_bare_filename`: 是否允许无斜杠单段文件名（行内代码允许，普通正文禁止）
/// - `cwd`: 当前工作区根目录
/// - `roots`: 有序上下文根目录列表（含 `cwd`、消息提及绝对目录与其余已登记工作区）
/// - `cache`: 探测缓存
/// - `now`: 当前单调时间
/// - `budget`: 本次排版剩余探测配额
///
/// 返回:
/// - 命中时返回 `(绝对路径, 可选 1-based 行号, 是否为文件)`
#[allow(clippy::too_many_arguments)]
fn resolve_candidate_path(
    raw: &str,
    allow_bare_filename: bool,
    cwd: &Path,
    roots: &[PathBuf],
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) -> Option<(PathBuf, Option<usize>, bool)> {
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

    // 2. 显式绝对 / 家目录 / Windows 盘符路径：支持打开文件与真实目录（如 `D:\Code\Systemui-mp1120`）
    if let Some(abs) = resolve_explicit_abs_path(path_part) {
        if !unix_root_top_segment_allowed(path_part, cache, now) {
            return None;
        }
        return match cache.probe(&abs, now, budget) {
            ProbeKind::File => Some((abs, line, true)),
            ProbeKind::Dir => Some((abs, None, false)),
            ProbeKind::Missing => None,
        };
    }

    // 3. 含路径分隔符的相对路径：按优先级依次探测 cwd、本条消息提及的绝对目录与其余已登记工作区
    if path_part.contains('/') || path_part.contains('\\') {
        if path_part.starts_with('/') {
            return None;
        }
        if let Some(found) = probe_relative_across_roots(path_part, roots, cache, now, budget) {
            return Some((found, line, true));
        }
        // 兼容 patch / git diff 中的 `a/...`、`b/...` 前缀相对路径
        if let Some(stripped) = path_part
            .strip_prefix("a/")
            .or_else(|| path_part.strip_prefix("b/"))
            .filter(|s| s.contains('/') || s.contains('\\'))
            && let Some(found) = probe_relative_across_roots(stripped, roots, cache, now, budget)
        {
            return Some((found, line, true));
        }
        return None;
    }

    // 4. 无斜杠单段行内代码文件名（如 `1209-MOJITOX-11925-v2.patch`）：通过工作区顶层内存集零 syscall 快判
    if allow_bare_filename && looks_like_bare_filename(path_part) {
        if !cache.has_top_level_entry(cwd, path_part, now) {
            return None;
        }
        let resolved = cwd.join(path_part);
        if cache.probe(&resolved, now, budget) == ProbeKind::File {
            return Some((resolved, line, true));
        }
    }
    None
}

/// 沿有序上下文根目录表依次探测多段相对路径是否存在对应本地文件（先经顶层内存集零 stat 过滤）。
fn probe_relative_across_roots(
    rel: &str,
    roots: &[PathBuf],
    cache: &mut PathProbeCache,
    now: Instant,
    budget: &mut usize,
) -> Option<PathBuf> {
    let first_seg = relative_first_segment(rel);
    for (idx, root) in roots.iter().enumerate() {
        match first_seg {
            Some(seg) => {
                // 仅当该根目录顶层确实存在首段目录/文件时才触发单次磁盘 metadata，彻底屏蔽 read/write、PC/移动端等伪路径
                if !cache.has_top_level_entry(root, seg, now) {
                    continue;
                }
            }
            None => {
                // `../` 相对路径仅限当前工作区 cwd，避免跨多个无关工作区盲目向上探测
                if idx > 0 {
                    break;
                }
            }
        }
        let candidate = root.join(rel);
        if cache.probe(&candidate, now, budget) == ProbeKind::File {
            return Some(candidate);
        }
    }
    None
}

/// 在 Unix 平台上用 `/` 顶层目录内存集零 `metadata` 拦截不存在根段（如 `/v1/responses`、`/nonexistent/...`）。
///
/// 参数:
/// - `path_part`: 已剥离行号的绝对路径文本
/// - `cache`: 路径探测缓存
/// - `now`: 当前单调时间戳
///
/// 返回:
/// - 非 Unix `/` 路径或首段命中 `/` 顶层条目时返回 `true`
fn unix_root_top_segment_allowed(path_part: &str, cache: &mut PathProbeCache, now: Instant) -> bool {
    if cfg!(windows) || !path_part.starts_with('/') {
        return true;
    }
    let Some(first_seg) = path_part.trim_start_matches('/').split('/').next() else {
        return false;
    };
    !first_seg.is_empty() && cache.has_top_level_entry(Path::new("/"), first_seg, now)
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
