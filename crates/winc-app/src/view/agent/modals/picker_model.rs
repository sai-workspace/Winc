//! 【Winc Agent】【模型列表】在固定列中区分模型名称、来源与当前会话标记。

use cpui_render::{Frame, Rect};

use crate::app::App;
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
    let provider = if item.active {
        item.badge.strip_prefix("当前 · ").unwrap_or("")
    } else {
        item.badge.as_str()
    };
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

/// 根据当前查询和结果数在列表下方绘制可用操作，窄面板优先显示数量。
pub(super) fn draw_hint(
    app: &App,
    frame: &mut Frame<'_>,
    card: Rect,
    y: f32,
    count: usize,
    picker: &AgentPickerState,
) {
    let area = Rect::new(card.x + 12.0, y, card.w - 24.0, 22.0);
    let escape = if picker.filter.text().is_empty() {
        "关闭"
    } else {
        "清空"
    };
    let msg = format!(
        "{count} / {} 个模型    ↑↓ 选择    Enter 切换    Esc {escape}",
        picker.items.len()
    );
    let shown = truncate_end(frame, &msg, app.fonts.ui_small, area.w);
    ui_text_small(frame, app, area.x, area, &shown, app.palette.text_dim, area);
}
