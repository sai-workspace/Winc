//! 【Winc Agent】【`/jev` System One 路由与权限审核 GUI 配置状态与热重载】
//! 专职负责加载、编辑、校验并持久化 `models.json` 中的 `jev` 配置段：
//! 1. 接入连接：自定义 Endpoint（留空走官方地址）、API Key（支持 `$TYPESAFE_API_KEY` 环境变量引用）、Model；
//! 2. 语义路由（Noul）：开关、概率阈值（`0.0..=1.0`）、单次最多工具/技能/记忆上限、超时秒数（`1..=60`）；
//! 3. 权限自动审核（Choice）：开关、最低概率（`0.5..=1.0`）、最低置信度（`0.5..=1.0`）、超时秒数（`1..=30`）；
//! 4. 校验通过后增量写入 `models.json` 并通过 `__reload_jev__` 原地热重载内置内核路由器与审核策略。

use std::path::PathBuf;

use winc_agent::kernel::config_store::{read_models_file, save_jev_config};
use winc_agent::kernel::jev::config::{
    JEV_DEFAULT_MODEL, JEV_OFFICIAL_ENDPOINT, JevAuditConfig, JevConfig, JevRoutingConfig,
};
use winc_agent::paths::kernel_models_path;

use super::modals::AgentModal;
use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// `/jev` 配置面板各可编辑文本字段枚举（对应 Tab 顺序与点击聚焦槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JevFormField {
    Endpoint,
    ApiKey,
    Model,
    RoutingThreshold,
    RoutingMaxTools,
    RoutingMaxSkills,
    RoutingMaxMemories,
    RoutingTimeout,
    AuditMinProb,
    AuditMinConf,
    AuditTimeout,
}

impl JevFormField {
    /// 按表单从上到下顺序排列的全部 11 个输入框字段。
    pub(crate) const ALL: [Self; 11] = [
        Self::Endpoint,
        Self::ApiKey,
        Self::Model,
        Self::RoutingThreshold,
        Self::RoutingMaxTools,
        Self::RoutingMaxSkills,
        Self::RoutingMaxMemories,
        Self::RoutingTimeout,
        Self::AuditMinProb,
        Self::AuditMinConf,
        Self::AuditTimeout,
    ];

    /// 从命中槽位索引转换回字段枚举。
    pub(crate) const fn from_slot(slot: u8) -> Self {
        match slot {
            1 => Self::ApiKey,
            2 => Self::Model,
            3 => Self::RoutingThreshold,
            4 => Self::RoutingMaxTools,
            5 => Self::RoutingMaxSkills,
            6 => Self::RoutingMaxMemories,
            7 => Self::RoutingTimeout,
            8 => Self::AuditMinProb,
            9 => Self::AuditMinConf,
            10 => Self::AuditTimeout,
            _ => Self::Endpoint,
        }
    }

    /// 转换为命中槽位索引。
    pub(crate) const fn slot(self) -> u8 {
        match self {
            Self::Endpoint => 0,
            Self::ApiKey => 1,
            Self::Model => 2,
            Self::RoutingThreshold => 3,
            Self::RoutingMaxTools => 4,
            Self::RoutingMaxSkills => 5,
            Self::RoutingMaxMemories => 6,
            Self::RoutingTimeout => 7,
            Self::AuditMinProb => 8,
            Self::AuditMinConf => 9,
            Self::AuditTimeout => 10,
        }
    }

    /// 返回按 `Tab` / `Shift+Tab` 切换后的下一个字段。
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

/// `/jev` 配置浮层交互状态。
pub(crate) struct JevModalState {
    pub(crate) endpoint: TextField,
    pub(crate) api_key: TextField,
    pub(crate) model: TextField,
    pub(crate) routing_enabled: bool,
    pub(crate) routing_threshold: TextField,
    pub(crate) routing_max_tools: TextField,
    pub(crate) routing_max_skills: TextField,
    pub(crate) routing_max_memories: TextField,
    pub(crate) routing_timeout: TextField,
    pub(crate) routing_context_chars: usize,
    pub(crate) audit_enabled: bool,
    pub(crate) audit_min_prob: TextField,
    pub(crate) audit_min_conf: TextField,
    pub(crate) audit_timeout: TextField,
    pub(crate) audit_policy: Option<String>,
    pub(crate) focused: JevFormField,
    pub(crate) scroll: f32,
    pub(crate) status_note: Option<(String, bool)>,
    pub(crate) models_path: PathBuf,
}

impl JevModalState {
    /// 基于给定 `JevConfig` 构建完整表单状态。
    pub(crate) fn from_config(cfg: &JevConfig, models_path: PathBuf) -> Self {
        let mut endpoint = TextField::default();
        if let Some(ep) = cfg.endpoint.as_deref() {
            endpoint.set_text(ep);
            endpoint.set_caret(ep.len(), false);
        }
        let mut api_key = TextField::masked();
        if let Some(key) = cfg.api_key.as_deref() {
            api_key.set_text(key);
            api_key.set_caret(key.len(), false);
        }
        let mut model = TextField::default();
        if let Some(m) = cfg.model.as_deref() {
            model.set_text(m);
            model.set_caret(m.len(), false);
        }

        Self {
            endpoint,
            api_key,
            model,
            routing_enabled: cfg.routing.enabled,
            routing_threshold: field_with_text(&format!("{:.2}", cfg.routing.threshold)),
            routing_max_tools: field_with_text(&cfg.routing.max_tools.to_string()),
            routing_max_skills: field_with_text(&cfg.routing.max_skills.to_string()),
            routing_max_memories: field_with_text(&cfg.routing.max_memories.to_string()),
            routing_timeout: field_with_text(&cfg.routing.timeout_seconds.to_string()),
            routing_context_chars: cfg.routing.context_chars,
            audit_enabled: cfg.audit.enabled,
            audit_min_prob: field_with_text(&format!("{:.2}", cfg.audit.minimum_probability)),
            audit_min_conf: field_with_text(&format!("{:.2}", cfg.audit.minimum_confidence)),
            audit_timeout: field_with_text(&cfg.audit.timeout_seconds.to_string()),
            audit_policy: cfg.audit.policy.clone(),
            focused: JevFormField::ApiKey,
            scroll: 0.0,
            status_note: None,
            models_path,
        }
    }

    /// 返回当前持有焦点的文本字段可变引用。
    pub(crate) fn focused_field_mut(&mut self) -> &mut TextField {
        match self.focused {
            JevFormField::Endpoint => &mut self.endpoint,
            JevFormField::ApiKey => &mut self.api_key,
            JevFormField::Model => &mut self.model,
            JevFormField::RoutingThreshold => &mut self.routing_threshold,
            JevFormField::RoutingMaxTools => &mut self.routing_max_tools,
            JevFormField::RoutingMaxSkills => &mut self.routing_max_skills,
            JevFormField::RoutingMaxMemories => &mut self.routing_max_memories,
            JevFormField::RoutingTimeout => &mut self.routing_timeout,
            JevFormField::AuditMinProb => &mut self.audit_min_prob,
            JevFormField::AuditMinConf => &mut self.audit_min_conf,
            JevFormField::AuditTimeout => &mut self.audit_timeout,
        }
    }

    /// 判断屏幕坐标 `(x, y)` 是否落在本表单任一输入框内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        [
            &self.endpoint,
            &self.api_key,
            &self.model,
            &self.routing_threshold,
            &self.routing_max_tools,
            &self.routing_max_skills,
            &self.routing_max_memories,
            &self.routing_timeout,
            &self.audit_min_prob,
            &self.audit_min_conf,
            &self.audit_timeout,
        ]
        .into_iter()
        .any(|f| f.view.area.contains(x, y))
    }

    /// 根据当前表单内容组装 `JevConfig` 并执行全字段解析与安全边界校验。
    ///
    /// 返回:
    /// - 全部字段合法时返回 `Ok(JevConfig)`，否则返回清晰中文校验错误说明
    pub(crate) fn build_validated_config(&self) -> Result<JevConfig, String> {
        let opt_str = |tf: &TextField| -> Option<String> {
            let s = tf.text().trim();
            (!s.is_empty()).then(|| s.to_owned())
        };
        let threshold: f64 = self
            .routing_threshold
            .text()
            .trim()
            .parse()
            .map_err(|_| "语义路由阈值必须为 0.00 ~ 1.00 之间的小数".to_owned())?;
        let max_tools: usize = self
            .routing_max_tools
            .text()
            .trim()
            .parse()
            .map_err(|_| "工具暴露上限必须为非负整数".to_owned())?;
        let max_skills: usize = self
            .routing_max_skills
            .text()
            .trim()
            .parse()
            .map_err(|_| "技能暴露上限必须为非负整数".to_owned())?;
        let max_memories: usize = self
            .routing_max_memories
            .text()
            .trim()
            .parse()
            .map_err(|_| "记忆暴露上限必须为非负整数".to_owned())?;
        let routing_timeout: u64 = self
            .routing_timeout
            .text()
            .trim()
            .parse()
            .map_err(|_| "路由超时必须为 1 ~ 60 之间的整数秒".to_owned())?;
        let min_prob: f64 = self
            .audit_min_prob
            .text()
            .trim()
            .parse()
            .map_err(|_| "审核最低概率必须为 0.50 ~ 1.00 之间的小数".to_owned())?;
        let min_conf: f64 = self
            .audit_min_conf
            .text()
            .trim()
            .parse()
            .map_err(|_| "审核最低置信度必须为 0.50 ~ 1.00 之间的小数".to_owned())?;
        let audit_timeout: u64 = self
            .audit_timeout
            .text()
            .trim()
            .parse()
            .map_err(|_| "审核超时必须为 1 ~ 30 之间的整数秒".to_owned())?;

        let cfg = JevConfig {
            endpoint: opt_str(&self.endpoint),
            api_key: opt_str(&self.api_key),
            model: opt_str(&self.model),
            routing: JevRoutingConfig {
                enabled: self.routing_enabled,
                threshold,
                max_tools,
                max_skills,
                max_memories,
                timeout_seconds: routing_timeout,
                context_chars: self.routing_context_chars,
            },
            audit: JevAuditConfig {
                enabled: self.audit_enabled,
                minimum_probability: min_prob,
                minimum_confidence: min_conf,
                timeout_seconds: audit_timeout,
                policy: self.audit_policy.clone(),
            },
        };
        cfg.validate().map_err(|e| e.to_string())?;
        Ok(cfg)
    }

    /// 生成脱敏后的实时连接预览状态（用于顶栏「密钥已就绪 / 未配置密钥」状态徽标）。
    pub(crate) fn preview_connection_ready(&self) -> (bool, String, String) {
        let probe = JevConfig {
            endpoint: (!self.endpoint.text().trim().is_empty())
                .then(|| self.endpoint.text().trim().to_owned()),
            api_key: (!self.api_key.text().trim().is_empty())
                .then(|| self.api_key.text().trim().to_owned()),
            model: (!self.model.text().trim().is_empty())
                .then(|| self.model.text().trim().to_owned()),
            ..JevConfig::default()
        };
        let info = probe.connection_info();
        (info.has_api_key, info.endpoint, info.model)
    }
}

/// 构造带初始内容且光标位于末尾的单行输入框。
fn field_with_text(val: &str) -> TextField {
    let mut tf = TextField::default();
    tf.set_text(val);
    tf.set_caret(val.len(), false);
    tf
}

/// 返回官方默认端点与模型常量，供视图占位文案使用。
pub(crate) const fn jev_defaults_hint() -> (&'static str, &'static str) {
    (JEV_OFFICIAL_ENDPOINT, JEV_DEFAULT_MODEL)
}

impl App {
    /// 打开 `/jev` System One 路由与权限审核配置面板（读取默认 `models.json`）。
    pub(crate) fn open_agent_jev_modal(&mut self) {
        let Some(models_path) = kernel_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        self.open_agent_jev_modal_with_path(models_path);
    }

    /// 使用指定 `models.json` 路径打开 `/jev` 配置面板（供常规入口与离线回归测试共用）。
    ///
    /// 参数:
    /// - `models_path`: 目标 `models.json` 配置文件路径
    pub(crate) fn open_agent_jev_modal_with_path(&mut self, models_path: PathBuf) {
        let cfg = read_models_file(&models_path)
            .and_then(|d| d.jev)
            .unwrap_or_default();
        self.agent.modal = Some(AgentModal::Jev(JevModalState::from_config(
            &cfg,
            models_path,
        )));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 切换 `/jev` 面板中的语义路由总开关。
    pub(crate) fn jev_modal_toggle_routing(&mut self) {
        if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
            st.routing_enabled = !st.routing_enabled;
            st.status_note = None;
            self.request_redraw();
        }
    }

    /// 切换 `/jev` 面板中的权限自动审核总开关。
    pub(crate) fn jev_modal_toggle_audit(&mut self) {
        if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
            st.audit_enabled = !st.audit_enabled;
            st.status_note = None;
            self.request_redraw();
        }
    }

    /// 将 `/jev` 面板全部表单字段恢复为内置默认参数（保留现有状态提示，点击保存后写入磁盘）。
    pub(crate) fn jev_modal_reset_defaults(&mut self) {
        if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
            let path = st.models_path.clone();
            let mut reset = JevModalState::from_config(&JevConfig::default(), path);
            reset.status_note = Some(("已还原为默认参数，点击「保存并热重载」后生效".to_owned(), false));
            *st = reset;
            self.request_redraw();
        }
    }

    /// 校验并持久化 `/jev` 面板配置至 `models.json`，随后原地热重载内置内核路由器与审核策略。
    pub(crate) fn save_agent_jev_modal(&mut self) {
        let result = match &self.agent.modal {
            Some(AgentModal::Jev(st)) => match st.build_validated_config() {
                Ok(cfg) => Ok((st.models_path.clone(), cfg)),
                Err(err) => Err(err),
            },
            _ => return,
        };
        match result {
            Ok((path, cfg)) => match save_jev_config(&path, &cfg) {
                Ok(()) => {
                    self.notify_kernel_reload("__reload_jev__");
                    let msg = format!(
                        "已保存 Jev 配置并热重载（路由：{} · 审核：{}）",
                        if cfg.routing.enabled { "开" } else { "关" },
                        if cfg.audit.enabled { "开" } else { "关" }
                    );
                    if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), false));
                    }
                    self.agent.push_toast(msg, false);
                }
                Err(err) => {
                    let msg = format!("写入 Jev 配置失败：{err}");
                    if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), true));
                    }
                    self.agent.push_toast(msg, true);
                }
            },
            Err(err) => {
                if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
                    st.status_note = Some((err.clone(), true));
                }
                self.agent.push_toast(err, true);
            }
        }
        self.request_redraw();
    }

    /// 处理 `/jev` 配置面板内的全部点击事件。
    pub(crate) fn handle_agent_jev_hit(&mut self, hit: super::AgentHit, x: f32, y: f32) {
        match hit {
            super::AgentHit::JevField(slot) => {
                if let Some(AgentModal::Jev(st)) = &mut self.agent.modal {
                    st.focused = JevFormField::from_slot(slot);
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            super::AgentHit::JevToggleRouting => self.jev_modal_toggle_routing(),
            super::AgentHit::JevToggleAudit => self.jev_modal_toggle_audit(),
            super::AgentHit::JevSave => self.save_agent_jev_modal(),
            super::AgentHit::JevResetDefaults => self.jev_modal_reset_defaults(),
            _ => {}
        }
    }
}
