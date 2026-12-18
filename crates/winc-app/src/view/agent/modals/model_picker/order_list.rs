//! 【Winc Agent】【模型选择器排序列表视图】对应 Magpie `.am-rows.am-order`：
//! 渲染「排序」标签下的扁平已显示模型清单，提供左侧 6 点抓手、1 起始序号、原厂图标、
//! 来源供应商名、悬停上下移快捷按钮与拖拽中的强调色高亮态。

use cpui_render::{Color, Font, Frame, Rect};

use crate::app::agent::model_picker::{ModelPickerHit, ModelPickerState};
use crate::app::agent::AgentHit;
use crate::app::App;
use crate::icons::{self, Direction};
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::modals::draw_modal_scrollbar;
use crate::view::agent::{model_logo, ui};
use crate::view::{center, truncate_end, ui_text, ui_text_small};

/// 排序视图单行逻辑高度（与 `actions::MODEL_ORDER_ROW_H` 一致）。
pub(super) const ORDER_ROW_H: f32 = 32.0;

/// 【模型选择器】【绘制拖拽排序列表】渲染所有当前已显示模型并支持鼠标拖拽与按钮移位。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 列表视口矩形
/// - `picker`: 模型选择器状态
/// - `hover`: 当前鼠标悬停控件
pub(super) fn draw_order_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let shown = picker.ordered_shown_indices();
    if shown.is_empty() {
        picker.selected = 0;
        picker.scroll = 0.0;
        picker.max_scroll = 0.0;
        let msg = "暂无已显示的模型可排序";
        let mw = frame.measure(Font::ui(app.fonts.ui_small), msg);
        let r = Rect::new(area.x + 8.0, area.y + 24.0, (area.w - 16.0).max(40.0), 24.0);
        ui_text_small(
            frame,
            app,
            (r.x + (r.w - mw) / 2.0).max(r.x),
            r,
            msg,
            p.text_dim,
            area,
        );
        return;
    }

    picker.selected = picker.selected.min(shown.len() - 1);
    let total_h = shown.len() as f32 * ORDER_ROW_H + 8.0;
    let max_scroll = (total_h - area.h).max(0.0);
    picker.max_scroll = max_scroll;
    if picker.reveal_selected {
        let top = 4.0 + picker.selected as f32 * ORDER_ROW_H;
        if top < picker.scroll {
            picker.scroll = top;
        } else if top + ORDER_ROW_H > picker.scroll + area.h {
            picker.scroll = (top + ORDER_ROW_H - area.h).max(0.0);
        }
        picker.reveal_selected = false;
    }
    picker.scroll = picker.scroll.clamp(0.0, max_scroll);

    let has_bar = max_scroll > 0.5;
    let row_w = (area.w - if has_bar { SCROLLBAR_THUMB + 5.0 } else { 2.0 }).max(80.0);
    let font_small = Font::ui(app.fonts.ui_small);
    let dragging_id = picker.order_drag.as_ref().map(|d| d.model_id.clone());

    let first = ((picker.scroll - 4.0).max(0.0) / ORDER_ROW_H).floor() as usize;
    let end = (((picker.scroll + area.h) / ORDER_ROW_H).ceil() as usize + 1).min(shown.len());

    for (pos, &item_idx) in shown.iter().enumerate().take(end).skip(first) {
        let item = picker.items[item_idx].clone();
        let y = area.y + 4.0 + pos as f32 * ORDER_ROW_H - picker.scroll;
        let row = Rect::new(area.x + 2.0, y, (row_w - 4.0).max(40.0), ORDER_ROW_H);
        let clip = row.intersect(area);
        if clip.w <= 0.5 || clip.h <= 0.5 {
            continue;
        }
        let hit = AgentHit::ModelPicker(ModelPickerHit::OrderRow(pos));
        let up_hit = AgentHit::ModelPicker(ModelPickerHit::OrderMoveUp(pos));
        let down_hit = AgentHit::ModelPicker(ModelPickerHit::OrderMoveDown(pos));
        let is_drag = dragging_id.as_deref() == Some(item.id.as_str());
        let is_sel = pos == picker.selected;
        let row_hot = hover == Some(hit) || hover == Some(up_hit) || hover == Some(down_hit);
        let cy = center(row).1;

        if is_drag {
            ui::draw_bordered_card(
                frame,
                row,
                8.0,
                p.accent.alpha(0.70),
                ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.20 } else { 0.10 }),
                clip,
            );
        } else if row_hot {
            frame.rect_clipped(row, 8.0, p.hover, clip);
        } else if is_sel {
            frame.rect_clipped(row, 8.0, ui::neutral_selected(&p, p.popup_bg), clip);
        }

        // 1. 左侧 6 点拖拽抓手（悬停、选中或拖拽时显现）
        if is_drag || row_hot || is_sel {
            draw_grip_dots(frame, (row.x + 10.0, cy), p.text_dim, clip);
        }

        // 2. 序号（1..N）+ 原厂图标槽
        let idx_str = format!("{}", pos + 1);
        let iw = frame.measure(font_small, &idx_str);
        ui_text_small(frame, app, row.x + 32.0 - iw, row, &idx_str, p.text_dim, clip);

        let icon_box = Rect::new(row.x + 38.0, cy - 7.5, 15.0, 15.0);
        let _ = model_logo::draw_model_maker_logo(
            app,
            frame,
            &item.maker_key,
            &item.id,
            item.display_label(),
            center(icon_box),
            14.0,
            p.text,
            clip,
        );

        // 3. 右侧悬停单步上移/下移按钮（免拖拽快捷微调）
        let mut right_edge = row.right() - 8.0;
        if row_hot && !is_drag {
            let down_r = Rect::new(right_edge - 20.0, cy - 10.0, 20.0, 20.0);
            let up_r = Rect::new(down_r.x - 22.0, cy - 10.0, 20.0, 20.0);
            let can_down = pos + 1 < shown.len();
            let can_up = pos > 0;
            if can_down {
                if hover == Some(down_hit) {
                    frame.rect_clipped(down_r, 5.0, p.hover, clip);
                }
                icons::chevron(frame, center(down_r), 5.5, Direction::Down, p.text_muted, clip);
                app.hits.agent.push(down_r.intersect(clip), down_hit);
            }
            if can_up {
                if hover == Some(up_hit) {
                    frame.rect_clipped(up_r, 5.0, p.hover, clip);
                }
                icons::chevron(frame, center(up_r), 5.5, Direction::Up, p.text_muted, clip);
                app.hits.agent.push(up_r.intersect(clip), up_hit);
            }
            right_edge = up_r.x - 6.0;
        }

        // 4. 右侧来源供应商名与左侧模型名
        let prov = item.provider_str();
        if !prov.is_empty() && row.w > 220.0 {
            let max_pw = (row.w * 0.28).min(110.0);
            let prov_shown = truncate_end(frame, prov, app.fonts.ui_small, max_pw);
            let pw = frame.measure(font_small, &prov_shown).ceil();
            ui_text_small(frame, app, right_edge - pw, row, &prov_shown, p.text_dim, clip);
            right_edge = right_edge - pw - 10.0;
        }
        let name_x = icon_box.right() + 8.0;
        let name_w = (right_edge - name_x).max(24.0);
        let name_shown = truncate_end(frame, item.display_label(), app.fonts.ui, name_w);
        ui_text(frame, app, name_x, row, &name_shown, p.text, clip);

        let drag_r = Rect::new(row.x, row.y, (right_edge - row.x + 8.0).max(40.0), row.h);
        app.hits.agent.push(drag_r.intersect(clip), hit);
    }

    if has_bar && area.h > 26.0 {
        let track = Rect::new(
            area.right() - SCROLLBAR_THUMB,
            area.y + 2.0,
            SCROLLBAR_THUMB,
            (area.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            picker.scroll,
            total_h,
            area.h,
            0.0,
            area,
        );
    }
}

/// 绘制排序行左侧 2×3 六点拖拽抓手。
fn draw_grip_dots(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let dot = 1.8;
    for dx in [-1.8_f32, 1.8_f32] {
        for dy in [-3.8_f32, 0.0_f32, 3.8_f32] {
            frame.rect_clipped(
                Rect::new(cx + dx - dot / 2.0, cy + dy - dot / 2.0, dot, dot),
                dot / 2.0,
                color,
                clip,
            );
        }
    }
}
