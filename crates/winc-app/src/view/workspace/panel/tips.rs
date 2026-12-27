//! 工作区按钮与列表项的悬停提示。

use super::*;

/// 返回面板内按钮的悬停提示（按钮矩形和提示文本）；没有提示时返回 `None`。
pub(in crate::view) fn tooltip(app: &App) -> Option<(Rect, String)> {
    use crate::app::{CommitTarget, DiffTarget};
    use winc_keymap::Action;
    use winc_layout::with_key;
    match app.pointer.hover {
        Hover::TerminalHeader(hit) => terminal_tips::header_tip(app, hit),
        Hover::BarButton(id) => app.bar_button_tooltip(id),
        Hover::Status(crate::app::StatusItem::Plugin(serial)) => app.code_status_tooltip(serial),
        Hover::Status(item @ crate::app::StatusItem::PluginPanel(at)) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, app.plugin_panel_page_title(at)?))
        }
        Hover::Status(item @ crate::app::StatusItem::Notices) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let tip = match app.notices.missed() {
                Some(_) => t!("workspace-tip-missed-notices"),
                None => t!("workspace-tip-notices"),
            };
            let label = with_key(tip, Some(Action::RecentNotices));
            Some((rect, label))
        }
        Hover::Start(_) | Hover::PickerRow(_) => super::super::start::recent_tooltip(app),
        // 状态栏中被截短的消息：提示全文。
        Hover::StatusMessage => Some((app.hits.status_message?, app.status_text()?.into_owned())),
        Hover::Status(item @ crate::app::StatusItem::Terminal) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let dock = crate::app::terminal::Dock::Primary;
            let label = app.aux_panel_label(dock, app.terminal.primary.open);
            Some((rect, with_key(label, Some(Action::ToggleTerminalPanel))))
        }
        Hover::Status(item @ crate::app::StatusItem::OtherTerminal) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let dock = crate::app::terminal::Dock::Other;
            let label = app.aux_panel_label(dock, app.terminal.other.open);
            let action = Some(Action::ToggleOtherTerminalPanel);
            Some((rect, with_key(label, action)))
        }
        Hover::Status(item @ crate::app::StatusItem::GitPanel) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let label = if app.git_panel_shown() {
                t!("git-panel-hide")
            } else {
                t!("git-panel-show")
            };
            Some((rect, with_key(label, Some(Action::GitShowLog))))
        }
        Hover::Status(item @ crate::app::StatusItem::Agent) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((
                rect,
                with_key(t!("status-agent-toggle"), Some(Action::ToggleAgent)),
            ))
        }
        Hover::Status(item @ crate::app::StatusItem::WorkspaceMode) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let label =
                crate::app::agent::workspace_mode::switch_mode_label(!app.agent_workspace_mode());
            Some((rect, with_key(label, Some(Action::ToggleAgentMaximize))))
        }
        Hover::Status(item @ crate::app::StatusItem::Remote) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((
                rect,
                with_key(&app.remote_tip(), Some(Action::RemoteConnect)),
            ))
        }
        Hover::Status(item @ crate::app::StatusItem::Position) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let label = match app.hex_active() {
                true => t!("menu-hex-go-to"),
                false => t!("cmd-go-to-line"),
            };
            Some((rect, with_key(label, Some(Action::GoToLine))))
        }
        Hover::Status(item @ crate::app::StatusItem::Lsp) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, app.lsp_status_tip()?))
        }
        Hover::Status(item @ crate::app::StatusItem::ReadOnly) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let (tip, action) = if app.editor.all_locked() {
                (t!("editor-readonly-all"), Action::ToggleReadOnlyAll)
            } else {
                match app.editor.active().filter(|d| d.preview_lockable()) {
                    Some(doc) if doc.is_preview_locked() => {
                        (t!("editor-unlock-preview"), Action::ToggleReadOnly)
                    }
                    Some(_) => (t!("editor-lock-preview"), Action::ToggleReadOnly),
                    None => (t!("cmd-toggle-read-only"), Action::ToggleReadOnly),
                }
            };
            Some((rect, with_key(tip, Some(action))))
        }
        Hover::Status(item @ crate::app::StatusItem::Debug) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            let label = app.debug_name().map_or_else(
                || t!("debug-title").to_owned(),
                |name| format!("{} · {name}", t!("debug-title")),
            );
            Some((rect, label))
        }
        Hover::Status(item @ crate::app::StatusItem::Update) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, crate::view::status::update_tooltip(app)?))
        }
        Hover::Status(item @ crate::app::StatusItem::Settings) => {
            let rect = app.hits.status.iter().find(|(_, i)| *i == item)?.0;
            Some((rect, with_key(t!("cmd-settings"), Some(Action::Settings))))
        }
        Hover::PickerPart(part @ crate::app::PickerPart::ConfigureShortcut(_)) => {
            let rect = app.hits.picker_parts.iter().find(|(_, p)| *p == part)?.0;
            Some((rect, t!("settings-keys-edit").to_owned()))
        }
        Hover::PickerPart(part @ crate::app::PickerPart::StarRow(row)) => {
            let rect = app.hits.picker_parts.iter().find(|(_, p)| *p == part)?.0;
            let branch = app.git.branches.get(app.picker_branch_at(row)?)?;
            let tip = if app.is_favorite_branch(branch) {
                t!("git-branch-unfavorite")
            } else {
                t!("git-branch-favorite")
            };
            Some((rect, tip.to_owned()))
        }
        // 分支选择器的拉取、推送、获取：写明会做什么（和谁差几个提交、推到哪里）；不能用时写原因。
        Hover::PickerPart(
            part @ (crate::app::PickerPart::Pull
            | crate::app::PickerPart::Push
            | crate::app::PickerPart::Fetch),
        ) => {
            let rect = app.hits.picker_parts.iter().find(|(_, p)| *p == part)?.0;
            let command = app.picker_action_command(part);
            let label = app.menu_label(command);
            let tip = if app.git.remotes.is_empty() {
                t!("git-push-no-remote").to_owned()
            } else {
                label.subtitle.unwrap_or(label.title)
            };
            Some((rect, tip))
        }
        // 提交按钮：无法提交时显示原因，可以提交时显示提交目标和快捷键；按住 ⌥ 时是提交并推送。
        Hover::Commit(CommitTarget::Commit) => {
            use winc_editor::git::{Head, Operation};
            let parts = app.commit_parts();
            let status = app.git.status.as_ref()?;
            if app.git.commit.busy {
                return None;
            }
            if let Some(reason) = app.commit_blocker(status) {
                return Some((parts.commit, reason));
            }
            let name = match (status.operation, &status.head) {
                (Some(Operation::Rebase), _) => t!("workspace-tip-continue-rebase").to_owned(),
                (Some(op), _) => t!("workspace-tip-finish-operation", operation = op.label()),
                (None, _) if app.git.commit.amend => t!("workspace-tip-amend").to_owned(),
                (None, Some(Head::Branch(b))) if app.commit_pushes() => {
                    t!("workspace-tip-commit-push-to", branch = b.as_str())
                }
                (None, Some(Head::Branch(b))) => t!("workspace-tip-commit-to", branch = b.as_str()),
                (None, _) => t!("workspace-tip-commit").to_owned(),
            };
            let key = match (cfg!(target_os = "macos"), app.commit_pushes()) {
                (true, true) => "⌥⌘↩",
                (true, false) => "⌘↩",
                (false, true) => "Ctrl+Alt+Enter",
                (false, false) => "Ctrl+Enter",
            };
            Some((
                parts.commit,
                format!("{name}{}{key}", winc_layout::TIP_KEY),
            ))
        }
        Hover::Commit(
            target @ (CommitTarget::OpenFile(_)
            | CommitTarget::OtherOpen(..)
            | CommitTarget::RevertFile(_)
            | CommitTarget::OtherRevert(..)
            | CommitTarget::DirRevert(_)
            | CommitTarget::OtherDirRevert(_)
            | CommitTarget::GroupRevert(_)
            | CommitTarget::OtherGroupRevert(..)),
        ) => {
            let rect = app.hits.commit.iter().find(|(_, t)| *t == target)?.0;
            let label = match target {
                CommitTarget::OpenFile(_) | CommitTarget::OtherOpen(..) => {
                    t!("workspace-tip-open-file")
                }
                CommitTarget::DirRevert(_) | CommitTarget::OtherDirRevert(_) => {
                    t!("git-commit-revert-folder")
                }
                CommitTarget::GroupRevert(_) | CommitTarget::OtherGroupRevert(..)
                    if app.git.commit.staging() =>
                {
                    t!("git-commit-revert-group")
                }
                CommitTarget::GroupRevert(_) | CommitTarget::OtherGroupRevert(..) => {
                    t!("git-commit-revert-all")
                }
                _ => t!("workspace-tip-revert-change"),
            };
            Some((rect, label.to_owned()))
        }
        Hover::Commit(
            target @ (CommitTarget::StageFile(..)
            | CommitTarget::GroupStage(_)
            | CommitTarget::DirStage(..)
            | CommitTarget::OtherStage(..)
            | CommitTarget::OtherGroupStage(..)
            | CommitTarget::OtherDirStage(..)),
        ) => {
            let rect = app.hits.commit.iter().find(|(_, t)| *t == target)?.0;
            let label = match target {
                CommitTarget::GroupStage(crate::app::CommitGroup::Staged)
                | CommitTarget::OtherGroupStage(_, false) => t!("git-commit-unstage-group"),
                CommitTarget::GroupStage(_) | CommitTarget::OtherGroupStage(_, true) => {
                    t!("git-commit-stage-group")
                }
                CommitTarget::StageFile(_, false)
                | CommitTarget::DirStage(_, false)
                | CommitTarget::OtherStage(_, _, false)
                | CommitTarget::OtherDirStage(_, false) => t!("menu-git-unstage"),
                _ => t!("menu-git-stage"),
            };
            Some((rect, label.to_owned()))
        }
        // 同步控件上没有文字，要做的事写在这里。
        Hover::Commit(target @ CommitTarget::Sync) => {
            let rect = app.hits.commit.iter().find(|(_, t)| *t == target)?.0;
            let current = app.git.branches.iter().find(|b| b.current);
            let upstream = current
                .and_then(|b| b.upstream.as_deref())
                .unwrap_or_default();
            let target = app.git.push_target.as_deref().unwrap_or(upstream);
            let label = match (app.git.branch.running.as_deref(), app.git_sync_state()) {
                (Some(task), _) => t!("workspace-status-branch-running", task = task),
                (None, SyncState::Publish) => {
                    match current.and_then(|b| app.publish_elsewhere(&b.name)) {
                        Some(target) => t!("git-tip-publish-to", target = target),
                        None => t!("git-tip-publish").to_owned(),
                    }
                }
                (None, SyncState::InSync) => t!("git-tip-in-sync", upstream = upstream),
                (None, SyncState::Push(count)) => {
                    t!("git-tip-push", count = count, target = target)
                }
                (None, SyncState::Pull(count)) => {
                    t!("git-tip-pull", count = count, upstream = upstream)
                }
                (None, SyncState::Both { ahead, behind }) if target == upstream => t!(
                    "git-tip-both",
                    ahead = ahead,
                    behind = behind,
                    upstream = upstream
                ),
                (None, SyncState::Both { ahead, behind }) => t!(
                    "git-tip-both-to",
                    ahead = ahead,
                    behind = behind,
                    upstream = upstream,
                    target = target
                ),
                (None, SyncState::NoRemote | SyncState::Hidden) => t!("git-tip-fetch").to_owned(),
            };
            Some((rect, label))
        }
        Hover::MarkdownToc(target @ crate::app::preview::markdown::TocTarget::Pin) => {
            let rect = app.hits.markdown_toc.iter().find(|(_, t)| *t == target)?.0;
            let label = match app.state.markdown_toc_pinned {
                true => t!("preview-markdown-toc-unpin"),
                false => t!("preview-markdown-toc-pin"),
            };
            Some((rect, label.to_owned()))
        }
        Hover::MarkdownToc(target @ crate::app::preview::markdown::TocTarget::Heading(i)) => {
            if !app.hits.markdown_toc_ellipsized.contains(&i) {
                return None;
            }
            let rect = app.hits.markdown_toc.iter().find(|(_, t)| *t == target)?.0;
            let title = app.preview.markdown.toc_titles.as_ref()?.titles.get(i)?;
            Some((rect, title.text.clone()))
        }
        Hover::Outline(target @ OutlineTarget::FoldAll) => {
            let rect = app.hits.outline.iter().find(|(_, t)| *t == target)?.0;
            let label = if app.outline_any_expanded() {
                t!("workspace-outline-tool-collapse-all")
            } else {
                t!("workspace-outline-tool-expand-all")
            };
            Some((rect, label.to_owned()))
        }
        Hover::Debug(target) => {
            let rect = app.hits.debug.iter().find(|(_, t)| *t == target)?.0;
            Some((rect, app.debug_tip(target)?))
        }
        Hover::Problem(index) => {
            let rect = app.hits.problems.iter().find(|(_, i)| *i == index)?.0;
            Some((rect, app.problem_tip(index)?))
        }
        // 工作树一组收起时各行不可见：其他工作树有更改时在标题上提示。
        Hover::Commit(target @ CommitTarget::Worktrees) if !app.git.commit.worktrees.open => {
            let rect = app.hits.commit.iter().find(|(_, t)| *t == target)?.0;
            let count = app.git_other_changes();
            (count > 0).then(|| (rect, t!("git-tip-other-worktrees", count = count)))
        }
        Hover::Commit(target @ CommitTarget::StashDropAll) => {
            let rect = app.hits.commit.iter().find(|(_, t)| *t == target)?.0;
            Some((rect, t!("git-stash-drop-all").to_owned()))
        }
        Hover::Commit(target @ CommitTarget::WorktreeNew) => {
            let rect = app.hits.commit.iter().find(|(_, t)| *t == target)?.0;
            Some((rect, t!("git-branch-picker-new-worktree").to_owned()))
        }
        Hover::Commit(CommitTarget::Location) => None,
        Hover::Commit(CommitTarget::CommitMenu) => Some((
            app.commit_parts().commit_menu,
            t!("workspace-tip-commit-menu").to_owned(),
        )),
        Hover::Combined(hit) => crate::view::diff::combined::tooltip(app, hit),
        Hover::Commit(target) => {
            let rect = app
                .commit_parts()
                .tools
                .iter()
                .find(|(_, t)| *t == target)?
                .0;
            if target == CommitTarget::Log {
                return Some((
                    rect,
                    with_key(t!("workspace-tip-git-log"), Some(Action::GitShowLog)),
                ));
            }
            if target == CommitTarget::Refresh {
                return Some((rect, t!("workspace-tip-git-refresh").to_owned()));
            }
            if target == CommitTarget::CollapseAll {
                let label = if app.commit_all_collapsed() {
                    t!("menu-commit-expand-all")
                } else {
                    t!("menu-commit-collapse-all")
                };
                return Some((rect, label.to_owned()));
            }
            Some((rect, t!("workspace-tip-more-actions").to_owned()))
        }
        Hover::Merge(target) => super::super::git::merge::tooltip(app, target),
        // 附属工作树或远程项目：工作树写明所属仓库和路径；远程项目写完整项目名与主机标记。
        Hover::ProjectName => {
            if let Some(main) = app.git.main_worktree()
                && let Some(root) = app.git.root.as_deref()
            {
                let name = crate::app::git::worktree::worktree_name(main);
                let path = winc_editor::display_path(root, None);
                let tip = t!("workspace-tip-worktree-of", name = name, path = path);
                return Some((app.hits.project, tip));
            }
            if let Some(ws) = app.editor.workspace.as_ref()
                && winc_backend::is_remote(&ws.root)
            {
                return Some((app.hits.project, ws.name.clone()));
            }
            None
        }
        Hover::RulerChange(hunk) => app.ruler_tip(hunk),
        Hover::Blame(line) => app.blame_tip(line),
        Hover::InlineBlame(line) => app.inline_blame_tip(line),
        Hover::PluginNote(key) => app.plugin_note_tip(key),
        Hover::LatexStatus => Some((app.hits.latex_status, app.latex_status_tip()?)),
        Hover::LatexProblem(line) => app.latex_problem_tip(line),
        Hover::Change(target) => {
            use crate::app::ChangeTarget;
            let rect = app.hits.changes.iter().find(|(_, t)| *t == target)?.0;
            let label = match target {
                ChangeTarget::Previous => with_key(
                    t!("workspace-tip-previous-change"),
                    Some(Action::PreviousDifference),
                ),
                ChangeTarget::Next => with_key(
                    t!("workspace-tip-next-change"),
                    Some(Action::NextDifference),
                ),
                ChangeTarget::Revert => with_key(
                    t!("workspace-tip-revert-change"),
                    Some(Action::GitRevertChange),
                ),
                ChangeTarget::ShowDiff => {
                    with_key(t!("workspace-tip-open-diff"), Some(Action::GitShowChanges))
                }
                ChangeTarget::Close => t!("workspace-tip-close-esc").to_owned(),
            };
            Some((rect, label))
        }
        Hover::Diff(target) => {
            // 「未提交的更改」中是鼠标下那一段的部件。
            let rect = match app.combined_hovered_hit(target) {
                Some(rect) => rect,
                None => app.hits.diff.iter().find(|(_, t)| *t == target)?.0,
            };
            let label = match target {
                DiffTarget::Previous => with_key(
                    t!("workspace-tip-previous-change"),
                    Some(Action::PreviousDifference),
                ),
                DiffTarget::Next => with_key(
                    t!("workspace-tip-next-change"),
                    Some(Action::NextDifference),
                ),
                DiffTarget::PreviousFile => with_key(
                    t!("workspace-tip-previous-file"),
                    Some(Action::PreviousDiffFile),
                ),
                DiffTarget::NextFile => {
                    with_key(t!("workspace-tip-next-file"), Some(Action::NextDiffFile))
                }
                DiffTarget::OpenFile => t!("workspace-tip-open-file").to_owned(),
                DiffTarget::ImageZoom => t!("git-image-diff-zoom").to_owned(),
                DiffTarget::Blame(side, line) => match app.combined_tab().and_then(|t| t.hovered) {
                    Some(i) if app.combined_active() => app.combined_blame_tip(i, side, line)?,
                    _ => app.diff_blame_tip(side, line)?,
                },
                DiffTarget::Layout if app.editor.diff_unified => {
                    t!("workspace-tip-diff-side-by-side").to_owned()
                }
                DiffTarget::Layout => t!("workspace-tip-diff-inline").to_owned(),
                DiffTarget::FilesToggle if app.log_files_open() => {
                    t!("git-log-diff-hide-files").to_owned()
                }
                DiffTarget::FilesToggle => t!("git-log-diff-show-files").to_owned(),
                DiffTarget::FilesLayout if app.diff_files_flat() => {
                    t!("workspace-tip-show-as-tree").to_owned()
                }
                DiffTarget::FilesLayout => t!("workspace-tip-show-as-list").to_owned(),
                DiffTarget::FilesFoldAll => {
                    crate::view::tooltip::fold_all_tip(&app.log_files_rows())
                }
                // 文件栏里截短或改过名的文件：完整路径；其余文件不提示。
                DiffTarget::File(i) => app.log_diff_file_tip(i)?,
                DiffTarget::CopyHunk(_, winc_editor::diff_view::LEFT) => {
                    with_key(t!("cmd-diff-copy-to-left"), Some(Action::DiffCopyToLeft))
                }
                DiffTarget::CopyHunk(..) => {
                    with_key(t!("cmd-diff-copy-to-right"), Some(Action::DiffCopyToRight))
                }
                DiffTarget::Revert(_) => with_key(
                    t!("workspace-tip-revert-to-left"),
                    Some(Action::GitRevertChange),
                ),
                DiffTarget::Include(_) => t!("workspace-tip-include-change").to_owned(),
                DiffTarget::IncludeLine(..) => t!("workspace-tip-include-line").to_owned(),
                DiffTarget::Combined => with_key(
                    t!("settings-git-combined-diff"),
                    Some(Action::GitToggleCombinedDiff),
                ),
                _ if app.editor.active()?.diff.as_deref()?.shows_folds() => {
                    t!("workspace-tip-expand-unchanged").to_owned()
                }
                _ => t!("workspace-tip-collapse-unchanged").to_owned(),
            };
            Some((rect, label))
        }
        // 标签提示显示完整名称和所在目录，便于确认被截短的文件名和历史差异的版本；
        // 关闭按钮显示快捷键。按住或拖动标签时不显示提示。
        Hover::Tab(index, close) => {
            if app.tabs.drag.is_some() {
                return None;
            }
            let hit = app.hits.tabs.iter().find(|h| h.index == index)?;
            let doc = app.editor.documents.get(index)?;
            if close && doc.is_pinned() {
                return Some((hit.close, t!("workspace-tip-unpin-tab").to_owned()));
            }
            if close {
                return Some((
                    hit.close,
                    with_key(t!("workspace-tip-close-tab"), Some(Action::CloseTab)),
                ));
            }
            let title = doc.name();
            let path = (doc.path.as_deref())
                .or_else(|| {
                    doc.diff
                        .as_deref()
                        .and_then(winc_editor::diff_view::DiffView::file_path)
                })
                .or_else(|| app.plugin_page_file(doc.id));
            let label = match path.and_then(std::path::Path::parent) {
                Some(dir) => format!("{title}\n{}", winc_editor::display_path(dir, None)),
                // 没有对应文件的标签（未命名文件、日志等）只在名称被截短时提示完整名称。
                None if hit.elided => title.into_owned(),
                None => return None,
            };
            Some((hit.tab, label))
        }
        Hover::TabNav(forward) => {
            let [back, fwd] = app.tabs.nav?;
            let (rect, action) = if forward {
                (fwd, Action::GoForward)
            } else {
                (back, Action::GoBack)
            };
            Some((rect, with_key(action.title(), Some(action))))
        }
        Hover::TabList => Some((app.tabs.list?, t!("workspace-tip-all-tabs").to_owned())),
        Hover::ViewTab(view) => {
            let rect = app.sidebar_tabs().find(|(_, v)| *v == view)?.0;
            let label = match (view, app.commit_count_text()) {
                (SidebarView::Commit, Some(count)) => {
                    let name = t!("workspace-tip-commit-changes", count = count);
                    with_key(&name, Some(Action::ShowCommit))
                }
                (SidebarView::Plugin(id), _) => app.plugin_view_title(id),
                _ => view.label(),
            };
            Some((rect, label))
        }
        Hover::Panel(PanelButton::Tool(tool)) => {
            let parts = app.panel_parts();
            let rect = parts.tools.iter().find(|(_, t)| *t == tool)?.0;
            let label = match tool {
                PanelTool::Refresh => t!("workspace-search-tool-refresh"),
                PanelTool::Clear => t!("workspace-search-tool-clear"),
                PanelTool::OpenInEditor => t!("workspace-search-tool-open-in-editor"),
                PanelTool::OpenDialog => {
                    let name = t!("workspace-search-tool-open-dialog");
                    return Some((rect, with_key(name, Some(Action::OpenSearchDialog))));
                }
                PanelTool::Layout if app.search_tree() => t!("workspace-tip-show-as-list"),
                PanelTool::Layout => t!("workspace-tip-show-as-tree"),
                PanelTool::CollapseAll if app.panels.global.all_collapsed() => {
                    t!("workspace-search-tool-expand-all")
                }
                PanelTool::CollapseAll => t!("workspace-search-tool-collapse-all"),
            };
            Some((rect, label.to_owned()))
        }
        Hover::Panel(
            button @ (PanelButton::Expand
            | PanelButton::History
            | PanelButton::Case
            | PanelButton::Word
            | PanelButton::Regex
            | PanelButton::ReplaceAll),
        ) => {
            // 提示文本沿用查找条上对应按钮的文本。
            let parts = app.panel_parts();
            let (rect, same) = match button {
                PanelButton::Expand => (parts.expand, SearchButton::Expand),
                PanelButton::History => (parts.history, SearchButton::History),
                PanelButton::Case => (parts.case_toggle, SearchButton::Case),
                PanelButton::Word => (parts.word_toggle, SearchButton::Word),
                PanelButton::Regex => (parts.regex_toggle, SearchButton::Regex),
                _ => (parts.replace_all, SearchButton::ReplaceAll),
            };
            Some((rect, same.label()))
        }
        Hover::Panel(PanelButton::Ignored) => Some((
            app.panel_parts().ignored_toggle,
            t!("workspace-search-include-ignored").to_owned(),
        )),
        Hover::Panel(PanelButton::Mask) => {
            let label = match app.panels.global.mask_off {
                true => t!("workspace-search-mask-apply"),
                false => t!("workspace-search-mask-pause"),
            };
            Some((app.panel_parts().mask_toggle, label.to_owned()))
        }
        Hover::Panel(PanelButton::OpenOnly) => Some((
            app.panel_parts().open_toggle,
            t!("workspace-search-open-only").to_owned(),
        )),
        Hover::Panel(PanelButton::Details) => {
            let label = if app.panels.global.details_open {
                t!("workspace-search-hide-filters")
            } else {
                t!("workspace-search-filter-files")
            };
            Some((app.panel_parts().details, label.to_owned()))
        }
        Hover::RowAction(index, action) => {
            let (replace, dismiss) = app.result_actions(index);
            let whole = matches!(
                app.panels.global.rows().get(index),
                Some(ResultRow::Dir(_) | ResultRow::File(_))
            );
            match action {
                RowAction::Replace => {
                    let label = if whole {
                        t!("workspace-search-row-replace-all")
                    } else {
                        t!("workspace-search-row-replace")
                    };
                    Some((replace?, label.to_owned()))
                }
                RowAction::Dismiss => {
                    Some((dismiss, t!("workspace-search-row-dismiss").to_owned()))
                }
            }
        }
        Hover::AgentDivider => (app.layout.agent_divider.w > 0.0)
            .then(|| (app.layout.agent_divider, t!("agent-tip-divider").to_owned())),
        _ => None,
    }
}
