//! 【Winc Agent】【模型设置分区】按模型信息、容量、定价、能力与推理四个卡片组织字段布局。

use cpui_render::{Frame, Rect};
use winc_agent::kernel::ai::{CacheRetention, ThinkingLevel, WireApi};

use super::fields::{
    SegmentItem, SettingsMetrics, draw_labeled_segments, draw_section_card, draw_setting_tile,
    draw_toggle_card,
};
use crate::app::App;
use crate::app::agent::connect::model_settings::ModelSettingsState;
use crate::app::agent::connect::{ConnectFormField, ConnectHit};

/// 【Winc Agent】【模型设置】绘制模型高级设置的全部字段分区。
///
/// 参数:
/// - `app`: 当前应用状态
/// - `frame`: 当前绘制帧
/// - `settings`: 模型设置草稿
/// - `content`: 卡片标题与底栏之间的可用内容区域
/// - `metrics`: 当前自适应布局参数
pub(super) fn draw_body(
    app: &mut App,
    frame: &mut Frame<'_>,
    settings: &mut ModelSettingsState,
    content: Rect,
    metrics: &SettingsMetrics,
) {
    if content.w <= 4.0 || content.h <= 4.0 {
        return;
    }
    let col_gap = (10.0 * metrics.scale).max(4.0);
    if std::mem::take(&mut settings.reveal_focus)
        && let Some((field_top, field_bottom)) = focused_field_bounds(settings.focused, metrics)
    {
        let field_top = content.y + field_top;
        let field_bottom = content.y + field_bottom;
        if field_top < content.y + settings.scroll {
            settings.scroll = (field_top - content.y).max(0.0);
        } else if field_bottom > content.bottom() + settings.scroll {
            settings.scroll = (field_bottom - content.bottom()).max(0.0);
        }
    }
    let mut y = content.y - settings.scroll;

    // 1. 模型信息：显示名称与独立接口地址并排
    let model_rows = 2_usize.div_ceil(metrics.model_columns.max(1));
    let card = Rect::new(
        content.x,
        y,
        content.w,
        metrics.field_section_card_h(model_rows),
    );
    let inner = draw_section_card(app, frame, content, card, "模型信息", metrics);
    let model_fields = [
        (
            ConnectFormField::ModelSettingsName,
            "显示名称",
            "模型显示名称",
        ),
        (
            ConnectFormField::ModelSettingsBaseUrl,
            "独立接口地址",
            "留空时继承供应商地址",
        ),
    ];
    draw_field_grid(
        app,
        frame,
        settings,
        content,
        inner,
        &model_fields,
        metrics.model_columns,
        col_gap,
        metrics,
    );
    y += card.h + metrics.section_gap;

    // 2. 容量设置：上下文窗口、最大输出与上下文使用上限并排
    let capacity_rows = 3_usize.div_ceil(metrics.capacity_columns.max(1));
    let card = Rect::new(
        content.x,
        y,
        content.w,
        metrics.field_section_card_h(capacity_rows),
    );
    let inner = draw_section_card(app, frame, content, card, "容量设置 · Token", metrics);
    let capacity_fields = [
        (
            ConnectFormField::ModelSettingsContextWindow,
            "上下文窗口",
            "Token 数",
        ),
        (
            ConnectFormField::ModelSettingsMaxTokens,
            "最大输出",
            "Token 数",
        ),
        (
            ConnectFormField::ModelSettingsContextLimit,
            "上下文使用上限",
            "留空时使用完整容量",
        ),
    ];
    draw_field_grid(
        app,
        frame,
        settings,
        content,
        inner,
        &capacity_fields,
        metrics.capacity_columns,
        col_gap,
        metrics,
    );
    y += card.h + metrics.section_gap;

    // 3. 定价：四个单价字段以四列瓦片紧凑排布
    let price_rows = 4_usize.div_ceil(metrics.price_columns.max(1));
    let card = Rect::new(
        content.x,
        y,
        content.w,
        metrics.field_section_card_h(price_rows),
    );
    let inner = draw_section_card(
        app,
        frame,
        content,
        card,
        "定价（USD / 每百万 Token）",
        metrics,
    );
    let costs = [
        (ConnectFormField::ModelSettingsCostInput, "输入价格"),
        (ConnectFormField::ModelSettingsCostOutput, "输出价格"),
        (ConnectFormField::ModelSettingsCostCacheRead, "缓存读取"),
        (ConnectFormField::ModelSettingsCostCacheWrite, "缓存写入"),
    ];
    let cost_fields = costs.map(|(field, label)| (field, label, "0"));
    draw_field_grid(
        app,
        frame,
        settings,
        content,
        inner,
        &cost_fields,
        metrics.price_columns,
        col_gap,
        metrics,
    );
    y += card.h + metrics.section_gap;

    // 4. 能力与推理：协议、缓存策略、能力开关与推理强度统一收进一张卡片
    let card = Rect::new(content.x, y, content.w, metrics.ability_card_h());
    let inner = draw_section_card(app, frame, content, card, "请求能力与推理", metrics);
    let mut row_y = inner.y;

    // 1. 接口协议分段
    let api_items = [
        SegmentItem {
            label: "继承",
            selected: settings.api.is_none(),
            enabled: true,
            hit: ConnectHit::SetModelSettingsApi(None),
        },
        SegmentItem {
            label: "Chat",
            selected: settings.api == Some(WireApi::OpenAiCompletions),
            enabled: true,
            hit: ConnectHit::SetModelSettingsApi(Some(WireApi::OpenAiCompletions)),
        },
        SegmentItem {
            label: "Responses",
            selected: settings.api == Some(WireApi::OpenAiResponses),
            enabled: true,
            hit: ConnectHit::SetModelSettingsApi(Some(WireApi::OpenAiResponses)),
        },
        SegmentItem {
            label: "Anthropic",
            selected: settings.api == Some(WireApi::AnthropicMessages),
            enabled: true,
            hit: ConnectHit::SetModelSettingsApi(Some(WireApi::AnthropicMessages)),
        },
        SegmentItem {
            label: "Gemini",
            selected: settings.api == Some(WireApi::GoogleGenerativeAi),
            enabled: true,
            hit: ConnectHit::SetModelSettingsApi(Some(WireApi::GoogleGenerativeAi)),
        },
    ];
    draw_labeled_segments(
        app,
        frame,
        content,
        Rect::new(inner.x, row_y, inner.w, metrics.labeled_segment_h()),
        "接口协议",
        &api_items,
        metrics,
    );
    row_y += metrics.labeled_segment_h() + metrics.in_gap;

    // 2. 提示词缓存策略分段
    let retention_items = [
        SegmentItem {
            label: "继承",
            selected: settings.cache_retention.is_none(),
            enabled: true,
            hit: ConnectHit::SetModelSettingsCacheRetention(None),
        },
        SegmentItem {
            label: "关闭",
            selected: settings.cache_retention == Some(CacheRetention::None),
            enabled: true,
            hit: ConnectHit::SetModelSettingsCacheRetention(Some(CacheRetention::None)),
        },
        SegmentItem {
            label: "5 分钟",
            selected: settings.cache_retention == Some(CacheRetention::Short),
            enabled: true,
            hit: ConnectHit::SetModelSettingsCacheRetention(Some(CacheRetention::Short)),
        },
        SegmentItem {
            label: "1 小时",
            selected: settings.cache_retention == Some(CacheRetention::Long),
            enabled: true,
            hit: ConnectHit::SetModelSettingsCacheRetention(Some(CacheRetention::Long)),
        },
    ];
    draw_labeled_segments(
        app,
        frame,
        content,
        Rect::new(inner.x, row_y, inner.w, metrics.labeled_segment_h()),
        "提示词缓存",
        &retention_items,
        metrics,
    );
    row_y += metrics.labeled_segment_h() + metrics.in_gap;

    // 3. 图片输入与推理支持开关卡片
    let half = ((inner.w - col_gap) / 2.0).max(1.0);
    draw_toggle_card(
        app,
        frame,
        content,
        Rect::new(inner.x, row_y, half, metrics.toggle_h),
        "图片输入",
        settings.supports_images,
        ConnectHit::ToggleModelSettingsImages,
    );
    draw_toggle_card(
        app,
        frame,
        content,
        Rect::new(
            inner.x + half + col_gap,
            row_y,
            (inner.w - half - col_gap).max(1.0),
            metrics.toggle_h,
        ),
        "推理支持",
        settings.reasoning,
        ConnectHit::ToggleModelSettingsReasoning,
    );
    row_y += metrics.toggle_h + metrics.in_gap;

    // 4. 推理强度分段：关闭推理时保持可点击但使用弱化样式
    let levels = ThinkingLevel::all();
    let level_items: Vec<SegmentItem<'_>> = levels
        .iter()
        .map(|level| SegmentItem {
            label: level_label(*level),
            selected: settings.thinking_levels.contains(level),
            enabled: settings.reasoning,
            hit: ConnectHit::ToggleModelThinkingLevel(*level),
        })
        .collect();
    draw_labeled_segments(
        app,
        frame,
        content,
        Rect::new(inner.x, row_y, inner.w, metrics.labeled_segment_h()),
        "推理强度",
        &level_items,
        metrics,
    );
}

/// 【Winc Agent】【模型设置焦点】返回输入字段在内容区中的上下位置。
///
/// 参数:
/// - `field`: 当前聚焦的设置字段。
/// - `metrics`: 当前弹窗的自适应布局参数。
///
/// 返回:
/// - 字段相对内容区顶部的位置，非输入字段返回空值。
fn focused_field_bounds(field: ConnectFormField, metrics: &SettingsMetrics) -> Option<(f32, f32)> {
    let model_columns = metrics.model_columns.max(1);
    let capacity_columns = metrics.capacity_columns.max(1);
    let price_columns = metrics.price_columns.max(1);
    let model_height = metrics.field_section_card_h(2_usize.div_ceil(model_columns));
    let capacity_height = metrics.field_section_card_h(3_usize.div_ceil(capacity_columns));
    let (section_top, row, columns) = match field {
        ConnectFormField::ModelSettingsName => (0.0, 0, model_columns),
        ConnectFormField::ModelSettingsBaseUrl => (0.0, 1, model_columns),
        ConnectFormField::ModelSettingsContextWindow => {
            (model_height + metrics.section_gap, 0, capacity_columns)
        }
        ConnectFormField::ModelSettingsMaxTokens => {
            (model_height + metrics.section_gap, 1, capacity_columns)
        }
        ConnectFormField::ModelSettingsContextLimit => {
            (model_height + metrics.section_gap, 2, capacity_columns)
        }
        ConnectFormField::ModelSettingsCostInput => (
            model_height + metrics.section_gap + capacity_height + metrics.section_gap,
            0,
            price_columns,
        ),
        ConnectFormField::ModelSettingsCostOutput => (
            model_height + metrics.section_gap + capacity_height + metrics.section_gap,
            1,
            price_columns,
        ),
        ConnectFormField::ModelSettingsCostCacheRead => (
            model_height + metrics.section_gap + capacity_height + metrics.section_gap,
            2,
            price_columns,
        ),
        ConnectFormField::ModelSettingsCostCacheWrite => (
            model_height + metrics.section_gap + capacity_height + metrics.section_gap,
            3,
            price_columns,
        ),
        _ => return None,
    };
    let row = row / columns;
    let field_top = section_top
        + metrics.pad_y
        + metrics.heading_h
        + metrics.in_gap
        + row as f32 * (metrics.tile_h + metrics.in_gap);
    Some((field_top, field_top + metrics.tile_h))
}

/// 【Winc Agent】【模型设置滚动】计算字段分组完整内容高度。
///
/// 参数:
/// - `metrics`: 当前弹窗的自适应布局参数。
///
/// 返回:
/// - 标题区和四个分组所需的总高度。
pub(super) fn content_height(metrics: &SettingsMetrics) -> f32 {
    let section_gap = metrics.section_gap;
    let model_rows = 2_usize.div_ceil(metrics.model_columns.max(1));
    let capacity_rows = 3_usize.div_ceil(metrics.capacity_columns.max(1));
    let price_rows = 4_usize.div_ceil(metrics.price_columns.max(1));
    metrics.field_section_card_h(model_rows)
        + metrics.field_section_card_h(capacity_rows)
        + metrics.field_section_card_h(price_rows)
        + metrics.ability_card_h()
        + section_gap * 3.0
}

/// 【Winc Agent】【模型设置网格】按列数排列字段并计算分组所需高度。
///
/// 参数:
/// - `app`: 当前应用状态。
/// - `frame`: 当前绘制帧。
/// - `settings`: 当前模型设置草稿。
/// - `clip`: 输入控件裁剪区域。
/// - `inner`: 分组标题下方的字段区域。
/// - `fields`: 字段标识、标签和占位提示。
/// - `columns`: 每行字段数量。
/// - `gap`: 字段之间的间距。
/// - `metrics`: 当前自适应布局参数。
///
/// 返回:
/// - 字段网格的绘制高度。
fn draw_field_grid(
    app: &mut App,
    frame: &mut Frame<'_>,
    settings: &mut ModelSettingsState,
    clip: Rect,
    inner: Rect,
    fields: &[(ConnectFormField, &str, &str)],
    columns: usize,
    gap: f32,
    metrics: &SettingsMetrics,
) -> f32 {
    if fields.is_empty() || columns == 0 || inner.w <= 0.0 {
        return 0.0;
    }
    let columns = columns.min(fields.len());
    let rows = fields.len().div_ceil(columns);
    let tile_w = ((inner.w - gap * columns.saturating_sub(1) as f32) / columns as f32).max(1.0);
    for (index, (field, label, placeholder)) in fields.iter().enumerate() {
        let row = index / columns;
        let col = index % columns;
        let rect = Rect::new(
            inner.x + col as f32 * (tile_w + gap),
            inner.y + row as f32 * (metrics.tile_h + metrics.in_gap),
            tile_w,
            metrics.tile_h,
        );
        draw_setting_tile(
            app,
            frame,
            settings,
            clip,
            *field,
            label,
            placeholder,
            rect,
            metrics,
        );
    }
    rows as f32 * metrics.tile_h + rows.saturating_sub(1) as f32 * metrics.in_gap
}

/// 【Winc Agent】【模型设置】返回推理等级的简短中文标签。
fn level_label(level: ThinkingLevel) -> &'static str {
    match level {
        ThinkingLevel::Off => "关闭",
        ThinkingLevel::Minimal => "最小",
        ThinkingLevel::Low => "低",
        ThinkingLevel::Medium => "中",
        ThinkingLevel::High => "高",
        ThinkingLevel::XHigh => "很高",
        ThinkingLevel::Max => "最大",
    }
}
