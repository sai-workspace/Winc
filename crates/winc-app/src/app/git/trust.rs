//! 【Git】【仓库信任】检查风险配置，处理授权与跨窗口撤销。

use super::*;

impl App {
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
        let mut detail = format!("{}\n\n{}", root.display(), t!("git-trust-confirm-detail"));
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
    pub(in crate::app) fn answer_git_trust(
        &mut self,
        root: &Path,
        fingerprint: u64,
        trusted: bool,
    ) {
        if !trusted {
            return;
        }
        let trusted = root.to_path_buf();
        self.update_state(move |state| state.trust_repo(&trusted, fingerprint));
        if let Some(git) = self.git.tool.get() {
            git.trust(root, fingerprint);
        }
        self.sync_settings_listed();
        self.git_refresh();
    }

    /// 撤销设置页中第 `index` 条已信任的 Git 仓库，并立即令所有窗口的该仓库回到未信任状态。
    pub(in crate::app) fn untrust_git_repo(&mut self, index: usize) {
        if let Some((root, _)) = self.state.trusted_repos().get(index).cloned() {
            self.revoke_git_trust(Some(root));
        }
    }

    /// 清除全部已信任的 Git 仓库，并立即令所有窗口的仓库回到未信任状态。
    pub(in crate::app) fn clear_trusted_git_repos(&mut self) {
        if !self.state.trusted_repos().is_empty() {
            self.revoke_git_trust(None);
        }
    }

    /// 持久化撤销 `root`（`None` 表示全部）的信任，并同步通知所有编辑器窗口立即失效。
    fn revoke_git_trust(&mut self, root: Option<PathBuf>) {
        let target = root.clone();
        self.update_state(move |state| match target.as_deref() {
            Some(path) => state.untrust_repo(path),
            None => state.clear_trusted_repos(),
        });
        self.apply_git_untrust(root.as_deref());
        if self.is_settings_window() {
            self.link
                .shared
                .request(crate::winc::Request::GitUntrust(root));
        }
    }

    /// 在本窗口中使对 `root`（`None` 表示全部）的 Git 信任失效并刷新状态。
    pub(crate) fn apply_git_untrust(&mut self, root: Option<&Path>) {
        match root {
            Some(path) => {
                self.state.untrust_repo(path);
                if let Some(git) = self.git.tool.get() {
                    git.untrust(path);
                }
            }
            None => {
                self.state.clear_trusted_repos();
                if let Some(git) = self.git.tool.get() {
                    git.clear_trusted();
                }
            }
        }
        self.git.asked_trust.clear();
        self.sync_settings_listed();
        self.git_refresh();
    }
}
