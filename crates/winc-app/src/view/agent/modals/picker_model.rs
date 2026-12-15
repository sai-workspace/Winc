//! 【Winc Agent】【模型菜单】搜索、供应商与后端图标列、单行模型名称。

use crate::app::agent::modals::{AgentPickerItem, AgentPickerState};
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::view::agent::{model_logo, ui};
use crate::view::{center, draw_bar_field, truncate_end, ui_text_small};
use cpui_render::{Frame, Rect};

pub(super) const RAIL: f32 = 40.0;
pub(super) const HEADER: f32 = 38.0;

/// 【Winc Agent】【模型悬停】根据 app 主题在 frame 内高亮 row，按 clip 裁剪，selected 保留键盘选中底色。
pub(super) fn highlight(app: &App, frame: &mut Frame<'_>, row: Rect, clip: Rect, selected: bool) {
    let p = &app.palette;
    let base = if selected {
        ui::neutral_selected(p, p.popup_bg)
    } else {
        p.popup_bg
    };
    let fill = ui::tinted_surface(base, p.accent, if p.dark { 0.22 } else { 0.12 });
    frame.rect_clipped(row, 0.0, fill, clip);
}

/// 【Winc Agent】【模型提示】根据 app 的悬停时间与命中区域在 frame 上绘制当前模型弹窗的提示。
pub(super) fn draw_hover_tip(app: &App, frame: &mut Frame<'_>) {
    // 1. 浮层打开时通用提示层暂停绘制，只接受当前弹窗自己的控件
    let Some(AgentModal::Picker(picker)) = &app.agent.modal else {
        return;
    };
    let Hover::Agent(hit) = app.pointer.hover else {
        return;
    };
    if picker.kind != AgentPickerKind::Model
        || !hit.is_modal_hit()
        || !hit.has_tooltip()
        || !app
            .overlays
            .tooltip
            .since
            .is_some_and(|since| since.elapsed() >= app.tooltip_delay())
    {
        return;
    }
    // 2. 使用当前帧的可见区域定位，沿用全局提示卡片的延迟、淡入和窗口边界限制
    if let Some((anchor, label)) = crate::view::agent::tooltip::agent_tip(app) {
        frame.with_opacity(app.tooltip_opacity(), |frame| {
            crate::view::tooltip::draw_instant_tip(app, frame, anchor, &label);
        });
        app.overlays.tooltip.last.replace(Some((
            anchor,
            label,
            crate::app::animation::TipPlace::Below,
        )));
    }
}

/// 【Winc Agent】【搜索模型】在 card 顶部绘制 picker 的搜索框与接入入口，按 hover 更新悬停状态。
pub(super) fn search(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    picker: &mut AgentPickerState,
    hover: Option<AgentHit>,
) {
    let p = app.palette.clone();
    let area = Rect::new(card.x + 1.0, card.y + 1.0, card.w - 2.0, HEADER - 1.0);
    let add = Rect::new(area.right() - 33.0, area.y + 5.0, 26.0, 26.0);
    if hover == Some(AgentHit::PickerAddProvider) {
        frame.rect_clipped(add, 5.0, p.hover, area);
    }
    icons::plus(frame, center(add), 9.0, p.text_muted, area);
    app.hits.agent.push(add, AgentHit::PickerAddProvider);
    let mut field = Rect::new(area.x + 6.0, area.y + 4.0, add.x - area.x - 10.0, 28.0);
    if picker.compact_models() || picker.model_catalog || picker.provider_filter.is_some() {
        let hit = AgentHit::PickerModelCatalog;
        let tab = Rect::new(add.x - 44.0, add.y, 42.0, add.h);
        if hover == Some(hit) {
            frame.rect_clipped(tab, 5.0, p.hover, area);
        }
        let label = if picker.compact_models() {
            "全部"
        } else {
            "快捷"
        };
        ui_text_small(frame, app, tab.x + 8.0, tab, label, p.text_muted, tab);
        app.hits.agent.push(tab, hit);
        field.w -= 44.0;
    }
    icons::search(
        frame,
        (field.x + 11.0, center(field).1),
        0.85,
        p.text_dim,
        area,
    );
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && !picker.context_focus;
    let caret = draw_bar_field(
        app,
        frame,
        Rect::new(field.x + 24.0, field.y, field.w - 24.0, field.h),
        &mut picker.filter,
        "搜索所有模型和供应商…",
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(field, AgentHit::PickerSearchField);
    frame.rect_clipped(
        Rect::new(area.x, area.bottom() - 1.0, area.w, 1.0),
        0.0,
        ui::soft_divider(&p),
        card,
    );
}

/// 【Winc Agent】【模型导航】在 list 左侧按供应商去重，绘制 picker 的可滚动图标列和后端入口，hover 指示当前悬停项。
pub(super) fn rail(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    picker: &mut AgentPickerState,
    hover: Option<AgentHit>,
) {
    let area = Rect::new(list.x - RAIL, list.y, RAIL, list.h);
    picker.rail_area = area;
    let p = app.palette.clone();
    frame.rect_clipped(
        Rect::new(area.right() - 1.0, area.y, 1.0, area.h),
        0.0,
        ui::soft_divider(&p),
        area,
    );
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();
    // 1. 保留原始候选索引，切换供应商后仍按完整模型引用提交
    for (i, item) in picker.items.iter().enumerate() {
        let provider = item.provider();
        if provider.is_empty() || !seen.insert(provider) {
            continue;
        }
        let active =
            picker.provider_filter.as_deref() == Some(provider) && picker.filter.text().is_empty();
        entries.push((
            AgentHit::PickerProvider(i),
            provider,
            provider,
            active,
            true,
        ));
    }
    for (i, tab) in picker.route_tabs.iter().enumerate() {
        let active = tab.active && picker.provider_filter.is_none();
        entries.push((
            AgentHit::PickerBackendTab(i),
            tab.spec_id.as_str(),
            tab.label.as_str(),
            active,
            tab.available,
        ));
    }
    // 2. 图标列与模型列表分别裁剪和滚动，部分可见项只响应可见区域
    let step = 30.0;
    picker.rail_max = (entries.len() as f32 * step + 6.0 - area.h).max(0.0);
    picker.rail_scroll = picker.rail_scroll.clamp(0.0, picker.rail_max);
    for (i, (hit, id, label, active, available)) in entries.into_iter().enumerate() {
        let tile = Rect::new(
            area.x + 5.0,
            area.y + 4.0 + i as f32 * step - picker.rail_scroll,
            28.0,
            28.0,
        );
        let clip = tile.intersect(area);
        if clip.h < 1.0 {
            continue;
        }
        if active || hover == Some(hit) {
            frame.rect_clipped(
                tile,
                6.0,
                if active {
                    ui::neutral_selected(&p, p.popup_bg)
                } else {
                    p.hover
                },
                area,
            );
        }
        let ink = if !available {
            p.text_dim
        } else if active {
            p.accent
        } else {
            p.text
        };
        if matches!(hit, AgentHit::PickerProvider(_)) {
            let initials = id.chars().take(2).collect::<String>().to_uppercase();
            model_logo::draw_provider_logo_in_box(
                app, frame, id, label, "", &initials, tile, 18.0, ink, clip,
            );
        } else if id == "builtin" {
            model_logo::draw_picker_item_logo(
                app,
                frame,
                AgentPickerKind::Backend,
                id,
                label,
                center(tile),
                ink,
                clip,
            );
        } else {
            let tag = label.chars().take(2).collect::<String>().to_uppercase();
            model_logo::draw_provider_logo_in_box(
                app, frame, id, label, "", &tag, tile, 17.0, ink, clip,
            );
        }
        app.hits.agent.push(clip, hit);
    }
}

/// 【Winc Agent】【模型候选】绘制 row 中的 item，只有跨供应商列表显示来源，clip 限制可见范围。
pub(super) fn draw_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    item: &AgentPickerItem,
    show_provider: bool,
) {
    let p = app.palette.clone();
    let cy = center(row).1;
    if item.active {
        icons::done(frame, (row.right() - 16.0, cy), p.text_muted, clip);
    }
    let provider = item.provider();
    let mut end = row.right() - 30.0;
    if show_provider && !provider.is_empty() && row.w > 210.0 {
        let width = (row.w * 0.24).min(92.0);
        let name = truncate_end(frame, provider, app.fonts.ui_small, width);
        let x = end - frame.measure(cpui_render::Font::ui(app.fonts.ui_small), &name);
        ui_text_small(frame, app, x, row, &name, p.text_dim, clip);
        end = x - 10.0;
    }
    let id = item
        .id
        .strip_prefix(provider)
        .and_then(|s| s.strip_prefix('/'))
        .unwrap_or(&item.id);
    let label = if item.label.is_empty() || item.label == item.id {
        id
    } else {
        &item.label
    };
    let text = truncate_end(frame, label, app.fonts.ui, (end - row.x - 10.0).max(1.0));
    crate::view::ui_text(frame, app, row.x + 10.0, row, &text, p.text, clip);
}
