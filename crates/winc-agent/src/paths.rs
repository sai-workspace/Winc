//! Agent 内核与前端共享的配置、缓存、会话与路径解析。
//! - Unix 遵循 XDG Base Directory 规范（`$XDG_CONFIG_HOME` / `$XDG_CACHE_HOME`）
//! - Windows 使用 `%APPDATA%` / `%LOCALAPPDATA%`
//! - 兼容读取 `sai-agent` 与旧版 `agy-tui` / `litemiyu-acp` 配置目录，实现无感迁移。

#![allow(missing_docs)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

const APP_DIR_NAME: &str = "sai-agent";
const LEGACY_AGY_TUI_DIR_NAME: &str = "agy-tui";
const LEGACY_APP_DIR_NAME: &str = "litemiyu-acp";

/// 返回用户偏好配置文件路径（`prefs.json`）。
pub fn prefs_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("prefs.json"))
}

/// 返回旧版配置路径候选列表（仅用于只读兼容迁移）。
pub fn legacy_prefs_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // 1. 优先检查更名之前的 agy-tui/prefs.json 与 litemiyu-acp/prefs.json
    if let Some(dir) = config_dir_for(LEGACY_AGY_TUI_DIR_NAME) {
        paths.push(dir.join("prefs.json"));
    }
    if let Some(dir) = config_dir_for(LEGACY_APP_DIR_NAME) {
        paths.push(dir.join("prefs.json"));
    }
    // 2. 回退检查早期 ~/.gemini/litemiyu-acp.json
    if let Some(home) = home_dir() {
        paths.push(home.join(".gemini").join("litemiyu-acp.json"));
    }
    paths
}

/// 返回自定义角色模板配置文件路径（`worker-roles.json`）。
pub fn worker_roles_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("worker-roles.json"))
}

/// 返回内置内核供应商与模型配置文件路径（`models.json`）。
pub fn kernel_models_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("models.json"))
}

/// 返回兼容 `agy-tui` 旧目录的 `models.json` 只读候选路径。
pub fn legacy_kernel_models_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(dir) = config_dir_for(LEGACY_AGY_TUI_DIR_NAME) {
        paths.push(dir.join("models.json"));
    }
    paths
}

/// 返回内置内核树状 JSONL 会话落盘根目录。
pub fn kernel_sessions_dir() -> PathBuf {
    config_dir()
        .map(|d| d.join("sessions"))
        .unwrap_or_else(|| std::env::temp_dir().join(APP_DIR_NAME).join("sessions"))
}

/// 返回内置内核跨会话持久化记忆存储根目录。
pub fn kernel_memories_dir() -> PathBuf {
    config_dir()
        .map(|d| d.join("memories"))
        .unwrap_or_else(|| std::env::temp_dir().join(APP_DIR_NAME).join("memories"))
}

/// 返回内置内核工具长输出落盘临时目录。
pub fn kernel_tool_output_dir() -> PathBuf {
    cache_dir()
        .map(|d| d.join("tool-outputs"))
        .unwrap_or_else(|| {
            std::env::temp_dir()
                .join(APP_DIR_NAME)
                .join("tool-outputs")
        })
}

/// 折叠用户主目录前缀为 `~`。
pub fn collapse_home_dir(path: &str) -> String {
    let Some(home) = home_dir() else {
        return path.to_string();
    };
    let home_str = home.to_string_lossy();
    let trimmed_home = home_str.trim_end_matches(['/', '\\']);
    if trimmed_home.is_empty() {
        return path.to_string();
    }
    if path == trimmed_home {
        return "~".to_string();
    }
    if let Some(rest) = path.strip_prefix(trimmed_home)
        && (rest.starts_with('/') || rest.starts_with('\\'))
    {
        return format!("~{rest}");
    }
    path.to_string()
}

/// 纯文件读取方式探测给定目录所在的 Git 分支名。
pub fn git_branch_in(dir: &Path) -> Option<String> {
    // 1. 沿祖先目录向上查找 `.git`（目录或 worktree 指针文件）
    let mut cur = Some(dir);
    let git_dir = loop {
        let candidate = cur?.join(".git");
        if candidate.is_dir() {
            break candidate;
        }
        if candidate.is_file() {
            let content = std::fs::read_to_string(&candidate).ok()?;
            let first = content.lines().next()?.trim();
            let raw_target = first.strip_prefix("gitdir:")?.trim();
            if raw_target.is_empty() {
                return None;
            }
            let target = PathBuf::from(raw_target);
            break if target.is_absolute() {
                target
            } else {
                cur?.join(target)
            };
        }
        cur = cur?.parent();
    };

    // 2. 读取 HEAD 文件解析当前分支或游离提交短哈希
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let line = head.lines().next()?.trim();
    if let Some(ref_path) = line.strip_prefix("ref:") {
        let trimmed = ref_path.trim();
        let branch = trimmed
            .strip_prefix("refs/heads/")
            .or_else(|| trimmed.strip_prefix("refs/tags/"))
            .or_else(|| trimmed.rsplit('/').next())
            .unwrap_or(trimmed);
        return (!branch.is_empty()).then(|| branch.to_string());
    }
    if line.len() >= 7 && line.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(format!("@{}", &line[..7]));
    }
    None
}

/// 返回 agy 本地会话脑目录（仅只读观察）。
pub fn agy_brain_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".gemini").join("antigravity-cli").join("brain"))
}

/// 校验会话或子代理 ID 是否安全。
pub fn is_safe_session_id(id: &str) -> bool {
    let trimmed = id.trim();
    if trimmed.is_empty() || trimmed.len() > 128 || trimmed == "." || trimmed == ".." {
        return false;
    }
    trimmed == id
        && trimmed
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// 拼接指定会话在 brain 目录下的 `transcript.jsonl` 路径。
pub fn agy_transcript_path(brain_root: &Path, session_id: &str) -> Option<PathBuf> {
    if !is_safe_session_id(session_id) {
        return None;
    }
    Some(
        brain_root
            .join(session_id.trim())
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl"),
    )
}

/// 将 `file://` URI 解析为本地文件路径。
pub fn parse_file_uri(uri: &str) -> Option<PathBuf> {
    parse_file_uri_for_platform(uri, cfg!(windows))
}

fn parse_file_uri_for_platform(uri: &str, is_windows: bool) -> Option<PathBuf> {
    let trimmed = uri.trim();
    // 1. 剥离 `file://` 与可选的 `localhost`
    let prefix = trimmed.get(..7)?;
    if !prefix.eq_ignore_ascii_case("file://") {
        return None;
    }
    let mut rest = &trimmed[7..];
    if let Some(after_host) = rest
        .get(..9)
        .filter(|h| h.eq_ignore_ascii_case("localhost"))
        .and_then(|_| rest.get(9..))
        && after_host.starts_with('/')
    {
        rest = after_host;
    }
    if rest.is_empty() {
        return None;
    }
    // 2. 百分号解码 UTF-8 字节序列
    let decoded = percent_decode(rest)?;
    if decoded.is_empty() {
        return None;
    }
    // 3. Windows 平台剥离 `/C:/` 前导斜杠并统一反斜杠
    if is_windows {
        let bytes = decoded.as_bytes();
        let norm = if bytes.len() >= 3
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
        {
            decoded[1..].replace('/', "\\")
        } else {
            decoded.replace('/', "\\")
        };
        return Some(PathBuf::from(norm));
    }
    Some(PathBuf::from(decoded))
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok()
}

/// 去除 Windows canonicalize 可能引入的 `\\?\` 前缀并执行跨平台路径规范化。
#[allow(
    clippy::disallowed_methods,
    reason = "已通过 strip_windows_verbatim_prefix 去除 Windows \\\\?\\ 前缀"
)]
pub(crate) fn canonicalize_clean(path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path).map(strip_windows_verbatim_prefix)
}

/// 去除 Windows canonicalize 可能引入的 `\\?\` 前缀。
pub(crate) fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{stripped}"));
        }
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    path
}

fn config_dir() -> Option<PathBuf> {
    config_dir_for(APP_DIR_NAME)
}

fn config_dir_for(app_dir_name: &str) -> Option<PathBuf> {
    resolve_config_dir_for(
        cfg!(windows),
        std::env::var_os("APPDATA"),
        std::env::var_os("XDG_CONFIG_HOME"),
        home_dir(),
        app_dir_name,
    )
}

fn cache_dir() -> Option<PathBuf> {
    resolve_cache_dir(
        cfg!(windows),
        std::env::var_os("LOCALAPPDATA"),
        std::env::var_os("XDG_CACHE_HOME"),
        home_dir(),
    )
}

pub(crate) fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn resolve_config_dir_for(
    is_windows: bool,
    appdata: Option<OsString>,
    xdg_config: Option<OsString>,
    home: Option<PathBuf>,
    app_dir_name: &str,
) -> Option<PathBuf> {
    if is_windows {
        if let Some(dir) = appdata.filter(|s| !s.is_empty()) {
            return Some(PathBuf::from(dir).join(app_dir_name));
        }
    } else if let Some(dir) = xdg_config.filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(dir).join(app_dir_name));
    }
    home.map(|h| h.join(".config").join(app_dir_name))
}

fn resolve_cache_dir(
    is_windows: bool,
    local_appdata: Option<OsString>,
    xdg_cache: Option<OsString>,
    home: Option<PathBuf>,
) -> Option<PathBuf> {
    if is_windows {
        if let Some(dir) = local_appdata.filter(|s| !s.is_empty()) {
            return Some(PathBuf::from(dir).join(APP_DIR_NAME));
        }
    } else if let Some(dir) = xdg_cache.filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(dir).join(APP_DIR_NAME));
    }
    home.map(|h| h.join(".cache").join(APP_DIR_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_xdg_and_default_unix_paths() {
        let home = Some(PathBuf::from("/home/tester"));
        let xdg_cfg = resolve_config_dir_for(
            false,
            None,
            Some(OsString::from("/etc/xdg-user")),
            home.clone(),
            APP_DIR_NAME,
        );
        assert_eq!(xdg_cfg, Some(PathBuf::from("/etc/xdg-user/sai-agent")));

        let def_cfg = resolve_config_dir_for(false, None, None, home.clone(), APP_DIR_NAME);
        assert_eq!(def_cfg, Some(PathBuf::from("/home/tester/.config/sai-agent")));

        let def_cache = resolve_cache_dir(false, None, None, home);
        assert_eq!(def_cache, Some(PathBuf::from("/home/tester/.cache/sai-agent")));
    }

    #[test]
    fn validates_agy_transcript_paths_and_parses_file_uris() {
        let root = PathBuf::from("/tmp/brain");
        let valid = agy_transcript_path(&root, "28348559-16f4-4b8e-847a-13f32e7bac97");
        assert!(valid.is_some());
        assert!(agy_transcript_path(&root, "../etc").is_none());
        assert_eq!(
            parse_file_uri_for_platform("file:///home/u/my%20dir/%E4%B8%AD.jsonl", false),
            Some(PathBuf::from("/home/u/my dir/中.jsonl"))
        );
        assert_eq!(
            parse_file_uri_for_platform("file:///C:/Users/demo/transcript.jsonl", true),
            Some(PathBuf::from(r"C:\Users\demo\transcript.jsonl"))
        );
    }
}
