//! 【Winc Agent】【吸顶折叠标题元数据解析】仅对本帧唯一胜出的超长展开块按需提取图标、
//! 单行标题、可选状态胶囊与悬停说明，避免遍历时间线时产生多余字符串分配。

use cpui_render::Frame;
use winc_agent::transcript::{Entry, EntryKind};

use super::entry_rows::user_bubble_max_w;
use super::rows::RenderUnit;
use super::tool_cards::{
    ExploreKind, ToolCardKind, classify_explore_kind, expanded_group_header_summary,
    sticky_tool_summary, tool_args_from_entry,
};
use super::ui;
use super::user_rich_cache::{USER_BUBBLE_MAX_EXPANDED_ROWS, get_or_layout_user_bubble};
use super::user_rich_parse::summarize_user_text;
use crate::app::App;
use crate::app::agent::fold_state::StickyFoldAction;

/// 顶部吸顶折叠标题栏左侧语义矢量图标类型。
#[derive(Debug, Clone, Copy)]
pub(super) enum StickyFoldIcon {
    Thought,
    TurnWork,
    CodeMode,
    Command,
    Read,
    Search,
    List,
    Edit,
    Question,
    Subagent,
    Mcp,
    Web,
    Delete,
    Move,
    Skill,
    SwitchMode,
    Jev,
    GenericTool,
    ReadGroup {
        running: bool,
        all_failed: bool,
        partial_failed: bool,
    },
    UserBubble,
    TurnChanges,
    Plan {
        frac: f32,
    },
}

/// 顶部吸顶折叠标题栏的单帧视觉展示数据。
#[derive(Debug, Clone)]
pub(super) struct StickyFoldVisual {
    /// 左侧语义矢量图标类型
    pub(super) icon: StickyFoldIcon,
    /// 单行主标题文案
    pub(super) title: String,
    /// 可选右侧轻量状态/规模胶囊（如 `JS · 144L`、`L1-120`、`+42 -8`、`共 64 行`）
    pub(super) badge: Option<String>,
    /// 悬停提示文案
    pub(super) tooltip: String,
    /// 目标块是否处于失败/告警态
    pub(super) is_failed: bool,
    /// 目标块是否处于运行中/流式态
    pub(super) is_running: bool,
}

/// 根据胜出的吸顶折叠动作与对应渲染单元，提取标题、图标、徽标与悬停说明。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧（仅在用户气泡命中缓存时复用）
/// - `units`: 本帧时间线渲染单元切片
/// - `unit_idx`: 胜出单元在 `units` 中的下标
/// - `action`: 对应的吸顶折叠动作
/// - `content_w`: 居中阅读列宽度
///
/// 返回:
/// - 解析成功时返回 `Some(StickyFoldVisual)`，目标失效时返回 `None`
pub(super) fn resolve_sticky_fold_meta(
    app: &App,
    frame: &mut Frame<'_>,
    units: &[RenderUnit<'_>],
    unit_idx: usize,
    action: StickyFoldAction,
    content_w: f32,
) -> Option<StickyFoldVisual> {
    let unit = units.get(unit_idx)?;
    match action {
        StickyFoldAction::Thought(_) => {
            let RenderUnit::Single(entry) = unit else {
                return None;
            };
            Some(build_thought_meta(app, entry))
        }
        StickyFoldAction::Tool(entry_id) => {
            let entry = find_tool_entry(unit, entry_id)?;
            build_tool_meta(app, entry)
        }
        StickyFoldAction::ReadGroup(_) => {
            let RenderUnit::ReadGroup { entries, .. } = unit else {
                return None;
            };
            Some(build_read_group_meta(app, entries))
        }
        StickyFoldAction::TurnWork(_) => {
            let RenderUnit::TurnWorkToggle { label, .. } = unit else {
                return None;
            };
            Some(StickyFoldVisual {
                icon: StickyFoldIcon::TurnWork,
                title: label.clone(),
                badge: Some("工作过程".to_owned()),
                tooltip: format!("点击收起本轮工作过程（{label}）并返回顶部"),
                is_failed: false,
                is_running: false,
            })
        }
        StickyFoldAction::UserBubble(_) => {
            let RenderUnit::Single(entry) = unit else {
                return None;
            };
            Some(build_user_bubble_meta(app, frame, entry, content_w))
        }
        StickyFoldAction::TurnChanges(_) => {
            let RenderUnit::TurnChangedFiles { diffs, .. } = unit else {
                return None;
            };
            let (add, rem) = ui::sum_diff_stats(diffs);
            let title = format!("已改动 {} 个文件", diffs.len());
            let badge = (add > 0 || rem > 0).then(|| format!("+{add} -{rem}"));
            Some(StickyFoldVisual {
                icon: StickyFoldIcon::TurnChanges,
                title,
                badge,
                tooltip: "点击收起改动文件清单并返回顶部".to_owned(),
                is_failed: false,
                is_running: false,
            })
        }
        StickyFoldAction::Plan(_) => {
            let entry = match unit {
                RenderUnit::PlanUpdate { entry, .. } | RenderUnit::Single(entry) => *entry,
                _ => return None,
            };
            let EntryKind::Plan { items, .. } = &entry.kind else {
                return None;
            };
            let done = items
                .iter()
                .filter(|it| it.status.eq_ignore_ascii_case("completed"))
                .count();
            let total = items.len();
            let frac = (done as f32 / total.max(1) as f32).clamp(0.05, 1.0);
            Some(StickyFoldVisual {
                icon: StickyFoldIcon::Plan { frac },
                title: format!("任务步骤 · {done}/{total}"),
                badge: None,
                tooltip: "点击收起任务步骤清单并返回顶部".to_owned(),
                is_failed: false,
                is_running: false,
            })
        }
    }
}

/// 从单个渲染单元（独立工具或探索聚合组）中定位目标 `entry_id` 对应的工具条目。
fn find_tool_entry<'a>(unit: &'a RenderUnit<'a>, entry_id: u64) -> Option<&'a Entry> {
    match unit {
        RenderUnit::Single(entry) if entry.id == entry_id => Some(*entry),
        RenderUnit::ReadGroup { entries, .. } => {
            entries.iter().copied().find(|entry| entry.id == entry_id)
        }
        _ => None,
    }
}

/// 构造思考过程块的吸顶标题与单行首句预览。
fn build_thought_meta(app: &App, entry: &Entry) -> StickyFoldVisual {
    let elapsed = match &entry.kind {
        EntryKind::Thought { elapsed, .. } => *elapsed,
        _ => None,
    };
    let is_running =
        elapsed.is_none() && (app.agent.busy || app.agent.async_turn_last_event.is_some());
    let base_label = match elapsed {
        Some(d) if d.as_secs_f32() >= 0.05 => format!("已思考 {:.1}s", d.as_secs_f32()),
        _ => "思考过程".to_owned(),
    };
    let first_line = entry
        .text
        .trim()
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(collapse_single_line)
        .unwrap_or_default();
    let title = if first_line.is_empty() {
        base_label.clone()
    } else {
        format!("{base_label} · {first_line}")
    };
    StickyFoldVisual {
        icon: StickyFoldIcon::Thought,
        title,
        badge: None,
        tooltip: format!("点击收起「{base_label}」并返回顶部"),
        is_failed: false,
        is_running,
    }
}

/// 构造单条展开工具卡片（含探索组内展开子项）的吸顶标题、图标与状态胶囊。
fn build_tool_meta(app: &App, entry: &Entry) -> Option<StickyFoldVisual> {
    let args = tool_args_from_entry(entry)?;
    let (kind, title, badge) = sticky_tool_summary(app, &args);
    let status_low = args.status.trim().to_ascii_lowercase();
    let is_failed = matches!(status_low.as_str(), "failed" | "error");
    let is_running = matches!(status_low.as_str(), "in_progress" | "running" | "pending");
    let icon = match kind {
        ToolCardKind::EditedFiles => StickyFoldIcon::Edit,
        ToolCardKind::CodeMode => StickyFoldIcon::CodeMode,
        ToolCardKind::Command => StickyFoldIcon::Command,
        ToolCardKind::Question => StickyFoldIcon::Question,
        ToolCardKind::Delete => StickyFoldIcon::Delete,
        ToolCardKind::Move => StickyFoldIcon::Move,
        ToolCardKind::Subagent => StickyFoldIcon::Subagent,
        ToolCardKind::Mcp => StickyFoldIcon::Mcp,
        ToolCardKind::WebSearch | ToolCardKind::Web => StickyFoldIcon::Web,
        ToolCardKind::Skill => StickyFoldIcon::Skill,
        ToolCardKind::SwitchMode => StickyFoldIcon::SwitchMode,
        ToolCardKind::Jev => StickyFoldIcon::Jev,
        ToolCardKind::ReadSearch => match classify_explore_kind(args.name, args.kind) {
            ExploreKind::Read => StickyFoldIcon::Read,
            ExploreKind::List => StickyFoldIcon::List,
            ExploreKind::Search | ExploreKind::Find => StickyFoldIcon::Search,
        },
        ToolCardKind::Generic => StickyFoldIcon::GenericTool,
    };
    let tip_title = clip_chars(&title, 64);
    Some(StickyFoldVisual {
        icon,
        title,
        badge,
        tooltip: format!("点击收起「{tip_title}」并返回顶部"),
        is_failed,
        is_running,
    })
}

/// 构造展开态连续只读探索组的吸顶标题与状态指示。
fn build_read_group_meta(app: &App, entries: &[&Entry]) -> StickyFoldVisual {
    let (title, failed_badge, running, all_failed, any_failed) =
        expanded_group_header_summary(app, entries);
    let tooltip = format!("点击收起「{title}」并返回顶部");
    StickyFoldVisual {
        icon: StickyFoldIcon::ReadGroup {
            running,
            all_failed,
            partial_failed: any_failed && !all_failed,
        },
        title,
        badge: failed_badge,
        tooltip,
        is_failed: all_failed,
        is_running: running,
    }
}

/// 构造展开态超长用户消息气泡的吸顶标题与行数胶囊。
fn build_user_bubble_meta(
    app: &App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    content_w: f32,
) -> StickyFoldVisual {
    let img_count = match &entry.kind {
        EntryKind::User { images } => images.len(),
        _ => 0,
    };
    let cleaned = summarize_user_text(&entry.text);
    let collapsed = collapse_single_line(&cleaned);
    let title = if !collapsed.is_empty() {
        format!("用户消息 · {collapsed}")
    } else if img_count > 0 {
        let image_label = match winc_i18n::locale() {
            winc_i18n::Locale::EnUs => "Image",
            winc_i18n::Locale::ZhCn => "图片",
        };
        format!("用户消息 · [{image_label} ×{img_count}]")
    } else {
        "用户消息".to_owned()
    };

    // 1. 复用同帧用户气泡排版缓存获取精确折行数与截断态，零重复排版
    let max_bw = user_bubble_max_w(content_w);
    let inner_w = (max_bw - 28.0).max(40.0);
    let rich = get_or_layout_user_bubble(
        app,
        frame,
        entry.id,
        &entry.text,
        img_count,
        inner_w,
        true,
    );
    let badge = if rich.capped_at_max {
        Some(format!("前 {USER_BUBBLE_MAX_EXPANDED_ROWS}/{} 行", rich.total_rows_est))
    } else if rich.total_rows_est > 0 {
        Some(format!("{} 行", rich.total_rows_est))
    } else {
        None
    };

    StickyFoldVisual {
        icon: StickyFoldIcon::UserBubble,
        title,
        badge,
        tooltip: "点击收起展开的长用户消息并返回顶部".to_owned(),
        is_failed: false,
        is_running: false,
    }
}

/// 将多行文本压缩为紧凑单行摘要。
fn collapse_single_line(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 按字符数安全截断文案并附带省略号。
fn clip_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}
