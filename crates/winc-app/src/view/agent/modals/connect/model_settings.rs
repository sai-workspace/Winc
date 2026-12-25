//! 【Winc Agent】【单模型高级配置面板】编辑模型名、协议、能力、Token 配额与定价。

use cpui_render::{Frame, Rect};
use winc_agent::kernel::ai::{CacheRetention, ThinkingLevel, WireApi};

use crate::app::agent::AgentHit;
use crate::app::agent::connect::{ConnectFormField, ConnectHit, ProviderEditorState};
use crate::app::{App, Hover};
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, truncate_end, ui_text, ui_text_small,
};

/// 【Winc Agent】【单模型高级配置绘制】绘制独立覆盖字段并保留供应商草稿。
///
/// 参数:
/// - app: 当前应用状态。
/// - frame: 当前绘制帧。
/// - area: 可绘制区域。
/// - editor: 当前供应商编辑草稿。
///
/// 返回:
/// - 无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &mut ProviderEditorState,
) {
    let Some(settings) = editor.model_settings.as_mut() else {
        return;
    };
    let width = area.w.min(600.0).max(1.0);
    let height = area.h.min(490.0).max(1.0);
    let micro = height < 235.0;
    let tiny = height < 280.0;
    let tight = height < 310.0;
    let compact = height < 430.0;
    let card = Rect::new(
        area.x + (area.w - width) / 2.0,
        area.y + (area.h - height) / 2.0,
        width,
        height,
    );
    let inset = (card.w * 0.035).clamp(12.0, 20.0).min(card.w / 4.0);
    let palette = app.palette.clone();
    let backdrop_hit = AgentHit::Connect(ConnectHit::CancelModelSettings);
    app.hits.agent.push(area, backdrop_hit);
    frame.rect_clipped(card, 12.0, palette.popup_bg, area);
    ui::draw_bordered_card(
        frame,
        card,
        12.0,
        ui::hairline(&palette),
        palette.popup_bg,
        area,
    );

    // 1. 【Winc Agent】【模型设置标题】保留模型标识和校验状态
    let title_height = if compact { 22.0 } else { 26.0 };
    let title = Rect::new(
        card.x + inset,
        card.y + if compact { 9.0 } else { 12.0 },
        (card.w - inset * 2.0).max(0.0),
        title_height,
    );
    let title_width = if settings.error.is_some() {
        (title.w - 74.0).max(36.0)
    } else {
        title.w
    };
    let title_area = Rect::new(title.x, title.y, title_width, title.h);
    let title_label = format!("模型高级设置 · {}", settings.model_id);
    let title_text = truncate_end(frame, &title_label, app.fonts.ui, title_area.w);
    ui_text(
        frame,
        app,
        title_area.x,
        title_area,
        &title_text,
        palette.text,
        area,
    );
    if settings.error.is_some() {
        let error_area = Rect::new(title.right() - 68.0, title.y, 68.0, title.h);
        ui_text_small(
            frame,
            app,
            error_area.x,
            error_area,
            "校验失败",
            palette.error,
            area,
        );
    }
    frame.rect_clipped(
        Rect::new(card.x + 1.0, title.bottom() + 5.0, card.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(&palette),
        area,
    );

    // 2. 【Winc Agent】【模型设置布局】固定底栏和内容视口使用不相交的区域
    let footer_height = if tiny {
        22.0
    } else if tight {
        26.0
    } else {
        34.0
    };
    let footer_y = card.bottom() - footer_height;
    let content = Rect::new(
        card.x + inset,
        title.bottom() + 10.0,
        (card.w - inset * 2.0).max(0.0),
        (footer_y - title.bottom() - 18.0).max(0.0),
    );
    let row_height = if micro {
        10.0
    } else if tiny {
        12.0
    } else if tight {
        14.0
    } else if compact {
        19.0
    } else {
        23.0
    };
    let section_height = if micro {
        7.0
    } else if tiny {
        8.0
    } else if tight {
        9.0
    } else if compact {
        12.0
    } else {
        14.0
    };
    let gap = if tight { 1.0 } else { 3.0 };
    let control_height = if micro {
        14.0
    } else if tiny {
        16.0
    } else if tight {
        18.0
    } else if compact {
        22.0
    } else {
        26.0
    };
    let level_height = if micro {
        14.0
    } else if tiny {
        16.0
    } else if tight {
        18.0
    } else if compact {
        21.0
    } else {
        25.0
    };
    let row_font = if compact {
        app.fonts.ui_small
    } else {
        app.fonts.ui
    };
    let inner_width = content.w;
    let mut y = content.y;

    // 3. 【Winc Agent】【模型设置字段】按信息、容量、价格和请求能力分组
    draw_section_heading(
        app,
        frame,
        content.x,
        y,
        inner_width,
        section_height,
        "模型信息",
        content,
    );
    y += section_height + gap;
    let full_label_width = (inner_width * 0.27).clamp(76.0, 128.0);
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsName,
        "显示名称",
        "模型显示名称",
        Rect::new(content.x, y, inner_width, row_height),
        full_label_width,
        row_font,
    );
    y += row_height + gap;
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsBaseUrl,
        "独立接口地址",
        "留空时继承供应商地址",
        Rect::new(content.x, y, inner_width, row_height),
        full_label_width,
        row_font,
    );
    y += row_height + gap;

    draw_section_heading(
        app,
        frame,
        content.x,
        y,
        inner_width,
        section_height,
        "容量设置",
        content,
    );
    y += section_height + gap;
    let pair_gap = 10.0;
    let pair_width = (inner_width - pair_gap).max(0.0) / 2.0;
    let pair_label_width = (pair_width * 0.45).clamp(52.0, 112.0);
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsContextWindow,
        "上下文窗口",
        "Token 数",
        Rect::new(content.x, y, pair_width, row_height),
        pair_label_width,
        row_font,
    );
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsMaxTokens,
        "最大输出",
        "Token 数",
        Rect::new(content.x + pair_width + pair_gap, y, pair_width, row_height),
        pair_label_width,
        row_font,
    );
    y += row_height + gap;
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsContextLimit,
        "上下文使用上限",
        "留空时使用完整容量",
        Rect::new(content.x, y, inner_width, row_height),
        full_label_width,
        row_font,
    );
    y += row_height + gap;

    draw_section_heading(
        app,
        frame,
        content.x,
        y,
        inner_width,
        section_height,
        "定价 · 每百万 Token",
        content,
    );
    y += section_height + gap;
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsCostInput,
        "输入价格",
        "美元",
        Rect::new(content.x, y, pair_width, row_height),
        pair_label_width,
        row_font,
    );
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsCostOutput,
        "输出价格",
        "美元",
        Rect::new(content.x + pair_width + pair_gap, y, pair_width, row_height),
        pair_label_width,
        row_font,
    );
    y += row_height + gap;
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsCostCacheRead,
        "缓存读取",
        "美元",
        Rect::new(content.x, y, pair_width, row_height),
        pair_label_width,
        row_font,
    );
    draw_setting_field(
        app,
        frame,
        settings,
        content,
        ConnectFormField::ModelSettingsCostCacheWrite,
        "缓存写入",
        "美元",
        Rect::new(content.x + pair_width + pair_gap, y, pair_width, row_height),
        pair_label_width,
        row_font,
    );
    y += row_height + gap;

    draw_section_heading(
        app,
        frame,
        content.x,
        y,
        inner_width,
        section_height,
        "请求能力",
        content,
    );
    y += section_height + gap;
    let control_gap = 8.0;
    let control_width = (inner_width - control_gap).max(0.0) / 2.0;
    let short_labels = control_width < 210.0;
    let api_label = match (short_labels, settings.api) {
        (true, None) => "继承协议",
        (true, Some(WireApi::OpenAiCompletions)) => "Chat API",
        (true, Some(WireApi::OpenAiResponses)) => "Responses",
        (true, Some(WireApi::AnthropicMessages)) => "Anthropic",
        (true, Some(WireApi::GoogleGenerativeAi)) => "Gemini",
        (false, None) => "继承供应商协议",
        (false, Some(WireApi::OpenAiCompletions)) => "OpenAI Chat Completions",
        (false, Some(WireApi::OpenAiResponses)) => "OpenAI Responses",
        (false, Some(WireApi::AnthropicMessages)) => "Anthropic Messages",
        (false, Some(WireApi::GoogleGenerativeAi)) => "Google Gemini",
    };
    let api_options = [
        None,
        Some(WireApi::OpenAiCompletions),
        Some(WireApi::OpenAiResponses),
        Some(WireApi::AnthropicMessages),
        Some(WireApi::GoogleGenerativeAi),
    ];
    let api_next = api_options
        .iter()
        .position(|api| *api == settings.api)
        .map_or(0, |index| (index + 1) % api_options.len());
    let api_hit = AgentHit::Connect(ConnectHit::SetModelSettingsApi(api_options[api_next]));
    let api_rect = Rect::new(content.x, y, control_width, control_height);
    draw_action_button(
        app,
        frame,
        api_rect,
        &format!("协议 · {api_label}"),
        ButtonRole::Normal,
        true,
        app.pointer.hover == Hover::Agent(api_hit)
            && api_rect.contains(app.mouse_position().0, app.mouse_position().1),
    );
    if let Some(visible) = clipped_hit(api_rect, content) {
        app.hits.agent.push(visible, api_hit);
    }

    let retention_label = match (short_labels, settings.cache_retention) {
        (true, None) => "继承",
        (true, Some(CacheRetention::None)) => "关闭",
        (true, Some(CacheRetention::Short)) => "5 分钟",
        (true, Some(CacheRetention::Long)) => "1 小时",
        (false, None) => "继承供应商策略",
        (false, Some(CacheRetention::None)) => "关闭缓存",
        (false, Some(CacheRetention::Short)) => "短期缓存 · 5 分钟",
        (false, Some(CacheRetention::Long)) => "长期缓存 · 1 小时",
    };
    let retention_options = [
        None,
        Some(CacheRetention::None),
        Some(CacheRetention::Short),
        Some(CacheRetention::Long),
    ];
    let retention_next = retention_options
        .iter()
        .position(|value| *value == settings.cache_retention)
        .map_or(0, |index| (index + 1) % retention_options.len());
    let retention_hit = AgentHit::Connect(ConnectHit::SetModelSettingsCacheRetention(
        retention_options[retention_next],
    ));
    let retention_rect = Rect::new(
        content.x + control_width + control_gap,
        y,
        control_width,
        control_height,
    );
    draw_action_button(
        app,
        frame,
        retention_rect,
        &format!("提示词缓存 · {retention_label}"),
        ButtonRole::Normal,
        true,
        app.pointer.hover == Hover::Agent(retention_hit)
            && retention_rect.contains(app.mouse_position().0, app.mouse_position().1),
    );
    if let Some(visible) = clipped_hit(retention_rect, content) {
        app.hits.agent.push(visible, retention_hit);
    }

    y += control_height + gap;
    draw_toggle(
        app,
        frame,
        content,
        Rect::new(content.x, y, control_width, control_height),
        "图片输入",
        settings.supports_images,
        ConnectHit::ToggleModelSettingsImages,
    );
    draw_toggle(
        app,
        frame,
        content,
        Rect::new(
            content.x + control_width + control_gap,
            y,
            control_width,
            control_height,
        ),
        "推理支持",
        settings.reasoning,
        ConnectHit::ToggleModelSettingsReasoning,
    );
    y += control_height + gap;

    draw_section_heading(
        app,
        frame,
        content.x,
        y,
        inner_width,
        section_height,
        "推理强度",
        content,
    );
    y += section_height + gap;
    let levels = ThinkingLevel::all();
    let level_gap = 4.0;
    let level_width =
        (inner_width - level_gap * levels.len().saturating_sub(1) as f32) / levels.len() as f32;
    for (index, level) in levels.iter().copied().enumerate() {
        let rect = Rect::new(
            content.x + index as f32 * (level_width + level_gap),
            y,
            level_width,
            level_height,
        );
        let selected = settings.thinking_levels.contains(&level);
        let hit = AgentHit::Connect(ConnectHit::ToggleModelThinkingLevel(level));
        let label = if level_width < 58.0 {
            match level {
                ThinkingLevel::Off => "关闭",
                ThinkingLevel::Minimal => "最小",
                ThinkingLevel::Low => "低",
                ThinkingLevel::Medium => "中",
                ThinkingLevel::High => "高",
                ThinkingLevel::XHigh => "很高",
                ThinkingLevel::Max => "最大",
            }
        } else {
            level.display_name()
        };
        draw_action_button(
            app,
            frame,
            rect,
            label,
            if selected {
                ButtonRole::Primary
            } else {
                ButtonRole::Normal
            },
            settings.reasoning,
            app.pointer.hover == Hover::Agent(hit)
                && rect.contains(app.mouse_position().0, app.mouse_position().1),
        );
        if let Some(visible) = clipped_hit(rect, content) {
            app.hits.agent.push(visible, hit);
        }
    }

    // 4. 【Winc Agent】【模型设置确认】底栏固定在内容区之外并从右侧排布按钮
    let footer_button_height = (footer_height - 8.0).max(14.0);
    let footer_button_y = footer_y + (footer_height - footer_button_height) / 2.0;
    frame.rect_clipped(
        Rect::new(
            card.x + inset,
            footer_y,
            (card.w - inset * 2.0).max(0.0),
            1.0,
        ),
        0.0,
        ui::soft_divider(&palette),
        card,
    );
    let inner_footer_width = (card.w - inset * 2.0).max(0.0);
    let footer_gap = 8.0_f32.min(inner_footer_width);
    let save_width = 66.0_f32.min(inner_footer_width);
    let cancel_width = 64.0_f32.min((inner_footer_width - footer_gap - save_width).max(0.0));
    let save = Rect::new(
        card.right() - inset - save_width,
        footer_button_y,
        save_width,
        footer_button_height,
    );
    let cancel = Rect::new(
        save.x - footer_gap - cancel_width,
        footer_button_y,
        cancel_width,
        footer_button_height,
    );
    let cancel_hit = AgentHit::Connect(ConnectHit::CancelModelSettings);
    let save_hit = AgentHit::Connect(ConnectHit::SaveModelSettings);
    draw_action_button(
        app,
        frame,
        cancel,
        "取消",
        ButtonRole::Normal,
        true,
        app.pointer.hover == Hover::Agent(cancel_hit)
            && cancel.contains(app.mouse_position().0, app.mouse_position().1),
    );
    draw_action_button(
        app,
        frame,
        save,
        "应用",
        ButtonRole::Primary,
        true,
        app.pointer.hover == Hover::Agent(save_hit)
            && save.contains(app.mouse_position().0, app.mouse_position().1),
    );
    if cancel.w > 0.0 {
        app.hits.agent.push(cancel, cancel_hit);
    }
    if save.w > 0.0 {
        app.hits.agent.push(save, save_hit);
    }
}

mod fields;

use fields::{clipped_hit, draw_section_heading, draw_setting_field, draw_toggle};
