//! 【Winc Agent】【多工作区管理与新建对话】支持在左侧「项目」分节添加多个工作区目录，
//! 以及在输入台顶部工作区胶囊处选择目标工作区并新建独立会话（绝不原地篡改已有会话工作区）。

use std::path::{Path, PathBuf};

use super::git_branch::{AgentGitBranch, cached_git_branch_for_dir, invalidate_git_branch_cache};
use super::modals::{AgentModal, AgentPickerItem, AgentPickerKind, AgentPickerState};
use super::App;
use crate::app::Focus;
use crate::app::workspace::files::Pick;

/// 侧栏与输入台工作区切换器共用的工作区条目描述。
#[derive(Debug, Clone)]
pub(crate) struct AgentWorkspaceItem {
    /// 归一化后的绝对路径字符串。
    pub(crate) path: PathBuf,
    /// 目录末段简短名称。
    pub(crate) name: String,
    /// 当前是否作为 Agent 默认工作区激活。
    pub(crate) active: bool,
}

impl App {
    /// 解析窗口或编辑器的默认工作区目录（不受当前标签页 `workspace_override` 影响）。
    ///
    /// 返回:
    /// - 编辑器打开目录、当前文档父目录或进程当前目录的路径字符串
    pub(crate) fn default_agent_cwd(&self) -> String {
        if let Some(root) = self.editor.root() {
            return root.to_string_lossy().into_owned();
        }
        if let Some(doc_dir) = self
            .editor
            .active()
            .and_then(|d| d.path.as_deref())
            .and_then(|p| p.parent())
        {
            return doc_dir.to_string_lossy().into_owned();
        }
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .to_string_lossy()
            .into_owned()
    }

    /// 解析当前活跃标签页独立绑定的工作区目录路径字符串（优先使用该标签自身工作区）。
    ///
    /// 返回:
    /// - 当前活跃标签页的工作区目录路径字符串
    pub(crate) fn agent_cwd(&self) -> String {
        if let Some(ov) = &self.agent.workspace_override
            && !ov.as_os_str().is_empty()
        {
            return ov.to_string_lossy().into_owned();
        }
        self.default_agent_cwd()
    }

    /// 无堆分配返回当前活跃标签页绑定的工作区目录（仅在未配置任何目录时回退查询进程目录）。
    ///
    /// 返回:
    /// - 优先借用 `workspace_override`、`editor.root()` 或活动文档父目录，否则返回当前进程目录
    pub(crate) fn agent_cwd_cow(&self) -> std::borrow::Cow<'_, Path> {
        if let Some(ov) = &self.agent.workspace_override
            && !ov.as_os_str().is_empty()
        {
            return std::borrow::Cow::Borrowed(ov.as_path());
        }
        if let Some(root) = self.editor.root() {
            return std::borrow::Cow::Borrowed(root);
        }
        if let Some(doc_dir) = self
            .editor
            .active()
            .and_then(|d| d.path.as_deref())
            .and_then(|p| p.parent())
        {
            return std::borrow::Cow::Borrowed(doc_dir);
        }
        std::borrow::Cow::Owned(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }

    /// 返回当前 Agent 工作区所在的 Git 分支信息（非 Git 目录返回 `None`）。
    ///
    /// 返回:
    /// - 处于 Git 仓库或 Worktree 中时返回 `Some(AgentGitBranch)`，否则返回 `None`
    pub(crate) fn agent_active_git_branch(&self) -> Option<AgentGitBranch> {
        let cwd = self.agent_cwd();
        if cwd.trim().is_empty() {
            return None;
        }
        cached_git_branch_for_dir(Path::new(&cwd))
    }

    /// 返回去重有序的 Agent 工作区列表（含当前激活标签、后台已打开标签、编辑器根目录与手动添加的工作区）。
    ///
    /// 返回:
    /// - 工作区条目列表（至少在存在编辑器目录或当前目录时包含 1 项）
    pub(crate) fn agent_workspace_items(&self) -> Vec<AgentWorkspaceItem> {
        let active_cwd = self.agent_cwd();
        let fallback_cwd = self.default_agent_cwd();
        let mut raw: Vec<PathBuf> = Vec::new();
        if let Some(ov) = &self.agent.workspace_override
            && !ov.as_os_str().is_empty()
        {
            push_unique_path(&mut raw, ov.clone());
        }
        if let Some(root) = self.editor.root() {
            push_unique_path(&mut raw, root.to_path_buf());
        }
        for p in &self.agent.workspaces {
            push_unique_path(&mut raw, p.clone());
        }
        // 收录后台已打开标签各自绑定的工作区，确保多标签侧栏分组与切换列表完整不串组
        for key in self.ordered_open_tab_keys() {
            if key == self.agent.active_tab_key {
                continue;
            }
            if let Some(slot) = self.agent.parallel_sessions.get(&key) {
                let slot_cwd = slot.effective_cwd(&fallback_cwd);
                if !slot_cwd.trim().is_empty() {
                    push_unique_path(&mut raw, PathBuf::from(slot_cwd));
                }
            }
        }
        if raw.is_empty() && !active_cwd.is_empty() {
            raw.push(PathBuf::from(&active_cwd));
        }
        raw.into_iter()
            .map(|path| {
                let path_str = path.to_string_lossy();
                let active = workspace_paths_match(&path_str, &active_cwd);
                let name = workspace_basename(&path);
                AgentWorkspaceItem { path, name, active }
            })
            .collect()
    }

    /// 【Winc Agent】【工作区信息】无参数，返回当前目录短名，用户主目录显示为波浪号。
    pub(crate) fn agent_active_workspace_name(&self) -> Option<String> {
        static HOME: std::sync::LazyLock<Option<PathBuf>> = std::sync::LazyLock::new(std::env::home_dir);
        let cwd = self.agent_cwd_cow();
        if HOME.as_deref() == Some(cwd.as_ref()) {
            return Some("~".to_owned());
        }
        (!cwd.as_os_str().is_empty()).then(|| workspace_basename(&cwd))
    }

    /// 触发系统目录选择器以向 Agent 左侧「项目」分节加入新的工作区目录。
    pub(crate) fn trigger_agent_add_workspace(&mut self) {
        self.pick(Pick::AgentAddWorkspace);
    }

    /// 触发系统目录选择器以加入本地目录并在该工作区新建对话。
    pub(crate) fn trigger_agent_switch_workspace_dialog(&mut self) {
        self.pick(Pick::AgentSwitchWorkspace);
    }

    /// 判断当前前台标签页是否已承载真实会话内容或进行中任务（用于区分已有对话与空白未发送草稿页）。
    ///
    /// 返回:
    /// - 存在对话消息、标题、运行态、恢复态、排队任务、目标或待审批状态时返回 `true`
    pub(crate) fn foreground_tab_has_conversation(&self) -> bool {
        !self.agent.transcript.entries.is_empty()
            || self.agent.busy
            || self.agent.pending_resume.is_some()
            || !self.agent.prompt_queue.is_empty()
            || !self.agent.in_flight_prompts.is_empty()
            || self.agent.current_goal.is_some()
            || self.agent.permission.is_some()
            || self.agent.elicitation.is_some()
            || !self.agent.changed_files.is_empty()
            || !self.agent.background.running_tasks().is_empty()
            || self
                .agent
                .transcript
                .title
                .as_deref()
                .is_some_and(|t| !t.trim().is_empty())
    }

    /// 将选中的本地目录加入 Agent 工作区列表并持久化至全局状态；可选立即在该工作区新建对话。
    ///
    /// 参数:
    /// - `path`: 新加入的工作区路径
    /// - `activate`: 为 `true` 时立即切换到该工作区并新建对话（不修改已有会话的工作区）
    pub(crate) fn register_agent_workspace(&mut self, path: PathBuf, activate: bool) {
        let canonical = winc_config::files::canonicalize(&path).unwrap_or(path);
        // 1. 写入内存列表并去重持久化到 `state.agent_workspaces`
        push_unique_path(&mut self.agent.workspaces, canonical.clone());
        push_unique_path(&mut self.state.agent_workspaces, canonical.clone());
        self.agent
            .collapsed_workspaces
            .remove(&normalize_ws_key(&canonical.to_string_lossy()));

        if activate {
            self.switch_agent_workspace(canonical);
        } else {
            let name = workspace_basename(&canonical);
            self.agent
                .push_toast(format!("已加入工作区：{name}"), false);
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【工作区切换新建会话】在目标工作区开启新对话：
    /// 若当前标签已承载会话内容，完整驻留原会话及其原工作区并在目标工作区新建独立标签；
    /// 若当前仅为空白未发送草稿标签，则复用该空白槽位在目标工作区发起全新会话，避免产生幽灵空标签。
    ///
    /// 参数:
    /// - `path`: 目标工作区目录
    pub(crate) fn switch_agent_workspace(&mut self, path: PathBuf) {
        let canonical = winc_config::files::canonicalize(&path).unwrap_or(path);
        let name = workspace_basename(&canonical);
        push_unique_path(&mut self.agent.workspaces, canonical.clone());
        push_unique_path(&mut self.state.agent_workspaces, canonical.clone());
        self.agent
            .collapsed_workspaces
            .remove(&normalize_ws_key(&canonical.to_string_lossy()));

        let cwd_str = canonical.to_string_lossy().into_owned();
        let prev_cwd = self.agent_cwd();
        let is_same = workspace_paths_match(&prev_cwd, &cwd_str);
        if is_same {
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.request_redraw();
            return;
        }

        // 1. 当前标签已有真实会话内容时，绝不替换原会话工作区，直接在目标工作区新建独立对话标签
        if self.foreground_tab_has_conversation() {
            self.new_agent_thread_in_workspace(canonical);
            return;
        }

        // 2. 当前仅为空白未发送草稿标签时，直接切换工作区并在后端重建该工作区的全新会话
        let backend = self.active_agent_backend_id();
        let was_connecting_in_flight = self.agent.connecting
            && self.agent.transcript.session_id.is_none()
            && self.agent.initialized_backends.contains(&backend);
        self.agent.workspace_override = Some(canonical);
        self.agent.last_cwd = Some(cwd_str.clone());
        invalidate_git_branch_cache();

        if self.agent.host.is_some() {
            if was_connecting_in_flight {
                *self
                    .agent
                    .superseded_fg_sessions
                    .entry(backend.clone())
                    .or_insert(0) += 1;
            }
            self.agent.transcript.session_id = None;
            self.agent.connecting = true;
            if self.agent.initialized_backends.contains(&backend)
                && let Some(host) = &self.agent.host
            {
                let _ = host.send_to(
                    &backend,
                    winc_agent::acp::AcpCommand::NewSession { cwd: cwd_str },
                );
            }
        }
        self.refresh_agent_sessions();
        self.agent
            .push_toast(format!("已在工作区 {name} 新建对话"), false);
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 在指定工作区下直接新建一条独立对话标签页，原前台标签页完整保留自身既有工作区。
    ///
    /// 参数:
    /// - `path`: 目标工作区路径
    pub(crate) fn new_agent_thread_in_workspace(&mut self, path: PathBuf) {
        let canonical = winc_config::files::canonicalize(&path).unwrap_or(path);
        let name = workspace_basename(&canonical);
        push_unique_path(&mut self.agent.workspaces, canonical.clone());
        push_unique_path(&mut self.state.agent_workspaces, canonical.clone());
        self.agent
            .collapsed_workspaces
            .remove(&normalize_ws_key(&canonical.to_string_lossy()));
        invalidate_git_branch_cache();
        if self.new_agent_thread_with_workspace(Some(canonical)) {
            self.refresh_agent_sessions();
            self.agent
                .push_toast(format!("已在工作区 {name} 新建对话"), false);
        }
    }

    /// 判断指定工作区目录是否可从 Agent 左侧项目列表移除（仅允许移除手动登记且非当前编辑器根目录/活跃工作区的目录）。
    ///
    /// 参数:
    /// - `path`: 目标工作区路径
    ///
    /// 返回:
    /// - 可移除时返回 `true`
    pub(crate) fn can_remove_agent_workspace(&self, path: &Path) -> bool {
        let target = path.to_string_lossy();
        let active = self.agent_cwd();
        if workspace_paths_match(&target, &active) {
            return false;
        }
        if let Some(root) = self.editor.root()
            && workspace_paths_match(&target, &root.to_string_lossy())
        {
            return false;
        }
        self.agent
            .workspaces
            .iter()
            .any(|p| workspace_paths_match(&p.to_string_lossy(), &target))
    }

    /// 从 Agent 手动工作区列表中移除指定目录并同步清理折叠/持久化状态。
    ///
    /// 参数:
    /// - `path`: 待移除的工作区目录
    pub(crate) fn remove_agent_workspace(&mut self, path: &Path) {
        if !self.can_remove_agent_workspace(path) {
            return;
        }
        let target = path.to_string_lossy();
        self.agent
            .workspaces
            .retain(|p| !workspace_paths_match(&p.to_string_lossy(), &target));
        self.state
            .agent_workspaces
            .retain(|p| !workspace_paths_match(&p.to_string_lossy(), &target));
        let key = normalize_ws_key(&target);
        self.agent.collapsed_workspaces.remove(&key);
        self.agent.expanded_all_workspaces.remove(&key);
        let name = workspace_basename(path);
        self.agent
            .push_toast(format!("已从项目列表移除：{name}"), false);
        self.request_redraw();
    }

    /// 打开输入台顶部工作区胶囊对应的锚定工作区切换浮层。
    pub(crate) fn open_agent_workspace_picker(&mut self) {
        let mut items: Vec<AgentPickerItem> = Vec::new();
        let active_cwd = self.agent_cwd();
        let mut seen: Vec<PathBuf> = Vec::new();

        // 1. 已配置的工作区与编辑器当前目录置顶
        for ws in self.agent_workspace_items() {
            seen.push(ws.path.clone());
            let full = ws.path.to_string_lossy().into_owned();
            items.push(AgentPickerItem {
                id: full.clone(),
                label: ws.name,
                detail: shorten_home_path(&full),
                badge: if ws.active { "当前".into() } else { String::new() },
                active: ws.active,
            });
        }

        // 2. 补充历史会话中出现过的其他目录，便于一键切回
        for sess in &self.agent.recent_sessions {
            let cwd = sess.cwd.trim();
            if cwd.is_empty() {
                continue;
            }
            let p = PathBuf::from(cwd);
            if seen.iter().any(|s| workspace_paths_match(&s.to_string_lossy(), cwd)) {
                continue;
            }
            seen.push(p.clone());
            let active = workspace_paths_match(cwd, &active_cwd);
            items.push(AgentPickerItem {
                id: cwd.to_owned(),
                label: workspace_basename(&p),
                detail: shorten_home_path(cwd),
                badge: "历史".into(),
                active,
            });
            if items.len() >= 12 {
                break;
            }
        }

        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.agent.modal = Some(AgentModal::Picker(AgentPickerState::new(
            AgentPickerKind::Workspace,
            "工作区 · 新建对话".into(),
            items,
            selected,
        )));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }
}

/// 标准化路径键字符串，屏蔽 Windows 长路径前缀、分隔符、末尾斜杠与盘符大小写差异。
///
/// 参数:
/// - `raw`: 原始路径字符串
///
/// 返回:
/// - 用于工作区去重与匹配的归一化路径键
pub(crate) fn normalize_ws_key(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(stripped) = s.strip_prefix(r"\\?\").or_else(|| s.strip_prefix("//?/")) {
        s = stripped;
    }
    let normalized = s.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    let key = if trimmed.is_empty() && !normalized.is_empty() {
        "/"
    } else {
        trimmed
    };
    let is_win_drive = key.len() >= 2
        && key.as_bytes()[0].is_ascii_alphabetic()
        && key.as_bytes()[1] == b':';
    if cfg!(windows) || is_win_drive {
        key.to_ascii_lowercase()
    } else {
        key.to_owned()
    }
}

/// 判断两个工作区路径字符串是否指向同一目录。
pub(crate) fn workspace_paths_match(a: &str, b: &str) -> bool {
    let na = normalize_ws_key(a);
    let nb = normalize_ws_key(b);
    !na.is_empty() && na == nb
}

/// 提取路径末段目录名作为简短项目名称。
pub(crate) fn workspace_basename(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// 将用户主目录前缀缩写为 `~` 以保持浮层次行紧凑。
fn shorten_home_path(raw: &str) -> String {
    if let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
        && let Some(rest) = raw.strip_prefix(&home)
    {
        return if rest.is_empty() {
            "~".into()
        } else {
            format!("~{rest}")
        };
    }
    raw.to_owned()
}

/// 向路径集合追加未重复条目。
fn push_unique_path(list: &mut Vec<PathBuf>, path: PathBuf) {
    let key = normalize_ws_key(&path.to_string_lossy());
    if key.is_empty() {
        return;
    }
    if !list
        .iter()
        .any(|existing| normalize_ws_key(&existing.to_string_lossy()) == key)
    {
        list.push(path);
    }
}
