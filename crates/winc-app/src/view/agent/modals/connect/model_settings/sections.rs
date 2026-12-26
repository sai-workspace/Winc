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
    let col_gap = (8.0 * metrics.scale).max(3.0);
    let mut y = content.y;

    // 1. 模型信息：显示名称与独立接口地址并排
    let card = Rect::new(content.x, y, content.w, metrics.section_card_h());
    let inner = draw_section_card(app, frame, content, card, "模型信息", metrics);
    let half = ((inner.w - col_gap) / 2.0).max(1.0);
    draw_setting_tile(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsName,
        "显示名称",
        "模型显示名称",
        Rect::new(inner.x, inner.y, half, metrics.tile_h),
        metrics,
    );
    draw_setting_tile(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsBaseUrl,
        "独立接口地址",
        "留空时继承供应商地址",
        Rect::new(
            inner.x + half + col_gap,
            inner.y,
            (inner.w - half - col_gap).max(1.0),
            metrics.tile_h,
        ),
        metrics,
    );
    y += card.h + metrics.section_gap;

    // 2. 容量设置：上下文窗口、最大输出与上下文使用上限并排
    let card = Rect::new(content.x, y, content.w, metrics.section_card_h());
    let inner = draw_section_card(app, frame, content, card, "容量设置 · Token", metrics);
    let third = ((inner.w - col_gap * 2.0) / 3.0).max(1.0);
    draw_setting_tile(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsContextWindow,
        "上下文窗口",
        "Token 数",
        Rect::new(inner.x, inner.y, third, metrics.tile_h),
        metrics,
    );
    draw_setting_tile(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsMaxTokens,
        "最大输出",
        "Token 数",
        Rect::new(inner.x + third + col_gap, inner.y, third, metrics.tile_h),
        metrics,
    );
    draw_setting_tile(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsContextLimit,
        "上下文使用上限",
        "留空时使用完整容量",
        Rect::new(
            inner.x + (third + col_gap) * 2.0,
            inner.y,
            (inner.w - (third + col_gap) * 2.0).max(1.0),
            metrics.tile_h,
        ),
        metrics,
    );
    y += card.h + metrics.section_gap;

    // 3. 定价：四个单价字段以四列瓦片紧凑排布
    let card = Rect::new(content.x, y, content.w, metrics.section_card_h());
    let inner = draw_section_card(
        app,
        frame,
        content,
        card,
        "定价（USD / 每百万 Token）",
        metrics,
    );
    let quarter = ((inner.w - col_gap * 3.0) / 4.0).max(1.0);
    let costs = [
        (ConnectFormField::ModelSettingsCostInput, "输入价格"),
        (ConnectFormField::ModelSettingsCostOutput, "输出价格"),
        (ConnectFormField::ModelSettingsCostCacheRead, "缓存读取"),
        (ConnectFormField::ModelSettingsCostCacheWrite, "缓存写入"),
    ];
    for (index, (field, label)) in costs.iter().enumerate() {
        let x = inner.x + index as f32 * (quarter + col_gap);
        draw_setting_tile(
            app,
            frame,
            settings,
            content,
            *field,
            label,
            "0",
            Rect::new(x, inner.y, quarter, metrics.tile_h),
            metrics,
        );
    }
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
        Rect::new(inner.x, row_y, inner.w, metrics.seg_h),
        "接口协议",
        &api_items,
    );
    row_y += metrics.seg_h + metrics.in_gap;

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
        Rect::new(inner.x, row_y, inner.w, metrics.seg_h),
        "提示词缓存",
        &retention_items,
    );
    row_y += metrics.seg_h + metrics.in_gap;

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
        Rect::new(inner.x, row_y, inner.w, metrics.seg_h),
        "推理强度",
        &level_items,
    );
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
