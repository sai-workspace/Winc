//! 【Winc Agent】【零磁盘 I/O 后端标识规范化与纯内存会话合并】
//! 替代 `sai_core` 中通过 `resolve_acp_spec` 反复读取 `models.json` 与遍历 `PATH` 的旧实现：
//! 1. `canonical_backend_id` 与 `backend_display_badge` 为纯内存 `O(1)` 映射，零文件读取、零 `PATH` 探测；
//! 2. `merge_backend_sessions` 仅依赖纯内存去重与 RFC3339/Unix 时间戳解析排序，可供高频渲染帧与事件回调无损耗调用。

use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use sai_core::acp::backend::{infer_acp_label, parse_command_line};
use sai_core::acp::config::normalize_backend_key;
use sai_core::acp::SessionSummary;

/// 零磁盘 I/O 将任意后端别名或命令行规范化为统一短标识（`builtin` / `agy` / `codex` / `claude` 等）。
///
/// 参数:
/// - `raw`: 原始后端别名、规范 ID 或启动命令行
///
/// 返回:
/// - 规范化后的小写短标识
pub fn canonical_backend_id(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "builtin".to_owned();
    }

    // 1. 优先命中内置内核、常驻守护进程与内置 ACP 预设别名（纯字符串匹配，零 I/O）
    let key = normalize_backend_key(trimmed);
    if matches!(key.as_str(), "daemon" | "sai-daemon") {
        return "daemon".to_owned();
    }
    if matches!(
        key.as_str(),
        "builtin" | "agy" | "codex" | "claude" | "gemini" | "opencode" | "custom"
    ) {
        return key;
    }

    // 2. 不含空白与路径分隔符的自定义后端 ID 直接保持小写规范键
    if !trimmed.chars().any(char::is_whitespace)
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
    {
        return key;
    }

    // 3. 含参数或路径的 ad-hoc 命令行按程序名提取短标签（零 PATH 探测）
    let (program, _) = parse_command_line(trimmed);
    infer_acp_label(&program)
}

/// 零磁盘 I/O 返回后端标识对应的紧凑展示徽标文案（如 `内置` / `AGY` / `Codex` / `Claude`）。
///
/// 参数:
/// - `backend`: 后端原始或规范标识
///
/// 返回:
/// - 适用于侧栏、顶栏与选择器的紧凑展示标签
pub fn backend_display_badge(backend: &str) -> String {
    match canonical_backend_id(backend).as_str() {
        "builtin" => "内置".to_owned(),
        "daemon" => "Daemon".to_owned(),
        "agy" => "AGY".to_owned(),
        "codex" => "Codex".to_owned(),
        "claude" => "Claude".to_owned(),
        "gemini" => "Gemini".to_owned(),
        "opencode" => "OpenCode".to_owned(),
        other => other.to_owned(),
    }
}

/// 纯内存合并在线后端实时会话与本地磁盘扫描会话，按 `(backend, session_id)` 去重并按更新时间倒序排列。
///
/// 参数:
/// - `live`: 在线后端通过 ACP 上报的实时会话列表
/// - `active_backend`: 实时列表缺少 `backend` 字段时的归属后端标识
/// - `discovered`: 多后端磁盘扫描或上一轮合并的会话列表
///
/// 返回:
/// - 去重补全并按更新时间倒序排列的最终会话清单
pub fn merge_backend_sessions(
    live: &[SessionSummary],
    active_backend: &str,
    discovered: Vec<SessionSummary>,
) -> Vec<SessionSummary> {
    let active_id = canonical_backend_id(active_backend);
    let mut index_by_key: HashMap<(String, String), usize> = HashMap::new();
    let mut merged: Vec<SessionSummary> = Vec::with_capacity(live.len() + discovered.len());

    // 1. 先载入实时上报条目，确保运行期最新状态与新创建会话优先
    for item in live {
        if item.session_id.trim().is_empty() {
            continue;
        }
        let backend = if item.backend.trim().is_empty() {
            active_id.clone()
        } else {
            canonical_backend_id(&item.backend)
        };
        let key = (backend.clone(), item.session_id.clone());
        if index_by_key.contains_key(&key) {
            continue;
        }
        let mut entry = item.clone();
        entry.backend = backend;
        index_by_key.insert(key, merged.len());
        merged.push(entry);
    }

    // 2. 合入多后端历史条目，并对同键条目补齐缺失的标题、目录或更新时间
    for mut item in discovered {
        if item.session_id.trim().is_empty() {
            continue;
        }
        item.backend = canonical_backend_id(&item.backend);
        let key = (item.backend.clone(), item.session_id.clone());
        if let Some(&pos) = index_by_key.get(&key) {
            let existing = &mut merged[pos];
            if existing.title.trim().is_empty() && !item.title.trim().is_empty() {
                existing.title = item.title;
            }
            if existing.cwd.trim().is_empty() && !item.cwd.trim().is_empty() {
                existing.cwd = item.cwd;
            }
            if existing.updated_at.trim().is_empty() && !item.updated_at.trim().is_empty() {
                existing.updated_at = item.updated_at;
            }
        } else {
            index_by_key.insert(key, merged.len());
            merged.push(item);
        }
    }

    // 3. 统一按最近更新时间倒序排列
    sort_sessions_newest_first(&mut merged);
    merged
}

/// 将全部在线后端分桶列表与磁盘发现列表单遍合并去重，并仅执行一次预解析时间戳倒序排序。
///
/// 参数:
/// - `live_by_backend`: 已排序的 `(规范后端标识, 实时会话列表)` 分桶切片
/// - `discovered`: 本机磁盘异步发现的历史会话列表
///
/// 返回:
/// - 去重补全并按更新时间倒序排列的最终会话清单
pub fn merge_all_backend_sessions(
    live_by_backend: &[(&str, &[SessionSummary])],
    discovered: &[SessionSummary],
) -> Vec<SessionSummary> {
    let total_cap = discovered.len()
        + live_by_backend
            .iter()
            .map(|(_, list)| list.len())
            .sum::<usize>();
    let mut index_by_key: HashMap<(String, String), usize> = HashMap::with_capacity(total_cap);
    let mut merged: Vec<SessionSummary> = Vec::with_capacity(total_cap);

    // 1. 先按后端分桶顺序合入在线后端实时列表，确保运行期最新状态优先
    for &(backend_id, list) in live_by_backend {
        let fallback_id = canonical_backend_id(backend_id);
        for item in list {
            if item.session_id.trim().is_empty() {
                continue;
            }
            let backend = if item.backend.trim().is_empty() {
                fallback_id.clone()
            } else {
                canonical_backend_id(&item.backend)
            };
            let key = (backend.clone(), item.session_id.clone());
            if let Some(&pos) = index_by_key.get(&key) {
                fill_missing_summary_fields(&mut merged[pos], item);
                continue;
            }
            let mut entry = item.clone();
            entry.backend = backend;
            index_by_key.insert(key, merged.len());
            merged.push(entry);
        }
    }

    // 2. 再合入磁盘发现列表，对同键补齐缺失标题/工作区/更新时间
    for item in discovered {
        if item.session_id.trim().is_empty() {
            continue;
        }
        let backend = canonical_backend_id(&item.backend);
        let key = (backend.clone(), item.session_id.clone());
        if let Some(&pos) = index_by_key.get(&key) {
            fill_missing_summary_fields(&mut merged[pos], item);
        } else {
            let mut entry = item.clone();
            entry.backend = backend;
            index_by_key.insert(key, merged.len());
            merged.push(entry);
        }
    }

    // 3. 仅做一次 O(N) 预解析时间戳排序
    sort_sessions_newest_first(&mut merged);
    merged
}

/// 用来源条目的非空字段补全已有合并会话条目的空缺字段。
fn fill_missing_summary_fields(existing: &mut SessionSummary, incoming: &SessionSummary) {
    if existing.title.trim().is_empty() && !incoming.title.trim().is_empty() {
        existing.title = incoming.title.clone();
    }
    if existing.cwd.trim().is_empty() && !incoming.cwd.trim().is_empty() {
        existing.cwd = incoming.cwd.clone();
    }
    if existing.updated_at.trim().is_empty() && !incoming.updated_at.trim().is_empty() {
        existing.updated_at = incoming.updated_at.clone();
    }
    if existing.parent_session_id.is_none() && incoming.parent_session_id.is_some() {
        existing.parent_session_id = incoming.parent_session_id.clone();
    }
}

/// 按更新时间倒序排列会话列表（预先 O(N) 解析全部时间戳，原地轮换零克隆）。
pub(crate) fn sort_sessions_newest_first(list: &mut [SessionSummary]) {
    let n = list.len();
    if n <= 1 {
        return;
    }
    // 1. 预解析全部时间戳并对索引排序，避免比较器内重复解析 RFC3339
    let mut order: Vec<(i64, usize)> = list
        .iter()
        .enumerate()
        .map(|(idx, s)| (session_timestamp_millis(&s.updated_at).unwrap_or(i64::MIN), idx))
        .collect();
    order.sort_by(|&(ta, ia), &(tb, ib)| {
        tb.cmp(&ta)
            .then_with(|| list[ib].updated_at.cmp(&list[ia].updated_at))
            .then_with(|| list[ia].session_id.cmp(&list[ib].session_id))
    });
    // 2. 构造原下标 -> 目标槽位映射并执行 O(N) 原地轮换，零 SessionSummary 克隆
    let mut dest = vec![0usize; n];
    for (new_pos, (_, old_idx)) in order.into_iter().enumerate() {
        dest[old_idx] = new_pos;
    }
    for i in 0..n {
        while dest[i] != i {
            let target = dest[i];
            list.swap(i, target);
            dest.swap(i, target);
        }
    }
}

/// 将 `SystemTime` 格式化为标准 UTC RFC3339 字符串（零外部日期库依赖）。
pub(crate) fn format_system_time_rfc3339(time: SystemTime) -> String {
    let Ok(dur) = time.duration_since(UNIX_EPOCH) else {
        return String::new();
    };
    let secs = i64::try_from(dur.as_secs()).unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let sec_of_day = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = sec_of_day / 3600;
    let minute = (sec_of_day % 3600) / 60;
    let second = sec_of_day % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// 【Winc Agent】【会话时间】将后端传入的 RFC3339、Unix 秒或毫秒字符串转换为 Unix 毫秒，无法解析时返回 `None`
pub fn session_timestamp_millis(raw: &str) -> Option<i64> {
    let t = raw.trim();
    if t.is_empty() || !t.is_ascii() {
        return None;
    }
    if let Some(ms) = parse_rfc3339_millis(t) {
        return Some(ms);
    }
    let n = t.parse::<i64>().ok()?;
    if n > 10_000_000_000 { Some(n) } else { n.checked_mul(1000) }
}

/// 轻量解析 RFC3339 时间戳为 Unix 毫秒值（兼容小数秒与 `Z` / `±HH:MM` 时区偏移）。
fn parse_rfc3339_millis(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') {
        return None;
    }
    if b[13] != b':' || b[16] != b':' {
        return None;
    }
    let year = s[0..4].parse::<i64>().ok()?;
    let month = s[5..7].parse::<u32>().ok()?;
    let day = s[8..10].parse::<u32>().ok()?;
    let hour = s[11..13].parse::<i64>().ok()?;
    let min = s[14..16].parse::<i64>().ok()?;
    let sec = s[17..19].parse::<i64>().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&min)
        || !(0..=60).contains(&sec)
    {
        return None;
    }

    // 1. 解析可选小数秒与时区偏移后缀
    let mut rest = &s[19..];
    let mut millis = 0i64;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits = after_dot
            .bytes()
            .take_while(u8::is_ascii_digit)
            .count();
        let frac = &after_dot[..digits];
        let mut mul = 100i64;
        for ch in frac.bytes().take(3) {
            millis += i64::from(ch - b'0') * mul;
            mul /= 10;
        }
        rest = &after_dot[digits..];
    }

    let offset_secs = if rest.eq_ignore_ascii_case("z") {
        0i64
    } else if rest.len() == 6 && matches!(rest.as_bytes()[0], b'+' | b'-') && rest.as_bytes()[3] == b':' {
        let sign = if rest.as_bytes()[0] == b'+' { 1 } else { -1 };
        let oh = rest[1..3].parse::<i64>().ok()?;
        let om = rest[4..6].parse::<i64>().ok()?;
        sign * (oh * 3600 + om * 60)
    } else {
        return None;
    };

    // 2. 将公历日期换算为自 1970-01-01 起的 UTC 毫秒数
    let days = days_from_civil(year, month, day);
    let total_secs = days * 86_400 + hour * 3600 + min * 60 + sec - offset_secs;
    Some(total_secs * 1000 + millis)
}

/// Howard Hinnant 公历转 Unix 天数算法（无分支、跨世纪精确）。
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Howard Hinnant Unix 天数转 UTC 公历 `(年, 月, 日)`。
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}
