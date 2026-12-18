//! 【Winc Agent】【独立模型选择浮层视图】专为 `/model` 复合浮层构建的锚定 Popover 渲染器：
//! - 顶栏：实时模型与供应商搜索栏 + 「全部 / 快捷」目录开关 + `/connect` 新增入口；
//! - 左轨：以清晰分割线将「本地供应商筛选」与「ACP 运行时后端切换」两种语义分离；
//! - 主列：单行紧凑模型候选、目录分组分割线、跨供应商来源提示与独立滚动条；
//! - 底栏：按需展开的内置内核上下文上限调节区 + 推理思考强度滑块与容量按钮。

use cpui_render::{Font, Frame, Rect};

use super::draw_modal_scrollbar;
use super::picker_chrome::model_footer;
use super::picker_context::{draw_context_limit_section, measure_context_section_height};
use crate::app::agent::model_picker::{ModelEntry, ModelPickerFocus, ModelPickerState};
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::{model_logo, ui};
use crate::view::{center, draw_bar_field, draw_card, truncate_end, ui_text, ui_text_small};

const RAIL_W: f32 = 40.0;
const HEADER_H: f32 = 38.0;
const ROW_H: f32 = 34.0;
const PREFERRED_W: f32 = 416.0;
const RAIL_STEP: f32 = 30.0;
const RAIL_DIVIDER_H: f32 = 9.0;

/// 绘制紧贴输入台模型按钮上方的独立 `/model` 模型与路由选择浮层。
pub(super) fn draw_anchored(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::ModelPicker(picker) = &mut modal {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        let hover = match app.pointer.hover {
            Hover::Agent(h) => Some(h),
            _ => None,
        };

        let effort_choices: Vec<(String, String, bool)> = app
            .agent
            .config_options
            .iter()
            .find(|c| c.id == "thought_level" || c.category == "thought_level")
            .map(|opt| {
                opt.options
                    .iter()
                    .map(|o| (o.value.clone(), o.name.clone(), o.value == opt.current_value))
                    .collect()
            })
            .unwrap_or_default();
        let has_effort_bar = effort_choices.len() >= 2;
        let context_view = app.agent_model_context_limit_view();
        let context_h = if picker.context.open {
            measure_context_section_height(context_view.as_ref(), picker)
        } else {
            0.0
        };

        picker.sync_filter();
        let filtered = picker.filtered_indices();
        let visible_rows = filtered.len().clamp(1, 6);
        let list_h = visible_rows.max(5) as f32 * ROW_H;
        let show_footer = has_effort_bar || context_view.is_some();
        let effort_h = if show_footer { 38.0 } else { 0.0 };
        let footer_h = context_h + effort_h;

        let win = app.layout.window;
        let available = if app.hits.agent.main_area.w >= 360.0 {
            app.hits.agent.main_area.w.min(win.w)
        } else {
            win.w
        };
        let card_w = PREFERRED_W.min((available - 20.0).max(180.0));
        let card_h = (HEADER_H + list_h + footer_h + 6.0).min((win.h - 24.0).max(120.0));

        let card = compute_model_popover_rect(app, card_w, card_h);
        draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
        app.hits.agent.modal_card = Some(card);

        // 1. 顶部搜索框 + 目录切换 + 新增接入入口
        draw_search_header(app, frame, card, picker, hover);

        // 2. 左侧双语义导航轨（本地供应商筛选 / 运行时后端切换）与右侧模型列表
        let list_top = card.y + HEADER_H;
        let list_bottom = card.bottom() - footer_h - if show_footer { 0.0 } else { 6.0 };
        let list = Rect::new(
            card.x + RAIL_W + 1.0,
            list_top,
            (card.w - RAIL_W - 2.0).max(40.0),
            (list_bottom - list_top).max(26.0),
        );
        draw_rail(app, frame, list, picker, hover);
        draw_model_list(app, frame, list, picker, &filtered, hover);

        // 3. 底部上下文上限调节面板（折叠展开）
        if let Some(ctx_view) = context_view.as_ref().filter(|_| context_h > 0.0) {
            let ctx_rect = Rect::new(
                card.x,
                card.bottom() - effort_h - context_h,
                card.w,
                context_h,
            );
            draw_context_limit_section(app, frame, ctx_rect, ctx_view, picker, hover);
        }

        // 4. 底部推理思考强度滑块与生效上下文容量按钮
        if show_footer {
            let foot = Rect::new(card.x, card.bottom() - effort_h, card.w, effort_h);
            model_footer(
                app,
                frame,
                foot,
                picker,
                &effort_choices,
                context_view.as_ref(),
                hover,
            );
        }
    }
    app.agent.modal = Some(modal);
    draw_hover_tip(app, frame);
}

/// 绘制顶栏搜索框、快捷/全部目录切换按钮及新增供应商 `+` 按钮。
fn draw_search_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) {
    let p = app.palette.clone();
    let area = Rect::new(card.x + 1.0, card.y + 1.0, card.w - 2.0, HEADER_H - 1.0);
    let add = Rect::new(area.right() - 33.0, area.y + 5.0, 26.0, 26.0);
    if hover == Some(AgentHit::PickerAddProvider) {
        frame.rect_clipped(add, 5.0, p.hover, area);
    }
    icons::plus(frame, center(add), 9.0, p.text_muted, area);
    app.hits.agent.push(add, AgentHit::PickerAddProvider);

    let mut field = Rect::new(area.x + 6.0, area.y + 4.0, add.x - area.x - 10.0, 28.0);
    if picker.shows_catalog_toggle() {
        let hit = AgentHit::PickerModelCatalog;
        let tab = Rect::new(add.x - 44.0, add.y, 42.0, add.h);
        if hover == Some(hit) {
            frame.rect_clipped(tab, 5.0, p.hover, area);
        }
        let label = if picker.is_compact() { "全部" } else { "快捷" };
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
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
        && picker.focus == ModelPickerFocus::Search;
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

/// 绘制左侧可独立滚动的导航轨：上半区为本地供应商筛选，分割线下方为 ACP 后端路由切换。
fn draw_rail(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) {
    let area = Rect::new(list.x - RAIL_W, list.y, RAIL_W, list.h);
    picker.rail_area = area;
    let p = app.palette.clone();
    frame.rect_clipped(
        Rect::new(area.right() - 1.0, area.y, 1.0, area.h),
        0.0,
        ui::soft_divider(&p),
        area,
    );

    let has_providers = !picker.providers.is_empty();
    let has_routes = !picker.route_tabs.is_empty();
    let has_divider = has_providers && has_routes;
    let total_h = picker.providers.len() as f32 * RAIL_STEP
        + if has_divider { RAIL_DIVIDER_H } else { 0.0 }
        + picker.route_tabs.len() as f32 * RAIL_STEP
        + 6.0;
    picker.rail_max = (total_h - area.h).max(0.0);
    picker.rail_scroll = picker.rail_scroll.clamp(0.0, picker.rail_max);

    let mut y = area.y + 4.0 - picker.rail_scroll;

    // 1. 本地供应商筛选区（仅在当前内置内核模型列表内做筛选，不切换运行时后端）
    for (idx, provider) in picker.providers.iter().enumerate() {
        let tile = Rect::new(area.x + 5.0, y, 28.0, 28.0);
        y += RAIL_STEP;
        let clip = tile.intersect(area);
        if clip.h < 1.0 {
            continue;
        }
        let hit = AgentHit::PickerProvider(idx);
        let active = picker.is_provider_active(provider);
        draw_rail_tile_bg(frame, &p, tile, area, active, hover == Some(hit));
        let ink = if active { p.accent } else { p.text };
        let initials = provider.chars().take(2).collect::<String>().to_uppercase();
        model_logo::draw_provider_logo_in_box(
            app, frame, provider, provider, "", &initials, tile, 18.0, ink, clip,
        );
        app.hits.agent.push(clip, hit);
    }

    // 2. 语义分割线：将「本地供应商筛选」与「切换执行后端」视觉隔开
    if has_divider {
        let div_y = y + 3.0;
        let div_rect = Rect::new(area.x + 9.0, div_y, 20.0, 1.0);
        if div_rect.intersect(area).h >= 1.0 {
            frame.rect_clipped(div_rect, 0.0, ui::soft_divider(&p), area);
        }
        y += RAIL_DIVIDER_H;
    }

    // 3. 运行时后端路由切换区（「本地供应商」内核与外部 ACP 后端）
    for (idx, tab) in picker.route_tabs.iter().enumerate() {
        let tile = Rect::new(area.x + 5.0, y, 28.0, 28.0);
        y += RAIL_STEP;
        let clip = tile.intersect(area);
        if clip.h < 1.0 {
            continue;
        }
        let hit = AgentHit::PickerBackendTab(idx);
        let active = tab.active && !picker.is_provider_filter_active();
        draw_rail_tile_bg(frame, &p, tile, area, active, hover == Some(hit));
        let ink = if !tab.available {
            p.text_dim
        } else if active {
            p.accent
        } else {
            p.text
        };
        if tab.spec_id == "builtin" {
            model_logo::draw_picker_item_logo(
                app,
                frame,
                AgentPickerKind::Backend,
                &tab.spec_id,
                &tab.label,
                center(tile),
                ink,
                clip,
            );
        } else {
            let tag = tab.label.chars().take(2).collect::<String>().to_uppercase();
            model_logo::draw_provider_logo_in_box(
                app,
                frame,
                &tab.spec_id,
                &tab.label,
                "",
                &tag,
                tile,
                17.0,
                ink,
                clip,
            );
        }
        app.hits.agent.push(clip, hit);
    }
}

fn draw_rail_tile_bg(
    frame: &mut Frame<'_>,
    p: &crate::theme::Palette,
    tile: Rect,
    area: Rect,
    active: bool,
    hovered: bool,
) {
    if active || hovered {
        frame.rect_clipped(
            tile,
            6.0,
            if active {
                ui::neutral_selected(p, p.popup_bg)
            } else {
                p.hover
            },
            area,
        );
    }
}

/// 绘制右侧模型候选列表与原生滚动条。
fn draw_model_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    list: Rect,
    picker: &mut ModelPickerState,
    filtered: &[usize],
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;

    if filtered.is_empty() {
        picker.selected = 0;
        picker.scroll = 0.0;
        picker.max_scroll = 0.0;
        picker.reveal_selected = false;
        let empty_msg = if picker.items.is_empty() {
            "暂无可用模型"
        } else {
            "未找到匹配项"
        };
        ui_text_small(
            frame,
            app,
            list.x + 8.0,
            Rect::new(list.x, list.y + 4.0, list.w, 22.0),
            empty_msg,
            p.text_dim,
            list,
        );
        return;
    }

    picker.selected = picker.selected.min(filtered.len() - 1);
    let total_h = filtered.len() as f32 * ROW_H;
    let max_scroll = (total_h - list.h).max(0.0);
    picker.max_scroll = max_scroll;
    if picker.reveal_selected {
        let sel_top = picker.selected as f32 * ROW_H;
        let sel_bottom = sel_top + ROW_H;
        if sel_top < picker.scroll {
            picker.scroll = sel_top;
        } else if sel_bottom > picker.scroll + list.h {
            picker.scroll = (sel_bottom - list.h).max(0.0);
        }
        picker.reveal_selected = false;
    }
    picker.scroll = picker.scroll.clamp(0.0, max_scroll);

    let has_bar = max_scroll > 0.5;
    let row_w = (list.w - if has_bar { 7.0 } else { 0.0 }).max(40.0);
    let multiple = picker.has_multiple_providers(filtered);
    let show_dividers = picker.shows_catalog_dividers();

    let first_pos = (picker.scroll / ROW_H).floor().max(0.0) as usize;
    let end_pos = (((picker.scroll + list.h) / ROW_H).ceil().max(0.0) as usize).min(filtered.len());

    for (pos, &orig_idx) in filtered
        .iter()
        .enumerate()
        .take(end_pos)
        .skip(first_pos)
    {
        let item = &picker.items[orig_idx];
        let row_y = list.y + pos as f32 * ROW_H - picker.scroll;
        let row = Rect::new(list.x, row_y, row_w, ROW_H);
        let row_clip = row.intersect(list);
        if row_clip.w <= 0.5 || row_clip.h <= 0.5 {
            continue;
        }
        let hit = AgentHit::PickerItem(pos);
        let is_sel = pos == picker.selected;
        let row_hov = hover == Some(hit);
        if row_hov {
            draw_row_hover_highlight(app, frame, row, row_clip, is_sel);
        } else if is_sel {
            frame.rect_clipped(
                row,
                0.0,
                ui::neutral_selected(p, p.popup_bg),
                row_clip,
            );
        }
        app.hits.agent.push(row_clip, hit);

        if show_dividers
            && pos > 0
            && item.provider_str() != picker.items[filtered[pos - 1]].provider_str()
        {
            frame.rect_clipped(
                Rect::new(row.x + 6.0, row.y - 1.0, row.w - 12.0, 1.0),
                0.0,
                ui::soft_divider(p),
                list,
            );
        }
        draw_model_row(app, frame, row, row_clip, item, multiple);
    }

    if has_bar && list.h > 26.0 {
        let track = Rect::new(
            list.right() - SCROLLBAR_THUMB,
            list.y + 2.0,
            SCROLLBAR_THUMB,
            (list.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            picker.scroll,
            total_h,
            list.h,
            0.0,
            list,
        );
    }
}

/// 悬停高亮叠加在当前背景色上，保持键盘选中状态依然可辨识。
fn draw_row_hover_highlight(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    selected: bool,
) {
    let p = &app.palette;
    let base = if selected {
        ui::neutral_selected(p, p.popup_bg)
    } else {
        p.popup_bg
    };
    let fill = ui::tinted_surface(base, p.accent, if p.dark { 0.22 } else { 0.12 });
    frame.rect_clipped(row, 0.0, fill, clip);
}

/// 绘制单行模型候选项（左侧模型名称、跨供应商时右侧来源名、当前项对勾）。
fn draw_model_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    item: &ModelEntry,
    show_provider: bool,
) {
    let p = app.palette.clone();
    let cy = center(row).1;
    if item.active {
        icons::done(frame, (row.right() - 16.0, cy), p.text_muted, clip);
    }
    let provider = item.provider_str();
    let mut end = row.right() - 30.0;
    if show_provider && !provider.is_empty() && row.w > 210.0 {
        let width = (row.w * 0.24).min(92.0);
        let name = truncate_end(frame, provider, app.fonts.ui_small, width);
        let x = end - frame.measure(Font::ui(app.fonts.ui_small), &name);
        ui_text_small(frame, app, x, row, &name, p.text_dim, clip);
        end = x - 10.0;
    }
    let text = truncate_end(
        frame,
        item.display_label(),
        app.fonts.ui,
        (end - row.x - 10.0).max(1.0),
    );
    ui_text(frame, app, row.x + 10.0, row, &text, p.text, clip);
}

/// 绘制模型浮层内的延迟悬停提示卡片。
fn draw_hover_tip(app: &App, frame: &mut Frame<'_>) {
    if !matches!(app.agent.modal, Some(AgentModal::ModelPicker(_))) {
        return;
    }
    let Hover::Agent(hit) = app.pointer.hover else {
        return;
    };
    if !hit.is_modal_hit()
        || !hit.has_tooltip()
        || !app
            .overlays
            .tooltip
            .since
            .is_some_and(|since| since.elapsed() >= app.tooltip_delay())
    {
        return;
    }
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

/// 计算模型浮层紧贴输入台模型按钮上方的屏幕矩形，并钳位在安全边界内。
fn compute_model_popover_rect(app: &App, card_w: f32, card_h: f32) -> Rect {
    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    let composer = app.hits.agent.composer_card;
    let bounds = if main.w >= card_w + 16.0 { main } else { win };

    let (raw_x, raw_y) = if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickModel)
    {
        (anchor.right() - card_w, anchor.y - card_h - 8.0)
    } else if let Some(c) = composer {
        (c.right() - card_w - 8.0, c.y - card_h - 6.0)
    } else {
        (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
    };

    let min_x = (bounds.x + 8.0).max(win.x + 8.0);
    let max_x = (bounds.right() - card_w - 8.0)
        .min(win.right() - card_w - 8.0)
        .max(min_x);
    let min_y = win.y + 10.0;
    let max_y = (win.bottom() - card_h - 10.0).max(min_y);
    Rect::new(
        raw_x.clamp(min_x, max_x).round(),
        raw_y.clamp(min_y, max_y).round(),
        card_w,
        card_h,
    )
}
