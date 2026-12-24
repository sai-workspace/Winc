//! 【Winc Agent】【历史会话删除】面向 Winc 桌面端提供带便携版内置目录覆盖的多后端会话删除入口。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use sai_core::session_discovery::{DiscoveryRoots, canonical_backend_id, delete_session};

/// 删除指定后端的一条本机历史会话文件。
///
/// 参数:
/// - `backend`: 后端标识（支持 `builtin` / `agy` / `codex` / `claude` 及别名）
/// - `session_id`: 待删除会话 ID
/// - `builtin_sessions_override`: 可选便携版内置会话根目录；未命中时回退默认内置会话目录
///
/// 返回:
/// - 成功删除的会话文件路径
pub fn delete_local_session(
    backend: &str,
    session_id: &str,
    builtin_sessions_override: Option<&Path>,
) -> Result<PathBuf> {
    let canonical = canonical_backend_id(backend);
    if session_id.trim().is_empty() {
        return Err(anyhow!("会话 ID 不能为空"));
    }

    // 1. 便携版内置目录优先，未命中时兼容回退默认内置会话根目录
    if canonical == "builtin"
        && let Some(dir) = builtin_sessions_override
    {
        let mut portable_roots = DiscoveryRoots::system_default();
        portable_roots.builtin_sessions = Some(dir.to_path_buf());
        match delete_session("builtin", session_id, &portable_roots) {
            Ok(path) => return Ok(path),
            Err(portable_err) => {
                let default_roots = DiscoveryRoots::system_default();
                if default_roots.builtin_sessions.as_deref() == Some(dir) {
                    return Err(portable_err);
                }
                return delete_session("builtin", session_id, &default_roots).with_context(|| {
                    format!(
                        "便携会话目录删除失败（{}），且默认内置会话目录未找到该会话",
                        portable_err
                    )
                });
            }
        }
    }

    // 2. 非便携版或外部后端直接使用对应默认根目录
    let roots = DiscoveryRoots::system_default();
    delete_session(&canonical, session_id, &roots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// 创建测试专用唯一临时目录，避免引入额外开发依赖。
    fn test_temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("winc-agent-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    /// 在临时根目录中写入一份最小可解析的内置会话 JSONL 文件。
    fn write_builtin_session(root: &Path, session_id: &str) -> PathBuf {
        let bucket = root.join("test-bucket");
        fs::create_dir_all(&bucket).expect("create bucket");
        let path = bucket.join(format!("{session_id}.jsonl"));
        let header = format!(
            r#"{{"type":"session","version":3,"id":"{session_id}","timestamp":"2026-01-01T00:00:00Z","cwd":"/tmp"}}"#
        );
        fs::write(&path, format!("{header}\n")).expect("write session");
        path
    }

    #[test]
    fn deletes_builtin_session_from_portable_override_and_rejects_repeat() {
        let temp = test_temp_dir("portable");
        let portable = temp.join("portable-sessions");
        let path = write_builtin_session(&portable, "portable-session-1");

        let deleted = delete_local_session("builtin", "portable-session-1", Some(&portable))
            .expect("delete portable session");
        assert_eq!(deleted, path);
        assert!(!path.exists());

        let second = delete_local_session("builtin", "portable-session-1", Some(&portable));
        assert!(second.is_err(), "second delete must fail");
        let _ = fs::remove_dir_all(&temp);
    }

    #[test]
    fn rejects_empty_id_and_unsupported_backend() {
        let temp = test_temp_dir("reject");
        assert!(delete_local_session("builtin", "  ", Some(&temp)).is_err());
        let err = delete_local_session("gemini", "sid-1", None).expect_err("unsupported backend");
        assert!(
            err.to_string().contains("暂不支持删除"),
            "unexpected error: {err}"
        );
        let _ = fs::remove_dir_all(&temp);
    }
}
