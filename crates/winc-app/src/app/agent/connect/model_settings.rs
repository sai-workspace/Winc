//! 【Winc Agent】【单模型高级配置】暂存模型覆盖协议、地址、能力、上下文配额和单百万 Token 定价。

use winc_agent::kernel::ai::{CacheRetention, ModelCost, ThinkingLevel, WireApi};
use winc_agent::kernel::context_budget::parse_context_tokens;
use winc_agent::kernel::discovery::DiscoveredModel;

use super::{ConnectFormField, ProviderEditorState, field_with_text};

/// 【Winc Agent】【单模型高级配置】保存单个模型的可编辑覆盖值。
pub(crate) struct ModelSettingsState {
    pub(crate) request: super::request::RequestFields,
    pub(crate) model_id: String,
    pub(crate) name: crate::field::TextField,
    pub(crate) base_url: crate::field::TextField,
    pub(crate) context_window: crate::field::TextField,
    pub(crate) context_limit: crate::field::TextField,
    pub(crate) max_tokens: crate::field::TextField,
    pub(crate) cost_input: crate::field::TextField,
    pub(crate) cost_output: crate::field::TextField,
    pub(crate) cost_cache_read: crate::field::TextField,
    pub(crate) cost_cache_write: crate::field::TextField,
    pub(crate) api: Option<WireApi>,
    pub(crate) cache_retention: Option<CacheRetention>,
    pub(crate) reasoning: bool,
    pub(crate) supports_images: bool,
    pub(crate) thinking_levels: Vec<ThinkingLevel>,
    pub(crate) focused: ConnectFormField,
    pub(crate) error: Option<(ConnectFormField, String)>,
    /// 模型子页的内容滚动偏移量。
    pub(crate) scroll: f32,
    /// 下次绘制时将当前输入字段滚入可视区域。
    pub(crate) reveal_focus: bool,
}

impl ModelSettingsState {
    /// 【Winc Agent】【单模型高级配置】从模型信息和已有覆盖构造设置草稿。
    ///
    /// 参数:
    /// - model: 当前模型定义。
    /// - `context_limit`: 已保存的模型上下文上限。
    /// - `cache_retention`: 已保存的模型缓存策略。
    /// - `request`: 当前模型单独填写的请求参数。
    ///
    /// 返回:
    /// - 可编辑的模型设置草稿。
    pub(crate) fn from_model(
        model: &DiscoveredModel,
        context_limit: Option<u64>,
        cache_retention: Option<CacheRetention>,
        request: &winc_agent::kernel::ai::RequestConfig,
    ) -> Self {
        let text = |value: String| field_with_text(&value, false);
        Self {
            request: super::request::RequestFields::new(request),
            model_id: model.id.clone(),
            name: text(if model.name.is_empty() {
                model.id.clone()
            } else {
                model.name.clone()
            }),
            base_url: text(model.base_url.clone().unwrap_or_default()),
            context_window: text(if model.context_window == 0 {
                "128000".to_owned()
            } else {
                model.context_window.to_string()
            }),
            context_limit: text(context_limit.map_or_else(String::new, |v| v.to_string())),
            max_tokens: text(if model.max_tokens == 0 {
                "8192".to_owned()
            } else {
                model.max_tokens.to_string()
            }),
            cost_input: text(model.cost.input.to_string()),
            cost_output: text(model.cost.output.to_string()),
            cost_cache_read: text(model.cost.cache_read.to_string()),
            cost_cache_write: text(model.cost.cache_write.to_string()),
            api: model.api,
            cache_retention,
            reasoning: model.reasoning,
            supports_images: model.supports_images,
            thinking_levels: model.thinking_levels.clone(),
            focused: ConnectFormField::ModelSettingsName,
            error: None,
            scroll: 0.0,
            reveal_focus: false,
        }
    }

    /// 【Winc Agent】【模型设置校验】先校验所有字段，再一次性更新供应商草稿 editor。
    /// 成功返回空值，失败返回需定位的字段及错误说明。
    pub(super) fn apply(
        &self,
        editor: &mut ProviderEditorState,
    ) -> Result<(), (ConnectFormField, String)> {
        use ConnectFormField as Field;

        // 1. 【Winc Agent】【模型设置校验】按表单顺序检查独立地址、容量和价格
        let index = editor
            .models
            .iter()
            .position(|m| m.id == self.model_id)
            .ok_or_else(|| {
                (
                    Field::ModelSettingsName,
                    "当前模型已从供应商列表移除".to_owned(),
                )
            })?;
        let model_name = self.name.text().trim();
        let model_base_url = self.base_url.text().trim();
        let model_base_url = if model_base_url.is_empty() {
            None
        } else if winc_agent::provider_store::valid_model_base_url(model_base_url) {
            Some(model_base_url.trim_end_matches('/').to_owned())
        } else {
            return Err((
                Field::ModelSettingsBaseUrl,
                "请输入有效的 HTTP 或 HTTPS 地址".into(),
            ));
        };
        let positive = |field: &crate::field::TextField, label: &str, id| {
            field
                .text()
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|v| *v > 0)
                .ok_or_else(|| (id, format!("{label}必须是正整数")))
        };
        let context_window = positive(
            &self.context_window,
            "上下文窗口",
            Field::ModelSettingsContextWindow,
        )?;
        let max_tokens = u32::try_from(positive(
            &self.max_tokens,
            "最大输出",
            Field::ModelSettingsMaxTokens,
        )?)
        .map_err(|_| {
            (
                Field::ModelSettingsMaxTokens,
                "最大输出 Token 数超出范围".to_owned(),
            )
        })?;
        let optional_limit = if self.context_limit.text().trim().is_empty() {
            None
        } else {
            parse_context_tokens(self.context_limit.text()).map_err(|_| {
                (
                    Field::ModelSettingsContextLimit,
                    "上下文使用上限格式无效".to_owned(),
                )
            })?
        };
        let cost = |field: &crate::field::TextField, label: &str, id| {
            field
                .text()
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or_else(|| (id, format!("{label}必须是非负数字")))
        };
        let costs = ModelCost {
            input: cost(&self.cost_input, "输入定价", Field::ModelSettingsCostInput)?,
            output: cost(
                &self.cost_output,
                "输出定价",
                Field::ModelSettingsCostOutput,
            )?,
            cache_read: cost(
                &self.cost_cache_read,
                "缓存读取定价",
                Field::ModelSettingsCostCacheRead,
            )?,
            cache_write: cost(
                &self.cost_cache_write,
                "缓存写入定价",
                Field::ModelSettingsCostCacheWrite,
            )?,
        };

        let request = self.request.parse()?;

        // 2. 【Winc Agent】【模型设置应用】只更新父页草稿，保存供应商时再写入配置
        let model = &mut editor.models[index];
        model.name = if model_name.is_empty() {
            model.id.clone()
        } else {
            model_name.to_owned()
        };
        model.base_url = model_base_url;
        model.context_window = context_window;
        model.max_tokens = max_tokens;
        model.cost = costs;
        model.api = self.api;
        model.reasoning = self.reasoning;
        model.supports_images = self.supports_images;
        model.thinking_levels = if self.reasoning {
            self.thinking_levels.clone()
        } else {
            Vec::new()
        };
        model.selected = true;
        let model_id = model.id.to_ascii_lowercase();
        editor.model_requests.insert(model_id.clone(), request);
        editor.model_context_limits.insert(model_id, optional_limit);
        editor
            .model_settings_overrides
            .insert(model.id.to_ascii_lowercase());
        editor
            .model_cache_retention
            .insert(model.id.to_ascii_lowercase(), self.cache_retention);
        Ok(())
    }
}

/// 【Winc Agent】【推理等级】根据 level 返回模型设置和悬停提示共用的等级名称。
pub(crate) fn thinking_level_label(level: ThinkingLevel) -> &'static str {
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

/// 【Winc Agent】【单模型高级配置】打开供应商草稿中的指定模型。
///
/// 参数:
/// - editor: 当前供应商编辑草稿。
/// - `model_id`: 目标模型 ID。
///
/// 返回:
/// - 找到模型并成功打开设置时返回 true。
pub(crate) fn open_model_settings(editor: &mut ProviderEditorState, model_id: &str) -> bool {
    let Some(model) = editor.models.iter().find(|m| m.id == model_id) else {
        return false;
    };
    let limit = editor
        .model_context_limits
        .get(&model.id.to_ascii_lowercase())
        .copied()
        .flatten();
    let cache_retention = editor
        .model_cache_retention
        .get(&model.id.to_ascii_lowercase())
        .copied()
        .flatten();
    editor.model_settings = Some(ModelSettingsState::from_model(
        model,
        limit,
        cache_retention,
        &editor
            .model_requests
            .get(&model.id.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default(),
    ));
    true
}

/// 【Winc Agent】【模型列表合并】更新发现信息并保留已显式配置的模型字段。
///
/// 参数:
/// - existing: 当前编辑器中的模型。
/// - incoming: 本次探测发现的模型。
/// - `preserve_settings`: 是否保留模型级自定义配置。
///
/// 返回:
/// - 无返回值，结果写回 existing。
pub(crate) fn merge_discovered_model(
    existing: &mut DiscoveredModel,
    mut incoming: DiscoveredModel,
    preserve_settings: bool,
) {
    let selected = existing.selected;
    if preserve_settings {
        incoming.id.clone_from(&existing.id);
        incoming.name.clone_from(&existing.name);
        incoming.api = existing.api;
        incoming.base_url.clone_from(&existing.base_url);
        incoming.context_window = existing.context_window;
        incoming.max_tokens = existing.max_tokens;
        incoming.reasoning = existing.reasoning;
        incoming
            .thinking_levels
            .clone_from(&existing.thinking_levels);
        incoming.supports_images = existing.supports_images;
        incoming.cost = existing.cost;
    }
    incoming.selected = selected;
    *existing = incoming;
}
