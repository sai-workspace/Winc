//! 【Winc Agent】【TUI 风格探索聚合组】参考 `agy-tui/src/ui/rows/read_group.rs`：
//! 将连续多条读取/检索/查找/目录工具归并为紧凑单行 `✓ 探索 rows.rs  ui.rs … (+N) · M 次 ›`，
//! 仅对失败目标标红、部分失败呈现琥珀警告；点击展开后以树形分支连线逐条渲染可交互子项，
//! 支持点击任意子项原地展开带行号源码预览或在编辑器中打开对应文件。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, ToolLabelStyle};

use super::explore::{draw_item, measure_item_height};
use super::read_parse::{ReadGroupSummary, summarize_read_group};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::{truncate_end, ui_text_small};

/// 探索组展开后每个子项左侧缩进量（为树形分支连线留白）。
const GROUP_CHILD_INDENT: f32 = 22.0;

/// 返回探索聚合组展开态的顶部标题文案及可选失败后缀（供卡片顶栏与吸顶折叠条共用）。
///
/// 参数:
/// - `app`: 应用状态
/// - `entries`: 组内工具条目切片
///
/// 返回:
/// - `(主标题, 可选失败后缀, 是否存在运行中子项, 是否全部失败, 是否存在部分失败)`
pub(in crate::view::agent) fn expanded_group_header_summary(
    app: &App,
    entries: &[&Entry],
) -> (String, Option<String>, bool, bool, bool) {
    let summary = summarize_read_group(app, entries);
    let style = app.agent.prefs.tool_labels;
    let label = if summary.all_reads {
        style.read_group_expanded_header(summary.total_count, summary.any_running)
    } else {
        match (style, summary.any_running) {
            (ToolLabelStyle::Semantic, true) => format!("Exploring · {} steps", summary.total_count),
            (ToolLabelStyle::Semantic, false) => format!("Explored · {} steps", summary.total_count),
            (_, true) => format!("正在探索 · {} 项检索与读取", summary.total_count),
            (_, false) => format!("探索 · {} 项检索与读取", summary.total_count),
        }
    };
    let failed = (summary.failed_count > 0)
        .then(|| style.read_group_failed_suffix(summary.failed_count).trim().to_owned());
    let all_failed = summary.failed_count > 0 && summary.failed_count == summary.total_count;
    (
        label,
        failed,
        summary.any_running,
        all_failed,
        summary.failed_count > 0,
    )
}

/// 收集已展开探索组内所有高度达到阈值的展开子工具区间 `(entry_id, content_top, content_bottom)`，
/// 用于在浏览超长嵌套读取预览时优先吸顶展示该读取文件标题。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entries`: 组内条目切片
/// - `group_top`: 探索组在内容坐标系中的顶部纵坐标
/// - `content_w`: 居中阅读列宽度
/// - `min_h`: 触发吸顶所需的最小子项高度
/// - `out`: 输出结果容器
pub(in crate::view::agent) fn collect_expanded_read_group_child_spans(
    app: &App,
    frame: &mut Frame<'_>,
    entries: &[&Entry],
    group_top: f32,
    content_w: f32,
    min_h: f32,
    out: &mut Vec<(u64, f32, f32)>,
) {
    let child_w = (content_w - GROUP_CHILD_INDENT).max(80.0);
    let mut y = group_top + 26.0 + 3.0;
    for entry in entries {
        if let Some(args) = super::tool_args_from_entry(entry) {
            let h = measure_item_height(app, frame, &args, child_w, true);
            if super::is_tool_open(app, &args) && h >= min_h {
                out.push((entry.id, y, y + h));
            }
            y += h + 4.0;
        } else {
            y += 24.0;
        }
    }
}

/// 估算连续探索/读取聚合组占用的逻辑高度（展开后精确累算每个子项含展开预览的高度）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `group_id`: 聚合组唯一标识
/// - `entries`: 组内条目切片
/// - `content_w`: 阅读列宽度
///
/// 返回:
/// - 聚合组总逻辑高度
pub(in crate::view::agent) fn measure_read_group_height(
    app: &App,
    frame: &mut Frame<'_>,
    group_id: u64,
    entries: &[&Entry],
    content_w: f32,
) -> f32 {
    if !app.agent.expanded_read_groups.contains(&group_id) {
        return 26.0;
    }
    let child_w = (content_w - GROUP_CHILD_INDENT).max(80.0);
    let mut total = 28.0;
    for entry in entries {
        if let Some(args) = super::tool_args_from_entry(entry) {
            total += measure_item_height(app, frame, &args, child_w, true) + 4.0;
        } else {
            total += 24.0;
        }
    }
    total + 2.0
}

/// 绘制连续探索/读取聚合组（收起态展示 TUI 风格去重文件列表，展开态展示可点击预览的树形子项）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `group_id`: 聚合组唯一标识
/// - `entries`: 组内条目切片
/// - `rect`: 绘制外框
/// - `clip`: 裁剪区域
pub(in crate::view::agent) fn draw_read_group(
    app: &mut App,
    frame: &mut Frame<'_>,
    group_id: u64,
    entries: &[&Entry],
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ReadGroupToggle(group_id);
    let expanded = app.agent.expanded_read_groups.contains(&group_id);
    let summary = summarize_read_group(app, entries);
    let style = app.agent.prefs.tool_labels;

    // 1. 绘制顶部控制行：收起态展示去重目标单行摘要，展开态展示收起控制头
    let head_h = 26.0;
    let hovered = hover == Some(hit);
    let head = if expanded {
        draw_expanded_group_header(app, frame, p, &summary, style, rect, head_h, hovered, clip)
    } else {
        draw_collapsed_group_header(app, frame, p, &summary, style, rect, head_h, hovered, clip)
    };
    app.hits.agent.push(head.intersect(clip), hit);

    if !expanded {
        return;
    }

    // 2. 展开后逐项渲染可交互子项并绘制树形导引连线
    let child_x = rect.x + GROUP_CHILD_INDENT;
    let child_w = (rect.w - GROUP_CHILD_INDENT).max(80.0);
    let mut row_centers = Vec::with_capacity(entries.len());
    let mut y = head.bottom() + 3.0;
    for entry in entries {
        if let Some(args) = super::tool_args_from_entry(entry) {
            let h = measure_item_height(app, frame, &args, child_w, true);
            let child_rect = Rect::new(child_x, y, child_w, h);
            row_centers.push(child_rect.y + 12.0);
            draw_item(app, frame, &args, child_rect, clip, true);
            y += h + 4.0;
        }
    }
    ui::draw_work_branches(
        frame,
        head.x + 10.0,
        head.bottom() - 2.0,
        &row_centers,
        child_x - 3.0,
        ui::hairline(p),
        clip,
    );
}

/// 绘制探索组收起态单行摘要，按可用列宽依次排布去重文件名与失败标红。
#[allow(clippy::too_many_arguments)]
fn draw_collapsed_group_header(
    app: &App,
    frame: &mut Frame<'_>,
    p: &Palette,
    summary: &ReadGroupSummary,
    style: ToolLabelStyle,
    rect: Rect,
    head_h: f32,
    hovered: bool,
    clip: Rect,
) -> Rect {
    let font = Font::ui(app.fonts.ui_small);
    let prefix = style.read_group_prefix(summary.any_running);
    let count_suffix = if summary.items.len() < summary.total_count {
        style.read_group_count_suffix(summary.total_count)
    } else {
        String::new()
    };
    let failed_suffix = if summary.failed_count > 0 {
        style.read_group_failed_suffix(summary.failed_count)
    } else {
        String::new()
    };

    let prefix_w = frame.measure(font, prefix);
    let count_w = if count_suffix.is_empty() {
        0.0
    } else {
        frame.measure(font, &count_suffix)
    };
    let failed_w = if failed_suffix.is_empty() {
        0.0
    } else {
        frame.measure(font, &failed_suffix)
    };
    let fixed_w = 24.0 + prefix_w + count_w + failed_w + 22.0;
    let names_budget = (rect.w - fixed_w).max(36.0);

    // 1. 预计算可放入单行的去重目标项及其总宽，使悬停底色贴合实际文案宽度
    let mut visible_items: Vec<(&str, bool, f32)> = Vec::new();
    let mut used = 0.0_f32;
    let sep_w = frame.measure(font, "  ");
    for (idx, item) in summary.items.iter().enumerate() {
        let w = frame.measure(font, &item.label);
        let remaining_after = summary.items.len().saturating_sub(idx + 1);
        let tail_reserve = if remaining_after > 0 {
            frame.measure(font, &format!(" … (+{remaining_after})"))
        } else {
            0.0
        };
        let gap = if idx > 0 { sep_w } else { 0.0 };
        if idx == 0 || used + gap + w + tail_reserve <= names_budget {
            visible_items.push((&item.label, item.failed, w));
            used += gap + w;
        } else {
            break;
        }
    }
    let hidden = summary.items.len().saturating_sub(visible_items.len());
    let hidden_str = if hidden > 0 {
        format!(" … (+{hidden})")
    } else {
        String::new()
    };
    let hidden_w = if hidden_str.is_empty() {
        0.0
    } else {
        frame.measure(font, &hidden_str)
    };

    let head_w = (24.0 + prefix_w + used.min(names_budget) + hidden_w + count_w + failed_w + 22.0)
        .min(rect.w);
    let head = Rect::new(rect.x, rect.y, head_w, head_h);
    if hovered {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;
    let all_failed = summary.failed_count > 0 && summary.failed_count == summary.total_count;

    // 2. 左侧聚合状态图标（全部成功绿勾、部分失败琥珀、全败红叉、运行态轻强调点）
    draw_group_status_icon(
        frame,
        p,
        (head.x + 10.0, cy),
        summary.any_running,
        summary.failed_count,
        all_failed,
        clip,
    );

    // 3. 逐段绘制前缀、去重目标（失败项标红）、省略计数、总次数与右侧折叠箭头
    let mut cx = head.x + 22.0;
    let verb_col = if hovered { p.text } else { p.text_muted };
    ui_text_small(frame, app, cx, head, prefix, verb_col, clip);
    cx += prefix_w;

    let max_names_right = head.right() - count_w - failed_w - hidden_w - 18.0;
    for (idx, (label, failed, w)) in visible_items.iter().enumerate() {
        if idx > 0 {
            cx += sep_w;
        }
        let avail = (max_names_right - cx).max(16.0);
        let col = if *failed {
            p.error
        } else if hovered {
            p.text
        } else {
            p.text_dim
        };
        if *w > avail {
            let clipped = truncate_end(frame, label, app.fonts.ui_small, avail);
            ui_text_small(frame, app, cx, head, &clipped, col, clip);
            cx += frame.measure(font, &clipped);
            break;
        }
        ui_text_small(frame, app, cx, head, label, col, clip);
        cx += *w;
    }
    if !hidden_str.is_empty() {
        ui_text_small(frame, app, cx, head, &hidden_str, p.text_dim.alpha(0.8), clip);
        cx += hidden_w;
    }
    if !count_suffix.is_empty() {
        ui_text_small(frame, app, cx, head, &count_suffix, p.text_dim.alpha(0.8), clip);
        cx += count_w;
    }
    if !failed_suffix.is_empty() {
        let f_col = if all_failed { p.error } else { p.warning };
        ui_text_small(frame, app, cx, head, &failed_suffix, f_col, clip);
        cx += failed_w;
    }
    icons::chevron(
        frame,
        ((cx + 9.0).min(head.right() - 7.0), cy + 0.5),
        4.8,
        Direction::Right,
        p.text_dim,
        clip,
    );
    head
}

/// 绘制探索组展开态顶部收起控制行（`✓ 探索 · N 次读取 ⌄` 或 `✓ Explored · N steps ⌄`）。
#[allow(clippy::too_many_arguments)]
fn draw_expanded_group_header(
    app: &App,
    frame: &mut Frame<'_>,
    p: &Palette,
    summary: &ReadGroupSummary,
    style: ToolLabelStyle,
    rect: Rect,
    head_h: f32,
    hovered: bool,
    clip: Rect,
) -> Rect {
    let font = Font::ui(app.fonts.ui_small);
    let label = if summary.all_reads {
        style.read_group_expanded_header(summary.total_count, summary.any_running)
    } else {
        match (style, summary.any_running) {
            (ToolLabelStyle::Semantic, true) => format!("Exploring · {} steps", summary.total_count),
            (ToolLabelStyle::Semantic, false) => format!("Explored · {} steps", summary.total_count),
            (_, true) => format!("正在探索 · {} 项检索与读取", summary.total_count),
            (_, false) => format!("探索 · {} 项检索与读取", summary.total_count),
        }
    };
    let failed_suffix = if summary.failed_count > 0 {
        style.read_group_failed_suffix(summary.failed_count)
    } else {
        String::new()
    };
    let label_w = frame.measure(font, &label);
    let failed_w = if failed_suffix.is_empty() {
        0.0
    } else {
        frame.measure(font, &failed_suffix)
    };
    let head_w = (24.0 + label_w + failed_w + 22.0).min(rect.w);
    let head = Rect::new(rect.x, rect.y, head_w, head_h);
    if hovered {
        frame.rect_clipped(head, RADIUS_ROW, p.hover, clip);
    }
    let cy = head.y + head.h / 2.0;
    let all_failed = summary.failed_count > 0 && summary.failed_count == summary.total_count;
    draw_group_status_icon(
        frame,
        p,
        (head.x + 10.0, cy),
        summary.any_running,
        summary.failed_count,
        all_failed,
        clip,
    );
    let col = if hovered { p.text } else { p.text_muted };
    ui_text_small(frame, app, head.x + 22.0, head, &label, col, clip);
    let mut cx = head.x + 22.0 + label_w;
    if !failed_suffix.is_empty() {
        let f_col = if all_failed { p.error } else { p.warning };
        ui_text_small(frame, app, cx, head, &failed_suffix, f_col, clip);
        cx += failed_w;
    }
    icons::chevron(
        frame,
        ((cx + 9.0).min(head.right() - 7.0), cy + 0.5),
        4.8,
        Direction::Down,
        p.text_dim,
        clip,
    );
    head
}

/// 按聚合状态绘制探索组左侧状态图标（全部成功绿勾、部分失败琥珀、全败红叉、运行态轻蓝点）。
fn draw_group_status_icon(
    frame: &mut Frame<'_>,
    p: &Palette,
    pos: (f32, f32),
    any_running: bool,
    failed_count: usize,
    all_failed: bool,
    clip: Rect,
) {
    if any_running {
        agent_icons::status_dot(frame, pos, 2.8, p.accent, clip);
    } else if all_failed {
        icons::error(frame, pos, p.error, clip);
    } else if failed_count > 0 {
        icons::warning(frame, pos, p.warning, clip);
    } else {
        icons::done(frame, pos, p.git_added, clip);
    }
}
