//! 【Winc Agent】【模型列表布局】统一计算供应商模型列表的分组、换行、键盘定位与总高度。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::connect::{EditorModelListing, ProviderEditorState};

pub(super) const CHIP_H: f32 = 24.0;
const CHIP_DETAIL_H: f32 = 36.0;
pub(super) const CHIP_CONTEXT_W: f32 = 40.0;
pub(super) const CHIP_CONTEXT_GAP: f32 = 14.0;
const CHIP_GAP_X: f32 = 6.0;
const CHIP_GAP_Y: f32 = 5.0;
pub(super) const MAKER_HEAD_H: f32 = 17.0;
const MAKER_GAP: f32 = 6.0;

/// 芯片区内的单个已定位芯片条目。
pub(super) struct PlacedChip {
    pub(super) group_idx: usize,
    pub(super) chip_idx: usize,
    pub(super) visible_pos: usize,
    /// 相对模型卡片顶部 (`mbox.y`) 的局部矩形。
    pub(super) rect: Rect,
}

/// 芯片区内的单个原厂分组标题位置。
pub(super) struct PlacedMakerHeader {
    pub(super) group_idx: usize,
    pub(super) y: f32,
}

/// 模型卡片整体测量与流式芯片几何结果（供高度测量、键盘滚入与绘制共用，确保零偏差）。
pub(in super::super) struct ModelsPanelLayout {
    pub(in super::super) total_h: f32,
    pub(super) search_row_y: Option<f32>,
    pub(super) chips_top_y: f32,
    pub(in super::super) manual_row_y: f32,
    pub(super) maker_headers: Vec<PlacedMakerHeader>,
    pub(super) chips: Vec<PlacedChip>,
    pub(super) expand_pill: Option<Rect>,
}

impl ModelsPanelLayout {
    /// 返回指定 `visible_pos` 芯片相对模型卡片顶部的 `(y, height)`，供键盘导航精确滚动。
    pub(in super::super) fn chip_band(&self, visible_pos: usize) -> Option<(f32, f32)> {
        self.chips
            .iter()
            .find(|c| c.visible_pos == visible_pos)
            .map(|c| (c.rect.y, c.rect.h))
    }
}

/// 【模型芯片】【计算流式布局与总高度】预排原厂标题、自动换行胶囊芯片与「展开其余」按钮。
///
/// 参数:
/// - `frame`: 文本测量帧
/// - `font_small`: 小字号尺寸
/// - `ed`: 编辑器状态
/// - `listing`: 原厂分组模型展示数据
/// - `card_w`: 模型卡片总宽度
///
/// 返回:
/// - 像素级精确的 [`ModelsPanelLayout`]
pub(in super::super) fn compute_models_panel_layout(
    frame: &mut Frame<'_>,
    font_small: f32,
    ed: &ProviderEditorState,
    listing: &EditorModelListing,
    card_w: f32,
) -> ModelsPanelLayout {
    let inner_w = (card_w - 20.0).max(120.0);
    let font = Font::ui(font_small);
    let mut y = 8.0_f32;

    // 1. 头部操作栏高度
    y += 26.0;

    // 2. 有模型时预留内联搜索框
    let search_row_y = if !ed.models.is_empty() {
        let sy = y;
        y += 30.0;
        Some(sy)
    } else {
        None
    };

    // 3. 原厂分组与流式换行芯片布局
    let chips_top_y = y;
    let mut maker_headers = Vec::new();
    let mut chips = Vec::new();
    let mut expand_pill = None;

    if listing.groups.is_empty() {
        y += 24.0;
    } else {
        for (gi, group) in listing.groups.iter().enumerate() {
            if gi > 0 {
                y += MAKER_GAP;
            }
            if listing.show_group_headers {
                maker_headers.push(PlacedMakerHeader { group_idx: gi, y });
                y += MAKER_HEAD_H + 3.0;
            }
            let mut cx = 0.0_f32;
            let mut row_started = false;
            let mut row_height = CHIP_H;
            for (ci, chip) in group.chips.iter().enumerate() {
                let chip_w = measure_chip_width(
                    frame,
                    font,
                    &chip.label,
                    &chip.model_id,
                    &chip.context_short,
                    inner_w,
                );
                let chip_h = if chip.model_id != chip.label {
                    CHIP_DETAIL_H
                } else {
                    CHIP_H
                };
                if row_started && cx + chip_w > inner_w + 0.5 {
                    cx = 0.0;
                    y += row_height + CHIP_GAP_Y;
                    row_height = chip_h;
                } else {
                    row_height = row_height.max(chip_h);
                }
                chips.push(PlacedChip {
                    group_idx: gi,
                    chip_idx: ci,
                    visible_pos: chip.visible_pos,
                    rect: Rect::new(10.0 + cx, y, chip_w, chip_h),
                });
                cx += chip_w + CHIP_GAP_X;
                row_started = true;
            }
            if row_started {
                y += row_height;
            }
        }

        // 超过默认上限时在芯片末尾追加「展开其余 N 个模型」胶囊
        if listing.hidden_rest_count > 0 {
            let rest_lbl = format!("展开其余 {} 个模型", listing.hidden_rest_count);
            let rest_w = (frame.measure(font, &rest_lbl) + 20.0).min(inner_w);
            y += CHIP_GAP_Y + 2.0;
            expand_pill = Some(Rect::new(10.0, y, rest_w, CHIP_H));
            y += CHIP_H;
        }
    }

    // 4. 底部手动添加模型行（`.mfoot`）
    y += 8.0;
    let manual_row_y = y;
    y += 26.0 + 8.0;

    ModelsPanelLayout {
        total_h: y,
        search_row_y,
        chips_top_y,
        manual_row_y,
        maker_headers,
        chips,
        expand_pill,
    }
}

/// 测量单颗胶囊芯片所需逻辑宽度（预留固定左侧 19px 勾选槽位与可选右侧容量短标）。
fn measure_chip_width(
    frame: &mut Frame<'_>,
    font: Font,
    label: &str,
    model_id: &str,
    ctx_short: &str,
    max_w: f32,
) -> f32 {
    let label_w = frame.measure(font, label);
    if model_id != label {
        let id_width = frame
            .measure(font, model_id)
            .min((max_w - CHIP_CONTEXT_W - 28.0).max(32.0));
        let context_width = if ctx_short.is_empty() {
            0.0
        } else {
            frame.measure(font, ctx_short) + CHIP_CONTEXT_GAP
        };
        return (19.0 + label_w.max(id_width + context_width) + 9.0).clamp(78.0, max_w);
    }
    let ctx_w = if ctx_short.is_empty() {
        0.0
    } else {
        frame.measure(font, ctx_short) + 6.0
    };
    (19.0 + label_w + ctx_w + 9.0).clamp(58.0, max_w)
}
