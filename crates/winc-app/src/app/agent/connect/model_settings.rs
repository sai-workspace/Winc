//! 【Winc Agent】【单模型高级配置】暂存模型覆盖协议、地址、能力、上下文配额和单百万 Token 定价。

use winc_agent::kernel::ai::{CacheRetention, ModelCost, ThinkingLevel, WireApi};
use winc_agent::kernel::context_budget::parse_context_tokens;
use winc_agent::kernel::discovery::DiscoveredModel;

use super::{ConnectFormField, ProviderEditorState, field_with_text};

/// 【Winc Agent】【单模型高级配置】保存单个模型的可编辑覆盖值。
pub(crate) struct ModelSettingsState {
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
    pub(crate) error: Option<String>,
    /// 当前弹窗的内容滚动偏移量。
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
    ///
    /// 返回:
    /// - 可编辑的模型设置草稿。
    pub(crate) fn from_model(
        model: &DiscoveredModel,
        context_limit: Option<u64>,
        cache_retention: Option<CacheRetention>,
    ) -> Self {
        let text = |value: String| field_with_text(&value, false);
        Self {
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

    /// 【Winc Agent】【单模型高级配置】校验字段并更新供应商模型草稿。
    ///
    /// 参数:
    /// - editor: 接收设置的供应商草稿。
    ///
    /// 返回:
    /// - 成功时返回空值，失败时返回错误和原始设置草稿。
    pub(crate) fn apply(self, editor: &mut ProviderEditorState) -> Result<(), Box<(String, Self)>> {
        let result = self.apply_inner(editor);
        result.map_err(|error| Box::new((error, self)))
    }

    /// 【Winc Agent】【单模型高级配置】先校验字段，再一次性更新模型值。
    ///
    /// 参数:
    /// - editor: 接收设置的供应商草稿。
    ///
    /// 返回:
    /// - 校验通过时返回空值，否则返回字段错误。
    fn apply_inner(&self, editor: &mut ProviderEditorState) -> Result<(), String> {
        let index = editor
            .models
            .iter()
            .position(|m| m.id == self.model_id)
            .ok_or_else(|| "当前模型已从供应商列表移除".to_owned())?;
        let positive = |field: &crate::field::TextField, label: &str| -> Result<u64, String> {
            let value = field
                .text()
                .trim()
                .parse::<u64>()
                .map_err(|_| format!("{label}必须是正整数"))?;
            if value == 0 {
                return Err(format!("{label}必须大于 0"));
            }
            Ok(value)
        };
        let context_window = positive(&self.context_window, "上下文窗口")?;
        let max_tokens = u32::try_from(positive(&self.max_tokens, "最大输出 Token 数")?)
            .map_err(|_| "最大输出 Token 数超出范围".to_owned())?;
        let optional_limit = if self.context_limit.text().trim().is_empty() {
            None
        } else {
            parse_context_tokens(self.context_limit.text())
                .map_err(|_| "上下文使用上限格式无效".to_owned())?
        };
        let cost = |field: &crate::field::TextField, label: &str| -> Result<f64, String> {
            let value = field
                .text()
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("{label}必须是非负数字"))?;
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{label}必须是非负数字"));
            }
            Ok(value)
        };
        let costs = ModelCost {
            input: cost(&self.cost_input, "输入定价")?,
            output: cost(&self.cost_output, "输出定价")?,
            cache_read: cost(&self.cost_cache_read, "缓存读取定价")?,
            cache_write: cost(&self.cost_cache_write, "缓存写入定价")?,
        };
        let model = &mut editor.models[index];
        let model_name = self.name.text().trim();
        let model_base_url = self.base_url.text().trim();
        let model_base_url = if model_base_url.is_empty() {
            None
        } else if winc_agent::provider_store::valid_model_base_url(model_base_url) {
            Some(model_base_url.trim_end_matches('/').to_owned())
        } else {
            return Err("模型独立地址必须是有效的 HTTP 或 HTTPS 地址".into());
        };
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
    ));
    editor.focused = ConnectFormField::ModelSettingsName;
    true
}

/// 【Winc Agent】【单模型高级配置】把设置应用到供应商草稿。
///
/// 参数:
/// - settings: 待应用的设置草稿。
/// - editor: 当前供应商编辑草稿。
///
/// 返回:
/// - 成功时返回空值，失败时返回错误和可继续编辑的草稿。
pub(crate) fn apply_model_settings(
    settings: ModelSettingsState,
    editor: &mut ProviderEditorState,
) -> Result<(), Box<(String, ModelSettingsState)>> {
    settings.apply(editor)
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
