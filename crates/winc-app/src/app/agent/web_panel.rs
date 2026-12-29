//! 【Winc Agent】【/web 网络搜索多供应商配置状态与热重载】
//! 专职负责读取、编辑、校验并持久化共享 agent.json -> web 配置段：
//! 1. 默认搜索/抓取供应商与回退链、回退直连开关、全局超时；
//! 2. `DeepSeek` 与 `Keenable` 的 API Key、接口地址；
//! 3. Keenable 专属 mode / snippetMaxLength / moderation / disableCards / appTitle / fetchMaxAgeHours；
//! 4. 校验通过后增量写入共享配置组并下发 `__reload_web__` 原地热重载内置内核。

use std::path::PathBuf;

use winc_agent::kernel::config_store::{load_web_config, save_web_config};
use winc_agent::kernel::tools::web::config::{
    DEEPSEEK_PROVIDER_ID, DEFAULT_WEB_TIMEOUT_SECS, KEENABLE_PROVIDER_ID, MAX_WEB_TIMEOUT_SECS,
    MIN_WEB_TIMEOUT_SECS, WebConfig, WebProviderEntry,
};
use serde_json::{Value, json};

use super::modals::AgentModal;
use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// /web 弹窗内的交互点击动作枚举（复用单一 `AgentHit::Web` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebHit {
    /// 选择默认搜索供应商（选项列表下标）。
    SelectSearch(u8),
    /// 选择默认抓取供应商（选项列表下标）。
    SelectFetch(u8),
    /// 选择 Keenable 搜索模式（0=pro 1=realtime）。
    SelectMode(u8),
    /// 选择 Keenable 内容过滤级别（0=关闭 1=moderate 2=strict）。
    SelectModeration(u8),
    /// 切换抓取失败回退内置 `direct_http` 开关。
    ToggleDirectFallback,
    /// 切换 Keenable 禁用卡片开关。
    ToggleDisableCards,
    /// 点击聚焦指定文本输入字段（槽位编号）。
    Field(u8),
    /// 恢复全部字段为默认值。
    ResetDefaults,
    /// 校验并持久化到 models.json 后热重载。
    Save,
    /// 关闭弹窗（丢弃未保存草稿）。
    Cancel,
}

/// /web 弹窗内可编辑的单行文本字段枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebFormField {
    FallbackSearch,
    FallbackFetch,
    TimeoutSecs,
    DeepseekApiKey,
    DeepseekBaseUrl,
    KeenableApiKey,
    KeenableBaseUrl,
    KeenableSnippetMaxLength,
    KeenableAppTitle,
    KeenableFetchMaxAgeHours,
}

impl WebFormField {
    /// 按 Tab 顺序排列的全部可编辑文本字段。
    pub(crate) const ALL: [Self; 10] = [
        Self::FallbackSearch,
        Self::FallbackFetch,
        Self::TimeoutSecs,
        Self::DeepseekApiKey,
        Self::DeepseekBaseUrl,
        Self::KeenableApiKey,
        Self::KeenableBaseUrl,
        Self::KeenableSnippetMaxLength,
        Self::KeenableAppTitle,
        Self::KeenableFetchMaxAgeHours,
    ];

    /// 转换为点击命中槽位编号。
    pub(crate) const fn slot(self) -> u8 {
        match self {
            Self::FallbackSearch => 0,
            Self::FallbackFetch => 1,
            Self::TimeoutSecs => 2,
            Self::DeepseekApiKey => 3,
            Self::DeepseekBaseUrl => 4,
            Self::KeenableApiKey => 5,
            Self::KeenableBaseUrl => 6,
            Self::KeenableSnippetMaxLength => 7,
            Self::KeenableAppTitle => 8,
            Self::KeenableFetchMaxAgeHours => 9,
        }
    }

    /// 从点击命中槽位编号恢复字段枚举。
    pub(crate) const fn from_slot(slot: u8) -> Self {
        match slot {
            1 => Self::FallbackFetch,
            2 => Self::TimeoutSecs,
            3 => Self::DeepseekApiKey,
            4 => Self::DeepseekBaseUrl,
            5 => Self::KeenableApiKey,
            6 => Self::KeenableBaseUrl,
            7 => Self::KeenableSnippetMaxLength,
            8 => Self::KeenableAppTitle,
            9 => Self::KeenableFetchMaxAgeHours,
            _ => Self::FallbackSearch,
        }
    }

    /// 返回按 Tab / Shift+Tab 切换后的下一个字段。
    pub(crate) const fn step(self, backward: bool) -> Self {
        let idx = self.slot() as usize;
        let len = Self::ALL.len();
        let next = if backward {
            (idx + len - 1) % len
        } else {
            (idx + 1) % len
        };
        Self::ALL[next]
    }
}

/// /web 桌面端网络搜索配置弹窗状态。
pub(crate) struct WebModalState {
    /// 用于定位共享配置的 models.json 路径。
    pub(crate) models_path: PathBuf,
    /// 从磁盘加载的原始 WebConfig（保存时保留未在表单展示的字段）。
    base_config: WebConfig,
    /// 搜索供应商可选项（内置 + 已配置自定义 ID）。
    pub(crate) search_options: Vec<String>,
    /// 抓取供应商可选项（含 `direct_http`）。
    pub(crate) fetch_options: Vec<String>,
    /// 当前草稿选中的默认搜索供应商。
    pub(crate) search_provider: String,
    /// 当前草稿选中的默认抓取供应商。
    pub(crate) fetch_provider: String,
    pub(crate) fallback_search: TextField,
    pub(crate) fallback_fetch: TextField,
    pub(crate) fallback_to_direct_fetch: bool,
    pub(crate) timeout: TextField,
    pub(crate) deepseek_api_key: TextField,
    pub(crate) deepseek_base_url: TextField,
    pub(crate) keenable_api_key: TextField,
    pub(crate) keenable_base_url: TextField,
    /// Keenable 搜索模式：0=pro（默认），1=realtime。
    pub(crate) keenable_mode: u8,
    /// Keenable 内容过滤：0=关闭，1=moderate，2=strict。
    pub(crate) keenable_moderation: u8,
    pub(crate) keenable_snippet_len: TextField,
    pub(crate) keenable_disable_cards: bool,
    pub(crate) keenable_app_title: TextField,
    pub(crate) keenable_fetch_max_age: TextField,
    /// 当前键盘焦点所在的文本字段。
    pub(crate) focused: WebFormField,
    /// 内容区滚动偏移（像素）。
    pub(crate) scroll: f32,
    /// 底部校验或保存状态反馈（true 表示错误）。
    pub(crate) status_note: Option<(String, bool)>,
}

impl WebModalState {
    /// 从给定共享 models.json 加载当前 `WebConfig` 并初始化弹窗草稿。
    ///
    /// 参数:
    /// - `models_path`: 共享 models.json 文件路径
    ///
    /// 返回:
    /// - 初始化完成的 `WebModalState`
    pub(crate) fn load(models_path: PathBuf) -> Self {
        let cfg = load_web_config(Some(&models_path));
        Self::from_config(models_path, cfg)
    }

    /// 使用给定 `WebConfig` 构造弹窗草稿状态（供从磁盘加载与恢复默认共用）。
    ///
    /// 参数:
    /// - `models_path`: 共享 models.json 文件路径
    /// - cfg: 作为草稿基准的 `WebConfig`
    fn from_config(models_path: PathBuf, cfg: WebConfig) -> Self {
        let search_options = cfg.available_search_providers();
        let fetch_options = cfg.available_fetch_providers();
        let ds = cfg.provider_entry(DEEPSEEK_PROVIDER_ID);
        let kn = cfg.provider_entry(KEENABLE_PROVIDER_ID);
        let mut st = Self {
            models_path,
            search_provider: cfg.search_provider.clone(),
            fetch_provider: cfg.fetch_provider.clone(),
            search_options,
            fetch_options,
            fallback_search: text_field(&cfg.fallback_search_providers.join(",")),
            fallback_fetch: text_field(&cfg.fallback_fetch_providers.join(",")),
            fallback_to_direct_fetch: cfg.fallback_to_direct_fetch,
            timeout: text_field(&cfg.timeout_secs.to_string()),
            deepseek_api_key: text_field(ds.api_key.as_deref().unwrap_or("")),
            deepseek_base_url: text_field(ds.base_url.as_deref().unwrap_or("")),
            keenable_api_key: text_field(kn.api_key.as_deref().unwrap_or("")),
            keenable_base_url: text_field(kn.base_url.as_deref().unwrap_or("")),
            keenable_mode: if extra_str(&kn, "mode").as_deref() == Some("realtime") {
                1
            } else {
                0
            },
            keenable_moderation: match extra_str(&kn, "moderation").as_deref() {
                Some("moderate") => 1,
                Some("strict") => 2,
                _ => 0,
            },
            keenable_snippet_len: text_field(
                &extra_u64(&kn, "snippetMaxLength")
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            keenable_disable_cards: extra_bool(&kn, "disableCards").unwrap_or(false),
            keenable_app_title: text_field(&extra_str(&kn, "appTitle").unwrap_or_default()),
            keenable_fetch_max_age: text_field(
                &extra_f64(&kn, "fetchMaxAgeHours")
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            ),
            focused: WebFormField::KeenableApiKey,
            scroll: 0.0,
            status_note: None,
            base_config: cfg,
        };
        // 1. 确保当前默认搜索/抓取供应商在可选列表中，避免首次配置时无法高亮
        if !st.search_options.iter().any(|id| id == &st.search_provider) {
            st.search_options.push(st.search_provider.clone());
        }
        if !st.fetch_options.iter().any(|id| id == &st.fetch_provider) {
            st.fetch_options.push(st.fetch_provider.clone());
        }
        st
    }

    /// 返回当前持有焦点的文本输入框可变引用。
    pub(crate) fn focused_field_mut(&mut self) -> &mut TextField {
        match self.focused {
            WebFormField::FallbackSearch => &mut self.fallback_search,
            WebFormField::FallbackFetch => &mut self.fallback_fetch,
            WebFormField::TimeoutSecs => &mut self.timeout,
            WebFormField::DeepseekApiKey => &mut self.deepseek_api_key,
            WebFormField::DeepseekBaseUrl => &mut self.deepseek_base_url,
            WebFormField::KeenableApiKey => &mut self.keenable_api_key,
            WebFormField::KeenableBaseUrl => &mut self.keenable_base_url,
            WebFormField::KeenableSnippetMaxLength => &mut self.keenable_snippet_len,
            WebFormField::KeenableAppTitle => &mut self.keenable_app_title,
            WebFormField::KeenableFetchMaxAgeHours => &mut self.keenable_fetch_max_age,
        }
    }

    /// 判断屏幕坐标 (x, y) 是否落在本弹窗任一输入框矩形内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        [
            &self.fallback_search,
            &self.fallback_fetch,
            &self.timeout,
            &self.deepseek_api_key,
            &self.deepseek_base_url,
            &self.keenable_api_key,
            &self.keenable_base_url,
            &self.keenable_snippet_len,
            &self.keenable_app_title,
            &self.keenable_fetch_max_age,
        ]
        .iter()
        .any(|f| f.view.area.contains(x, y))
    }

    /// 聚焦指定文本字段并把光标移到末尾。
    pub(crate) fn focus_field(&mut self, field: WebFormField) {
        self.focused = field;
        let ends = self.focused_field_mut().text().len();
        self.focused_field_mut().set_caret(ends, false);
        self.status_note = None;
    }

    /// 将当前弹窗草稿恢复为默认 Web 配置（仅修改草稿，不立即写盘）。
    pub(crate) fn reset_to_defaults(&mut self) {
        let keep_path = self.models_path.clone();
        *self = Self::from_config(keep_path, WebConfig::default());
        self.status_note = Some(("已还原默认 Web 搜索配置，点击「保存并热重载」后生效".to_owned(), false));
    }

    /// 校验当前表单草稿并构造规范化后的 `WebConfig`。
    ///
    /// 返回:
    /// - 合法时返回 `WebConfig`，非法时返回中文校验错误
    pub(crate) fn build_validated_config(&self) -> Result<WebConfig, String> {
        let mut cfg = self.base_config.clone();
        let search = self.search_provider.trim();
        if search.is_empty() {
            return Err("默认搜索供应商不能为空".into());
        }
        let fetch = self.fetch_provider.trim();
        if fetch.is_empty() {
            return Err("默认抓取供应商不能为空".into());
        }
        cfg.search_provider = search.to_string();
        cfg.fetch_provider = fetch.to_string();
        cfg.fallback_search_providers = parse_id_list(self.fallback_search.text());
        cfg.fallback_fetch_providers = parse_id_list(self.fallback_fetch.text());
        cfg.fallback_to_direct_fetch = self.fallback_to_direct_fetch;

        // 1. 解析全局超时秒数
        let raw_timeout = self.timeout.text().trim();
        let timeout_val = if raw_timeout.is_empty() {
            DEFAULT_WEB_TIMEOUT_SECS
        } else {
            raw_timeout
                .parse::<u64>()
                .map_err(|_| "全局超时请输入整数秒（3..=120）".to_string())?
        };
        if timeout_val != 0
            && !(MIN_WEB_TIMEOUT_SECS..=MAX_WEB_TIMEOUT_SECS).contains(&timeout_val)
        {
            return Err(format!(
                "全局超时需在 {MIN_WEB_TIMEOUT_SECS}..={MAX_WEB_TIMEOUT_SECS} 秒范围内"
            ));
        }
        cfg.timeout_secs = timeout_val;

        // 2. 更新 DeepSeek 连接字段
        apply_provider_text(
            &mut cfg,
            DEEPSEEK_PROVIDER_ID,
            self.deepseek_api_key.text(),
            self.deepseek_base_url.text(),
        )?;

        // 3. 更新 Keenable 连接字段与扩展参数
        apply_provider_text(
            &mut cfg,
            KEENABLE_PROVIDER_ID,
            self.keenable_api_key.text(),
            self.keenable_base_url.text(),
        )?;
        update_entry(&mut cfg, KEENABLE_PROVIDER_ID, |entry| {
            match self.keenable_mode {
                1 => {
                    entry.extra.insert("mode".into(), json!("realtime"));
                }
                _ => {
                    entry.extra.remove("mode");
                }
            }
            match self.keenable_moderation {
                1 => {
                    entry.extra.insert("moderation".into(), json!("moderate"));
                }
                2 => {
                    entry.extra.insert("moderation".into(), json!("strict"));
                }
                _ => {
                    entry.extra.remove("moderation");
                }
            }
            let snippet_raw = self.keenable_snippet_len.text().trim();
            if snippet_raw.is_empty() {
                entry.extra.remove("snippetMaxLength");
            } else if let Ok(len) = snippet_raw.parse::<u64>()
                && (180..=10_000).contains(&len)
            {
                entry.extra.insert("snippetMaxLength".into(), json!(len));
            }
            if self.keenable_disable_cards {
                entry.extra.insert("disableCards".into(), json!(true));
            } else {
                entry.extra.remove("disableCards");
            }
            let title = self.keenable_app_title.text().trim();
            if title.is_empty() {
                entry.extra.remove("appTitle");
            } else {
                entry.extra.insert("appTitle".into(), json!(title));
            }
            let age_raw = self.keenable_fetch_max_age.text().trim();
            if age_raw.is_empty() || age_raw == "0" {
                entry.extra.remove("fetchMaxAgeHours");
            } else if let Ok(age) = age_raw.parse::<f64>()
                && age > 0.0
                && age.is_finite()
            {
                entry.extra.insert("fetchMaxAgeHours".into(), json!(age));
            }
        });
        // 4. 额外校验 Keenable 数值字段，避免非法输入被静默忽略
        let snippet_raw = self.keenable_snippet_len.text().trim();
        if !snippet_raw.is_empty() {
            let len = snippet_raw
                .parse::<u64>()
                .map_err(|_| "Keenable 摘要上限请输入 180..=10000 的整数".to_string())?;
            if !(180..=10_000).contains(&len) {
                return Err("Keenable 摘要上限需在 180..=10000 字符范围内".into());
            }
        }
        let age_raw = self.keenable_fetch_max_age.text().trim();
        if !age_raw.is_empty() && age_raw != "0" {
            let age = age_raw
                .parse::<f64>()
                .map_err(|_| "Keenable 抓取缓存时限请输入正数小时".to_string())?;
            if age <= 0.0 || !age.is_finite() {
                return Err("Keenable 抓取缓存时限必须为正数".into());
            }
        }
        cfg.validate()?;
        Ok(cfg)
    }
}

fn text_field(value: &str) -> TextField {
    let mut tf = TextField::default();
    tf.set_text(value);
    tf.set_caret(value.len(), false);
    tf
}

fn apply_provider_text(
    cfg: &mut WebConfig,
    id: &str,
    api_key_raw: &str,
    base_url_raw: &str,
) -> Result<(), String> {
    let base_url = base_url_raw.trim();
    if !base_url.is_empty()
        && !base_url.starts_with("http://")
        && !base_url.starts_with("https://")
    {
        return Err("接口地址必须以 http:// 或 https:// 开头，留空恢复默认".into());
    }
    let key = api_key_raw.trim();
    let key_val = (!key.is_empty()).then(|| key.to_string());
    let url_val = (!base_url.is_empty()).then(|| base_url.trim_end_matches('/').to_string());
    update_entry(cfg, id, |entry| {
        entry.api_key = key_val;
        entry.base_url = url_val;
    });
    Ok(())
}

fn update_entry(cfg: &mut WebConfig, id: &str, f: impl FnOnce(&mut WebProviderEntry)) {
    let mut entry = cfg.provider_entry(id);
    f(&mut entry);
    cfg.set_provider_entry(id, entry);
}

fn parse_id_list(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in text.split([',', '，', ' ', '\n', '\t']) {
        let clean = part.trim();
        if !clean.is_empty() && !out.iter().any(|existing| existing == clean) {
            out.push(clean.to_string());
        }
    }
    out
}

fn extra_str(entry: &WebProviderEntry, key: &str) -> Option<String> {
    entry.extra.get(key).and_then(|v| v.as_str()).map(ToOwned::to_owned)
}

fn extra_u64(entry: &WebProviderEntry, key: &str) -> Option<u64> {
    entry.extra.get(key).and_then(Value::as_u64)
}

fn extra_f64(entry: &WebProviderEntry, key: &str) -> Option<f64> {
    entry.extra.get(key).and_then(Value::as_f64)
}

fn extra_bool(entry: &WebProviderEntry, key: &str) -> Option<bool> {
    entry.extra.get(key).and_then(Value::as_bool)
}

impl App {
    /// 处理 /web（与 /websearch 别名）斜杠命令：
    /// - 无参或 ui/config 打开图形配置弹窗；
    /// - status 输出当前默认搜索/抓取与密钥状态；
    /// - provider/fetch <id> 快捷切换并落盘热重载。
    pub(crate) fn handle_agent_web_command(&mut self, rest: &str) {
        let trimmed = rest.trim();
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.is_empty() || matches!(lower.as_str(), "ui" | "config" | "panel") {
            self.open_agent_web_modal();
            return;
        }
        let Some(path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        let mut cfg = load_web_config(Some(&path));
        if lower == "status" {
            let key_state = if cfg.search_provider == KEENABLE_PROVIDER_ID
                && cfg.provider_entry(KEENABLE_PROVIDER_ID).api_key.is_none()
            {
                "免密/环境变量"
            } else {
                "已配置/回退环境变量"
            };
            self.agent.transcript.push_notice(
                format!(
                    "网络搜索：{}（{key_state}）· 抓取：{} · 回退链：[{}] · 直连兜底：{} · 超时：{}s",
                    cfg.search_provider,
                    cfg.fetch_provider,
                    cfg.fallback_search_providers.join(", "),
                    cfg.fallback_to_direct_fetch,
                    cfg.effective_timeout_secs()
                ),
                false,
            );
            self.request_redraw();
            return;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let sub = parts.next().unwrap_or("").to_ascii_lowercase();
        let id = parts.next().unwrap_or("").trim();
        if matches!(sub.as_str(), "provider" | "search" | "fetch") {
            if id.is_empty() {
                self.agent
                    .push_toast("用法：/web provider <id> 或 /web fetch <id>", true);
                return;
            }
            let valid = if sub == "fetch" {
                cfg.available_fetch_providers().iter().any(|p| p == id)
            } else {
                cfg.available_search_providers().iter().any(|p| p == id)
            };
            if !valid {
                self.agent.push_toast(format!("未知供应商：{id}"), true);
                return;
            }
            if sub == "fetch" {
                cfg.fetch_provider = id.to_string();
            } else {
                cfg.search_provider = id.to_string();
            }
            match save_web_config(&path, &cfg) {
                Ok(saved) => {
                    self.notify_kernel_reload("__reload_web__");
                    self.agent.push_toast(
                        format!(
                            "默认{}供应商已设为 {}（已落盘并热重载）",
                            if sub == "fetch" { "抓取" } else { "搜索" },
                            if sub == "fetch" { saved.fetch_provider } else { saved.search_provider }
                        ),
                        false,
                    );
                }
                Err(err) => self.agent.push_toast(format!("保存 Web 配置失败：{err}"), true),
            }
        } else {
            self.agent
                .push_toast("用法：/web [ui|status|provider <id>|fetch <id>]", true);
        }
        self.request_redraw();
    }

    /// 打开 /web 桌面端配置弹窗（读取默认 models.json）。
    pub(crate) fn open_agent_web_modal(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        self.open_agent_web_modal_with_path(models_path);
    }

    /// 使用指定 models.json 路径打开 /web 配置弹窗（供入口与快照测试共用）。
    ///
    /// 参数:
    /// - `models_path`: 目标 models.json 配置文件路径
    pub(crate) fn open_agent_web_modal_with_path(&mut self, models_path: PathBuf) {
        let st = WebModalState::load(models_path);
        self.agent.modal = Some(AgentModal::Web(st));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 校验并持久化当前 /web 弹窗配置至 models.json，随后原地热重载内置内核。
    pub(crate) fn save_agent_web_modal(&mut self) {
        let prepared = match &self.agent.modal {
            Some(AgentModal::Web(st)) => match st.build_validated_config() {
                Ok(cfg) => Ok((st.models_path.clone(), cfg)),
                Err(err) => Err(err),
            },
            _ => return,
        };
        match prepared {
            Ok((path, cfg)) => match save_web_config(&path, &cfg) {
                Ok(saved) => {
                    self.notify_kernel_reload("__reload_web__");
                    let msg = format!(
                        "已保存 Web 搜索配置并热重载（搜索 {} · 抓取 {}）",
                        saved.search_provider, saved.fetch_provider
                    );
                    if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), false));
                    }
                    self.agent.push_toast(msg, false);
                }
                Err(err) => {
                    let msg = format!("写入 Web 搜索配置失败：{err}");
                    if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), true));
                    }
                    self.agent.push_toast(msg, true);
                }
            },
            Err(err) => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                    st.status_note = Some((err.clone(), true));
                }
                self.agent.push_toast(err, true);
            }
        }
        self.request_redraw();
    }

    /// 处理 /web 弹窗内的全部点击动作。
    ///
    /// 参数:
    /// - action: 命中的弹窗控件动作
    /// - x: 点击窗口横坐标
    /// - y: 点击窗口纵坐标
    pub(crate) fn handle_agent_web_hit(&mut self, action: WebHit, x: f32, y: f32) {
        match action {
            WebHit::SelectSearch(idx) => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal
                    && let Some(id) = st.search_options.get(usize::from(idx)).cloned()
                {
                    st.search_provider = id;
                    st.status_note = None;
                }
                self.request_redraw();
            }
            WebHit::SelectFetch(idx) => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal
                    && let Some(id) = st.fetch_options.get(usize::from(idx)).cloned()
                {
                    st.fetch_provider = id;
                    st.status_note = None;
                }
                self.request_redraw();
            }
            WebHit::SelectMode(idx) => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                    st.keenable_mode = u8::from(idx != 0);
                    st.status_note = None;
                }
                self.request_redraw();
            }
            WebHit::SelectModeration(idx) => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                    st.keenable_moderation = idx.min(2);
                    st.status_note = None;
                }
                self.request_redraw();
            }
            WebHit::ToggleDirectFallback => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                    st.fallback_to_direct_fetch = !st.fallback_to_direct_fetch;
                    st.status_note = None;
                }
                self.request_redraw();
            }
            WebHit::ToggleDisableCards => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                    st.keenable_disable_cards = !st.keenable_disable_cards;
                    st.status_note = None;
                }
                self.request_redraw();
            }
            WebHit::Field(slot) => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                    st.focus_field(WebFormField::from_slot(slot));
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            WebHit::ResetDefaults => {
                if let Some(AgentModal::Web(st)) = &mut self.agent.modal {
                    st.reset_to_defaults();
                }
                self.request_redraw();
            }
            WebHit::Save => self.save_agent_web_modal(),
            WebHit::Cancel => {
                let _ = self.close_agent_modal();
            }
        }
    }
}
