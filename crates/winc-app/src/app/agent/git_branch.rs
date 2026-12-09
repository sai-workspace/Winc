//! 【Winc Agent】【工作区 Git 分支探测】面向任意 Agent 工作目录的零子进程 `.git/HEAD` 解析器：
//! - 向上遍历祖先目录定位标准 `.git/` 目录，同时兼容 worktree 与 submodule 的 `.git` 文本指针（`gitdir:`）；
//! - 准确解析常规分支（含 `feat/xxx` 多级分支）、分离头指针（7 位短提交哈希）及非 Git 目录；
//! - 内置 500ms 短时内存缓存并在工作区切换时主动失效，避免渲染帧产生磁盘 I/O 开销。

#![allow(
    clippy::disallowed_methods,
    reason = "Agent 工作区分支探测仅读取本机工作目录的 .git/HEAD 与 gitdir 指针"
)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 分支探测缓存有效期（兼顾终端切分支自动刷新与高频渲染零系统调用；切换工作区时主动失效）。
const CACHE_TTL: Duration = Duration::from_secs(2);
/// 内存缓存最大目录槽位数（超限时清空防增长）。
const MAX_CACHE_ENTRIES: usize = 32;

/// Agent 当前工作区解析出的 Git 分支信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentGitBranch {
    /// 展示用分支名（常规分支为 `main` / `feat/x`，分离头指针为 `@7位哈希`）。
    pub(crate) label: String,
    /// 当前是否处于分离头指针（Detached HEAD）状态。
    pub(crate) detached: bool,
    /// 当前目录是否归属链接工作树（Git Worktree）。
    pub(crate) is_worktree: bool,
}

type CacheEntry = (Instant, Option<AgentGitBranch>, bool);

fn branch_cache() -> &'static Mutex<HashMap<String, CacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 主动清空工作区 Git 分支缓存（在切换工作区或新建会话时调用以确保立即同步）。
pub(crate) fn invalidate_git_branch_cache() {
    if let Ok(mut guard) = branch_cache().lock() {
        guard.clear();
    }
}

/// 读取指定目录所属 Git 仓库的当前分支信息（带 500ms 短时内存缓存，非 Git 目录返回 `None`）。
///
/// 参数:
/// - `dir`: 待探测的工作目录路径
///
/// 返回:
/// - 处于 Git 仓库内时返回 `Some(AgentGitBranch)`，否则返回 `None`
pub(crate) fn cached_git_branch_for_dir(dir: &Path) -> Option<AgentGitBranch> {
    let key = dir
        .to_string_lossy()
        .trim()
        .trim_end_matches(['/', '\\'])
        .to_owned();
    if key.is_empty() {
        return None;
    }

    // 1. 优先命中内存缓存；若缓存已过期但存在历史结果，后台非阻塞刷新并先返回旧值，杜绝每 2s 绘制掉帧
    let mut need_async_refresh = false;
    if let Ok(mut guard) = branch_cache().lock()
        && let Some((checked_at, cached, refreshing)) = guard.get_mut(&key)
    {
        let out = cached.clone();
        if checked_at.elapsed() < CACHE_TTL {
            return out;
        }
        if !*refreshing {
            *refreshing = true;
            need_async_refresh = true;
        }
        if need_async_refresh {
            let bg_key = key.clone();
            let bg_dir = dir.to_path_buf();
            let _ = std::thread::Builder::new()
                .name("winc-git-branch".into())
                .spawn(move || {
                    let probed = probe_git_branch(&bg_dir);
                    if let Ok(mut g) = branch_cache().lock() {
                        if g.len() >= MAX_CACHE_ENTRIES && !g.contains_key(&bg_key) {
                            g.clear();
                        }
                        g.insert(bg_key, (Instant::now(), probed, false));
                    }
                });
        }
        return out;
    }

    // 2. 首次探测该工作区时同步填充一次基线，后续全部走内存命中 + 后台增量刷新
    let probed = probe_git_branch(dir);
    if let Ok(mut guard) = branch_cache().lock() {
        if guard.len() >= MAX_CACHE_ENTRIES && !guard.contains_key(&key) {
            guard.clear();
        }
        guard.insert(key, (Instant::now(), probed.clone(), false));
    }
    probed
}

/// 无缓存地直接探测目录 `dir` 所在的 Git 分支信息。
///
/// 参数:
/// - `dir`: 起始目录（支持仓库根目录、任意子目录与 Git Worktree）
///
/// 返回:
/// - 解析成功时返回 `Some(AgentGitBranch)`，非 Git 目录返回 `None`
pub(crate) fn probe_git_branch(dir: &Path) -> Option<AgentGitBranch> {
    let (git_dir, is_worktree) = locate_git_dir(dir)?;
    let head_raw = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    parse_head_content(&head_raw, is_worktree)
}

/// 向上遍历 `dir` 及其祖先目录定位 Git 元数据目录，并返回 `(git_dir, is_worktree)`。
fn locate_git_dir(dir: &Path) -> Option<(PathBuf, bool)> {
    let start = if dir.is_file() { dir.parent()? } else { dir };
    for ancestor in start.ancestors() {
        let dot_git = ancestor.join(".git");
        let Ok(meta) = std::fs::metadata(&dot_git) else {
            continue;
        };
        if meta.is_dir() {
            return Some((dot_git, false));
        }
        if meta.is_file() {
            let content = std::fs::read_to_string(&dot_git).ok()?;
            let raw = content
                .lines()
                .find_map(|line| line.trim().strip_prefix("gitdir:"))?
                .trim();
            if raw.is_empty() {
                return None;
            }
            let target = Path::new(raw);
            let resolved = if target.is_absolute() {
                target.to_path_buf()
            } else {
                ancestor.join(target)
            };
            let is_worktree = resolved.join("commondir").is_file();
            return Some((resolved, is_worktree));
        }
    }
    None
}

/// 解析 `.git/HEAD` 文件内容为结构化分支描述。
///
/// 参数:
/// - `raw`: `.git/HEAD` 文件文本内容
/// - `is_worktree`: 是否处于 Git Worktree 目录
///
/// 返回:
/// - 合法符号引用或提交哈希时返回 `Some(AgentGitBranch)`
fn parse_head_content(raw: &str, is_worktree: bool) -> Option<AgentGitBranch> {
    let first = raw.lines().next()?.trim();
    if first.is_empty() {
        return None;
    }
    if let Some(ref_part) = first.strip_prefix("ref:") {
        let r = ref_part.trim();
        if let Some(branch) = r.strip_prefix("refs/heads/")
            && !branch.is_empty()
        {
            return Some(AgentGitBranch {
                label: branch.to_owned(),
                detached: false,
                is_worktree,
            });
        }
        if let Some(tag) = r.strip_prefix("refs/tags/")
            && !tag.is_empty()
        {
            return Some(AgentGitBranch {
                label: tag.to_owned(),
                detached: true,
                is_worktree,
            });
        }
        let fallback = r.strip_prefix("refs/").unwrap_or(r);
        if !fallback.is_empty() {
            return Some(AgentGitBranch {
                label: fallback.to_owned(),
                detached: false,
                is_worktree,
            });
        }
        return None;
    }
    if first.len() >= 7 && first.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(AgentGitBranch {
            label: format!("@{}", &first[..7]),
            detached: true,
            is_worktree,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_probe_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "winc-agent-git-branch-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn probes_standard_nested_worktree_detached_and_non_git_dirs() {
        // 1. 标准仓库与嵌套子目录（含多级分支名）
        let root = temp_probe_root("standard");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/feat/winc-agent\n").unwrap();
        let nested = root.join("crates/winc-app/src");
        std::fs::create_dir_all(&nested).unwrap();
        let got = probe_git_branch(&nested).expect("子目录应向上解析出分支");
        assert_eq!(got.label, "feat/winc-agent");
        assert!(!got.detached);
        assert!(!got.is_worktree);

        // 2. 分离头指针（Detached HEAD）
        std::fs::write(
            root.join(".git/HEAD"),
            "67a7cd7b1234567890abcdef1234567890abcdef\n",
        )
        .unwrap();
        let detached = probe_git_branch(&root).expect("分离头指针应返回短哈希");
        assert_eq!(detached.label, "@67a7cd7");
        assert!(detached.detached);

        // 3. Linked Worktree（.git 为 gitdir: 指针文件且含 commondir）
        let wt_meta = root.join(".git/worktrees/wt-1");
        std::fs::create_dir_all(&wt_meta).unwrap();
        std::fs::write(wt_meta.join("HEAD"), "ref: refs/heads/fix/tray-branch\n").unwrap();
        std::fs::write(wt_meta.join("commondir"), "../..\n").unwrap();
        let wt_dir = temp_probe_root("worktree");
        std::fs::write(
            wt_dir.join(".git"),
            format!("gitdir: {}\n", wt_meta.display()),
        )
        .unwrap();
        let wt = probe_git_branch(&wt_dir).expect("Worktree 应解析出对应分支");
        assert_eq!(wt.label, "fix/tray-branch");
        assert!(!wt.detached);
        assert!(wt.is_worktree);

        // 4. 非 Git 目录（确保测试根目录及父链无 .git 时返回 None）
        let plain = temp_probe_root("non-git");
        if locate_git_dir(&plain).is_none() {
            assert!(probe_git_branch(&plain).is_none());
        }

        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::remove_dir_all(&wt_dir);
        let _ = std::fs::remove_dir_all(&plain);
    }
}
