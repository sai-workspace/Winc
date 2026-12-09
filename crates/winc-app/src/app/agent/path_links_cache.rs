//! 【Winc Agent】【本地路径存在性探测与顶层目录内存集缓存】
//! 专责管理受配额与 TTL 约束的文件系统存在性查询：
//! 1. 按绝对路径缓存 `File` / `Dir` / `Missing` 探测结果（`MAX_PROBE_CACHE_ENTRIES` 上限防止长会话内存膨胀）；
//! 2. 按根目录懒加载顶层直接子项名称集合 `TopDirCache`，将伪相对路径、单段代码标识符与不存在根段拦截在零 `metadata` 阶段；
//! 3. 对超 `MAX_TOP_DIR_ENTRIES` 条目或不可读目录保守回退给带配额的 `probe`，避免产生漏判。

#![allow(
    clippy::disallowed_methods,
    reason = "Agent 本机路径存在性缓存仅在此模块内执行受配额与 TTL 约束的 metadata/read_dir"
)]

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 已存在路径的探测缓存有效期（秒）。
const HIT_PROBE_TTL: Duration = Duration::from_secs(15);
/// 不存在路径的探测缓存有效期（秒，短 TTL 便于工具刚生成文件后快速生效）。
const MISS_PROBE_TTL: Duration = Duration::from_secs(5);
/// 顶层目录条目名集合的缓存有效期（秒，用于零 `metadata` 过滤伪相对路径与单段代码标识符）。
const TOP_DIR_TTL: Duration = Duration::from_secs(15);
/// 探测缓存最大条目上限，超限时清空防止长会话内存膨胀。
const MAX_PROBE_CACHE_ENTRIES: usize = 4096;
/// 最多同时缓存多少个根目录的顶层条目名集合。
const MAX_TOP_DIR_CACHES: usize = 12;
/// 单个根目录扫描顶层条目时的最大上限，超限时保守回退防止超大目录阻塞主线程或漏判。
const MAX_TOP_DIR_ENTRIES: usize = 2048;

/// 路径存在性探测结果分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProbeKind {
    File,
    Dir,
    Missing,
}

/// 单条探测缓存项。
#[derive(Debug, Clone, Copy)]
struct CachedProbe {
    kind: ProbeKind,
    checked_at: Instant,
}

/// 单个根目录的顶层直接子项名称缓存。
struct TopDirCache {
    /// `Some(set)` 表示完整枚举了全部顶层直接子项；`None` 表示目录超上限截断或权限受限需保守放行。
    names: Option<HashSet<String>>,
    checked_at: Instant,
}

/// 进程内有界 TTL 本地路径存在性探测缓存（随 `AgentMarkdownCache` 持有）。
#[derive(Default)]
pub(crate) struct PathProbeCache {
    entries: HashMap<PathBuf, CachedProbe>,
    /// 按根目录缓存直接子项名称，按需懒加载且受 `MAX_TOP_DIR_CACHES` 上限约束。
    top_dirs: HashMap<PathBuf, TopDirCache>,
    /// 本会话内已验证存在的显式目录集合（供后续轮次省略仓库根路径时回退解析相对路径）。
    discovered_dirs: Vec<PathBuf>,
    /// 纪元号：工作区磁盘变化时自增以使旧排版缓存按需重验路径。
    pub(crate) epoch: u64,
    /// 测试态统计实际发出的磁盘 `metadata` 系统调用次数（生产构建零开销）。
    #[cfg(test)]
    pub(crate) stat_calls: usize,
    /// 测试态统计实际发出的磁盘 `read_dir` 系统调用次数（生产构建零开销）。
    #[cfg(test)]
    pub(crate) read_dir_calls: usize,
}

impl PathProbeCache {
    /// 返回当前路径探测纪元号（供 Read 工具预览缓存与 Markdown 缓存同步失效）。
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch
    }

    /// 清空全部探测结果并自增纪元号（在磁盘文件变更或切换会话时调用）。
    pub(crate) fn invalidate(&mut self) {
        self.entries.clear();
        self.top_dirs.clear();
        self.discovered_dirs.clear();
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// 返回本会话内已验证存在的显式绝对目录只读切片。
    pub(super) fn discovered_dirs(&self) -> &[PathBuf] {
        &self.discovered_dirs
    }

    /// 将已验证存在的显式绝对目录记入会话目录记忆（去重且受 `max_dirs` 上限约束）。
    ///
    /// 参数:
    /// - `dir`: 已确认存在的目录绝对路径
    /// - `max_dirs`: 会话级记忆目录最大数量
    pub(super) fn record_discovered_dir(&mut self, dir: PathBuf, max_dirs: usize) {
        if self.discovered_dirs.len() < max_dirs && !self.discovered_dirs.iter().any(|d| d == &dir) {
            self.discovered_dirs.push(dir);
        }
    }

    /// 检查给定路径的存在性类型（命中缓存直接返回，否则在预算允许范围内执行单次 `metadata`）。
    ///
    /// 参数:
    /// - `path`: 已补全的绝对路径
    /// - `now`: 当前单调时间戳
    /// - `budget`: 本次排版剩余的新磁盘探测配额
    ///
    /// 返回:
    /// - 路径存在类型；若超配额未探测则返回 `ProbeKind::Missing`
    pub(super) fn probe(&mut self, path: &Path, now: Instant, budget: &mut usize) -> ProbeKind {
        // 1. 优先命中带差异 TTL 的进程内缓存
        if let Some(cached) = self.entries.get(path) {
            let ttl = if cached.kind == ProbeKind::Missing {
                MISS_PROBE_TTL
            } else {
                HIT_PROBE_TTL
            };
            if now.saturating_duration_since(cached.checked_at) <= ttl {
                return cached.kind;
            }
        }
        // 2. 超出单次排版配额时直接短路，避免阻塞渲染线程
        if *budget == 0 {
            return ProbeKind::Missing;
        }
        *budget -= 1;
        #[cfg(test)]
        {
            self.stat_calls += 1;
        }

        // 3. 执行单次轻量 metadata 探测并按容量上限写回缓存
        let kind = match std::fs::metadata(path) {
            Ok(meta) if meta.is_file() => ProbeKind::File,
            Ok(meta) if meta.is_dir() => ProbeKind::Dir,
            _ => ProbeKind::Missing,
        };
        if self.entries.len() >= MAX_PROBE_CACHE_ENTRIES && !self.entries.contains_key(path) {
            // 柔和淘汰过期项与最老的一半条目，避免全清造成系统调用雪崩
            self.entries.retain(|_, v| {
                let ttl = if v.kind == ProbeKind::Missing {
                    MISS_PROBE_TTL
                } else {
                    HIT_PROBE_TTL
                };
                now.saturating_duration_since(v.checked_at) <= ttl
            });
            if self.entries.len() >= MAX_PROBE_CACHE_ENTRIES {
                let mut ages: Vec<Instant> = self.entries.values().map(|v| v.checked_at).collect();
                ages.sort_unstable();
                let cutoff = ages[ages.len() / 2];
                self.entries.retain(|_, v| v.checked_at > cutoff);
            }
        }
        self.entries
            .insert(path.to_path_buf(), CachedProbe { kind, checked_at: now });
        kind
    }

    /// 零 `metadata` 快判某个首段名称是否可能存在于指定根目录的直接子项集合中（每 15 秒至多 1 次 `read_dir`）。
    ///
    /// 参数:
    /// - `root`: 待查根目录
    /// - `name`: 候选首段目录名或单段文件名
    /// - `now`: 当前单调时间戳
    ///
    /// 返回:
    /// - 完整集合中命中返回 `true`；目录超上限或权限受限时保守返回 `true` 交由带配额的 `probe` 判定
    pub(super) fn has_top_level_entry(&mut self, root: &Path, name: &str, now: Instant) -> bool {
        if root.as_os_str().is_empty() || name.is_empty() {
            return false;
        }
        let fresh = self
            .top_dirs
            .get(root)
            .is_some_and(|c| now.saturating_duration_since(c.checked_at) <= TOP_DIR_TTL);
        if !fresh {
            self.refresh_top_dir(root, now);
        }
        let Some(cache) = self.top_dirs.get(root) else {
            return true;
        };
        let Some(names) = &cache.names else {
            return true;
        };
        if cfg!(windows) {
            names.contains(&name.to_ascii_lowercase())
        } else {
            names.contains(name)
        }
    }

    /// 刷新指定根目录的顶层直接子项名称集合缓存（超上限截断时退化为 `None` 保守放行）。
    ///
    /// 参数:
    /// - `root`: 目标根目录
    /// - `now`: 当前单调时间戳
    fn refresh_top_dir(&mut self, root: &Path, now: Instant) {
        if self.top_dirs.len() >= MAX_TOP_DIR_CACHES && !self.top_dirs.contains_key(root)
            && let Some(oldest) = self
                .top_dirs
                .iter()
                .min_by_key(|(_, c)| c.checked_at)
                .map(|(k, _)| k.clone())
        {
            self.top_dirs.remove(&oldest);
        }
        #[cfg(test)]
        {
            self.read_dir_calls += 1;
        }
        let names = match std::fs::read_dir(root) {
            Ok(rd) => {
                let mut set = HashSet::new();
                let mut truncated = false;
                for entry in rd.flatten() {
                    if set.len() >= MAX_TOP_DIR_ENTRIES {
                        truncated = true;
                        break;
                    }
                    if let Ok(s) = entry.file_name().into_string() {
                        if cfg!(windows) {
                            set.insert(s.to_ascii_lowercase());
                        } else {
                            set.insert(s);
                        }
                    }
                }
                (!truncated).then_some(set)
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Some(HashSet::new()),
            Err(_) => None,
        };
        self.top_dirs.insert(
            root.to_path_buf(),
            TopDirCache {
                names,
                checked_at: now,
            },
        );
    }
}
