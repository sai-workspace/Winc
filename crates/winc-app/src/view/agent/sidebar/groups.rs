//! 【Winc Agent】【项目导航】绘制列表标题、可折叠的项目和其他对话分组。

use super::{DEFAULT_VISIBLE_THREADS, Group};
use crate::app::App;
use crate::app::agent::AgentHit;
use crate::icons::{self, Direction};
use crate::view::agent::ui;
use crate::view::{
    center, draw_button, ellipsize, icon_center_y, truncate_end, ui_text, ui_text_small,
};
use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;
use winc_theme::BUTTON_SMALL;

pub(super) const SECTION_H: f32 = BUTTON_SMALL + 2.0;
pub(super) const HEADER_H: f32 = 30.0;
pub(super) const MORE_H: f32 = BUTTON_SMALL + 2.0;

/// 【Winc Agent】【列表标题】在 frame 的 rect 内绘制 app 的项目标题或结果数 matches，按 clip 与 hover 处理添加项目按钮，无返回值。
pub(super) fn section(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    matches: Option<usize>,
    clip: Rect,
    hover: Option<AgentHit>,
) {
    let p = &*app.palette;
    let r = Rect::new(
        rect.right() - BUTTON_SMALL,
        rect.y,
        BUTTON_SMALL,
        BUTTON_SMALL,
    );
    let hit = AgentHit::SidebarAddWorkspace;
    let hot = hover == Some(hit);
    let title = matches.map(|count| t!("agent-sidebar-results", count = count));
    let label = title.as_deref().unwrap_or(t!("agent-sidebar-projects"));
    let bounds = Rect::new(
        rect.x + 6.0,
        rect.y,
        (rect.w - BUTTON_SMALL - 10.0).max(0.0),
        r.h,
    );
    ui::draw_section_label(app, frame, bounds, label, clip);
    draw_button(frame, p, r, clip, hot, false);
    icons::add_folder(
        frame,
        center(r),
        if hot { p.text } else { p.text_muted },
        clip,
    );
    app.hits.agent.push(r.intersect(clip), hit);
}

/// 【Winc Agent】【分组标题】将 group 的目录、计数和折叠状态绘入 frame 的 rect，按 clip 和 hover 登记 app 的分组操作，无返回值。
pub(super) fn header(
    app: &mut App,
    frame: &mut Frame<'_>,
    group: &Group,
    rect: Rect,
    clip: Rect,
    hover: Option<AgentHit>,
) {
    let p = &*app.palette;
    let visible = rect.intersect(clip);
    let toggle = match &group.project {
        Some((0, _)) => AgentHit::SidebarProjectToggle,
        Some((index, _)) => AgentHit::SidebarWorkspaceToggle(*index),
        None => AgentHit::SidebarChatsToggle,
    };
    let add = group
        .project
        .as_ref()
        .map(|(i, _)| AgentHit::SidebarWorkspaceNewThread(*i));
    let hot = hover == Some(toggle) || (add.is_some() && hover == add);
    draw_button(frame, p, rect, clip, hot, false);
    app.hits.agent.push(visible, toggle);

    // 1. 【Winc Agent】【分组标题】项目和其他对话共用左侧图标列与右端箭头
    let cy = icon_center_y(app, rect, app.fonts.ui);
    let (title, active) = if let Some((_, ws)) = &group.project {
        let ink = if ws.active { p.accent } else { p.folder };
        icons::folder(
            frame,
            (rect.x + 5.0, cy - 6.0),
            group.expanded,
            ink,
            visible,
        );
        (ws.name.as_str(), ws.active)
    } else {
        icons::history(frame, (rect.x + 12.5, cy), p.text_muted, visible);
        (t!("agent-sidebar-others"), false)
    };
    icons::chevron(
        frame,
        (rect.right() - 10.0, cy),
        5.5,
        if group.expanded {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_muted,
        visible,
    );

    // 2. 【Winc Agent】【项目操作】会话数与悬停新建按钮共用宽度，切换时保留目录名和折叠箭头位置
    let count = group.indices.len().to_string();
    let width = frame.measure(Font::ui(app.fonts.ui_small), &count);
    let slot_w = (width + 4.0).max(BUTTON_SMALL);
    let slot = Rect::new(
        rect.right() - 20.0 - slot_w,
        center(rect).1 - BUTTON_SMALL / 2.0,
        slot_w,
        BUTTON_SMALL,
    );
    if let Some(hit) = add.filter(|_| hot) {
        let over = hover == Some(hit);
        draw_button(frame, p, slot, visible, over, false);
        icons::plus(
            frame,
            center(slot),
            9.0,
            if over { p.accent } else { p.text_muted },
            visible,
        );
        app.hits.agent.push(slot.intersect(visible), hit);
    } else {
        let x = (center(slot).0 - width * 0.5).round();
        ui_text_small(frame, app, x, slot, &count, p.text_muted, visible);
    }
    let left = rect.x + 26.0;
    let name = ellipsize(frame, title, app.fonts.ui, (slot.x - left - 2.0).max(0.0));
    let ink = if active || hot { p.text } else { p.text_muted };
    ui_text(frame, app, left, rect, &name, ink, visible);
}

/// 【Winc Agent】【更多对话】在 frame 的 rect 里绘制 group 的展开或收起操作，按 clip 与 hover 更新 app 的命中区，无返回值。
pub(super) fn more(
    app: &mut App,
    frame: &mut Frame<'_>,
    group: &Group,
    rect: Rect,
    clip: Rect,
    hover: Option<AgentHit>,
) {
    let Some((idx, _)) = &group.project else {
        return;
    };
    let hit = if *idx == 0 {
        AgentHit::SidebarShowMore
    } else {
        AgentHit::SidebarWorkspaceShowMore(*idx)
    };
    let p = &*app.palette;
    let hot = hover == Some(hit);
    let ink = if hot { p.accent } else { p.text_muted };
    let (label, dir) = if group.show_all {
        (t!("agent-sidebar-less").to_owned(), Direction::Up)
    } else {
        let count = group.indices.len() - DEFAULT_VISIBLE_THREADS;
        (t!("agent-sidebar-more", count = count), Direction::Down)
    };
    let visible = rect.intersect(clip);
    draw_button(frame, p, rect, clip, hot, false);
    icons::chevron(
        frame,
        (rect.x + 12.0, center(rect).1),
        5.5,
        dir,
        ink,
        visible,
    );
    let label = truncate_end(frame, &label, app.fonts.ui_small, rect.w - 28.0);
    ui_text_small(frame, app, rect.x + 24.0, rect, &label, ink, visible);
    app.hits.agent.push(visible, hit);
}
