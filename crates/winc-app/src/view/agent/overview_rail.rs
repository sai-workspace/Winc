//! 【Winc Agent】【左侧消息跳转轨道视图】参考 Codex 桌面版与 `sai/web` 左侧消息概览细节点：
//! - 在时间线左侧垂直居中排布极简水平刻度线，对应每一轮用户消息锚点；
//! - 当前视口所处轮次以强调色加长高亮，悬停任意刻度即在右侧浮现柔和摘要卡片（状态、用户标题、助手摘要、关联文件标签）；
//! - 点击刻度退出自动跟随并平滑滚动至该轮用户消息，窄停靠栏自动隐藏。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind};

use super::icons as agent_icons;
use super::markdown::wrap_text_lines;
use super::overview_model::{
    OverviewTurnItem, OverviewTurnStatus, build_overview_item_for_tick, collect_overview_ticks,
    evenly_spaced_position, preview_viewport_shift, resolve_active_tick_index,
};
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::theme::Palette;
use crate::view::{truncate_end, ui_text_small};

/// 展示左侧概览轨道所需的最小时间线宽度（窄停靠栏自动隐藏以保留正文空间）。
pub(super) const MIN_RAIL_TIMELINE_W: f32 = 540.0;
/// 展示左侧概览轨道所需的最小时间线高度。
const MIN_RAIL_TIMELINE_H: f32 = 120.0;
/// 轨道激活时在中等宽屏下预留的对称左右避让留白（宽屏 >= 814px 时与默认 14px 居中列完全重合）。
pub(super) const RAIL_CLEARANCE_PAD: f32 = 34.0;
/// 轨道距时间线左边界的水平留白。
const RAIL_LEFT_OFFSET: f32 = 8.0;
/// 轨道单刻度可悬停/点击的横向宽度。
const RAIL_W: f32 = 22.0;
/// 轨道上下内缩边距。
const TRACK_INSET: f32 = 8.0;
/// 相邻刻度之间的优选垂直间距。
const PREFERRED_GAP: f32 = 14.0;
/// 轨道纵向展开的最大高度（超出后自动等比压缩间距）。
const MAX_RAIL_H: f32 = 220.0;

/// 判断当前时间线布局是否需要为左侧用户消息跳转轨道预留横向避让留白。
///
/// 参数:
/// - `entries`: 当前会话条目切片
/// - `timeline_rect`: 时间线可视区域
///
/// 返回:
/// - 当可视区尺寸足够且存在用户消息时返回 `true`
pub(super) fn should_reserve_rail_clearance(entries: &[Entry], timeline_rect: Rect) -> bool {
    if timeline_rect.w < MIN_RAIL_TIMELINE_W || timeline_rect.h < MIN_RAIL_TIMELINE_H {
        return false;
    }
    entries.iter().any(|e| matches!(e.kind, EntryKind::User { .. }))
}

/// 在时间线左侧垂直居中绘制用户消息跳转刻度轨道，并在悬停时展示柔和摘要卡片。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 时间线可视区域
/// - `entries`: 当前会话条目快照
/// - `anchors`: 本帧排版得到的 `(用户条目 ID, content_top)` 锚点列表
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `max_scroll`: 当前时间线最大可滚动距离
pub(super) fn draw_overview_rail(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    entries: &[Entry],
    anchors: &[(u64, f32)],
    scroll: f32,
    max_scroll: f32,
) {
    // 1. 【Winc Agent】【消息速览】单轮和短会话也按实际提问数量绘制刻度
    if rect.w < MIN_RAIL_TIMELINE_W || rect.h < MIN_RAIL_TIMELINE_H {
        return;
    }
    let ticks = collect_overview_ticks(entries, anchors, app.agent.busy);
    if ticks.is_empty() {
        return;
    }

    // 2. 缓存每轮精确跳转纵坐标供点击命中后触发平滑滚动
    app.hits.agent.overview_targets.clear();
    app.hits
        .agent
        .overview_targets
        .extend(ticks.iter().map(|it| it.content_top));

    let active_idx = if app.agent.auto_follow || (max_scroll > 0.0 && scroll >= max_scroll - 0.5) {
        ticks.len() - 1
    } else {
        resolve_active_tick_index(&ticks, scroll, rect.h)
    };
    let hovered_idx = if app.agent.modal.is_none() {
        match app.pointer.hover {
            Hover::Agent(AgentHit::OverviewTick(i)) if i < ticks.len() => Some(i),
            _ => None,
        }
    } else {
        None
    };

    // 3. 计算轨道居中几何范围与均匀分布间距
    let rail_x = (rect.x + RAIL_LEFT_OFFSET).round();
    let max_rail_h = (rect.h - 96.0).clamp(48.0, MAX_RAIL_H);
    let ideal_h = (ticks.len() - 1) as f32 * PREFERRED_GAP + TRACK_INSET * 2.0;
    let rail_h = ideal_h.clamp(32.0, max_rail_h);
    let rail_y = (rect.y + (rect.h - rail_h) / 2.0).round();
    let track_h = (rail_h - TRACK_INSET * 2.0).max(0.0);
    let gap = PREFERRED_GAP.min(track_h / (ticks.len() - 1).max(1) as f32);
    let hit_h = gap.max(1.0);

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let mut hovered_tick_y = None;

    // 4. 逐项绘制左侧极简水平刻度并注册交互命中区
    for (idx, tick) in ticks.iter().enumerate() {
        let tick_y = (rail_y
            + TRACK_INSET
            + evenly_spaced_position(idx, ticks.len(), track_h, PREFERRED_GAP))
        .round();
        let hit_r = Rect::new(rail_x, (tick_y - hit_h / 2.0).round(), RAIL_W, hit_h);
        app.hits
            .agent
            .push(hit_r.intersect(rect), AgentHit::OverviewTick(idx));

        let is_hovered = hovered_idx == Some(idx);
        let is_active = idx == active_idx;
        if is_hovered {
            hovered_tick_y = Some(tick_y);
        }

        let (bar_w, bar_h, bar_col) = if is_active {
            (16.0_f32, 3.0_f32, p.accent)
        } else if is_hovered {
            (13.5, 2.0, p.text_muted)
        } else if tick.status == OverviewTurnStatus::Running {
            (10.0, 1.6, p.accent.alpha(0.55))
        } else {
            let alpha = if p.dark { 0.50 } else { 0.42 };
            (8.0, 1.5, p.text_dim.alpha(alpha))
        };

        let bar = Rect::new(rail_x + 4.0, tick_y - bar_h / 2.0, bar_w, bar_h);
        frame.rect_clipped(bar, bar_h / 2.0, bar_col, rect);
    }

    // 5. 仅在悬停任一刻标时才按需计算该单轮摘要与文件标签并在右侧绘制预览卡
    if let (Some(h_idx), Some(tick_y)) = (hovered_idx, hovered_tick_y) {
        let item =
            build_overview_item_for_tick(entries, ticks[h_idx], &app.agent.transcript, app.agent.busy);
        draw_preview_card(
            app,
            frame,
            rect,
            rail_x + RAIL_W + 8.0,
            tick_y,
            &item,
            h_idx == active_idx,
        );
    }
}

/// 在悬停刻度右侧绘制浮起摘要预览卡片（展示轮次状态、用户提问标题、助手回复摘要与关联文件标签）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 时间线可视区域（用于边缘防裁切平移）
/// - `card_x`: 预览卡片左边界横坐标
/// - `tick_y`: 当前悬停刻度的垂直中心坐标
/// - `item`: 对应轮次的概览条目
/// - `is_active`: 该轮是否为当前视口所在轮次
fn draw_preview_card(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    card_x: f32,
    tick_y: f32,
    item: &OverviewTurnItem,
    is_active: bool,
) {
    let p = &*app.palette;
    let card_w = (rect.right() - card_x - 16.0).clamp(196.0, 316.0);
    let inner_w = (card_w - 24.0).max(80.0);

    // 1. 预计算最多 3 行助手摘要与卡片总高度
    let raw_lines = if item.summary.trim().is_empty() {
        std::sync::Arc::new(Vec::new())
    } else {
        wrap_text_lines(frame, &item.summary, app.fonts.ui_small, inner_w)
    };
    let mut summary_lines: Vec<String> = raw_lines.iter().take(3).cloned().collect();
    if raw_lines.len() > 3
        && let Some(last) = summary_lines.last_mut()
    {
        let with_ellipsis = format!("{last}…");
        *last = truncate_end(frame, &with_ellipsis, app.fonts.ui_small, inner_w).into_owned();
    }

    let pad_y = 10.0;
    let meta_h = 16.0;
    let title_h = 19.0;
    let line_h = 16.0;
    let mut card_h = pad_y + meta_h + 4.0 + title_h + pad_y;
    if !summary_lines.is_empty() {
        card_h += 4.0 + summary_lines.len() as f32 * line_h;
    }
    if !item.tags.is_empty() {
        card_h += 7.0 + 18.0;
    }

    // 2. 垂直居中于悬停刻度，靠近时间线上下沿时自动向内平移防裁切
    let raw_top = (tick_y - card_h / 2.0).round();
    let shift = preview_viewport_shift(raw_top, raw_top + card_h, rect.y, rect.bottom(), 8.0);
    let card = Rect::new(card_x.round(), (raw_top + shift).round(), card_w, card_h);
    ui::draw_elevated_card(
        frame,
        card,
        ui::RADIUS_SURFACE,
        ui::hairline(p),
        ui::elevated_surface(p),
        p.shadow,
        rect,
    );

    let x = card.x + 12.0;
    let mut y = card.y + pad_y;

    // 3. 顶部元信息行：语义状态圆点 + 轮次状态（左）+ 回合时间与当前位置（右）
    let meta_r = Rect::new(x, y, inner_w, meta_h);
    let (status_lbl, status_col) = status_meta(p, item.status);
    agent_icons::status_dot(frame, (x + 3.0, meta_r.y + meta_h / 2.0), 2.5, status_col, card);

    let small_font = Font::ui(app.fonts.ui_small);
    let active_txt = is_active.then_some("当前位置");
    let active_w = active_txt.map_or(0.0, |s| frame.measure(small_font, s));
    let time_txt = item.finished_at.as_deref();
    let time_w = time_txt.map_or(0.0, |s| frame.measure(small_font, s));
    let right_gap = if active_txt.is_some() && time_txt.is_some() {
        8.0
    } else {
        0.0
    };
    let right_content_w = active_w + right_gap + time_w;
    let right_w = if right_content_w > 0.0 {
        right_content_w + 8.0
    } else {
        0.0
    };
    let left_raw = format!("第 {} 轮 · {status_lbl}", item.turn_index);
    let left_txt = truncate_end(
        frame,
        &left_raw,
        app.fonts.ui_small,
        (inner_w - right_w - 12.0).max(40.0),
    );
    ui_text_small(frame, app, x + 10.0, meta_r, &left_txt, p.text_dim, card);
    let mut right_cursor = x + inner_w;
    if let Some(rt) = active_txt {
        let rx = (right_cursor - active_w).max(x + 12.0);
        ui_text_small(
            frame,
            app,
            rx,
            meta_r,
            rt,
            p.accent,
            card,
        );
        right_cursor = rx - right_gap;
    }
    if let Some(finished_at) = time_txt {
        let rx = (right_cursor - time_w).max(x + 12.0);
        ui_text_small(frame, app, rx, meta_r, finished_at, p.text_dim, card);
    }
    y += meta_h + 4.0;

    // 4. 加粗单行用户提问标题
    let title_font = Font::ui(app.fonts.ui).bold();
    let title_txt = truncate_end(frame, &item.title, title_font.size, inner_w);
    let title_r = Rect::new(x, y, inner_w, title_h);
    let base_y = title_r.y + (title_r.h + title_font.size * 0.72) / 2.0;
    frame.text(title_font, (x, base_y), &title_txt, p.text, card);
    y += title_h;

    // 5. 助手回复多行纯文本摘要（至多 3 行）
    if !summary_lines.is_empty() {
        y += 4.0;
        for line in &summary_lines {
            let lr = Rect::new(x, y, inner_w, line_h);
            ui_text_small(frame, app, x, lr, line, p.text_muted, card);
            y += line_h;
        }
    }

    // 6. 底部关联文件微胶囊标签行（至多 4 个，超长溢出时显示 `+N`）
    if !item.tags.is_empty() {
        y += 7.0;
        let tag_cy = y + 9.0;
        let mut tx = x;
        let max_x = x + inner_w;
        let mut shown = 0usize;
        for (idx, tag) in item.tags.iter().enumerate() {
            let remaining_after = item.tags.len() - idx - 1 + item.hidden_tag_count;
            let reserve_overflow = if remaining_after > 0 { 30.0 } else { 0.0 };
            let avail = max_x - tx - reserve_overflow;
            if avail < 36.0 && shown > 0 {
                break;
            }
            let lbl = truncate_end(frame, tag, app.fonts.ui_small, (avail - 12.0).max(24.0));
            let next_x = ui::draw_pill_badge(
                app,
                frame,
                tx,
                tag_cy,
                &lbl,
                p.group_bg,
                None,
                p.text_dim,
                card,
            );
            tx = next_x + 5.0;
            shown += 1;
        }
        let hidden = (item.tags.len() - shown) + item.hidden_tag_count;
        if hidden > 0 && tx + 22.0 <= max_x + 2.0 {
            let more = format!("+{hidden}");
            ui::draw_pill_badge(
                app,
                frame,
                tx,
                tag_cy,
                &more,
                p.group_bg,
                None,
                p.text_dim,
                card,
            );
        }
    }
}

/// 返回轮次状态对应的中文展示文案与语义颜色。
fn status_meta(p: &Palette, status: OverviewTurnStatus) -> (&'static str, Color) {
    match status {
        OverviewTurnStatus::Running => ("进行中", p.accent),
        OverviewTurnStatus::Completed => ("已完成", p.git_added),
        OverviewTurnStatus::Failed => ("运行失败", p.error),
    }
}
