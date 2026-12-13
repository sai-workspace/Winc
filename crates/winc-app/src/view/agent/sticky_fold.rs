//! 【Winc Agent】【超长展开块吸顶折叠标题栏】参考 CSS `position: sticky` 吸顶交互：
//! - 当用户向下滚动浏览超长思考、展开工具卡片、探索聚合组、工作过程（`worked Xs`）或超长用户消息时，
//!   将当前所处最内层展开块的标题栏稳固粘滞于时间线顶沿（若有顶部近期提问条则紧贴其下方），
//!   随内容滚近底边平滑向上推离；
//! - 点击悬浮标题栏即可一步收起该块并将视口平滑锚定回该块原位，无需回滚半屏寻找收起按钮；
//! - 严格对齐居中正文阅读列宽，克制 28px 高度、统一 1px 细描边与原生矢量图标，无 Emoji 与左侧异色竖边。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::transcript::{EntryKind, ThoughtDisplay};

use super::entry_rows::user_bubble_max_w;
use super::icons as agent_icons;
use super::rows::RenderUnit;
use super::sticky_fold_meta::{StickyFoldIcon, resolve_sticky_fold_meta};
use super::tool_cards::{
    collect_expanded_read_group_child_spans, is_tool_open, tool_args_from_entry,
};
use super::ui;
use super::user_rich_cache::get_or_layout_user_bubble;
use crate::app::agent::AgentHit;
use crate::app::agent::fold_state::{StickyFoldAction, StickyFoldTarget};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::Palette;
use crate::view::{truncate_end, ui_text_small};

/// 吸顶折叠标题栏固定逻辑高度（紧凑克制，略低于 32px 的顶部提问条以形成主次层级）。
pub(super) const STICKY_FOLD_BAR_H: f32 = 28.0;
/// 吸顶折叠标题栏圆角半径（逻辑像素）。
const STICKY_FOLD_RADIUS: f32 = 8.5;
/// 吸顶折叠标题栏底边向下的柔和渐隐带高度（逻辑像素）。
const STICKY_FOLD_FADE_H: f32 = 6.0;
/// 触发吸顶折叠标题栏的最小展开块高度（短块无需悬浮吸顶，避免视觉干扰）。
pub(super) const MIN_STICKY_BLOCK_H: f32 = 200.0;
/// 无近期提问条时允许渲染吸顶折叠栏的最小时间线高度。
const MIN_VIEWPORT_H: f32 = 160.0;
/// 存在近期提问条时叠加第二条吸顶折叠栏所需的最小时间线高度（避免小窗口遮挡正文）。
const MIN_VIEWPORT_WITH_PROMPT_H: f32 = 200.0;
/// 允许渲染吸顶折叠栏所需的最小可滚余量。
const MIN_SCROLL_OVERFLOW: f32 = 12.0;

/// 单个可收起超长展开块在时间线内容坐标系中的纵向跨度（纯值拷贝类型，零堆分配）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct StickyFoldSpan {
    /// 对应 `units` 中的单元下标
    pub(super) unit_idx: usize,
    /// 点击吸顶栏时触发的收起动作
    pub(super) action: StickyFoldAction,
    /// 内容块顶部在内容坐标系中的纵坐标
    pub(super) content_top: f32,
    /// 内容块底部在内容坐标系中的纵坐标
    pub(super) content_bottom: f32,
    /// 嵌套层级（`0` = `worked Xs`，`1` = 顶层思考/工具/探索组/用户气泡/改动/计划，`2` = 探索组内展开子项）
    pub(super) depth: u8,
}

/// 经吸顶范围与嵌套优先级筛选后的唯一吸顶定位结果。
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ResolvedStickyFold {
    /// 胜出的目标展开块跨度
    pub(super) span: StickyFoldSpan,
    /// 粘滞条顶部在内容坐标系中的实际纵坐标（临近块底时自动随底边向上推离）
    pub(super) pinned_content_y: f32,
}

/// 单遍扫描本帧时间线渲染单元，收集全部高度达标的展开可折叠块跨度（零字符串分配）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧（仅在命中探索组展开子项或展开长用户气泡时复用测量缓存）
/// - `units`: 本帧时间线渲染单元切片
/// - `unit_tops`: 各单元在内容坐标系中的顶部纵坐标（与 `units` 一一对应）
/// - `heights`: 各单元逻辑高度（与 `units` 一一对应）
/// - `content_w`: 居中阅读列宽度
///
/// 返回:
/// - 满足最小高度阈值的展开块跨度列表
pub(super) fn collect_sticky_fold_spans(
    app: &App,
    frame: &mut Frame<'_>,
    units: &[RenderUnit<'_>],
    unit_tops: &[f32],
    heights: &[f32],
    content_w: f32,
) -> Vec<StickyFoldSpan> {
    let mut spans = Vec::new();
    let mut child_buf: Vec<(u64, f32, f32)> = Vec::new();

    for (idx, unit) in units.iter().enumerate() {
        let top = unit_tops[idx];
        let h = heights[idx];
        match unit {
            RenderUnit::TurnWorkToggle {
                turn_id,
                expanded: true,
                child_units,
                ..
            } => {
                // 1. 已展开的 `worked Xs` 覆盖其后连续 `child_units` 个工作单元，层级为 0（最外层）
                let end_idx = (idx + *child_units).min(units.len().saturating_sub(1));
                let mut bottom = top + h;
                for j in (idx + 1)..=end_idx {
                    if heights[j] > 0.5 {
                        bottom = bottom.max(unit_tops[j] + heights[j]);
                    }
                }
                if bottom - top >= MIN_STICKY_BLOCK_H {
                    spans.push(StickyFoldSpan {
                        unit_idx: idx,
                        action: StickyFoldAction::TurnWork(*turn_id),
                        content_top: top,
                        content_bottom: bottom,
                        depth: 0,
                    });
                }
            }
            RenderUnit::ReadGroup { group_id, entries } => {
                if h < MIN_STICKY_BLOCK_H || !app.agent.expanded_read_groups.contains(group_id) {
                    continue;
                }
                // 2. 展开探索聚合组作为层级 1；其内部超长展开子文件进一步登记为层级 2
                spans.push(StickyFoldSpan {
                    unit_idx: idx,
                    action: StickyFoldAction::ReadGroup(*group_id),
                    content_top: top,
                    content_bottom: top + h,
                    depth: 1,
                });
                child_buf.clear();
                collect_expanded_read_group_child_spans(
                    app,
                    frame,
                    entries,
                    top,
                    content_w,
                    MIN_STICKY_BLOCK_H,
                    &mut child_buf,
                );
                for &(child_id, child_top, child_bottom) in &child_buf {
                    spans.push(StickyFoldSpan {
                        unit_idx: idx,
                        action: StickyFoldAction::Tool(child_id),
                        content_top: child_top,
                        content_bottom: child_bottom,
                        depth: 2,
                    });
                }
            }
            RenderUnit::TurnChangedFiles { turn_id, .. } => {
                if h >= MIN_STICKY_BLOCK_H && app.agent.fold_state.is_turn_changes_expanded(*turn_id)
                {
                    spans.push(StickyFoldSpan {
                        unit_idx: idx,
                        action: StickyFoldAction::TurnChanges(*turn_id),
                        content_top: top,
                        content_bottom: top + h,
                        depth: 1,
                    });
                }
            }
            RenderUnit::PlanUpdate { entry, .. } => {
                if h >= MIN_STICKY_BLOCK_H && app.agent.expanded_plans.contains(&entry.id) {
                    spans.push(StickyFoldSpan {
                        unit_idx: idx,
                        action: StickyFoldAction::Plan(entry.id),
                        content_top: top,
                        content_bottom: top + h,
                        depth: 1,
                    });
                }
            }
            RenderUnit::Single(entry) => {
                if h < MIN_STICKY_BLOCK_H {
                    continue;
                }
                match &entry.kind {
                    EntryKind::Thought { display, .. } => {
                        let expanded = app.agent.expanded_thoughts.contains(&entry.id)
                            || *display == ThoughtDisplay::Expanded;
                        if expanded && !entry.text.trim().is_empty() {
                            spans.push(StickyFoldSpan {
                                unit_idx: idx,
                                action: StickyFoldAction::Thought(entry.id),
                                content_top: top,
                                content_bottom: top + h,
                                depth: 1,
                            });
                        }
                    }
                    EntryKind::Tool { .. } => {
                        if let Some(args) = tool_args_from_entry(entry)
                            && is_tool_open(app, &args)
                        {
                            spans.push(StickyFoldSpan {
                                unit_idx: idx,
                                action: StickyFoldAction::Tool(entry.id),
                                content_top: top,
                                content_bottom: top + h,
                                depth: 1,
                            });
                        }
                    }
                    EntryKind::User { images } => {
                        if app.agent.fold_state.is_user_bubble_expanded(entry.id) {
                            let max_bw = user_bubble_max_w(content_w);
                            let inner_w = (max_bw - 28.0).max(40.0);
                            let rich = get_or_layout_user_bubble(
                                app,
                                frame,
                                entry.id,
                                &entry.text,
                                images.len(),
                                inner_w,
                                true,
                            );
                            if rich.collapsible {
                                spans.push(StickyFoldSpan {
                                    unit_idx: idx,
                                    action: StickyFoldAction::UserBubble(entry.id),
                                    content_top: top,
                                    content_bottom: top + h,
                                    depth: 1,
                                });
                            }
                        }
                    }
                    EntryKind::Plan { .. } if app.agent.expanded_plans.contains(&entry.id) => {
                        spans.push(StickyFoldSpan {
                            unit_idx: idx,
                            action: StickyFoldAction::Plan(entry.id),
                            content_top: top,
                            content_bottom: top + h,
                            depth: 1,
                        });
                    }
                    _ => {}
                }
            }
            RenderUnit::TurnWorkToggle {
                expanded: false, ..
            } => {}
        }
    }

    spans
}

/// 根据当前滚动偏移与吸顶停靠偏移量，筛选唯一应当粘滞的展开块并计算平滑推离纵坐标。
///
/// 规则：
/// 1. 仅当展开块总高不低于 `MIN_STICKY_BLOCK_H`、原标题已滚过吸顶基准线且主体仍在视口内时激活；
/// 2. 多个嵌套展开块同时满足条件时，始终优先展示最内层（`depth` 最大，同层取更靠后的块）；
/// 3. 临近展开块底部时，通过 `min(sticky_line, content_bottom - STICKY_FOLD_BAR_H - 6.0)` 平滑向上推离。
///
/// 参数:
/// - `spans`: 本帧全部达标展开块跨度
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `base_offset`: 吸顶栏相对时间线顶沿的基准停靠偏移（逻辑像素）
///
/// 返回:
/// - 存在待粘滞展开块时返回 `Some(ResolvedStickyFold)`，否则返回 `None`
pub(super) fn resolve_sticky_fold(
    spans: &[StickyFoldSpan],
    scroll: f32,
    base_offset: f32,
) -> Option<ResolvedStickyFold> {
    if scroll <= 2.0 || spans.is_empty() {
        return None;
    }
    let sticky_line = scroll + base_offset;
    let mut best: Option<StickyFoldSpan> = None;

    for &span in spans {
        if span.content_bottom - span.content_top < MIN_STICKY_BLOCK_H {
            continue;
        }
        // 1. 原标题必须已滚出吸顶基准线上方至少 2px，且块底仍低于基准线至少 12px 才显示吸顶栏
        if span.content_top >= sticky_line - 2.0 || span.content_bottom <= sticky_line + 12.0 {
            continue;
        }
        // 2. 嵌套优先级：内层优先（depth 更大），同层优先取 content_top 更靠后的块
        let take = match best {
            None => true,
            Some(prev) => {
                span.depth > prev.depth
                    || (span.depth == prev.depth && span.content_top >= prev.content_top)
            }
        };
        if take {
            best = Some(span);
        }
    }

    let span = best?;
    let max_pin_y = span.content_bottom - STICKY_FOLD_BAR_H - 6.0;
    let pinned_content_y = sticky_line.min(max_pin_y);
    Some(ResolvedStickyFold {
        span,
        pinned_content_y,
    })
}

/// 在时间线顶部绘制超长展开块吸顶折叠标题栏（位于近期提问条之下或独立占顶），返回实际占用的底部偏移高度。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 时间线可视区域
/// - `col_x`: 居中阅读列左边界
/// - `content_w`: 居中阅读列宽度
/// - `units`: 本帧时间线渲染单元切片
/// - `spans`: 本帧收集的展开块跨度列表
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `max_scroll`: 当前时间线最大可滚距离
/// - `prompt_h`: 上方近期提问吸顶条占据的高度（无提问条时为 `0.0`）
///
/// 返回:
/// - 吸顶折叠栏底边相对 `rect.y` 的逻辑偏移量；未显示时返回 `0.0`
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_sticky_fold_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    col_x: f32,
    content_w: f32,
    units: &[RenderUnit<'_>],
    spans: &[StickyFoldSpan],
    scroll: f32,
    max_scroll: f32,
    prompt_h: f32,
) -> f32 {
    app.hits.agent.sticky_fold = None;
    let min_h = if prompt_h > 0.0 {
        MIN_VIEWPORT_WITH_PROMPT_H
    } else {
        MIN_VIEWPORT_H
    };
    if rect.h < min_h || max_scroll <= MIN_SCROLL_OVERFLOW || content_w < 120.0 {
        return 0.0;
    }

    let base_offset = if prompt_h > 0.0 {
        prompt_h + 4.0
    } else {
        super::sticky_prompt::STICKY_TOP_GAP
    };
    let Some(resolved) = resolve_sticky_fold(spans, scroll, base_offset) else {
        return 0.0;
    };
    let Some(meta) = resolve_sticky_fold_meta(
        app,
        frame,
        units,
        resolved.span.unit_idx,
        resolved.span.action,
        content_w,
    ) else {
        return 0.0;
    };

    // 1. 裁剪带限定于近期提问条正下方，使临近块底向上推离时自然滑入提问条背后不重叠
    let clip_top = if prompt_h > 0.0 {
        (rect.y + prompt_h).round()
    } else {
        rect.y
    };
    let fold_clip = Rect::new(rect.x, clip_top, rect.w, (rect.bottom() - clip_top).max(0.0));
    if fold_clip.h < 12.0 {
        return 0.0;
    }

    let bar_x = col_x.round().max(rect.x + 8.0);
    let bar_right = (col_x + content_w).round().min(rect.right() - 8.0);
    let bar_w = (bar_right - bar_x).max(120.0);
    let bar_y = (rect.y + resolved.pinned_content_y - scroll).round();
    let bar = Rect::new(bar_x, bar_y, bar_w, STICKY_FOLD_BAR_H);
    let visible_bar = bar.intersect(fold_clip);
    if visible_bar.h <= 4.0 {
        return 0.0;
    }

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hovered = matches!(app.pointer.hover, Hover::Agent(AgentHit::StickyFoldCollapse));

    // 2. 顶部防漏缝遮罩与底边 3 阶柔和渐隐带（严格收拢在正文阅读列宽内）
    let mask_h = (bar.y + STICKY_FOLD_RADIUS - fold_clip.y).max(0.0);
    if mask_h > 0.5 {
        let mask_r = Rect::new(
            (bar.x - 2.0).max(rect.x),
            fold_clip.y,
            (bar.w + 4.0).min(rect.w),
            mask_h,
        );
        frame.rect_clipped(mask_r, 0.0, p.editor_bg, fold_clip);
    }
    let fade_steps: [(f32, f32); 3] = if p.dark {
        [(0.0, 0.40), (2.0, 0.18), (4.0, 0.05)]
    } else {
        [(0.0, 0.48), (2.0, 0.22), (4.0, 0.06)]
    };
    for (dy, alpha) in fade_steps {
        let strip = Rect::new(bar.x, bar.bottom() + dy, bar.w, STICKY_FOLD_FADE_H / 3.0);
        frame.rect_clipped(strip, 0.0, p.editor_bg.alpha(alpha), fold_clip);
    }

    // 3. 克制圆角表面与 1px 细描边（无左侧异色尖角描边，悬停时轻微提亮并点染边框）
    let base_surface = ui::elevated_surface(p);
    let bar_bg = if hovered {
        ui::tinted_surface(base_surface, p.accent, if p.dark { 0.09 } else { 0.045 })
    } else {
        base_surface
    };
    let bar_border = if hovered {
        ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.40 } else { 0.32 })
    } else if meta.is_failed {
        p.error.alpha(0.36)
    } else {
        ui::hairline(p)
    };
    let shadow_col = if p.dark {
        p.shadow.alpha(p.shadow.a * 0.24)
    } else {
        p.shadow.alpha(p.shadow.a * 0.36)
    };
    let covered = frame.covered(bar, STICKY_FOLD_RADIUS);
    frame.within(fold_clip, |frame| {
        frame.shadow(bar, STICKY_FOLD_RADIUS, 5.0, 1.5, shadow_col, Some(covered));
    });
    ui::draw_bordered_card(frame, bar, STICKY_FOLD_RADIUS, bar_border, bar_bg, fold_clip);

    let inner_clip = bar.intersect(fold_clip);
    let cy = bar.y + bar.h / 2.0;
    let col_left = bar.x + 10.0;
    let col_right = bar.right() - 8.0;
    let col_w = (col_right - col_left).max(60.0);

    // 4. 左侧语义矢量图标
    let icon_pos = (col_left + 5.0, cy);
    draw_sticky_icon(frame, p, meta.icon, icon_pos, meta.is_failed, meta.is_running, hovered, inner_clip);

    // 5. 右侧「收起 ⌃」紧凑胶囊按钮（极窄列宽下自动收敛为 20×20 纯上箭头图标键）
    let act_font = Font::ui(11.0);
    let am = frame.metrics(act_font);
    let act_h = 20.0;
    let show_act_label = col_w >= 210.0;
    let act_lbl = "收起";
    let act_w = if show_act_label {
        frame.measure(act_font, act_lbl) + 23.0
    } else {
        20.0
    };
    let act_r = Rect::new(
        (col_right - act_w).round(),
        (cy - act_h / 2.0).round(),
        act_w,
        act_h,
    );
    let (act_bg, act_border, act_ink) = if hovered {
        (
            ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.16 } else { 0.10 }),
            ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.38 } else { 0.28 }),
            p.accent,
        )
    } else {
        (ui::soft_surface(p), ui::soft_divider(p), p.text_muted)
    };
    ui::draw_bordered_card(frame, act_r, 5.5, act_border, act_bg, inner_clip);
    if show_act_label {
        let a_base = act_r.y + (act_r.h - am.ascent - am.descent) / 2.0 + am.ascent;
        frame.text(act_font, (act_r.x + 7.5, a_base), act_lbl, act_ink, act_r.intersect(inner_clip));
        icons::chevron(
            frame,
            (act_r.right() - 8.5, cy + 0.5),
            4.4,
            Direction::Up,
            act_ink,
            act_r.intersect(inner_clip),
        );
    } else {
        icons::chevron(
            frame,
            (act_r.x + act_r.w / 2.0, cy + 0.5),
            4.6,
            Direction::Up,
            act_ink,
            act_r.intersect(inner_clip),
        );
    }

    // 6. 可选轻量规模/状态徽标（位于主标题与「收起」按钮之间，空间紧张时自动隐藏）
    let mut text_right = act_r.x - 8.0;
    let text_x = col_left + 18.0;
    if let Some(badge) = meta.badge.as_deref()
        && !badge.is_empty()
    {
        let bw = ui::measure_pill_w(app, frame, badge);
        if text_right - bw > text_x + 48.0 {
            let (bg, fg) = if meta.is_failed {
                (
                    ui::tinted_surface(bar_bg, p.error, if p.dark { 0.22 } else { 0.12 }),
                    p.error,
                )
            } else if meta.is_running {
                (
                    ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.20 } else { 0.11 }),
                    p.accent,
                )
            } else {
                (ui::soft_surface(p), p.text_dim)
            };
            ui::draw_pill_badge(app, frame, text_right - bw, cy, badge, bg, None, fg, inner_clip);
            text_right = text_right - bw - 8.0;
        }
    }

    // 7. 中间单行主标题（流式运行态带微弱流光，常规态清晰高可读）
    let text_avail = (text_right - text_x).max(24.0);
    let shown = truncate_end(frame, &meta.title, app.fonts.ui_small, text_avail);
    let text_box = Rect::new(text_x, bar.y, text_avail, bar.h - 1.0);
    if meta.is_running {
        ui::draw_shimmer_text(app, frame, text_x, text_box, &shown, p.text_dim, p.text, inner_clip);
    } else {
        let title_col = if hovered { p.text } else { p.text.alpha(0.90) };
        ui_text_small(frame, app, text_x, text_box, &shown, title_col, inner_clip);
    }

    // 8. 登记本帧收起动作锚点与交互热区（裁剪于 `fold_clip` 绝不与上方近期提问条抢热区）
    app.hits.agent.sticky_fold = Some(StickyFoldTarget {
        action: resolved.span.action,
        content_top: resolved.span.content_top,
        top_offset: base_offset,
        tooltip: meta.tooltip,
    });
    app.hits
        .agent
        .push(visible_bar, AgentHit::StickyFoldCollapse);

    (bar.bottom() - rect.y).clamp(0.0, rect.h)
}

/// 按吸顶块语义绘制左侧对应矢量图标（与时间线内各卡片图标保持完全一致）。
#[allow(clippy::too_many_arguments)]
fn draw_sticky_icon(
    frame: &mut Frame<'_>,
    p: &Palette,
    icon: StickyFoldIcon,
    pos: (f32, f32),
    is_failed: bool,
    is_running: bool,
    hovered: bool,
    clip: Rect,
) {
    let col: Color = if is_failed {
        p.error
    } else if is_running {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    match icon {
        StickyFoldIcon::Thought => icons::stroke(frame, icons::Icon::Lightbulb, pos, col, clip),
        StickyFoldIcon::TurnWork => icons::stroke(frame, icons::Icon::List, pos, col, clip),
        StickyFoldIcon::CodeMode => agent_icons::code_sandbox(frame, pos, col, clip),
        StickyFoldIcon::Command => icons::terminal(frame, pos, col, clip),
        StickyFoldIcon::Read => icons::files(frame, pos, 0.72, col, clip),
        StickyFoldIcon::Search => icons::search(frame, pos, 0.78, col, clip),
        StickyFoldIcon::List => agent_icons::folder_outline(frame, pos, col, clip),
        StickyFoldIcon::Edit | StickyFoldIcon::TurnChanges => {
            agent_icons::file_diff_mark(frame, pos, col, clip)
        }
        StickyFoldIcon::Question => agent_icons::question_mark(frame, pos, col, clip),
        StickyFoldIcon::Subagent => agent_icons::subagent_nodes(frame, pos, col, clip),
        StickyFoldIcon::Mcp => agent_icons::plug_connect(frame, pos, col, clip),
        StickyFoldIcon::Web => agent_icons::globe(frame, pos, col, clip),
        StickyFoldIcon::Delete => agent_icons::trash(frame, pos, p.error, clip),
        StickyFoldIcon::Move => agent_icons::move_arrow(frame, pos, col, clip),
        StickyFoldIcon::Skill => agent_icons::book_skill(frame, pos, col, clip),
        StickyFoldIcon::SwitchMode => agent_icons::shield_mode(frame, pos, false, col, clip),
        StickyFoldIcon::Jev => agent_icons::shield_audit(frame, pos, col, clip),
        StickyFoldIcon::GenericTool => icons::stroke(frame, icons::Icon::Wrench, pos, col, clip),
        StickyFoldIcon::UserBubble => agent_icons::editor_pane(frame, pos, col, clip),
        StickyFoldIcon::Plan { frac } => {
            icons::progress_ring(frame, pos, frac, p.accent, ui::hairline(p), clip)
        }
        StickyFoldIcon::ReadGroup {
            running,
            all_failed,
            partial_failed,
        } => {
            if running {
                agent_icons::status_dot(frame, pos, 2.8, p.accent, clip);
            } else if all_failed {
                icons::error(frame, pos, p.error, clip);
            } else if partial_failed {
                icons::warning(frame, pos, p.warning, clip);
            } else {
                icons::done(frame, pos, p.git_added, clip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span(unit_idx: usize, action: StickyFoldAction, top: f32, bottom: f32, depth: u8) -> StickyFoldSpan {
        StickyFoldSpan {
            unit_idx,
            action,
            content_top: top,
            content_bottom: bottom,
            depth,
        }
    }

    #[test]
    fn sticky_fold_suppresses_short_blocks_and_tracks_push_out() {
        let spans = vec![
            span(0, StickyFoldAction::Thought(1), 20.0, 180.0, 1),
            span(1, StickyFoldAction::Thought(2), 200.0, 920.0, 1),
        ];

        // 1. 短于 200px 的块不触发吸顶
        assert!(resolve_sticky_fold(&spans, 80.0, 6.0).is_none());

        // 2. 长块标题尚未滚出吸顶基准线时不触发
        assert!(resolve_sticky_fold(&spans, 190.0, 6.0).is_none());

        // 3. 长块标题滚过基准线后稳定吸顶于 `scroll + base_offset`
        let mid = resolve_sticky_fold(&spans, 400.0, 42.0).expect("滚动进入长思考中部应吸顶");
        assert_eq!(mid.span.action, StickyFoldAction::Thought(2));
        assert!((mid.pinned_content_y - 442.0).abs() < 0.01);

        // 4. 滚近块底时按 `content_bottom - BAR_H - 6.0` 平滑向上推离
        let near_end = resolve_sticky_fold(&spans, 860.0, 42.0).expect("临近块底应触发平滑推离");
        assert!((near_end.pinned_content_y - (920.0 - STICKY_FOLD_BAR_H - 6.0)).abs() < 0.01);

        // 5. 完全滚出块底后自动消失
        assert!(resolve_sticky_fold(&spans, 870.0, 42.0).is_none());
    }

    #[test]
    fn sticky_fold_prefers_innermost_nested_span() {
        let spans = vec![
            span(0, StickyFoldAction::TurnWork(10), 100.0, 1600.0, 0),
            span(2, StickyFoldAction::ReadGroup(20), 300.0, 1200.0, 1),
            span(2, StickyFoldAction::Tool(21), 360.0, 900.0, 2),
        ];

        // 1. 位于最外层 worked Xs 区间内但尚未进入探索组 -> 显示 worked Xs
        let r0 = resolve_sticky_fold(&spans, 180.0, 42.0).expect("应吸顶 worked Xs");
        assert_eq!(r0.span.action, StickyFoldAction::TurnWork(10));

        // 2. 进入探索组头部但未进入内部展开子项 -> 显示探索组
        let r1 = resolve_sticky_fold(&spans, 290.0, 42.0).expect("应吸顶探索聚合组");
        assert_eq!(r1.span.action, StickyFoldAction::ReadGroup(20));

        // 3. 进入探索组内超长展开子文件 -> 最内层子文件优先
        let r2 = resolve_sticky_fold(&spans, 480.0, 42.0).expect("应优先吸顶内层展开子文件");
        assert_eq!(r2.span.action, StickyFoldAction::Tool(21));

        // 4. 滑过子文件后自动回退到外层探索组，再滑过探索组回退到 worked Xs
        let r3 = resolve_sticky_fold(&spans, 980.0, 42.0).expect("滑出子文件后应回退吸顶探索组");
        assert_eq!(r3.span.action, StickyFoldAction::ReadGroup(20));
        let r4 = resolve_sticky_fold(&spans, 1260.0, 42.0).expect("滑出探索组后应回退吸顶 worked Xs");
        assert_eq!(r4.span.action, StickyFoldAction::TurnWork(10));
    }
}
