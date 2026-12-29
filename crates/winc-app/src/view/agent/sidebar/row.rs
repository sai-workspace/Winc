//! 【Winc Agent】【会话行】按可用宽度布置标题、状态、来源和时间。

use super::source_icon::{self, SourceIcon};
use super::{relative_time, title};
use crate::app::App;
use crate::app::agent::AgentHit;
use crate::app::agent::sessions::{ThreadListRow, ThreadStatusKind};
use crate::app::agent::sidebar_selection::sidebar_row_selection_key;
use crate::icons;
use crate::view::agent::{icons as agent_icons, ui};
use crate::view::workspace::top_bar::{draw_tab_close, draw_tab_fill, tab_close};
use crate::view::{icon_center_y, marked_label, truncate_end, ui_text_small};
use cpui_render::{Color, Font, Frame, Rect};
use winc_theme::RADIUS_TAB;

pub(super) const COMPACT_ROW_H: f32 = 30.0;

/// 【Winc Agent】【会话行高】按 app 的模式、字号与列表宽度 width 返回含行间距的步进高度。
pub(super) fn height(app: &App, width: f32) -> f32 {
    if app.agent_workspace_mode() || width < app.fonts.ui_small * 21.0 {
        (app.fonts.ui + app.fonts.ui_small + 21.0).max(46.0)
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
    let p = &*app.palette;
    let select = if row.status == ThreadStatusKind::Inactive {
        AgentHit::RecentResume(idx)
    } else {
        AgentHit::ThreadSelect(idx)
    };
    let close = AgentHit::ThreadClose(idx);
    let hovered = hover == Some(select) || hover == Some(close);
    let source = row.source_label();
    // 1. 【Winc Agent】【会话命中】先登记整行，保留完整来源与标题供悬停查看
    app.hits.agent.push(visible, select);
    let checked = if app.agent.sidebar_selected_sessions.is_empty() {
        None
    } else {
        sidebar_row_selection_key(row).map(|key| app.agent.sidebar_selected_sessions.contains(&key))
    };
    if checked == Some(true) {
        frame.rect_clipped(
            item,
            RADIUS_TAB,
            ui::tinted_surface(surface, p.accent, 0.13),
            clip,
        );
    } else {
        draw_tab_fill(frame, p, item, row.is_active, hovered, clip);
    }

    // 2. 【Winc Agent】【会话布局】第一列留给状态和复选框，标题与项目名称左对齐
    let stacked = item.h > COMPACT_ROW_H;
    let mut title = if stacked {
        Rect::new(item.x, item.y + 3.0, item.w, item.h / 2.0 - 1.0)
    } else {
        item
    };
    draw_indicator(app, frame, row, title, checked, visible);
    let left = item.x + 26.0;
    let mut right = item.right() - 8.0;
    if row.tab_key.is_some()
        && (hovered || row.is_active)
        && (!row.is_child() || app.child_tab_is_open(row))
    {
        let button = tab_close(title);
        draw_tab_close(frame, p, button, hover == Some(close), visible);
        let target = button.intersect(visible);
        if target.w > 0.0 && target.h > 0.0 {
            app.hits.agent.push(target, close);
        }
        right = button.x - 3.0;
    }
    if row.changed_count > 0 {
        let label = format!("+{}", row.changed_count);
        let width = frame.measure(Font::ui(app.fonts.ui_small), &label);
        if right - width >= left + if stacked { 44.0 } else { 98.0 } {
            ui_text_small(
                frame,
                app,
                right - width,
                title,
                &label,
                p.git_added,
                visible,
            );
            right -= width + 6.0;
        }
    }

    // 3. 【Winc Agent】【会话信息】双行布局下将模型或时间放在标题下方，宽编辑器侧栏将历史时间移到右侧
    let meta = if stacked {
        Rect::new(
            left,
            title.bottom() - 1.0,
            item.right() - 8.0 - left,
            item.h / 2.0 - 3.0,
        )
    } else {
        Rect::new(left, item.y, (right - left).max(0.0), item.h)
    };
    let font = Font::ui(app.fonts.ui_small);
    // 【Winc Agent】【窄栏时间】按产品图标预留宽度，同一栏内各来源使用一致的时间格式
    let icon_width = source_icon::size(font.size) + source_icon::GAP;
    let compact = stacked && meta.w - icon_width < font.size * 9.0;
    let detail = relative_time::subtitle(row, &mut app.hits.agent.sidebar_time_refresh, compact);
    if hover == Some(select) {
        let mut tip = format!("{}\n{source}", row.title);
        if !detail.is_empty() {
            tip.push_str(" · ");
            if compact {
                tip.push_str(&relative_time::subtitle(row, &mut None, false));
            } else {
                tip.push_str(&detail);
            }
        }
        app.hits.agent.thread_tip = Some((select, tip));
    }
    let reserve = if stacked {
        let cap = if compact { 2.9 } else { 4.5 };
        frame.measure(font, &detail).min(font.size * cap)
    } else {
        font.size * 5.0
    };
    let limit = (meta.w - reserve - 6.0).clamp(0.0, font.size * 9.0);
    let short = source.strip_prefix("ACP · ").unwrap_or(&source);
    let icon = SourceIcon::for_backend(&row.backend, p);
    let edge = draw_source(app, frame, meta, short, limit, icon, visible);
    let p = &*app.palette;
    if stacked {
        let text = truncate_end(frame, &detail, font.size, (edge - left).max(0.0));
        ui_text_small(frame, app, left, meta, &text, p.text_muted, visible);
    } else {
        right = edge;
        if row.status == ThreadStatusKind::Inactive && !detail.is_empty() {
            let width = frame.measure(font, &detail);
            if right - width >= left + reserve {
                ui_text_small(
                    frame,
                    app,
                    right - width,
                    meta,
                    &detail,
                    p.text_muted,
                    visible,
                );
                right -= width + 8.0;
            }
        }
    }

    // 4. 【Winc Agent】【标题检索】优先展示首个命中片段，按来源或目录匹配时保留标题开头
    title.x = left;
    title.w = (right - left).max(0.0);
    let size = if stacked { app.fonts.ui } else { font.size };
    let (text, marks) = title::preview(
        frame,
        &row.title,
        app.agent.sidebar_filter.text().trim(),
        size,
        title.w,
    );
    let ink = if row.unread_activity {
        p.accent
    } else {
        p.text
    };
    marked_label(
        frame,
        app,
        size,
        (left, title),
        &text,
        &marks,
        ink,
        title.intersect(visible),
    );
}

/// 【Winc Agent】【会话状态】按 app 主题将 row 的状态或可选历史项 checked 绘入 frame 标题行 title 的左侧，限制在 clip 内，无返回值。
fn draw_indicator(
    app: &App,
    frame: &mut Frame<'_>,
    row: &ThreadListRow,
    title: Rect,
    checked: Option<bool>,
    clip: Rect,
) {
    let p = &*app.palette;
    let at = (title.x + 12.5, icon_center_y(app, title, app.fonts.ui));
    let ink = if row.is_active {
        p.accent
    } else {
        p.text_muted
    };
    if let Some(on) = checked {
        icons::checkbox(
            frame,
            at,
            on.then_some(true),
            p.accent,
            p.text_dim,
            p.text_on_accent,
            clip,
        );
    } else {
        match row.status {
            ThreadStatusKind::Running => {
                icons::spinner(frame, at, 4.5, icons::spin_turn(), p.accent, clip)
            }
            ThreadStatusKind::WaitingInput => {
                agent_icons::question_mark(frame, at, p.warning, clip)
            }
            _ if row.is_child() => agent_icons::subagent_nodes(frame, at, ink, clip),
            ThreadStatusKind::ActiveIdle => icons::chat(frame, at, ink, clip),
            ThreadStatusKind::Inactive => {}
        }
    }
}

/// 【Winc Agent】【来源标识】在 frame 的 meta 右端绘制 app 来源名称 text 和图标 icon，限制在 limit 与 clip 内，返回剩余文字右边界。
fn draw_source(
    app: &mut App,
    frame: &mut Frame<'_>,
    meta: Rect,
    text: &str,
    limit: f32,
    icon: SourceIcon,
    clip: Rect,
) -> f32 {
    let size = app.fonts.ui_small;
    let side = match icon {
        SourceIcon::Dot(_) if meta.w < size * 9.0 => 0.0,
        SourceIcon::Dot(_) => 6.0,
        _ => source_icon::size(size),
    };
    // 1. 【Winc Agent】【来源对齐】同一列显示所有产品图标，避免不同长度的名称改变图标位置
    let mut right = meta.right();
    if side > 0.0 && side <= limit {
        let at = (right - side / 2.0, icon_center_y(app, meta, size));
        icon.draw(&mut app.agent.model_logos, frame, at, side, clip);
        right -= side + source_icon::GAP;
    }
    // 2. 【Winc Agent】【窄栏来源】完整产品名放不下时只显示图标，自定义后端仍保留能辨认的名称前缀
    let available = (limit - (meta.right() - right)).max(0.0);
    let label = truncate_end(frame, text, size, available);
    if !label.is_empty()
        && label != "…"
        && (label == text || !matches!(icon, SourceIcon::Product(..)))
    {
        right -= frame.measure(Font::ui(size), &label);
        ui_text_small(
            frame,
            app,
            right,
            meta,
            &label,
            app.palette.text_muted,
            clip,
        );
    }
    right - 6.0
}
