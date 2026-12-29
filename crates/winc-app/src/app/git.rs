//! Git 模块的界面线程部分：决定何时刷新仓库状态，收到结果后更新文件树、状态栏和已打开的差异；
//! 读取文件在 `HEAD` 中的版本并打开差异。
//!
//! 模块关闭或打开的目录不在仓库中时不查找 `git`，也不启动线程。`git status` 在后台线程上运行，
//! 同一时刻最多一次，运行期间又有变化时在完成后补做一次。打开差异时，读取 `HEAD` 与磁盘内容、
//! 判断二进制与大小、解码和逐行比较都在后台完成，界面线程只提供文档内容的快照。

pub(crate) mod blame;
pub(crate) mod branch;
pub(super) mod changes;
pub(crate) mod clone;
pub(crate) mod combined;
pub(super) mod commit;
mod diffs;
mod discovery;
pub(super) mod fetch;
pub(crate) mod form;
mod image;
mod line_counts;
pub(crate) mod location_picker;
pub(crate) mod log;
pub(crate) mod merge;
pub(crate) mod panel;
pub(crate) mod question;
pub(crate) mod rebase;
mod refresh;
mod repo_list;
mod repository;
pub(super) mod rewrite;
mod status;
mod stepping;
mod tree_marks;
mod trust;
mod web;
mod workspace;
pub(crate) mod worktree;

use crate::app::NoticeAction;
use crate::app::scroll::set_scroll_line;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ropey::Rope;
use winc_editor::diff_view::{BlameSource, DiffSide, DiffView};
use winc_editor::encoding::{decode_known, decode_unknown};
use winc_editor::format::Cancel;
use winc_editor::git::{self, Branch, Change, Git, Stash, Status, Unavailable, Worktree};
use winc_editor::shell::Shell;
use winc_editor::{DocumentId, Encoding, LARGE_FILE, looks_binary};
use winc_i18n::t;

use super::diff::worktree_title;
pub(crate) use diffs::DiffKind;
// Git 的测试（只在 Unix 上编译）按 `crate::app::git::Target` 打开差异。
use super::{App, Focus, UserEvent};
use crate::app::NoticeKind;
#[cfg(all(test, unix))]
pub(super) use diffs::Target;
use diffs::{DiffTab, Prepared};
use winc_layout::SidebarView;

/// Git 视图可见时补查本地状态的间隔；系统漏发通知时定期重新读取（取自调参）。
const STATUS_RECHECK: Duration = Duration::from_secs(5);
/// Git 视图可见时补查远端状态的间隔，减少监视范围不足时的远端请求。
const REMOTE_STATUS_RECHECK: Duration = Duration::from_secs(15);
/// 文件监视触发的后台刷新合并等待时长：多 Agent 密集写工作树时把连续事件合并为一次，避免进程风暴。
const WATCH_COALESCE: Duration = Duration::from_millis(350);
/// 后台其他分支/标签变动触发的日志重拉合并等待时长：避免多 Agent 连续提交时提交图反复清空重建。
const LOG_RELOAD_COALESCE: Duration = Duration::from_millis(300);

/// 界面线程与各后台任务共用的 [`Git`]。
///
/// 第一个找到 `git` 的任务写入结果，之后的任务直接使用；未找到时不写入，由下一个任务重新查找
/// （用户可能刚安装 `git`）。每个 [`Git`] 各自记录仓库的信任状态，共用同一个实例才能使用户对
/// 仓库配置的信任决定在各任务之间一致。
#[derive(Debug, Clone, Default)]
pub(crate) struct SharedGit(Arc<Mutex<Option<Git>>>);

impl SharedGit {
    /// 返回已找到的 `git`；尚未查找或未找到时返回 `None`。
    pub(crate) fn get(&self) -> Option<Git> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 返回共用的 `git`，尚未找到时就地查找并写入；两个任务同时找到时保留先写入的结果。
    ///
    /// 第一次查找需要等待读取用户 shell 的环境，因此只在后台线程上调用。
    pub(in crate::app) fn resolve(
        &self,
        shell: &Shell,
        program: Option<&str>,
    ) -> Result<Git, Unavailable> {
        if let Some(git) = self.get() {
            return Ok(git);
        }
        let found = match Git::find_with(shell, program) {
            // Windows 上安装 `git` 会改动系统记录的 `PATH`，有变化时再找一次。
            Err(Unavailable::NotInstalled) if cfg!(windows) && shell.refresh_path() => {
                Git::find_with(shell, program)?
            }
            found => found?,
        };
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(slot.get_or_insert(found).clone())
    }

    /// 记录已找到的 `git`，之后不再查找。
    pub(super) fn keep(&self, git: Git) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(git);
    }
}

/// 返回后台任务找不到 `git` 时向用户显示的原因。
pub(in crate::app) fn unusable(e: &Unavailable) -> String {
    t!("git-unusable", error = e.to_string())
}

/// 一次后台刷新的结果。
struct Outcome {
    /// 刷新的仓库；结果送达时当前仓库已更换则丢弃。
    root: PathBuf,
    /// 读取到的状态；失败时为原因。
    status: Result<Status, String>,
    /// 失败的原因是否为没有可用的 `git`。
    missing: bool,
    /// 分支、储藏与工作树列表。
    ///
    /// 状态读取失败，或本次只刷新状态（[`App::git_refresh_status`]）时不读取。
    refs: Option<Refs>,
}

/// 随 `.git/config` 变化或首次打开仓库时读取的低频仓库配置。
struct RepoConfig {
    /// 远程和本分支的推送、拉取设置。
    sync: git::SyncSettings,
    /// 仓库的公共 Git 目录；取不到时为 `None`。
    common_dir: Option<PathBuf>,
    /// 提交信息模板（见 [`Git::commit_template`]），没有配置或读不到时为 `None`。
    template: Option<String>,
}

/// 与状态一起刷新的列表；这些列表只随 `.git` 中的内容变化。
struct Refs {
    /// 本地和远程分支，本地的在前。
    branches: Vec<Branch>,
    /// 各个标签的名字，最近创建的在前。
    tags: Vec<String>,
    /// 仓库配置；首次读取、手动刷新、切换分支或配置变化时读取。
    config: Option<RepoConfig>,
    /// 储藏，最新的在前。
    stashes: Vec<Stash>,
    /// 最近切换到过的分支名，最近的在前。
    recent_branches: Vec<String>,
    /// 工作树列表；读取失败（`git` 版本过旧、超时）时为 `None`，保留此前的列表，
    /// 否则被占用的分支、窗口标题和新建工作树的存放位置都会出错。
    worktrees: Option<Vec<Worktree>>,
    /// 仓库所在系统中用户的主目录。
    home: Option<PathBuf>,
    /// 仓库所在系统中 `git` 的主、次版本号；读不出时为 `None`。
    version: Option<(u32, u32)>,
    /// 最近提交的作者和自己写的提交信息（见 [`Git::recent_history`]）；这次没有读时为 `None`。
    history: Option<winc_editor::git::RecentHistory>,
}

/// 读取各位置的分支和改动数时，每读完多少个位置写入一次结果（个）。
///
/// 各位置逐个读取，同时只运行一个 `git` 进程。仓库很多时先读完的位置不必等待其余位置。
const SUMMARY_BATCH: usize = 32;

/// 后台仓库扫描的结果。
struct ScannedRepositories {
    /// 查找的根目录。
    dir: PathBuf,
    /// 找到的仓库列表。
    found: Vec<PathBuf>,
    /// 确认已不存在的已知仓库列表。
    missing: Vec<PathBuf>,
}
/// 多仓库「推送提交」对话框中的单个仓库条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushRepoEntry {
    /// 仓库根目录。
    pub root: PathBuf,
    /// 展示名（仓库目录名）。
    pub name: String,
    /// 在工作区仓库列表中的下标（用于稳定着色）。
    pub color_index: usize,
    /// 当前本地分支名。
    pub branch: String,
    /// 推送目标远程名（如 `origin`）。
    pub remote: String,
    /// 推送目标分支名（如 `main`）。
    pub target: String,
    /// 该分支尚未设置上游，推送时需要 `-u` 发布。
    pub publish: bool,
    /// 会送出的提交预览。
    pub commits: git::TransferPreview,
    /// 是否勾选一并推送（有待推提交或待发布时默认勾选）。
    pub checked: bool,
}

/// 判断仓库 `root` 的当前分支是否已设置上游跟踪分支。
pub(in crate::app::git) fn repo_has_upstream(git: &winc_editor::git::Git, root: &Path) -> bool {
    git.operate(
        root,
        &[
            "rev-parse",
            "--abbrev-ref",
            "--symbolic-full-name",
            "@{upstream}",
        ],
    )
    .is_ok()
}

impl PushRepoEntry {
    /// 在后台读出工作区内仓库 `root` 的当前分支、推送目标和待推提交。
    ///
    /// 处于分离头指针或没有可用远程仓库时返回 `None`。
    pub fn read(git: &winc_editor::git::Git, root: &Path, color_index: usize) -> Option<Self> {
        let branch = git
            .operate(root, &["symbolic-ref", "--short", "HEAD"])
            .ok()?
            .trim()
            .to_owned();
        if branch.is_empty() {
            return None;
        }
        let dest = git.push_destination(root, None)?;
        let publish = !repo_has_upstream(git, root);
        let intent = if publish {
            commit::PushIntent::Publish(dest.0.clone())
        } else {
            commit::PushIntent::Push
        };
        let outgoing = PushPreview::outgoing(&intent, Some(&dest));
        let commits = git
            .outgoing(root, outgoing, "HEAD", commit::PUSH_PREVIEW)
            .unwrap_or_default();
        let checked = commits.total > 0 || publish;
        Some(Self {
            name: winc_editor::display_name(root).into_owned(),
            root: root.to_path_buf(),
            color_index,
            branch,
            remote: dest.0,
            target: dest.1,
            publish,
            commits,
            checked,
        })
    }
}

/// 等着确认的推送：要做的推送、推送的源、会送出的提交和实际推到的目标。
pub struct PushPreview {
    pub intent: commit::PushIntent,
    /// 推送的源：当前分支、其他本地分支，或推送到某个提交为止。
    pub source: commit::PushSource,
    /// 预览中的提交以及据以计算的远程跟踪分支位置。
    pub commits: git::TransferPreview,
    /// 实际推到的（远程，目标），见 `Git::push_destination`；发布同名分支或无法确定时为 `None`。
    pub destination: Option<(String, String)>,
    /// 多仓库工作区中全部可推送仓库的统一列表（含当前仓库；单仓库或按提交/指定分支推送时为空）。
    pub repos: Vec<PushRepoEntry>,
}

impl PushPreview {
    /// 不列出提交的预览：读不出会送出的提交时仍然确认。
    pub fn empty(intent: commit::PushIntent, source: commit::PushSource) -> Self {
        Self {
            intent,
            source,
            commits: git::TransferPreview::default(),
            destination: None,
            repos: Vec::new(),
        }
    }

    /// 在后台读出从 `source` 推送的实际目标及提交。发布其他分支时按该分支的配置选择远程。
    ///
    /// # Errors
    ///
    /// 读不出其他分支的目标或指定提交的预览时返回 `git` 给出的原因。
    pub fn read(
        git: &winc_editor::git::Git,
        root: &Path,
        mut intent: commit::PushIntent,
        source: commit::PushSource,
    ) -> Result<Self, String> {
        let destination = match &source {
            commit::PushSource::Branch(name) => {
                let publish = matches!(intent, commit::PushIntent::Publish(_));
                let (remote, target) = git.branch_destination(root, name, publish)?;
                if publish {
                    intent = commit::PushIntent::Publish(remote.clone());
                }
                let target = target
                    .strip_prefix("refs/heads/")
                    .map(str::to_owned)
                    .unwrap_or(target);
                Some((remote, target))
            }
            _ => git.push_destination(
                root,
                match &intent {
                    commit::PushIntent::Publish(remote) => Some(remote),
                    _ => None,
                },
            ),
        };
        // 发布到的同名分支已存在时按它的位置计算，强制推送据此检查远程分支有没有变化。
        let published = match (&intent, &destination) {
            (commit::PushIntent::Publish(remote), None) => git
                .current_branch(root, &Cancel::default())
                .filter(|branch| {
                    let tip = git.tracking_tip(root, remote, branch);
                    tip.is_ok_and(|tip| !tip.is_empty())
                })
                .map(|branch| (remote.clone(), branch)),
            _ => None,
        };
        let outgoing = Self::outgoing(&intent, destination.as_ref().or(published.as_ref()));
        // 预览失败仍保留已解析的目标，不能把评审引用回退到普通上游分支。
        let commits = match git.outgoing(root, outgoing, &source.rev(), commit::PUSH_PREVIEW) {
            Err(e) if matches!(source, commit::PushSource::Commit(_)) => return Err(e),
            result => result.unwrap_or_default(),
        };
        Ok(Self {
            intent,
            source,
            commits,
            destination,
            repos: Vec::new(),
        })
    }

    /// 默认目标与手动输入使用相同的预览规则。Gerrit 评审按实际目标分支预览。
    fn outgoing<'a>(
        intent: &commit::PushIntent,
        target: Option<&'a (String, String)>,
    ) -> git::Outgoing<'a> {
        if let Some((remote, branch)) = target
            && (!branch.starts_with("refs/")
                || branch.starts_with("refs/heads/")
                || branch.starts_with(git::REVIEW_PREFIX))
        {
            return git::Outgoing::To { remote, branch };
        }
        match intent {
            commit::PushIntent::Publish(_) => git::Outgoing::Publish,
            _ => git::Outgoing::Upstream,
        }
    }
}

/// Git 模块的状态。
pub(crate) struct GitState {
    /// Agent 会话工作区与 IDE 工作区之间的 Git 查找范围。
    agent_workspace: workspace::AgentWorkspace,
    /// 当前仓库的根目录；模块关闭或目录中没有仓库时为 `None`。
    pub root: Option<PathBuf>,
    /// 打开的目录中可用的仓库（见 [`App::git_discover`]）；有多个时由位置选择器列出。
    pub repositories: Vec<PathBuf>,
    /// 上次跟随的标签（[`App::git_follow_active`]）；只在切换标签时查找文件所在的仓库。
    followed: Option<DocumentId>,
    /// 后台查找远端标签所在仓库的结果，见 [`App::git_take_followed`]。
    follow_found: Arc<Mutex<Option<repo_list::FoundRoot>>>,
    /// 用户对该目录仓库列表的调整：手动添加的仓库和从列表中移除的仓库。
    pub(crate) edits: winc_config::SessionRepositories,
    /// 后台查找手动添加的仓库的结果，见 [`App::git_take_added`]。
    added: Arc<Mutex<Option<repo_list::FoundRoot>>>,
    /// 正在进行的增删行数统计，见 `line_counts` 模块。
    line_counts_running: Option<Cancel>,
    /// 最近一次开始的增删行数统计的代数，只采用这一次的结果。
    line_counts_serial: u64,
    /// 后台统计完成的增删行数：（代数，结果）。
    line_counts_done: Arc<Mutex<Option<(u64, winc_editor::git::LineCounts)>>>,
    /// 各仓库未跟踪文件的行数缓存：统计增删行数时只重新读取有变化的未跟踪文件。
    untracked_lines: Arc<winc_editor::git::UntrackedLines>,
    /// 上次查找嵌套仓库时的（状态的代数，各仓库状态的版本），见
    /// [`App::adopt_nested_repositories`]。
    nested_seen: (u64, u64),
    /// 各仓库最近一次读取的状态；位置选择器据此显示分支和改动数，切换仓库时先显示该状态。
    summaries: Arc<Mutex<HashMap<PathBuf, Status>>>,
    /// `summaries` 每改一次加 1（后台读到新状态、切换仓库时放进、取出）：按它缓存由这些状态
    /// 排出来的东西（见 `App::commit_other_rows`）。
    summaries_version: Arc<std::sync::atomic::AtomicU64>,
    /// 上次按其他仓库的状态更新差异标签时 `summaries_version` 的值（见
    /// [`App::refresh_other_diffs`]）。
    diffs_seen: u64,
    /// 各仓库最近一次读取的工作树；位置选择器据此在仓库下列出工作树。
    summary_worktrees: Arc<Mutex<HashMap<PathBuf, Vec<Worktree>>>>,
    /// 离开各仓库时记下的分支、储藏、工作树和上一次提交，切换回去时先显示。
    kept: HashMap<PathBuf, location_picker::KeptRefs>,
    /// 排好的全部位置，见 `App::cached_places`。
    places: std::cell::RefCell<Option<location_picker::PlacesCache>>,
    /// 当前仓库各工作树相对当前 `HEAD` 的差异，与 `summaries` 一起读取。
    summary_divergence: Arc<Mutex<HashMap<PathBuf, location_picker::Divergence>>>,
    /// 正在运行的读取；重新读取全部仓库时取消。
    summaries_running: Option<Cancel>,
    /// 正在运行的读取尚未读到的仓库，读取结束后为 `None`。
    summaries_queue: Arc<Mutex<Option<VecDeque<PathBuf>>>>,
    /// 监视通知要求重读其他仓库的时刻和仓库集合。
    summaries_due: Option<(Instant, HashSet<PathBuf>)>,
    /// 上次读取全部仓库之后，仓库列表不变时各仓库的状态是否仍可能已变化。
    summaries_stale: bool,
    /// 当前仓库的状态刷新后是否重读其他仓库：变化可能不只发生在当前仓库时为 `true`。
    pub(in crate::app) others_wanted: bool,
    /// 后台深层查找（[`App::git_scan_repositories`]）的结果。
    scanned: Arc<Mutex<Option<ScannedRepositories>>>,
    /// 正在运行的深层查找；重新查找时取消。
    scan_running: Option<Cancel>,
    /// 查找期间收到的新仓库变化通知：`Some(true)` 表示需要完整重扫，`Some(false)` 表示仅核对已知仓库。
    scan_again: Option<bool>,
    /// 各工作区目录生效的 `git.ignoredRepositories` 规则（用户配置与项目配置合并）。
    pub(in crate::app) ignored_repositories: HashMap<PathBuf, repo_list::IgnoredRepositories>,
    /// 共用的 `git`（[`SharedGit`]），第一次使用时在后台查找。
    pub(super) tool: SharedGit,
    /// 最近一次成功的 `git status`。
    pub status: Option<Status>,
    /// 本地和远程分支（本地分支在前），与状态一起刷新。
    pub branches: Arc<Vec<Branch>>,
    /// 当前仓库的各个标签，最近创建的在前；分支选择器的「标签」一组列出它们。
    pub tags: Vec<String>,
    /// 仓库配置的远程名，与状态一起刷新。
    pub remotes: Arc<Vec<String>>,
    /// 仓库配置的远程仓库和地址，与状态一起刷新。
    pub remote_list: Vec<winc_editor::git::Remote>,
    /// 发布当前分支时使用的远程，与状态一起刷新；没有远程时为 `None`。
    pub publish_remote: Option<String>,
    /// 「推送」当前分支实际推到的地方（见 `Git::sync_settings`），与状态一起刷新。菜单、提示
    /// 据此写明去向：它可能不是上游，例如配置了代码评审的引用。
    pub push_target: Option<String>,
    /// 拉取当前分支时是否配置为变基，与状态一起刷新；「拉取自…」的「变基」默认按它勾选。
    pub pull_rebase: bool,
    /// 储藏，最新的在前，与状态一起刷新。
    pub stashes: Vec<Stash>,
    /// 最近切换到过的分支名，最近的在前，与状态一起刷新。
    pub recent_branches: Vec<String>,
    /// 仓库的工作树，主工作树在最前，与状态一起刷新；只有一个工作树时为空。
    pub worktrees: Vec<Worktree>,
    /// 仓库所在系统中用户的主目录，与分支一起刷新；`git.worktreeRoot` 开头的 `~/` 展开为该目录。
    pub home: Option<PathBuf>,
    /// 最近一次刷新失败的原因（找不到 `git`、`git` 报错）；刷新成功后清除。
    pub problem: Option<String>,
    /// `problem` 是否为没有可用的 `git`：这时提交视图不写「点击刷新按钮重试」。
    pub missing: bool,
    /// 状态的版本号，每更新一次加 1；提交视图据此判断绘制时记录的行是否仍然有效。
    pub generation: u64,
    /// 分支、标签、最近分支或折叠目录的版本号，变动时加 1；日志分支面板据此命中缓存。
    pub(crate) refs_version: u64,
    /// 文件树使用的各路径状态（[`Status::decorations`]）。
    pub decorations: HashMap<PathBuf, Change>,
    /// 其他仓库的各路径状态，见 [`GitState::change_of`]。
    other_marks: tree_marks::OtherMarks,
    /// 被忽略且未跟踪的文件和目录（[`Status::ignored`]）。
    ///
    /// 文件树以淡色绘制这些路径，其下的变化不触发状态刷新。
    ignored_paths: HashSet<PathBuf>,
    /// 正在运行的刷新；`None` 表示没有在运行。
    running: Option<Cancel>,
    /// 下一次补查状态的时刻，Git 视图不可见或正在刷新时不安排。
    recheck_due: Option<Instant>,
    /// 文件监视合并刷新到期时刻：在窗口期内吸收连续事件，到期后合并执行一次刷新。
    pub(super) refresh_due: Option<Instant>,
    /// 后台其他分支/标签变动后的日志重拉合并到期时刻。
    pub(super) log_reload_due: Option<Instant>,
    /// 运行期间是否又收到刷新请求；为真时完成后再刷新一次。
    again: bool,
    /// 下一次刷新是否同时读取分支与储藏（由 [`App::git_refresh`] 设置，读取时清除）。
    refs_wanted: bool,
    /// 下一次引用刷新是否同时重读低频仓库配置（远程、提交模板、变基配置等）。
    config_wanted: bool,
    /// 刚完成的操作可能改动了引用（标签、远程分支）：下一次读到状态时重新读取已打开的日志。
    ///
    /// 状态中只能看出 `HEAD` 和分支的变化，标签的增删看不出。
    logs_outdated: bool,
    /// 已打开的 Git 差异标签；状态刷新后按需原地更新，标签关闭时移除。
    diff_tabs: HashMap<DocumentId, DiffTab>,
    /// 「未提交的更改」标签；没有打开时为 `None`。
    pub(crate) combined: Option<combined::CombinedTab>,
    /// 最近一次切换到的文件。
    stepped: Option<stepping::Stepped>,
    /// 最近一次预览请求的序号。
    pub(super) preview_seq: u64,
    /// 冲突文件单击发起的预览，用于在双击打开文件时取消。
    conflict_preview: Option<diffs::ConflictPreview>,
    /// 本次运行中已询问过是否信任的仓库配置指纹（[`git::Risks::fingerprint`]）。
    ///
    /// 用户选择不信任后本次运行不再询问，下次启动时重新询问。
    asked_trust: Vec<u64>,
    /// 需要询问是否信任、但提示框未能弹出（窗口上已有其他提示框）；为 `true` 时由
    /// [`App::tick`] 再次询问。
    trust_due: bool,
    sender: Sender<Outcome>,
    receiver: Receiver<Outcome>,
    prepared: (Sender<Prepared>, Receiver<Prepared>),
    /// 提交视图：勾选、提交信息。
    pub commit: commit::CommitState,
    /// 行号栏的改动标记和已展开的改动卡片。
    pub changes: changes::LineChanges,
    /// 提交视图上下文一行中各控件宽度的过渡。
    pub context_row: commit::ContextRow,
    /// 日志标签的后台通道和点击区域。
    pub log: log::LogState,
    /// 窗口底部的 Git 面板和其中的日志。
    pub panel: panel::GitPanel,
    /// 逐行追溯（`git blame`）的状态。
    pub blame: blame::BlameState,
    /// 正在进行的分支操作。
    pub branch: branch::BranchState,
    /// 文件内合并冲突的解决状态：识别出的冲突与可点击区域。
    pub merge: merge::MergeState,
    /// 位置选择器是否列出全部仓库和它们的工作树；否则只列当前仓库的工作树。
    pub location_all: bool,
    /// 后台读到的、等着确认的推送：要做的推送、会送出的提交的标题和总数（见
    /// [`App::ask_push`]）。
    pub push_preview: Arc<Mutex<Option<PushPreview>>>,
    /// 推送或拉取对话框改了目标后在后台读到的提交（见 [`App::refresh_transfer_list`]）。
    pub(super) transfer_commits: Arc<Mutex<Option<git::TransferPreview>>>,
    /// 克隆对话框的目标目录在后台检查的结果，按完成的先后排列（见 [`App::refresh_clone_check`]）。
    pub(in crate::app) clone_check: Arc<Mutex<Vec<(PathBuf, clone::CloneTarget)>>>,
    /// 正在进行的克隆的总进度（百分点），由克隆的线程写入（见 [`App::submit_clone`]）；还没有
    /// 进度时为 [`clone::NO_PROGRESS`]。
    pub(in crate::app) clone_progress: Arc<std::sync::atomic::AtomicU8>,
    /// 已提示过 `git` 版本过低：每次运行只提示一次。
    pub(super) old_git_warned: bool,
    /// 定时获取的状态（见 [`fetch`]）。
    pub(super) auto_fetch: fetch::AutoFetch,
    /// 当前仓库最近提交的作者（`名字 <邮箱>`），提交按钮的菜单里用来添加共同作者。
    pub(crate) authors: Vec<String>,
    /// 当前仓库里自己最近写的提交信息，最近的在前：在别处（终端、其他工具）提交的也在其中，
    /// 补在本程序记住的提交信息后面。
    pub(crate) own_messages: Vec<String>,
    /// 仓库配置的当前用户的邮箱（见 [`winc_editor::git::RecentHistory::me`]）；日志的作者筛选里
    /// 「我」按它筛选。没有读到时为空。
    pub(crate) my_email: String,
    /// 上次读取作者时的提交号。切换仓库时清空。
    authors_for: Option<String>,
    /// 已经读过 `git` 版本的仓库：每个仓库每次运行只读一次，不随每次刷新多运行一条命令。
    version_read: HashSet<PathBuf>,
    /// 输出标签的文档标识和已显示的字节数。
    output_shown: Option<(DocumentId, u64)>,
    /// 输出标签已打开且没有待处理的更新通知。
    output_ready: Arc<std::sync::atomic::AtomicBool>,
    /// 分支选择器里改变过默认展开状态的目录：（是否远程，目录路径）。
    pub branch_folders: HashSet<(bool, String)>,
}

impl Default for GitState {
    fn default() -> Self {
        let (sender, receiver) = channel();
        GitState {
            agent_workspace: Default::default(),
            root: None,
            repositories: Vec::new(),
            followed: None,
            follow_found: Arc::default(),
            edits: Default::default(),
            added: Arc::default(),
            line_counts_running: None,
            line_counts_serial: 0,
            line_counts_done: Arc::default(),
            untracked_lines: Arc::default(),
            nested_seen: (u64::MAX, u64::MAX),
            summaries: Arc::default(),
            summaries_version: Arc::default(),
            diffs_seen: 0,
            summary_worktrees: Arc::default(),
            kept: HashMap::new(),
            places: std::cell::RefCell::new(None),
            summary_divergence: Arc::default(),
            summaries_running: None,
            summaries_queue: Arc::default(),
            summaries_due: None,
            summaries_stale: false,
            others_wanted: false,
            scanned: Arc::default(),
            scan_running: None,
            scan_again: None,
            ignored_repositories: HashMap::new(),
            tool: SharedGit::default(),
            status: None,
            branches: Arc::default(),
            tags: Vec::new(),
            remotes: Arc::default(),
            remote_list: Vec::new(),
            publish_remote: None,
            push_target: None,
            pull_rebase: false,
            stashes: Vec::new(),
            recent_branches: Vec::new(),
            worktrees: Vec::new(),
            home: None,
            problem: None,
            missing: false,
            generation: 0,
            refs_version: 0,
            decorations: HashMap::new(),
            other_marks: tree_marks::OtherMarks::default(),
            ignored_paths: HashSet::new(),
            running: None,
            recheck_due: None,
            refresh_due: None,
            log_reload_due: None,
            again: false,
            refs_wanted: false,
            config_wanted: true,
            logs_outdated: false,
            diff_tabs: HashMap::new(),
            combined: None,
            stepped: None,
            preview_seq: 0,
            conflict_preview: None,
            asked_trust: Vec::new(),
            trust_due: false,
            sender,
            receiver,
            commit: Default::default(),
            changes: Default::default(),
            context_row: Default::default(),
            log: Default::default(),
            panel: Default::default(),
            blame: Default::default(),
            branch: Default::default(),
            merge: Default::default(),
            location_all: false,
            output_shown: None,
            output_ready: Arc::default(),
            push_preview: Arc::default(),
            transfer_commits: Arc::default(),
            clone_check: Arc::default(),
            clone_progress: Arc::new(clone::NO_PROGRESS.into()),
            old_git_warned: false,
            version_read: HashSet::new(),
            authors: Vec::new(),
            own_messages: Vec::new(),
            my_email: String::new(),
            authors_for: None,
            auto_fetch: fetch::AutoFetch::default(),
            branch_folders: HashSet::new(),
            prepared: channel(),
        }
    }
}

impl GitState {
    /// 记下各仓库的状态（`summaries`）改过了。
    pub(crate) fn summaries_changed(&self) {
        (self.summaries_version).fetch_add(1, std::sync::atomic::Ordering::Release);
    }

    /// 各仓库状态的版本，见 `summaries_version`。
    pub(crate) fn summaries_version(&self) -> u64 {
        self.summaries_version
            .load(std::sync::atomic::Ordering::Acquire)
    }

    /// 返回在 `git` 命令中指代分支 `name` 的写法：与标签同名时加上 `heads/` 或 `remotes/`，否则
    /// `git` 取标签，新建分支、工作树时则拒绝。不是分支名时原样返回。
    pub(super) fn branch_rev(&self, name: String) -> String {
        if !self.tags.contains(&name) {
            return name;
        }
        let known = |remote| (self.branches.iter()).any(|b| b.remote == remote && b.name == name);
        match (known(false), known(true)) {
            (true, _) => format!("heads/{name}"),
            (false, true) => format!("remotes/{name}"),
            (false, false) => name,
        }
    }

    /// 切换到仓库 `next` 之前清空状态。
    ///
    /// `next` 是同一仓库的另一个工作树时保留共用的工作树列表和远程，使徽章、位置行和同步控件
    /// 在后台读取完成之前即显示正确内容，不出现短暂的空白。
    pub(in crate::app) fn clear_for(&mut self, next: Option<&Path>) {
        let same_repository = next.is_some_and(|next| self.shares_repository(next));
        let worktrees = std::mem::take(&mut self.worktrees);
        let remotes = std::mem::take(&mut self.remotes);
        self.clear();
        if same_repository {
            self.worktrees = worktrees;
            self.remotes = remotes;
        }
    }

    /// 仓库或 Git 程序更换后，旧任务即使已经发回结果也不能覆盖新状态。
    fn cancel_refresh(&mut self) {
        if let Some(cancel) = self.running.take() {
            cancel.cancel();
            (self.sender, self.receiver) = channel();
        }
        if let Some(cancel) = self.line_counts_running.take() {
            cancel.cancel();
            self.line_counts_done = Arc::default();
        }
        self.tool = SharedGit::default();
        self.again = false;
        self.refresh_due = None;
        self.config_wanted = false;
    }

    /// 停止正在运行的刷新并清空状态。
    ///
    /// 未找到 `git` 的结论同样清除，下次重新查找。
    fn clear(&mut self) {
        self.cancel_refresh();
        self.conflict_preview = None;
        self.recheck_due = None;
        self.refs_wanted = false;
        self.others_wanted = false;
        self.root = None;
        self.push_preview = Arc::default();
        self.transfer_commits = Arc::default();
        self.status = None;
        self.branches = Arc::default();
        self.tags.clear();
        self.refs_version += 1;
        self.remotes = Arc::default();
        self.remote_list.clear();
        self.publish_remote = None;
        self.push_target = None;
        self.pull_rebase = false;
        self.stashes.clear();
        self.worktrees.clear();
        self.home = None;
        self.authors.clear();
        self.own_messages.clear();
        self.my_email.clear();
        self.authors_for = None;
        self.problem = None;
        self.missing = false;
        self.generation += 1;
        self.decorations.clear();
        self.ignored_paths.clear();
        self.other_marks.clear();
    }
}

impl App {
    /// Git 模块是否已开启。
    pub(crate) fn git_enabled(&self) -> bool {
        self.config.git_enabled.unwrap_or(false)
    }
}
