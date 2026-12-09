//! 【Winc Agent】【`/codemode` 持久 JS 沙箱配置状态与热重载】
//! 专职负责读取、编辑、校验并持久化共享 `models.json -> tools` 中的 Code Mode 暴露策略：
//! 1. 顶层工具暴露模式（`Direct` / `CodeMode` / `CodeModeOnly`）；
//! 2. 非核心工具延迟暴露开关（`deferNonCore`）；
//! 3. `exec` 默认 yield 等待时长（`defaultExecYieldTimeMs`，范围 `500..=300000` ms）；
//! 4. 校验通过后增量写入 `models.json`，同步更新内存缓存并下发 `__reload_tools__` 原地热重载。

use std::path::PathBuf;

use winc_agent::kernel::config_store::{load_tool_policy, save_tool_policy};
use winc_agent::kernel::tools::exposure::{
    DEFAULT_CODE_MODE_YIELD_MS, MAX_CODE_MODE_YIELD_MS, MIN_CODE_MODE_YIELD_MS, ToolMode,
    ToolPolicyConfig,
};

use super::modals::AgentModal;
use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// `/codemode` 弹窗内的交互点击动作枚举（复用单一 `AgentHit::CodeMode` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeModeHit {
    /// 选择顶层工具暴露模式（`0=Direct`, `1=CodeMode`, `2=CodeModeOnly`）。
    SelectMode(u8),
    /// 切换非核心工具延迟暴露开关。
    ToggleDeferNonCore,
    /// 点击聚焦 `defaultExecYieldTimeMs` 数值输入框。
    YieldField,
    /// 快捷填入预设 yield 毫秒值（如 `5000` / `10000` / `30000` / `60000`）。
    PresetYield(u64),
    /// 恢复全部字段为默认值。
    ResetDefaults,
    /// 校验并持久化配置至 `models.json` 后原地热重载。
    Save,
    /// 关闭弹窗（放弃未保存草稿）。
    Cancel,
}

/// `/codemode` 桌面端配置弹窗状态。
pub(crate) struct CodeModeModalState {
    /// 目标共享 `models.json` 文件路径。
    pub(crate) models_path: PathBuf,
    /// 从磁盘加载的原始 `ToolPolicyConfig`（保存时保留其余字段不被覆盖）。
    base_config: ToolPolicyConfig,
    /// 当前草稿选中的工具暴露模式。
    pub(crate) mode: ToolMode,
    /// 当前草稿的非核心工具延迟暴露开关。
    pub(crate) defer_non_core: bool,
    /// 当前草稿的默认 `exec` yield 等待时长输入框（毫秒）。
    pub(crate) yield_ms: TextField,
    /// 当前键盘焦点是否落在数值输入框上。
    pub(crate) yield_focused: bool,
    /// 底部校验或保存状态反馈（`bool` 为 `true` 表示错误）。
    pub(crate) status_note: Option<(String, bool)>,
}

impl CodeModeModalState {
    /// 从给定共享 `models.json` 加载当前 Code Mode 配置并初始化弹窗草稿。
    ///
    /// 参数:
    /// - `models_path`: 共享 `models.json` 文件路径
    ///
    /// 返回:
    /// - 初始化完成的 [`CodeModeModalState`]
    pub(crate) fn load(models_path: PathBuf) -> Self {
        let cfg = load_tool_policy(Some(&models_path));
        let yield_text = cfg.effective_exec_yield_time_ms().to_string();
        let mut yield_ms = TextField::default();
        yield_ms.set_text(&yield_text);
        yield_ms.set_caret(yield_text.len(), false);
        Self {
            models_path,
            mode: cfg.mode,
            defer_non_core: cfg.defer_non_core,
            base_config: cfg,
            yield_ms,
            yield_focused: false,
            status_note: None,
        }
    }

    /// 判断屏幕坐标 `(x, y)` 是否落在数值输入框矩形内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        self.yield_ms.view.area.contains(x, y)
    }

    /// 将当前弹窗草稿恢复为默认配置（不立即落盘，等待用户点击保存）。
    pub(crate) fn reset_to_defaults(&mut self) {
        self.mode = ToolMode::Direct;
        self.defer_non_core = false;
        let default_str = DEFAULT_CODE_MODE_YIELD_MS.to_string();
        self.yield_ms.set_text(&default_str);
        self.yield_ms.set_caret(default_str.len(), false);
        self.status_note = Some((
            "已还原默认 Code Mode 配置，点击「保存并热重载」后生效".to_owned(),
            false,
        ));
    }

    /// 校验当前表单草稿并构造规范化后的 [`ToolPolicyConfig`]。
    ///
    /// 返回:
    /// - 合法时返回规范化后的 [`ToolPolicyConfig`]，非法时返回中文校验错误
    pub(crate) fn build_validated_config(&self) -> Result<ToolPolicyConfig, String> {
        let raw = self.yield_ms.text().trim();
        let yield_val = if raw.is_empty() {
            DEFAULT_CODE_MODE_YIELD_MS
        } else {
            raw.parse::<u64>().map_err(|_| {
                format!(
                    "默认等待时长请输入 {MIN_CODE_MODE_YIELD_MS}..={MAX_CODE_MODE_YIELD_MS} 之间的整数毫秒值"
                )
            })?
        };
        let mut cfg = self.base_config.clone();
        cfg.mode = self.mode;
        cfg.defer_non_core = self.defer_non_core;
        cfg.default_exec_yield_time_ms = yield_val;
        cfg.validate()?;
        Ok(cfg.normalized())
    }
}

/// 将弹窗选项槽位转换为 [`ToolMode`]。
pub(crate) const fn tool_mode_from_slot(slot: u8) -> ToolMode {
    match slot {
        1 => ToolMode::CodeMode,
        2 => ToolMode::CodeModeOnly,
        _ => ToolMode::Direct,
    }
}

/// 返回指定 [`ToolMode`] 的紧凑中文状态文案。
pub(crate) const fn tool_mode_label_zh(mode: ToolMode) -> &'static str {
    match mode {
        ToolMode::Direct => "关闭 (Direct)",
        ToolMode::CodeMode => "混合 (CodeMode)",
        ToolMode::CodeModeOnly => "纯沙箱 (Only)",
    }
}

/// 返回输入台顶部环境栏使用的极简 Code Mode 徽标（`Direct` 返回 `None` 保持界面纯净）。
pub(crate) const fn composer_codemode_badge(mode: ToolMode) -> Option<&'static str> {
    match mode {
        ToolMode::Direct => None,
        ToolMode::CodeMode => Some("CM"),
        ToolMode::CodeModeOnly => Some("CM Only"),
    }
}

impl App {
    /// 返回当前内置内核的 Code Mode 运行模式（外部 ACP 后端始终返回 `ToolMode::Direct`）。
    pub(crate) fn current_agent_code_mode(&self) -> ToolMode {
        if !self.active_agent_is_builtin() {
            return ToolMode::Direct;
        }
        self.agent.cached_code_mode
    }

    /// 从磁盘 `models.json` 刷新内存中的 `cached_code_mode` 缓存。
    pub(crate) fn refresh_cached_agent_code_mode(&mut self) {
        let path = self.agent_models_path();
        self.agent.cached_code_mode = load_tool_policy(path.as_deref()).mode;
        self.agent.code_mode_loaded = true;
    }

    /// 处理 `/codemode`（与 `/code-mode` 别名）斜杠命令：
    /// - 无参或 `ui`/`config` 打开图形配置弹窗；
    /// - `status` 在活跃内置内核透传查看实时 Cell 统计，否则展示本地磁盘配置；
    /// - `off`/`on`/`only` 直接落盘、刷新缓存并下发 `__reload_tools__` 热重载。
    ///
    /// 参数:
    /// - `rest`: 命令后附带的参数字符串（已去除首尾空白）
    pub(crate) fn handle_agent_codemode_command(&mut self, rest: &str) {
        let lower = rest.trim().to_ascii_lowercase();

        // 1. 无参或 `ui`/`config`：打开图形化 Code Mode 配置浮层
        if lower.is_empty() || matches!(lower.as_str(), "ui" | "config" | "panel") {
            self.open_agent_codemode_modal();
            return;
        }

        // 2. `status`：内置空闲态透传内核查看实时可编排工具与常驻 Cell 数，否则本地展示当前配置
        if lower == "status" {
            if self.active_agent_is_builtin()
                && !self.agent.connecting
                && !self.agent.busy
                && self.agent.transcript.session_id.is_some()
            {
                self.send_raw_command_to_backend("/codemode status");
                return;
            }
            let cfg = load_tool_policy(self.agent_models_path().as_deref());
            self.agent.cached_code_mode = cfg.mode;
            self.agent.transcript.push_notice(
                format!(
                    "Code Mode：{} · 延迟非核心={} · 默认等待={}ms（仅内置内核生效）",
                    tool_mode_label_zh(cfg.mode),
                    cfg.defer_non_core,
                    cfg.effective_exec_yield_time_ms()
                ),
                false,
            );
            self.request_redraw();
            return;
        }

        // 3. `off` / `on` / `only` 快捷切换并落盘热重载
        let Some(target_mode) = ToolMode::parse(&lower) else {
            self.agent
                .push_toast("用法：/codemode [ui|status|off|on|only]", true);
            return;
        };
        let Some(path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        let mut policy = load_tool_policy(Some(&path));
        policy.mode = target_mode;
        match save_tool_policy(&path, &policy) {
            Ok(saved) => {
                self.agent.cached_code_mode = saved.mode;
                self.notify_kernel_reload("__reload_tools__");
                self.agent.push_toast(
                    format!(
                        "Code Mode 已切换为 {}（已落盘并热重载）",
                        tool_mode_label_zh(saved.mode)
                    ),
                    false,
                );
            }
            Err(err) => {
                self.agent
                    .push_toast(format!("保存 Code Mode 配置失败：{err}"), true);
            }
        }
        self.request_redraw();
    }

    /// 打开 `/codemode` 桌面端配置弹窗（读取默认 `models.json`）。
    pub(crate) fn open_agent_codemode_modal(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        self.open_agent_codemode_modal_with_path(models_path);
    }

    /// 使用指定 `models.json` 路径打开 `/codemode` 配置弹窗（供常规入口与快照测试共用）。
    ///
    /// 参数:
    /// - `models_path`: 目标 `models.json` 配置文件路径
    pub(crate) fn open_agent_codemode_modal_with_path(&mut self, models_path: PathBuf) {
        let st = CodeModeModalState::load(models_path);
        self.agent.cached_code_mode = st.mode;
        self.agent.modal = Some(AgentModal::CodeMode(st));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 校验并持久化当前 `/codemode` 弹窗配置至 `models.json`，随后原地热重载内置内核。
    pub(crate) fn save_agent_codemode_modal(&mut self) {
        let prepared = match &self.agent.modal {
            Some(AgentModal::CodeMode(st)) => match st.build_validated_config() {
                Ok(cfg) => Ok((st.models_path.clone(), cfg)),
                Err(err) => Err(err),
            },
            _ => return,
        };
        match prepared {
            Ok((path, cfg)) => match save_tool_policy(&path, &cfg) {
                Ok(saved) => {
                    self.agent.cached_code_mode = saved.mode;
                    self.notify_kernel_reload("__reload_tools__");
                    let msg = format!(
                        "已保存 Code Mode 配置并热重载（{} · 等待 {}ms）",
                        tool_mode_label_zh(saved.mode),
                        saved.effective_exec_yield_time_ms()
                    );
                    if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), false));
                    }
                    self.agent.push_toast(msg, false);
                }
                Err(err) => {
                    let msg = format!("写入 Code Mode 配置失败：{err}");
                    if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), true));
                    }
                    self.agent.push_toast(msg, true);
                }
            },
            Err(err) => {
                if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                    st.status_note = Some((err.clone(), true));
                }
                self.agent.push_toast(err, true);
            }
        }
        self.request_redraw();
    }

    /// 处理 `/codemode` 弹窗内的全部点击动作。
    ///
    /// 参数:
    /// - `action`: 命中的弹窗控件动作
    /// - `x`: 点击窗口横坐标
    /// - `y`: 点击窗口纵坐标
    pub(crate) fn handle_agent_codemode_hit(&mut self, action: CodeModeHit, x: f32, y: f32) {
        match action {
            CodeModeHit::SelectMode(slot) => {
                if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                    st.mode = tool_mode_from_slot(slot);
                    st.yield_focused = false;
                    st.status_note = None;
                }
                self.request_redraw();
            }
            CodeModeHit::ToggleDeferNonCore => {
                if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                    st.defer_non_core = !st.defer_non_core;
                    st.yield_focused = false;
                    st.status_note = None;
                }
                self.request_redraw();
            }
            CodeModeHit::YieldField => {
                if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                    st.yield_focused = true;
                    st.status_note = None;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            CodeModeHit::PresetYield(ms) => {
                if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                    let text = ms.to_string();
                    st.yield_ms.set_text(&text);
                    st.yield_ms.set_caret(text.len(), false);
                    st.yield_focused = true;
                    st.status_note = None;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            CodeModeHit::ResetDefaults => {
                if let Some(AgentModal::CodeMode(st)) = &mut self.agent.modal {
                    st.reset_to_defaults();
                }
                self.request_redraw();
            }
            CodeModeHit::Save => self.save_agent_codemode_modal(),
            CodeModeHit::Cancel => {
                let _ = self.close_agent_modal();
            }
        }
    }
}
