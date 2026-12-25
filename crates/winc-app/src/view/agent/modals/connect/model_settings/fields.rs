use cpui_render::{Font, Frame, Rect};

use crate::app::agent::AgentHit;
use crate::app::agent::connect::model_settings::ModelSettingsState;
use crate::app::agent::connect::{ConnectFormField, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text_small};

/// 【Winc Agent】【模型设置字段】绘制字段并将可见输入区域写入命中表。
///
/// 参数:
/// - app: 当前应用状态
/// - frame: 当前渲染帧
/// - settings: 模型设置草稿
/// - clip: 内容视口裁剪区域
/// - field: 对应的模型字段
/// - label: 字段标签
/// - placeholder: 输入提示
/// - rect: 字段所在行
/// - label_width: 标签列宽
/// - font: 当前字段的文字尺寸
///
/// 返回:
/// - 无返回值
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_setting_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    settings: &mut ModelSettingsState,
    clip: Rect,
    field: ConnectFormField,
    label: &str,
    placeholder: &str,
    rect: Rect,
    label_width: f32,
    font: f32,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let label_width = label_width.min(rect.w * 0.48);
    let label_area = Rect::new(rect.x, rect.y, label_width, rect.h);
    let label_text = truncate_end(frame, label, font, label_area.w);
    ui_text_small(
        frame,
        app,
        label_area.x,
        label_area,
        &label_text,
        palette.text_dim,
        clip,
    );

    let input = Rect::new(
        (rect.x + label_width + 8.0).min(rect.right()),
        rect.y + 1.0,
        (rect.w - label_width - 8.0).max(0.0),
        (rect.h - 2.0).max(1.0),
    );
    let focused =
        app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && settings.focused == field;
    let border = if focused {
        palette.accent
    } else {
        ui::hairline(&palette)
    };
    ui::draw_bordered_card(
        frame,
        input,
        6.0,
        border,
        ui::composer_surface(&palette),
        clip,
    );
    let caret = draw_bar_field(
        app,
        frame,
        input.inset(7.0, 0.0),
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

/// 【Winc Agent】【模型设置字段】返回草稿中指定字段的文本输入。
///
/// 参数:
/// - settings: 当前模型设置草稿
/// - field: 目标字段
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

/// 【Winc Agent】【模型能力切换】绘制开关并将可见部分写入命中表。
///
/// 参数:
/// - app: 当前应用状态
/// - frame: 当前绘制帧
/// - clip: 内容视口裁剪区域
/// - rect: 按钮矩形
/// - label: 按钮标签
/// - selected: 当前开关状态
/// - action: 点击后执行的动作
///
/// 返回:
/// - 无返回值
pub(super) fn draw_toggle(
    app: &mut App,
    frame: &mut Frame<'_>,
    clip: Rect,
    rect: Rect,
    label: &str,
    selected: bool,
    action: ConnectHit,
) {
    let hit = AgentHit::Connect(action);
    draw_action_button(
        app,
        frame,
        rect,
        &format!("{label} · {}", if selected { "开启" } else { "关闭" }),
        if selected {
            ButtonRole::Primary
        } else {
            ButtonRole::Normal
        },
        true,
        app.pointer.hover == Hover::Agent(hit)
            && rect.contains(app.mouse_position().0, app.mouse_position().1),
    );
    if let Some(visible) = clipped_hit(rect, clip) {
        app.hits.agent.push(visible, hit);
    }
}

/// 【Winc Agent】【模型设置命中区域】裁剪控件区域并忽略完全不可见项。
///
/// 参数:
/// - rect: 控件完整区域
/// - clip: 可见内容区域
///
/// 返回:
/// - 可见交集，不可见时返回空值
pub(super) fn clipped_hit(rect: Rect, clip: Rect) -> Option<Rect> {
    let visible = rect.intersect(clip);
    (visible.w > 0.5 && visible.h > 0.5).then_some(visible)
}

/// 【Winc Agent】【模型设置分组】绘制分组标题和横向分隔线。
///
/// 参数:
/// - app: 当前应用状态
/// - frame: 当前渲染帧
/// - x: 分组起始横坐标
/// - y: 分组起始纵坐标
/// - width: 分组可用宽度
/// - height: 标题行高度
/// - label: 分组名称
/// - clip: 绘制裁剪区域
///
/// 返回:
/// - 无返回值
pub(super) fn draw_section_heading(
    app: &App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    label: &str,
    clip: Rect,
) {
    let palette = &*app.palette;
    let label_rect = Rect::new(x, y, width, height);
    let label = truncate_end(frame, label, app.fonts.ui_small, label_rect.w);
    ui_text_small(
        frame,
        app,
        label_rect.x,
        label_rect,
        &label,
        palette.accent,
        clip,
    );
    let label_width = frame.measure(Font::ui(app.fonts.ui_small), &label);
    let line_x = x + label_width + 9.0;
    if line_x < x + width {
        frame.rect_clipped(
            Rect::new(line_x, y + height - 3.0, x + width - line_x, 1.0),
            0.0,
            ui::soft_divider(palette),
            clip,
        );
    }
}
