//! 【Git】【仓库状态刷新与后台任务结果处理】

use super::*;

impl App {
    /// 目录监视中只有索引或工作区文件变化时刷新状态，引用或配置变化时一并读取分支。
    /// 仓库根目录或其上级目录变化时核对仓库，确认仓库消失后重新查找。
    ///
    /// 是否被忽略以 `git` 上次给出的忽略列表为准（[`GitState::is_ignored`]）。该列表只含未跟踪的
    /// 路径，因此已跟踪的文件即使匹配忽略规则，其改动仍然触发刷新。不在列表中的新文件触发一次
    /// 刷新，之后即出现在列表中；`.gitignore` 自身不被忽略，其改动触发的刷新会得到新的列表。
    pub(in crate::app) fn git_paths_changed(
        &mut self,
        changes: &winc_editor::Changes,
        origin: Option<&Path>,
    ) {
        let winc_editor::Changes {
            ref paths,
            rescan,
            git,
            ref git_dirs,
            git_index_only,
            repository,
            git_config,
        } = *changes;
        if !self.git_enabled() {
            return;
        }
        // 没有当前仓库时，只有 `.git` 本身出现或重新扫描才可能多出仓库；其余的 `git` 变化来自
        // 查找范围之外的仓库（依赖目录中的仓库等），不重新查找。更深的仓库由后台查找加入。
        if self.git.root.is_none() {
            if rescan || repository {
                self.git_find_first();
            }
            return;
        }
        if self.git_repositories_changed(changes, origin) {
            self.git_rediscover_with(rescan || repository);
        }
        let Some(root) = self.git.root.as_deref() else {
            return;
        };
        let overlaps = |repo: &Path, dir: &Path| repo.starts_with(dir) || dir.starts_with(repo);
        let mut others = self.git.other_repositories_of(paths, root);
        let refresh = if rescan || git {
            self.git.summaries_stale = true;
            if let Some(dir) = origin {
                let own =
                    |dir: &Path, repo: &Path| dir.ends_with(".git") && dir.parent() == Some(repo);
                // 变化都在列出的仓库自己的 `.git` 中时，只重读这些仓库、包含它们的仓库，以及共用这些
                // `.git` 的工作树和子模块。其余情况无法对应到仓库，全部重读。
                let known = !rescan
                    && !git_dirs.is_empty()
                    && (git_dirs.iter())
                        .all(|dir| self.git.repositories.iter().any(|repo| own(dir, repo)));
                let shared = git_dirs.iter().any(|dir| {
                    own(dir, root) || self.git.worktrees.iter().any(|w| own(dir, &w.path))
                });
                let summaries = (self.git.summaries.lock()).unwrap_or_else(PoisonError::into_inner);
                let worktrees =
                    (self.git.summary_worktrees.lock()).unwrap_or_else(PoisonError::into_inner);
                let inside = |repo: &Path| {
                    (git_dirs.iter().filter_map(|dir| dir.parent()))
                        .any(|dir| repo.starts_with(dir))
                };
                let git_dir_of = |repo: &Path| {
                    let dir = if repo == root {
                        self.git.status.as_ref().and_then(|s| s.git_dir.as_deref())
                    } else {
                        summaries.get(repo).and_then(|s| s.git_dir.as_deref())
                    };
                    dir.filter(|gd| !gd.ends_with(".git") || gd.parent() == Some(repo))
                };
                let touched = |repo: &Path| {
                    git_dirs.iter().any(|dir| dir.starts_with(repo))
                        || match git_dir_of(repo) {
                            Some(gd) => git_dirs.iter().any(|dir| gd.starts_with(dir)),
                            None => {
                                inside(repo)
                                    || (shared && self.git.worktrees.iter().any(|w| w.path == repo))
                                    || (git_dirs.iter().filter_map(|dir| dir.parent()))
                                        .filter_map(|main| worktrees.get(main))
                                        .flatten()
                                        .any(|w| w.path == repo)
                            }
                        }
                };
                let in_origin = |repo: &Path| {
                    overlaps(repo, dir)
                        || git_dir_of(repo).is_some_and(|gd| overlaps(gd, dir))
                        || (repo == root
                            && self.git.worktrees.iter().any(|w| overlaps(&w.path, dir)))
                        || touched(repo)
                };
                for repo in &self.git.repositories {
                    if repo != root
                        && in_origin(repo)
                        && (!known || touched(repo))
                        && !others.contains(repo)
                    {
                        others.push(repo.clone());
                    }
                }
                in_origin(root) && (!known || git_dir_of(root).is_none() || touched(root))
            } else {
                self.git.others_wanted = true;
                true
            }
        } else {
            false
        };
        if refresh {
            self.git.refs_wanted |= rescan || !git_index_only;
            self.git.config_wanted |= rescan || git_config;
            self.schedule_git_refresh();
        } else if !rescan
            && !git
            && paths
                .iter()
                .any(|p| p.starts_with(root) && !self.git.is_ignored(p))
        {
            self.schedule_git_refresh();
        }
        // 其他仓库里的文件变了：重新读取这些仓库的状态，文件树里的标记随之更新。
        if self.window.handle.is_none() {
            self.git_reread_summaries(others);
        } else if !others.is_empty() {
            self.git
                .summaries_due
                .get_or_insert_with(|| (Instant::now() + WATCH_COALESCE, HashSet::new()))
                .1
                .extend(others);
        }
    }

    /// 在没有前台分支操作或暂存进行时立即刷新状态，否则退回合并节流调度。
    fn trigger_git_refresh(&mut self) {
        if self.git.branch.running.is_none() && !self.git.commit.staging_active() {
            self.git_refresh_status();
        } else {
            self.schedule_git_refresh();
        }
    }

    /// 编辑器保存文档 `id` 后，若文件属于当前或已知仓库且未被忽略，立即触发 Git 状态刷新，
    /// 无需等待文件监视往返及二次防抖。
    pub(in crate::app) fn git_document_saved(&mut self, id: DocumentId) {
        if !self.git_enabled() {
            return;
        }
        let Some(path) = self.editor.document(id).and_then(|d| d.path.clone()) else {
            return;
        };
        if let Some(root) = self.git.root.as_deref() {
            let others = self
                .git
                .other_repositories_of(std::slice::from_ref(&path), root);
            if path.starts_with(root) && !self.git.is_ignored(&path) {
                self.trigger_git_refresh();
            }
            self.git_reread_summaries(others);
        }
    }

    /// 安排一次合并节流后的后台刷新；无窗口环境（单元测试）直接同步触发，避免测试等待定时器。
    pub(in crate::app) fn schedule_git_refresh(&mut self) {
        if self.window.handle.is_none() {
            self.git_refresh_status();
            return;
        }
        if self.git.refresh_due.is_none() || self.git.running.is_some() {
            self.git.refresh_due = Some(Instant::now() + WATCH_COALESCE);
        }
    }

    /// 刷新仓库状态以及分支、储藏列表（含低频仓库配置），提交视图列着其他仓库时一并重读它们。
    ///
    /// 不在仓库中时不做任何操作；正在刷新时，完成后再补做一次。
    pub(in crate::app) fn git_refresh(&mut self) {
        self.git.refs_wanted = true;
        self.git.config_wanted = true;
        self.git.others_wanted = true;
        self.git_refresh_status();
    }

    /// 刷新状态。普通保存、暂存不重读引用；发现分支或提交已变化时一并刷新，
    /// 避免先于监视通知读取新状态后错过分支配置的更新。
    pub(in crate::app) fn git_refresh_status(&mut self) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.git.running.is_some() {
            self.git.again = true;
            return;
        }
        self.git.refresh_due = None;
        self.git.recheck_due = None;
        // 尚未读取到状态时（刚打开、上次出错）同样没有分支列表，因此一并读取。
        let first = self.git.status.is_none();
        let refs = std::mem::take(&mut self.git.refs_wanted) || first;
        let read_config = refs && (std::mem::take(&mut self.git.config_wanted) || first);
        let prev_head = self.git.status.as_ref().and_then(|s| s.head.clone());
        let prev_oid = self.git.status.as_ref().and_then(|s| s.oid.clone());
        let cancel = Cancel::default();
        self.git.running = Some(cancel.clone());
        let sender = self.git.sender.clone();
        let read_version =
            refs && !self.git.old_git_warned && !self.git.version_read.contains(&root);
        let authors_for = self.git.authors_for.clone();
        let my_email = self.git.my_email.clone();
        // 上次未找到 `git` 时本次在后台重新查找（用户可能刚安装）。
        self.spawn_git(UserEvent::GitStatus, move |tool| {
            let usable = |git: Git| git.reaches(&root).then_some(git);
            let tool = tool.and_then(|git| usable(git).ok_or(Unavailable::NotInstalled));
            let missing = tool.is_err();
            let (status, refs) = match &tool {
                Err(e) => (Err(e.to_string()), None),
                Ok(git) => {
                    let (root, cancel) = (&root, &cancel);
                    if read_config {
                        git.invalidate_inspection(root);
                    }
                    // 先读状态：其中对仓库配置的检查结果会被记住，随后同时进行的各项直接使用，
                    // 不各自再检查一遍。
                    let status = git.status(root, cancel);
                    let refs = status.as_ref().ok().and_then(|status_ok| {
                        let branch_changed = prev_head != status_ok.head;
                        let identity_changed = my_email != status_ok.user_email;
                        if cancel.is_cancelled()
                            || (!refs
                                && !branch_changed
                                && !identity_changed
                                && prev_oid == status_ok.oid)
                        {
                            return None;
                        }
                        let read_authors =
                            first || identity_changed || authors_for != status_ok.oid;
                        Some(Refs::read(
                            git,
                            root,
                            cancel,
                            status_ok,
                            read_config || branch_changed,
                            read_version,
                            read_authors,
                        ))
                    });
                    (status, refs)
                }
            };
            let _ = sender.send(Outcome {
                root,
                status,
                missing,
                refs,
            });
        });
    }

    /// `version` 低于 [`winc_editor::git::MINIMUM_VERSION`] 时提示一次：部分命令在旧版本上
    /// 会因不认识的选项而失败。读不出版本时不提示。
    pub(in crate::app) fn warn_old_git(&mut self, version: Option<(u32, u32)>) {
        let minimum = winc_editor::git::MINIMUM_VERSION;
        let Some(found) = version.filter(|v| *v < minimum && !self.git.old_git_warned) else {
            return;
        };
        self.git.old_git_warned = true;
        let (found, minimum) = (
            format!("{}.{}", found.0, found.1),
            format!("{}.{}", minimum.0, minimum.1),
        );
        self.notify(
            NoticeKind::Warning,
            t!(
                "git-version-too-old",
                version = found.as_str(),
                minimum = minimum.as_str()
            ),
        );
    }

    /// 在后台执行一项 Git 任务，完成后以 `done` 唤醒界面线程接收结果。
    ///
    /// 线程的启动与唤醒见 [`App::spawn_blocking_then`]。
    ///
    /// `work` 收到共用的 `git`（尚未找到时在后台查找，找不到时为原因）。`work` 运行 `git` 并等待
    /// 其结束（拉取、推送等待网络，提交等待钩子），因此使用单独的线程，不占用共用的线程池；
    /// 各 Git 功能的后台任务都由此启动。
    pub(in crate::app) fn spawn_git(
        &mut self,
        done: UserEvent,
        work: impl FnOnce(Result<Git, Unavailable>) + Send + 'static,
    ) {
        let resolve = self.git_resolver();
        self.spawn_blocking_then(done, move || work(resolve()));
    }

    fn git_resolver(&self) -> impl FnOnce() -> Result<Git, Unavailable> + Send + use<> {
        let (tool, shell) = (self.git.tool.clone(), self.format.formatter.shell().clone());
        let program = self.config.git_path.clone();
        // 共用的 `git` 只在这里取得：是否信任所有仓库、是否借用本机的提交者身份由各副本共用。
        let trust_all = self.config.git_trust_all_repositories == Some(true);
        let identity = self.config.remote_git_identity == Some(true);
        #[inline(never)]
        move || {
            let git = tool.resolve(&shell, program.as_deref())?;
            git.trust_all(trust_all);
            git.borrow_identity(identity);
            Ok(git)
        }
    }

    /// 接收后台刷新的结果；成功时同时更新已打开的 Git 差异。
    pub(in crate::app) fn poll_git(&mut self) {
        self.git_take_scan();
        self.git_take_line_counts();
        self.take_push_preview();
        self.take_transfer_commits();
        self.take_branch_suggestions();
        self.take_clone_check();
        self.take_auto_fetch();
        // 其他仓库的状态由后台直接写入，读完时同样到达这里：列着其他仓库时重新绘制。
        if self.commit_shows_others() && self.commit_shown() {
            self.prune_other_checked();
            self.request_redraw();
        }
        let mut changed = false;
        let mut refreshed = false;
        let mut reread = false;
        while let Ok(outcome) = self.git.receiver.try_recv() {
            if self.git.root.as_deref() != Some(outcome.root.as_path()) {
                continue;
            }
            self.git.running = None;
            // 这份状态读取于暂存的操作写完之前：不采用，随后重新读取。
            if self.git.commit.outdates_status() {
                if let Some(refs) = outcome.refs {
                    self.git.refs_wanted = true;
                    self.git.config_wanted |= refs.config.is_some();
                }
                reread = true;
                continue;
            }
            match outcome.status {
                Ok(status) => {
                    // `HEAD`、分支或标签变化（提交、切换、新建、删除）时，重新读取已打开的日志。
                    let head_moved = self
                        .git
                        .status
                        .as_ref()
                        .is_some_and(|old| old.oid != status.oid);
                    let refs = outcome.refs.as_ref();
                    let branches_changed = refs.is_some_and(|r| *self.git.branches != r.branches);
                    let refs_moved = self.git.status.is_some()
                        && (branches_changed || refs.is_some_and(|r| self.git.tags != r.tags));
                    let forced_reload = std::mem::take(&mut self.git.logs_outdated);
                    if let Some(watcher) = &self.disk.watcher {
                        watcher.set_own_git_dir(status.git_dir.as_deref());
                    }
                    self.git.changes.head_is(status.oid.as_deref());
                    self.git.commit.head_is(status.oid.as_deref());
                    self.git.decorations = status.decorations(&outcome.root);
                    self.git.ignored_paths = status.ignored.iter().cloned().collect();
                    // 有变化的文件数超过上限时，只在首次超过时提示，之后的刷新不再重复提示。
                    let was_truncated = self.git.status.as_ref().is_some_and(|s| s.truncated);
                    if status.truncated && !was_truncated {
                        let count = winc_editor::git::STATUS_LIMIT;
                        self.notify(
                            NoticeKind::Warning,
                            t!("git-status-truncated", count = count),
                        );
                    }
                    let rows = self.commit_shown().then(|| self.commit_rows());
                    let both_clean = status.entries.is_empty()
                        && self
                            .git
                            .status
                            .as_ref()
                            .is_some_and(|old| old.entries.is_empty() && old.oid == status.oid);
                    let old = self.git.status.replace(status);
                    if let (Some(root), Some(status)) =
                        (self.git.root.clone(), self.git.status.as_ref())
                        && self.git.commit.sync_status_to_active(&root, status)
                    {
                        self.persist_changelists(&root);
                    }
                    if !both_clean {
                        self.git_count_lines();
                    }
                    self.carry_checks_in();
                    self.carry_commit_rows(old, rows);
                    if let Some(refs) = outcome.refs {
                        let before =
                            std::mem::replace(&mut self.git.branches, Arc::new(refs.branches));
                        self.prune_favorite_branches();
                        self.git.stashes = refs.stashes;
                        self.git.tags = refs.tags;
                        self.git.recent_branches = refs.recent_branches;
                        self.git.refs_version += 1;
                        let mut remotes_changed = false;
                        if let Some(cfg) = refs.config {
                            remotes_changed = *self.git.remotes != cfg.sync.remotes;
                            self.git.remotes = Arc::new(cfg.sync.remotes);
                            self.git.remote_list = cfg.sync.remote_list;
                            self.git.publish_remote = cfg.sync.publish_remote;
                            self.git.pull_rebase = cfg.sync.pull_rebase;
                            self.git.push_target = cfg.sync.destination.map(|(remote, target)| {
                                if target.starts_with("refs/") {
                                    target
                                } else {
                                    format!("{remote}/{target}")
                                }
                            });
                            self.git.commit.set_template(cfg.template);
                            if let Some(watcher) = &mut self.disk.watcher {
                                watcher.watch_git_dir(cfg.common_dir.as_deref());
                            }
                        }
                        self.git.home = refs.home;
                        if refs.version.is_some() {
                            self.git.version_read.insert(outcome.root.clone());
                        }
                        self.warn_old_git(refs.version);
                        if let Some(history) = refs.history {
                            self.git.authors_for =
                                self.git.status.as_ref().and_then(|s| s.oid.clone());
                            self.git.authors = history.authors;
                            self.git.own_messages = history.own;
                            self.git.my_email = history.me;
                            self.git.commit.message_history_changed();
                        }
                        self.branch_picker_refreshed(&before);
                        if branches_changed || remotes_changed {
                            self.refresh_branch_suggestions();
                        }
                        let mut listed = false;
                        if let Some(worktrees) = refs.worktrees
                            && self.git.worktrees != worktrees
                        {
                            self.git.worktrees = worktrees;
                            self.location_picker_refreshed();
                            self.update_window_title();
                            listed = true;
                        }
                        // 只有工作树列表变动、位置选择器打开、或提交视图展示的其他仓库可能有变化时
                        // 才扫描其他位置，避免每次 `.git` 变动都串行扫描所有仓库和工作树。
                        let others = self.commit_shows_others() && self.commit_shown();
                        if listed
                            || (others && self.git.others_wanted)
                            || self.picker_lists_locations()
                        {
                            self.git.others_wanted = false;
                            self.git_read_summaries();
                        } else if others && self.git_has_worktrees() {
                            // 当前仓库的其他工作树与它共用分支。
                            self.git_reread_summaries(vec![outcome.root.clone()]);
                        }
                    }
                    self.git.problem = None;
                    self.git.missing = false;
                    self.fetch_last_commit();
                    refreshed = true;
                    if forced_reload || head_moved {
                        self.git.log_reload_due = None;
                        self.reload_logs();
                        self.git.commit.history.outdate();
                    } else if refs_moved {
                        // 仅其他分支/标签变动（如后台 Agent 提交）：合并短时间内的连续变动再重拉日志。
                        if self.window.handle.is_none() {
                            self.reload_logs();
                        } else if self.git.log_reload_due.is_none() {
                            self.git.log_reload_due = Some(Instant::now() + LOG_RELOAD_COALESCE);
                        }
                        self.git.commit.history.outdate();
                    }
                }
                Err(e) => {
                    self.git.status = None;
                    self.git.decorations.clear();
                    self.git.problem = Some(e);
                    self.git.missing = outcome.missing;
                }
            }
            self.git.generation += 1;
            changed = true;
        }
        // 暂存的操作仍在进行时由其结束后读取（见 `App::staging_finished`）。
        if reread && !self.git.commit.staging_active() {
            self.git_refresh_status();
        }
        if changed {
            self.check_git_trust();
            if std::mem::take(&mut self.git.again) {
                self.trigger_git_refresh();
            }
            // 只读了状态的刷新没有读其他仓库：列着其他仓库并且它们可能有变化时补读。
            if std::mem::take(&mut self.git.others_wanted)
                && self.commit_shows_others()
                && self.commit_shown()
            {
                self.git_read_summaries();
            }
            if refreshed {
                self.refresh_git_diffs();
                self.refresh_git_blame();
                self.refresh_combined();
                self.sync_index_texts();
                self.prefill_merge_message();
                self.prefill_commit_template();
            }
            // 改动全部提交后，提交卡片随之收起。
            self.settle_commit_focus();
            self.request_redraw();
        }
        self.refresh_other_diffs();
        self.git_take_added();
        self.git_take_followed();
        self.adopt_nested_repositories();
    }

    /// 合并、拣选或还原中断时，将 `git` 生成的提交信息（`MERGE_MSG`）填入提交信息框。
    ///
    /// 每次中断只填入一次；提交信息框已有内容时不修改。
    /// 填入后没有改动过的信息随中断更新：停在下一个提交时换成该提交的信息，操作结束后清空。
    fn prefill_merge_message(&mut self) {
        use winc_editor::git::Operation;
        let status = self.git.status.as_ref();
        let operation = status.and_then(|s| s.operation);
        let stopped_at = status.map(|s| (s.operation, s.stopped_at.clone()));
        let untouched = self.git.commit.prefill_untouched();
        if !matches!(
            operation,
            Some(Operation::Merge | Operation::CherryPick | Operation::Revert)
        ) {
            // 正在提交时信息由提交的结果清空。
            if self.git.commit.busy {
                return;
            }
            self.git.commit.prefilled = None;
            if untouched {
                self.git.commit.message.set_text("");
                self.git.commit.template_used();
            }
            return;
        }
        let wanted = match self.git.commit.prefilled {
            Some(_) => untouched && self.git.commit.prefilled_at != stopped_at,
            None => self.git.commit.message_unwritten(),
        };
        if !wanted {
            return;
        }
        let message = self.git.status.as_ref().and_then(|s| s.message.clone());
        self.git.commit.prefilled_at = stopped_at;
        if message != self.git.commit.prefilled {
            let text = message.as_deref().unwrap_or_default();
            self.git.commit.message.set_text(text);
            self.git.commit.prefilled = message;
        }
    }

    /// 在标签 `id`（文件 `path`）关闭后释放其逐行追溯、改动标记、差异标签记录和日志的 `git log`。
    ///
    /// 没有其他标签打开同一文件时，同时释放该文件在 `HEAD` 中的内容（基准）；日志都已关闭时，日志
    /// 的位置回到设置（见 [`App::settle_log_placement`]）。
    pub(in crate::app) fn forget_git_document(&mut self, id: DocumentId, path: Option<&Path>) {
        if self.git.output_shown.is_some_and(|(doc, _)| doc == id) {
            self.stop_git_output();
        }
        self.git.blame.forget(id);
        self.git.log.forget(id);
        self.settle_log_placement();
        self.git.changes.forget_document(id);
        self.git.diff_tabs.remove(&id);
        if self.git.combined.as_ref().is_some_and(|t| t.doc == id) {
            self.git.combined = None;
        }
        if let Some(path) = path
            && !self
                .editor
                .documents
                .iter()
                .any(|d| d.path.as_deref() == Some(path))
        {
            self.git.changes.forget_base(path);
        }
    }
}
