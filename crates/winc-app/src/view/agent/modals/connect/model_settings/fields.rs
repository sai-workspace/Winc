//! 【Winc Agent】【模型设置控件】统一绘制输入瓦片、分段选择器、开关卡片与分组容器。

use cpui_render::{Color, Font, Frame, Rect};

use crate::app::agent::AgentHit;
use crate::app::agent::connect::model_settings::ModelSettingsState;
use crate::app::agent::connect::{ConnectFormField, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::view::agent::ui;
use crate::view::{draw_bar_field, truncate_end, ui_text_small};
use winc_theme::Palette;

/// 模型高级设置弹框的纵向尺寸与间距参数（按卡片高度等比缩放）。
#[derive(Clone, Copy)]
pub(super) struct SettingsMetrics {
    pub(super) scale: f32,
    pub(super) model_columns: usize,
    pub(super) capacity_columns: usize,
    pub(super) price_columns: usize,
    pub(super) stacked_segments: bool,
    pub(super) header_h: f32,
    pub(super) footer_h: f32,
    pub(super) pad_y: f32,
    pub(super) pad_x: f32,
    pub(super) heading_h: f32,
    pub(super) tile_h: f32,
    pub(super) label_h: f32,
    pub(super) seg_h: f32,
    pub(super) toggle_h: f32,
    pub(super) in_gap: f32,
    pub(super) section_gap: f32,
}

impl SettingsMetrics {
    /// 【Winc Agent】【模型设置】按弹框宽高推导自适应尺寸参数。
    ///
    /// 参数:
    /// - `width`: 弹框宽度
    /// - `height`: 弹框高度
    ///
    /// 返回:
    /// - 自适应后的间距与控件高度集合
    pub(super) fn for_size(width: f32, height: f32) -> Self {
        let scale = (height / 500.0).min(width / 620.0).clamp(0.52, 1.0);
        Self {
            scale,
            model_columns: if width < 440.0 { 1 } else { 2 },
            capacity_columns: if width < 345.0 {
                1
            } else if width < 520.0 {
                2
            } else {
                3
            },
            price_columns: if width < 345.0 {
                1
            } else if width < 520.0 {
                2
            } else {
                4
            },
            stacked_segments: width < 440.0,
            header_h: (48.0 * scale).max(18.0),
            footer_h: (44.0 * scale).max(18.0),
            pad_y: (8.0 * scale).max(2.0),
            pad_x: (12.0 * scale).clamp(4.0, 12.0),
            heading_h: (14.0 * scale).max(7.0),
            tile_h: (36.0 * scale).max(17.0),
            label_h: (12.0 * scale).max(7.0),
            seg_h: (24.0 * scale).max(13.0),
            toggle_h: (28.0 * scale).max(13.0),
            in_gap: (4.0 * scale).max(1.0),
            section_gap: (7.0 * scale).max(2.0),
        }
    }

    /// 【Winc Agent】【模型设置】按字段行数返回普通分区卡片高度。
    ///
    /// 参数:
    /// - `rows`: 当前分区的字段行数。
    ///
    /// 返回:
    /// - 包含标题、内边距和字段间距的卡片高度。
    pub(super) fn field_section_card_h(&self, rows: usize) -> f32 {
        self.pad_y * 2.0
            + self.heading_h
            + self.in_gap
            + self.tile_h * rows as f32
            + self.in_gap * rows.saturating_sub(1) as f32
    }

    /// 【Winc Agent】【模型设置】返回分段选择行的自适应高度。
    ///
    /// 返回:
    /// - 宽屏单行或窄屏标签上下排列的高度。
    pub(super) fn labeled_segment_h(&self) -> f32 {
        self.seg_h
            + if self.stacked_segments {
                self.label_h + self.in_gap
            } else {
                0.0
            }
    }

    /// 【Winc Agent】【模型设置】返回能力与推理分区卡片高度。
    pub(super) fn ability_card_h(&self) -> f32 {
        self.pad_y * 2.0
            + self.heading_h
            + self.in_gap
            + self.labeled_segment_h()
            + self.in_gap
            + self.labeled_segment_h()
            + self.in_gap
            + self.toggle_h
            + self.in_gap
            + self.labeled_segment_h()
    }
}

/// 分段选择器单个选项。
pub(super) struct SegmentItem<'a> {
    pub(super) label: &'a str,
    pub(super) selected: bool,
    pub(super) enabled: bool,
    pub(super) hit: ConnectHit,
}

/// 【Winc Agent】【模型设置】计算输入框与卡片的基础表面色。
pub(super) fn input_surface(p: &Palette) -> Color {
    ui::composer_surface(p)
}

/// 【Winc Agent】【模型设置】返回分区卡片底色。
fn section_surface(p: &Palette) -> Color {
    ui::tinted_surface(p.popup_bg, p.text_dim, if p.dark { 0.045 } else { 0.025 })
}

/// 【Winc Agent】【模型设置分组】绘制带柔和分组卡片的标题区，返回下方内容区域。
///
/// 参数:
/// - `app`: 当前应用状态
/// - `frame`: 当前绘制帧
/// - `clip`: 内容裁剪区域
/// - `rect`: 分组卡片外框
/// - `title`: 分组标题
/// - `metrics`: 当前布局参数
///
/// 返回:
/// - 分组标题下方可用于摆放字段的内部区域
pub(super) fn draw_section_card(
    app: &App,
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    title: &str,
    metrics: &SettingsMetrics,
) -> Rect {
    if rect.w <= 4.0 || rect.h <= 4.0 {
        return Rect::new(rect.x, rect.y, 0.0, 0.0);
    }
    let palette = &*app.palette;
    ui::draw_bordered_card(
        frame,
        rect,
        10.0,
        ui::soft_divider(palette),
        section_surface(palette),
        clip,
    );
    let pad_x = metrics.pad_x.min(rect.w / 4.0);
    let pad_y = metrics.pad_y.min(rect.h / 4.0);
    let inner = Rect::new(
        rect.x + pad_x,
        rect.y + pad_y,
        (rect.w - pad_x * 2.0).max(1.0),
        (rect.h - pad_y * 2.0).max(1.0),
    );
    let head = Rect::new(inner.x, inner.y, inner.w, metrics.heading_h.min(inner.h));
    if head.w > 10.0 {
        let title_text = truncate_end(frame, title, app.fonts.ui_small, head.w);
        ui_text_small(frame, app, inner.x, head, &title_text, palette.text, clip);
    }
    Rect::new(
        inner.x,
        head.bottom() + metrics.in_gap,
        inner.w,
        (inner.h - head.h - metrics.in_gap).max(0.0),
    )
}

/// 【Winc Agent】【模型设置字段】绘制标签在上、输入在下的输入瓦片并登记命中选择区。
///
/// 参数:
/// - `app`: 当前应用状态
/// - `frame`: 当前绘制帧
/// - `settings`: 模型设置草稿
/// - `clip`: 内容裁剪区域
/// - `field`: 对应字段
/// - `label`: 字段标签
/// - `placeholder`: 输入占位提示
/// - `rect`: 瓦片区域
/// - `metrics`: 当前布局参数
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_setting_tile(
    app: &mut App,
    frame: &mut Frame<'_>,
    settings: &mut ModelSettingsState,
    clip: Rect,
    field: ConnectFormField,
    label: &str,
    placeholder: &str,
    rect: Rect,
    metrics: &SettingsMetrics,
) {
    if rect.w <= 2.0 || rect.h <= 2.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let label_h = metrics.label_h.min(rect.h * 0.5);
    let label_rect = Rect::new(rect.x, rect.y, rect.w, label_h);
    let label_text = truncate_end(frame, label, app.fonts.ui_small, label_rect.w);
    ui_text_small(
        frame,
        app,
        label_rect.x,
        label_rect,
        &label_text,
        p.text_muted,
        clip,
    );
    let input_h = (rect.h - label_h - metrics.in_gap).max(1.0);
    let input = Rect::new(
        rect.x,
        label_rect.bottom() + metrics.in_gap,
        rect.w,
        input_h,
    );
    let focused =
        app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && settings.focused == field;
    let base = input_surface(p);
    let fill = if focused {
        ui::tinted_surface(base, p.accent, 0.06)
    } else {
        base
    };
    let border = if focused { p.accent } else { ui::hairline(p) };
    ui::draw_bordered_card(frame, input, 7.0, border, fill, clip);
    let caret = draw_bar_field(
        app,
        frame,
        input.inset((7.0 * metrics.scale).max(4.0), 0.0),
        model_setting_text(settings, field),
        placeholder,
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    if let Some(visible) = clipped_hit(input, clip) {
        app.hits
            .agent
            .push(visible, AgentHit::Connect(ConnectHit::EditorField(field)));
    }
}

/// 【Winc Agent】【模型设置分段】绘制带左侧标签的分段选择器。
///
/// 参数:
/// - `app`: 当前应用状态
/// - `frame`: 当前绘制帧
/// - `clip`: 内容裁剪区域
/// - `rect`: 整行区域
/// - `label`: 左侧行标签
/// - `items`: 分段选项列表
/// - `metrics`: 当前弹窗的自适应布局参数。
///
/// 返回:
/// - 无返回值。
pub(super) fn draw_labeled_segments(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    label: &str,
    items: &[SegmentItem<'_>],
    metrics: &SettingsMetrics,
) {
    if rect.w <= 4.0 || rect.h <= 2.0 || items.is_empty() {
        return;
    }
    let label_w = (rect.w * 0.14).clamp(36.0, 72.0).min(rect.w * 0.45);
    if metrics.stacked_segments {
        let label_rect = Rect::new(rect.x, rect.y, rect.w, metrics.label_h.min(rect.h));
        let label_text = truncate_end(frame, label, app.fonts.ui_small, label_rect.w);
        {
            let palette = std::sync::Arc::clone(&app.palette);
            ui_text_small(
                frame,
                app,
                label_rect.x,
                label_rect,
                &label_text,
                palette.text_muted,
                clip,
            );
        }
        let segment_y = label_rect.bottom() + metrics.in_gap;
        draw_segmented(
            app,
            frame,
            clip,
            Rect::new(
                rect.x,
                segment_y,
                rect.w,
                (rect.bottom() - segment_y).max(0.0),
            ),
            items,
        );
        return;
    }
    let label_rect = Rect::new(rect.x, rect.y, label_w, rect.h);
    let label_text = truncate_end(frame, label, app.fonts.ui_small, label_rect.w);
    {
        let palette = std::sync::Arc::clone(&app.palette);
        ui_text_small(
            frame,
            app,
            label_rect.x,
            label_rect,
            &label_text,
            palette.text_muted,
            clip,
        );
    }
    let gap = (6.0 * (rect.h / 24.0).clamp(0.5, 1.0)).clamp(2.0, 6.0);
    let seg_rect = Rect::new(
        rect.x + label_w + gap,
        rect.y,
        (rect.w - label_w - gap).max(1.0),
        rect.h,
    );
    draw_segmented(app, frame, clip, seg_rect, items);
}

/// 【Winc Agent】【模型设置分段】绘制单个分段选择器并登记每个选项的点击区域。
///
/// 参数:
/// - `app`: 当前应用状态
/// - `frame`: 当前绘制帧
/// - `clip`: 内容裁剪区域
/// - `rect`: 分段控件区域
/// - `items`: 分段选项列表
fn draw_segmented(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    items: &[SegmentItem<'_>],
) {
    if rect.w <= 2.0 || rect.h <= 2.0 || items.is_empty() {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let font = Font::ui(app.fonts.ui_small);
    let gap = (rect.h * 0.12).clamp(1.5, 3.5);
    let n = items.len() as f32;
    let item_w = ((rect.w - gap * (n - 1.0)) / n).max(1.0);
    let base = input_surface(p);
    let (mouse_x, mouse_y) = app.mouse_position();
    for (idx, item) in items.iter().enumerate() {
        let r = Rect::new(rect.x + idx as f32 * (item_w + gap), rect.y, item_w, rect.h);
        let visible = r.intersect(clip);
        if visible.w <= 0.5 || visible.h <= 0.5 {
            continue;
        }
        let hit = AgentHit::Connect(item.hit);
        let hovered =
            item.enabled && app.pointer.hover == Hover::Agent(hit) && r.contains(mouse_x, mouse_y);
        let (fill, color) = if item.selected && item.enabled {
            (
                if hovered {
                    p.accent_fill.alpha(0.86)
                } else {
                    p.accent_fill
                },
                p.text_on_accent,
            )
        } else if item.selected {
            (ui::tinted_surface(base, p.text_dim, 0.10), p.text_dim)
        } else if !item.enabled {
            (ui::tinted_surface(base, p.text_dim, 0.04), p.text_dim)
        } else if hovered {
            (ui::hover_over(base, p), p.text)
        } else {
            (base, p.text_muted)
        };
        // 1. 选中态使用强调填充，未选中态保留极细描边维持分段边界
        if item.selected && item.enabled {
            frame.rect_clipped(r, 7.0, fill, visible);
        } else {
            ui::draw_bordered_card(frame, r, 7.0, ui::hairline(p), fill, visible);
        }
        let shown = truncate_end(frame, item.label, app.fonts.ui_small, (r.w - 8.0).max(4.0));
        let tw = frame.measure(font, &shown);
        let tx = r.x + ((r.w - tw) / 2.0).max(3.0);
        ui_text_small(frame, app, tx, r, &shown, color, visible);
        app.hits.agent.push(visible, hit);
    }
}

/// 【Winc Agent】【模型设置开关】绘制带滑动开关的整块能力卡片。
///
/// 参数:
/// - `app`: 当前应用状态
/// - `frame`: 当前绘制帧
/// - `clip`: 内容裁剪区域
/// - `rect`: 开关卡片区域
/// - `label`: 能力名称
/// - `selected`: 是否开启
/// - `action`: 点击后执行的动作
pub(super) fn draw_toggle_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    label: &str,
    selected: bool,
    action: ConnectHit,
) {
    if rect.w <= 4.0 || rect.h <= 2.0 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hit = AgentHit::Connect(action);
    let (mouse_x, mouse_y) = app.mouse_position();
    let hovered = app.pointer.hover == Hover::Agent(hit) && rect.contains(mouse_x, mouse_y);
    let base = input_surface(p);
    let fill = if selected {
        ui::tinted_surface(base, p.accent, if hovered { 0.15 } else { 0.10 })
    } else if hovered {
        ui::hover_over(base, p)
    } else {
        base
    };
    let border = if selected {
        p.accent.alpha(if hovered { 0.72 } else { 0.52 })
    } else {
        ui::hairline(p)
    };
    ui::draw_bordered_card(frame, rect, 8.0, border, fill, clip);
    let track_h = (rect.h * 0.52).clamp(10.0, 16.0);
    let track_w = (track_h * 1.85).clamp(20.0, 30.0);
    let inset = (10.0 * (rect.h / 28.0).clamp(0.5, 1.0)).clamp(5.0, 10.0);
    let track = Rect::new(
        rect.right() - inset - track_w,
        rect.y + (rect.h - track_h) / 2.0,
        track_w,
        track_h,
    );
    // 1. 右侧绘制双层滑动开关：底轨加圆形滑块
    let track_fill = if selected {
        p.accent_fill
    } else {
        ui::tinted_surface(base, p.text_muted, 0.22)
    };
    frame.rect_clipped(track, track_h / 2.0, track_fill, clip);
    let knob_d = (track_h - 4.0).max(4.0);
    let knob_x = if selected {
        track.right() - 2.0 - knob_d
    } else {
        track.x + 2.0
    };
    let knob = Rect::new(knob_x, track.y + 2.0, knob_d, knob_d);
    frame.rect_clipped(
        knob,
        knob_d / 2.0,
        if selected {
            p.text_on_accent
        } else {
            p.text_muted
        },
        clip,
    );
    let label_room = (track.x - rect.x - inset - 6.0).max(4.0);
    let shown = truncate_end(frame, label, app.fonts.ui_small, label_room);
    ui_text_small(
        frame,
        app,
        rect.x + inset,
        rect,
        &shown,
        if selected { p.text } else { p.text_muted },
        clip,
    );
    if let Some(visible) = clipped_hit(rect, clip) {
        app.hits.agent.push(visible, hit);
    }
}

/// 【Winc Agent】【模型设置字段】返回草稿中指定字段的文本输入。
///
/// 参数:
/// - `settings`: 当前模型设置草稿
/// - `field`: 目标字段
///
/// 返回:
/// - 对应字段的可编辑文本
fn model_setting_text(
    settings: &mut ModelSettingsState,
    field: ConnectFormField,
) -> &mut TextField {
    match field {
        ConnectFormField::ModelSettingsName => &mut settings.name,
        ConnectFormField::ModelSettingsBaseUrl => &mut settings.base_url,
        ConnectFormField::ModelSettingsContextWindow => &mut settings.context_window,
        ConnectFormField::ModelSettingsContextLimit => &mut settings.context_limit,
        ConnectFormField::ModelSettingsMaxTokens => &mut settings.max_tokens,
        ConnectFormField::ModelSettingsCostInput => &mut settings.cost_input,
        ConnectFormField::ModelSettingsCostOutput => &mut settings.cost_output,
        ConnectFormField::ModelSettingsCostCacheRead => &mut settings.cost_cache_read,
        ConnectFormField::ModelSettingsCostCacheWrite => &mut settings.cost_cache_write,
        _ => unreachable!(),
    }
}

/// 【Winc Agent】【模型设置命中区域】裁剪控件区域并忽略完全不可见项。
///
/// 参数:
/// - `rect`: 控件完整区域
/// - `clip`: 可见内容区域
///
/// 返回:
/// - 可见交集，不可见时返回空值
pub(super) fn clipped_hit(rect: Rect, clip: Rect) -> Option<Rect> {
    let visible = rect.intersect(clip);
    (visible.w > 0.5 && visible.h > 0.5).then_some(visible)
}
