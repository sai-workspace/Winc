//! 【Winc Agent】【网络搜索结果结构化解析与缓存】将内置 `web_search`（`DeepSeek` 及扩展第三方供应商）
//! 与外部 ACP/MCP 搜索工具返回的 JSON 文本解析为结构化结果列表：
//! - 完整兼容 `sai-core` 标准字段（`provider` / `fallback_used` / `query` / `count` / `results`）及常见外部格式；
//! - 支持超 40KB 截断 JSON 的容错流式对象恢复，避免超长结果退化回原始 JSON 文本；
//! - 使用有界真 LRU 线程本地缓存（按 `entry_id + 长度 + 快速采样哈希`），消除 60fps 滚动重绘时的重复 JSON 反序列化。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use super::ToolViewArgs;

/// 解析缓存槽位上限（按最近访问时间戳 LRU 淘汰）。
const MAX_WEB_SEARCH_CACHE: usize = 64;
/// 单条摘要保留的最大字符数（兼顾双行预览截断与内存克制）。
const MAX_SNIPPET_CHARS: usize = 360;

/// 单条结构化网页搜索结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedSearchResult {
    /// 结果页面标题
    pub(super) title: String,
    /// 原始可打开网页链接（`http`/`https`）
    pub(super) url: String,
    /// 来源站点与精简路径展示文案（如 `DeepSeek API Docs · api-docs.deepseek.com/guides/search`）
    pub(super) source_line: String,
    /// 规范化后的发布日期（如 `2026-11-18`）
    pub(super) date: Option<String>,
    /// 优选清洗后的单段摘要正文
    pub(super) snippet: String,
}

/// 单次网络搜索调用的结构化解析快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedWebSearch {
    /// 实际命中的搜索供应商标识（如 `deepseek`）
    pub(super) provider: Option<String>,
    /// 本次检索是否经过供应商自动回退
    pub(super) fallback_used: bool,
    /// 载荷中携带的检索词
    pub(super) query: Option<String>,
    /// 载荷声明或实际解析得到的结果总数
    pub(super) declared_count: usize,
    /// 原始输出是否被字符预算截断
    pub(super) truncated: bool,
    /// 清洗排序后的结构化结果条目
    pub(super) results: Vec<ParsedSearchResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct CacheKey {
    entry_id: u64,
    output_len: usize,
    output_hash: u64,
}

#[derive(Default)]
struct WebSearchCache {
    tick: u64,
    map: HashMap<CacheKey, (u64, Option<Arc<ParsedWebSearch>>)>,
}

impl WebSearchCache {
    fn get(&mut self, key: &CacheKey) -> Option<Option<Arc<ParsedWebSearch>>> {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        let entry = self.map.get_mut(key)?;
        entry.0 = now;
        Some(entry.1.as_ref().map(Arc::clone))
    }

    fn insert(&mut self, key: CacheKey, val: Option<Arc<ParsedWebSearch>>) {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        if let std::collections::hash_map::Entry::Occupied(mut occ) = self.map.entry(key) {
            occ.insert((now, val));
            return;
        }
        if self.map.len() >= MAX_WEB_SEARCH_CACHE
            && let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(&k, _)| k)
        {
            self.map.remove(&oldest);
        }
        self.map.insert(key, (now, val));
    }
}

thread_local! {
    static WEB_SEARCH_CACHE: RefCell<WebSearchCache> = RefCell::new(WebSearchCache::default());
}

/// 【Winc Agent】【搜索解析缓存】按 `(entry_id, output_len, output_hash)` 获取或解析网络搜索 JSON 结果。
///
/// 参数:
/// - `entry_id`: 时间线工具条目唯一标识
/// - `output`: 工具输出原文
///
/// 返回:
/// - 解析为结构化网络搜索结果时返回 `Some(Arc<ParsedWebSearch>)`，纯文本报错或非搜索载荷返回 `None`
pub(super) fn cached_parse_web_search(
    entry_id: u64,
    output: &str,
) -> Option<Arc<ParsedWebSearch>> {
    let trimmed = output.trim();
    if trimmed.is_empty() || (!trimmed.starts_with('{') && !trimmed.starts_with('[')) {
        return None;
    }
    let key = CacheKey {
        entry_id,
        output_len: trimmed.len(),
        output_hash: fast_hash_bytes(trimmed.as_bytes()),
    };
    if let Some(hit) = WEB_SEARCH_CACHE.with(|c| c.borrow_mut().get(&key)) {
        return hit;
    }
    let parsed = parse_web_search_output(trimmed).map(Arc::new);
    WEB_SEARCH_CACHE.with(|c| c.borrow_mut().insert(key, parsed.as_ref().map(Arc::clone)));
    parsed
}

/// 提取面向卡片标题栏的干净检索关键词（剥离冗余 `web_search:` 工具名前缀）。
///
/// 参数:
/// - `args`: 工具渲染参数
/// - `parsed`: 已解析的搜索结果快照（可选）
///
/// 返回:
/// - 精简检索词文本
pub(super) fn extract_search_query(
    args: &ToolViewArgs<'_>,
    parsed: Option<&ParsedWebSearch>,
) -> String {
    if let Some(q) = args
        .raw_input
        .and_then(|v| first_str(v, &["query", "q", "search_query", "keyword"]))
    {
        return collapse_spaces(q);
    }
    if let Some(q) = parsed.and_then(|p| p.query.as_deref()) {
        let cleaned = collapse_spaces(q);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    let raw_title = args.title.trim();
    let stripped = strip_web_search_prefix(raw_title);
    if !stripped.is_empty() {
        return collapse_spaces(stripped);
    }
    args.name.trim().to_owned()
}

/// 从 `raw_input` 提取紧凑中文筛选条件胶囊（域名限制、排除域名、语言、日期范围与正文标志）。
///
/// 参数:
/// - `raw_input`: 工具结构化输入 JSON
///
/// 返回:
/// - 最多 5 条简洁筛选标签文案
pub(super) fn extract_search_filters(raw_input: Option<&Value>) -> Vec<String> {
    let Some(inp) = raw_input else {
        return Vec::new();
    };
    let mut chips = Vec::new();

    if let Some(domains) = str_array(inp, "include_domains")
        && !domains.is_empty()
    {
        chips.push(format!("站内: {}", compact_join(&domains, 2)));
    }
    if let Some(domains) = str_array(inp, "exclude_domains")
        && !domains.is_empty()
    {
        chips.push(format!("排除: {}", compact_join(&domains, 2)));
    }
    if let Some(langs) = str_array(inp, "languages")
        && !langs.is_empty()
    {
        chips.push(format!("语言: {}", compact_join(&langs, 3)));
    }
    let after = first_str(inp, &["after"]);
    let before = first_str(inp, &["before"]);
    match (after, before) {
        (Some(a), Some(b)) => chips.push(format!("时间: {a} ~ {b}")),
        (Some(a), None) => chips.push(format!("晚于: {a}")),
        (None, Some(b)) => chips.push(format!("早于: {b}")),
        (None, None) => {}
    }
    if inp.get("need_content").and_then(Value::as_bool) == Some(true) {
        chips.push("含正文".to_owned());
    }
    chips.truncate(5);
    chips
}

/// 解析完整或因字符上限被截断的网络搜索 JSON 文本。
///
/// 参数:
/// - `raw`: 去除首尾空白后的原始工具输出文本
///
/// 返回:
/// - 结构化搜索结果快照；无法识别为搜索结果 JSON 时返回 `None`
pub(super) fn parse_web_search_output(raw: &str) -> Option<ParsedWebSearch> {
    // 1. 优先尝试完整 JSON 反序列化
    if let Ok(val) = serde_json::from_str::<Value>(raw) {
        return parse_json_value(&val, false);
    }

    // 2. 容错恢复：当输出因 40KB 上限在尾部被截断时，从 `"results"` 数组中逐个回收完整的 JSON 结果对象
    recover_truncated_search_json(raw)
}

/// 从完整反序列化的 `serde_json::Value` 构造 [`ParsedWebSearch`]。
fn parse_json_value(val: &Value, truncated: bool) -> Option<ParsedWebSearch> {
    if let Some(arr) = val.as_array() {
        let results: Vec<ParsedSearchResult> = arr.iter().filter_map(parse_result_item).collect();
        if results.is_empty() && !arr.is_empty() {
            return None;
        }
        return Some(ParsedWebSearch {
            provider: None,
            fallback_used: false,
            query: None,
            declared_count: results.len(),
            truncated,
            results,
        });
    }

    let obj = val.as_object()?;
    if obj.get("ok").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let arr = obj
        .get("results")
        .or_else(|| obj.get("items"))
        .or_else(|| obj.get("organic"))
        .or_else(|| obj.get("data"))
        .and_then(Value::as_array)?;

    let results: Vec<ParsedSearchResult> = arr.iter().filter_map(parse_result_item).collect();
    if results.is_empty() && !arr.is_empty() {
        return None;
    }

    let provider = first_str(val, &["provider", "engine", "source"]).map(ToOwned::to_owned);
    let fallback_used = obj
        .get("fallback_used")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let query = first_str(val, &["query", "q"]).map(ToOwned::to_owned);
    let declared_count = obj
        .get("count")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(results.len())
        .max(results.len());

    Some(ParsedWebSearch {
        provider,
        fallback_used,
        query,
        declared_count,
        truncated,
        results,
    })
}

/// 解析单条搜索命中对象为 [`ParsedSearchResult`]。
fn parse_result_item(item: &Value) -> Option<ParsedSearchResult> {
    let url = first_str(item, &["url", "link", "href"]).unwrap_or("").trim();
    let raw_title = first_str(item, &["title", "name"]).unwrap_or("").trim();
    if url.is_empty() && raw_title.is_empty() {
        return None;
    }

    let host = extract_host(url);
    let title = if !raw_title.is_empty() {
        collapse_spaces(raw_title)
    } else if !host.is_empty() {
        host.clone()
    } else {
        url.to_owned()
    };

    // 1. 来源展示行：兼顾可读站点名与精简网址路径，不重复堆叠相同域名
    let site_name = first_str(item, &["site_name", "site", "source"])
        .map(collapse_spaces)
        .filter(|s| !s.is_empty());
    let compact_url = format_compact_url(url);
    let source_line = match (site_name.as_deref(), compact_url.is_empty()) {
        (Some(site), false)
            if !host.is_empty() && !site.eq_ignore_ascii_case(&host) =>
        {
            format!("{site} · {compact_url}")
        }
        (Some(site), true) => site.to_owned(),
        _ => compact_url,
    };

    // 2. 日期归一化（去除 ISO-8601 时间后缀 `T00:00:00+00:00`）
    let date = first_str(item, &["date", "published_at", "publishedDate", "published"])
        .and_then(normalize_date);

    // 3. 摘要优选：优先展示更整洁的 `summary`，其次 `snippet`/`description`/`excerpt`，最后回退截断正文
    let raw_snippet = first_str(
        item,
        &["summary", "snippet", "description", "excerpt", "text", "content"],
    )
    .unwrap_or("");
    let snippet = clip_chars(&clean_snippet(raw_snippet), MAX_SNIPPET_CHARS);

    Some(ParsedSearchResult {
        title,
        url: url.to_owned(),
        source_line,
        date,
        snippet,
    })
}

/// 当超长 JSON 在尾部被截断时，从 `"results": [` 段内扫描并逐条解析全部完整 JSON 对象。
fn recover_truncated_search_json(raw: &str) -> Option<ParsedWebSearch> {
    let key_pos = raw.find("\"results\"")?;
    let after_key = &raw[key_pos + "\"results\"".len()..];
    let bracket_off = after_key.find('[')?;
    let array_body = &after_key[bracket_off + 1..];

    let mut results = Vec::new();
    let bytes = array_body.as_bytes();
    let mut i = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut obj_start: Option<usize> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => {
                if depth == 0 {
                    obj_start = Some(i);
                }
                depth += 1;
            }
            b'}' => {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0
                        && let Some(start) = obj_start.take()
                        && let Ok(val) = serde_json::from_str::<Value>(&array_body[start..=i])
                        && let Some(parsed) = parse_result_item(&val)
                    {
                        results.push(parsed);
                    }
                }
            }
            b']' if depth == 0 => break,
            _ => {}
        }
        i += 1;
    }

    if results.is_empty() {
        return None;
    }

    let head = &raw[..key_pos];
    let provider = extract_json_string_field(head, "provider");
    let query = extract_json_string_field(head, "query");
    let fallback_used = head.contains("\"fallback_used\": true")
        || head.contains("\"fallback_used\":true");
    let declared_count = extract_json_usize_field(head, "count")
        .unwrap_or(results.len())
        .max(results.len());

    Some(ParsedWebSearch {
        provider,
        fallback_used,
        query,
        declared_count,
        truncated: true,
        results,
    })
}

/// 从截断 JSON 头部片段中安全提取指定字符串字段值。
fn extract_json_string_field(head: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = head.find(&needle)?;
    let rest = &head[pos + needle.len()..];
    let colon = rest.find(':')?;
    let val_rest = rest[colon + 1..].trim_start();
    if !val_rest.starts_with('"') {
        return None;
    }
    let bytes = val_rest.as_bytes();
    let mut i = 1usize;
    let mut esc = false;
    while i < bytes.len() {
        let b = bytes[i];
        if esc {
            esc = false;
        } else if b == b'\\' {
            esc = true;
        } else if b == b'"' {
            return serde_json::from_str::<String>(&val_rest[..=i]).ok();
        }
        i += 1;
    }
    None
}

/// 从截断 JSON 头部片段中安全提取非负整数字段值。
fn extract_json_usize_field(head: &str, key: &str) -> Option<usize> {
    let needle = format!("\"{key}\"");
    let pos = head.find(&needle)?;
    let rest = &head[pos + needle.len()..];
    let colon = rest.find(':')?;
    let digits: String = rest[colon + 1..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<usize>().ok()
}

/// 从 JSON 对象中按优先级顺序读取首个非空字符串值。
fn first_str<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a str> {
    for key in keys {
        if let Some(s) = val.get(*key).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
    }
    None
}

/// 从 JSON 对象读取非空字符串数组字段。
fn str_array(val: &Value, key: &str) -> Option<Vec<String>> {
    let arr = val.get(key)?.as_array()?;
    let items: Vec<String> = arr
        .iter()
        .filter_map(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    (!items.is_empty()).then_some(items)
}

/// 将字符串列表合并为紧凑展示文本，超过 `max_show` 项时追加 `+N`。
fn compact_join(items: &[String], max_show: usize) -> String {
    if items.len() <= max_show {
        return items.join(", ");
    }
    let head = items[..max_show].join(", ");
    format!("{head} +{}", items.len() - max_show)
}

/// 剥离工具标题前部的 `web_search:` / `search_web:` / `websearch:` 前缀。
fn strip_web_search_prefix(raw: &str) -> &str {
    let low = raw.to_ascii_lowercase();
    for prefix in [
        "web_search:",
        "search_web:",
        "websearch:",
        "web_search ",
        "search_web ",
    ] {
        if low.starts_with(prefix) {
            return raw[prefix.len()..].trim();
        }
    }
    raw.trim()
}

/// 从 URL 提取精简域名（去除协议与 `www.` 前缀）。
fn extract_host(url: &str) -> String {
    let no_scheme = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))
        .unwrap_or(url.trim());
    let host = no_scheme.split(['/', '?', '#']).next().unwrap_or("").trim();
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// 将完整 URL 格式化为紧凑可读的 `host/path`（剥离协议、`www.` 与冗长查询参数）。
fn format_compact_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let no_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let no_www = no_scheme.strip_prefix("www.").unwrap_or(no_scheme);
    let no_query = no_www.split(['?', '#']).next().unwrap_or(no_www);
    let clean = no_query.trim_end_matches('/');
    clip_chars(clean, 68)
}

/// 将 ISO-8601 或常见日期字符串规范为紧凑的 `YYYY-MM-DD`。
fn normalize_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    // 1. 截断 `YYYY-MM-DDT...` 或 `YYYY-MM-DD ...` 的时间与时区后缀
    let date_part = s.split(['T', ' ']).next().unwrap_or(s).trim();
    if date_part.is_empty() || date_part.len() > 16 {
        return None;
    }
    Some(date_part.to_owned())
}

/// 清洗搜索摘要中的冗余换行、Markdown 标题井号与连续空白。
fn clean_snippet(raw: &str) -> String {
    let cleaned_lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .map(|l| l.trim_start_matches('#').trim())
        .filter(|l| !l.is_empty())
        .collect();
    collapse_spaces(&cleaned_lines.join(" "))
}

/// 将连续空白折叠为单个空格。
fn collapse_spaces(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 按 Unicode 字符数截断文本并附带省略号。
fn clip_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// O(1) 采样 FNV-1a 哈希（超过 2KB 时采样首/中/尾各 512 字节 + 长度），供缓存键零开销校验。
fn fast_hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |slice: &[u8]| {
        for &b in slice {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    if bytes.len() <= 2048 {
        mix(bytes);
    } else {
        let len = bytes.len();
        let mid = len / 2 - 256;
        mix(&bytes[..512]);
        mix(&bytes[mid..mid + 512]);
        mix(&bytes[len - 512..]);
        mix(&len.to_le_bytes());
    }
    hash
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn parses_builtin_deepseek_search_json_and_normalizes_fields() {
        let raw = serde_json::to_string_pretty(&json!({
            "ok": true,
            "provider": "deepseek",
            "fallback_used": false,
            "query": "DeepSeek V4 search",
            "count": 2,
            "results": [
                {
                    "title": "DeepSeek Search & Fetch",
                    "url": "https://api-docs.deepseek.com/guides/search/?ref=home",
                    "snippet": "Raw snippet.",
                    "summary": "DeepSeek provides POST /v1/tools/search and /v1/tools/fetch.",
                    "site_name": "DeepSeek API Docs",
                    "date": "2026-11-18T00:00:00+00:00",
                    "rerank_score": 2.65,
                    "authority": 4
                },
                {
                    "title": "Tokio Docs",
                    "url": "https://www.docs.rs/tokio/latest/tokio/",
                    "snippet": "Async runtime for Rust.",
                    "date": "2026-10-02"
                }
            ]
        }))
        .unwrap();

        let parsed = parse_web_search_output(&raw).expect("应成功解析内置 web_search JSON");
        assert_eq!(parsed.provider.as_deref(), Some("deepseek"));
        assert!(!parsed.fallback_used);
        assert_eq!(parsed.declared_count, 2);
        assert_eq!(parsed.results.len(), 2);

        let r0 = &parsed.results[0];
        assert_eq!(r0.title, "DeepSeek Search & Fetch");
        assert_eq!(r0.source_line, "DeepSeek API Docs · api-docs.deepseek.com/guides/search");
        assert_eq!(r0.date.as_deref(), Some("2026-11-18"));
        assert!(r0.snippet.contains("POST /v1/tools/search"));

        let r1 = &parsed.results[1];
        assert_eq!(r1.source_line, "docs.rs/tokio/latest/tokio");
        assert_eq!(r1.date.as_deref(), Some("2026-10-02"));
    }

    #[test]
    fn recovers_complete_items_from_truncated_json_output() {
        let broken = concat!(
            "{\n",
            "  \"ok\": true,\n",
            "  \"provider\": \"deepseek\",\n",
            "  \"fallback_used\": true,\n",
            "  \"query\": \"rust async\",\n",
            "  \"count\": 10,\n",
            "  \"results\": [\n",
            "    {\n",
            "      \"title\": \"First Hit\",\n",
            "      \"url\": \"https://rust-lang.org/async\",\n",
            "      \"snippet\": \"Complete item with \\\"quotes\\\" inside.\"\n",
            "    },\n",
            "    {\n",
            "      \"title\": \"Second Truncated\",\n",
            "      \"url\": \"https://example.com/cut\n",
            "...(search output truncated at 40000 chars)"
        );

        let parsed = parse_web_search_output(broken).expect("截断 JSON 应回收已完整输出的结果项");
        assert!(parsed.truncated);
        assert!(parsed.fallback_used);
        assert_eq!(parsed.provider.as_deref(), Some("deepseek"));
        assert_eq!(parsed.declared_count, 10);
        assert_eq!(parsed.results.len(), 1);
        assert_eq!(parsed.results[0].title, "First Hit");
        assert!(parsed.results[0].snippet.contains("\"quotes\""));
    }

    #[test]
    fn rejects_plain_error_text_and_extracts_filter_chips() {
        assert!(parse_web_search_output("[deepseek HTTP 429] rate limit exceeded").is_none());

        let input = json!({
            "query": "tokio select",
            "include_domains": ["docs.rs", "github.com", "rust-lang.org"],
            "exclude_domains": ["spam.io"],
            "languages": ["zh", "en"],
            "after": "2025-01-01",
            "need_content": true
        });
        let chips = extract_search_filters(Some(&input));
        assert_eq!(
            chips,
            vec![
                "站内: docs.rs, github.com +1",
                "排除: spam.io",
                "语言: zh, en",
                "晚于: 2025-01-01",
                "含正文",
            ]
        );
    }
}
