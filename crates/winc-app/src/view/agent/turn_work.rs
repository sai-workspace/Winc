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

/// 单个可收起工作过程区间的分析结果（对应切片范围 `slice[start_idx..end_idx]`）。
pub(super) struct TurnWorkFold {
    /// 折叠段唯一标识（取该段锚点条目的 `Entry::id`，供展开态持久化与点击命中）
    pub(super) turn_id: u64,
    /// 折叠过程在当前回合切片内的起始下标（含）
    pub(super) start_idx: usize,
    /// 折叠过程在当前回合切片内的结束下标（不含）
    pub(super) end_idx: usize,
    /// 展示文案（如 `worked 22s`、`worked 1m 27s`）
    pub(super) label: String,
}

/// 单个已完成回合内的折叠计划（覆盖最终正文前置工作段与可选的正文后置收尾工具段）。
#[derive(Default)]
struct TurnWorkPlan {
    /// 最终助手正文（或工具结尾回合末尾结束行）之前的可收起工作过程
    leading: Option<TurnWorkFold>,
    /// 最终非空助手正文之后、回合结束边界之前的尾部工具工作过程（如先答复再调用 Code Mode 收尾）
    trailing: Option<TurnWorkFold>,
}

/// 【上下文压缩】【折叠分段】按分割线拆分 slice，返回相对于原回合的折叠区间。
/// `has_next_turn` 和 `next_is_steer` 描述下一轮输入，`transcript` 提供当前回合的完成状态。
pub(super) fn turn_work_folds<'a>(
    slice: &'a [Entry],
    has_next_turn: bool,
    next_is_steer: bool,
    transcript: &'a Transcript,
) -> impl Iterator<Item = TurnWorkFold> + 'a {
    // 1. 压缩本身不会结束回合，前半段仍需等到真实回复完成才能自动收起
    let finished = has_next_turn || slice.last().is_some_and(|last| {
        transcript.completed_turns.contains(&last.id)
            || matches!(&last.kind, EntryKind::Assistant { done_line: Some(line) } if !line.contains("已中断"))
    });
    let mut start = 0;
    slice
        .split(|entry| matches!(entry.kind, EntryKind::ContextCompacted))
        .flat_map(move |segment| {
            // 2. 保留分割线本身和每段最后的答复，文件改动仍按整个回合汇总
            let offset = start;
            let last = offset + segment.len() == slice.len();
            start += segment.len() + 1;
            let plan = inspect_turn_work(
                segment,
                if last { has_next_turn } else { finished },
                last && next_is_steer,
                transcript,
            )
            .unwrap_or_default();
            [plan.leading, plan.trailing]
                .into_iter()
                .flatten()
                .map(move |mut fold| {
                    fold.start_idx += offset;
                    fold.end_idx += offset;
                    fold
                })
        })
}

/// 判定单个回合切片是否已完成并包含可折叠的工作过程（兼容普通答复、`/goal` 多子回合与 Code Mode 工具结尾）。
///
/// 参数:
/// - `slice`: 当前回合条目切片（通常以 `EntryKind::User` 开头）
/// - `has_next_turn`: 后续是否已存在新一轮用户消息（历史已完成回合）
/// - `next_is_steer`: 后续边界是否为并发插话用户消息，插话前整个分段都属于本轮未闭合过程
/// - `transcript`: 当前会话记录（提供真实回合耗时与已完成回合集合）
///
/// 返回:
/// - 存在至少一段可折叠工作过程时返回 `Some(TurnWorkPlan)`，进行中、已中断或纯直答回合返回 `None`
fn inspect_turn_work(
    slice: &[Entry],
    has_next_turn: bool,
    next_is_steer: bool,
    transcript: &Transcript,
) -> Option<TurnWorkPlan> {
    if slice.is_empty() {
        return None;
    }
    let body_start = usize::from(slice[0].kind.is_turn_start());
    if body_start >= slice.len() {
        return None;
    }

    // 1. 并发插话边界前的整段都属于当前回合的中间过程（含末尾中间回复），统一收起为工作过程
    if next_is_steer {
        let pre_slice = &slice[body_start..];
        let step_count = pre_slice.iter().filter(|e| is_visible_work_entry(e)).count();
        if step_count == 0 {
            return None;
        }
        let elapsed = sum_turn_elapsed(pre_slice, transcript)
            .or_else(|| sum_done_line_durations(pre_slice))
            .or_else(|| sum_thought_elapsed(pre_slice));
        let turn_id = slice.last()?.id;
        return Some(TurnWorkPlan {
            leading: Some(TurnWorkFold {
                turn_id,
                start_idx: body_start,
                end_idx: slice.len(),
                label: format_worked_label(elapsed, step_count),
            }),
            trailing: None,
        });
    }

    // 2. 定位本轮最后一条非空助手正文与末尾结束行状态（被用户中断的回合保持展开便于排查）
    let final_prose_idx = (body_start..slice.len()).rev().find(|&i| {
        matches!(slice[i].kind, EntryKind::Assistant { .. }) && !slice[i].text.trim().is_empty()
    });
    let last_done_idx = (body_start..slice.len())
        .rev()
        .find(|&i| matches!(slice[i].kind, EntryKind::Assistant { done_line: Some(_) }));
    let cancelled_tail = last_done_idx.is_some_and(|i| match &slice[i].kind {
        EntryKind::Assistant { done_line: Some(dl) } => dl.contains("已中断"),
        _ => false,
    });
    if cancelled_tail {
        return None;
    }
    let tail_done_normal = last_done_idx.is_some();

    // 3. 存在最终非空助手正文时：分别检查前置工作过程与正文后置收尾工具段
    if let Some(prose_idx) = final_prose_idx {
        let final_id = slice[prose_idx].id;
        let prose_done_normal = slice[prose_idx..].iter().any(|e| match &e.kind {
            EntryKind::Assistant { done_line: Some(dl) } => !dl.contains("已中断"),
            _ => false,
        });
        let leading_completed =
            prose_done_normal || has_next_turn || transcript.completed_turns.contains(&final_id);

        let trailing = build_trailing_work_fold(
            slice,
            prose_idx,
            last_done_idx,
            has_next_turn,
            transcript,
        );

        let leading = if prose_idx > body_start && leading_completed {
            let pre_slice = &slice[body_start..prose_idx];
            let step_count = pre_slice.iter().filter(|e| is_visible_work_entry(e)).count();
            if step_count > 0 {
                let elapsed = if trailing.is_none() {
                    sum_turn_elapsed(&slice[body_start..=prose_idx], transcript)
                        .or_else(|| sum_done_line_durations(&slice[body_start..]))
                        .or_else(|| sum_thought_elapsed(pre_slice))
                } else {
                    let prose_has_own_done = matches!(
                        slice[prose_idx].kind,
                        EntryKind::Assistant { done_line: Some(_) }
                    );
                    if prose_has_own_done {
                        sum_turn_elapsed(&slice[body_start..=prose_idx], transcript)
                            .or_else(|| sum_done_line_durations(&slice[body_start..=prose_idx]))
                            .or_else(|| sum_thought_elapsed(pre_slice))
                    } else {
                        sum_thought_elapsed(pre_slice)
                    }
                };
                Some(TurnWorkFold {
                    turn_id: final_id,
                    start_idx: body_start,
                    end_idx: prose_idx,
                    label: format_worked_label(elapsed, step_count),
                })
            } else {
                None
            }
        } else {
            None
        };

        return (leading.is_some() || trailing.is_some())
            .then_some(TurnWorkPlan { leading, trailing });
    }

    // 4. 无非空助手正文的纯工具/思考回合：仅当已正常完成（含结束行、后续回合或历史恢复标记）时收起
    let tail_id = slice.last()?.id;
    let (end_idx, turn_id) = if let Some(di) = last_done_idx {
        (di, slice[di].id)
    } else if has_next_turn || transcript.completed_turns.contains(&tail_id) {
        (slice.len(), tail_id)
    } else {
        return None;
    };
    if !tail_done_normal && !has_next_turn && !transcript.completed_turns.contains(&tail_id) {
        return None;
    }
    if end_idx <= body_start {
        return None;
    }
    let pre_slice = &slice[body_start..end_idx];
    let step_count = pre_slice.iter().filter(|e| is_visible_work_entry(e)).count();
    if step_count == 0 {
        return None;
    }
    let elapsed = sum_turn_elapsed(&slice[body_start..], transcript)
        .or_else(|| sum_done_line_durations(&slice[body_start..]))
        .or_else(|| sum_thought_elapsed(pre_slice));
    Some(TurnWorkPlan {
        leading: Some(TurnWorkFold {
            turn_id,
            start_idx: body_start,
            end_idx,
            label: format_worked_label(elapsed, step_count),
        }),
        trailing: None,
    })
}

/// 检查最终非空正文之后是否存在已完结的尾部工具/思考过程，并构造对应 `worked` 折叠段。
fn build_trailing_work_fold(
    slice: &[Entry],
    prose_idx: usize,
    last_done_idx: Option<usize>,
    has_next_turn: bool,
    transcript: &Transcript,
) -> Option<TurnWorkFold> {
    let start_idx = prose_idx + 1;
    if start_idx >= slice.len() {
        return None;
    }
    let tail_id = slice.last()?.id;
    // 仅当尾部本身已正常闭合（后方存在独立结束行、后续回合或历史加载完成标记）才收起，绝不误吞进行中的续跑步骤
    let (end_idx, turn_id) = if let Some(di) = last_done_idx
        && di > prose_idx
    {
        (di, slice[di].id)
    } else if has_next_turn || transcript.completed_turns.contains(&tail_id) {
        (slice.len(), tail_id)
    } else {
        return None;
    };
    if end_idx <= start_idx {
        return None;
    }
    let post_work = &slice[start_idx..end_idx];
    let step_count = post_work.iter().filter(|e| is_visible_work_entry(e)).count();
    if step_count == 0 {
        return None;
    }
    let elapsed = sum_turn_elapsed(&slice[start_idx..], transcript)
        .or_else(|| sum_done_line_durations(&slice[start_idx..]))
        .or_else(|| sum_thought_elapsed(post_work));
    Some(TurnWorkFold {
        turn_id,
        start_idx,
        end_idx,
        label: format_worked_label(elapsed, step_count),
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

    // 1. 左对齐计算交互胶囊几何（贴齐正文列左缘，与思考/探索/编辑行保持同一视觉起始轴线）
    let chevron_gap = 6.0;
    let chevron_w = 6.0;
    let pad_l = 4.0;
    let pad_r = 8.0;
    let pill_w = (pad_l + text_w + chevron_gap + chevron_w + pad_r).min(rect.w);
    let pill_h = 22.0;
    let pill_x = rect.x.round();
    let pill_r = Rect::new(pill_x, (cy - pill_h / 2.0).round(), pill_w, pill_h);

    // 2. 在折叠标签右侧绘制柔和 1px 细分隔线，向阅读列右缘延伸
    let line_col = ui::soft_divider(p);
    let right_start = pill_r.right() + 8.0;
    if rect.right() > right_start + 4.0 {
        frame.rect_clipped(
            Rect::new(right_start, cy.round(), rect.right() - right_start, 1.0),
            0.0,
            line_col,
            clip,
        );
    }

    // 3. 悬停时浮现克制圆角底色；左对齐绘制文字与展开/收起箭头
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
    let text_x = pill_r.x + pad_l;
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
        EntryKind::User { .. } | EntryKind::GoalTurn { .. } | EntryKind::ContextCompacted => false,
        EntryKind::Thought { elapsed: None, .. } => !entry.text.trim().is_empty(),
        EntryKind::Assistant { done_line: None } => !entry.text.trim().is_empty(),
        _ => true,
    }
}

/// 汇总区间内各已完成子回合的真实耗时记录（支持 `/goal` 多段续跑累计展示）。
fn sum_turn_elapsed(entries: &[Entry], transcript: &Transcript) -> Option<Duration> {
    let total = entries
        .iter()
        .filter_map(|e| transcript.turn_elapsed.get(&e.id).copied())
        .fold(Duration::ZERO, |acc, d| acc.saturating_add(d));
    (total > Duration::ZERO).then_some(total)
}

/// 汇总区间内所有正常结束行 `done_line` 中的耗时段作为回退总耗时。
fn sum_done_line_durations(entries: &[Entry]) -> Option<Duration> {
    let total = entries
        .iter()
        .filter_map(|e| match &e.kind {
            EntryKind::Assistant { done_line: Some(dl) } if !dl.contains("已中断") => {
                parse_done_line_duration(dl)
            }
            _ => None,
        })
        .fold(Duration::ZERO, |acc, d| acc.saturating_add(d));
    (total > Duration::ZERO).then_some(total)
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
