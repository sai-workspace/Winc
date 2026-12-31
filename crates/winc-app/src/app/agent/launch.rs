//! 【Winc Agent】【内核启动】统一解析模型目录与桌面设置中的内置内核启动参数。

use super::{App, connect};
use std::path::PathBuf;
use winc_agent::{BuiltinLaunchConfig, WincAiBridge};

impl App {
    /// 返回当前 Winc 实例读写 `models.json` 的权威路径（兼容无 `sai` 独立安装与 Windows 便携版）。
    pub(crate) fn agent_models_path(&self) -> Option<PathBuf> {
        connect::store_path::resolve_winc_models_path()
    }

    /// 由 Winc 的 `ai.*` 设置、Agent 偏好与统一配置路径组装内置内核启动配置。
    pub(crate) fn agent_launch_config(&self) -> BuiltinLaunchConfig {
        let storage = connect::store_path::resolve_winc_launch_storage_paths();
        let winc_bridge = if self.config.agent_bridge_winc_ai != Some(false) {
            Some(WincAiBridge {
                protocol: self.config.ai_protocol.map(|p| p.key().to_string()),
                base_url: self.config.ai_base_url.clone(),
                api_key: self.config.ai_api_key.clone(),
                model: self.config.ai_model.clone(),
                headers: self
                    .config
                    .ai_headers
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            })
        } else {
            None
        };
        BuiltinLaunchConfig {
            compaction_reports: true,
            input_predictions: true,
            fallback_instruction_file: self
                .agent
                .prefs
                .instruction_file
                .as_ref()
                .map(PathBuf::from),
            models_path: storage.models_path,
            sessions_dir: storage.sessions_dir,
            memories_dir: storage.memories_dir,
            winc_bridge,
            ..BuiltinLaunchConfig::default()
        }
    }
}
