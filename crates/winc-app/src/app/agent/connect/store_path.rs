//! 【Winc Agent】【配置文件路径统一解析】集中解析 Winc 独立运行（未安装 `sai`）与便携版模式下的
//! `models.json`、会话目录与记忆目录，确保 `/connect`、`/acp config`、`/skills`、`/jev` 与内置
//! `sai-kernel` 运行时始终读写同一路径，避免无 `sai` 环境或便携版出现配置不落盘或读写分叉。

use std::path::{Path, PathBuf};

use winc_agent::paths::{collapse_home_dir, kernel_models_path, legacy_kernel_models_paths};

/// 便携版或内置配置目录中 Agent 子目录名（与 `sai` 默认目录名一致，便于后续无缝共享）。
const AGENT_STORAGE_DIR: &str = "sai-agent";

/// 供 `BuiltinLaunchConfig` 使用的存储路径集合。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AgentStoragePaths {
    /// 传给 `BuiltinLaunchConfig::models_path` 的显式配置路径
    pub(crate) models_path: Option<PathBuf>,
    /// 便携模式下重定向的会话目录
    pub(crate) sessions_dir: Option<PathBuf>,
    /// 便携模式下重定向的跨会话记忆目录
    pub(crate) memories_dir: Option<PathBuf>,
}

/// 【Winc Agent】【解析共享模型配置路径】统一返回当前 Winc 实例读写 `models.json` 的权威路径：
/// 1. 便携版（`winc.exe` 同级存在 `data/`）优先落盘于 `<data>/sai-agent/models.json`；
/// 2. 标准安装版优先使用 `sai-core` 共享路径（Windows `%APPDATA%\sai-agent\models.json` / Unix `~/.config/sai-agent/models.json`）；
/// 3. 若上述环境变量均缺失，兜底回退至 Winc 自身配置目录同级的 `sai-agent/models.json`。
///
/// 返回:
/// - 可解析时返回 `Some(PathBuf)`
pub(crate) fn resolve_winc_models_path() -> Option<PathBuf> {
    resolve_models_path_from(
        winc_config::files::portable_dir(),
        kernel_models_path(),
        winc_config::config_path(),
    )
}

/// 解析传给内置内核 `BuiltinLaunchConfig` 的存储路径覆盖项，保持读写完全一致并兼容旧版只读迁移。
///
/// 返回:
/// - 构造完成的 [`AgentStoragePaths`]
#[allow(
    clippy::disallowed_methods,
    reason = "Agent 配置文件始终位于本机配置目录，不经远端文件系统抽象"
)]
pub(crate) fn resolve_winc_launch_storage_paths() -> AgentStoragePaths {
    // 1. 便携版将 models.json、sessions 与 memories 全部收拢在 data/sai-agent 下
    if let Some(portable) = winc_config::files::portable_dir() {
        let root = portable.join(AGENT_STORAGE_DIR);
        return AgentStoragePaths {
            models_path: Some(root.join("models.json")),
            sessions_dir: Some(root.join("sessions")),
            memories_dir: Some(root.join("memories")),
        };
    }

    // 2. 标准模式若标准路径已有文件或不存在旧版兼容文件，显式透传主路径，确保首次写入后热重载零分叉
    let primary = kernel_models_path();
    if let Some(p) = primary {
        let has_legacy_only =
            !p.is_file() && legacy_kernel_models_paths().iter().any(|l| l.is_file());
        return AgentStoragePaths {
            models_path: (!has_legacy_only).then_some(p),
            sessions_dir: None,
            memories_dir: None,
        };
    }

    // 3. 环境缺失 APPDATA/HOME 时兜底使用 Winc 配置目录下的 models.json
    AgentStoragePaths {
        models_path: resolve_models_path_from(None, None, winc_config::config_path()),
        sessions_dir: None,
        memories_dir: None,
    }
}

/// 将 `models.json` 绝对路径格式化为紧凑展示文本（折叠用户主目录为 `~`）。
///
/// 参数:
/// - `path`: `models.json` 路径
///
/// 返回:
/// - 适合浮层底栏展示的紧凑路径字符串
pub(crate) fn display_models_path(path: &Path) -> String {
    collapse_home_dir(&path.to_string_lossy())
}

/// 纯函数路径解析核心（抽离输入依赖便于跨场景单元测试）。
fn resolve_models_path_from(
    portable_dir: Option<PathBuf>,
    primary_kernel_models: Option<PathBuf>,
    winc_config_file: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(portable) = portable_dir {
        return Some(portable.join(AGENT_STORAGE_DIR).join("models.json"));
    }
    if let Some(primary) = primary_kernel_models {
        return Some(primary);
    }
    winc_config_file
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .map(|dir| dir.join(AGENT_STORAGE_DIR).join("models.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_portable_primary_and_winc_fallback_paths_deterministically() {
        let portable = Some(PathBuf::from("/opt/winc-portable/data"));
        let primary = Some(PathBuf::from("/home/u/.config/sai-agent/models.json"));
        let winc_cfg = Some(PathBuf::from("/home/u/.config/winc/config.json"));

        // 1. 便携版优先落在 data/sai-agent/models.json
        assert_eq!(
            resolve_models_path_from(portable, primary.clone(), winc_cfg.clone()),
            Some(PathBuf::from("/opt/winc-portable/data/sai-agent/models.json"))
        );

        // 2. 标准安装版优先使用 sai-agent/models.json（无 sai 时也会自动创建该目录与文件）
        assert_eq!(
            resolve_models_path_from(None, primary, winc_cfg.clone()),
            Some(PathBuf::from("/home/u/.config/sai-agent/models.json"))
        );

        // 3. 标准路径不可解析时自动兜底到 Winc 配置目录
        assert_eq!(
            resolve_models_path_from(None, None, winc_cfg),
            Some(PathBuf::from("/home/u/.config/winc/sai-agent/models.json"))
        );
    }
}
