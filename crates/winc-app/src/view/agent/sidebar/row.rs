//! 【Winc Agent】【会话行】按可用宽度布置会话标题、来源、时间和操作区。

use super::relative_time;
use crate::app::App;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::{ThreadListRow, ThreadStatusKind};
use crate::icons;
use crate::view::agent::{icons as agent_icons, ui};
use crate::view::{center, draw_button, truncate_end, ui_text, ui_text_small};
use cpui_render::{Color, Font, Frame, Rect};
use winc_theme::RADIUS_ROW;

pub(super) const COMPACT_ROW_H: f32 = 29.0;
const DETAIL_ROW_H: f32 = 51.0;

/// 【Winc Agent】【会话行高】根据 app 的工作区模式和列表宽度 width 返回含行间距的步进高度。
pub(super) fn height(app: &App, width: f32) -> f32 {
    if app.agent_workspace_mode() || width < app.fonts.ui_small * 21.0 {
        DETAIL_ROW_H
    } else {
        COMPACT_ROW_H
    }
}

/// 【Winc Agent】【绘制会话】在 frame 的 item 中绘制 app 筛选后的第 idx 行 row，以 surface 为底色，按 clip 裁剪并根据 hover 注册操作，无返回值。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_thread_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    idx: usize,
    row: &ThreadListRow,
    item: Rect,
    clip: Rect,
    surface: Color,
    hover: Option<AgentHit>,
) {
    let visible = item.intersect(clip);
    if visible.h <= 0.0 || visible.w <= 0.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let select = if row.status == ThreadStatusKind::Inactive {
        AgentHit::RecentResume(idx)
    } else {
        AgentHit::ThreadSelect(idx)
    };
    let close = AgentHit::ThreadClose(idx);
    let hovered = hover == Some(select) || hover == Some(close);
    let selected =
        !app.agent.sidebar_selected_sessions.is_empty() && app.sidebar_row_is_selected(row);
    let stacked = item.h > COMPACT_ROW_H;
    let source = row.source_label();
    let detail = relative_time::subtitle(row, &mut app.hits.agent.sidebar_time_refresh);

    // 1. 【Winc Agent】【会话命中】先登记整行，后登记关闭按钮，徽标沿用整行点击和右键操作
    app.hits.agent.push(visible, select);
    if hover == Some(select) {
        let mut tip = format!("{}\n{source}", row.title);
        if !detail.is_empty() {
            tip.push_str(" · ");
            tip.push_str(&detail);
        }
        app.hits.agent.thread_tip = Some((select, tip));
    }
    let fill = if row.is_active {
        Some(ui::neutral_selected(p, surface))
    } else if selected {
        Some(ui::tinted_surface(surface, p.accent, 0.16))
    } else {
        hovered.then_some(p.hover)
    };
    if let Some(fill) = fill {
        frame.rect_clipped(item, RADIUS_ROW + 2.0, fill, clip);
    }

    // 2. 【Winc Agent】【会话布局】双行时将状态、改动和关闭放在标题行，来源与时间或模型名共用下方一行
    let mut title = if stacked {
        Rect::new(item.x, item.y + 2.0, item.w, 22.0)
    } else {
        item
    };
    let cy = center(title).1;
    let lead = (item.x + 11.0, cy);
    let left = item.x
        + match row.status {
            ThreadStatusKind::Running | ThreadStatusKind::WaitingInput => {
                let ink = if row.status == ThreadStatusKind::Running {
                    p.accent
                } else {
                    p.warning
                };
                agent_icons::status_dot(frame, lead, 2.5, ink, visible);
                19.0
            }
            _ if row.is_child() => {
                agent_icons::subagent_nodes(frame, lead, p.text_muted, visible);
                22.0
            }
            _ => 9.0,
        };
    let mut right = item.right() - 6.0;
    if row.tab_key.is_some()
        && (hovered || row.is_active)
        && (!row.is_child() || app.child_tab_is_open(row))
    {
        let button = Rect::new(right - 17.0, cy - 8.5, 17.0, 17.0);
        let hot = hover == Some(close);
        draw_button(frame, p, button, visible, hot, false);
        icons::close(
            frame,
            center(button),
            5.4,
            if hot { p.text } else { p.text_dim },
            visible,
        );
        let target = button.intersect(visible);
        if target.w > 0.0 && target.h > 0.0 {
            app.hits.agent.push(target, close);
        }
        right = button.x - 3.0;
    }
    if row.changed_count > 0 {
        let label = format!("+{}", row.changed_count);
        let width = ui::measure_pill_w(app, frame, &label);
        if right - width >= left + if stacked { 44.0 } else { 98.0 } {
            ui::draw_pill_badge(
                app,
                frame,
                right - width,
                cy,
                &label,
                ui::tinted_surface(surface, p.git_added, 0.14),
                None,
                p.git_added,
                visible,
            );
            right -= width + 4.0;
        }
    }

    // 3. 【Winc Agent】【来源徽标】两种布局先预留来源的实测宽度，再分配余下文字空间
    let meta = if stacked {
        Rect::new(item.x + 9.0, item.bottom() - 23.0, item.w - 15.0, 20.0)
    } else {
        Rect::new(left, item.y, (right - left).max(0.0), item.h)
    };
    let font = Font::ui(app.fonts.ui_small);
    let detail_w = if stacked || row.status == ThreadStatusKind::Inactive {
        frame.measure(font, &detail)
    } else {
        0.0
    };
    let reserve = if stacked { detail_w.min(54.0) } else { 54.0 };
    let limit = (meta.w - reserve - 6.0).clamp(0.0, 124.0);
    // 【Winc Agent】【来源徽标】窄栏优先保留后端名，普通宽度下自定义名称也保留 ACP 前缀
    let label =
        if limit < app.fonts.ui_small * 8.0 && ui::measure_pill_w(app, frame, &source) > limit {
            source.strip_prefix("ACP · ").unwrap_or(&source)
        } else {
            &source
        };
    let badge = truncate_end(frame, label, app.fonts.ui_small, (limit - 12.0).max(0.0));
    let badge_w = ui::measure_pill_w(app, frame, &badge);
    let mut edge = meta.right();
    if badge_w <= limit {
        let (bg, fg) = ui::backend_badge_colors(p, surface, &row.backend);
        let fg = if fg == p.text_dim { p.text_muted } else { fg };
        ui::draw_pill_badge(
            app,
            frame,
            edge - badge_w,
            center(meta).1,
            &badge,
            bg,
            None,
            fg,
            visible,
        );
        edge -= badge_w + 6.0;
    }
    if stacked {
        let text = truncate_end(frame, &detail, app.fonts.ui_small, (edge - meta.x).max(0.0));
        ui_text_small(frame, app, meta.x, meta, &text, p.text_muted, visible);
    } else {
        right = edge;
        if row.status == ThreadStatusKind::Inactive
            && !detail.is_empty()
            && right - detail_w >= left + 50.0
        {
            ui_text_small(
                frame,
                app,
                right - detail_w,
                meta,
                &detail,
                p.text_muted,
                visible,
            );
            right -= detail_w + 6.0;
        }
    }

    // 4. 【Winc Agent】【会话标题】按实际绘制字号截断，运行中与等待输入的状态在两种模式下一致
    title.x = left;
    title.w = (right - left).max(0.0);
    let text_clip = title.intersect(visible);
    let running = row.status == ThreadStatusKind::Running;
    let size = if stacked && !running {
        app.fonts.ui
    } else {
        app.fonts.ui_small
    };
    let text = truncate_end(frame, &row.title, size, title.w);
    let ink = if row.unread_activity {
        p.accent
    } else if stacked || selected || row.is_active || hovered {
        p.text
    } else {
        p.text_muted
    };
    if running {
        ui::draw_shimmer_text(
            app,
            frame,
            left,
            title,
            &text,
            p.text_muted,
            p.text,
            text_clip,
        );
    } else if stacked {
        ui_text(frame, app, left, title, &text, ink, text_clip);
    } else {
        ui_text_small(frame, app, left, title, &text, ink, text_clip);
    }
}
