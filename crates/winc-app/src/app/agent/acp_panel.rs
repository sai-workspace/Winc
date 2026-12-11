//! 【Winc Agent】【`/acp config` 共享 ACP 入口与启动命令 GUI 配置面板状态机】
//! 专职负责读取、编辑、校验并持久化共享 `models.json -> acp` 配置段（与 `sai-tui` 互通）：
//! 1. 为内置预设（`agy` / `codex` / `claude` / `gemini` / `opencode`）自定义入口命令与启动命令；
//! 2. 新增或删除任意自定义 ACP v1 后端条目；
//! 3. 设置桌面端与终端端共享的默认启动后端（`defaultBackend`）；
//! 4. 支持「保存配置」以及「保存并切换」立即启动/重启目标 ACP 后端。

use std::cell::RefCell;
use std::path::PathBuf;

use winc_agent::acp::{
    AcpConfig, EffectiveAcpBackend, combine_entry_and_launch, format_acp_env_multiline,
    is_builtin_preset_id, normalize_backend_key, parse_acp_env_text, program_exists,
};
use winc_agent::kernel::config_store::{load_acp_config, save_acp_config};

use super::modals::AgentModal;
use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// `/acp` 后端下拉选择器中用于直接打开 ACP 配置面板的保留项 ID。
pub(crate) const ACP_PICKER_OPEN_CONFIG_ID: &str = "__acp_config__";

/// ACP 配置面板内的交互点击动作枚举（复用单一 `AgentHit::AcpConfig` 槽位）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AcpConfigHit {
    /// 选中左侧/顶部列表中的第 `idx` 个后端
    SelectBackend(usize),
    /// 进入「新增自定义 ACP 后端」草稿模式
    AddCustom,
    /// 点击聚焦第 `slot` 个表单输入框（0=ID, 1=名称, 2=入口命令, 3=启动命令, 4=环境变量）
    Field(u8),
    /// 将当前选中或新建的后端设为默认启动后端并落盘
    SetDefault,
    /// 恢复预设默认命令或删除自定义后端
    ResetOrDelete,
    /// 校验并保存当前配置到共享 `models.json`
    Save,
    /// 保存当前配置并立即切换至该 ACP 后端
    SaveAndSwitch,
}

/// ACP 配置面板可编辑文本字段枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AcpFormField {
    /// 后端 ID（仅新增自定义 ACP 时可编辑）
    Id,
    /// 显示名称（可选）
    Label,
    /// ACP 入口命令（可执行程序名或完整路径）
    EntryCommand,
    /// ACP 启动命令（子命令/参数或完整命令行）
    LaunchCommand,
    /// ACP 附加环境变量（每行或分号分隔 `KEY=VALUE`）
    Env,
}

impl AcpFormField {
    /// 转换为点击命中槽位编号。
    pub(crate) const fn slot(self) -> u8 {
        match self {
            Self::Id => 0,
            Self::Label => 1,
            Self::EntryCommand => 2,
            Self::LaunchCommand => 3,
            Self::Env => 4,
        }
    }

    /// 从点击命中槽位编号恢复字段枚举。
    pub(crate) const fn from_slot(slot: u8) -> Self {
        match slot {
            0 => Self::Id,
            1 => Self::Label,
            2 => Self::EntryCommand,
            3 => Self::LaunchCommand,
            _ => Self::Env,
        }
    }
}

/// 面板内供选择的后端条目（内置内核或外部 ACP 后端）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AcpPanelRow {
    /// 进程内内置内核（只读，可设为默认启动后端）
    Builtin,
    /// 外部 ACP 后端（含内置预设覆盖项与自定义后端）
    External(EffectiveAcpBackend),
}

/// ACP 实时命令预览缓存条目 `(can_edit, entry, launch, preview_cmd, exists_on_path)`。
type AcpPreviewCacheEntry = (bool, String, String, String, bool);

/// `/acp config` GUI 浮层交互状态。
pub(crate) struct AcpConfigModalState {
    pub(crate) models_path: PathBuf,
    pub(crate) config: AcpConfig,
    pub(crate) rows: Vec<AcpPanelRow>,
    pub(crate) selected_idx: usize,
    pub(crate) adding_custom: bool,
    pub(crate) id_field: TextField,
    pub(crate) label_field: TextField,
    pub(crate) entry_field: TextField,
    pub(crate) launch_field: TextField,
    pub(crate) env_field: TextField,
    pub(crate) focused: AcpFormField,
    pub(crate) scroll: f32,
    pub(crate) status_note: Option<(String, bool)>,
    /// 打开面板时缓存的本地供应商数量（避免绘制帧重复读盘 `models.json`）
    pub(crate) local_provider_count: usize,
    /// 按 `(can_edit, entry_text, launch_text)` 缓存的实时命令行预览与 `$PATH` 存在性结果
    preview_cache: RefCell<Option<AcpPreviewCacheEntry>>,
}

impl AcpConfigModalState {
    /// 从给定 `models.json` 路径读取共享 ACP 配置并构建面板状态。
    ///
    /// 参数:
    /// - `models_path`: 共享 `models.json` 路径
    /// - `prefer_backend_id`: 可选初始定位的后端 ID
    ///
    /// 返回:
    /// - 初始化完成的 `AcpConfigModalState`
    pub(crate) fn from_path(models_path: PathBuf, prefer_backend_id: Option<&str>) -> Self {
        let config = load_acp_config(Some(&models_path));
        let local_provider_count =
            winc_agent::provider_store::load_local_providers_snapshot(Some(&models_path))
                .providers
                .len();
        let mut st = Self {
            models_path,
            config,
            rows: Vec::new(),
            selected_idx: 0,
            adding_custom: false,
            id_field: TextField::default(),
            label_field: TextField::default(),
            entry_field: TextField::default(),
            launch_field: TextField::default(),
            env_field: TextField::multiline(),
            focused: AcpFormField::EntryCommand,
            scroll: 0.0,
            status_note: None,
            local_provider_count,
            preview_cache: RefCell::new(None),
        };
        st.rebuild_rows(prefer_backend_id);
        st
    }

    /// 按最新 `self.config` 重建后端列表并恢复目标选中项。
    pub(crate) fn rebuild_rows(&mut self, prefer_id: Option<&str>) {
        let mut rows = Vec::new();
        rows.push(AcpPanelRow::Builtin);
        for row in self.config.effective_backends() {
            rows.push(AcpPanelRow::External(row));
        }
        self.rows = rows;

        let target = prefer_id.and_then(|want| {
            let key = normalize_backend_key(want);
            self.rows.iter().position(|r| match r {
                AcpPanelRow::Builtin => key == "builtin",
                AcpPanelRow::External(e) => e.id == key,
            })
        });
        self.selected_idx = target.unwrap_or(if self.rows.len() > 1 { 1 } else { 0 });
        self.adding_custom = false;
        self.sync_fields_from_selection();
    }

    /// 将当前选中后端数据同步填充到表单输入框。
    pub(crate) fn sync_fields_from_selection(&mut self) {
        self.id_field = TextField::default();
        self.label_field = TextField::default();
        self.entry_field = TextField::default();
        self.launch_field = TextField::default();
        self.env_field = TextField::multiline();

        if self.adding_custom {
            self.focused = AcpFormField::Id;
            return;
        }
        match self.rows.get(self.selected_idx) {
            Some(AcpPanelRow::Builtin) => {
                self.id_field = field_with_text("builtin");
                self.label_field = field_with_text("内置内核 (sai-kernel)");
                self.focused = AcpFormField::EntryCommand;
            }
            Some(AcpPanelRow::External(row)) => {
                self.id_field = field_with_text(&row.id);
                self.label_field = field_with_text(&row.label);
                self.entry_field = field_with_text(&row.entry_command);
                self.launch_field = field_with_text(&row.launch_command);
                self.env_field = multiline_field_with_text(&format_acp_env_multiline(&row.env));
                self.focused = AcpFormField::EntryCommand;
            }
            None => {}
        }
    }

    /// 切换选中的后端条目并刷新表单内容。
    pub(crate) fn select_row(&mut self, idx: usize) {
        if self.rows.is_empty() {
            return;
        }
        self.selected_idx = idx.min(self.rows.len() - 1);
        self.adding_custom = false;
        self.status_note = None;
        self.sync_fields_from_selection();
    }

    /// 进入「新增自定义 ACP」空白表单状态并聚焦 ID 输入框。
    pub(crate) fn begin_add_custom(&mut self) {
        self.adding_custom = true;
        self.status_note = None;
        self.id_field = TextField::default();
        self.label_field = TextField::default();
        self.entry_field = TextField::default();
        self.launch_field = TextField::default();
        self.env_field = TextField::multiline();
        self.focused = AcpFormField::Id;
    }

    /// 判断当前选中项是否允许编辑外部 ACP 入口/启动命令表单。
    pub(crate) fn can_edit_form(&self) -> bool {
        self.adding_custom
            || matches!(self.rows.get(self.selected_idx), Some(AcpPanelRow::External(_)))
    }

    /// 返回当前焦点对应的可变 `TextField` 引用（选中只读内置内核时返回 `None`）。
    pub(crate) fn focused_field_mut(&mut self) -> Option<&mut TextField> {
        if !self.can_edit_form() {
            return None;
        }
        match self.focused {
            AcpFormField::Id if self.adding_custom => Some(&mut self.id_field),
            AcpFormField::Id => Some(&mut self.entry_field),
            AcpFormField::Label => Some(&mut self.label_field),
            AcpFormField::EntryCommand => Some(&mut self.entry_field),
            AcpFormField::LaunchCommand => Some(&mut self.launch_field),
            AcpFormField::Env => Some(&mut self.env_field),
        }
    }

    /// 按 `Tab` / `Shift+Tab` 在当前可编辑表单字段间循环切换焦点。
    pub(crate) fn step_focus(&mut self, backward: bool) {
        if !self.can_edit_form() {
            return;
        }
        let order: &[AcpFormField] = if self.adding_custom {
            &[
                AcpFormField::Id,
                AcpFormField::Label,
                AcpFormField::EntryCommand,
                AcpFormField::LaunchCommand,
                AcpFormField::Env,
            ]
        } else {
            &[
                AcpFormField::Label,
                AcpFormField::EntryCommand,
                AcpFormField::LaunchCommand,
                AcpFormField::Env,
            ]
        };
        let pos = order.iter().position(|f| *f == self.focused).unwrap_or(0);
        let next = if backward {
            (pos + order.len() - 1) % order.len()
        } else {
            (pos + 1) % order.len()
        };
        self.focused = order[next];
    }

    /// 判断屏幕坐标 `(x, y)` 是否落在本面板任一文本输入框内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        if !self.can_edit_form() {
            return false;
        }
        let mut fields = vec![
            &self.label_field,
            &self.entry_field,
            &self.launch_field,
            &self.env_field,
        ];
        if self.adding_custom {
            fields.push(&self.id_field);
        }
        fields.into_iter().any(|f| f.view.area.contains(x, y))
    }

    /// 返回当前选中项或新建草稿的规范后端 ID。
    pub(crate) fn current_backend_id(&self) -> String {
        if self.adding_custom {
            normalize_backend_key(self.id_field.text())
        } else {
            match self.rows.get(self.selected_idx) {
                Some(AcpPanelRow::Builtin) => "builtin".into(),
                Some(AcpPanelRow::External(row)) => row.id.clone(),
                None => String::new(),
            }
        }
    }

    /// 实时组合当前输入框的入口命令与启动命令，返回 `(命令行预览, 入口程序是否存在)`（相同输入命中缓存，零 `$PATH` 遍历）。
    pub(crate) fn live_command_preview(&self) -> (String, bool) {
        let can_edit = self.can_edit_form();
        if !can_edit {
            return ("builtin (进程内 sai-kernel)".into(), true);
        }
        let entry = self.entry_field.text();
        let launch = self.launch_field.text();
        if let Some((c_edit, c_entry, c_launch, raw, ok)) = self.preview_cache.borrow().as_ref()
            && *c_edit == can_edit
            && c_entry == entry
            && c_launch == launch
        {
            return (raw.clone(), *ok);
        }
        let (raw, ok) = match combine_entry_and_launch(Some(entry), Some(launch)) {
            Some((prog, _, raw)) => (raw, program_exists(&prog)),
            None => (String::new(), false),
        };
        *self.preview_cache.borrow_mut() = Some((
            can_edit,
            entry.to_owned(),
            launch.to_owned(),
            raw.clone(),
            ok,
        ));
        (raw, ok)
    }

    /// 校验并将当前编辑的后端入口/启动命令写回共享 `models.json`。
    ///
    /// 返回:
    /// - 成功返回 `(规范后端 ID, 提示文案)`
    pub(crate) fn save_current(&mut self) -> Result<(String, String), String> {
        let mut next = self.config.clone();
        let saved_id = if self.can_edit_form() {
            let raw_id = self.id_field.text().trim();
            if raw_id.is_empty() {
                return Err("ACP 后端 ID 不能为空".into());
            }
            let norm_id = normalize_backend_key(raw_id);
            let env = parse_acp_env_text(self.env_field.text())?;
            next.upsert_backend(
                &norm_id,
                Some(self.label_field.text().trim().to_owned()),
                Some(self.entry_field.text().trim().to_owned()),
                Some(self.launch_field.text().trim().to_owned()),
                env,
            );
            norm_id
        } else {
            "builtin".into()
        };

        next.validate()?;
        save_acp_config(&self.models_path, &next).map_err(|e| format!("写入 ACP 配置失败：{e}"))?;
        self.config = next.normalized();
        self.rebuild_rows(Some(&saved_id));
        let msg = format!("已保存 `{saved_id}` 的共享 ACP 配置（TUI 与 GUI 同步生效）");
        self.status_note = Some((msg.clone(), false));
        Ok((saved_id, msg))
    }

    /// 将当前选中/编辑的后端设为共享默认启动后端并落盘。
    pub(crate) fn set_current_as_default(&mut self) -> Result<(String, String), String> {
        let target_id = if self.can_edit_form() {
            let (id, _) = self.save_current()?;
            id
        } else {
            "builtin".into()
        };
        let mut next = self.config.clone();
        next.default_backend = (target_id != "builtin").then(|| target_id.clone());
        save_acp_config(&self.models_path, &next).map_err(|e| format!("写入默认后端失败：{e}"))?;
        self.config = next.normalized();
        self.rebuild_rows(Some(&target_id));
        let msg = format!("已将默认启动后端设为 `{target_id}`");
        self.status_note = Some((msg.clone(), false));
        Ok((target_id, msg))
    }

    /// 恢复内置预设默认命令或删除自定义 ACP 后端并写回 `models.json`。
    pub(crate) fn reset_or_delete_current(&mut self) -> Result<String, String> {
        if self.adding_custom {
            self.adding_custom = false;
            self.rebuild_rows(None);
            let msg = "已取消新增自定义 ACP".to_owned();
            self.status_note = Some((msg.clone(), false));
            return Ok(msg);
        }
        let target_id = self.current_backend_id();
        if target_id.is_empty() || target_id == "builtin" {
            let mut next = self.config.clone();
            next.default_backend = None;
            save_acp_config(&self.models_path, &next)
                .map_err(|e| format!("重置默认后端失败：{e}"))?;
            self.config = next.normalized();
            self.rebuild_rows(Some("builtin"));
            let msg = "已恢复默认启动后端为内置内核 (builtin)".to_owned();
            self.status_note = Some((msg.clone(), false));
            return Ok(msg);
        }

        let is_preset = is_builtin_preset_id(&target_id);
        let mut next = self.config.clone();
        let removed = next.remove_or_reset_backend(&target_id);
        save_acp_config(&self.models_path, &next).map_err(|e| format!("更新 ACP 配置失败：{e}"))?;
        self.config = next.normalized();
        self.rebuild_rows(is_preset.then_some(target_id.as_str()));
        let msg = if is_preset {
            if removed {
                format!("已将 `{target_id}` 恢复为默认入口与启动命令")
            } else {
                format!("`{target_id}` 当前已为默认配置")
            }
        } else {
            format!("已删除自定义 ACP 后端 `{target_id}`")
        };
        self.status_note = Some((msg.clone(), false));
        Ok(msg)
    }
}

fn field_with_text(val: &str) -> TextField {
    let mut tf = TextField::default();
    tf.set_text(val);
    tf.set_caret(val.len(), false);
    tf
}

fn multiline_field_with_text(val: &str) -> TextField {
    let mut tf = TextField::multiline();
    tf.set_text(val);
    tf.set_caret(val.len(), false);
    tf
}

impl App {
    /// 构造 `/acp` 后端下拉选择器的动态候选项列表（含内置内核、共享配置覆盖与自定义后端、配置面板快捷项）。
    ///
    /// 返回:
    /// - 供 `AgentPickerKind::Backend` 展示的候选项列表
    pub(crate) fn build_agent_backend_picker_items(&self) -> Vec<super::model_context::AgentPickerItem> {
        let cur_label = self.active_agent_backend_id();
        let cfg = if cfg!(test) {
            AcpConfig::default()
        } else {
            let path = self.agent_models_path();
            load_acp_config(path.as_deref())
        };
        let def_backend = cfg.effective_default_backend().to_owned();
        let effective = cfg.effective_backends();
        let mut list = Vec::with_capacity(effective.len() + 2);

        let local_snap = if cfg!(test) {
            winc_agent::provider_store::LocalProvidersSnapshot::default()
        } else {
            let path = self.agent_models_path();
            winc_agent::provider_store::load_local_providers_snapshot(path.as_deref())
        };
        let local_detail = if local_snap.providers.is_empty() {
            "本地供应商内核 (sai-kernel) · 可在接入中心添加本机或云端 API".into()
        } else if let Some(def_p) = local_snap.default_provider.as_deref() {
            format!(
                "已配置 {} 个本地供应商 · 默认 {} · 进程内多协议内核",
                local_snap.providers.len(),
                def_p
            )
        } else {
            format!(
                "已配置 {} 个本地供应商 · 进程内多协议内核",
                local_snap.providers.len()
            )
        };
        list.push(super::model_context::AgentPickerItem {
            id: "builtin".into(),
            label: "本地供应商 (sai-kernel)".into(),
            detail: local_detail,
            badge: if cur_label == "builtin" {
                "当前".into()
            } else if def_backend == "builtin" {
                "默认".into()
            } else {
                String::new()
            },
            active: cur_label == "builtin",
        });

        for row in effective {
            let label = if row.effective_cmd.is_empty() {
                format!("{} ({})", row.label, row.id)
            } else {
                format!("{} ({})", row.label, row.effective_cmd)
            };
            let detail = if row.is_customized {
                let env_part = if row.env.is_empty() {
                    String::new()
                } else {
                    format!(" · 环境变量：{} 项", row.env.len())
                };
                format!(
                    "入口：{} · 启动：{}{env_part}",
                    if row.entry_command.is_empty() { "-" } else { &row.entry_command },
                    if row.launch_command.is_empty() { "-" } else { &row.launch_command }
                )
            } else if row.available {
                format!("外部 ACP v1 · 已检测到 {}", row.program)
            } else {
                format!("未检测到 {} · 可通过 /acp config 配置入口与启动命令", row.program)
            };
            let badge = if row.id == cur_label {
                "当前".into()
            } else if def_backend == row.id {
                "默认".into()
            } else if row.is_customized {
                "已配置".into()
            } else {
                String::new()
            };
            list.push(super::model_context::AgentPickerItem {
                id: row.id.clone(),
                label,
                detail,
                badge,
                active: row.id == cur_label,
            });
        }

        list.push(super::model_context::AgentPickerItem {
            id: ACP_PICKER_OPEN_CONFIG_ID.into(),
            label: "管理本地供应商与 ACP 路由…".into(),
            detail: "统一配置本地供应商、ACP 入口/启动命令与默认启动路由（与 TUI 共享）".into(),
            badge: "路由".into(),
            active: false,
        });
        list
    }

    /// 打开 `/acp config` 共享 ACP 入口与启动命令配置浮层（读取默认 `models.json`）。
    pub(crate) fn open_agent_acp_modal(&mut self) {
        let Some(models_path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位内核 models.json 路径", true);
            return;
        };
        self.open_agent_acp_modal_with_path(models_path);
    }

    /// 使用指定 `models.json` 路径打开 ACP 配置浮层（供常规入口与离线回归测试共用）。
    ///
    /// 参数:
    /// - `models_path`: 目标 `models.json` 配置文件路径
    pub(crate) fn open_agent_acp_modal_with_path(&mut self, models_path: PathBuf) {
        let cur = self.active_agent_backend_id();
        let prefer = (cur != "builtin").then_some(cur.as_str());
        self.agent.modal = Some(AgentModal::AcpConfig(AcpConfigModalState::from_path(
            models_path,
            prefer,
        )));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 处理 `/acp config [subcmd]` 命令行快捷操作或直接打开交互配置面板。
    ///
    /// 参数:
    /// - `rest`: `config` 之后的剩余参数
    pub(crate) fn handle_agent_acp_config_subcommand(&mut self, rest: &str) {
        let trimmed = rest.trim();
        if trimmed.is_empty() {
            self.open_agent_acp_modal();
            return;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let sub = parts.next().unwrap_or("").to_ascii_lowercase();
        let tail = parts.next().unwrap_or("").trim();
        let Some(path) = self.agent_models_path() else {
            self.agent.push_toast("无法定位 models.json 配置路径", true);
            return;
        };
        match sub.as_str() {
            "default" => {
                if tail.is_empty() {
                    let cur = load_acp_config(Some(&path))
                        .effective_default_backend()
                        .to_owned();
                    self.agent
                        .push_toast(format!("当前默认启动后端：{cur}"), false);
                    return;
                }
                let key = normalize_backend_key(tail);
                let mut cfg = load_acp_config(Some(&path));
                cfg.default_backend = (key != "builtin").then(|| key.clone());
                match save_acp_config(&path, &cfg) {
                    Ok(()) => self
                        .agent
                        .push_toast(format!("默认启动后端已设为 `{key}`"), false),
                    Err(err) => self.agent.push_toast(format!("保存失败：{err}"), true),
                }
            }
            "reset" => {
                let mut cfg = load_acp_config(Some(&path));
                if tail.is_empty() || tail.eq_ignore_ascii_case("all") {
                    cfg = AcpConfig::default();
                } else {
                    let _ = cfg.remove_or_reset_backend(tail);
                }
                match save_acp_config(&path, &cfg) {
                    Ok(()) => self.agent.push_toast("已重置 ACP 配置并写入 models.json", false),
                    Err(err) => self.agent.push_toast(format!("重置失败：{err}"), true),
                }
            }
            _ => self.open_agent_acp_modal(),
        }
    }

    /// 校验并持久化当前 ACP 配置；当 `switch_after` 为 `true` 时立即切换至该后端。
    ///
    /// 参数:
    /// - `switch_after`: 保存成功后是否关闭弹窗并切换至目标后端
    pub(crate) fn save_agent_acp_modal(&mut self, switch_after: bool) {
        let outcome = match &mut self.agent.modal {
            Some(AgentModal::AcpConfig(st)) => st.save_current(),
            _ => return,
        };
        match outcome {
            Ok((saved_id, msg)) => {
                self.agent.push_toast(msg, false);
                if switch_after {
                    let _ = self.close_agent_modal();
                    self.switch_agent_backend(&saved_id);
                }
            }
            Err(err) => {
                if let Some(AgentModal::AcpConfig(st)) = &mut self.agent.modal {
                    st.status_note = Some((err.clone(), true));
                }
                self.agent.push_toast(err, true);
            }
        }
        self.request_redraw();
    }

    /// 处理 `/acp config` 面板内的全部点击事件。
    ///
    /// 参数:
    /// - `action`: 命中的 ACP 配置控件动作
    /// - `x`: 点击屏幕 X 坐标
    /// - `y`: 点击屏幕 Y 坐标
    pub(crate) fn handle_agent_acp_hit(&mut self, action: AcpConfigHit, x: f32, y: f32) {
        match action {
            AcpConfigHit::SelectBackend(idx) => {
                if let Some(AgentModal::AcpConfig(st)) = &mut self.agent.modal {
                    st.select_row(idx);
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            AcpConfigHit::AddCustom => {
                if let Some(AgentModal::AcpConfig(st)) = &mut self.agent.modal {
                    st.begin_add_custom();
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            AcpConfigHit::Field(slot) => {
                if let Some(AgentModal::AcpConfig(st)) = &mut self.agent.modal
                    && st.can_edit_form()
                {
                    let target = AcpFormField::from_slot(slot);
                    if target != AcpFormField::Id || st.adding_custom {
                        st.focused = target;
                    }
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AcpConfigHit::SetDefault => {
                let res = match &mut self.agent.modal {
                    Some(AgentModal::AcpConfig(st)) => st.set_current_as_default(),
                    _ => return,
                };
                match res {
                    Ok((_, msg)) => self.agent.push_toast(msg, false),
                    Err(err) => {
                        if let Some(AgentModal::AcpConfig(st)) = &mut self.agent.modal {
                            st.status_note = Some((err.clone(), true));
                        }
                        self.agent.push_toast(err, true);
                    }
                }
                self.request_redraw();
            }
            AcpConfigHit::ResetOrDelete => {
                let res = match &mut self.agent.modal {
                    Some(AgentModal::AcpConfig(st)) => st.reset_or_delete_current(),
                    _ => return,
                };
                match res {
                    Ok(msg) => self.agent.push_toast(msg, false),
                    Err(err) => {
                        if let Some(AgentModal::AcpConfig(st)) = &mut self.agent.modal {
                            st.status_note = Some((err.clone(), true));
                        }
                        self.agent.push_toast(err, true);
                    }
                }
                self.request_redraw();
            }
            AcpConfigHit::Save => self.save_agent_acp_modal(false),
            AcpConfigHit::SaveAndSwitch => self.save_agent_acp_modal(true),
        }
    }
}
