//! 【Winc Agent】【Goal 每轮章节分隔条】在每次长程目标自动续跑回合起点渲染紧凑克制的章节标记：
//! 左对齐圆角强调色微胶囊（含目标靶心矢量图标与「目标 · 第 N 轮」）、累计用量/时长与精简目标副信息，
//! 右侧延伸 1px 淡分隔线；支持悬停高亮、提示文案与单击直达 `/goal` 管理弹窗。

use std::sync::Arc;

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::format_short;

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::view::{truncate_end, ui_text_small};

/// Goal 每轮章节分隔条固定逻辑高度（逻辑像素）。
pub(super) const GOAL_TURN_ROW_H: f32 = 30.0;

/// 绘制单条长程目标自动续跑回合起点标记，并注册可点击胶囊热区。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `entry_id`: 时间线条目 ID
/// - `round`: 当前目标的 1-based 推进轮次号
/// - `objective`: 目标正文摘要
/// - `tokens_used`: 本轮开始前累计消耗 Token 数
/// - `token_budget`: 可选 Token 预算上限
/// - `time_used_seconds`: 本轮开始前累计推进时长（秒）
/// - `rect`: 绘制边界矩形
/// - `clip`: 裁剪区域
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_goal_turn_entry(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry_id: u64,
    round: u32,
    objective: &str,
    tokens_used: u64,
    token_budget: Option<u64>,
    time_used_seconds: u64,
    rect: Rect,
    clip: Rect,
) {
    let palette = Arc::clone(&app.palette);
    let p = &*palette;
    let hit = AgentHit::GoalTurnBadge(entry_id);
    let hovered = matches!(app.pointer.hover, Hover::Agent(h) if h == hit);

    let cy = rect.y + rect.h / 2.0;
    let font = Font::ui(app.fonts.ui_small);

    // 1. 左侧圆角目标轮次胶囊（靶心矢量图标 + 「目标 · 第 N 轮」）
    let label = format!("目标 · 第 {round} 轮");
    let label_w = frame.measure(font, &label);
    let pill_h = 22.0;
    let pill_w = (24.0 + label_w + 10.0).min(rect.w);
    let pill_r = Rect::new(rect.x.round(), (cy - pill_h / 2.0).round(), pill_w, pill_h);

    let bg_alpha = if hovered {
        if p.dark { 0.22 } else { 0.15 }
    } else if p.dark {
        0.13
    } else {
        0.08
    };
    let bd_alpha = if hovered {
        if p.dark { 0.44 } else { 0.34 }
    } else if p.dark {
        0.28
    } else {
        0.20
    };
    let pill_bg = ui::tinted_surface(p.editor_bg, p.accent, bg_alpha);
    let pill_bd = ui::tinted_surface(p.editor_bg, p.accent, bd_alpha);
    ui::draw_bordered_card(frame, pill_r, pill_h / 2.0, pill_bd, pill_bg, clip);

    agent_icons::goal_target(frame, (pill_r.x + 12.0, cy), p.accent, pill_r.intersect(clip));
    let shown_label = truncate_end(frame, &label, app.fonts.ui_small, (pill_r.w - 28.0).max(12.0));
    ui_text_small(
        frame,
        app,
        pill_r.x + 22.0,
        pill_r,
        &shown_label,
        p.accent,
        pill_r.intersect(clip),
    );
    app.hits.agent.push(pill_r.intersect(clip), hit);

    // 2. 胶囊右侧可选的累计用量/时长与精简目标摘要（按可用宽度自适应截断）
    let mut cursor_x = pill_r.right() + 8.0;
    let meta = format_goal_meta(tokens_used, token_budget, time_used_seconds);
    if !meta.is_empty() {
        let meta_w = frame.measure(font, &meta);
        if cursor_x + meta_w + 24.0 <= rect.right() {
            ui_text_small(frame, app, cursor_x, rect, &meta, p.text_muted, clip);
            cursor_x += meta_w + 8.0;
        }
    }

    let clean_obj: String = objective
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let min_rule_w = 24.0;
    let obj_budget = (rect.right() - cursor_x - min_rule_w - 8.0).min(rect.w * 0.42);
    if !clean_obj.is_empty() && obj_budget >= 48.0 {
        let shown_obj = truncate_end(frame, &clean_obj, app.fonts.ui_small, obj_budget);
        let obj_w = frame.measure(font, &shown_obj);
        if obj_w > 0.0 && cursor_x + obj_w + min_rule_w <= rect.right() {
            ui_text_small(frame, app, cursor_x, rect, &shown_obj, p.text_dim, clip);
            cursor_x += obj_w + 8.0;
        }
    }

    // 3. 尾部延伸 1px 淡分隔线至阅读列右缘，标明新一轮自主推进边界
    if rect.right() > cursor_x + 4.0 {
        frame.rect_clipped(
            Rect::new(cursor_x, cy.round(), rect.right() - cursor_x, 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
    }
}

/// 格式化目标累计 Token 用量、预算与耗时副信息（均为 0 时返回空串）。
fn format_goal_meta(tokens_used: u64, token_budget: Option<u64>, time_used_seconds: u64) -> String {
    let mut parts = Vec::new();
    match (tokens_used > 0, token_budget) {
        (true, Some(budget)) => {
            parts.push(format!(
                "{}/{}",
                format_short(tokens_used),
                format_short(budget)
            ));
        }
        (true, None) => {
            parts.push(format!("{} tok", format_short(tokens_used)));
        }
        (false, Some(budget)) => {
            parts.push(format!("0/{}", format_short(budget)));
        }
        (false, None) => {}
    }
    if time_used_seconds > 0 {
        parts.push(format_goal_elapsed(time_used_seconds));
    }
    parts.join(" · ")
}

/// 将累计推进秒数格式化为紧凑时长文本（如 `45s`、`1m 24s`、`2h 05m`）。
fn format_goal_elapsed(secs: u64) -> String {
    if secs >= 3600 {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{h}h {m:02}m")
    } else if secs >= 60 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    } else {
        format!("{secs}s")
    }
}
