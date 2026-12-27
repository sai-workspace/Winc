//! 【Winc Agent】【本地供应商与双路由中心状态机】管理已配置供应商、预设目录与编辑草稿。

pub(crate) mod actions;
mod editor_input;
pub(crate) mod model_groups;
pub(crate) mod model_settings;
mod model_settings_actions;
mod navigation;
pub(crate) mod presets;
pub(crate) mod probe;
mod provider_delete;
pub(crate) mod request;
pub(crate) mod smart_paste;
pub(crate) mod store_path;

pub(crate) use model_groups::{EditorModelFilter, EditorModelListing};
pub(crate) use navigation::PresetSection;

use std::path::PathBuf;

use winc_agent::kernel::ai::WireApi;
use winc_agent::kernel::discovery::{DiscoveredModel, ProtocolChoice};
use winc_agent::provider_store::{
    LocalProviderRecord, LocalProvidersSnapshot, is_local_server_url, load_local_providers_snapshot,
};

use self::presets::{ProviderPresetSpec, find_preset_by_id};
use crate::field::TextField;

/// 统一「接入与路由」面板的顶级路由页签。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteHubTab {
    /// 本地供应商（通过内置 `sai-kernel` 路由请求）
    Providers,
    /// ACP 后端（外部 ACP v1 CLI 代理）
    Acp,
}

/// 本地供应商页签内的子视图状态（参考 Magpie 的 list / addSheet / editor）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProvidersView {
    /// 统一目录，已配置项排在可添加的预设前面
    List,
    /// 仅浏览供应商预设（本机服务 / 模型厂商 / 聚合中转）
    AddPreset,
    /// 单页供应商编辑器（新建预设、新建自定义或编辑已有供应商）
    Editor,
}

/// 单页编辑器中的文本输入字段标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnectFormField {
    /// 供应商 ID（如 `ollama` / `deepseek` / `my-relay`）
    ProviderId,
    /// 接口基础地址 / 本机服务地址
    BaseUrl,
    /// API Key 或环境变量占位（如 `$OPENAI_API_KEY`）
    ApiKey,
    Request(winc_agent::kernel::ai::RequestField),
    /// 模型列表筛选框（模型数量较多时使用）
    ModelFilter,
    /// 手动追加模型 ID 输入框（支持逗号分隔）
    ManualModelId,
    /// 单模型高级设置中的模型名
    ModelSettingsName,
    /// 单模型高级设置中的独立接口地址
    ModelSettingsBaseUrl,
    /// 单模型高级设置中的上下文窗口
    ModelSettingsContextWindow,
    /// 单模型高级设置中的上下文使用上限
    ModelSettingsContextLimit,
    /// 单模型高级设置中的最大输出 Token 数
    ModelSettingsMaxTokens,
    /// 单模型高级设置中的输入 Token 单价
    ModelSettingsCostInput,
    /// 单模型高级设置中的输出 Token 单价
    ModelSettingsCostOutput,
    /// 单模型高级设置中的缓存读取单价
    ModelSettingsCostCacheRead,
    /// 单模型高级设置中的缓存写入单价
    ModelSettingsCostCacheWrite,
}

/// 本地供应商与统一路由顶条的全部点击动作枚举（复用单一 `AgentHit::Connect` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnectHit {
    /// 切换顶部「本地供应商 / ACP 后端」路由页签
    SwitchRouteTab(RouteHubTab),
    /// 在处于外部 ACP 后端时一键将当前会话路由切回内置本地供应商内核
    RouteToLocalKernel,
    /// 聚焦列表/预设页顶部的搜索筛选框
    SearchField,
    /// 进入预设目录
    OpenAddPreset,
    /// 进入「+ 自定义供应商」空白单页编辑器
    OpenCustomEditor,
    /// 将当前预设搜索词直接带入自定义供应商编辑器
    OpenCustomWithQuery,
    /// 返回上一级目录
    BackToList,
    /// 点击已配置供应商第 `idx` 行进入单页编辑器
    EditProvider(usize),
    /// 点击已配置供应商第 `idx` 行右侧「启用」快捷切换至该供应商并路由到内置内核
    ActivateProvider(usize),
    /// 点击静态预设目录中索引为 `idx` 的预设卡片
    PickPreset(usize),
    /// 点击聚焦单页编辑器中的指定文本输入框
    EditorField(ConnectFormField),
    /// 切换 API Key 输入框明文/掩码显隐
    ToggleKeyVisibility,
    /// 布尔值标识单模型页面，防止切换页面后响应过期点击
    ToggleRequest(bool),
    RevealRequestHeaders(bool),
    /// 直接点选线协议分段胶囊
    SelectProtocol(ProtocolChoice),
    /// 切换编辑器模型芯片区域的「全部 / 已选」过滤模式
    SetModelFilterMode(EditorModelFilter),
    /// 展开超过默认上限而折叠的其余未选模型芯片
    ExpandAllModels,
    /// 发起异步 `/models` 模型列表探测
    FetchModels,
    /// 一键全选当前可见（含筛选后）模型列表
    SelectAllModels,
    /// 一键取消勾选当前可见（含筛选后）模型列表
    DeselectAllModels,
    /// 发起单模型端到端连接测试（验证鉴权、协议与模型可用性）
    TestConnection,
    /// 将手填模型 ID 立即加入当前勾选清单并尝试补全元信息
    AddManualModel,
    /// 复制当前模型子页的接口 ID
    CopyModelSettingsId,
    /// 应用模型草稿并返回供应商编辑页
    SaveModelSettings,
    /// 切换当前单模型设置的图片输入能力
    ToggleModelSettingsImages,
    /// 切换当前单模型设置的推理能力
    ToggleModelSettingsReasoning,
    /// 切换单模型 Prompt Cache 保留策略
    SetModelSettingsCacheRetention(Option<winc_agent::kernel::ai::CacheRetention>),
    /// 切换当前单模型设置支持的思考等级
    ToggleModelThinkingLevel(winc_agent::kernel::ai::ThinkingLevel),
    /// 选择当前单模型设置的协议覆盖
    SetModelSettingsApi(Option<winc_agent::kernel::ai::WireApi>),
    /// 关闭单模型设置面板而不改变模型
    CancelModelSettings,
    /// 勾选或取消勾选筛选后列表中的第 `idx` 个模型
    ToggleModel(usize),
    /// 切换「保存后设为默认模型与本地路由」开关
    ToggleSetDefault,
    /// 删除当前正在编辑的已配置供应商
    DeleteProvider,
    /// 仅保存配置至 `models.json`
    SaveOnly,
    /// 保存配置并立即将当前会话路由切换至该供应商模型
    SaveAndActivate,
}

/// Magpie 风格单页供应商编辑器状态。
pub(crate) struct ProviderEditorState {
    pub(crate) request: request::RequestFields,
    pub(crate) model_requests:
        std::collections::HashMap<String, winc_agent::kernel::ai::RequestConfig>,
    /// 编辑已有供应商时保留其原始 ID，便于改名迁移与显示删除按钮；新建时为 `None`
    pub(crate) original_id: Option<String>,
    pub(crate) title: String,
    pub(crate) note: String,
    pub(crate) is_local_server: bool,
    pub(crate) provider_id: TextField,
    pub(crate) base_url: TextField,
    pub(crate) api_key: TextField,
    pub(crate) key_visible: bool,
    pub(crate) protocol: ProtocolChoice,
    pub(crate) models: Vec<DiscoveredModel>,
    pub(crate) model_filter: TextField,
    pub(crate) model_filter_mode: EditorModelFilter,
    pub(crate) models_expanded: bool,
    pub(crate) cursor: navigation::ListCursor,
    pub(crate) manual_model: TextField,
    pub(crate) set_default: bool,
    pub(crate) fetching: bool,
    pub(crate) testing: bool,
    pub(crate) test_request_id: u64,
    pub(crate) test_feedback: Option<(String, bool)>,
    pub(crate) enriched_count: usize,
    pub(crate) focused: ConnectFormField,
    pub(crate) error: Option<String>,
    /// 为 Some 时进入单模型设置子路由，供应商字段和游标保留在父页。
    pub(crate) model_settings: Option<model_settings::ModelSettingsState>,
    /// 单模型上下文使用上限覆盖（小写模型 ID 到上限，None 表示清除覆盖）。
    pub(crate) model_context_limits: std::collections::HashMap<String, Option<u64>>,
    /// 单模型 Prompt Cache 策略覆盖（小写模型 ID 到设置值，None 表示继承供应商）。
    pub(crate) model_cache_retention:
        std::collections::HashMap<String, Option<winc_agent::kernel::ai::CacheRetention>>,
    /// 应用过高级设置或从已保存供应商加载的模型 ID。
    pub(crate) model_settings_overrides: std::collections::HashSet<String>,
}

impl ProviderEditorState {
    /// 由已保存的 [`LocalProviderRecord`] 构建编辑草稿。
    ///
    /// 参数:
    /// - `rec`: 已配置供应商记录
    /// - `sole_provider`: 当前是否仅此一个已配置供应商
    ///
    /// 返回:
    /// - 初始化完成的 [`ProviderEditorState`]
    pub(crate) fn from_existing(rec: &LocalProviderRecord, sole_provider: bool) -> Self {
        let preset = find_preset_by_id(&rec.id);
        let is_local = preset.is_some_and(|p| p.kind == presets::ProviderKind::Local)
            || is_local_server_url(&rec.base_url);
        let title = preset
            .map(|p| p.name.to_owned())
            .unwrap_or_else(|| rec.id.clone());
        let note = preset
            .map(|p| p.note.to_owned())
            .unwrap_or_else(|| rec.host.clone());
        Self {
            original_id: Some(rec.id.clone()),
            title,
            note,
            is_local_server: is_local,
            provider_id: field_with_text(&rec.id, false),
            base_url: field_with_text(&rec.base_url, false),
            api_key: field_with_text(&rec.api_key, true),
            key_visible: false,
            protocol: rec
                .api
                .map(ProtocolChoice::from_wire_api)
                .unwrap_or(ProtocolChoice::Auto),
            models: rec.models.clone(),
            model_filter_mode: EditorModelFilter::All,
            models_expanded: false,
            cursor: Default::default(),
            model_filter: TextField::default(),
            manual_model: TextField::default(),
            set_default: rec.is_default_provider || sole_provider,
            fetching: false,
            testing: false,
            test_request_id: 0,
            test_feedback: None,
            enriched_count: 0,
            focused: if is_local {
                ConnectFormField::BaseUrl
            } else {
                ConnectFormField::ApiKey
            },
            error: None,
            model_settings: None,
            request: request::RequestFields::new(&rec.requests.provider),
            model_requests: rec.requests.models.clone(),
            model_context_limits: rec
                .model_context_limits
                .iter()
                .map(|(id, limit)| (id.clone(), Some(*limit)))
                .collect(),
            model_cache_retention: rec
                .model_cache_retention
                .iter()
                .map(|(id, value)| (id.clone(), Some(*value)))
                .collect(),
            model_settings_overrides: rec
                .models
                .iter()
                .map(|model| model.id.to_ascii_lowercase())
                .collect(),
        }
    }

    /// 由静态预设构建新建草稿（本机服务默认聚焦服务地址，云端厂商默认聚焦 API Key）。
    ///
    /// 参数:
    /// - `preset`: 目标预设规格
    ///
    /// 返回:
    /// - 初始化完成的 [`ProviderEditorState`]
    pub(crate) fn from_preset(preset: &'static ProviderPresetSpec) -> Self {
        let is_local = preset.kind == presets::ProviderKind::Local;
        let initial_key = if preset.no_key { "" } else { preset.env_hint };
        Self {
            original_id: None,
            title: preset.name.to_owned(),
            note: preset.note.to_owned(),
            is_local_server: is_local,
            provider_id: field_with_text(preset.id, false),
            base_url: field_with_text(preset.base_url, false),
            api_key: field_with_text(initial_key, true),
            key_visible: false,
            protocol: preset.protocol,
            model_filter_mode: EditorModelFilter::All,
            models_expanded: false,
            cursor: Default::default(),
            models: Vec::new(),
            model_filter: TextField::default(),
            manual_model: TextField::default(),
            set_default: true,
            fetching: false,
            testing: false,
            test_request_id: 0,
            test_feedback: None,
            enriched_count: 0,
            focused: if is_local {
                ConnectFormField::BaseUrl
            } else {
                ConnectFormField::ApiKey
            },
            error: None,
            model_settings: None,
            request: request::RequestFields::new(&Default::default()),
            model_requests: Default::default(),
            model_context_limits: std::collections::HashMap::new(),
            model_cache_retention: std::collections::HashMap::new(),
            model_settings_overrides: std::collections::HashSet::new(),
        }
    }

    /// 构建空白自定义兼容供应商新建草稿。
    pub(crate) fn new_custom() -> Self {
        Self {
            original_id: None,
            title: "自定义供应商".to_owned(),
            note: "支持任意 OpenAI / Responses / Anthropic / Gemini 兼容地址".to_owned(),
            is_local_server: false,
            provider_id: TextField::default(),
            base_url: TextField::default(),
            api_key: TextField::masked(),
            key_visible: false,
            protocol: ProtocolChoice::Auto,
            model_filter_mode: EditorModelFilter::All,
            models_expanded: false,
            cursor: Default::default(),
            models: Vec::new(),
            model_filter: TextField::default(),
            manual_model: TextField::default(),
            set_default: true,
            fetching: false,
            testing: false,
            test_request_id: 0,
            test_feedback: None,
            enriched_count: 0,
            focused: ConnectFormField::ProviderId,
            error: None,
            model_settings: None,
            request: request::RequestFields::new(&Default::default()),
            model_requests: Default::default(),
            model_context_limits: std::collections::HashMap::new(),
            model_cache_retention: std::collections::HashMap::new(),
            model_settings_overrides: std::collections::HashSet::new(),
        }
    }

    /// 根据预设页搜索词构建预填充自定义供应商草稿（若输入为 URL 则填入地址，否则填入供应商 ID）。
    ///
    /// 参数:
    /// - `raw_hint`: 用户在预设搜索框中输入的文本
    ///
    /// 返回:
    /// - 预填充后的 [`ProviderEditorState`]
    pub(crate) fn new_custom_with_hint(raw_hint: &str) -> Self {
        let mut ed = Self::new_custom();
        let trimmed = raw_hint.trim();
        if trimmed.is_empty() {
            return ed;
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            let norm = winc_agent::kernel::discovery::normalize_base_url(trimmed);
            let derived =
                winc_agent::kernel::discovery::match_score::derive_provider_id_from_url(&norm);
            ed.base_url = field_with_text(&norm, false);
            ed.provider_id = field_with_text(&derived, false);
            ed.is_local_server = is_local_server_url(&norm);
            ed.focused = if ed.is_local_server {
                ConnectFormField::BaseUrl
            } else {
                ConnectFormField::ApiKey
            };
        } else {
            let sanitized: String = trimmed
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let sanitized = sanitized.trim_matches('-');
            if !sanitized.is_empty() {
                ed.provider_id = field_with_text(sanitized, false);
                ed.focused = ConnectFormField::BaseUrl;
            }
        }
        ed
    }

    /// 构建按 Magpie 原厂分组与版本号排序后的编辑器模型展示结构。
    pub(crate) fn model_listing(&self) -> EditorModelListing {
        model_groups::build_editor_model_listing(
            &self.models,
            self.model_filter.text(),
            self.model_filter_mode,
            self.models_expanded,
        )
    }

    /// 将解析出的 `curl` 命令片段自动填入表单字段，并返回本次已填充字段名称列表。
    ///
    /// 参数:
    /// - `parsed`: 解析后的 [`smart_paste::ParsedCurlSnippet`]
    ///
    /// 返回:
    /// - 已自动填充的字段中文摘要列表
    pub(crate) fn apply_curl_snippet(
        &mut self,
        parsed: &smart_paste::ParsedCurlSnippet,
    ) -> Vec<&'static str> {
        let mut filled = Vec::new();
        // 1. 填充规范化后的接口地址并按需推导供应商 ID
        if !parsed.base_url.is_empty() {
            self.base_url = field_with_text(&parsed.base_url, false);
            self.is_local_server = is_local_server_url(&parsed.base_url);
            filled.push("接口地址");
            if self.provider_id.text().trim().is_empty() {
                let derived =
                    winc_agent::kernel::discovery::match_score::derive_provider_id_from_url(
                        &parsed.base_url,
                    );
                if !derived.is_empty() {
                    self.provider_id = field_with_text(&derived, false);
                }
            }
        }
        // 2. 自动设定识别到的线协议
        if let Some(proto) = parsed.protocol {
            self.protocol = proto;
            filled.push("协议");
        }
        // 3. 填入提取到的 API Key（保留当前明文/掩码显隐状态）
        if let Some(key) = parsed.api_key.as_deref() {
            self.api_key = field_with_text(key, !self.key_visible);
            filled.push("API Key");
        }
        // 4. 若请求体包含模型名，则自动加入并勾选
        if let Some(model_id) = parsed.model.as_deref() {
            if let Some(existing) = self
                .models
                .iter_mut()
                .find(|m| m.id.eq_ignore_ascii_case(model_id))
            {
                existing.selected = true;
            } else {
                self.models.push(DiscoveredModel {
                    id: model_id.to_owned(),
                    name: model_id.to_owned(),
                    context_window: 128_000,
                    max_tokens: 16_384,
                    selected: true,
                    ..Default::default()
                });
            }
            filled.push("模型");
        }
        self.error = None;
        self.clear_test_feedback();
        filled
    }

    /// 切换 API Key 输入框明文/掩码显示并完整保留内容与光标。
    pub(crate) fn toggle_key_visibility(&mut self) {
        let text = self.api_key.text().to_owned();
        self.key_visible = !self.key_visible;
        self.api_key = field_with_text(&text, !self.key_visible);
    }

    /// 返回当前芯片区可见模型在 `self.models` 中的有序下标列表（按原厂分组与版本号排序）。
    pub(crate) fn filtered_model_indices(&self) -> Vec<usize> {
        self.model_listing().visible_indices
    }

    /// 统计当前已勾选的模型数量。
    pub(crate) fn selected_model_count(&self) -> usize {
        self.models.iter().filter(|m| m.selected).count()
    }

    /// 批量设置当前匹配（含筛选过滤后、跨越折叠截断）模型列表的勾选状态，返回实际处理的模型数量。
    ///
    /// 参数:
    /// - `selected`: `true` 表示全选，`false` 表示全不选
    ///
    /// 返回:
    /// - 本次作用的匹配模型条目数
    pub(crate) fn set_visible_models_selected(&mut self, selected: bool) -> usize {
        let indices = self.model_listing().matched_indices;
        for &idx in &indices {
            if let Some(m) = self.models.get_mut(idx) {
                m.selected = selected;
            }
        }
        if selected && !indices.is_empty() {
            self.error = None;
        }
        indices.len()
    }

    /// 解析当前用于端到端连接测试的目标 `(model_id, wire_api, base_url)`：
    /// 1. 优先使用首个已勾选模型（继承其单模型协议与地址覆盖）；
    /// 2. 其次使用手动输入框中的首个模型 ID；
    /// 3. 最后回退至已探测列表的首项模型（方便用户探测后先测通再勾选）。
    ///
    /// 参数:
    /// - `norm_url`: 规范化后的供应商默认接口地址
    /// - `eff_pid`: 生效的供应商 ID
    ///
    /// 返回:
    /// - 可解析出模型 ID 时返回 `Some((model_id, api, base_url))`
    pub(crate) fn resolve_test_target(
        &self,
        norm_url: &str,
        eff_pid: &str,
    ) -> Option<(String, WireApi, String)> {
        let default_api = self.protocol.resolve(norm_url, eff_pid);
        // 1. 优先取首个已勾选模型
        if let Some(m) = self.models.iter().find(|m| m.selected) {
            let api = m.api.unwrap_or(default_api);
            let url = m
                .base_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(norm_url)
                .to_owned();
            return Some((m.id.clone(), api, url));
        }
        // 2. 其次取手填模型输入框首个有效 ID
        let manual_first = self
            .manual_model
            .text()
            .split([',', '，', ';', '\n'])
            .map(str::trim)
            .find(|s| !s.is_empty());
        if let Some(id) = manual_first {
            return Some((id.to_owned(), default_api, norm_url.to_owned()));
        }
        // 3. 最后回退至已探测列表的首项模型
        self.models.first().map(|m| {
            let api = m.api.unwrap_or(default_api);
            let url = m
                .base_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(norm_url)
                .to_owned();
            (m.id.clone(), api, url)
        })
    }

    /// 清除过期的连接测试结果并递增测试请求号以丢弃旧的在途回包。
    pub(crate) fn clear_test_feedback(&mut self) {
        self.testing = false;
        self.test_request_id = self.test_request_id.wrapping_add(1);
        self.test_feedback = None;
    }

    /// 解析 `manual_model` 中的逗号分隔模型 ID 并追加进 `self.models`（自动去重并勾选）。
    ///
    /// 返回:
    /// - 本次新增或重新勾选的模型 ID 列表
    pub(crate) fn absorb_manual_models(&mut self) -> Vec<String> {
        let raw = self.manual_model.text().trim().to_owned();
        if raw.is_empty() {
            return Vec::new();
        }
        let mut added = Vec::new();
        for token in raw.split([',', '，', ';', '\n']) {
            let id = token.trim();
            if id.is_empty() {
                continue;
            }
            if let Some(existing) = self
                .models
                .iter_mut()
                .find(|m| m.id.eq_ignore_ascii_case(id))
            {
                existing.selected = true;
            } else {
                self.models.push(DiscoveredModel {
                    id: id.to_owned(),
                    name: id.to_owned(),
                    context_window: 128_000,
                    max_tokens: 16_384,
                    selected: true,
                    ..Default::default()
                });
            }
            added.push(id.to_owned());
        }
        if !added.is_empty() {
            self.manual_model.set_text("");
            self.error = None;
        }
        added
    }
}

/// 统一接入中心（本地供应商页签）交互状态。
pub(crate) struct ConnectModalState {
    pub(crate) models_path: PathBuf,
    pub(crate) snapshot: LocalProvidersSnapshot,
    pub(crate) view: ProvidersView,
    pub(crate) search: TextField,
    pub(crate) cursor: navigation::ListCursor,
    editor_origin: ProvidersView,
    pub(crate) editor: Option<ProviderEditorState>,
    pub(crate) scroll: f32,
    pub(crate) request_id: u64,
    pub(crate) status_note: Option<(String, bool)>,
    /// 打开或重载快照时缓存的外部 ACP 后端数量（避免绘制帧每帧读取 `models.json` 与扫描 `$PATH`）
    pub(crate) acp_backend_count: usize,
}

impl ConnectModalState {
    /// 从给定 `models.json` 路径加载本地供应商快照并构造 Magpie 风格面板状态。
    ///
    /// 参数:
    /// - `models_path`: 共享 `models.json` 路径
    ///
    /// 返回:
    /// - 初始化完成的 [`ConnectModalState`]
    pub(crate) fn from_path(models_path: PathBuf) -> Self {
        let snapshot = load_local_providers_snapshot(Some(&models_path));
        let acp_backend_count =
            winc_agent::kernel::config_store::load_acp_config(Some(&models_path))
                .effective_backends()
                .len();
        Self {
            models_path,
            snapshot,
            view: ProvidersView::List,
            search: TextField::default(),
            cursor: Default::default(),
            editor_origin: ProvidersView::List,
            editor: None,
            scroll: 0.0,
            request_id: 0,
            status_note: None,
            acp_backend_count,
        }
    }

    /// 重新从 `self.models_path` 加载已配置本地供应商快照。
    pub(crate) fn reload_snapshot(&mut self) {
        self.snapshot = load_local_providers_snapshot(Some(&self.models_path));
        self.acp_backend_count =
            winc_agent::kernel::config_store::load_acp_config(Some(&self.models_path))
                .effective_backends()
                .len();
    }

    /// 返回打开当前编辑器前的来源视图，供顶部返回胶囊显示对应文案。
    pub(crate) fn editor_origin(&self) -> ProvidersView {
        self.editor_origin
    }

    /// 判断给定预设 ID 是否已存在于当前 `models.json` 已配置供应商中。
    pub(crate) fn is_preset_added(&self, preset_id: &str) -> bool {
        self.snapshot
            .providers
            .iter()
            .any(|p| p.id.eq_ignore_ascii_case(preset_id))
    }

    /// 返回当前视图下处于焦点的文本输入框。
    pub(crate) fn focused_field_mut(&mut self) -> Option<&mut TextField> {
        match self.view {
            ProvidersView::List | ProvidersView::AddPreset => Some(&mut self.search),
            ProvidersView::Editor => self
                .editor
                .as_mut()
                .map(ProviderEditorState::focused_field_mut),
        }
    }

    /// 判断屏幕坐标 `(x, y)` 是否落在本面板任一文本输入框内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        match self.view {
            ProvidersView::List | ProvidersView::AddPreset => self.search.view.area.contains(x, y),
            ProvidersView::Editor => self
                .editor
                .as_ref()
                .is_some_and(|ed| ed.contains_field_point(x, y)),
        }
    }
}

/// 创建填充初始文本并将光标置于末尾的单行输入框。
pub(crate) fn field_with_text(val: &str, masked: bool) -> TextField {
    let mut tf = if masked {
        TextField::masked()
    } else {
        TextField::default()
    };
    tf.set_text(val);
    tf.set_caret(val.len(), false);
    tf
}
