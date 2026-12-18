//! 【Winc Agent】【模型选择器顶栏与工具栏视图】对应 Magpie `.am-head` 与 `.am-tools`：
//! - 顶栏：粗体标题、简明说明、「按供应商 | 按厂商」分段开关、新增接入 `+` 按钮；
//! - 窄屏无左栏且存在多后端时，自动呈现紧凑的后端路由切换条；
//! - 工具栏：圆角搜索框与「全部 | 已显示 | 排序」三段视图切换器。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::model_picker::{
    ModelGroupBy, ModelPickerFocus, ModelPickerHit, ModelPickerState, ModelPickerTab,
};
use crate::app::agent::AgentHit;
use crate::app::{App, Focus};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{center, controls, draw_bar_field, truncate_end, ui_text, ui_text_small};

/// 测量顶栏（标题 + 副标题 + 可选窄屏路由条）逻辑高度。
///
/// 参数:
/// - `picker`: 模型选择器状态
/// - `railed`: 是否已启用左侧分栏
///
/// 返回:
/// - 顶栏所需逻辑高度
pub(super) fn measure_header_height(picker: &ModelPickerState, railed: bool) -> f32 {
    let base = 54.0;
    let needs_inline_routes = !railed && !picker.is_ordering() && picker.route_tabs.len() > 1;
    if needs_inline_routes {
        base + 28.0
    } else {
        base
    }
}

/// 测量工具栏（搜索框 + 全部/已显示/排序分段）逻辑高度。
///
/// 返回:
/// - 工具栏所需逻辑高度
pub(super) fn measure_tools_height() -> f32 {
    38.0
}

/// 【模型选择器】【绘制顶栏】渲染标题、「按供应商 | 按厂商」分段、`+` 接入入口与说明行。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框
/// - `picker`: 模型选择器状态
/// - `railed`: 是否启用了左侧分栏
/// - `hover`: 当前悬停控件
///
/// 返回:
/// - 顶栏底边纵坐标（即工具栏起点）
pub(super) fn draw_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    picker: &ModelPickerState,
    railed: bool,
    hover: Option<AgentHit>,
) -> f32 {
    let p = std::sync::Arc::clone(&app.palette);
    let inner_x = card.x + 14.0;
    let inner_w = (card.w - 28.0).max(120.0);
    let row_y = card.y + 12.0;
    let row_h = 26.0;

    // 1. 右上角 `+` 管理供应商/路由入口按钮
    let add_r = Rect::new(inner_x + inner_w - 26.0, row_y, 26.0, row_h);
    let add_hit = AgentHit::PickerAddProvider;
    if hover == Some(add_hit) {
        frame.rect_clipped(add_r, 6.0, p.hover, card);
    }
    icons::plus(frame, center(add_r), 9.0, p.text_muted, add_r);
    app.hits.agent.push(add_r, add_hit);

    // 2. 「按供应商 | 按厂商」分段控件（排序模式下隐藏，对齐 Magpie）
    let mut title_right = add_r.x - 8.0;
    if !picker.is_ordering() && inner_w >= 260.0 {
        let font = Font::ui(app.fonts.ui_small);
        let by_p_lbl = "按供应商";
        let by_m_lbl = "按厂商";
        let w_p = (frame.measure(font, by_p_lbl) + 16.0).ceil();
        let w_m = (frame.measure(font, by_m_lbl) + 16.0).ceil();
        let seg_w = w_p + w_m + 4.0;
        let seg_r = Rect::new(add_r.x - 6.0 - seg_w, row_y, seg_w, row_h);
        let slot_p = Rect::new(seg_r.x + 2.0, seg_r.y + 2.0, w_p, row_h - 4.0);
        let slot_m = Rect::new(slot_p.right(), seg_r.y + 2.0, w_m, row_h - 4.0);
        let active_slot = match picker.group_by {
            ModelGroupBy::Provider => slot_p,
            ModelGroupBy::Maker => slot_m,
        };
        controls::segment_track(frame, &p, seg_r, p.popup_bg, Some(active_slot), card);

        for (mode, slot, label) in [
            (ModelGroupBy::Provider, slot_p, by_p_lbl),
            (ModelGroupBy::Maker, slot_m, by_m_lbl),
        ] {
            let hit = AgentHit::ModelPicker(ModelPickerHit::GroupBy(mode));
            let active = picker.group_by == mode;
            if !active && hover == Some(hit) {
                frame.rect_clipped(slot, 6.0, p.hover, seg_r);
            }
            let tw = frame.measure(font, label);
            let col = if active { p.text } else { p.text_muted };
            ui_text_small(
                frame,
                app,
                slot.x + (slot.w - tw) / 2.0,
                slot,
                label,
                col,
                slot,
            );
            app.hits.agent.push(slot, hit);
        }
        title_right = seg_r.x - 10.0;
    }

    // 3. 左上角标题与说明副标题
    let title = format!("{} 的模型列表", picker.backend_label);
    let title_r = Rect::new(inner_x, row_y, (title_right - inner_x).max(40.0), row_h);
    let shown_title = truncate_end(frame, &title, app.fonts.ui, title_r.w);
    ui_text(frame, app, title_r.x, title_r, &shown_title, p.text, title_r);

    let sub_y = row_y + row_h + 2.0;
    let sub_r = Rect::new(inner_x, sub_y, inner_w, 16.0);
    let subtitle = if picker.is_ordering() {
        "拖动模型行或按 Alt+↑/↓ 调整列表展示顺序。"
    } else {
        "点击切换模型；右侧勾选可管理「已显示」列表。"
    };
    let shown_sub = truncate_end(frame, subtitle, app.fonts.ui_small, sub_r.w);
    ui_text_small(frame, app, sub_r.x, sub_r, &shown_sub, p.text_muted, sub_r);

    let mut next_y = sub_r.bottom() + 4.0;

    // 4. 窄屏单列且存在多个 ACP 后端时，在顶栏下方提供紧凑路由胶囊，确保随时可切换后端
    if !railed && !picker.is_ordering() && picker.route_tabs.len() > 1 {
        let strip = Rect::new(inner_x, next_y + 2.0, inner_w, 24.0);
        let mut x = strip.x;
        let font = Font::ui(app.fonts.ui_small);
        for (idx, tab) in picker.route_tabs.iter().enumerate() {
            let w = (frame.measure(font, &tab.label) + 16.0).ceil();
            if x + w > strip.right() {
                break;
            }
            let r = Rect::new(x, strip.y + 1.0, w, 22.0);
            let hit = AgentHit::PickerBackendTab(idx);
            let bg = if tab.active {
                ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.22 } else { 0.12 })
            } else if hover == Some(hit) {
                p.hover
            } else {
                ui::soft_surface(&p)
            };
            frame.rect_clipped(r, 6.0, bg, strip);
            let col = if tab.active {
                p.accent
            } else if !tab.available {
                p.text_dim
            } else {
                p.text_muted
            };
            ui_text_small(frame, app, r.x + 8.0, r, &tab.label, col, r);
            app.hits.agent.push(r, hit);
            x = r.right() + 6.0;
        }
        next_y = strip.bottom() + 2.0;
    }

    next_y
}

/// 【模型选择器】【绘制工具栏】渲染圆角搜索框与「全部 | 已显示 | 排序」三段视图切换器。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框
/// - `top_y`: 工具栏起始纵坐标
/// - `picker`: 模型选择器状态
/// - `hover`: 当前悬停控件
///
/// 返回:
/// - 工具栏底边纵坐标（即主体分栏起点）
pub(super) fn draw_tools(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    top_y: f32,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) -> f32 {
    let p = std::sync::Arc::clone(&app.palette);
    let inner_x = card.x + 14.0;
    let inner_w = (card.w - 28.0).max(120.0);
    let bar_y = top_y + 4.0;
    let bar_h = 28.0;
    let font = Font::ui(app.fonts.ui_small);

    // 1. 右侧「全部 | 已显示 | 排序」三段切换控件
    let tabs = [
        (ModelPickerTab::All, "全部"),
        (ModelPickerTab::Shown, "已显示"),
        (ModelPickerTab::Order, "排序"),
    ];
    let widths: Vec<f32> = tabs
        .iter()
        .map(|(_, lbl)| (frame.measure(font, lbl) + 18.0).ceil())
        .collect();
    let seg_w = widths.iter().sum::<f32>() + 4.0;
    let seg_r = Rect::new(inner_x + inner_w - seg_w, bar_y, seg_w, bar_h);

    let mut slot_rects = [Rect::default(); 3];
    let mut sx = seg_r.x + 2.0;
    for (i, &w) in widths.iter().enumerate() {
        slot_rects[i] = Rect::new(sx, seg_r.y + 2.0, w, bar_h - 4.0);
        sx += w;
    }
    let active_idx = match picker.tab {
        ModelPickerTab::All => 0,
        ModelPickerTab::Shown => 1,
        ModelPickerTab::Order => 2,
    };
    controls::segment_track(
        frame,
        &p,
        seg_r,
        p.popup_bg,
        Some(slot_rects[active_idx]),
        card,
    );
    for (i, (tab, label)) in tabs.into_iter().enumerate() {
        let slot = slot_rects[i];
        let hit = AgentHit::ModelPicker(ModelPickerHit::Tab(tab));
        let active = picker.tab == tab;
        if !active && hover == Some(hit) {
            frame.rect_clipped(slot, 6.0, p.hover, seg_r);
        }
        let tw = frame.measure(font, label);
        let col = if active { p.text } else { p.text_muted };
        ui_text_small(
            frame,
            app,
            slot.x + (slot.w - tw) / 2.0,
            slot,
            label,
            col,
            slot,
        );
        app.hits.agent.push(slot, hit);
    }

    // 2. 左侧圆角搜索框（排序模式下隐藏，对齐 Magpie）
    if !picker.is_ordering() {
        let search_w = (seg_r.x - inner_x - 8.0).max(60.0);
        let search_r = Rect::new(inner_x, bar_y, search_w, bar_h);
        let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
            && picker.focus == ModelPickerFocus::Search;
        let fill = ui::soft_surface(&p);
        let border = if focused {
            p.accent.alpha(if p.dark { 0.65 } else { 0.55 })
        } else {
            ui::soft_divider(&p)
        };
        ui::draw_bordered_card(frame, search_r, 8.0, border, fill, card);

        icons::search(
            frame,
            (search_r.x + 12.0, center(search_r).1),
            0.85,
            p.text_dim,
            search_r,
        );
        let field_r = Rect::new(
            search_r.x + 25.0,
            search_r.y,
            (search_r.w - 31.0).max(20.0),
            search_r.h,
        );
        let caret = draw_bar_field(app, frame, field_r, &mut picker.filter, "搜索模型", focused);
        if focused {
            app.ime.cursor = caret;
        }
        app.hits.agent.push(search_r, AgentHit::PickerSearchField);
    }

    bar_y + bar_h + 6.0
}
