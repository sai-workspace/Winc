//! 【Winc Agent】【工作区外 `@` 文件过滤与选取引擎】支持用户通过 `@C:\...`、`@D:/...`、
//! `@/...`、`@~/...`、`@../...` 及带空格引号 `@"C:\Program Files\..."` 实时过滤选取工作区外文件：
//! 1. 非外部路径查询 O(1) 短路返回 `None`，对原有工作区补全零开销；
//! 2. 严格单层浅目录缓存（最多 16 目录 / 15 秒 TTL + 负缓存），同目录连续打字零重复触盘；
//! 3. 目录候选支持 Tab / Enter / 点击逐级钻入，最终选中文件后自动补齐闭合引号与空格并登记原子令牌。

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use winc_agent::completion::{CompletionItem, CompletionKind, CompletionMenu};
use winc_agent::{ExternalDirEntry, ExternalDirScanResult, scan_external_dir_shallow};

/// 外部目录浅缓存容量上限（LRU 淘汰，严格控制内存占用）。
const MAX_CACHED_EXTERNAL_DIRS: usize = 16;
/// 外部目录单层缓存有效期（含不存在目录的负缓存，防止输入无效路径时每键触盘）。
const EXTERNAL_DIR_CACHE_TTL: Duration = Duration::from_secs(15);
/// 单次补全菜单最多返回的外部候选条数。
const MAX_EXTERNAL_RESULTS: usize = 40;

/// 外部文件候选徽标（供补全浮窗识别标题为「外部文件」）。
pub(crate) const EXTERNAL_FILE_BADGE: &str = "[外部]";
/// 外部目录候选徽标（供补全浮窗渲染文件夹图标，且采纳时保持钻入不收起浮窗）。
pub(crate) const EXTERNAL_DIR_BADGE: &str = "[外部目录]";

/// 解析后的工作区外 `@` 路径查询上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExternalPathQuery {
    /// 输入框中需要替换的字节起始偏移（含 `@`）
    pub(crate) replace_start: usize,
    /// 用于缓存查表的规范化目录键
    pub(crate) dir_key: String,
    /// 磁盘上要单层枚举的目标目录路径
    pub(crate) dir_path: PathBuf,
    /// 回填输入框时保留的用户风格目录前缀（如 `C:\Users\`、`~/`、`../sai/`）
    pub(crate) display_prefix: String,
    /// 当前目录下待模糊过滤的名称前缀/子串
    pub(crate) filter: String,
    /// 路径分隔符风格（保留用户输入的 `\` 或 `/`）
    pub(crate) sep: char,
    /// 当前触发片段是否以 `@"` 引号开启（支持含空格的外部目录与文件名）
    pub(crate) quoted: bool,
}

/// 异步触发后台单层目录扫描所需的参数载荷。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExternalDirScanRequest {
    pub(crate) dir_key: String,
    pub(crate) dir_path: PathBuf,
    pub(crate) generation: u64,
}

struct CachedExternalDir {
    dir_key: String,
    entries: Vec<ExternalDirEntry>,
    truncated: bool,
    fetched_at: Instant,
}

/// 工作区外单层目录补全缓存（LRU + TTL + 在途防重入代际追踪）。
#[derive(Default)]
pub(crate) struct ExternalPathCompletionCache {
    dirs: Vec<CachedExternalDir>,
    generation: u64,
    in_flight: Option<(String, u64)>,
}

impl ExternalPathCompletionCache {
    /// 尝试按当前光标前文本非阻塞构建工作区外文件补全菜单。
    ///
    /// 参数:
    /// - `cwd`: 当前 Agent 工作区目录（用于解析 `@../...` 相对路径）
    /// - `text_before_cursor`: 光标前的输入框切片
    ///
    /// 返回:
    /// - 非外部路径返回 `None`（交由原有工作区补全处理）；
    /// - 命中外部路径时返回 `Some((菜单快照, 可选后台单层扫描请求))`
    pub(crate) fn build_menu_nonblocking(
        &mut self,
        cwd: &str,
        text_before_cursor: &str,
    ) -> Option<(Option<CompletionMenu>, Option<ExternalDirScanRequest>)> {
        let query = detect_external_at_trigger(text_before_cursor, cwd)?;

        // 1. 查表命中时刷新 LRU 位置，新鲜缓存零触盘直接过滤；过期缓存先返旧值并异步静默刷新
        let cached_idx = self.dirs.iter().position(|c| c.dir_key == query.dir_key);
        let (stale_or_missing, cached_entries, truncated) = if let Some(idx) = cached_idx {
            let entry = self.dirs.remove(idx);
            let stale = entry.fetched_at.elapsed() >= EXTERNAL_DIR_CACHE_TTL;
            let items = entry.entries.clone();
            let trunc = entry.truncated;
            self.dirs.push(entry);
            (stale, Some(items), trunc)
        } else {
            (true, None, false)
        };

        let mut scan_req = None;
        if stale_or_missing {
            let already_scanning = self
                .in_flight
                .as_ref()
                .is_some_and(|(k, _)| k == &query.dir_key);
            if !already_scanning {
                self.generation = self.generation.wrapping_add(1).max(1);
                let generation = self.generation;
                self.in_flight = Some((query.dir_key.clone(), generation));
                scan_req = Some(ExternalDirScanRequest {
                    dir_key: query.dir_key.clone(),
                    dir_path: query.dir_path.clone(),
                    generation,
                });
            }
        }

        let Some(entries) = cached_entries else {
            // 首次冷查无缓存：返回加载态占位，待后台 ~2ms 单层扫描回传后即时弹出
            let menu = Some(CompletionMenu {
                kind: CompletionKind::File,
                replace_start: query.replace_start,
                items: Vec::new(),
                loading: true,
            });
            return Some((menu, scan_req));
        };

        let items = build_external_file_items(&query, &entries, truncated);
        let menu = (!items.is_empty()).then_some(CompletionMenu {
            kind: CompletionKind::File,
            replace_start: query.replace_start,
            items,
            loading: false,
        });
        Some((menu, scan_req))
    }

    /// 同步执行一次外部目录浅扫描并写入缓存（仅用于无 `AgentHost` 的离线单测环境）。
    pub(crate) fn scan_sync_and_store(&mut self, req: &ExternalDirScanRequest) {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let (entries, truncated) = scan_external_dir_shallow(&req.dir_path, &cancel);
        let _ = self.apply_scan_result(ExternalDirScanResult {
            dir_key: req.dir_key.clone(),
            generation: req.generation,
            entries,
            truncated,
        });
    }

    /// 写入后台异步单层目录扫描结果（校验代际号，淘汰最久未用缓存项）。
    ///
    /// 参数:
    /// - `res`: 后台回传的单层目录扫描快照
    ///
    /// 返回:
    /// - 结果被采纳并更新了缓存时返回 `true`，被旧代际丢弃时返回 `false`
    pub(crate) fn apply_scan_result(&mut self, res: ExternalDirScanResult) -> bool {
        let is_current = self
            .in_flight
            .as_ref()
            .is_some_and(|(k, g)| k == &res.dir_key && *g == res.generation);
        if is_current {
            self.in_flight = None;
        } else if res.generation < self.generation {
            // 仅当扫描代际落后于最新请求且目标键已不同，直接丢弃迟到结果
            return false;
        }

        if let Some(pos) = self.dirs.iter().position(|c| c.dir_key == res.dir_key) {
            self.dirs.remove(pos);
        } else if self.dirs.len() >= MAX_CACHED_EXTERNAL_DIRS {
            self.dirs.remove(0);
        }
        self.dirs.push(CachedExternalDir {
            dir_key: res.dir_key,
            entries: res.entries,
            truncated: res.truncated,
            fetched_at: Instant::now(),
        });
        true
    }

    /// 判断当前缓存池中已缓存的外部目录数量（供测试校验 LRU 容量上限）。
    #[cfg(test)]
    pub(crate) fn cached_dir_count(&self) -> usize {
        self.dirs.len()
    }
}

/// 判断给定补全项是否属于外部路径补全项（用于浮窗展示「外部文件」标题）。
pub(crate) fn is_external_completion_menu(menu: &CompletionMenu) -> bool {
    menu.kind == CompletionKind::File
        && menu
            .items
            .first()
            .and_then(|it| it.badge)
            .is_some_and(|b| b == EXTERNAL_FILE_BADGE || b == EXTERNAL_DIR_BADGE)
}

/// 判断给定补全项是否属于需继续钻入子目录的外部目录项（不追加空格、不关闭补全菜单）。
pub(crate) fn is_directory_completion_item(item: &CompletionItem) -> bool {
    item.badge == Some(EXTERNAL_DIR_BADGE)
}

/// 解析光标前的文本是否命中工作区外 `@` 路径补全（覆盖盘符、UNC、Unix 根、`~/`、`../` 与带空格引号 `@"..."`）。
///
/// 参数:
/// - `text_before_cursor`: 光标前的输入框切片
/// - `cwd`: 当前 Agent 工作区目录
///
/// 返回:
/// - 命中工作区外路径触发时返回 `Some(ExternalPathQuery)`，常规工作区查询返回 `None`
pub(crate) fn detect_external_at_trigger(
    text_before_cursor: &str,
    cwd: &str,
) -> Option<ExternalPathQuery> {
    let (replace_start, raw_query, quoted) = extract_at_token_before_cursor(text_before_cursor)?;
    if raw_query.is_empty() {
        return None;
    }

    // 1. Windows 盘符路径（`C:\...`、`D:/...`，或盘符根 `C:`）
    if let Some(q) = parse_windows_drive_query(replace_start, raw_query, quoted) {
        return Some(q);
    }
    // 2. Windows UNC 网络共享路径（仅在 `\\server\share\` 完整输入后才触发，避免枚举网络邻居卡顿）
    if let Some(q) = parse_unc_query(replace_start, raw_query, quoted) {
        return Some(q);
    }
    // 3. Unix 绝对路径（`/...`）
    if raw_query.starts_with('/') {
        let last_sep = raw_query.rfind('/').unwrap_or(0);
        let dir_part = &raw_query[..=last_sep];
        let filter = &raw_query[last_sep + 1..];
        let dir_path = PathBuf::from(dir_part);
        return Some(ExternalPathQuery {
            replace_start,
            dir_key: normalize_dir_key(&dir_path),
            dir_path,
            display_prefix: dir_part.to_owned(),
            filter: filter.to_owned(),
            sep: '/',
            quoted,
        });
    }
    // 4. 用户主目录路径（`~`、`~/...`、`~\...`）
    if raw_query == "~" || raw_query.starts_with("~/") || raw_query.starts_with("~\\") {
        return parse_home_query(replace_start, raw_query, quoted);
    }
    // 5. 父级相对路径（`..`、`../...`、`..\...`）
    if raw_query == ".." || raw_query.starts_with("../") || raw_query.starts_with("..\\") {
        return parse_parent_relative_query(replace_start, raw_query, quoted, cwd);
    }

    None
}

/// 提取光标前紧邻的 `@...` 或未闭合 `@"...` 令牌（无引号时以空白分隔，有引号时允许路径内含空格）。
fn extract_at_token_before_cursor(before: &str) -> Option<(usize, &str, bool)> {
    // 1. 优先识别未闭合的带空格引号路径 `@"C:\Program Files\...`
    if let Some(pos) = before.rfind("@\"") {
        let valid_boundary = pos == 0
            || before[..pos]
                .chars()
                .next_back()
                .is_some_and(char::is_whitespace);
        let tail = &before[pos + 2..];
        if valid_boundary && !tail.contains(['"', '\n', '\r']) {
            return Some((pos, tail, true));
        }
    }

    // 2. 常规无空白 `@token`
    let token_start = before
        .rfind(char::is_whitespace)
        .map_or(0, |idx| idx + before[idx..].chars().next().map_or(1, char::len_utf8));
    let token = &before[token_start..];
    let query = token.strip_prefix('@')?;
    if query.starts_with('"') {
        // 已闭合的 `@"..."` 不再重新触发补全
        return None;
    }
    Some((token_start, query, false))
}

fn parse_windows_drive_query(
    replace_start: usize,
    raw_query: &str,
    quoted: bool,
) -> Option<ExternalPathQuery> {
    let bytes = raw_query.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    if bytes.len() == 2 {
        // 仅在 Windows 或大写盘符（如 `@C:`）时将其视为盘符根，避免误触单字母文件行号 `@a:`
        if !cfg!(windows) && !bytes[0].is_ascii_uppercase() {
            return None;
        }
        let root = format!("{}:\\", bytes[0] as char);
        let dir_path = PathBuf::from(&root);
        return Some(ExternalPathQuery {
            replace_start,
            dir_key: normalize_dir_key(&dir_path),
            dir_path,
            display_prefix: root,
            filter: String::new(),
            sep: '\\',
            quoted,
        });
    }
    if !matches!(bytes[2], b'\\' | b'/') {
        return None;
    }

    let sep = if raw_query.contains('/') && !raw_query.contains('\\') {
        '/'
    } else {
        '\\'
    };
    let last_sep = raw_query.rfind(['\\', '/']).unwrap_or(2);
    let dir_part = &raw_query[..=last_sep];
    let filter = &raw_query[last_sep + 1..];
    let dir_path = PathBuf::from(dir_part);
    Some(ExternalPathQuery {
        replace_start,
        dir_key: normalize_dir_key(&dir_path),
        dir_path,
        display_prefix: dir_part.to_owned(),
        filter: filter.to_owned(),
        sep,
        quoted,
    })
}

fn parse_unc_query(
    replace_start: usize,
    raw_query: &str,
    quoted: bool,
) -> Option<ExternalPathQuery> {
    let rest = raw_query.strip_prefix("\\\\")?;
    let mut segs = rest.split('\\');
    let server = segs.next().unwrap_or("");
    let share = segs.next().unwrap_or("");
    // 必须至少输入到 `\\server\share\`（存在第 3 段哪怕为空），绝不在 `\\` 或 `\\server\` 阶段发网络枚举
    if server.is_empty() || share.is_empty() || segs.next().is_none() {
        return None;
    }
    let last_sep = raw_query.rfind('\\')?;
    let dir_part = &raw_query[..=last_sep];
    let filter = &raw_query[last_sep + 1..];
    let dir_path = PathBuf::from(dir_part);
    Some(ExternalPathQuery {
        replace_start,
        dir_key: normalize_dir_key(&dir_path),
        dir_path,
        display_prefix: dir_part.to_owned(),
        filter: filter.to_owned(),
        sep: '\\',
        quoted,
    })
}

fn parse_home_query(
    replace_start: usize,
    raw_query: &str,
    quoted: bool,
) -> Option<ExternalPathQuery> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)?;
    let sep = if raw_query.starts_with("~\\") {
        '\\'
    } else if raw_query.starts_with("~/") {
        '/'
    } else {
        std::path::MAIN_SEPARATOR
    };
    if raw_query == "~" {
        let display_prefix = format!("~{sep}");
        return Some(ExternalPathQuery {
            replace_start,
            dir_key: normalize_dir_key(&home),
            dir_path: home,
            display_prefix,
            filter: String::new(),
            sep,
            quoted,
        });
    }
    let after_home = &raw_query[2..];
    let (dir_path, display_prefix, filter) = if let Some(pos) = after_home.rfind(['/', '\\']) {
        let sub = &after_home[..pos];
        let mut p = home;
        for comp in sub.split(['/', '\\']).filter(|s| !s.is_empty()) {
            p.push(comp);
        }
        (
            p,
            format!("~{sep}{}{sep}", &after_home[..pos]),
            after_home[pos + 1..].to_owned(),
        )
    } else {
        (home, format!("~{sep}"), after_home.to_owned())
    };
    Some(ExternalPathQuery {
        replace_start,
        dir_key: normalize_dir_key(&dir_path),
        dir_path,
        display_prefix,
        filter,
        sep,
        quoted,
    })
}

fn parse_parent_relative_query(
    replace_start: usize,
    raw_query: &str,
    quoted: bool,
    cwd: &str,
) -> Option<ExternalPathQuery> {
    if cwd.trim().is_empty() {
        return None;
    }
    let sep = if raw_query.contains('\\') && !raw_query.contains('/') {
        '\\'
    } else if raw_query.contains('/') {
        '/'
    } else {
        std::path::MAIN_SEPARATOR
    };
    let (rel_dir, display_prefix, filter) = if raw_query == ".." {
        ("..", format!("..{sep}"), String::new())
    } else {
        let last_sep = raw_query.rfind(['/', '\\'])?;
        let dir_part = &raw_query[..=last_sep];
        (
            dir_part,
            dir_part.to_owned(),
            raw_query[last_sep + 1..].to_owned(),
        )
    };
    let dir_path = lexical_resolve_relative(Path::new(cwd), rel_dir);
    Some(ExternalPathQuery {
        replace_start,
        dir_key: normalize_dir_key(&dir_path),
        dir_path,
        display_prefix,
        filter,
        sep,
        quoted,
    })
}

/// 纯词法解析相对路径（不触发 `fs::canonicalize` 磁盘系统调用），确保 `../` 规范落到父目录。
fn lexical_resolve_relative(base: &Path, rel: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in base.components() {
        apply_path_component(&mut out, comp);
    }
    for seg in rel.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                let _ = out.pop();
            }
            normal => out.push(normal),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(std::path::MAIN_SEPARATOR.to_string())
    } else {
        out
    }
}

fn apply_path_component(out: &mut PathBuf, comp: Component<'_>) {
    match comp {
        Component::CurDir => {}
        Component::ParentDir => {
            let _ = out.pop();
        }
        other => out.push(other.as_os_str()),
    }
}

fn normalize_dir_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if cfg!(windows) {
        let unified = raw.replace('/', "\\").to_ascii_lowercase();
        if unified.len() > 3 && !unified.starts_with("\\\\") {
            unified.trim_end_matches('\\').to_owned()
        } else {
            unified
        }
    } else if raw.len() > 1 {
        raw.trim_end_matches('/').to_owned()
    } else {
        raw.into_owned()
    }
}

/// 在内存中对单层目录条目执行快速模糊打分并构造 `CompletionItem` 列表。
fn build_external_file_items(
    query: &ExternalPathQuery,
    entries: &[ExternalDirEntry],
    truncated: bool,
) -> Vec<CompletionItem> {
    let filter_l = query.filter.trim().to_ascii_lowercase();
    let explicit_dot = filter_l.starts_with('.');

    let mut scored: Vec<(i32, usize, &ExternalDirEntry)> = Vec::new();
    for (orig_idx, entry) in entries.iter().enumerate() {
        let Some(score) = score_external_entry(entry, &filter_l, explicit_dot, orig_idx) else {
            continue;
        };
        scored.push((score, orig_idx, entry));
    }

    if !filter_l.is_empty() {
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.2.is_dir.cmp(&a.2.is_dir))
                .then_with(|| a.2.name.len().cmp(&b.2.name.len()))
                .then_with(|| a.1.cmp(&b.1))
        });
    }

    let parent_desc = format_parent_desc(&query.display_prefix, truncated);
    scored
        .into_iter()
        .take(MAX_EXTERNAL_RESULTS)
        .map(|(_, _, entry)| {
            if entry.is_dir {
                let full = format!("{}{}{}", query.display_prefix, entry.name, query.sep);
                let needs_quote = query.quoted || full.contains(char::is_whitespace);
                let insert_text = if needs_quote {
                    format!("@\"{full}")
                } else {
                    format!("@{full}")
                };
                CompletionItem {
                    label: format!("@{}{}", entry.name, query.sep),
                    insert_text,
                    description: parent_desc.clone(),
                    badge: Some(EXTERNAL_DIR_BADGE),
                    accent_primary: false,
                    command_name: None,
                }
            } else {
                let full = format!("{}{}", query.display_prefix, entry.name);
                let needs_quote = query.quoted || full.contains(char::is_whitespace);
                let insert_text = if needs_quote {
                    format!("@\"{full}\" ")
                } else {
                    format!("@{full} ")
                };
                CompletionItem {
                    label: format!("@{}", entry.name),
                    insert_text,
                    description: parent_desc.clone(),
                    badge: Some(EXTERNAL_FILE_BADGE),
                    accent_primary: true,
                    command_name: None,
                }
            }
        })
        .collect()
}

fn format_parent_desc(display_prefix: &str, truncated: bool) -> String {
    let clean = if display_prefix.len() > 3
        || (display_prefix.len() > 1 && !display_prefix.ends_with(":\\") && !display_prefix.ends_with(":/"))
    {
        display_prefix.trim_end_matches(['/', '\\'])
    } else {
        display_prefix
    };
    if truncated {
        format!("{clean} (部分)")
    } else {
        clean.to_owned()
    }
}

fn score_external_entry(
    entry: &ExternalDirEntry,
    filter_l: &str,
    explicit_dot: bool,
    orig_idx: usize,
) -> Option<i32> {
    if filter_l.is_empty() {
        return Some(1_000_000 - orig_idx as i32);
    }
    let name_l = entry.name.to_ascii_lowercase();
    let hidden_penalty = if !explicit_dot && (name_l.starts_with('.') || name_l.starts_with('$')) {
        80
    } else {
        0
    };
    if name_l == filter_l {
        return Some(1000 - hidden_penalty);
    }
    if name_l.starts_with(filter_l) {
        return Some(850 - name_l.len() as i32 - hidden_penalty);
    }
    if let Some(pos) = name_l.find(filter_l) {
        return Some(700 - (pos as i32 * 3) - hidden_penalty);
    }
    fuzzy_subsequence(&name_l, filter_l).map(|s| 450 + s - hidden_penalty)
}

fn fuzzy_subsequence(haystack: &str, needle: &str) -> Option<i32> {
    let mut h_chars = haystack.chars().enumerate().peekable();
    let mut score = 0i32;
    let mut prev_match: Option<usize> = None;
    let mut prev_char = '/';

    for nc in needle.chars() {
        let mut matched = None;
        for (idx, hc) in h_chars.by_ref() {
            if hc == nc {
                matched = Some((idx, prev_char));
                prev_char = hc;
                break;
            }
            prev_char = hc;
        }
        let (idx, before) = matched?;
        score += 10;
        if prev_match.is_some_and(|p| idx == p + 1) {
            score += 12;
        }
        if matches!(before, '/' | '\\' | '_' | '-' | '.' | ' ') {
            score += 8;
        }
        prev_match = Some(idx);
    }
    Some(score - (haystack.len() as i32 / 4))
}
