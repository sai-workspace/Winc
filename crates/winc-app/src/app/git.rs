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
pub(super) mod fetch;
pub(crate) mod form;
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
mod web;
mod workspace;
pub(crate) mod worktree;

use crate::app::NoticeAction;
use crate::app::scroll::set_scroll_line;
use std::collections::{HashMap, HashSet};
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
use crate::layout::SidebarView;
#[cfg(all(test, unix))]
pub(super) use diffs::Target;
use diffs::{DiffTab, Prepared};

/// Git 视图可见时补查本地状态的间隔；系统漏发通知时定期重新读取（取自调参）。
const STATUS_RECHECK: Duration = Duration::from_secs(5);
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
        let found = Git::find_with(shell, program)?;
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(slot.get_or_insert(found).clone())
    }

    /// 记录已找到的 `git`，之后不再查找。
    pub(super) fn keep(&self, git: Git) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(git);
    }

    /// 清除已找到的 `git`（关闭目录或 Git 模块时），下次使用时重新查找。
    pub(super) fn forget(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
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
    /// 仓库配置的远程名。
    remotes: Vec<String>,
    /// 仓库配置的远程仓库和地址。
    remote_list: Vec<winc_editor::git::Remote>,
    /// 发布当前分支时使用的远程（[`winc_editor::git::Git::publish_target`]）；没有远程时为 `None`。
    publish_remote: Option<String>,
    /// 拉取当前分支时是否配置为变基（[`winc_editor::git::Git::pull_rebases`]）。
    pull_rebase: bool,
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
    /// 「推送」当前分支实际推到的地方（见 `branch::push_target`）；分支与配置未变时不重读。
    push_target: Option<Option<String>>,
    /// 低频仓库配置；仅在首次读取、手动刷新或 `.git/config` 变化时读取。
    config: Option<RepoConfig>,
    /// 储藏，最新的在前。
    stashes: Vec<Stash>,
    /// 最近切换到过的分支名，最近的在前。
    recent_branches: Vec<String>,
    /// 工作树列表；读取失败（`git` 版本过旧、超时）时为 `None`，保留此前的列表，
    /// 否则被占用的分支、窗口标题和新建工作树的存放位置都会出错。
    worktrees: Option<Vec<Worktree>>,
    /// 仓库所在系统中用户的主目录（[`winc_editor::wsl::home_dir`]）。
    home: Option<PathBuf>,
    /// 仓库所在系统中 `git` 的主、次版本号；读不出时为 `None`。
    version: Option<(u32, u32)>,
    /// 最近提交的作者和自己写的提交信息（见 [`Git::recent_history`]）；这次没有读时为 `None`。
    history: Option<winc_editor::git::RecentHistory>,
}

/// 读取分支和改动数的位置数上限（个）。
///
/// 每个位置运行一次 `git status`；该上限避免包含大量仓库的目录在后台占用过多进程。
const SUMMARY_REPOSITORIES: usize = 32;

/// 后台深层查找的结果：（查找的目录，找到的仓库）。
type ScannedRepositories = (PathBuf, Vec<PathBuf>);
/// 等着确认的推送：要做的推送、推送的源、会送出的提交和实际推到的目标。
pub struct PushPreview {
    pub intent: commit::PushIntent,
    /// 推送的源：当前分支、其他本地分支，或推送到某个提交为止。
    pub source: commit::PushSource,
    /// 会送出的提交的标题，最新的在前，至多 [`commit::PUSH_PREVIEW`] 个。
    pub subjects: Vec<String>,
    /// 会送出的提交数。
    pub total: usize,
    /// 实际推到的（远程，目标），见 `Git::push_destination`；取不到时为 `None`，对话框按上游或
    /// 同名分支填写。
    pub destination: Option<(String, String)>,
}

impl PushPreview {
    /// 不列出提交的预览：读不出会送出的提交时仍然确认。
    pub fn empty(intent: commit::PushIntent, source: commit::PushSource) -> Self {
        Self {
            intent,
            source,
            subjects: Vec::new(),
            total: 0,
            destination: None,
        }
    }

    /// 读出把当前分支或其中的提交 `source` 按 `intent` 推送时会送出的提交和实际的目标。会访问
    /// 磁盘，在后台调用。
    ///
    /// # Errors
    ///
    /// 读不出会送出的提交时返回 `git` 给出的原因。
    pub fn read(
        git: &winc_editor::git::Git,
        root: &Path,
        intent: commit::PushIntent,
        source: commit::PushSource,
    ) -> Result<Self, String> {
        use winc_editor::git::Outgoing;
        let (target, publish) = match &intent {
            commit::PushIntent::Publish(remote) => (Outgoing::Publish, Some(remote.as_str())),
            _ => (Outgoing::Upstream, None),
        };
        let (subjects, total) = git.outgoing(root, target, &source.rev(), commit::PUSH_PREVIEW)?;
        let destination = git.push_destination(root, publish);
        Ok(Self {
            intent,
            source,
            subjects,
            total,
            destination,
        })
    }

    /// 读出推送本地分支 `name` 会送出的提交和目标（见 `Git::branch_destination`）：`publish`
    /// 为真时发布。会访问磁盘，在后台调用。
    ///
    /// # Errors
    ///
    /// 选不出目标或读不出会送出的提交时返回原因。
    pub fn read_branch(
        git: &winc_editor::git::Git,
        root: &Path,
        name: &str,
        publish: bool,
    ) -> Result<Self, String> {
        use winc_editor::git::Outgoing;
        let (remote, target) = git.branch_destination(root, name, publish)?;
        let target = (target.strip_prefix("refs/heads/").map(str::to_owned)).unwrap_or(target);
        let (intent, outgoing) = match publish {
            true => (
                commit::PushIntent::Publish(remote.clone()),
                Outgoing::Publish,
            ),
            false => {
                let to = Outgoing::To {
                    remote: &remote,
                    branch: &target,
                };
                (commit::PushIntent::Push, to)
            }
        };
        let source = commit::PushSource::Branch(name.to_owned());
        let (subjects, total) =
            git.outgoing(root, outgoing, &source.rev(), commit::PUSH_PREVIEW)?;
        Ok(Self {
            intent,
            source,
            subjects,
            total,
            destination: Some((remote, target)),
        })
    }
}

/// Git 模块的状态。
pub(crate) struct GitState {
    /// 【Winc Agent】【会话仓库】与 IDE 不同的会话目录及进入前选中的仓库
    agent_workspace: workspace::AgentWorkspace,
    /// 当前仓库的根目录；模块关闭或目录中没有仓库时为 `None`。
    pub root: Option<PathBuf>,
    /// 打开的目录中可用的仓库（见 [`App::git_discover`]）；有多个时由位置选择器列出。
    pub repositories: Vec<PathBuf>,
    /// 上次跟随的标签（[`App::git_follow_active`]）；只在切换标签时查找文件所在的仓库。
    followed: Option<DocumentId>,
    /// 用户对该目录仓库列表的调整：手动添加的仓库和从列表中移除的仓库。
    pub(crate) edits: winc_config::SessionRepositories,
    /// 后台查找手动添加的仓库的结果，见 [`App::git_take_added`]。
    added: Arc<Mutex<Option<repo_list::Added>>>,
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
    /// 正在运行的读取；重新读取时取消。
    summaries_running: Option<Cancel>,
    /// 后台深层查找（[`App::git_scan_repositories`]）的结果。
    scanned: Arc<Mutex<Option<ScannedRepositories>>>,
    /// 正在运行的深层查找；重新查找时取消。
    scan_running: Option<Cancel>,
    /// 没有当前仓库时，查找进行期间是否又报告了 `.git` 的出现或重新扫描；查找结束后再查找一次。
    scan_again: bool,
    /// 共用的 `git`（[`SharedGit`]），第一次使用时在后台查找。
    pub(super) tool: SharedGit,
    /// 最近一次成功的 `git status`。
    pub status: Option<Status>,
    /// 本地和远程分支（本地分支在前），与状态一起刷新。
    pub branches: Vec<Branch>,
    /// 当前仓库的各个标签，最近创建的在前；分支选择器的「标签」一组列出它们。
    pub tags: Vec<String>,
    /// 仓库配置的远程名，与状态一起刷新。
    pub remotes: Vec<String>,
    /// 仓库配置的远程仓库和地址，与状态一起刷新。
    pub remote_list: Vec<winc_editor::git::Remote>,
    /// 发布当前分支时使用的远程，与状态一起刷新；没有远程时为 `None`。
    pub publish_remote: Option<String>,
    /// 「推送」当前分支实际推到的地方（见 `branch::push_target`），与状态一起刷新。菜单、提示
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
    /// 下一次补查本地状态的时刻；Git 视图不可见时不安排。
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
    pub(super) transfer_commits: Arc<Mutex<Option<form::TransferCommits>>>,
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
    /// 读作者时的仓库和它的 `HEAD`：换了仓库或 `HEAD` 动过（提交、拉取、切换）时重读。
    authors_for: Option<(PathBuf, Option<String>)>,
    /// 已经读过 `git` 版本的仓库：每个仓库每次运行只读一次，不随每次刷新多运行一条命令。
    version_read: HashSet<PathBuf>,
    /// 开着的 Git 输出标签已经显示到记录的第几个字节（见 `winc_editor::git::output_snapshot`）；
    /// 标签里是「暂无输出」的说明时为 0。
    pub output_shown: u64,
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
            scanned: Arc::default(),
            scan_running: None,
            scan_again: false,
            tool: SharedGit::default(),
            status: None,
            branches: Vec::new(),
            tags: Vec::new(),
            remotes: Vec::new(),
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
            output_shown: 0,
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

    /// `path` 是否被 Git 忽略：`path` 本身或任一上级目录位于最近一次状态的忽略列表中。
    pub fn is_ignored(&self, path: &Path) -> bool {
        if self.ignored_paths.is_empty() {
            return false;
        }
        let root = self.root.as_deref();
        path.ancestors()
            .take_while(|p| Some(*p) != root)
            .any(|p| self.ignored_paths.contains(p))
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

    /// 停止正在运行的刷新并清空状态。
    ///
    /// 未找到 `git` 的结论同样清除，下次重新查找。
    fn clear(&mut self) {
        if let Some(cancel) = self.running.take() {
            cancel.cancel();
        }
        self.again = false;
        self.conflict_preview = None;
        self.recheck_due = None;
        self.refs_wanted = false;
        self.root = None;
        self.tool.forget();
        self.status = None;
        self.branches.clear();
        self.tags.clear();
        self.refs_version += 1;
        self.remotes.clear();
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
    }
}

impl App {
    /// Git 模块是否已开启。
    pub(crate) fn git_enabled(&self) -> bool {
        self.config.git_enabled.unwrap_or(false)
    }

    /// 在打开的目录下查找仓库的层数（`git.repositoryScanDepth`）。
    pub(crate) fn repository_scan_depth(&self) -> usize {
        let depth = self.config.repository_scan_depth;
        depth.unwrap_or(winc_config::Config::REPOSITORY_SCAN_DEPTH)
    }

    /// 设置的 `git` 程序（`git.path`）变化后重新查找 `git`，并刷新一次。
    pub(super) fn git_program_changed(&mut self) {
        self.git.tool.forget();
        self.git_refresh();
    }

    /// 检查仓库配置是否会让 `git` 运行命令（[`Git::untrusted`]），必要时询问用户是否信任。
    ///
    /// 信任过相同配置时正常使用，否则询问用户一次。用户回答之前，读取状态时不运行这些命令，
    /// 修改仓库的操作被拒绝；被拒绝的操作的失败提示上可以再次确认（[`App::review_git_trust`]）。
    /// 提示框未能弹出时记下，由 [`App::tick`] 在下一次事件时再次询问。
    pub(in crate::app) fn check_git_trust(&mut self) {
        self.git.trust_due = false;
        let (Some(root), Some(git)) = (self.git.root.clone(), self.git.tool.get()) else {
            return;
        };
        // 只读取后台读取状态时的检查结果，不在界面线程上运行 `git`。
        let Some(risks) = git.known_untrusted(&root) else {
            return;
        };
        if self.state.trusted_repo(&root) == Some(risks.fingerprint) {
            git.trust(&root, risks.fingerprint);
            return;
        }
        if self.git.asked_trust.contains(&risks.fingerprint) {
            return;
        }
        // 窗口已有其他提示框时不显示，也不记录指纹，其他提示框关闭后再询问。
        if self.ask_git_trust(&root, &risks) {
            self.git.asked_trust.push(risks.fingerprint);
        } else {
            self.git.trust_due = true;
        }
    }

    /// 是否有未能弹出的信任询问在等待：等待时由 [`App::tick`] 再次调用
    /// [`App::check_git_trust`]。
    pub(in crate::app) fn git_trust_due(&self) -> bool {
        self.git.trust_due && self.overlays.alert.is_none()
    }

    /// 询问用户是否信任仓库 `root` 检查出的配置 `risks`，返回是否显示了提示框。
    ///
    /// 窗口已有其他提示框时不显示。回答见 [`App::answer_git_trust`]。
    fn ask_git_trust(&mut self, root: &Path, risks: &winc_editor::git::Risks) -> bool {
        use crate::app::AlertButton;

        let name = winc_editor::display_name(root).into_owned();
        let message = t!("git-trust-confirm", name = name);
        let mut detail = t!("git-trust-confirm-detail").to_owned();
        detail.push('\n');
        // 详情中最多列出的配置项数（行）；取自调参：条目更多时详情的高度超出窗口。
        const SHOWN: usize = 8;
        for item in risks.items.iter().take(SHOWN) {
            detail.push_str("\n· ");
            detail.push_str(item);
        }
        if risks.items.len() > SHOWN {
            detail.push('\n');
            detail.push_str(&t!("git-trust-more", count = risks.items.len()));
        }
        let buttons = vec![
            AlertButton::cancel(t!("git-trust-deny")),
            AlertButton::new(t!("git-trust-allow")),
        ];
        let (root, fingerprint) = (root.to_path_buf(), risks.fingerprint);
        self.present_alert(&message, &detail, buttons, None, move |i, _| {
            Some(UserEvent::GitTrust(root.clone(), fingerprint, i == 1))
        })
    }

    /// 操作因仓库 `root` 的配置不可信而被拒绝时，失败提示上的「信任此仓库…」按钮；否则为
    /// `None`。
    ///
    /// 只读取后台检查的结果，不运行 `git`。
    pub(in crate::app) fn git_trust_action(&self, root: Option<&Path>) -> Option<NoticeAction> {
        let root = root?;
        let git = self.git.tool.get()?;
        git.known_untrusted(root)?;
        Some(NoticeAction::TrustGitRepository(root.to_path_buf()))
    }

    /// 再次询问是否信任仓库 `root`：失败提示上的「信任此仓库…」按钮。之前回答过「不信任」时同样
    /// 询问；配置已不需要信任时不询问。
    pub(in crate::app) fn review_git_trust(&mut self, root: &Path) {
        let risks = self
            .git
            .tool
            .get()
            .and_then(|git| git.known_untrusted(root));
        if let Some(risks) = risks {
            self.ask_git_trust(root, &risks);
        }
    }

    /// 「信任所有仓库」改变后按新的设置使用各仓库的配置：读取状态时是否运行仓库配置的命令随之
    /// 改变，重新读取。
    pub(in crate::app) fn git_trust_all_changed(&mut self) {
        if let Some(git) = self.git.tool.get() {
            git.trust_all(self.config.git_trust_all_repositories == Some(true));
        }
        self.git_refresh();
    }

    /// 处理提示框中对是否信任仓库 `root` 配置的回答。
    pub(super) fn answer_git_trust(&mut self, root: &Path, fingerprint: u64, trusted: bool) {
        if !trusted {
            return;
        }
        let trusted = root.to_path_buf();
        self.update_state(move |state| state.trust_repo(&trusted, fingerprint));
        if let Some(git) = self.git.tool.get() {
            git.trust(root, fingerprint);
        }
        self.git_refresh();
    }
}
