//! 【Winc Agent】【会话时间】仅在绘制历史会话时转换时间，保留原始副标题用于搜索

use std::borrow::Cow;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::app::agent::sessions::{ThreadListRow, ThreadStatusKind};
use winc_agent::backend_id::session_timestamp_millis;
use winc_i18n::t;

/// 【Winc Agent】【会话时间】按 compact 选择 row 的时间格式或返回原始副标题，向 refresh 写入最早变化时刻。
pub(super) fn subtitle<'a>(
    row: &'a ThreadListRow,
    refresh: &mut Option<Instant>,
    compact: bool,
) -> Cow<'a, str> {
    if let Some(label) = history_time(row, refresh, compact) {
        return Cow::Owned(label);
    }
    if row.subtitle == "未选择模型" {
        return Cow::Borrowed("");
    }
    Cow::Borrowed(&row.subtitle)
}

/// 返回历史冷会话的相对时间文字；非历史会话或副标题不含时间戳时返回 None。
///
/// 参数:
/// - `row`: 侧栏线程行摘要
/// - `refresh`: 记录最早需要刷新时刻的可变槽位
/// - `compact`: 窄栏下使用短时间格式
///
/// 返回:
/// - 可展示的相对时间文字
fn history_time(
    row: &ThreadListRow,
    refresh: &mut Option<Instant>,
    compact: bool,
) -> Option<String> {
    if row.status != ThreadStatusKind::Inactive {
        return None;
    }
    let updated = session_timestamp_millis(&row.subtitle)?;
    let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let now = i64::try_from(elapsed.as_millis()).ok()?;
    let (label, delay) = relative_time(now.saturating_sub(updated), compact);
    let next = Instant::now() + delay;
    *refresh = Some(refresh.map_or(next, |current| current.min(next)));
    Some(label)
}

/// 【Winc Agent】【会话时间】按 compact 将会话距今的毫秒数 `age_ms` 换算为相对时间文字与下次变化前的等待时长。
fn relative_time(age_ms: i64, compact: bool) -> (String, Duration) {
    // 1. 兼容后端时钟偏快，避免负数和无意义的高频刷新
    if age_ms < 1_000 {
        let delay = 1_000 - age_ms.max(-86_400_000);
        return (
            t!("agent-sidebar-now").into(),
            Duration::from_millis(delay as u64),
        );
    }
    // 2. 仅在跨过下一个完整时间单位时刷新
    let unit = match age_ms {
        ..60_000 => 1_000,
        60_000..3_600_000 => 60_000,
        3_600_000..86_400_000 => 3_600_000,
        _ => 86_400_000,
    };
    let count = age_ms / unit;
    let label = match (unit, compact) {
        (1_000, true) => t!("agent-sidebar-short-seconds", count = count),
        (1_000, false) => t!("agent-sidebar-seconds", count = count),
        (60_000, true) => t!("agent-sidebar-short-minutes", count = count),
        (60_000, false) => t!("agent-sidebar-minutes", count = count),
        (3_600_000, true) => t!("agent-sidebar-short-hours", count = count),
        (3_600_000, false) => t!("agent-sidebar-hours", count = count),
        (_, true) => t!("agent-sidebar-short-days", count = count),
        (_, false) => t!("agent-sidebar-days", count = count),
    };
    let delay = Duration::from_millis((unit - age_ms % unit) as u64);
    (label, delay)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 验证跨秒、分钟、小时和天的显示与下一次刷新间隔
    #[test]
    fn labels_and_refresh_follow_unit_boundaries() {
        for (age, label, delay) in [
            (-500, "刚刚", 1_500),
            (999, "刚刚", 1),
            (3_000, "3 秒前", 1_000),
            (59_999, "59 秒前", 1),
            (60_000, "1 分钟前", 60_000),
            (3_599_999, "59 分钟前", 1),
            (3_600_000, "1 小时前", 3_600_000),
            (86_399_999, "23 小时前", 1),
            (172_800_000, "2 天前", 86_400_000),
        ] {
            assert_eq!(
                relative_time(age, false),
                (label.into(), Duration::from_millis(delay))
            );
        }
    }

    /// 验证活动会话保留模型名称，历史会话共用最早的刷新时刻
    #[test]
    fn only_history_schedules_subtitle_refresh() {
        let mut row = ThreadListRow {
            tab_key: None,
            session_id: "session".into(),
            cwd: String::new(),
            title: "项目".into(),
            subtitle: "GPT-6.3 Astra".into(),
            backend: "builtin".into(),
            status: ThreadStatusKind::ActiveIdle,
            is_active: true,
            changed_count: 0,
            unread_activity: false,
        };
        let mut refresh = None;
        assert_eq!(subtitle(&row, &mut refresh, false), "GPT-6.3 Astra");
        assert!(refresh.is_none());

        row.status = ThreadStatusKind::Inactive;
        row.is_active = false;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        row.subtitle = (now.as_secs() - 5 * 3_600 - 30).to_string();
        assert_eq!(subtitle(&row, &mut refresh, false), "5 小时前");
        let first = refresh.expect("历史会话应安排刷新");
        row.subtitle = (now.as_secs() - 3 * 60 - 10).to_string();
        assert_eq!(subtitle(&row, &mut refresh, false), "3 分钟前");
        let earliest = refresh.unwrap();
        assert!(earliest < first);
        row.subtitle = (now.as_secs() - 2 * 86_400 - 30).to_string();
        assert_eq!(subtitle(&row, &mut refresh, false), "2 天前");
        assert_eq!(subtitle(&row, &mut refresh, true), "2天");
        assert_eq!(refresh, Some(earliest));
    }

    /// 验证历史会话的高精度时间戳、时区偏移及不同后端的数字时间格式
    #[test]
    fn session_time_accepts_backend_formats() {
        let updated = session_timestamp_millis("2026-12-13T16:26:58.710658774+00:00").unwrap();
        assert_eq!(
            session_timestamp_millis("2026-12-14T00:26:58.710+08:00"),
            Some(updated)
        );
        assert_eq!(
            session_timestamp_millis(&updated.to_string()),
            Some(updated)
        );
        assert_eq!(
            session_timestamp_millis(&(updated / 1000).to_string()),
            Some(updated - 710)
        );
        assert_eq!(session_timestamp_millis("未选择模型"), None);
        assert_eq!(session_timestamp_millis(""), None);
    }

    /// 验证紧凑单行使用的历史相对时间仅在冷会话含时间戳时返回
    #[test]
    fn history_time_returns_label_only_for_inactive_timestamp_rows() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let mut row = ThreadListRow {
            tab_key: None,
            session_id: "session".into(),
            cwd: String::new(),
            title: "项目".into(),
            subtitle: (now.as_secs() - 2 * 3_600).to_string(),
            backend: "builtin".into(),
            status: ThreadStatusKind::ActiveIdle,
            is_active: false,
            changed_count: 0,
            unread_activity: false,
        };
        let mut refresh = None;
        assert_eq!(history_time(&row, &mut refresh, false), None);
        row.status = ThreadStatusKind::Inactive;
        assert_eq!(
            history_time(&row, &mut refresh, false).as_deref(),
            Some("2 小时前")
        );
        assert!(refresh.is_some());
        row.subtitle = "未选择模型".into();
        assert_eq!(history_time(&row, &mut refresh, false), None);
    }
}
