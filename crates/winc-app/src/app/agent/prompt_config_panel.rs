//! 【Winc Agent】【`/prompt-config` 内置提示词配置状态与热重载】
//! 专职负责读取、编辑、校验并持久化共享 `models.json` 中的内置提示词配置：
//! 1. 外部指令文件路径（`instructionFile`）：支持 `AGENTS.md` / `CLAUDE.md` / 任意 `xxx.md`（含 `~/` 与相对路径实时检视）；
//! 2. 开头内置系统提示词（`basePrompt`）：多行编辑内核开场定位与核心原则，留空或点「恢复默认」回到内置默认常量；
//! 3. 持久化写入 `sai-agent/models.json`（与 `sai-tui` 共享），同步清理遗留 `prefs.instruction_file` 并下发 `__reload_prompt__` 原地热重载（不击穿 KV 缓存）。

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use winc_agent::kernel::agent::prompt::{
    DEFAULT_BASE_SYSTEM_PROMPT, InstructionFilePreview, MAX_BASE_PROMPT_CHARS,
    inspect_instruction_file, normalize_base_prompt_override,
};
use winc_agent::kernel::config_store::{PromptConfig, load_prompt_config, save_prompt_config};

use super::modals::AgentModal;
use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// `/prompt-config` 弹窗内的交互点击动作枚举（复用单一 `AgentHit::PromptConfig` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptConfigHit {
    /// 点击聚焦指定输入字段（`0` = 外部指令文件路径，`1` = 开头内置提示词）。
    Field(u8),
    /// 一键填入 `AGENTS.md`。
    PresetAgentsMd,
    /// 一键填入 `CLAUDE.md`。
    PresetClaudeMd,
    /// 清空外部指令文件路径（禁用自动加载）。
    ClearFile,
    /// 将开头内置提示词恢复为内核默认常量。
    ResetBase,
    /// 保存配置至共享 `models.json` 并热重载内核。
    Save,
    /// 关闭弹窗（丢弃未保存草稿）。
    Cancel,
}

/// `/prompt-config` 表单可编辑字段枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PromptConfigField {
    /// 外部指令文件路径单行输入框。
    InstructionFile,
    /// 开头内置系统提示词多行编辑区。
    BasePrompt,
}

impl PromptConfigField {
    /// 转换为点击命中槽位编号。
    pub(crate) const fn slot(self) -> u8 {
        match self {
            Self::InstructionFile => 0,
            Self::BasePrompt => 1,
        }
    }

    /// 从点击命中槽位编号恢复字段枚举。
    pub(crate) const fn from_slot(slot: u8) -> Self {
        match slot {
            1 => Self::BasePrompt,
            _ => Self::InstructionFile,
        }
    }

    /// 在外部指令文件路径与开头提示词多行框之间切换焦点。
    pub(crate) const fn toggle(self) -> Self {
        match self {
            Self::InstructionFile => Self::BasePrompt,
            Self::BasePrompt => Self::InstructionFile,
        }
    }
}

/// `/prompt-config` 桌面端配置弹窗状态。
pub(crate) struct PromptConfigModalState {
    /// 目标共享 `models.json` 路径。
    pub(crate) models_path: PathBuf,
    /// 当前工作区目录（用于实时解析相对指令文件路径与文件存在性）。
    pub(crate) cwd: String,
    /// 外部指令文件路径（单行输入）。
    pub(crate) instruction_file: TextField,
    /// 开头内置系统提示词（多行输入）。
    pub(crate) base_prompt: TextField,
    /// 当前键盘焦点所在字段。
    pub(crate) focused: PromptConfigField,
    /// 底部保存或校验反馈消息（`bool` 为 `true` 表示错误）。
    pub(crate) status_note: Option<(String, bool)>,
    /// 按指令文件路径字符串缓存的磁盘检视结果（避免每帧同步 `fs::read_to_string`）。
    preview_cache: RefCell<Option<(String, InstructionFilePreview)>>,
}

impl PromptConfigModalState {
    /// 从给定共享 `models.json`（及可选遗留 `prefs.instruction_file` 回退）构建弹窗状态。
    ///
    /// 参数:
    /// - `models_path`: 共享 `models.json` 文件路径
    /// - `cwd`: 当前工作区目录
    /// - `fallback_instruction_file`: 尚未迁移的遗留 `prefs.instruction_file`
    ///
    /// 返回:
    /// - 初始化完成的 [`PromptConfigModalState`]
    pub(crate) fn load(
        models_path: PathBuf,
        cwd: String,
        fallback_instruction_file: Option<&str>,
    ) -> Self {
        // 1. 优先读取 models.json 中的共享配置，若未设置指令路径再回退遗留 prefs
        let cfg = load_prompt_config(Some(&models_path));
        let effective_file = cfg.instruction_file.as_deref().or_else(|| {
            fallback_instruction_file
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });

        let mut instruction_file = TextField::default();
        if let Some(path_str) = effective_file {
            instruction_file.set_text(path_str);
            instruction_file.set_caret(path_str.len(), false);
        }

        // 2. 初始化多行开头提示词编辑区，光标置于文档开头以便首屏直接浏览
        let mut base_prompt = TextField::multiline();
        let initial_base = cfg
            .base_prompt
            .as_deref()
            .unwrap_or(DEFAULT_BASE_SYSTEM_PROMPT);
        base_prompt.set_text(initial_base);
        base_prompt.set_caret(0, false);

        Self {
            models_path,
            cwd,
            instruction_file,
            base_prompt,
            focused: PromptConfigField::InstructionFile,
            status_note: None,
            preview_cache: RefCell::new(None),
        }
    }

    /// 返回当前持有焦点的文本输入框可变引用。
    pub(crate) fn focused_field_mut(&mut self) -> &mut TextField {
        match self.focused {
            PromptConfigField::InstructionFile => &mut self.instruction_file,
            PromptConfigField::BasePrompt => &mut self.base_prompt,
        }
    }

    /// 判断屏幕坐标 `(x, y)` 是否落在本弹窗任一输入框矩形内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        self.instruction_file.view.area.contains(x, y) || self.base_prompt.view.area.contains(x, y)
    }

    /// 实时检视当前填写的外部指令文件路径在工作区中的磁盘存在性与字符数（同路径命中缓存，零每帧读盘）。
    pub(crate) fn inspect_instruction_file(&self) -> InstructionFilePreview {
        let cur = self.instruction_file.text();
        if let Some((cached_path, preview)) = self.preview_cache.borrow().as_ref()
            && cached_path == cur
        {
            return preview.clone();
        }
        let preview = inspect_instruction_file(cur, Path::new(&self.cwd));
        *self.preview_cache.borrow_mut() = Some((cur.to_owned(), preview.clone()));
        preview
    }

    /// 判断当前开头提示词草稿是否已相对默认文案发生自定义修改。
    pub(crate) fn is_base_customized(&self) -> bool {
        normalize_base_prompt_override(Some(self.base_prompt.text())).is_some()
    }

    /// 返回当前开头提示词草稿字符数与安全上限。
    pub(crate) fn base_char_count(&self) -> usize {
        self.base_prompt.text().chars().count()
    }

    /// 快捷写入外部指令文件路径（空串表示清空禁用）。
    pub(crate) fn set_instruction_path(&mut self, value: &str) {
        self.instruction_file.set_text(value);
        self.instruction_file.set_caret(value.len(), false);
        self.focused = PromptConfigField::InstructionFile;
        self.status_note = None;
    }

    /// 将开头内置系统提示词恢复为内核默认常量并滚回顶部。
    pub(crate) fn reset_base_to_default(&mut self) {
        self.base_prompt.set_text(DEFAULT_BASE_SYSTEM_PROMPT);
        self.base_prompt.set_caret(0, false);
        self.base_prompt.view.scroll = 0.0;
        self.base_prompt.view.follow = None;
        self.status_note = Some((
            "已还原默认开头提示词，点击「保存并热重载」后生效".to_owned(),
            false,
        ));
    }

    /// 校验当前表单草稿并构造规范化后的 [`PromptConfig`]。
    ///
    /// 返回:
    /// - 合法时返回规范化后的 [`PromptConfig`]，超限时返回中文校验错误
    pub(crate) fn build_validated_config(&self) -> Result<PromptConfig, String> {
        let count = self.base_char_count();
        if count > MAX_BASE_PROMPT_CHARS {
            return Err(format!(
                "开头提示词超过上限（当前 {count} 字符，上限 {MAX_BASE_PROMPT_CHARS} 字符）"
            ));
        }
        Ok(PromptConfig {
            instruction_file: Some(self.instruction_file.text().to_owned()),
            base_prompt: Some(self.base_prompt.text().to_owned()),
        }
        .normalized())
    }
}

impl App {
    /// 处理 `/prompt-config`（与 `/prompt` 别名）斜杠命令，支持无参弹窗及 `file` / `reset` 快捷参数。
    ///
    /// 参数:
    /// - `rest`: 命令后附带的参数字符串（已去除首尾空白）
    pub(crate) fn handle_agent_prompt_config_command(&mut self, rest: &str) {
        if rest.is_empty() {
            self.open_agent_prompt_config_modal();
            return;
        }
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        let mut parts = rest.splitn(2, char::is_whitespace);
        let sub = parts.next().unwrap_or("").to_ascii_lowercase();
        let arg = parts.next().unwrap_or("").trim();

        match sub.as_str() {
            "file" | "path" => {
                // 1. 快捷更新或清空外部指令文件路径
                let mut cfg = load_prompt_config(Some(&models_path));
                if arg.is_empty()
                    || matches!(arg.to_ascii_lowercase().as_str(), "clear" | "none" | "off")
                {
                    cfg.instruction_file = None;
                } else {
                    cfg.instruction_file = Some(arg.to_owned());
                }
                let normalized = cfg.normalized();
                match save_prompt_config(&models_path, &normalized) {
                    Ok(saved) => {
                        self.sync_saved_agent_prompt_config(&saved);
                        let msg = match &saved.instruction_file {
                            Some(p) => format!("已保存外部指令文件路径：{p}，并已触发热重载"),
                            None => "已清空外部指令文件路径（禁用自动加载），并已触发热重载".to_owned(),
                        };
                        self.agent.push_toast(msg, false);
                    }
                    Err(err) => self.agent.push_toast(format!("保存提示词配置失败：{err}"), true),
                }
            }
            "reset" => {
                // 2. 快捷重置开头提示词（`reset all` 同时清空外部指令文件路径）
                let mut cfg = load_prompt_config(Some(&models_path));
                cfg.base_prompt = None;
                let reset_all = matches!(arg.to_ascii_lowercase().as_str(), "all" | "both");
                if reset_all {
                    cfg.instruction_file = None;
                }
                let normalized = cfg.normalized();
                match save_prompt_config(&models_path, &normalized) {
                    Ok(saved) => {
                        self.sync_saved_agent_prompt_config(&saved);
                        let msg = if reset_all {
                            "已重置全部内置提示词配置并触发热重载"
                        } else {
                            "已将开头内置提示词恢复为默认并触发热重载"
                        };
                        self.agent.push_toast(msg, false);
                    }
                    Err(err) => self.agent.push_toast(format!("重置提示词配置失败：{err}"), true),
                }
            }
            _ => self.open_agent_prompt_config_modal(),
        }
    }

    /// 打开 `/prompt-config` 内置提示词配置弹窗（读取默认 `models.json`）。
    pub(crate) fn open_agent_prompt_config_modal(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        self.open_agent_prompt_config_modal_with_path(models_path);
    }

    /// 使用指定 `models.json` 路径打开 `/prompt-config` 配置弹窗（供常规入口与回归测试共用）。
    ///
    /// 参数:
    /// - `models_path`: 目标 `models.json` 配置文件路径
    pub(crate) fn open_agent_prompt_config_modal_with_path(&mut self, models_path: PathBuf) {
        let cwd = self.agent_cwd();
        let fallback = self.agent.prefs.instruction_file.clone();
        self.agent.modal = Some(AgentModal::PromptConfig(PromptConfigModalState::load(
            models_path,
            cwd,
            fallback.as_deref(),
        )));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 校验并持久化当前 `/prompt-config` 弹窗表单至共享 `models.json`，随后原地热重载内置内核。
    pub(crate) fn save_agent_prompt_config_modal(&mut self) {
        let prepared = match &self.agent.modal {
            Some(AgentModal::PromptConfig(st)) => match st.build_validated_config() {
                Ok(cfg) => Ok((st.models_path.clone(), cfg)),
                Err(err) => Err(err),
            },
            _ => return,
        };
        match prepared {
            Ok((path, cfg)) => match save_prompt_config(&path, &cfg) {
                Ok(saved) => {
                    self.sync_saved_agent_prompt_config(&saved);
                    let msg = format!(
                        "已保存内置提示词配置并热重载（指令文件：{} · 开头提示词：{}）",
                        saved.instruction_file.as_deref().unwrap_or("未配置"),
                        if saved.base_prompt.is_some() {
                            "已自定义"
                        } else {
                            "默认"
                        }
                    );
                    if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), false));
                    }
                    self.agent.push_toast(msg, false);
                }
                Err(err) => {
                    let msg = format!("写入提示词配置失败：{err}");
                    if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                        st.status_note = Some((msg.clone(), true));
                    }
                    self.agent.push_toast(msg, true);
                }
            },
            Err(err) => {
                if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                    st.status_note = Some((err.clone(), true));
                }
                self.agent.push_toast(err, true);
            }
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【同步热重载提示词】清理遗留 `prefs.instruction_file` 并通知内置内核原地热重载。
    fn sync_saved_agent_prompt_config(&mut self, _saved: &PromptConfig) {
        if self.agent.prefs.instruction_file.is_some() {
            self.agent.prefs.instruction_file = None;
            self.agent.prefs.save();
        }
        self.notify_kernel_reload("__reload_prompt__");
    }

    /// 处理 `/prompt-config` 弹窗内的全部点击动作。
    ///
    /// 参数:
    /// - `action`: 命中的弹窗控件动作
    /// - `x`: 点击窗口横坐标
    /// - `y`: 点击窗口纵坐标
    pub(crate) fn handle_agent_prompt_config_hit(
        &mut self,
        action: PromptConfigHit,
        x: f32,
        y: f32,
    ) {
        match action {
            PromptConfigHit::Field(slot) => {
                if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                    st.focused = PromptConfigField::from_slot(slot);
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            PromptConfigHit::PresetAgentsMd => {
                if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                    st.set_instruction_path("AGENTS.md");
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            PromptConfigHit::PresetClaudeMd => {
                if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                    st.set_instruction_path("CLAUDE.md");
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            PromptConfigHit::ClearFile => {
                if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                    st.set_instruction_path("");
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            PromptConfigHit::ResetBase => {
                if let Some(AgentModal::PromptConfig(st)) = &mut self.agent.modal {
                    st.reset_base_to_default();
                }
                self.request_redraw();
            }
            PromptConfigHit::Save => self.save_agent_prompt_config_modal(),
            PromptConfigHit::Cancel => {
                let _ = self.close_agent_modal();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_config_modal_state_loads_edits_validates_and_persists() {
        let dir = std::env::temp_dir().join(format!(
            "winc-prompt-cfg-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        let _ = std::fs::create_dir_all(&dir);
        let models_path = dir.join("models.json");
        std::fs::write(dir.join("AGENTS.md"), "# 团队准则\n严谨简洁").unwrap();

        // 1. 首次加载：采用默认开头提示词并支持回退遗留指令文件路径
        let mut st = PromptConfigModalState::load(
            models_path.clone(),
            dir.to_string_lossy().into_owned(),
            Some("AGENTS.md"),
        );
        assert!(!st.is_base_customized());
        assert_eq!(st.instruction_file.text(), "AGENTS.md");
        assert_eq!(st.base_prompt.text(), DEFAULT_BASE_SYSTEM_PROMPT);
        let preview = st.inspect_instruction_file();
        assert!(preview.exists);
        assert!(preview.char_count > 0);

        // 2. 编辑为多行自定义开头提示词并落盘
        st.base_prompt.set_text("第一行自定义准则\n第二行输出规范");
        assert!(st.is_base_customized());
        let cfg = st.build_validated_config().unwrap();
        save_prompt_config(&models_path, &cfg).unwrap();

        let reloaded = load_prompt_config(Some(&models_path));
        assert_eq!(
            reloaded,
            PromptConfig {
                instruction_file: Some("AGENTS.md".into()),
                base_prompt: Some("第一行自定义准则\n第二行输出规范".into()),
            }
        );

        // 3. 恢复默认开头提示词 + 清空路径后校验归零
        st.reset_base_to_default();
        st.set_instruction_path("");
        assert!(!st.is_base_customized());
        let cleared = st.build_validated_config().unwrap();
        assert_eq!(cleared, PromptConfig::default());

        // 4. 超过字符上限时拒绝保存
        st.base_prompt
            .set_text(&"a".repeat(MAX_BASE_PROMPT_CHARS + 1));
        assert!(st.build_validated_config().is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
