//! 【设置】【应用图标】计算图标网格尺寸和鼠标命中范围。

use super::*;

/// 应用图标缩略图的边长（逻辑像素），含图标四周的透明边。
const ICON_THUMB: f32 = 60.0;
/// 应用图标 SVG 中底板四周的透明边占边长的比例（52 / 1024）。
pub const ICON_MARGIN: f32 = 52.0 / 1024.0;
/// 应用图标下面一行名称的高度（逻辑像素，含与图标之间的空）。
const ICON_NAME_H: f32 = 22.0;
/// 应用图标两排之间的间距（逻辑像素）。
const ICON_ROW_GAP: f32 = 8.0;
/// 应用图标一组上下的留白（逻辑像素）。
pub(super) const ICON_GRID_PAD: f32 = 12.0;

/// 应用图标全部款式排成每排 [`THEME_COLUMNS`] 个时整组的高度（逻辑像素），含上下的留白。
pub(in crate::layout::settings) fn icon_grid_height() -> f32 {
    let rows = winc_config::AppIcon::ALL.len().div_ceil(THEME_COLUMNS) as f32;
    rows * (ICON_THUMB + ICON_NAME_H) + (rows - 1.0) * ICON_ROW_GAP + ICON_GRID_PAD * 2.0
}

/// 返回应用图标一行中 `(x, y)` 处的款式。
pub(in crate::layout::settings) fn icon_part(
    row: &SettingRow,
    x: f32,
    y: f32,
) -> Option<SettingsPart> {
    winc_config::AppIcon::ALL
        .into_iter()
        .enumerate()
        .find(|&(i, _)| icon_tile(row.control, i).contains(x, y))
        .map(|(_, icon)| SettingsPart::AppIcon(icon))
}

/// 返回应用图标格子 `control` 里第 `index` 个款式（连同下方的名称）占的区域：每排均分，
/// 图标和名称在其中水平居中。
pub fn icon_tile(control: Rect, index: usize) -> Rect {
    let w = (control.w / THEME_COLUMNS as f32).floor();
    let left = ((control.w - w * THEME_COLUMNS as f32) / 2.0).floor();
    let col = (index % THEME_COLUMNS) as f32;
    let row = (index / THEME_COLUMNS) as f32;
    Rect::new(
        control.x + left + col * w,
        control.y + row * (ICON_THUMB + ICON_NAME_H + ICON_ROW_GAP),
        w,
        ICON_THUMB + ICON_NAME_H,
    )
}

/// 返回款式的图标本身（含四周的透明边）的区域：在 `tile` 上部水平居中。
pub fn icon_thumb(tile: Rect) -> Rect {
    Rect::new(
        (tile.x + (tile.w - ICON_THUMB) / 2.0).round(),
        tile.y,
        ICON_THUMB,
        ICON_THUMB,
    )
}
