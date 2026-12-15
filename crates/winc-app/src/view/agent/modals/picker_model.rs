//! 【Winc Agent】【模型列表】在固定列中区分模型名称、来源与当前会话标记。

use cpui_render::{Frame, Rect};

use crate::app::App;
use crate::app::agent::AgentHit;
use crate::app::agent::modals::{AgentPickerItem, AgentPickerKind, AgentPickerState};
use crate::icons;
use crate::view::agent::model_logo::draw_picker_item_logo;
use crate::view::{truncate_end, ui_text_small};

/// 在指定行和裁剪区域内绘制一条模型候选，键盘高亮由外层列表处理。
pub(super) fn draw_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    item: &AgentPickerItem,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let cy = row.y + row.h * 0.5;
    draw_picker_item_logo(
        app,
        frame,
        AgentPickerKind::Model,
        &item.id,
        &item.label,
        (row.x + 16.0, cy),
        p.text,
        clip,
    );

    // 1. 右侧固定预留当前标记和来源，长名称不会挤掉供应商
    if item.active {
        icons::done(frame, (row.right() - 14.0, cy), p.accent, clip);
    }
    let provider = item.provider();
    let right = row.right() - 26.0;
    let mut end = right;
    if !provider.is_empty() {
        let width = (row.w * 0.25).min(112.0);
        let shown = truncate_end(frame, provider, app.fonts.ui_small, width);
        ui_text_small(
            frame,
            app,
            right - width,
            row,
            &shown,
            if item.active { p.accent } else { p.text_muted },
            clip,
        );
        end -= width + 8.0;
    }

    // 2. 名称下方保留模型 ID 或上下文信息，兼容不带供应商前缀的 ACP 模型
    let x = row.x + 30.0;
    let width = (end - x).max(1.0);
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
    let detail = if item.detail.is_empty() && id != label {
        id
    } else {
        &item.detail
    };
    let name = truncate_end(frame, label, app.fonts.ui_small, width);
    let title = if detail.is_empty() {
        row
    } else {
        Rect::new(x, row.y + 1.0, width, 15.0)
    };
    ui_text_small(frame, app, x, title, &name, p.text, clip);
    if !detail.is_empty() {
        let shown = truncate_end(frame, detail, app.fonts.ui_small, width);
        ui_text_small(
            frame,
            app,
            x,
            Rect::new(x, cy, width, 15.0),
            &shown,
            p.text_dim,
            clip,
        );
    }
}

/// 【Winc Agent】【模型目录】根据查询和结果数绘制完整目录及接入入口，保留独立点击区域。
pub(super) fn draw_actions(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    y: f32,
    count: usize,
    picker: &AgentPickerState,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let area = Rect::new(card.x + 8.0, y + 4.0, card.w - 16.0, 25.0);
    let right_w = 100.0_f32.min(area.w * 0.49);
    let right = Rect::new(area.right() - right_w, area.y, right_w, area.h);
    let left = Rect::new(area.x, area.y, area.w - right_w - 4.0, area.h);
    let divider = crate::view::agent::ui::soft_divider(&p);
    frame.rect_clipped(Rect::new(area.x, y, area.w, 1.0), 0.0, divider, card);
    let label = if picker.compact_models() {
        format!("更多模型（{}）", picker.items.len())
    } else if picker.model_catalog {
        format!("返回快捷列表 · {count}")
    } else {
        format!("{count} 个模型")
    };
    let toggle = picker.compact_models() || picker.model_catalog;
    if toggle {
        let hit = AgentHit::PickerModelCatalog;
        if hover == Some(hit) {
            frame.rect_clipped(left, 5.0, p.hover, card);
        }
        app.hits.agent.push(left, hit);
        if left.w > 144.0 {
            crate::view::agent::ui::draw_keycap_pill(
                app,
                frame,
                left.right() - 6.0,
                area.y + area.h / 2.0,
                "Tab",
                left,
            );
        }
    }
    let text = truncate_end(
        frame,
        &label,
        app.fonts.ui_small,
        left.w - if toggle && left.w > 144.0 { 50.0 } else { 10.0 },
    );
    ui_text_small(
        frame,
        app,
        left.x + 6.0,
        left,
        &text,
        if toggle { p.text } else { p.text_dim },
        left,
    );
    if hover == Some(AgentHit::PickerAddProvider) {
        frame.rect_clipped(right, 5.0, p.hover, card);
    }
    icons::plus(
        frame,
        (right.x + 12.0, right.y + right.h / 2.0),
        8.0,
        p.accent,
        right,
    );
    let label = if picker
        .route_tabs
        .iter()
        .any(|tab| tab.active && !tab.is_local_provider)
    {
        "管理后端"
    } else {
        "接入供应商"
    };
    ui_text_small(frame, app, right.x + 22.0, right, label, p.accent, right);
    app.hits.agent.push(right, AgentHit::PickerAddProvider);
}
