//! 【Winc Agent】【对话检索】搜索框和来源分段按钮共用侧栏左右边界。

use super::source_icon::{self, SourceIcon};
use crate::app::agent::sidebar_filter::{FILTERS, SourceFilter};
use crate::app::agent::{AgentFocus, AgentHit};
use crate::app::{App, Focus};
use crate::icons;
use crate::view::workspace::panel::{over, segment_colors};
use crate::view::{center, draw_bar_field, draw_button, field_box, truncate_end, ui_text_small};
use cpui_render::{Color, Font, Frame, Rect};
use winc_i18n::t;
use winc_theme::{BUTTON, BUTTON_SMALL, RADIUS_ROW, RADIUS_TAB};

/// 【Winc Agent】【对话检索】从 top 起在 area 内绘制 app 的搜索与筛选项，按 surface 和 hover 设置 frame，返回列表起点。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    top: f32,
    surface: Color,
    hover: Option<AgentHit>,
) -> f32 {
    let field = Rect::new(area.x + 10.0, top, area.w - 20.0, BUTTON);
    draw_search(app, frame, field, surface, hover);
    let font = Font::ui(app.fonts.ui_small);
    let options = FILTERS.map(|(slot, source)| (slot, source, source.label()));
    let widest = options
        .iter()
        .map(|(_, _, text)| frame.measure(font, text))
        .fold(0.0, f32::max);
    // 1. 【Winc Agent】【来源布局】优先一行显示，普通窄栏按来源类别和后端各排一行，大字号下再减少列数
    let width = field.w - 4.0;
    let columns = [6, 3, 2]
        .into_iter()
        .find(|&n| width >= (widest + 3.0) * n as f32)
        .unwrap_or(1);
    let side = source_icon::size(font.size);
    let with_names = (width / columns as f32).floor() >= widest + side + source_icon::GAP + 4.0;
    let step = (font.size + 10.0).max(22.0);
    let height = step * (options.len() / columns) as f32 + 4.0;
    let track = Rect::new(field.x, field.bottom() + 6.0, field.w, height);
    let p = &*app.palette;
    let (raised, edge) = segment_colors(p, over(surface, p.hover));
    frame.rect_clipped(track, RADIUS_TAB, p.hover, area);

    // 2. 【Winc Agent】【来源布局】相邻按钮共用取整后的分界，文字、选中底色和点击范围始终对齐
    let boundary = |column: usize| track.x + 2.0 + (width * column as f32 / columns as f32).round();
    for (i, (slot, source, text)) in options.into_iter().enumerate() {
        let col = i % columns;
        let x = boundary(col);
        let y = track.y + 2.0 + (i / columns) as f32 * step;
        let r = Rect::new(x, y, boundary(col + 1) - x, step);
        let clip = r.intersect(area);
        if clip.h <= 0.0 {
            break;
        }
        let hit = AgentHit::SidebarBackendFilter(slot);
        app.hits.agent.push(clip, hit);
        let hot = hover == Some(hit);
        let active = source == app.agent.sidebar_backend_filter;
        if active {
            frame.rect_clipped(r, RADIUS_ROW, edge, clip);
            frame.rect_clipped(r.inset(0.5, 0.5), RADIUS_ROW - 0.5, raised, clip);
        } else {
            draw_button(frame, p, r, clip, hot, false);
        }
        // 3. 【Winc Agent】【产品筛选】空间不足时统一收起产品名称，保留分类文字和原有悬停提示
        let mut label_area = r;
        if let SourceFilter::Backend(id) = source
            && let icon @ SourceIcon::Product(..) = SourceIcon::for_backend(id, p)
        {
            let (cx, cy) = center(r);
            let offset = if with_names {
                (frame.measure(font, &text) + source_icon::GAP) / 2.0
            } else {
                0.0
            };
            icon.draw(
                &mut app.agent.model_logos,
                frame,
                (cx - offset, cy),
                side,
                clip,
            );
            if !with_names {
                continue;
            }
            label_area.x += side + source_icon::GAP;
            label_area.w -= side + source_icon::GAP;
        }
        let label = truncate_end(frame, &text, font.size, label_area.w - 2.0);
        let left = (center(label_area).0 - frame.measure(font, &label) / 2.0).round();
        let ink = if active || hot { p.text } else { p.text_muted };
        ui_text_small(frame, app, left, r, &label, ink, clip);
    }
    track.bottom() + 8.0
}

/// 【Winc Agent】【搜索对话】在 frame 的 field 内按底色 surface 和悬停项 hover 绘制 app 输入框，更新输入法和清除按钮位置，无返回值。
fn draw_search(
    app: &mut App,
    frame: &mut Frame<'_>,
    field: Rect,
    surface: Color,
    hover: Option<AgentHit>,
) {
    let p = &*app.palette;
    let focused = app.focus == Focus::Agent(AgentFocus::SidebarFilter);
    field_box(app, frame, field, surface, focused, false);
    let ink = if focused { p.accent } else { p.text_muted };
    icons::magnifier(frame, (field.x + 14.0, center(field).1), ink, field);
    // 1. 【Winc Agent】【输入区域】保留输入法光标位置，右端根据有无文字预留清除按钮
    let clear = !app.agent.sidebar_filter.text().is_empty();
    let right = if clear { BUTTON_SMALL + 4.0 } else { 8.0 };
    let inner = Rect::new(
        field.x + 26.0,
        field.y,
        (field.w - 26.0 - right).max(0.0),
        field.h,
    );
    let mut filter = std::mem::take(&mut app.agent.sidebar_filter);
    let caret = draw_bar_field(
        app,
        frame,
        inner,
        &mut filter,
        t!("agent-sidebar-search"),
        focused,
    );
    app.agent.sidebar_filter = filter;
    if focused {
        app.ime.cursor = caret;
    }
    // 2. 【Winc Agent】【清除搜索】按钮优先于下层输入框响应点击
    app.hits.agent.push(field, AgentHit::SidebarFilterInput);
    if clear {
        let r = Rect::new(
            field.right() - BUTTON_SMALL - 2.0,
            field.y + 2.0,
            BUTTON_SMALL,
            BUTTON_SMALL,
        );
        let hit = AgentHit::SidebarFilterClear;
        let hot = hover == Some(hit);
        draw_button(frame, p, r, field, hot, false);
        icons::close(
            frame,
            center(r),
            7.0,
            if hot { p.text } else { p.text_muted },
            r,
        );
        app.hits.agent.push(r, hit);
    }
}
