//! 【Winc Agent】【模型上下文窗口快捷调节控制层】对接内置内核暴露的 `context_limit` 配置项：
//! - 面向模型配置浮层提供预设档位（`200k` / `300k` / `400k` / `500k` / `最大`）与自定义 Token 输入解析；
//! - 点击或提交后乐观刷新本地 `config_options` 与 `transcript.context_window`，并向内核下发
//!   `SetConfigOption("context_limit", ...)` 实时生效且持久化至 `models.json`。

use winc_agent::acp::ConfigOption;
use winc_agent::kernel::context_budget::{
    effective_context_tokens, format_context_tokens, parse_capacity_from_max_label,
    parse_context_tokens,
};

use super::modals::AgentModal;
use super::model_picker::ModelPickerFocus;
use super::App;

/// 供模型配置浮层渲染的单个上下文上限预设按钮。
#[derive(Debug, Clone)]
pub(crate) struct ContextPresetChoice {
    /// 对应 `ConfigOption.options` 中的原始索引。
    pub(crate) option_idx: usize,
    /// 胶囊上展示的短标签（如 `"200k"`、`"300k"`、`"最大"`）。
    pub(crate) short_label: String,
    /// 当前是否处于选中激活态。
    pub(crate) active: bool,
}

/// 从 `app.agent.config_options` 提取的内置内核上下文上限视图快照。
#[derive(Debug, Clone)]
pub(crate) struct ModelContextLimitView {
    /// 供分段胶囊展示的标准预设按钮列表（`200k / 300k / 400k / 500k / 最大`）。
    pub(crate) presets: Vec<ContextPresetChoice>,
    /// 若当前为非预设自定义上限，记录其紧凑文本（如 `"256k"`）。
    pub(crate) active_custom_label: Option<String>,
    /// 当前实际生效的上下文窗口 Token 数。
    pub(crate) effective_tokens: u64,
    /// 顶部右侧展示的生效状态短文案（如 `"最大 · 1m"` 或 `"生效 300k / 1m"`）。
    pub(crate) summary_label: String,
    /// 当前是否启用了低于模型最大容量的覆盖上限。
    pub(crate) is_overridden: bool,
}

impl App {
    /// 从当前会话 `config_options` 解析内置内核上下文上限快捷调节视图；非内置后端或无该选项时返回 `None`。
    ///
    /// 返回:
    /// - 存在 `context_limit` 配置项时返回 `Some(ModelContextLimitView)`
    pub(crate) fn agent_model_context_limit_view(&self) -> Option<ModelContextLimitView> {
        let opt = find_context_limit_option(&self.agent.config_options)?;
        if opt.options.is_empty() {
            return None;
        }
        Some(build_context_limit_view(opt, self.agent.transcript.context_window))
    }

    /// 校验并应用模型配置浮层中用户输入的自定义上下文大小（支持 `256k`、`350000`、`1m`、`max`）。
    pub(crate) fn submit_agent_model_custom_context(&mut self) {
        let raw = match &self.agent.modal {
            Some(AgentModal::ModelPicker(p)) => p.context.input.text().trim().to_owned(),
            _ => return,
        };
        let config_id = find_context_limit_option(&self.agent.config_options)
            .map(|c| c.id.clone())
            .unwrap_or_else(|| "context_limit".to_owned());

        // 1. 使用与内置内核完全一致的解析器校验输入合法性
        match parse_context_tokens(&raw) {
            Ok(parsed) => {
                let wire_value = parsed
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "max".to_owned());
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.context.error = None;
                    p.context.custom_open = false;
                    p.focus = ModelPickerFocus::Search;
                }
                self.apply_agent_context_limit_value(&config_id, &wire_value);
            }
            Err(err) => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.context.error = Some(err);
                    p.context.custom_open = true;
                    p.focus = ModelPickerFocus::ContextInput;
                }
                self.request_redraw();
            }
        }
    }

    /// 乐观更新本地上下文上限配置与显示容量，并向内置内核发送 `SetConfigOption` 持久化。
    ///
    /// 参数:
    /// - `config_id`: 配置项 ID（`context_limit`）
    /// - `value`: 规范化配置值（正整数字符串或 `"max"`）
    pub(super) fn apply_agent_context_limit_value(&mut self, config_id: &str, value: &str) {
        let parsed = parse_context_tokens(value).ok().flatten();
        let cap = find_context_limit_option(&self.agent.config_options)
            .map(extract_model_capacity)
            .unwrap_or(0);
        let effective = effective_context_tokens(parsed, cap);

        // 1. 乐观更新本地 config_options，保证界面立即响应高亮与自定义项回显
        if let Some(opt) = self
            .agent
            .config_options
            .iter_mut()
            .find(|c| c.id == config_id || c.category == "context_limit")
        {
            opt.current_value = value.to_owned();
            if let Some(custom_val) = parsed
                && !opt.options.iter().any(|o| o.value == value)
            {
                let eff_lbl = format_context_tokens(effective);
                let cap_lbl = format_context_tokens(cap.max(effective));
                let insert_pos = opt
                    .options
                    .iter()
                    .position(|o| o.value.eq_ignore_ascii_case("max"))
                    .unwrap_or(opt.options.len());
                opt.options.insert(
                    insert_pos,
                    winc_agent::acp::ConfigChoice {
                        value: value.to_owned(),
                        name: format!("{} (自定义)", format_context_tokens(custom_val)),
                        description: format!("生效上下文 {eff_lbl} · 模型容量 {cap_lbl}"),
                    },
                );
            }
        }
        if effective > 0 {
            self.agent.transcript.context_window = effective;
        }
        if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
            p.context.error = None;
            if value.eq_ignore_ascii_case("max") || is_standard_preset_value(value) {
                p.context.custom_open = false;
                p.focus = ModelPickerFocus::Search;
            }
        }

        // 2. 下发 ACP 配置命令通知内置内核热更新并写盘 `models.json`
        self.apply_agent_config_option(config_id, value);

        // 3. 弹出简洁反馈提示
        let toast = match parsed {
            None => {
                if cap > 0 {
                    format!("上下文上限已恢复最大容量 ({})", format_context_tokens(cap))
                } else {
                    "上下文上限已恢复为模型最大容量".to_owned()
                }
            }
            Some(lim) if cap > 0 && lim < cap => format!(
                "上下文上限已设为 {}（模型容量 {}）",
                format_context_tokens(lim),
                format_context_tokens(cap)
            ),
            Some(_) if effective > 0 => {
                format!("上下文上限按模型容量生效 ({})", format_context_tokens(effective))
            }
            Some(lim) => format!("上下文上限已设为 {}", format_context_tokens(lim)),
        };
        self.agent.push_toast(toast, false);
        self.request_redraw();
    }
}

/// 在 `config_options` 中查找内置内核暴露的 `context_limit` 配置项。
pub(crate) fn find_context_limit_option(options: &[ConfigOption]) -> Option<&ConfigOption> {
    options
        .iter()
        .find(|c| c.id == "context_limit" || c.category == "context_limit")
}

/// 从 `context_limit` 配置项组装模型配置浮层所需的预设按钮与生效状态文案。
fn build_context_limit_view(
    opt: &ConfigOption,
    fallback_window: u64,
) -> ModelContextLimitView {
    let cap = extract_model_capacity(opt).max(if opt.current_value.eq_ignore_ascii_case("max") {
        fallback_window
    } else {
        0
    });
    let current_limit = parse_context_tokens(&opt.current_value).ok().flatten();
    let effective = effective_context_tokens(current_limit, cap);
    let is_max = current_limit.is_none();

    let mut presets = Vec::with_capacity(opt.options.len());
    let mut active_custom_label = None;

    for (idx, choice) in opt.options.iter().enumerate() {
        let is_active = choice.value.eq_ignore_ascii_case(&opt.current_value);
        let is_custom = choice.name.contains("自定义")
            || (!choice.value.eq_ignore_ascii_case("max")
                && !is_standard_preset_value(&choice.value));
        if is_custom {
            if is_active {
                let compact = parse_context_tokens(&choice.value)
                    .ok()
                    .flatten()
                    .map(format_context_tokens)
                    .unwrap_or_else(|| choice.name.clone());
                active_custom_label = Some(compact);
            }
            continue;
        }
        let short_label = if choice.value.eq_ignore_ascii_case("max") {
            "最大".to_owned()
        } else {
            choice.name.clone()
        };
        presets.push(ContextPresetChoice {
            option_idx: idx,
            short_label,
            active: is_active,
        });
    }

    if active_custom_label.is_none()
        && let Some(lim) = current_limit
        && !presets.iter().any(|p| p.active)
    {
        active_custom_label = Some(format_context_tokens(lim));
    }

    let summary_label = if is_max {
        if cap > 0 {
            format!("最大 · {}", format_context_tokens(cap))
        } else {
            "最大容量".to_owned()
        }
    } else if cap > 0 && effective < cap {
        format!(
            "生效 {} / {}",
            format_context_tokens(effective),
            format_context_tokens(cap)
        )
    } else if effective > 0 {
        format!("生效 {}", format_context_tokens(effective))
    } else {
        opt.current_value.clone()
    };

    ModelContextLimitView {
        presets,
        active_custom_label,
        effective_tokens: effective,
        summary_label,
        is_overridden: !is_max,
    }
}

/// 从 `max` 选项名称（如 `"最大 (1m)"`）提取模型声明的原始最大上下文容量。
fn extract_model_capacity(opt: &ConfigOption) -> u64 {
    opt.options
        .iter()
        .find(|o| o.value.eq_ignore_ascii_case("max"))
        .and_then(|o| parse_capacity_from_max_label(&o.name))
        .unwrap_or(0)
}

/// 判断选项值是否属于标准内置预设档位（`200k` / `300k` / `400k` / `500k`）。
fn is_standard_preset_value(value: &str) -> bool {
    parse_context_tokens(value)
        .ok()
        .flatten()
        .is_some_and(|v| winc_agent::kernel::context_budget::CONTEXT_PRESETS.contains(&v))
}
