//! 【Winc Agent】【高速头尾截取多后端会话发现】
//! 解决 `sai_core::JsonlSessionStore::list(None)` 全量读入并反序列化每个历史 `.jsonl` 文件导致的磁盘与 CPU 风暴：
//! 1. 先按目录遍历收集 `.jsonl` 路径与修改时间，倒序截断到 `limit` 条后再打开文件；
//! 2. 单个内置会话仅读取首行 `SessionHeader`、前若干行首条真实用户提问及尾部 16 KiB 的 `/rename` `SessionInfo` 记录，
//!    并限制单行最大字节预算，彻底跳过中间数 MB 工具输出与内嵌图片；
//! 3. 与 AGY / Codex / Claude 外部会话目录一并汇合并按更新时间倒序返回，供后台线程非阻塞投递给 GUI。

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sai_core::acp::SessionSummary;
use sai_core::kernel::agent::runtime_context::is_internal_context_message;
use sai_core::kernel::ai::{ContentBlock, LlmMessage};
use sai_core::kernel::session::{SessionEntry, SessionEntryKind, SessionHeader};
use sai_core::paths;
use sai_core::{DiscoveryRoots, discover_sessions_from_roots};

use crate::backend_id::{format_system_time_rfc3339, sort_sessions_newest_first};

/// 内置 JSONL 会话文件头部最多扫描的非空行数（跳过前置系统快照后定位首条真实用户提问）。
const MAX_BUILTIN_HEADER_LINES: usize = 32;
/// 单行读取字节硬上限（超过此值的超大工具结果/Base64 图片行直接跳过，防止大内存分配）。
const MAX_SINGLE_LINE_BYTES: usize = 64 * 1024;
/// 尾部向前读取的最大字节数，用于低成本捕获 `/rename` 写入的最新 `session_info` 标题。
const TAIL_SCAN_BYTES: u64 = 16 * 1024;
/// 会话标题最大展示字符数（与 `SessionTree::derived_title` 保持一致）。
const MAX_BUILTIN_TITLE_CHARS: usize = 48;

/// 高速发现本机全部后端的历史会话（内置会话走头尾截断扫描，外部后端复用只读扫描器）。
///
/// 参数:
/// - `builtin_sessions_override`: 可选便携版内置会话目录（为空时使用默认 `kernel_sessions_dir`）
/// - `max_per_backend`: 每个后端最多返回的会话条数
///
/// 返回:
/// - 跨后端汇总并按更新时间倒序排列的会话摘要列表
pub fn discover_all_backend_sessions_fast(
    builtin_sessions_override: Option<&Path>,
    max_per_backend: usize,
) -> Vec<SessionSummary> {
    let limit = max_per_backend.max(1);
    let mut all = Vec::new();

    // 1. 高速扫描内置内核会话目录（优先使用便携版重定向目录，兼容默认全局目录去重）
    let mut builtin_dirs: Vec<PathBuf> = Vec::with_capacity(2);
    if let Some(dir) = builtin_sessions_override {
        builtin_dirs.push(dir.to_path_buf());
    }
    let default_builtin = paths::kernel_sessions_dir();
    if !builtin_dirs.iter().any(|d| d == &default_builtin) {
        builtin_dirs.push(default_builtin);
    }
    let mut seen_builtin = HashSet::new();
    for dir in builtin_dirs {
        for item in scan_builtin_sessions_fast(&dir, limit) {
            if seen_builtin.insert(item.session_id.clone()) {
                all.push(item);
            }
        }
    }

    // 2. 扫描 AGY / Codex / Claude 外部会话目录（跳过 sai_core 内置全量慢扫描）
    let mut ext_roots = DiscoveryRoots::system_default();
    ext_roots.builtin_sessions = None;
    all.extend(discover_sessions_from_roots(&ext_roots, limit));

    // 3. 跨后端统一按最近更新时间倒序排序
    sort_sessions_newest_first(&mut all);
    all
}

/// 按修改时间预排序并仅读头尾扫描内置内核 JSONL 会话目录。
///
/// 参数:
/// - `root`: 内置会话根目录（如 `~/.config/sai-agent/sessions`）
/// - `limit`: 最多返回的最近会话条数
///
/// 返回:
/// - 按最近修改时间倒序排列的 `backend = "builtin"` 会话摘要列表
pub fn scan_builtin_sessions_fast(root: &Path, limit: usize) -> Vec<SessionSummary> {
    if !root.is_dir() {
        return Vec::new();
    }
    let Ok(top) = std::fs::read_dir(root) else {
        return Vec::new();
    };

    // 1. 仅读取子目录中的 `.jsonl` 路径与 mtime，不打开任何文件内容
    let mut candidates: Vec<(SystemTime, PathBuf)> = Vec::new();
    for bucket in top.filter_map(Result::ok) {
        let dir = bucket.path();
        if !dir.is_dir() {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.filter_map(Result::ok) {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                continue;
            }
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            candidates.push((mtime, path));
        }
    }

    // 2. 按 mtime 倒序截断后再逐个读取头尾元数据，避免解析无关历史文件
    candidates.sort_by_key(|(mtime, _)| Reverse(*mtime));
    let mut out = Vec::with_capacity(limit.min(candidates.len()));
    let mut seen_ids = HashSet::new();
    for (mtime, path) in candidates.into_iter().take(limit.saturating_mul(2)) {
        if out.len() >= limit {
            break;
        }
        if let Some(summary) = parse_builtin_session_summary(&path, mtime)
            && seen_ids.insert(summary.session_id.clone())
        {
            out.push(summary);
        }
    }
    out
}

/// 仅读取单个内置 JSONL 会话的头部与尾部窗口提取摘要，跳过中间全部工具输出与长消息。
fn parse_builtin_session_summary(path: &Path, mtime: SystemTime) -> Option<SessionSummary> {
    let mut file = File::open(path).ok()?;
    let file_len = file.metadata().ok().map_or(0, |m| m.len());
    let mut reader = BufReader::with_capacity(8 * 1024, &mut file);

    // 1. 读取首个非空行解析 SessionHeader（包含 session_id 与 cwd）
    let header_line = read_next_non_empty_bounded(&mut reader, MAX_SINGLE_LINE_BYTES)?;
    let header: SessionHeader = serde_json::from_str(&header_line).ok()?;
    if header.record_type != "session" || header.id.trim().is_empty() {
        return None;
    }

    // 2. 顺序扫描文件头部最多 MAX_BUILTIN_HEADER_LINES 行，提取显式标题或首条真实用户提问
    let mut explicit_title: Option<String> = None;
    let mut first_user_title: Option<String> = None;
    for _ in 0..MAX_BUILTIN_HEADER_LINES {
        let Some(line) = read_next_non_empty_bounded(&mut reader, MAX_SINGLE_LINE_BYTES) else {
            break;
        };
        if line.is_empty() {
            continue;
        }
        if line.contains("\"session_info\"")
            && let Ok(entry) = serde_json::from_str::<SessionEntry>(&line)
            && let SessionEntryKind::SessionInfo { title, .. } = entry.kind
            && !title.trim().is_empty()
        {
            explicit_title = Some(title.trim().to_owned());
            continue;
        }
        if first_user_title.is_none()
            && line.contains("\"user\"")
            && let Ok(entry) = serde_json::from_str::<SessionEntry>(&line)
            && let SessionEntryKind::Message {
                message: LlmMessage::User { content, .. },
            } = entry.kind
            && let Some(t) = extract_first_user_title(&content)
        {
            first_user_title = Some(t);
            if file_len <= TAIL_SCAN_BYTES {
                // 小文件继续读完可能紧跟在后的 session_info；大文件改由尾部窗口精确抓取
                continue;
            }
            break;
        }
    }

    // 3. 若文件较大，直接跳到末尾 16 KiB 窗口捕获最近一次 `/rename` 写入的 `session_info`
    if file_len > TAIL_SCAN_BYTES
        && let Some(tail_title) = scan_tail_session_info_title(reader.into_inner(), file_len)
    {
        explicit_title = Some(tail_title);
    }

    let title = explicit_title.or(first_user_title).unwrap_or_default();
    let updated_at = format_system_time_rfc3339(mtime);
    Some(SessionSummary {
        session_id: header.id,
        cwd: header.cwd,
        title,
        updated_at,
        backend: "builtin".to_owned(),
        parent_session_id: header.parent_session,
    })
}

/// 读取下一条非空行并严格限制单行内存占用；超长行返回空串以跳过并继续推进到下一换行。
fn read_next_non_empty_bounded<R: BufRead>(reader: &mut R, max_bytes: usize) -> Option<String> {
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    loop {
        buf.clear();
        let mut read_any = false;
        let mut truncated = false;
        loop {
            let chunk = reader.fill_buf().ok()?;
            if chunk.is_empty() {
                if !read_any {
                    return None;
                }
                break;
            }
            if let Some(nl) = chunk.iter().position(|&b| b == b'\n') {
                let take_len = nl + 1;
                if !truncated && buf.len() + nl <= max_bytes {
                    buf.extend_from_slice(&chunk[..nl]);
                } else {
                    truncated = true;
                }
                reader.consume(take_len);
                break;
            }
            let n = chunk.len();
            if !truncated && buf.len() + n <= max_bytes {
                buf.extend_from_slice(chunk);
            } else {
                truncated = true;
            }
            read_any = true;
            reader.consume(n);
        }
        if truncated {
            return Some(String::new());
        }
        let s = String::from_utf8_lossy(&buf);
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
}

/// 从大文件末尾 16 KiB 窗口逆序扫描最近一条 `session_info` 标题记录。
fn scan_tail_session_info_title(file: &mut File, file_len: u64) -> Option<String> {
    let start = file_len.saturating_sub(TAIL_SCAN_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut raw = Vec::with_capacity((file_len - start) as usize);
    file.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw);
    for line in text.lines().rev() {
        let trimmed = line.trim();
        if !trimmed.contains("\"session_info\"") {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<SessionEntry>(trimmed)
            && let SessionEntryKind::SessionInfo { title, .. } = entry.kind
            && !title.trim().is_empty()
        {
            return Some(title.trim().to_owned());
        }
    }
    None
}

/// 从用户消息内容块提取首条非内部上下文的紧凑单行标题（与 `SessionTree::derived_title` 一致）。
fn extract_first_user_title(content: &[ContentBlock]) -> Option<String> {
    for block in content {
        if let ContentBlock::Text { text } = block {
            if is_internal_context_message(text) {
                continue;
            }
            let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !line.is_empty() {
                let mut s: String = line.chars().take(MAX_BUILTIN_TITLE_CHARS).collect();
                if line.chars().count() > MAX_BUILTIN_TITLE_CHARS {
                    s.push('…');
                }
                return Some(s);
            }
        }
    }
    None
}
