//! 【Git】【仓库状态刷新与后台任务结果处理】

use super::*;

impl App {
    /// 处理目录监视报告的变化 `changes`：`rescan` 或 `git` 为真时刷新状态和分支，否则仅当
    /// `paths` 中有位于仓库内且未被忽略的路径时刷新状态。没有当前仓库或当前仓库已删除时改为
    /// 重新查找仓库。
    ///
    /// 是否被忽略以 `git` 上次给出的忽略列表为准（[`GitState::is_ignored`]）。该列表只含未跟踪的
    /// 路径，因此已跟踪的文件即使匹配忽略规则，其改动仍然触发刷新。不在列表中的新文件触发一次
    /// 刷新，之后即出现在列表中；`.gitignore` 自身不被忽略，其改动触发的刷新会得到新的列表。
    pub(in crate::app) fn git_paths_changed(&mut self, changes: &winc_editor::Changes) {
        let winc_editor::Changes {
            ref paths,
            rescan,
            git,
            repository,
            git_config,
        } = *changes;
        // 没有当前仓库时，只有 `.git` 本身出现或重新扫描才可能多出仓库；其余的 `git` 变化来自
        // 查找范围之外的仓库（依赖目录中的仓库等），不重新查找。更深的仓库由后台查找加入。
        let found = match self.git.root {
            None => rescan || repository,
            Some(_) => rescan || git,
        };
        if found && self.git_enabled() && self.git_root_stale() {
            // 查找进行期间的通知合并为查找结束后的一次。
            if self.git.root.is_none() && self.git_scanning() {
                self.git.scan_again = true;
                return;
            }
            self.git_rediscover();
            self.git_scan_repositories();
            return;
        }
        let Some(root) = self.git.root.as_deref() else {
            return;
        };
        let other = self.git.touches_other_repository(paths, root);
        if rescan || git {
            self.git.refs_wanted = true;
            if rescan || git_config {
                self.git.config_wanted = true;
            }
            self.schedule_git_refresh();
        } else if paths
            .iter()
            .any(|p| p.starts_with(root) && !self.git.is_ignored(p))
        {
            self.schedule_git_refresh();
        }
        // 其他仓库里的文件变了：重新读取它们的状态，文件树里的标记随之更新。
        if other {
            self.git_read_summaries();
        }
    }

    /// 安排一次合并节流后的后台刷新；无窗口环境（单元测试）直接同步触发，避免测试等待定时器。
    pub(in crate::app) fn schedule_git_refresh(&mut self) {
        if self.window.handle.is_none() {
            self.git_refresh_status();
            return;
        }
        if self.git.running.is_some() {
            self.git.again = true;
            return;
        }
        let due = Instant::now() + WATCH_COALESCE;
        if self.git.refresh_due.is_none() {
            self.git.refresh_due = Some(due);
        }
    }

    /// 刷新仓库状态以及分支、储藏列表（含低频仓库配置）。
    ///
    /// 不在仓库中时不做任何操作；正在刷新时，完成后再补做一次。
    pub(in crate::app) fn git_refresh(&mut self) {
        self.git.refs_wanted = true;
        self.git.config_wanted = true;
        self.git.refresh_due = None;
        self.git_refresh_status();
    }

    /// 只刷新状态，分支与储藏列表保持不变。
    ///
    /// 分支与储藏只随 `.git` 中的内容变化（目录监视报告 `git`，或 winc 自身执行的 Git 操作），
    /// 这些情况都经由 [`App::git_refresh`]。工作区中每保存一次文件只运行一个 `status` 进程，
    /// 不运行 `for-each-ref` 和 `stash list`。
    pub(in crate::app) fn git_refresh_status(&mut self) {
        let Some(root) = self.git.root.clone() else {
            return;
        };
        if self.git.running.is_some() {
            self.git.again = true;
            return;
        }
        self.git.recheck_due = Some(Instant::now() + STATUS_RECHECK);
        // 尚未读取到状态时（刚打开、上次出错）同样没有分支列表，因此一并读取。
        let first = self.git.status.is_none();
        let refs = std::mem::take(&mut self.git.refs_wanted) || first;
        let read_config = refs && (std::mem::take(&mut self.git.config_wanted) || first);
        let prev_head = self.git.status.as_ref().map(|s| s.head.clone());
        let cancel = Cancel::default();
        self.git.running = Some(cancel.clone());
        let sender = self.git.sender.clone();
        let read_version = !self.git.old_git_warned && self.git.version_read.insert(root.clone());
        let head = self.git.status.as_ref().and_then(|s| s.oid.clone());
        let authors_key = (root.clone(), head);
        let read_authors = self.git.authors_for.as_ref() != Some(&authors_key);
        if read_authors {
            self.git.authors_for = Some(authors_key);
        }
        // 上次未找到 `git` 时本次在后台重新查找（用户可能刚安装）。
        self.spawn_git(UserEvent::GitStatus, move |tool| {
            let usable = |git: Git| git.reaches(&root).then_some(git);
            let tool = tool.and_then(|git| usable(git).ok_or(Unavailable::NotInstalled));
            let missing = tool.is_err();
            let (status, refs) = match &tool {
                Err(e) => (Err(e.to_string()), None),
                Ok(git) if !refs => (git.status(&root, &cancel), None),
                // 各项互不依赖，同时读取；低频仓库配置仅在首次、手动刷新或 `.git/config` 变动时
                // 读取，避免多 Agent 并发写工作树时每次刷新拉起十余个冗余子进程。
                Ok(git) => std::thread::scope(|scope| {
                    let (root, cancel) = (&root, &cancel);
                    // 先读状态：其中对仓库配置的检查结果会被记住，随后同时进行的各项直接使用，
                    // 不各自再检查一遍。
                    let status = git.status(root, cancel);
                    let Ok(status_ok) = &status else {
                        return (status, None);
                    };
                    let branch_changed = prev_head.as_ref() != Some(&status_ok.head);
                    let read_push = read_config || branch_changed;
                    // 收敛为最多 4 路并发工作线程，避免首次打开 Linux 内核等大仓库时瞬间拉起十余个
                    // `git` 子进程打满磁盘 I/O 与 CPU。
                    let primary = scope.spawn(|| {
                        let branches = git.branches(root, cancel).unwrap_or_default();
                        let worktrees = git.worktrees(root, cancel).ok();
                        (branches, worktrees)
                    });
                    let secondary = scope.spawn(|| {
                        let stashes = git.stashes(root, cancel).unwrap_or_default();
                        let recent_branches = git.recent_branches(root, cancel).unwrap_or_default();
                        let tags = git.tags(root, cancel).unwrap_or_default();
                        (stashes, recent_branches, tags)
                    });
                    let config_worker = (read_push || read_config).then(|| {
                        scope.spawn(move || {
                            let push_target = read_push.then(|| branch::push_target(git, root));
                            let config = read_config.then(|| RepoConfig {
                                remotes: git.remotes(root, cancel).unwrap_or_default(),
                                remote_list: git.remote_list(root, cancel).unwrap_or_default(),
                                publish_remote: git.publish_target(root, None).ok(),
                                pull_rebase: git.pull_rebases(root) == Some(true),
                                common_dir: git.common_dir(root, cancel).ok(),
                                template: git.commit_template(root, cancel),
                            });
                            (push_target, config)
                        })
                    });
                    let meta_worker = (read_version || read_authors).then(|| {
                        scope.spawn(|| {
                            let version = read_version.then(|| git.version(root, cancel)).flatten();
                            let history = read_authors
                                .then(|| {
                                    let (commits, own) =
                                        (commit::AUTHOR_COMMITS, commit::OWN_MESSAGES);
                                    git.recent_history(root, commits, own).ok()
                                })
                                .flatten();
                            (version, history)
                        })
                    });
                    let (branches, worktrees) = primary.join().unwrap_or_default();
                    let (stashes, recent_branches, tags) = secondary.join().unwrap_or_default();
                    let (push_target, config) = config_worker
                        .and_then(|h| h.join().ok())
                        .unwrap_or((None, None));
                    let (version, history) = meta_worker
                        .and_then(|h| h.join().ok())
                        .unwrap_or((None, None));
                    let refs = Refs {
                        branches,
                        tags,
                        push_target,
                        config,
                        stashes,
                        recent_branches,
                        worktrees,
                        home: winc_editor::wsl::home_dir(root),
                        version,
                        history,
                    };
                    (status, Some(refs))
                }),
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
        let (tool, shell) = (self.git.tool.clone(), self.format.formatter.shell().clone());
        let program = self.config.git_path.clone();
        // 共用的 `git` 只在这里取得：是否信任所有仓库、是否借用本机的提交者身份由各副本共用。
        let trust_all = self.config.git_trust_all_repositories == Some(true);
        let identity = self.config.remote_git_identity == Some(true);
        self.spawn_blocking_then(done, move || {
            let git = tool.resolve(&shell, program.as_deref());
            if let Ok(git) = &git {
                git.trust_all(trust_all);
                git.borrow_identity(identity);
            }
            work(git)
        });
    }

    /// 接收后台刷新的结果；成功时同时更新已打开的 Git 差异。
    pub(in crate::app) fn poll_git(&mut self) {
        self.git_take_scan();
        self.git_take_line_counts();
        self.take_push_preview();
        self.take_transfer_commits();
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
        let mut others = false;
        while let Ok(outcome) = self.git.receiver.try_recv() {
            if self.git.root.as_deref() != Some(outcome.root.as_path()) {
                continue;
            }
            self.git.running = None;
            // 这份状态读取于暂存的操作写完之前：不采用，随后重新读取。
            if self.git.commit.outdates_status() {
                self.git.refs_wanted |= outcome.refs.is_some();
                reread = true;
                continue;
            }
            let had_refs = outcome.refs.is_some();
            match outcome.status {
                Ok(mut status) => {
                    // 新的行数统计完成之前沿用上一次的结果，数字不会先消失再出现。
                    if let Some(old) = &self.git.status {
                        status.line_counts = old.line_counts.clone();
                    }
                    // `HEAD`、分支或标签变化（提交、切换、新建、删除）时，重新读取已打开的日志。
                    let head_moved = self
                        .git
                        .status
                        .as_ref()
                        .is_some_and(|old| old.oid != status.oid);
                    let refs_moved = self.git.status.is_some()
                        && outcome.refs.as_ref().is_some_and(|refs| {
                            self.git.branches != refs.branches || self.git.tags != refs.tags
                        });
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
                    self.begin_commit_shift(old, rows);
                    if let Some(refs) = outcome.refs {
                        let before = std::mem::replace(&mut self.git.branches, refs.branches);
                        self.prune_favorite_branches();
                        self.git.stashes = refs.stashes;
                        self.git.tags = refs.tags;
                        self.git.recent_branches = refs.recent_branches;
                        self.git.refs_version += 1;
                        if let Some(push_target) = refs.push_target {
                            self.git.push_target = push_target;
                        }
                        if let Some(cfg) = refs.config {
                            self.git.remotes = cfg.remotes;
                            self.git.remote_list = cfg.remote_list;
                            self.git.publish_remote = cfg.publish_remote;
                            self.git.pull_rebase = cfg.pull_rebase;
                            self.git.commit.set_template(cfg.template);
                            if let Some(watcher) = &mut self.disk.watcher {
                                watcher.watch_git_dir(cfg.common_dir.as_deref());
                            }
                        }
                        self.git.home = refs.home;
                        self.warn_old_git(refs.version);
                        if let Some(history) = refs.history {
                            self.git.authors = history.authors;
                            self.git.own_messages = history.own;
                            self.git.my_email = history.me;
                            self.git.commit.message_history_changed();
                        }
                        self.branch_picker_refreshed(&before);
                        let mut listed = false;
                        if let Some(worktrees) = refs.worktrees
                            && self.git.worktrees != worktrees
                        {
                            self.git.worktrees = worktrees;
                            self.location_picker_refreshed();
                            self.update_window_title();
                            listed = true;
                        }
                        // 只有工作树列表变动、提交视图正在展示其他仓库、或位置选择器打开时才扫描
                        // 其他位置；避免单仓库视图下每次 `.git` 变动都串行扫描多达 32 个工作树。
                        if listed
                            || (self.commit_shows_others() && self.commit_shown())
                            || self.picker_lists_locations()
                        {
                            self.git_read_summaries();
                        }
                    }
                    self.git.problem = None;
                    self.git.missing = false;
                    self.fetch_last_commit();
                    refreshed = true;
                    // 只读了状态的这次刷新没有读其他仓库：列着其他仓库时补读，文件保存后各仓库的
                    // 更改一起更新。
                    others |= !had_refs;
                    if had_refs {
                        self.start_waiting_logs();
                    }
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
                    self.start_waiting_logs();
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
                self.schedule_git_refresh();
            }
            if others && self.commit_shows_others() && self.commit_shown() {
                self.git_read_summaries();
            }
            if refreshed {
                self.refresh_git_diffs();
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
        self.adopt_nested_repositories();
    }

    /// 合并、拣选或还原中断时，将 `git` 生成的提交信息（`MERGE_MSG`）填入提交信息框。
    ///
    /// 每次中断只填入一次；提交信息框已有内容时不修改。
    fn prefill_merge_message(&mut self) {
        use winc_editor::git::Operation;
        let operation = self.git.status.as_ref().and_then(|s| s.operation);
        if !matches!(
            operation,
            Some(Operation::Merge | Operation::CherryPick | Operation::Revert)
        ) {
            self.git.commit.prefilled = false;
            return;
        }
        if self.git.commit.prefilled || !self.git.commit.message_unwritten() {
            return;
        }
        let (Some(root), Some(git)) = (self.git.root.as_deref(), self.git.tool.get()) else {
            return;
        };
        if let Some(message) = git.merge_message(root) {
            self.git.commit.message.set_text(&message);
            self.git.commit.prefilled = true;
        }
    }

    /// 在标签 `id`（文件 `path`）关闭后释放其逐行追溯、改动标记、差异标签记录和日志的 `git log`。
    ///
    /// 没有其他标签打开同一文件时，同时释放该文件在 `HEAD` 中的内容（基准）；日志都已关闭时，日志
    /// 的位置回到设置（见 [`App::settle_log_placement`]）。
    pub(in crate::app) fn forget_git_document(&mut self, id: DocumentId, path: Option<&Path>) {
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
