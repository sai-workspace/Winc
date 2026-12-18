//! 【Winc Agent】【独立模型选择器状态与交互控制】将 `/model` 复合浮层彻底从通用 `AgentPickerState` 拆离：
//! - 使用结构化 `ModelEntry`（显式 `provider` / `model_name`）替代依赖展示文案反解供应商；
//! - 使用显式状态机 `ModelBrowseMode`（快捷 / 全量目录 / 供应商筛选）替代多布尔标志组合；
//! - 将左轨本地供应商列表 `providers` 与运行时后端路由 `route_tabs` 彻底分离；
//! - 将焦点、键盘（Esc / Tab / Enter / 上下键）、滚轮与控件点击全部收口至本模块。

use std::collections::HashSet;

use cpui_render::Rect;

use super::modals::AgentModal;
use super::model_context::find_context_limit_option;
use super::sessions::AgentRouteTab;
use super::{AgentHit, App, Focus};
use crate::field::TextField;

/// 结构化模型候选项（告别从 `badge` 展示文本反解供应商）。
#[derive(Debug, Clone)]
pub(crate) struct ModelEntry {
    /// 提交给后端的完整模型引用（如 `"ollama/qwen2.5-coder:32b"` 或外部后端原始值）。
    pub(crate) id: String,
    /// 结构化的本地供应商标识；仅内置内核存在 `provider/` 前缀时为 `Some`。
    pub(crate) provider: Option<String>,
    /// 剥离本地供应商前缀后的模型标识（供展示兜底与名称检索）。
    pub(crate) model_name: String,
    /// 后端上报的展示名称（空或与 `id` 一致时视图层回退 `model_name`）。
    pub(crate) label: String,
    /// 附加说明（如地址、上下文容量等，仅用于搜索与浏览）。
    pub(crate) detail: String,
    /// 是否为当前生效模型。
    pub(crate) active: bool,
}

impl ModelEntry {
    /// 返回本地供应商标识切片，无归属供应商时返回空串。
    pub(crate) fn provider_str(&self) -> &str {
        self.provider.as_deref().unwrap_or("")
    }

    /// 返回行内展示名称：优先使用有区分度的 `label`，否则回退纯模型名 `model_name`。
    pub(crate) fn display_label(&self) -> &str {
        let trimmed = self.label.trim();
        if trimmed.is_empty() || trimmed == self.id {
            &self.model_name
        } else {
            trimmed
        }
    }

    /// 构造悬停完整提示文案（含当前模型前缀与完整模型引用）。
    pub(crate) fn tooltip_text(&self) -> String {
        let label = self.label.trim();
        let mut text = if label.is_empty() || label == self.id {
            self.id.clone()
        } else {
            format!("{label}\n{}", self.id)
        };
        if self.active {
            text.insert_str(0, "当前模型 · ");
        }
        text
    }
}

/// 空搜索词时的模型列表浏览模式（输入非空查询词时始终走全量模糊检索）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelBrowseMode {
    /// 快捷精选（候选超过 6 项时折叠为当前模型 + 各供应商代表，共 5 项）。
    Shortcuts,
    /// 按供应商分组排列的完整目录。
    Catalog,
    /// 仅查看指定本地供应商下的模型列表。
    Provider(String),
}

/// 模型浮层内文本输入焦点归属。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelPickerFocus {
    /// 顶部模型与供应商搜索框。
    Search,
    /// 底部自定义上下文上限输入框。
    ContextInput,
}

/// 在模型浮层中按下回车时应执行的语义动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelPickerEnterAction {
    /// 提交自定义上下文上限文本。
    SubmitCustomContext,
    /// 确认切换当前高亮模型。
    CommitSelectedModel,
}

/// 模型浮层底部上下文上限折叠面板与自定义输入子状态。
#[derive(Default)]
pub(crate) struct ContextLimitEditorState {
    /// 是否展开预设档位与自定义入口区。
    pub(crate) open: bool,
    /// 是否展开自定义 Token 上限输入框。
    pub(crate) custom_open: bool,
    /// 自定义上下文上限文本框（支持 `128k` / `256k` / `1m` / `max`）。
    pub(crate) input: TextField,
    /// 输入校验失败时的行内错误提示。
    pub(crate) error: Option<String>,
}

/// 独立的 `/model` 模型与路由选择浮层状态。
pub(crate) struct ModelPickerState {
    pub(crate) items: Vec<ModelEntry>,
    /// 从 `items` 去重提取的本地供应商列表（与 `route_tabs` 彻底隔离）。
    pub(crate) providers: Vec<String>,
    /// 打开浮层时缓存的运行时后端路由标签（「本地供应商」与外部 ACP 后端）。
    pub(crate) route_tabs: Vec<AgentRouteTab>,
    pub(crate) browse: ModelBrowseMode,
    pub(crate) filter: TextField,
    pub(crate) last_filter: String,
    pub(crate) focus: ModelPickerFocus,
    pub(crate) selected: usize,
    pub(crate) scroll: f32,
    pub(crate) max_scroll: f32,
    pub(crate) reveal_selected: bool,
    pub(crate) rail_scroll: f32,
    pub(crate) rail_max: f32,
    pub(crate) rail_area: Rect,
    pub(crate) context: ContextLimitEditorState,
}

impl ModelPickerState {
    /// 构造模型选择浮层状态，自动提取供应商导航并定位当前生效模型。
    pub(crate) fn new(items: Vec<ModelEntry>, route_tabs: Vec<AgentRouteTab>) -> Self {
        let providers = collect_providers(&items);
        let mut picker = Self {
            items,
            providers,
            route_tabs,
            browse: ModelBrowseMode::Shortcuts,
            filter: TextField::default(),
            last_filter: String::new(),
            focus: ModelPickerFocus::Search,
            selected: 0,
            scroll: 0.0,
            max_scroll: 0.0,
            reveal_selected: true,
            rail_scroll: 0.0,
            rail_max: 0.0,
            rail_area: Rect::new(0.0, 0.0, 0.0, 0.0),
            context: ContextLimitEditorState::default(),
        };
        picker.selected = picker.active_filtered_position();
        picker
    }

    /// 当前是否处于紧凑快捷模式（候选超过 6 项且空搜索、未展开目录/供应商过滤）。
    pub(crate) fn is_compact(&self) -> bool {
        self.browse == ModelBrowseMode::Shortcuts
            && self.items.len() > 6
            && self.filter.text().is_empty()
    }

    /// 顶栏是否展示「全部 / 快捷」模式切换按钮。
    pub(crate) fn shows_catalog_toggle(&self) -> bool {
        self.is_compact()
            || matches!(
                self.browse,
                ModelBrowseMode::Catalog | ModelBrowseMode::Provider(_)
            )
    }

    /// 当前是否正在按完整目录模式渲染供应商分组分割线。
    pub(crate) fn shows_catalog_dividers(&self) -> bool {
        self.browse == ModelBrowseMode::Catalog && self.filter.text().is_empty()
    }

    /// 判断左侧某个本地供应商是否处于筛选激活态。
    pub(crate) fn is_provider_active(&self, provider: &str) -> bool {
        self.filter.text().is_empty()
            && matches!(&self.browse, ModelBrowseMode::Provider(cur) if cur == provider)
    }

    /// 判断当前是否未处于单供应商筛选态（供「本地供应商」路由图标激活态判定）。
    pub(crate) fn is_provider_filter_active(&self) -> bool {
        matches!(self.browse, ModelBrowseMode::Provider(_))
    }

    /// 按当前搜索词与浏览模式返回候选在 `items` 中的有序下标。
    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        let query = self.filter.text();
        if !query.is_empty() {
            return super::model_search::matches(&self.items, query);
        }
        match &self.browse {
            ModelBrowseMode::Provider(provider) => self
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| (item.provider_str() == provider).then_some(i))
                .collect(),
            ModelBrowseMode::Shortcuts if self.items.len() > 6 => {
                super::model_search::shortcuts(&self.items)
            }
            ModelBrowseMode::Catalog => {
                let mut indices: Vec<_> = (0..self.items.len()).collect();
                indices.sort_by_key(|&i| self.items[i].provider_str());
                indices
            }
            ModelBrowseMode::Shortcuts => (0..self.items.len()).collect(),
        }
    }

    /// 判断当前筛选结果是否跨越多个本地供应商（用于决定列表行右侧是否展示来源名）。
    pub(crate) fn has_multiple_providers(&self, filtered: &[usize]) -> bool {
        let Some(&first) = filtered.first() else {
            return false;
        };
        let first_provider = self.items[first].provider_str();
        filtered
            .iter()
            .skip(1)
            .any(|&i| self.items[i].provider_str() != first_provider)
    }

    /// 在绘制、游标移动和提交前同步查询词变化，防止连续编辑时沿用旧行号。
    pub(crate) fn sync_filter(&mut self) {
        if self.last_filter != self.filter.text() {
            self.last_filter = self.filter.text().to_owned();
            self.scroll = 0.0;
            self.selected = if self.last_filter.is_empty() {
                self.active_filtered_position()
            } else {
                0
            };
            self.reveal_selected = true;
        }
    }

    /// 预填查询词并立即同步筛选状态（用于 `/model <歧义词>` 命令）。
    pub(crate) fn set_query(&mut self, query: &str) {
        self.filter.set_text(query);
        self.filter.set_caret(query.len(), false);
        self.focus = ModelPickerFocus::Search;
        self.sync_filter();
    }

    /// 在快捷模式与完整分组目录之间切换；若当前处于单供应商筛选则直接返回快捷模式。
    pub(crate) fn toggle_catalog(&mut self) {
        self.browse = if self.is_compact() {
            ModelBrowseMode::Catalog
        } else {
            ModelBrowseMode::Shortcuts
        };
        self.reset_after_browse_change();
    }

    /// 切换左侧第 `provider_idx` 个本地供应商筛选；重复点击同一供应商则取消筛选。
    pub(crate) fn toggle_provider(&mut self, provider_idx: usize) {
        let Some(provider) = self.providers.get(provider_idx).cloned() else {
            return;
        };
        self.browse = if matches!(&self.browse, ModelBrowseMode::Provider(cur) if cur == &provider)
        {
            ModelBrowseMode::Shortcuts
        } else {
            ModelBrowseMode::Provider(provider)
        };
        self.reset_after_browse_change();
    }

    /// 清除单供应商筛选，回到默认本地供应商视图。
    pub(crate) fn clear_provider_filter(&mut self) {
        if matches!(self.browse, ModelBrowseMode::Provider(_)) {
            self.browse = ModelBrowseMode::Shortcuts;
            self.reset_after_browse_change();
        }
    }

    /// 展开或收起底部上下文上限调节面板。
    pub(crate) fn toggle_context_panel(&mut self) {
        self.context.open = !self.context.open;
        if !self.context.open {
            self.context.custom_open = false;
            self.context.error = None;
        }
        self.focus = ModelPickerFocus::Search;
        self.reveal_selected = true;
    }

    /// 展开或收起自定义上下文上限输入框，并在展开时按需预填当前覆盖值。
    pub(crate) fn toggle_context_custom(&mut self, prefill: Option<String>) {
        self.context.custom_open = !self.context.custom_open;
        self.context.error = None;
        if self.context.custom_open {
            self.context.input.set_text(prefill.as_deref().unwrap_or(""));
            self.focus = ModelPickerFocus::ContextInput;
        } else {
            self.focus = ModelPickerFocus::Search;
        }
    }

    /// 将键盘输入焦点切换到搜索框。
    pub(crate) fn focus_search(&mut self) {
        self.focus = ModelPickerFocus::Search;
    }

    /// 展开并聚焦自定义上下文上限输入框。
    pub(crate) fn focus_context_input(&mut self) {
        self.context.open = true;
        self.context.custom_open = true;
        self.context.error = None;
        self.focus = ModelPickerFocus::ContextInput;
    }

    /// 处理 `Escape` 逐级回退：自定义输入 -> 搜索词 -> 上下文面板 -> 目录/供应商筛选；全部清空后返回 `false` 交由外部关闭浮层。
    pub(crate) fn on_escape(&mut self) -> bool {
        if self.context.custom_open {
            self.context.custom_open = false;
            self.context.error = None;
            self.focus = ModelPickerFocus::Search;
            return true;
        }
        if !self.filter.text().is_empty() {
            self.filter.set_text("");
            self.sync_filter();
            return true;
        }
        if self.context.open {
            self.context.open = false;
            return true;
        }
        if matches!(
            self.browse,
            ModelBrowseMode::Catalog | ModelBrowseMode::Provider(_)
        ) {
            self.browse = ModelBrowseMode::Shortcuts;
            self.reset_after_browse_change();
            return true;
        }
        false
    }

    /// 处理 `Tab` 在快捷列表与完整目录之间快速切换（编辑自定义上下文时不拦截）。
    pub(crate) fn on_tab(&mut self) -> bool {
        if self.focus == ModelPickerFocus::ContextInput {
            return false;
        }
        if self.shows_catalog_toggle() {
            self.toggle_catalog();
            return true;
        }
        false
    }

    /// 判定按下 `Enter` 时的目标动作。
    pub(crate) fn on_enter(&self) -> ModelPickerEnterAction {
        if self.context.custom_open && self.focus == ModelPickerFocus::ContextInput {
            ModelPickerEnterAction::SubmitCustomContext
        } else {
            ModelPickerEnterAction::CommitSelectedModel
        }
    }

    /// 按上下方向键移动高亮行游标，返回是否需要重绘。
    pub(crate) fn step(&mut self, delta: isize) -> bool {
        self.sync_filter();
        let count = self.filtered_indices().len();
        if count > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
            self.reveal_selected = true;
            return true;
        }
        false
    }

    /// 返回当前持有输入焦点的文本框引用。
    pub(crate) fn focused_field_mut(&mut self) -> Option<&mut TextField> {
        match self.focus {
            ModelPickerFocus::ContextInput if self.context.custom_open => {
                Some(&mut self.context.input)
            }
            _ => Some(&mut self.filter),
        }
    }

    /// 当前聚焦文本框发生编辑后的联动处理。
    pub(crate) fn on_field_edited(&mut self) {
        match self.focus {
            ModelPickerFocus::ContextInput if self.context.custom_open => {
                self.context.error = None;
            }
            _ => self.sync_filter(),
        }
    }

    /// 检测坐标是否命中浮层内任意可见文本框。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        self.filter.view.area.contains(x, y)
            || (self.context.custom_open && self.context.input.view.area.contains(x, y))
    }

    /// 根据右键坐标切换浮层内焦点文本框。
    pub(crate) fn focus_field_at(&mut self, x: f32, y: f32) {
        if self.context.custom_open && self.context.input.view.area.contains(x, y) {
            self.focus = ModelPickerFocus::ContextInput;
        } else if self.filter.view.area.contains(x, y) {
            self.focus = ModelPickerFocus::Search;
        }
    }

    /// 处理滚轮事件：按指针位置分流至左侧图标轨或右侧模型列表，返回滚动偏移是否变化。
    pub(crate) fn scroll_at(&mut self, x: f32, y: f32, dy: f32, fallback_max: f32) -> bool {
        if self.rail_area.contains(x, y) && self.rail_max > 0.0 {
            let next = (self.rail_scroll - dy).clamp(0.0, self.rail_max);
            if (next - self.rail_scroll).abs() > 0.01 {
                self.rail_scroll = next;
                return true;
            }
            return false;
        }
        let max = self.max_scroll.max(fallback_max);
        if max > 0.0 {
            let next = (self.scroll - dy).clamp(0.0, max);
            if (next - self.scroll).abs() > 0.01 {
                self.scroll = next;
                self.reveal_selected = false;
                return true;
            }
        }
        false
    }

    /// 响应滚动条拖拽更新列表偏移。
    pub(crate) fn set_scroll_from_scrollbar(&mut self, target_px: f32) {
        self.scroll = target_px;
        self.reveal_selected = false;
    }

    /// 获取待提交的模型完整 ID（优先使用点击行号，否则取当前键盘选中行）。
    pub(crate) fn selected_model_id(&mut self, filtered_idx: Option<usize>) -> Option<String> {
        self.sync_filter();
        let target_idx = filtered_idx.unwrap_or(self.selected);
        self.filtered_indices()
            .get(target_idx)
            .and_then(|&orig_idx| self.items.get(orig_idx))
            .map(|entry| entry.id.clone())
    }

    /// 用后端最新下发的模型清单原地刷新列表，保留原选中项并在供应商失效时回退快捷模式。
    pub(crate) fn refresh_models(&mut self, items: Vec<ModelEntry>) {
        self.sync_filter();
        let old = self
            .filtered_indices()
            .get(self.selected)
            .and_then(|&i| self.items.get(i))
            .map(|entry| entry.id.clone());
        self.providers = collect_providers(&items);
        self.items = items;
        if let ModelBrowseMode::Provider(provider) = &self.browse
            && !self.providers.iter().any(|p| p == provider)
        {
            self.browse = ModelBrowseMode::Shortcuts;
        }
        let filtered = self.filtered_indices();
        let next = filtered
            .iter()
            .position(|&i| Some(&self.items[i].id) == old.as_ref())
            .or_else(|| filtered.iter().position(|&i| self.items[i].active))
            .unwrap_or(0);
        self.reveal_selected |= next != self.selected;
        self.selected = next;
    }

    fn active_filtered_position(&self) -> usize {
        self.filtered_indices()
            .iter()
            .position(|&i| self.items[i].active)
            .unwrap_or(0)
    }

    fn reset_after_browse_change(&mut self) {
        self.focus = ModelPickerFocus::Search;
        self.filter.set_text("");
        self.last_filter.clear();
        self.scroll = 0.0;
        self.selected = self.active_filtered_position();
        self.reveal_selected = true;
    }
}

/// 按首次出现顺序去重提取本地供应商列表。
fn collect_providers(items: &[ModelEntry]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut providers = Vec::new();
    for item in items {
        if let Some(provider) = item.provider.as_deref()
            && !provider.is_empty()
            && seen.insert(provider.to_owned())
        {
            providers.push(provider.to_owned());
        }
    }
    providers
}

impl App {
    /// 打开独立的 `/model` 模型与路由选择浮层。
    pub(crate) fn open_agent_model_picker(&mut self) {
        self.ensure_agent_started();
        let is_builtin = self.active_agent_backend_id() == "builtin";
        let items = self
            .agent
            .config_options
            .iter()
            .find(|c| c.id == "model" || c.category == "model")
            .map(|c| super::model_search::model_entries(c, is_builtin))
            .unwrap_or_default();
        let route_tabs = self.agent_route_tabs();
        self.agent.modal = Some(AgentModal::ModelPicker(ModelPickerState::new(
            items, route_tabs,
        )));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 确认并应用模型选择器中的选中项；无匹配候选时保持浮层打开以便继续修正输入。
    pub(crate) fn commit_agent_model_selection(&mut self, filtered_idx: Option<usize>) {
        let Some(AgentModal::ModelPicker(mut picker)) = self.agent.modal.take() else {
            return;
        };
        let Some(model_id) = picker.selected_model_id(filtered_idx) else {
            self.agent.modal = Some(AgentModal::ModelPicker(picker));
            self.request_redraw();
            return;
        };
        self.apply_model_value(&model_id);
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 统一处理模型选择器内的全部控件点击（供应商筛选、后端切换、接入入口、思考强度、上下文上限）。
    pub(in crate::app) fn handle_agent_model_picker_hit(&mut self, hit: AgentHit, x: f32, y: f32) {
        match hit {
            AgentHit::PickerProvider(idx) => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.toggle_provider(idx);
                }
                self.request_redraw();
            }
            AgentHit::PickerBackendTab(idx) => {
                let target = match &self.agent.modal {
                    Some(AgentModal::ModelPicker(p)) => p.route_tabs.get(idx).map(|tab| {
                        (
                            tab.spec_id.clone(),
                            tab.active,
                            tab.is_local_provider,
                            p.is_provider_filter_active(),
                        )
                    }),
                    _ => None,
                };
                if let Some((spec, active, is_local_provider, filtering_provider)) = target {
                    if active && is_local_provider && filtering_provider {
                        if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                            p.clear_provider_filter();
                        }
                        self.request_redraw();
                    } else {
                        let _ = self.close_agent_modal();
                        if !active {
                            self.switch_agent_backend(&spec);
                        }
                    }
                }
            }
            AgentHit::PickerAddProvider => {
                let _ = self.close_agent_modal();
                self.open_agent_route_hub();
            }
            AgentHit::PickerModelCatalog => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.toggle_catalog();
                }
                self.request_redraw();
            }
            AgentHit::PickerSearchField => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.focus_search();
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::PickerContextToggle => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.toggle_context_panel();
                }
                self.request_redraw();
            }
            AgentHit::PickerEffortOption(idx) => {
                let chosen = self
                    .agent
                    .config_options
                    .iter()
                    .find(|c| c.id == "thought_level" || c.category == "thought_level")
                    .and_then(|opt| {
                        opt.options
                            .get(idx)
                            .map(|c| (opt.id.clone(), c.value.clone()))
                    });
                if let Some((cid, val)) = chosen {
                    self.apply_agent_config_option(&cid, &val);
                    self.request_redraw();
                }
            }
            AgentHit::PickerContextOption(opt_idx) => {
                let chosen = find_context_limit_option(&self.agent.config_options).and_then(|opt| {
                    opt.options
                        .get(opt_idx)
                        .map(|c| (opt.id.clone(), c.value.clone()))
                });
                if let Some((cid, val)) = chosen {
                    self.apply_agent_context_limit_value(&cid, &val);
                }
            }
            AgentHit::PickerContextCustomToggle => {
                let prefill = self.agent_model_context_limit_view().and_then(|v| {
                    v.active_custom_label.or_else(|| {
                        v.is_overridden.then(|| {
                            winc_agent::kernel::context_budget::format_context_tokens(
                                v.effective_tokens,
                            )
                        })
                    })
                });
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.toggle_context_custom(prefill);
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            AgentHit::PickerContextInput => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.focus_context_input();
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::PickerContextApply => {
                self.submit_agent_model_custom_context();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, provider: Option<&str>, active: bool) -> ModelEntry {
        let model_name = provider
            .and_then(|p| id.strip_prefix(p).and_then(|s| s.strip_prefix('/')))
            .unwrap_or(id)
            .to_owned();
        ModelEntry {
            id: id.into(),
            provider: provider.map(ToOwned::to_owned),
            model_name: model_name.clone(),
            label: model_name,
            detail: "128k".into(),
            active,
        }
    }

    #[test]
    fn browse_mode_state_machine_and_escape_chain() {
        let items: Vec<_> = (0..8)
            .map(|i| {
                let p = if i % 2 == 0 { "cloud" } else { "local" };
                entry(&format!("{p}/m-{i}"), Some(p), i == 7)
            })
            .collect();
        let mut picker = ModelPickerState::new(items, vec![]);
        assert_eq!(picker.providers, ["cloud", "local"]);
        assert!(picker.is_compact());
        assert_eq!(picker.filtered_indices(), [7, 0, 1, 2, 3]);
        assert_eq!(picker.selected, 0);

        // 1. 供应商筛选 -> 打开上下文面板 -> 展开自定义输入 -> 输入搜索词
        picker.toggle_provider(1);
        assert_eq!(picker.browse, ModelBrowseMode::Provider("local".into()));
        assert_eq!(picker.filtered_indices(), [1, 3, 5, 7]);
        assert_eq!(picker.selected, 3);

        picker.toggle_context_panel();
        picker.toggle_context_custom(Some("256k".into()));
        assert_eq!(picker.focus, ModelPickerFocus::ContextInput);
        assert_eq!(picker.on_enter(), ModelPickerEnterAction::SubmitCustomContext);
        assert!(!picker.on_tab(), "编辑自定义上下文时 Tab 不切换目录");

        // 2. Escape 逐级回退：自定义输入 -> 上下文面板 -> 供应商筛选 -> 允许关闭
        assert!(picker.on_escape());
        assert!(!picker.context.custom_open);
        assert_eq!(picker.focus, ModelPickerFocus::Search);
        assert_eq!(picker.on_enter(), ModelPickerEnterAction::CommitSelectedModel);

        picker.set_query("m-6");
        assert_eq!(picker.filtered_indices(), [6]);
        assert!(picker.on_escape());
        assert!(picker.filter.text().is_empty());

        assert!(picker.on_escape());
        assert!(!picker.context.open);

        assert!(picker.on_escape());
        assert_eq!(picker.browse, ModelBrowseMode::Shortcuts);

        assert!(!picker.on_escape());
    }

    #[test]
    fn refresh_drops_missing_provider_filter_and_keeps_selection() {
        let items = vec![
            entry("a/m1", Some("a"), false),
            entry("b/m2", Some("b"), true),
        ];
        let mut picker = ModelPickerState::new(items, vec![]);
        picker.toggle_provider(0);
        assert_eq!(picker.browse, ModelBrowseMode::Provider("a".into()));

        picker.refresh_models(vec![entry("b/m2", Some("b"), true)]);
        assert_eq!(picker.providers, ["b"]);
        assert_eq!(picker.browse, ModelBrowseMode::Shortcuts);
        assert_eq!(picker.selected, 0);
    }

    #[test]
    fn scroll_routes_independently_between_rail_and_list() {
        let mut picker = ModelPickerState::new(vec![], vec![]);
        picker.rail_area = Rect::new(0.0, 0.0, 40.0, 120.0);
        picker.rail_max = 80.0;
        picker.max_scroll = 200.0;

        assert!(picker.scroll_at(10.0, 20.0, -30.0, 0.0));
        assert_eq!(picker.rail_scroll, 30.0);
        assert_eq!(picker.scroll, 0.0);

        assert!(picker.scroll_at(80.0, 20.0, -50.0, 0.0));
        assert_eq!(picker.rail_scroll, 30.0);
        assert_eq!(picker.scroll, 50.0);
        assert!(!picker.reveal_selected);
    }
}
