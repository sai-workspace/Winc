//! 【宿主桥接】【外部目录单层浅扫描器】供 `@` 补全选取工作区外路径（如 `C:\`、`/etc/`、`~/`、`../`）使用：
//! 1. 严格仅扫描目标目录的直接子项（深度固定为 1，绝不递归遍历子目录）；
//! 2. 受条目上限（1500 条）、墙钟耗时上限（250ms）与取消令牌三重保护，避免大目录或网络盘拖慢界面；
//! 3. 直接使用 `DirEntry::file_type()` 避免逐项 `stat` 系统调用风暴。

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// 单个外部目录最多采集的直接子项上限（防止 `System32` 等巨型目录占用过多内存与 CPU）。
pub const MAX_EXTERNAL_DIR_ENTRIES: usize = 1_500;
/// 单个外部目录扫描最长墙钟耗时上限（防止慢速磁盘或网络盘阻塞后台线程）。
pub const MAX_EXTERNAL_DIR_SCAN_DURATION: Duration = Duration::from_millis(250);

/// 外部目录单层扫描产出的轻量条目元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalDirEntry {
    /// 条目文件名或目录名（不含父路径与尾随分隔符）
    pub name: String,
    /// 是否为目录（供补全菜单展示文件夹图标与选中后继续钻入下一级）
    pub is_dir: bool,
}

/// 后台异步单层外部目录扫描完成后回传给 GUI 的快照载荷。
#[derive(Debug, Clone)]
pub struct ExternalDirScanResult {
    /// 规范化目录缓存键（与前端 `ExternalPathCompletionCache` 键一致）
    pub dir_key: String,
    /// 发起扫描时分配的单调代际号，用于丢弃过期迟到批次
    pub generation: u64,
    /// 扫描得到的直接子项列表（目录在前、普通项优先、隐藏/系统项靠后）
    pub entries: Vec<ExternalDirEntry>,
    /// 是否因命中条目或耗时上限而提前截断
    pub truncated: bool,
}

/// 【工作区外补全】【可取消单层目录浅扫描】仅读取 `dir` 的直接子项，绝不递归。
///
/// 参数:
/// - `dir`: 要读取的目标目录绝对路径
/// - `cancel`: 取消令牌（用户继续切目录时置 `true` 立即中止）
///
/// 返回:
/// - `(采集到的直接子项列表, 是否触发上限截断)`
pub fn scan_external_dir_shallow(
    dir: &Path,
    cancel: &AtomicBool,
) -> (Vec<ExternalDirEntry>, bool) {
    if cancel.load(Ordering::Relaxed) {
        return (Vec::new(), false);
    }
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return (Vec::new(), false);
    };

    let started = Instant::now();
    let mut entries = Vec::with_capacity(64);
    let mut truncated = false;

    // 1. 仅单层枚举直接子项，每 64 项检查一次取消标志与耗时预算，避免高频系统时钟调用
    for (idx, item) in read_dir.enumerate() {
        if idx & 63 == 0
            && (cancel.load(Ordering::Relaxed)
                || started.elapsed() >= MAX_EXTERNAL_DIR_SCAN_DURATION)
        {
            truncated = !cancel.load(Ordering::Relaxed);
            break;
        }
        let Ok(entry) = item else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || name == ".DS_Store" || name == "desktop.ini" || name == "Thumbs.db" {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        // 对符号链接/Windows 目录联接仅用轻量判断，避免跨慢速网络挂载触发阻塞
        let is_dir = if ft.is_dir() {
            true
        } else if ft.is_symlink() {
            // 仅对非系统保留名检测链接目标是否为目录（如用户常用软链目录）
            !is_windows_system_noise(&name) && entry.path().is_dir()
        } else {
            false
        };
        entries.push(ExternalDirEntry { name, is_dir });
        if entries.len() >= MAX_EXTERNAL_DIR_ENTRIES {
            truncated = true;
            break;
        }
    }

    if cancel.load(Ordering::Relaxed) {
        return (Vec::new(), false);
    }

    // 2. 稳定排序：非隐藏/非系统项优先 -> 目录优先于文件 -> 忽略大小写字典序
    entries.sort_by(|a, b| {
        let a_low = is_deprioritized_entry(&a.name);
        let b_low = is_deprioritized_entry(&b.name);
        a_low
            .cmp(&b_low)
            .then_with(|| b.is_dir.cmp(&a.is_dir))
            .then_with(|| {
                a.name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase())
            })
            .then_with(|| a.name.cmp(&b.name))
    });

    (entries, truncated)
}

/// 判断条目是否为默认靠后展示的隐藏点文件或 Windows 根目录系统保留项。
fn is_deprioritized_entry(name: &str) -> bool {
    name.starts_with('.') || is_windows_system_noise(name)
}

/// 判断条目是否为 Windows 盘符根目录常见不可编辑系统文件/保留目录。
fn is_windows_system_noise(name: &str) -> bool {
    name.starts_with('$')
        || name.eq_ignore_ascii_case("System Volume Information")
        || name.eq_ignore_ascii_case("pagefile.sys")
        || name.eq_ignore_ascii_case("hiberfil.sys")
        || name.eq_ignore_ascii_case("swapfile.sys")
        || name.eq_ignore_ascii_case("DumpStack.log.tmp")
        || name.eq_ignore_ascii_case("Recovery")
}
