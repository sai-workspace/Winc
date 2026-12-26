//! 【Winc Agent】【Magpie 风格模型选择器视图入口】负责浮层响应式尺寸计算、
//! 锚定定位与五段式布局编排：
//! 1. 顶栏标题、副标题、「按供应商 | 按厂商」分段开关与 `/connect` 快捷入口（`header`）；
//! 2. 工具栏搜索输入框与「全部 | 已显示 | 排序」三段视图切换（`header`）；
//! 3. 主体分栏：左侧独立滚动分组与三态复选框边栏（`rail`）+ 右侧可折叠模型/排序列表（`list`）；
//! 4. 显隐底栏：「只显示我勾选的模型」开关与「全部隐藏 · 全部显示」二段确认（`footer`）；
//! 5. 可选运行时控制条：上下文上限折叠面板与推理思考强度滑块（复用 `picker_context` / `picker_chrome`）。

mod footer;
mod header;
mod list;
mod order_list;
mod rail;

use cpui_render::{Frame, Rect};

use super::picker_chrome::model_footer;
use super::picker_context::{draw_context_limit_section, measure_context_section_height};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::view::agent::ui;
use crate::view::draw_card;

/// 双列模式推荐逻辑宽度（对齐 Magpie `.pop.am-pop.railed` 的 580px）。
const RAILED_PREFERRED_W: f32 = 580.0;
/// 单列或排序模式推荐逻辑宽度。
const SINGLE_PREFERRED_W: f32 = 420.0;
/// 浮层最大逻辑高度（对齐 Magpie `max-height: 560px` 兼顾底栏思考强度条）。
const MAX_CARD_H: f32 = 560.0;
/// 底栏显隐工具条高度。
const VISIBILITY_FOOTER_H: f32 = 38.0;
/// 底部推理思考强度与上下文容量条高度。
const RUNTIME_FOOTER_H: f32 = 36.0;

/// 【Winc Agent】【模型选择器】绘制紧贴输入台模型按钮上方的 Magpie 风格独立 `/model` 浮层。
///
/// 参数:
/// - `app`: 应用全局状态
/// - `frame`: 当前渲染帧
pub(in crate::view::agent::modals) fn draw_anchored(app: &mut App, frame: &mut Frame<'_>) {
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

        // 1. 读取当前会话的思考强度选项与内置内核上下文上限视图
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
        let show_runtime_footer = has_effort_bar || context_view.is_some();
        let runtime_h = if show_runtime_footer {
            RUNTIME_FOOTER_H
        } else {
            0.0
        };

        picker.sync_filter();

        // 2. 计算响应窗口宽度的浮卡尺寸：窄停靠栏自动向窗口安全区舒展，避免挤压双列
        let win = app.layout.window;
        let max_w = (win.w - 20.0).max(260.0);
        let wants_rail = !picker.is_ordering()
            && (picker.groups().len() >= 2 || picker.route_tabs.len() > 1)
            && max_w >= 460.0;
        let preferred_w = if wants_rail {
            RAILED_PREFERRED_W
        } else {
            SINGLE_PREFERRED_W
        };
        let card_w = preferred_w.min(max_w);
        let railed = picker.shows_rail(card_w);

        let header_h = header::measure_header_height(picker, railed);
        let tools_h = header::measure_tools_height();
        let natural_list_h = list::measure_natural_list_height(picker, railed);
        let bottom_h = VISIBILITY_FOOTER_H + context_h + runtime_h;
        let raw_h = header_h + tools_h + natural_list_h + bottom_h + 6.0;
        let max_h = MAX_CARD_H.min((win.h - 24.0).max(200.0));
        let card_h = raw_h.clamp(220.0_f32.min(max_h), max_h);

        let card = compute_model_popover_rect(app, card_w, card_h);
        draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
        app.hits.agent.modal_card = Some(card);

        // 3. 顶部标题区与搜索/视图分段工具栏
        let tools_y = header::draw_header(app, frame, card, picker, railed, hover);
        let body_top = header::draw_tools(app, frame, card, tools_y, picker, hover);

        // 4. 中部主体区：双列（左栏 + 右列表）或单列全宽列表
        let vis_footer_top = card.bottom() - bottom_h;
        let body_h = (vis_footer_top - body_top).max(40.0);
        let body_rect = Rect::new(card.x + 1.0, body_top, (card.w - 2.0).max(40.0), body_h);

        if railed {
            let rail_w = if card.w >= 540.0 { 188.0 } else { 158.0 };
            let rail_rect = Rect::new(body_rect.x + 4.0, body_rect.y, rail_w, body_rect.h);
            let list_rect = Rect::new(
                rail_rect.right() + 4.0,
                body_rect.y,
                (body_rect.right() - rail_rect.right() - 8.0).max(80.0),
                body_rect.h,
            );
            rail::draw_rail(app, frame, rail_rect, picker, hover);
            list::draw_body_list(app, frame, list_rect, picker, hover);
        } else {
            picker.rail_area = Rect::default();
            picker.rail_max = 0.0;
            let list_rect = Rect::new(
                body_rect.x + 4.0,
                body_rect.y,
                (body_rect.w - 8.0).max(80.0),
                body_rect.h,
            );
            list::draw_body_list(app, frame, list_rect, picker, hover);
        }

        // 5. Magpie 风格显隐控制底栏（只显示我勾选的模型 + 全部隐藏 · 全部显示 / 默认排序）
        let vis_foot = Rect::new(card.x, vis_footer_top, card.w, VISIBILITY_FOOTER_H);
        footer::draw_visibility_footer(app, frame, vis_foot, picker, hover);

        // 6. 可选底部上下文上限折叠面板与推理思考强度条
        if let Some(ctx_view) = context_view.as_ref().filter(|_| context_h > 0.0) {
            let ctx_rect = Rect::new(
                card.x,
                card.bottom() - runtime_h - context_h,
                card.w,
                context_h,
            );
            draw_context_limit_section(app, frame, ctx_rect, ctx_view, picker, hover);
        }
        if show_runtime_footer {
            let foot = Rect::new(card.x, card.bottom() - runtime_h, card.w, runtime_h);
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
            None,
        )));
    }
}

/// 计算模型浮层紧贴输入台模型按钮上方的屏幕矩形；窄停靠栏时向窗口内侧安全舒展避免双列被挤压。
fn compute_model_popover_rect(app: &App, card_w: f32, card_h: f32) -> Rect {
    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    let composer = app.hits.agent.composer_card;
    let bounds = if main.w >= card_w + 16.0 { main } else { win };

    let (raw_x, raw_y) = match (
        app.hits.agent.hit_rect(AgentHit::ComposerPickModel),
        composer,
    ) {
        (Some(anchor), Some(c)) => (anchor.right() - card_w, c.y - card_h - 8.0),
        (Some(anchor), None) => (anchor.right() - card_w, anchor.y - card_h - 8.0),
        (None, Some(c)) => (c.right() - card_w - 8.0, c.y - card_h - 8.0),
        (None, None) => (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0),
    };

    let min_x = (bounds.x + 10.0).max(win.x + 10.0);
    let max_x = (bounds.right() - card_w - 10.0)
        .min(win.right() - card_w - 10.0)
        .max(min_x);
    let min_y = win.y + 10.0;
    let max_y = (win.bottom() - card_h - 10.0).max(min_y);
    Rect::new(
        raw_x.clamp(min_x, max_x).round(),
        raw_y.clamp(min_y, max_y).round(),
        card_w.round(),
        card_h.round(),
    )
}
