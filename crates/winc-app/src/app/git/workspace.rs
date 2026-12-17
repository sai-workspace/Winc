//! 【Git】【Agent 会话工作区】提供 Git 查找目录与会话持久化键。

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use super::*;

/// 【Winc Agent】【会话仓库】保存 Agent 会话目录及进入 Agent 工作区前的 IDE 仓库。
#[derive(Default)]
pub(super) struct AgentWorkspace {
    pub(super) folder: Option<PathBuf>,
    pub(super) ide_root: Option<PathBuf>,
}

impl App {
    /// 返回 Git 操作对应的工作目录。
    pub(crate) fn git_folder(&self) -> Option<&Path> {
        self.git
            .agent_workspace
            .folder
            .as_deref()
            .or_else(|| self.editor.root())
    }

    /// 返回当前 Git 列表的持久化键。
    pub(super) fn git_session_path(&self) -> Option<&Path> {
        self.git
            .agent_workspace
            .folder
            .as_deref()
            .or_else(|| self.session_path())
    }

    /// 返回当前 Git 工作区需要额外扫描的目录。
    pub(super) fn git_extra_folders(&self) -> Vec<PathBuf> {
        if self.git.agent_workspace.folder.is_some() {
            Vec::new()
        } else {
            self.extra_folders()
        }
    }

    /// 在 Agent 会话目录变化后重新触发 Git 仓库扫描。
    pub(in crate::app) fn sync_agent_git_workspace(&mut self) {
        if !self.git_enabled() {
            return;
        }
        let target = self.agent_git_folder();
        if target.as_deref() != self.git.agent_workspace.folder.as_deref() {
            self.git_folder_changed();
        }
    }

    /// 更新 Agent Git 工作区范围，并清理旧目录的异步扫描结果。
    pub(super) fn prepare_agent_git_workspace(&mut self) {
        let target = self.agent_git_folder().map(Cow::into_owned);
        let enabled = self.git_enabled();
        let scope = &mut self.git.agent_workspace;
        if !enabled || (scope.folder.is_none() && target.is_none()) {
            scope.ide_root = None;
        } else if scope.folder.is_none() && self.git.root.is_some() {
            scope.ide_root.clone_from(&self.git.root);
        }
        scope.folder = target;
        self.git.scanned = Arc::default();
        self.git.added = Arc::default();
        self.git.scan_again = false;
    }

    /// 返回 Agent 模式下独立于 IDE 的会话目录。
    fn agent_git_folder(&self) -> Option<Cow<'_, Path>> {
        if !self.agent_workspace_mode() || !self.git_enabled() {
            return None;
        }
        let cwd = self.agent_cwd_cow();
        (Some(cwd.as_ref()) != self.editor.root()).then_some(cwd)
    }
}
