//! 【Winc Agent】【多工作区管理与切换】支持在左侧「项目」分节添加多个工作区目录，
//! 以及在输入台顶部工作区胶囊处一键切换当前 Agent 会话绑定的工作目录并持久化。

use std::path::{Path, PathBuf};

use super::git_branch::{AgentGitBranch, cached_git_branch_for_dir, invalidate_git_branch_cache};
use super::modals::{AgentModal, AgentPickerItem, AgentPickerKind, AgentPickerState};
use super::App;
use crate::app::Focus;
use crate::app::workspace::files::Pick;
use crate::field::TextField;

/// 选择器中触发「浏览本机新文件夹」的保留项 ID。
pub(crate) const WORKSPACE_PICK_NEW_ID: &str = "__winc_agent_pick_workspace__";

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
    /// 解析当前 Agent 绑定的工作区目录路径字符串（优先使用用户显式切换的工作区）。
    ///
    /// 返回:
    /// - 当前工作区目录路径字符串
    pub(crate) fn agent_cwd(&self) -> String {
        if let Some(ov) = &self.agent.workspace_override {
            return ov.to_string_lossy().into_owned();
        }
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

    /// 返回去重有序的 Agent 工作区列表（含当前激活工作区、编辑器根目录与用户手动添加的工作区）。
    ///
    /// 返回:
    /// - 工作区条目列表（至少在存在编辑器目录或当前目录时包含 1 项）
    pub(crate) fn agent_workspace_items(&self) -> Vec<AgentWorkspaceItem> {
        let active_cwd = self.agent_cwd();
        let mut raw: Vec<PathBuf> = Vec::new();
        if let Some(ov) = &self.agent.workspace_override {
            push_unique_path(&mut raw, ov.clone());
        }
        if let Some(root) = self.editor.root() {
            push_unique_path(&mut raw, root.to_path_buf());
        }
        for p in &self.agent.workspaces {
            push_unique_path(&mut raw, p.clone());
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

    /// 返回当前 Agent 激活工作区的简短展示名称（用于输入台外层顶条）。
    pub(crate) fn agent_active_workspace_name(&self) -> Option<String> {
        let cwd = self.agent_cwd();
        if cwd.trim().is_empty() {
            return None;
        }
        Some(workspace_basename(Path::new(&cwd)))
    }

    /// 触发系统目录选择器以向 Agent 左侧「项目」分节加入新的工作区目录。
    pub(crate) fn trigger_agent_add_workspace(&mut self) {
        self.pick(Pick::AgentAddWorkspace);
    }

    /// 触发系统目录选择器以直接更改当前 Agent 绑定的工作区目录。
    pub(crate) fn trigger_agent_switch_workspace_dialog(&mut self) {
        self.pick(Pick::AgentSwitchWorkspace);
    }

    /// 将选中的本地目录加入 Agent 工作区列表并持久化至全局状态；可选同时切换为当前工作区。
    ///
    /// 参数:
    /// - `path`: 新加入的工作区路径
    /// - `activate`: 是否立即将 Agent 当前会话目录切换至此工作区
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

    /// 切换 Agent 当前绑定的工作区目录（同时记录至工作区列表并在空闲空会话时自动对齐新目录）。
    ///
    /// 参数:
    /// - `path`: 目标工作区目录
    pub(crate) fn switch_agent_workspace(&mut self, path: PathBuf) {
        let canonical = winc_config::files::canonicalize(&path).unwrap_or(path);
        let name = workspace_basename(&canonical);
        push_unique_path(&mut self.agent.workspaces, canonical.clone());
        push_unique_path(&mut self.state.agent_workspaces, canonical.clone());
        self.agent.workspace_override = Some(canonical.clone());
        invalidate_git_branch_cache();

        let cwd_str = canonical.to_string_lossy().into_owned();
        let is_same_as_last = self
            .agent
            .last_cwd
            .as_deref()
            .is_some_and(|last| workspace_paths_match(last, &cwd_str));
        self.agent.last_cwd = Some(cwd_str.clone());

        // 1. 若当前会话尚未发送消息且未处于运行中，直接在新工作区下初始化会话以立即生效
        if !is_same_as_last
            && self.agent.host.is_some()
            && !self.agent.busy
            && self.agent.transcript.entries.is_empty()
        {
            self.agent.connecting = true;
            if let Some(host) = &self.agent.host {
                host.send(winc_agent::acp::AcpCommand::NewSession { cwd: cwd_str });
            }
        }
        self.refresh_agent_sessions();
        self.agent
            .push_toast(format!("已切换工作区：{name}"), false);
        self.request_redraw();
    }

    /// 在指定工作区下直接新建一条独立对话线程。
    ///
    /// 参数:
    /// - `path`: 目标工作区路径
    pub(crate) fn new_agent_thread_in_workspace(&mut self, path: PathBuf) {
        let canonical = winc_config::files::canonicalize(&path).unwrap_or(path);
        push_unique_path(&mut self.agent.workspaces, canonical.clone());
        push_unique_path(&mut self.state.agent_workspaces, canonical.clone());
        self.agent.workspace_override = Some(canonical);
        invalidate_git_branch_cache();
        self.new_agent_thread();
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

        // 3. 底部固定提供「选择其他文件夹…」入口
        items.push(AgentPickerItem {
            id: WORKSPACE_PICK_NEW_ID.into(),
            label: "+ 选择本地文件夹…".into(),
            detail: "浏览并切换或加入新的工作区目录".into(),
            badge: String::new(),
            active: false,
        });

        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        self.agent.modal = Some(AgentModal::Picker(AgentPickerState {
            kind: AgentPickerKind::Workspace,
            title: "切换工作区".into(),
            items,
            filter: TextField::default(),
            selected,
        }));
        self.focus = Focus::AgentModal;
        self.reset_blink();
        self.request_redraw();
    }
}

/// 标准化路径键字符串，屏蔽末尾分隔符与大小写差异。
pub(crate) fn normalize_ws_key(raw: &str) -> String {
    raw.trim().trim_end_matches(['/', '\\']).to_owned()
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
