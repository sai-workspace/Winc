//! 【Winc Agent】【回合工作过程折叠条 (`worked 22s`)】
//! 当 AI 完成本轮最终答复后，将最后一次非空正文之前的全部工作内容（思考、读取/探索、命令、
//! 编辑、计划更新与中间叙述）默认收起至一条静谧的居中横线折叠条 `worked 22s ›` 中，
//! 点击后原地展开或再次收起，同时保持最终答复正文与末尾改动文件列表始终可见。

use std::time::Duration;

use cpui_render::{Font, Frame, Rect};
use winc_agent::Transcript;
use winc_agent::transcript::{Entry, EntryKind};

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};

/// `worked 22s` 折叠分隔条固定高度（逻辑像素）。
pub(super) const TURN_WORK_ROW_H: f32 = 24.0;

/// 单个已完成回合中可收起前置工作过程的分析结果。
pub(super) struct TurnWorkFold {
    /// 回合唯一标识（取该轮最终助手正文的 `Entry::id`）
    pub(super) turn_id: u64,
    /// 最终非空助手正文在当前回合切片内的相对下标
    pub(super) final_asst_idx: usize,
    /// 展示文案（如 `worked 22s`、`worked 1m 27s`）
    pub(super) label: String,
}

/// 判定单个回合切片是否已完成最终答复且包含可折叠的前置工作过程。
///
/// 参数:
/// - `slice`: 当前回合条目切片（通常以 `EntryKind::User` 开头）
/// - `has_next_turn`: 后续是否已存在新一轮用户消息（历史已完成回合）
/// - `transcript`: 当前会话记录（提供真实回合耗时与已完成回合集合）
///
/// 返回:
/// - 满足折叠条件时返回 `Some(TurnWorkFold)`，进行中或纯直答回合返回 `None`
pub(super) fn inspect_turn_work(
    slice: &[Entry],
    has_next_turn: bool,
    transcript: &Transcript,
) -> Option<TurnWorkFold> {
    if slice.is_empty() {
        return None;
    }
    let body_start = usize::from(matches!(slice[0].kind, EntryKind::User { .. }));
    if body_start >= slice.len() {
        return None;
    }

    // 1. 定位本轮最后一条非空助手正文
    let final_asst_idx = (body_start..slice.len()).rev().find(|&i| {
        matches!(slice[i].kind, EntryKind::Assistant { .. }) && !slice[i].text.trim().is_empty()
    })?;
    if final_asst_idx <= body_start {
        return None;
    }

    // 2. 校验本轮已完成最终答复（正常结束 `done_line`、历史后续回合、或 `completed_turns` 标记）
    let trailing_done = slice[final_asst_idx..].iter().find_map(|e| match &e.kind {
        EntryKind::Assistant { done_line: Some(dl) } => Some(dl.as_str()),
        _ => None,
    });
    let done_normal = trailing_done.is_some_and(|dl| !dl.contains("已中断"));
    let final_id = slice[final_asst_idx].id;
    let completed = done_normal || has_next_turn || transcript.completed_turns.contains(&final_id);
    if !completed {
        return None;
    }

    // 3. 统计最终正文之前是否存在真实可见的工作条目（过滤纯空白占位）
    let pre_slice = &slice[body_start..final_asst_idx];
    let step_count = pre_slice.iter().filter(|e| is_visible_work_entry(e)).count();
    if step_count == 0 {
        return None;
    }

    // 4. 按优先级解析本轮耗时：真实记录耗时 -> `done_line` 耗时段 -> 思考耗时汇总 -> 步数回退
    let elapsed = transcript
        .turn_elapsed
        .get(&final_id)
        .copied()
        .or_else(|| trailing_done.and_then(parse_done_line_duration))
        .or_else(|| sum_thought_elapsed(pre_slice));
    let label = format_worked_label(elapsed, step_count);

    Some(TurnWorkFold {
        turn_id: final_id,
        final_asst_idx,
        label,
    })
}

/// 绘制静谧居中横线折叠条（`────────  worked 22s ›  ────────`），点击展开或收起前置工作过程。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `turn_id`: 回合唯一标识
/// - `label`: 折叠条文案（如 `worked 22s`）
/// - `expanded`: 当前是否已展开
/// - `rect`: 折叠条绘制区域
/// - `clip`: 裁剪区域
pub(super) fn draw_turn_work_toggle(
    app: &mut App,
    frame: &mut Frame<'_>,
    turn_id: u64,
    label: &str,
    expanded: bool,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hit = AgentHit::TurnWorkToggle(turn_id);
    let hovered = matches!(app.pointer.hover, Hover::Agent(h) if h == hit);

    let font = Font::ui(app.fonts.ui_small);
    let m = frame.metrics(font);
    let text_w = frame.measure(font, label);
    let cy = rect.y + rect.h / 2.0;

    // 1. 居中计算交互胶囊几何（标签 + 尾部箭头 + 舒适左右留白）
    let chevron_gap = 6.0;
    let chevron_w = 6.0;
    let pad_x = 10.0;
    let pill_w = (pad_x * 2.0 + text_w + chevron_gap + chevron_w).min(rect.w);
    let pill_h = 22.0;
    let pill_x = (rect.x + (rect.w - pill_w) / 2.0).round();
    let pill_r = Rect::new(pill_x, (cy - pill_h / 2.0).round(), pill_w, pill_h);

    // 2. 绘制左右对称 1px 柔和细分隔线，向中间折叠标签收束
    let line_col = ui::soft_divider(p);
    let line_gap = 8.0;
    let left_end = pill_r.x - line_gap;
    if left_end > rect.x + 4.0 {
        frame.rect_clipped(
            Rect::new(rect.x, cy.round(), left_end - rect.x, 1.0),
            0.0,
            line_col,
            clip,
        );
    }
    let right_start = pill_r.right() + line_gap;
    if rect.right() > right_start + 4.0 {
        frame.rect_clipped(
            Rect::new(right_start, cy.round(), rect.right() - right_start, 1.0),
            0.0,
            line_col,
            clip,
        );
    }

    // 3. 悬停时浮现克制圆角底色；绘制文字与展开/收起箭头
    if hovered {
        frame.rect_clipped(pill_r, pill_h / 2.0, p.hover, clip);
    }
    let fg = if hovered {
        p.text
    } else if expanded {
        p.text_muted
    } else {
        p.text_dim
    };
    let baseline = cy + (m.ascent - m.descent) / 2.0;
    let text_x = pill_r.x + pad_x;
    frame.text(font, (text_x, baseline), label, fg, clip);

    let dir = if expanded {
        Direction::Down
    } else {
        Direction::Right
    };
    icons::chevron(
        frame,
        (text_x + text_w + chevron_gap + chevron_w / 2.0, cy + 0.5),
        5.5,
        dir,
        fg,
        clip,
    );

    app.hits.agent.push(pill_r.intersect(clip), hit);
}

/// 格式化折叠条文案（如 `worked 22s`、`worked 1m 27s`、`worked 0.4s`，无耗时记录时回退步数）。
pub(super) fn format_worked_label(elapsed: Option<Duration>, step_count: usize) -> String {
    match elapsed {
        Some(d) if d.as_secs_f64() >= 60.0 => {
            let total = d.as_secs_f64().round() as u64;
            let mins = total / 60;
            let secs = total % 60;
            if secs == 0 {
                format!("worked {mins}m")
            } else {
                format!("worked {mins}m {secs}s")
            }
        }
        Some(d) if d.as_secs_f64() >= 1.0 => {
            format!("worked {}s", d.as_secs_f64().round() as u64)
        }
        Some(d) if d.as_millis() > 0 => {
            format!("worked {:.1}s", d.as_secs_f64().max(0.1))
        }
        _ => format!("worked · {step_count} 步"),
    }
}

/// 判断条目是否为值得展示/计数的有效前置工作步骤（排除纯空白占位）。
fn is_visible_work_entry(entry: &Entry) -> bool {
    match &entry.kind {
        EntryKind::User { .. } => false,
        EntryKind::Thought { elapsed: None, .. } => !entry.text.trim().is_empty(),
        EntryKind::Assistant { done_line: None } => !entry.text.trim().is_empty(),
        _ => true,
    }
}

/// 汇总前置思考条目的已知思考耗时作为回退时长。
fn sum_thought_elapsed(entries: &[Entry]) -> Option<Duration> {
    let total = entries
        .iter()
        .filter_map(|e| match &e.kind {
            EntryKind::Thought { elapsed, .. } => *elapsed,
            _ => None,
        })
        .fold(Duration::ZERO, |acc, d| acc.saturating_add(d));
    (total > Duration::ZERO).then_some(total)
}

/// 从 `done_line` 的 `·` 分段中回退解析回合总耗时（如 `28.5s`、`1m27s`）。
fn parse_done_line_duration(done_line: &str) -> Option<Duration> {
    for raw in done_line.split('·') {
        let seg = raw.trim();
        if seg.is_empty() || seg.starts_with("首字") || seg.contains("tok/s") {
            continue;
        }
        if let Some((m_part, s_part)) = seg.split_once('m')
            && let Some(s_num) = s_part.strip_suffix('s')
            && let (Ok(m), Ok(s)) = (m_part.parse::<u64>(), s_num.parse::<u64>())
        {
            return Some(Duration::from_secs(m * 60 + s));
        }
        if let Some(sec_str) = seg.strip_suffix('s')
            && !sec_str.ends_with('m')
            && let Ok(secs) = sec_str.parse::<f64>()
            && secs > 0.0
        {
            return Some(Duration::from_secs_f64(secs));
        }
    }
    None
}
