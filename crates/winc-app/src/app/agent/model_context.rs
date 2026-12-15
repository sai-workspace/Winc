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
use super::{AgentHit, App, Focus};
use crate::field::TextField;

/// 统一 Agent 高级选择器分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentPickerKind {
    Width,
    Model,
    Effort,
    Mode,
    Backend,
    Session,
    Workspace,
}

/// 选择器列表单行数据。
#[derive(Debug, Clone)]
pub(crate) struct AgentPickerItem {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) badge: String,
    pub(crate) active: bool,
}

/// 可搜索统一选择器浮层状态。
pub(crate) struct AgentPickerState {
    pub(crate) kind: AgentPickerKind,
    pub(crate) title: String,
    pub(crate) items: Vec<AgentPickerItem>,
    pub(crate) filter: TextField,
    pub(crate) selected: usize,
    /// 列表纵向内容滚动偏移（逻辑像素；由滚轮/滚动条独立驱动，不强制切换选中条目）。
    pub(crate) scroll: f32,
    /// 上一帧绘制计算出的最大纵向可滚偏移（逻辑像素，供滚轮即刻钳位）。
    pub(crate) max_scroll: f32,
    /// 是否需在下一帧绘制时将 `selected` 滚入可见区域（仅首次打开、键盘导航或筛选变化时置位）。
    pub(crate) reveal_selected: bool,
    /// 上一帧绘制时的搜索筛选词快照，用于感知输入变化并复位滚动偏移。
    pub(crate) last_filter: String,
    pub(crate) model_catalog: bool,
    pub(crate) provider_filter: Option<String>,
    pub(crate) rail_scroll: f32,
    pub(crate) rail_max: f32,
    pub(crate) rail_area: cpui_render::Rect,
    pub(crate) context_open: bool,
    /// 模型配置浮层：是否展开自定义上下文上限输入行。
    pub(crate) context_custom_open: bool,
    /// 模型配置浮层：当前键盘输入是否聚焦在自定义上下文输入框（`false` 时归属搜索框）。
    pub(crate) context_focus: bool,
    /// 模型配置浮层：自定义上下文上限输入文本框（支持 `256k` / `1m` / `max`）。
    pub(crate) context_input: TextField,
    /// 模型配置浮层：自定义上下文上限输入校验错误提示。
    pub(crate) context_error: Option<String>,
    /// 模型配置浮层：打开时缓存的「本地供应商 | ACP 后端」路由标签（避免每帧读盘 `models.json` 与遍历 `$PATH`）。
    pub(crate) route_tabs: Vec<super::sessions::AgentRouteTab>,
}

impl AgentPickerState {
    /// 构造带默认上下文编辑状态的选择器实例。
    ///
    /// 参数:
    /// - `kind`: 选择器类型
    /// - `title`: 浮层标题
    /// - `items`: 候选项列表
    /// - `selected`: 初始选中行下标
    ///
    /// 返回:
    /// - 初始化完成的 `AgentPickerState`
    pub(crate) fn new(
        kind: AgentPickerKind,
        title: String,
        items: Vec<AgentPickerItem>,
        selected: usize,
    ) -> Self {
        let mut picker = Self {
            kind,
            title,
            items,
            filter: TextField::default(),
            selected,
            scroll: 0.0,
            max_scroll: 0.0,
            reveal_selected: true,
            last_filter: String::new(),
            model_catalog: false,
            provider_filter: None,
            rail_scroll: 0.0,
            rail_max: 0.0,
            rail_area: cpui_render::Rect::new(0.0, 0.0, 0.0, 0.0),
            context_open: false,
            context_custom_open: false,
            context_focus: false,
            context_input: TextField::default(),
            context_error: None,
            route_tabs: Vec::new(),
        };
        if picker.compact_models() {
            picker.selected = 0;
        }
        picker
    }

    /// 判断当前浮层是否只显示快捷模型，输入查询词时始终搜索完整列表。
    pub(crate) fn compact_models(&self) -> bool {
        self.kind == AgentPickerKind::Model && self.items.len() > 6
            && !self.model_catalog && self.provider_filter.is_none() && self.filter.text().is_empty()
    }

    /// 展开或收起完整模型目录，返回快捷列表时清空筛选，保持当前模型可见。
    pub(super) fn toggle_model_catalog(&mut self) {
        self.model_catalog = self.compact_models();
        self.provider_filter = None;
        self.context_focus = false;
        self.filter.set_text("");
        self.last_filter.clear();
        self.scroll = 0.0;
        self.selected = self.filtered_indices().iter().position(|&i| self.items[i].active).unwrap_or(0);
        self.reveal_selected = true;
    }

    /// 判断当前选择器是否需要显示内联搜索框（模型/会话列表或超过 6 项时启用，短列表直接紧凑展示）。
    pub(crate) fn shows_search(&self) -> bool {
        matches!(self.kind, AgentPickerKind::Model | AgentPickerKind::Session)
            || self.items.len() > 6
    }

    /// 按当前筛选词返回匹配条目在 `items` 中的下标列表。
    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        if self.kind == AgentPickerKind::Model {
            if let Some(provider) = &self.provider_filter && self.filter.text().is_empty() {
                return self.items.iter().enumerate().filter_map(|(i, item)| {
                    (item.provider() == provider).then_some(i)
                }).collect();
            }
            if self.compact_models() {
                return super::model_search::shortcuts(&self.items);
            }
            if self.model_catalog && self.filter.text().is_empty() {
                let mut indices: Vec<_> = (0..self.items.len()).collect();
                indices.sort_by_key(|&i| self.items[i].provider());
                return indices;
            }
            return super::model_search::matches(&self.items, self.filter.text());
        }
        if !self.shows_search() {
            return (0..self.items.len()).collect();
        }
        let q = self.filter.text().trim().to_ascii_lowercase();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                q.is_empty()
                    || item.label.to_ascii_lowercase().contains(&q)
                    || item.id.to_ascii_lowercase().contains(&q)
                    || item.detail.to_ascii_lowercase().contains(&q)
                    || item.badge.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// 在绘制、移动和确认前同步查询，避免连续输入时使用上一帧的行号。
    pub(crate) fn sync_filter(&mut self) {
        if self.shows_search() && self.last_filter != self.filter.text() {
            self.last_filter = self.filter.text().to_owned();
            self.scroll = 0.0;
            self.selected = if self.kind == AgentPickerKind::Model && self.last_filter.is_empty() {
                self.filtered_indices().iter().position(|&i| self.items[i].active).unwrap_or(0)
            } else {
                0
            };
            self.reveal_selected = true;
        }
    }

    /// 用最新候选刷新当前浮层，保留选中模型的完整 ID，首次加载定位当前模型。
    pub(super) fn refresh_models(&mut self, items: Vec<AgentPickerItem>) {
        self.sync_filter();
        let old = self.filtered_indices().get(self.selected).map(|&i| self.items[i].id.clone());
        self.items = items;
        if let Some(provider) = &self.provider_filter && !self.items.iter().any(|i| i.provider() == provider) {
            self.provider_filter = None;
        }
        let filtered = self.filtered_indices();
        let next = filtered.iter().position(|&i| Some(&self.items[i].id) == old.as_ref())
            .or_else(|| filtered.iter().position(|&i| self.items[i].active)).unwrap_or(0);
        self.reveal_selected |= next != self.selected;
        self.selected = next;
    }
}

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
    /// 【Winc Agent】【模型导航】处理目录切换和逐级返回，返回是否消费按键。
    pub(super) fn model_catalog_key(&mut self, escape: bool) -> bool {
        let Some(AgentModal::Picker(p)) = &mut self.agent.modal else { return false };
        if p.kind != AgentPickerKind::Model || p.context_focus {
            return false;
        }
        if escape && !p.filter.text().is_empty() {
            p.filter.set_text("");
            p.sync_filter();
        } else if p.context_open && escape {
            p.context_open = false;
        } else if p.provider_filter.is_some() || p.model_catalog || (!escape && p.compact_models()) {
            p.toggle_model_catalog();
        } else {
            return false;
        }
        self.request_redraw();
        true
    }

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

    /// 统一处理模型配置浮层中的内联控件点击（搜索框、思考强度滑块、上下文预设与自定义输入）。
    ///
    /// 参数:
    /// - `hit`: 命中的 Picker 扩展控件
    /// - `x`: 点击窗口横坐标
    /// - `y`: 点击窗口纵坐标
    pub(in crate::app) fn handle_agent_picker_control_hit(&mut self, hit: AgentHit, x: f32, y: f32) {
        match hit {
            AgentHit::PickerProvider(idx) => {
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal
                    && let Some(item) = p.items.get(idx) {
                    let provider = item.provider().to_owned();
                    let select = p.provider_filter.as_ref() != Some(&provider);
                    p.toggle_model_catalog();
                    p.model_catalog = false;
                    p.provider_filter = select.then_some(provider);
                    p.selected = p.filtered_indices().iter().position(|&i| p.items[i].active).unwrap_or(0);
                }
                self.request_redraw();
            }
            AgentHit::PickerContextToggle => {
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
                    p.context_open = !p.context_open;
                    p.context_focus = false;
                    p.reveal_selected = true;
                }
                self.request_redraw();
            }
            AgentHit::PickerModelCatalog => {
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
                    p.toggle_model_catalog();
                }
                self.request_redraw();
            }
            AgentHit::PickerSearchField => {
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
                    p.context_focus = false;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::PickerAddWorkspace => {
                let _ = self.close_agent_modal();
                self.trigger_agent_switch_workspace_dialog();
            }
            AgentHit::PickerEffortOption(idx) => {
                let chosen = self
                    .agent
                    .config_options
                    .iter()
                    .find(|c| c.id == "thought_level" || c.category == "thought_level")
                    .and_then(|opt| opt.options.get(idx).map(|c| (opt.id.clone(), c.value.clone())));
                if let Some((cid, val)) = chosen {
                    self.apply_agent_config_option(&cid, &val);
                    self.request_redraw();
                }
            }
            AgentHit::PickerContextOption(opt_idx) => {
                let chosen = find_context_limit_option(&self.agent.config_options)
                    .and_then(|opt| opt.options.get(opt_idx).map(|c| (opt.id.clone(), c.value.clone())));
                if let Some((cid, val)) = chosen {
                    self.apply_agent_context_limit_value(&cid, &val);
                }
            }
            AgentHit::PickerContextCustomToggle => {
                let prefill = self
                    .agent_model_context_limit_view()
                    .and_then(|v| {
                        v.active_custom_label.or_else(|| {
                            v.is_overridden
                                .then(|| format_context_tokens(v.effective_tokens))
                        })
                    });
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
                    p.context_custom_open = !p.context_custom_open;
                    p.context_error = None;
                    if p.context_custom_open {
                        if let Some(text) = prefill {
                            p.context_input.set_text(&text);
                        } else {
                            p.context_input.set_text("");
                        }
                        p.context_focus = true;
                    } else {
                        p.context_focus = false;
                    }
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            AgentHit::PickerContextInput => {
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
                    p.context_custom_open = true;
                    p.context_focus = true;
                    p.context_error = None;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::PickerContextApply => {
                self.submit_agent_picker_custom_context();
            }
            _ => {}
        }
    }

    /// 校验并应用模型配置浮层中用户输入的自定义上下文大小（支持 `256k`、`350000`、`1m`、`max`）。
    pub(crate) fn submit_agent_picker_custom_context(&mut self) {
        let raw = match &self.agent.modal {
            Some(AgentModal::Picker(p)) => p.context_input.text().trim().to_owned(),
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
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
                    p.context_error = None;
                    p.context_custom_open = false;
                    p.context_focus = false;
                }
                self.apply_agent_context_limit_value(&config_id, &wire_value);
            }
            Err(err) => {
                if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
                    p.context_error = Some(err);
                    p.context_custom_open = true;
                    p.context_focus = true;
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
    fn apply_agent_context_limit_value(&mut self, config_id: &str, value: &str) {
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
        if let Some(AgentModal::Picker(p)) = &mut self.agent.modal {
            p.context_error = None;
            if value.eq_ignore_ascii_case("max") || is_standard_preset_value(value) {
                p.context_custom_open = false;
                p.context_focus = false;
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
