//! Agent 用户持久化偏好、待发送队列策略、工具标签风格与 Worker 角色预设。

#![allow(missing_docs)]

use std::path::Path;

use serde::{Deserialize, Serialize};

pub use crate::transcript::ToolLabelStyle;

/// 模型运行期间用户发送下一条消息时的排队/插话模式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QueuedMode {
    /// 排队等待当前回合完成后自动发出
    #[default]
    Queue,
    /// 即时发送 / 插话（live steer）
    #[serde(alias = "steer")]
    SendImmediately,
}

/// 持久化写入 `prefs.json` 的 Agent 运行偏好。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentPrefs {
    #[serde(default = "default_theme_id")]
    pub theme: String,
    #[serde(default = "default_true")]
    pub paint_bg: bool,
    #[serde(default = "default_true")]
    pub show_sidebar: bool,
    #[serde(default)]
    pub queued_mode: QueuedMode,
    #[serde(default)]
    pub tool_labels: ToolLabelStyle,
    #[serde(default)]
    pub thought_compact: bool,
    #[serde(default = "default_true")]
    pub todos_compact: bool,
    #[serde(default)]
    pub thought_level: Option<String>,
    #[serde(
        default,
        alias = "defaultMode",
        alias = "default_mode",
        skip_serializing_if = "Option::is_none"
    )]
    pub execution_mode: Option<String>,
    #[serde(default)]
    pub wechat_enabled: bool,
    #[serde(default, alias = "instructionFile", skip_serializing_if = "Option::is_none")]
    pub instruction_file: Option<String>,
}

fn default_theme_id() -> String {
    "winc".into()
}

fn default_true() -> bool {
    true
}

impl Default for AgentPrefs {
    fn default() -> Self {
        Self {
            theme: default_theme_id(),
            paint_bg: true,
            show_sidebar: true,
            queued_mode: QueuedMode::default(),
            tool_labels: ToolLabelStyle::default(),
            thought_compact: false,
            todos_compact: true,
            thought_level: None,
            execution_mode: None,
            wechat_enabled: false,
            instruction_file: None,
        }
    }
}

impl AgentPrefs {
    /// 读取用户偏好配置，缺失时回退兼容旧版路径。
    pub fn load() -> Self {
        if let Some(p) = crate::paths::prefs_path()
            && let Ok(s) = std::fs::read_to_string(&p)
            && let Ok(prefs) = serde_json::from_str::<Self>(&s)
        {
            return prefs;
        }
        for legacy in crate::paths::legacy_prefs_paths() {
            if let Ok(s) = std::fs::read_to_string(&legacy)
                && let Ok(prefs) = serde_json::from_str::<Self>(&s)
            {
                return prefs;
            }
        }
        Self::default()
    }

    /// 将当前用户偏好配置持久化写入 `prefs.json`（测试模式下跳过）。
    pub fn save(&self) {
        if cfg!(test) {
            return;
        }
        let Some(p) = crate::paths::prefs_path() else {
            return;
        };
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, json);
        }
    }
}

/// 兼容旧模块导出的 `UserPrefs` 别名。
pub type UserPrefs = AgentPrefs;

/// 后台 Worker 执行期间的权限策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerPermissionPolicy {
    #[default]
    Ask,
    Readonly,
    Auto,
    Deny,
}

impl WorkerPermissionPolicy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Readonly => "readonly",
            Self::Auto => "auto",
            Self::Deny => "deny",
        }
    }
}

/// 单个可复用的 Worker 角色模板预设。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkerRolePreset {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<WorkerPermissionPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub oneshot: bool,
    #[serde(default)]
    pub worktree: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_prompt: Option<String>,
}

/// 返回内置的默认角色模板列表。
pub fn builtin_role_presets() -> Vec<WorkerRolePreset> {
    vec![
        WorkerRolePreset {
            name: "researcher".into(),
            description: "只读代码库与文档调研，自动放行读取类工具，不改写工作区".into(),
            acp: None,
            model: None,
            effort: Some("medium".into()),
            mode: None,
            permission: Some(WorkerPermissionPolicy::Readonly),
            timeout_secs: Some(300),
            oneshot: true,
            worktree: false,
            system_prompt: Some(
                "你担任只读调研 Worker（researcher）。仅做检索与分析，禁止修改代码文件；输出请保持结构化（结论、关键文件与行号、风险点）。".into(),
            ),
        },
        WorkerRolePreset {
            name: "coder".into(),
            description: "在隔离 Git Worktree 中实施代码修改与本地测试".into(),
            acp: None,
            model: None,
            effort: Some("high".into()),
            mode: None,
            permission: Some(WorkerPermissionPolicy::Ask),
            timeout_secs: Some(600),
            oneshot: false,
            worktree: true,
            system_prompt: Some(
                "你担任实现 Worker（coder）。请在当前工作区内聚焦指定改动并运行最小必要验证，结束时汇报变更文件、测试结果与遗留风险。".into(),
            ),
        },
        WorkerRolePreset {
            name: "reviewer".into(),
            description: "独立只读代码审查，聚焦正确性、回归风险与边界条件".into(),
            acp: None,
            model: None,
            effort: Some("high".into()),
            mode: None,
            permission: Some(WorkerPermissionPolicy::Readonly),
            timeout_secs: Some(300),
            oneshot: true,
            worktree: false,
            system_prompt: Some(
                "你担任独立代码审查 Worker（reviewer）。严禁直接修改代码，仅按严重级别列出具体缺陷、文件行号与最小修复建议。".into(),
            ),
        },
        WorkerRolePreset {
            name: "qa".into(),
            description: "边界验证、异常回归检查与安全审校".into(),
            acp: None,
            model: None,
            effort: Some("medium".into()),
            mode: None,
            permission: Some(WorkerPermissionPolicy::Readonly),
            timeout_secs: Some(300),
            oneshot: true,
            worktree: false,
            system_prompt: Some(
                "你担任质量与安全审校 Worker（qa）。聚焦竞态条件、权限越界、资源泄漏与错误处理缺失。".into(),
            ),
        },
    ]
}

/// 加载用户自定义角色文件并合并内置预设。
pub fn load_worker_roles(path: Option<&Path>) -> Vec<WorkerRolePreset> {
    let mut presets = builtin_role_presets();
    let Some(path) = path else {
        return presets;
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return presets;
    };
    let Ok(custom) = serde_json::from_str::<Vec<WorkerRolePreset>>(&raw) else {
        return presets;
    };
    for role in custom {
        if let Some(slot) = presets
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&role.name))
        {
            *slot = role;
        } else {
            presets.push(role);
        }
    }
    presets
}
