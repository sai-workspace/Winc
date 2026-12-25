//! 【Winc Agent】【单模型高级配置面板】编辑模型名、协议、能力、Token 配额与定价。

use cpui_render::{Frame, Rect};
use winc_agent::kernel::ai::{CacheRetention, ThinkingLevel, WireApi};

use crate::app::agent::AgentHit;
use crate::app::agent::connect::{ConnectFormField, ConnectHit, ProviderEditorState};
use crate::app::{App, Focus, Hover};
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text_small};

const APIS: [Option<WireApi>; 5] = [
    None,
    Some(WireApi::OpenAiCompletions),
    Some(WireApi::OpenAiResponses),
    Some(WireApi::AnthropicMessages),
    Some(WireApi::GoogleGenerativeAi),
];

/// 【Winc Agent】【单模型高级配置绘制】绘制独立覆盖字段并保留供应商草稿。
///
/// 参数:
/// - app: 当前应用状态。
/// - frame: 当前绘制帧。
/// - area: 可绘制区域。
/// - editor: 当前供应商编辑草稿。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &mut ProviderEditorState,
) {
    let Some(settings) = editor.model_settings.as_mut() else {
        return;
    };
    let w = area.w.min(520.0).max(360.0);
    let h = area.h.min(490.0).max(360.0);
    let card = Rect::new(
        area.x + (area.w - w) / 2.0,
        area.y + (area.h - h) / 2.0,
        w,
        h,
    );
    let backdrop_hit = AgentHit::Connect(ConnectHit::CancelModelSettings);
    app.hits.agent.push(area, backdrop_hit);
    let p = app.palette.clone();
    frame.rect_clipped(card, 12.0, p.popup_bg, area);
    ui::draw_bordered_card(frame, card, 12.0, ui::hairline(&p), p.popup_bg, area);
    let head = Rect::new(card.x + 18.0, card.y + 12.0, card.w - 36.0, 28.0);
    let full_title = format!("模型高级设置 · {}", settings.model_id);
    let title = truncate_end(frame, &full_title, app.fonts.ui_small, head.w);
    ui_text_small(frame, app, head.x, head, &title, p.text, area);
    frame.rect_clipped(
        Rect::new(card.x + 1.0, head.bottom() + 5.0, card.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(&p),
        area,
    );

    let label_x = card.x + 18.0;
    let field_x = card.x + (card.w * 0.42).clamp(162.0, 184.0);
    let field_w = (card.right() - 18.0 - field_x).max(120.0);
    let mut y = head.bottom() + 12.0;
    let row_h = 26.0;
    let rows: [(ConnectFormField, &str, &str); 9] = [
        (
            ConnectFormField::ModelSettingsName,
            "模型显示名称",
            "模型名称",
        ),
        (
            ConnectFormField::ModelSettingsBaseUrl,
            "独立接口地址",
            "空白时继承供应商地址",
        ),
        (
            ConnectFormField::ModelSettingsContextWindow,
            "上下文窗口",
            "Token",
        ),
        (
            ConnectFormField::ModelSettingsContextLimit,
            "上下文使用上限",
            "空白时使用最大容量",
        ),
        (
            ConnectFormField::ModelSettingsMaxTokens,
            "最大输出 Token",
            "Token",
        ),
        (
            ConnectFormField::ModelSettingsCostInput,
            "输入价格 / 百万 Token",
            "美元",
        ),
        (
            ConnectFormField::ModelSettingsCostOutput,
            "输出价格 / 百万 Token",
            "美元",
        ),
        (
            ConnectFormField::ModelSettingsCostCacheRead,
            "缓存读取 / 百万 Token",
            "美元",
        ),
        (
            ConnectFormField::ModelSettingsCostCacheWrite,
            "缓存写入 / 百万 Token",
            "美元",
        ),
    ];
    for (field, label, placeholder) in rows {
        let label_rect = Rect::new(label_x, y, 158.0, row_h);
        ui_text_small(frame, app, label_x, label_rect, label, p.text_dim, card);
        let input = Rect::new(field_x, y + 1.0, field_w, 24.0);
        let focused =
            app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && editor.focused == field;
        let border = if focused { p.accent } else { ui::hairline(&p) };
        ui::draw_bordered_card(frame, input, 6.0, border, ui::composer_surface(&p), card);
        let caret = draw_bar_field(
            app,
            frame,
            input.inset(7.0, 0.0),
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
            },
            placeholder,
            focused,
        );
        if focused {
            app.ime.cursor = caret;
        }
        app.hits
            .agent
            .push(input, AgentHit::Connect(ConnectHit::EditorField(field)));
        y += row_h;
    }

    // 1. 【Winc Agent】【单模型高级配置】提供供应商继承与四种协议覆盖选项
    let api_label = match settings.api {
        None => "继承供应商协议",
        Some(WireApi::OpenAiCompletions) => "OpenAI Chat Completions",
        Some(WireApi::OpenAiResponses) => "OpenAI Responses",
        Some(WireApi::AnthropicMessages) => "Anthropic Messages",
        Some(WireApi::GoogleGenerativeAi) => "Google Gemini",
    };
    let api_hit = AgentHit::Connect(ConnectHit::SetModelSettingsApi(
        APIS[(APIS.iter().position(|a| *a == settings.api).unwrap_or(0) + 1) % APIS.len()],
    ));
    let api_rect = Rect::new(label_x, y, card.w - 36.0, 27.0);
    let api_hover = app.pointer.hover == Hover::Agent(api_hit);
    draw_action_button(
        app,
        frame,
        api_rect,
        &format!("协议覆盖  ·  {api_label}  ·  点击切换"),
        ButtonRole::Normal,
        true,
        api_hover && api_rect.contains(app.mouse_position().0, app.mouse_position().1),
    );
    app.hits.agent.push(api_rect, api_hit);
    y += 30.0;

    // 2. 【Winc Agent】【单模型高级配置】选择模型级 Prompt Cache 保留策略
    let retention_label = match settings.cache_retention {
        None => "继承供应商策略",
        Some(CacheRetention::None) => "关闭缓存",
        Some(CacheRetention::Short) => "短期缓存（5 分钟）",
        Some(CacheRetention::Long) => "长期缓存（1 小时）",
    };
    let retention_options = [
        None,
        Some(CacheRetention::None),
        Some(CacheRetention::Short),
        Some(CacheRetention::Long),
    ];
    let next = retention_options
        .iter()
        .position(|value| *value == settings.cache_retention)
        .map_or(0, |index| (index + 1) % retention_options.len());
    let retention_hit = AgentHit::Connect(ConnectHit::SetModelSettingsCacheRetention(
        retention_options[next],
    ));
    let retention_rect = Rect::new(label_x, y, card.w - 36.0, 26.0);
    draw_action_button(
        app,
        frame,
        retention_rect,
        &format!("提示词缓存  ·  {retention_label}  ·  点击切换"),
        ButtonRole::Normal,
        true,
        app.pointer.hover == Hover::Agent(retention_hit)
            && retention_rect.contains(app.mouse_position().0, app.mouse_position().1),
    );
    app.hits.agent.push(retention_rect, retention_hit);
    y += 30.0;

    // 3. 【Winc Agent】【单模型高级配置】切换图片输入与推理支持
    draw_toggle(
        app,
        frame,
        card,
        label_x,
        y,
        "支持图片输入",
        settings.supports_images,
        ConnectHit::ToggleModelSettingsImages,
    );
    y += 28.0;
    draw_toggle(
        app,
        frame,
        card,
        label_x,
        y,
        "支持推理模式",
        settings.reasoning,
        ConnectHit::ToggleModelSettingsReasoning,
    );
    y += 29.0;
    let levels = ThinkingLevel::all();
    let cell_w = (card.w - 36.0) / levels.len() as f32;
    for (i, level) in levels.iter().copied().enumerate() {
        let rect = Rect::new(label_x + i as f32 * cell_w, y, cell_w - 3.0, 25.0);
        let selected = settings.thinking_levels.contains(&level);
        let hit = AgentHit::Connect(ConnectHit::ToggleModelThinkingLevel(level));
        draw_action_button(
            app,
            frame,
            rect,
            level.display_name(),
            if selected {
                ButtonRole::Primary
            } else {
                ButtonRole::Normal
            },
            settings.reasoning,
            app.pointer.hover == Hover::Agent(hit)
                && rect.contains(app.mouse_position().0, app.mouse_position().1),
        );
        app.hits.agent.push(rect, hit);
    }

    // 4. 【Winc Agent】【单模型高级配置】应用回供应商草稿或撤销此次更改
    let footer_y = card.bottom() - 35.0;
    let cancel = Rect::new(card.right() - 158.0, footer_y, 64.0, 26.0);
    let save = Rect::new(card.right() - 84.0, footer_y, 66.0, 26.0);
    let cancel_hit = AgentHit::Connect(ConnectHit::CancelModelSettings);
    let save_hit = AgentHit::Connect(ConnectHit::SaveModelSettings);
    draw_action_button(
        app,
        frame,
        cancel,
        "取消",
        ButtonRole::Normal,
        true,
        app.pointer.hover == Hover::Agent(cancel_hit),
    );
    draw_action_button(
        app,
        frame,
        save,
        "应用",
        ButtonRole::Primary,
        true,
        app.pointer.hover == Hover::Agent(save_hit),
    );
    app.hits.agent.push(cancel, cancel_hit);
    app.hits.agent.push(save, save_hit);
    if let Some(error) = &settings.error {
        let rect = Rect::new(label_x, footer_y - 25.0, card.w - 36.0, 20.0);
        ui_text_small(frame, app, rect.x, rect, error, p.error, card);
    }
}

/// 【Winc Agent】【单模型高级配置绘制】绘制模型能力开关及其点击区域。
///
/// 参数:
/// - app: 当前应用状态。
/// - frame: 当前绘制帧。
/// - card: 高级设置卡片区域。
/// - x: 开关横坐标。
/// - y: 开关纵坐标。
/// - label: 开关名称。
/// - selected: 当前开关状态。
/// - action: 点击后执行的动作。
fn draw_toggle(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    x: f32,
    y: f32,
    label: &str,
    selected: bool,
    action: ConnectHit,
) {
    let rect = Rect::new(x, y, card.w - 36.0, 25.0);
    let hit = AgentHit::Connect(action);
    draw_action_button(
        app,
        frame,
        rect,
        &format!("{label}  ·  {}", if selected { "开启" } else { "关闭" }),
        if selected {
            ButtonRole::Primary
        } else {
            ButtonRole::Normal
        },
        true,
        app.pointer.hover == Hover::Agent(hit)
            && rect.contains(app.mouse_position().0, app.mouse_position().1),
    );
    app.hits.agent.push(rect, hit);
}
