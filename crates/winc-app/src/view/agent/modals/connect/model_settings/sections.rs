//! 【Winc Agent】【模型设置布局】同一份布局供正文绘制、滚动范围和键盘焦点定位使用。

use cpui_render::{Frame, Rect};
use winc_agent::kernel::ai::{CacheRetention, ThinkingLevel, WireApi};

use super::super::request;
use super::fields::{FIELD_H, draw_checkbox, draw_input, draw_model_id, draw_segments};
use crate::app::App;
use crate::app::agent::connect::model_settings::{ModelSettingsState, thinking_level_label};
use crate::app::agent::{ConnectFormField, ConnectHit};
use crate::view::agent::ui;
use crate::view::{ui_text, ui_text_small};

const COL_GAP: f32 = 14.0;
const ROW_GAP: f32 = 7.0;
const CHECK_H: f32 = 28.0;

#[derive(Clone, Copy)]
enum Item {
    Input(ConnectFormField),
    ModelId,
    Heading(&'static str, &'static str),
    Request,
    Label(&'static str),
    Protocol,
    Cache,
    Images,
    Reasoning,
    Level(ThinkingLevel),
}

pub(super) struct FormLayout {
    items: Vec<(Rect, Item)>,
    pub(super) height: f32,
    width: f32,
}

impl FormLayout {
    /// 【Winc Agent】【模型设置布局】按视口宽度 width 返回所有控件相对正文原点的位置和总高度。
    pub(super) fn new(width: f32, request_expanded: bool) -> Self {
        let mut form = Self {
            items: Vec::with_capacity(28),
            height: 0.0,
            width,
        };
        let fields = &ModelSettingsState::FIELDS;
        // 1. 【Winc Agent】【模型标识】为接口 ID 分配较宽的一列，长地址独占整行
        if width >= 420.0 {
            let name_w = ((width - COL_GAP) * 0.42).round();
            form.items
                .push((Rect::new(0.0, 0.0, name_w, FIELD_H), Item::Input(fields[0])));
            form.items.push((
                Rect::new(name_w + COL_GAP, 0.0, width - name_w - COL_GAP, FIELD_H),
                Item::ModelId,
            ));
            form.height = FIELD_H;
        } else {
            form.row(Item::Input(fields[0]), FIELD_H);
            form.height += ROW_GAP;
            form.row(Item::ModelId, FIELD_H);
        }
        form.height += ROW_GAP;
        form.row(Item::Input(fields[1]), FIELD_H);

        // 2. 【Winc Agent】【模型配额】优先保证数值和单位可读，窄屏最后一个字段占满余宽
        let capacity_cols = if width >= 432.0 {
            3
        } else if width >= 260.0 {
            2
        } else {
            1
        };
        let price_cols = if width >= 448.0 {
            4
        } else if width >= 218.0 {
            2
        } else {
            1
        };
        form.grid("容量", "Token", &fields[2..5], capacity_cols);
        form.grid("定价", "美元 / 百万 Token", &fields[5..], price_cols);

        // 3. 【Winc Agent】【请求选项】单选和复选共用左侧标签列，窄屏改用上方标签
        form.height += 4.0;
        form.row(Item::Request, request::height(request_expanded));
        form.height += 2.0;
        for (title, item) in [("接口协议", Item::Protocol), ("提示词缓存", Item::Cache)] {
            let track = form.option_row(title, 32.0);
            form.items.push((track, item));
            form.height += 6.0;
        }
        let abilities = form.option_row("模型能力", CHECK_H);
        let stride = (abilities.w / 2.0).min(110.0);
        for (i, item) in [Item::Images, Item::Reasoning].into_iter().enumerate() {
            form.items.push((
                Rect::new(
                    abilities.x + i as f32 * stride,
                    abilities.y,
                    stride.min(94.0),
                    CHECK_H,
                ),
                item,
            ));
        }
        form.height += 4.0;
        let levels = ThinkingLevel::all();
        let line = form.option_row("推理等级", CHECK_H);
        let cols = if line.w >= 56.0 * levels.len() as f32 {
            levels.len()
        } else {
            (line.w / 56.0).clamp(1.0, 4.0) as usize
        };
        let stride = (line.w / cols as f32).min(86.0);
        for (i, &level) in levels.iter().enumerate() {
            let x = line.x + (i % cols) as f32 * stride;
            let y = line.y + (i / cols) as f32 * CHECK_H;
            form.items
                .push((Rect::new(x, y, stride, CHECK_H), Item::Level(level)));
        }
        form.height += (levels.len().div_ceil(cols) - 1) as f32 * CHECK_H;
        form
    }

    /// 【Winc Agent】【模型设置行】将 item 追加为高度 h 的整行，并推进布局位置。无返回值。
    fn row(&mut self, item: Item, h: f32) {
        self.items
            .push((Rect::new(0.0, self.height, self.width, h), item));
        self.height += h;
    }

    /// 【Winc Agent】【数值网格】追加标题 title 和单位 unit，每行最多摆放 cols 个 fields 字段。无返回值。
    fn grid(
        &mut self,
        title: &'static str,
        unit: &'static str,
        fields: &[ConnectFormField],
        cols: usize,
    ) {
        self.height += ROW_GAP;
        self.row(Item::Heading(title, unit), 18.0);
        self.height += 4.0;
        for (index, row) in fields.chunks(cols).enumerate() {
            if index > 0 {
                self.height += ROW_GAP;
            }
            let stride = (self.width + COL_GAP) / row.len() as f32;
            for (col, &field) in row.iter().enumerate() {
                let rect = Rect::new(col as f32 * stride, self.height, stride - COL_GAP, FIELD_H);
                self.items.push((rect, Item::Input(field)));
            }
            self.height += FIELD_H;
        }
    }

    /// 【Winc Agent】【选项布局】追加 title 标签，返回高度 h 的单选轨道或首行复选框区域。
    fn option_row(&mut self, title: &'static str, h: f32) -> Rect {
        let x = if self.width < 414.0 {
            self.row(Item::Label(title), 18.0);
            self.height += 4.0;
            0.0
        } else {
            self.items
                .push((Rect::new(0.0, self.height, 90.0, h), Item::Label(title)));
            100.0
        };
        let rect = Rect::new(x, self.height, self.width - x, h);
        self.height += h;
        rect
    }

    /// 【Winc Agent】【模型设置滚动】将 settings 的焦点滚入 viewport，并在 frame 内绘制可见项。
    /// app 接收本帧输入控件命中和输入法位置。无返回值。
    pub(super) fn draw(
        &self,
        app: &mut App,
        frame: &mut Frame<'_>,
        settings: &mut ModelSettingsState,
        viewport: Rect,
    ) {
        // 1. 【Winc Agent】【焦点定位】仅在切换字段或编辑时跟随焦点，保留用户手动滚动的位置
        if std::mem::take(&mut settings.reveal_focus)
            && let Some((top, height)) =
                self.items
                    .iter()
                    .find_map(|(rect, item)| match (item, settings.focused) {
                        (Item::Input(field), focused) if *field == focused => {
                            Some((rect.y, rect.h))
                        }
                        (Item::Request, ConnectFormField::Request(id)) => {
                            let (y, h) = request::focus_row(id);
                            Some((rect.y + y, h))
                        }
                        _ => None,
                    })
        {
            settings.scroll = settings.scroll.min(top).max(top + height - viewport.h);
        }
        settings.scroll = settings
            .scroll
            .clamp(0.0, (self.height - viewport.h).max(0.0));
        // 2. 【Winc Agent】【正文裁剪】输入框即使不可见也要清理上帧的命中位置
        frame.within(viewport, |frame| {
            for &(mut rect, item) in &self.items {
                rect.x += viewport.x;
                rect.y += viewport.y - settings.scroll;
                if matches!(item, Item::Request) {
                    request::draw(
                        app,
                        frame,
                        rect,
                        viewport,
                        &mut settings.request,
                        settings.focused,
                        true,
                    );
                } else if let Item::Input(field) = item {
                    draw_input(
                        app,
                        frame,
                        settings,
                        viewport,
                        rect,
                        field,
                        field_text(field),
                    );
                } else if rect.intersect(viewport).h > 0.0 {
                    draw_item(app, frame, settings, viewport, rect, item);
                }
            }
        });
    }
}

/// 【Winc Agent】【模型设置文案】按 field 返回字段标题和占位提示。
fn field_text(field: ConnectFormField) -> (&'static str, &'static str) {
    match field {
        ConnectFormField::ModelSettingsName => ("显示名称", "默认使用模型 ID"),
        ConnectFormField::ModelSettingsBaseUrl => ("独立接口地址", "留空时继承供应商地址"),
        ConnectFormField::ModelSettingsContextWindow => ("上下文窗口", "Token 数"),
        ConnectFormField::ModelSettingsMaxTokens => ("最大输出", "Token 数"),
        ConnectFormField::ModelSettingsContextLimit => ("上下文使用上限", "默认使用完整窗口"),
        ConnectFormField::ModelSettingsCostInput => ("输入", "0"),
        ConnectFormField::ModelSettingsCostOutput => ("输出", "0"),
        ConnectFormField::ModelSettingsCostCacheRead => ("缓存读取", "0"),
        ConnectFormField::ModelSettingsCostCacheWrite => ("缓存写入", "0"),
        _ => unreachable!("模型设置不包含供应商字段"),
    }
}

/// 【Winc Agent】【模型设置选项】按 settings 取值在 rect 绘制 item。
/// app 记录 clip 中的可用选项，frame 接收绘制指令。无返回值。
fn draw_item(
    app: &mut App,
    frame: &mut Frame<'_>,
    settings: &ModelSettingsState,
    clip: Rect,
    rect: Rect,
    item: Item,
) {
    let p = &*app.palette;
    match item {
        Item::Input(_) => unreachable!("输入框单独管理焦点"),
        Item::ModelId => draw_model_id(app, frame, clip, rect, &settings.model_id),
        Item::Heading(title, unit) => {
            let end = ui_text(frame, app, rect.x, rect, title, p.text, rect);
            let end = ui_text_small(frame, app, end + 8.0, rect, unit, p.text_dim, rect);
            let line = Rect::new(
                end + 12.0,
                rect.y + 9.0,
                (rect.right() - end - 12.0).max(0.0),
                1.0,
            );
            frame.rect(line, ui::soft_divider(p));
        }
        Item::Request => unreachable!("请求区域独立处理"),
        Item::Label(title) => {
            ui_text_small(frame, app, rect.x, rect, title, p.text_muted, rect);
        }
        Item::Protocol => {
            let api = ConnectHit::SetModelSettingsApi;
            let items = [
                ("继承", api(None)),
                ("Chat", api(Some(WireApi::OpenAiCompletions))),
                ("Responses", api(Some(WireApi::OpenAiResponses))),
                ("Anthropic", api(Some(WireApi::AnthropicMessages))),
                ("Gemini", api(Some(WireApi::GoogleGenerativeAi))),
            ];
            draw_segments(app, frame, clip, rect, items, api(settings.api));
        }
        Item::Cache => {
            let cache = ConnectHit::SetModelSettingsCacheRetention;
            let items = [
                ("继承", cache(None)),
                ("关闭", cache(Some(CacheRetention::None))),
                ("5 分钟", cache(Some(CacheRetention::Short))),
                ("1 小时", cache(Some(CacheRetention::Long))),
            ];
            draw_segments(
                app,
                frame,
                clip,
                rect,
                items,
                cache(settings.cache_retention),
            );
        }
        Item::Images => draw_checkbox(
            app,
            frame,
            clip,
            rect,
            "图片输入",
            settings.supports_images,
            Some(ConnectHit::ToggleModelSettingsImages),
        ),
        Item::Reasoning => draw_checkbox(
            app,
            frame,
            clip,
            rect,
            "推理支持",
            settings.reasoning,
            Some(ConnectHit::ToggleModelSettingsReasoning),
        ),
        Item::Level(level) => {
            let label = thinking_level_label(level);
            let action = settings
                .reasoning
                .then_some(ConnectHit::ToggleModelThinkingLevel(level));
            draw_checkbox(
                app,
                frame,
                clip,
                rect,
                label,
                settings.thinking_levels.contains(&level),
                action,
            );
        }
    }
}
