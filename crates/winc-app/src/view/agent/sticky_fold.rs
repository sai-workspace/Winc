//! 【时间线】【吸顶折叠】选择最内层的长展开块，并绘制可就地收起的标题和阅读进度。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::transcript::{EntryKind, ThoughtDisplay};
use winc_theme::Palette;

use super::entry_rows::user_bubble_max_w;
use super::icons as agent_icons;
use super::rows::RenderUnit;
use super::sticky_bar::{self, Action};
use super::sticky_fold_meta::{StickyFoldIcon, StickyFoldVisual};
use super::tool_cards::{
    collect_expanded_read_group_child_spans, is_tool_open, tool_args_from_entry,
};
use super::ui;
use super::user_rich_cache::get_or_layout_user_bubble;
use crate::app::App;
use crate::app::agent::fold_state::{StickyFoldAction, StickyFoldTarget};
use crate::icons;
use crate::view::{truncate_end, ui_text_small};

/// 展开块的标题高度，折叠行与工具栏按钮等高。
const STICKY_FOLD_BAR_H: f32 = winc_theme::BUTTON;
/// 至少为文字和图标保留一行高度，避免只剩半个标题仍可点击。
const MIN_FOLD_H: f32 = 18.0;
/// 原块底部的留白，推离坐标和阅读进度共用同一个终点。
const END_GAP: f32 = 6.0;
/// 触发吸顶折叠标题栏的最小展开块高度（短块无需悬浮吸顶，避免视觉干扰）。
pub(super) const MIN_STICKY_BLOCK_H: f32 = 200.0;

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
    /// 临近展开块底部时逐渐缩短的可见行高
    pub(super) height: f32,
    /// 当前展开块的阅读进度，范围为 0 到 1
    progress: f32,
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
                    EntryKind::User { images, .. } => {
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

/// 根据当前滚动偏移与吸顶停靠偏移量，筛选当前展开块并计算可见高度及进度。
///
/// 规则：
/// 1. 仅当展开块总高不低于 `MIN_STICKY_BLOCK_H`、原标题已滚过吸顶基准线且主体仍在视口内时激活；
/// 2. 多个嵌套展开块同时满足条件时，始终优先展示最内层（`depth` 最大，同层取更靠后的块）；
/// 3. 临近展开块底部时，标题随底边上移而收窄，放不下整行时交还给外层。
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
        // 1. 【时间线】【标题推离】原标题滚过停靠线后，剩余高度仍能容纳整行才吸顶
        if span.content_top >= sticky_line - 2.0
            || span.content_bottom - sticky_line < MIN_FOLD_H + END_GAP
        {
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
    let end = span.content_bottom - END_GAP;
    let range = end - span.content_top - STICKY_FOLD_BAR_H;
    Some(ResolvedStickyFold {
        span,
        height: (end - sticky_line).min(STICKY_FOLD_BAR_H).round(),
        progress: ((sticky_line - span.content_top) / range).clamp(0.0, 1.0),
    })
}

/// 【时间线】【吸顶折叠】在 frame 的可见行 row 内居中排版标题 meta。
/// 从 resolved 取出目标和进度，将停靠偏移 offset 写入 app 供收起回位，无返回值。
pub(super) fn draw_sticky_fold_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    resolved: ResolvedStickyFold,
    meta: StickyFoldVisual,
    offset: f32,
) {
    let layout = sticky_bar::draw_row(app, frame, row, Action::Collapse);
    let p = &app.palette;
    draw_sticky_icon(frame, p, &meta, layout.icon, layout.hovered, row);

    // 1. 【时间线】【阅读进度】只显示最内层的阅读百分比，预留最大宽度防止标题随滚动跳动
    let size = app.fonts.ui_small;
    let font = Font::ui(size);
    let span = resolved.span;
    let mut area = layout.text;
    if area.w >= size * 20.0 {
        let label = format!("{:.0}%", resolved.progress * 100.0);
        let x = area.right() - frame.measure(font, &label);
        ui_text_small(frame, app, x, row, &label, p.text_muted, row);
        area.w -= frame.measure(font, "100%") + 12.0;
    }

    // 2. 【时间线】【标题排版】优先保留可辨认的标题，状态与行数只占用剩余空间
    let badge = meta
        .badge
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| (s, frame.measure(font, s)))
        .filter(|(_, w)| w + size * 8.0 <= area.w);
    let title_w = area.w - badge.map_or(0.0, |(_, w)| w + 10.0);
    let shown = truncate_end(frame, &meta.title, size, title_w);
    let title = Rect { w: title_w, ..area };
    let ink = if layout.hovered { p.text } else { p.text_muted };
    if meta.is_running {
        ui::draw_shimmer_text(
            app,
            frame,
            title.x,
            title,
            &shown,
            p.text_muted,
            p.text,
            title,
        );
    } else {
        ui_text_small(frame, app, title.x, row, &shown, ink, title);
    }
    if let Some((badge, w)) = badge {
        let x = (title.x + frame.measure(font, &shown) + 10.0).min(area.right() - w);
        let color = if meta.is_failed {
            p.error
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, x, row, badge, color, area);
    }

    // 3. 【时间线】【收起回位】推离时仍按正常停靠位置还原标题
    app.hits.agent.sticky_fold = Some(StickyFoldTarget {
        action: span.action,
        content_top: span.content_top,
        top_offset: offset,
        tooltip: meta.tooltip,
    });
}

/// 【时间线】【折叠图标】用主题 p 和状态 meta、hovered 在 frame 的 pos 绘制图标，裁剪至 clip，无返回值。
fn draw_sticky_icon(
    frame: &mut Frame<'_>,
    p: &Palette,
    meta: &StickyFoldVisual,
    pos: (f32, f32),
    hovered: bool,
    clip: Rect,
) {
    let col: Color = if meta.is_failed {
        p.error
    } else if meta.is_running {
        p.accent
    } else if hovered {
        p.text
    } else {
        p.text_muted
    };
    match meta.icon {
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
        assert_eq!(mid.height, STICKY_FOLD_BAR_H);
        assert!((0.0..1.0).contains(&mid.progress));

        // 4. 【时间线】【标题推离】标题底边跟随块底，进度保持在终点
        let near_end = resolve_sticky_fold(&spans, 850.0, 42.0).expect("临近块底应触发平滑推离");
        assert_eq!(near_end.height, 22.0);
        assert_eq!(near_end.progress, 1.0);

        // 5. 【时间线】【标题推离】剩余空间放不下文字时移除标题
        assert!(resolve_sticky_fold(&spans, 860.0, 42.0).is_none());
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
