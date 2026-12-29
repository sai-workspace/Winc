//! 【鼠标】【左键点击】根据命中目标分发点击事件。

use super::*;
use crate::app::git::log::BranchRow;

impl App {
    /// 【鼠标】【左键点击】按逻辑坐标 `x`、`y` 处理 `target`，用上次按下的标签 `pressed_tab` 判断连击，无返回值。
    pub(super) fn dispatch_click(
        &mut self,
        target: Target,
        pressed_tab: Option<winc_editor::DocumentId>,
        x: f32,
        y: f32,
    ) {
        // 点击的目标由 `target_at` 决定（与悬停同一个顺序）；只有点击才有的规则写成前面的
        // 分支。
        match target {
            Target::Blocked
            | Target::Notice(_)
            | Target::LspFix
            | Target::LspCopy
            | Target::LspTip(_)
            | Target::BlameCard
            | Target::BlameOpen(_)
            | Target::None => {}
            Target::NoticeButton(id, crate::app::NoticeButton::Primary) => {
                self.run_notice_action(id)
            }
            Target::NoticeButton(id, crate::app::NoticeButton::Secondary) => {
                self.secondary_notice_action(id)
            }
            Target::NoticeButton(id, crate::app::NoticeButton::MoveOptions) => {
                self.fix_config_notice(id)
            }
            Target::NoticeClose(id) => self.close_notice(id),
            Target::Change(target) => self.press_change(target),
            Target::Merge(target) => self.press_merge(target),
            Target::Conflict(action) => self.resolve_conflict(action),
            Target::Picker => {
                self.click_picker(x, y);
            }
            Target::Scrollbar(
                bar @ (Scrollbar::Picker
                | Scrollbar::SearchResults
                | Scrollbar::SearchPreview
                | Scrollbar::AgentTimeline
                | Scrollbar::AgentSidebar
                | Scrollbar::AgentModal
                | Scrollbar::AgentComposer
                | Scrollbar::AgentHistoryEdit),
                grab,
            ) => {
                self.grab_scrollbar(bar, grab);
            }
            Target::SearchDialog(part) => self.press_search_dialog(part, x, y),
            Target::SearchDock(part) => self.press_docked_search(part, x, y),
            Target::Scrollbar(
                bar @ (Scrollbar::Panel
                | Scrollbar::Commit
                | Scrollbar::Outline
                | Scrollbar::OpenEditors
                | Scrollbar::CommitHistory
                | Scrollbar::GitPanel
                | Scrollbar::LogBranches
                | Scrollbar::Debug(_)
                | Scrollbar::Problems),
                grab,
            ) => {
                self.grab_scrollbar(bar, grab);
            }
            Target::Panel(_) => {
                self.click_panel(x, y);
            }
            Target::Prompt => {
                let focus = if self.field_at(x, y) == Some(Focus::TabRename) {
                    Focus::TabRename
                } else {
                    Focus::Prompt
                };
                self.set_focus(focus);
                self.click_field(x, y);
            }
            Target::TreeFilter => {
                self.set_focus(Focus::TreeFilter);
                self.click_field(x, y);
            }
            Target::Search => self.click_search(x, y),
            // 双击分隔条恢复默认宽度。
            Target::Splitter if self.click_count(x, y) == 2 => {
                self.panels.sidebar.width = DEFAULT_PANEL_WIDTH;
                self.remember_panel_width();
                self.relayout();
                self.request_redraw();
            }
            // 从看到的宽度开始拖：记下的宽度可能比这个窗口放得下的大，否则开头一段拖了没有反应。
            Target::Splitter => {
                let least = self.min_panel_width();
                let most = (self.layout.window.w - 320.0).max(least);
                self.pointer.drag = Drag::Splitter {
                    start_x: x,
                    start_width: self.panels.sidebar.width.clamp(least, most),
                };
            }
            Target::TreeTool(tool) => self.run_tree_tool(tool),
            Target::TreeMore => self.open_tree_tools_menu(),
            Target::ProjectName => self.open_project_menu(),
            Target::SidebarButton => self.toggle_sidebar(),
            Target::TabNav(forward) => self.navigate_history(forward),
            Target::NewTab => self.press_new_tab(),
            Target::TabList => self.open_tab_list_menu(),
            Target::PreviewProviders => self.preview_menu(),
            Target::Preview(mode) => self.choose_preview_mode(mode),
            Target::BarButton(id) => self.click_bar_button(id),
            Target::MarkdownLink(link) => self.open_markdown_link(link),
            Target::MarkdownToc(crate::app::preview::markdown::TocTarget::Divider)
                if self.click_count(x, y) == 2 =>
            {
                self.reset_markdown_toc_width();
            }
            Target::MarkdownToc(crate::app::preview::markdown::TocTarget::Divider) => {
                let size = self.preview.markdown.toc_list.card.w;
                self.pointer.drag = Drag::MarkdownTocDivider { start: x, size };
            }
            Target::MarkdownToc(target) => self.press_toc(target),
            Target::MarkdownText(_) => self.click_markdown(x, y),
            Target::MarkdownHandle(element) => self.press_markdown_handle(element, x, y),
            Target::MarkdownInsert(element, side) => {
                self.insert_markdown_block(element, side);
            }
            Target::ImageHandle => {
                if let Some(image) = self.image_handle_at(x, y) {
                    self.start_image_resize(image, x);
                }
            }
            Target::PdfThumb(to) => self.scroll_pdf_to(to),
            Target::GifToggle => self.toggle_gif(),
            Target::PdfTool(tool) => self.press_pdf_tool(tool),
            Target::LatexStatus => self.open_latex_problems(),
            Target::LatexProblem(line) => self.go_to_latex_problem_line(line),
            Target::LatexSource => {
                self.latex_source_at(x, y);
            }
            Target::Tab(index, true) => {
                self.pointer.close_pressed = self.editor.documents.get(index).map(|d| d.id);
            }
            Target::Tab(index, false) => {
                // 两次按下之间标签栏可能滚动、窗格可能展开，同一位置已是另一个标签：只有两次都按在
                // 同一个标签上才算双击。设置为双击关闭时关闭该标签，否则双击终端标签在松开时
                // 重命名，双击预览标签使其成为普通标签，拆分时双击其他标签，松开时切换是否展开前台
                // 窗格（见 `App::finish_press`）。按着修饰键的双击用于多选，不关闭、不重命名标签，
                // 也不切换展开。
                let doc = self.editor.documents.get(index);
                let id = doc.map(|d| d.id);
                let terminal = doc.is_some_and(|d| d.terminal);
                let double = self.click_count(x, y) == 2 && id.is_some() && pressed_tab == id;
                if double && self.close_tab_on_double_click() && self.pointer.modifiers.is_empty() {
                    self.close_tab(index);
                } else {
                    let preview = self.preview_index() == Some(index);
                    let was_active = self.editor.active == Some(index);
                    let rename_terminal = double && terminal && self.pointer.modifiers.is_empty();
                    let can_rename = !double
                        && self.config.rename_on_tab_click != Some(false)
                        && !preview
                        && was_active
                        && self.window.focused
                        && self.pointer.modifiers.is_empty()
                        && self
                            .editor
                            .documents
                            .get(index)
                            .is_some_and(App::can_rename_tab);
                    self.tabs.rename_pending = if rename_terminal || can_rename {
                        id
                    } else {
                        None
                    };
                    self.pointer.pressed_tab = id;
                    self.press_tab(index, (x, y));
                    if self.plugins.is_some() && self.editor.active == Some(index) {
                        self.page_interaction(id);
                    }
                    if double && preview {
                        self.keep_tab(index);
                    } else if double
                        && !terminal
                        && self.editor.panes.is_split()
                        && self.pointer.modifiers.is_empty()
                    {
                        let pane = self.editor.panes.focused;
                        self.pointer.expand_tab = id.map(|id| (pane, id));
                    }
                }
            }
            Target::RulerChange(hunk) => self.go_to_change(hunk),
            Target::Scrollbar(bar, grab) => self.grab_scrollbar(bar, grab),
            Target::Minimap => self.press_minimap(y),
            Target::Crumb(index) => self.open_crumb_menu(index),
            Target::StatusMessage => {}
            Target::Status(item) => self.open_status_menu(item),
            Target::TitleBar => self.click_title_bar(x, y),
            Target::WindowControl(control) => self.pointer.control_pressed = Some(control),
            Target::ResizeEdge(direction) => self.start_resize(direction),
            Target::Tree(_) => self.click_tree(x, y),
            Target::Placeholder(action) => self.run_placeholder_action(action),
            Target::PluginPage(index) => {
                self.click_page_button(index);
                self.report_page_focus();
            }
            Target::Suggest(row) => self.accept_suggest(row),
            Target::SelectionTool(tool) => self.run_selection_tool(tool),
            // 文件栏的右边缘：双击恢复默认宽度，否则开始拖动。
            Target::Diff(crate::app::DiffTarget::FilesEdge) => {
                if self.click_count(x, y) == 2 {
                    self.reset_log_files_width();
                } else {
                    self.pointer.drag = Drag::DiffFiles {
                        start_x: x,
                        start_width: self.log_files_width(),
                    };
                }
            }
            Target::Diff(crate::app::DiffTarget::Split) => self.press_diff_split(x, y),
            Target::Diff(target) => self.press_diff(target),
            Target::Combined(target) => self.press_combined(target),
            Target::CombinedBody => {}
            Target::Log(crate::app::git::log::LogTarget::AuthorEdge) => {
                let double = self.click_count(x, y) == 2;
                self.press_log_author_edge(x, double);
            }
            Target::Log(crate::app::git::log::LogTarget::RefsEdge) => {
                let double = self.click_count(x, y) == 2;
                self.press_log_refs_edge(x, double);
            }
            Target::Log(crate::app::git::log::LogTarget::Divider) => {
                // 双击回到默认宽度。
                if self.click_count(x, y) == 2 {
                    self.git.log.details_w = None;
                    self.request_redraw();
                } else {
                    self.pointer.drag = Drag::LogDivider {
                        start_x: x,
                        start_width: self.log_parts().details.w,
                    };
                }
            }
            Target::Log(crate::app::git::log::LogTarget::BranchesEdge) => {
                // 双击回到默认宽度。
                if self.click_count(x, y) == 2 {
                    self.git.log.branches_w = None;
                    self.request_redraw();
                } else {
                    self.pointer.drag = Drag::LogBranches {
                        start_x: x,
                        start_width: self.log_parts().branches_w,
                    };
                }
            }
            // 切换收藏后列表会重新排序，同一处可能换成别的分支行：连击只执行第一下，其后的按下
            // 算第三击，不签出也不误触指针下的分支。
            Target::Log(target @ crate::app::git::log::LogTarget::StarBranch(_)) => {
                if self.click_count(x, y) == 1 {
                    self.press_log(target);
                }
                if let Some(click) = &mut self.pointer.last_click {
                    click.count = 2;
                }
            }
            // 分支和标签单击筛选，分支双击签出。分组和目录每次按下都要切换折叠。
            Target::Log(target @ crate::app::git::log::LogTarget::BranchRow(i))
                if matches!(
                    self.log_branch_rows().get(i),
                    Some(BranchRow::Branch { .. } | BranchRow::Tag(_))
                ) =>
            {
                match self.click_count(x, y) {
                    1 => self.press_log(target),
                    2 => self.checkout_log_branch_row(i),
                    _ => {}
                }
            }
            Target::Log(target @ crate::app::git::log::LogTarget::RefBadge(row, idx)) => {
                match self.click_count(x, y) {
                    1 => self.press_log(target),
                    2 => self.checkout_log_ref(row, idx),
                    _ => {}
                }
            }
            Target::Log(target @ crate::app::git::log::LogTarget::CopyRef(idx)) => {
                match self.click_count(x, y) {
                    1 => self.press_log(target),
                    2 => self.checkout_selected_log_ref(idx),
                    _ => {}
                }
            }
            Target::Log(target) => {
                let count = self.click_count(x, y);
                self.press_log(target);
                // 双击一个提交时打开其改动的第一个文件，效果等同于按回车。
                if let (
                    2,
                    crate::app::git::log::LogTarget::Row(row)
                    | crate::app::git::log::LogTarget::Dot(row)
                    | crate::app::git::log::LogTarget::Avatar(row),
                ) = (count, target)
                {
                    self.open_log_row_first_file(row);
                }
            }
            // 按住 `⌘`/`Ctrl` 或 `⌥` 点击最近的目录时临时在新窗口中打开，不修改默认打开方式。
            Target::Start(crate::app::StartAction::Recent(i)) if self.new_window_held() => {
                self.open_recent_in_new_window(i);
            }
            Target::Start(action) => self.run_start_action(action),
            Target::Sticky(row) => self.click_sticky(row, x),
            Target::Folded(line) => self.click_folded(line),
            Target::HttpRun(line) => {
                self.send_http_request(Some(line));
            }
            Target::PluginNote(key) => {
                if self.plugin_note_clicked(key) {
                    return;
                }
                // 图标没有自己的操作时，点击与没有图标时相同。
                match self.breakpoint_slot_at(x, y) {
                    Some(line) => self.toggle_breakpoint(Some(line)),
                    None => self.click_editor(x, y),
                }
            }
            Target::LongLine(line) => {
                self.set_focus(Focus::Editor);
                self.show_whole_line(line);
            }
            Target::Blame(line) => self.click_blame(line),
            Target::Breakpoint(line) => self.toggle_breakpoint(Some(line)),
            // 行尾标注只在按住主修饰键时查看提交，普通点击与点行尾空白相同。
            Target::InlineBlame(line) if self.command_held() => self.click_blame(line),
            Target::ChangeMark(_) => {
                self.click_change_mark(x, y);
            }
            // 行号栏：点折叠箭头折叠或展开，点行号选中整行（由编辑区处理）。
            Target::Gutter => match self.fold_at(x, y) {
                Some(line) => self.click_fold(line),
                None => self.click_editor(x, y),
            },
            Target::LogText => {
                // 详情里没按在可点击的条目上：选字（双击选一整行），按在空白处清掉选中。
                let count = self.click_count(x, y);
                if self.press_log_text(x, y, count) {
                    self.pointer.drag = Drag::LogText;
                }
            }
            Target::Editor | Target::InlineBlame(_) => self.click_editor(x, y),
            Target::Picture => self.click_picture(x, y),
            Target::Table => {
                self.set_focus(Focus::Editor);
                self.preview.table_layout.focused = true;
                self.click_table(x, y);
            }
            Target::Terminal => {
                if self.terminal_view().contains(x, y) {
                    self.terminal_mouse_down(x, y, MouseButton::Left);
                } else {
                    self.set_focus(Focus::Terminal);
                    self.reset_blink();
                    self.request_redraw();
                }
            }
            Target::TerminalBlock(_) => self.terminal_mouse_down(x, y, MouseButton::Left),
            Target::TerminalHeader(_) if self.field_at(x, y) == Some(Focus::TerminalRename) => {
                self.set_focus(Focus::TerminalRename);
                self.click_field(x, y);
                self.request_redraw();
            }
            Target::TerminalHeader(_) if self.field_at(x, y) == Some(Focus::TerminalFind) => {
                self.set_focus(Focus::TerminalFind);
                self.click_field(x, y);
                self.request_redraw();
            }
            Target::TerminalHeader(crate::app::terminal::HeaderHit::Find(part)) => {
                self.press_terminal_find(part);
            }
            // 运行配置的按钮不移动焦点，不打断正在进行的编辑。
            Target::TerminalHeader(crate::app::terminal::HeaderHit::Run(button)) => {
                self.press_run_button(button);
            }
            Target::TerminalHeader(hit) => {
                use crate::app::terminal::HeaderHit;
                let terminal_focus = !matches!(
                    hit,
                    HeaderHit::AuxTab(_)
                        | HeaderHit::AuxClose(_)
                        | HeaderHit::OutlineFold
                        | HeaderHit::SearchDialog
                        | HeaderHit::More
                        | HeaderHit::Maximize
                        | HeaderHit::Hide
                );
                if matches!(
                    hit,
                    HeaderHit::Tab(_)
                        | HeaderHit::New
                        | HeaderHit::TerminalTab
                        | HeaderHit::TerminalPicker
                ) && self.aux_tab_group(self.terminal.group_at)
                {
                    let aux_shown = self.aux_tab_shown_in_group(self.terminal.group_at);
                    self.hide_aux_tab(self.terminal.group_dock(self.terminal.group_at));
                    // 窄栏竖向模式下正处于辅助页时，点击下拉胶囊先切回终端，再点一次才展开列表。
                    if hit == HeaderHit::TerminalPicker && aux_shown {
                        self.set_focus(Focus::Terminal);
                        self.relayout();
                        self.request_redraw();
                        return;
                    }
                }
                if terminal_focus {
                    self.set_focus(Focus::Terminal);
                }
                match hit {
                    HeaderHit::AuxTab(tab) => {
                        self.show_aux_tab(tab);
                        self.pointer.drag = Drag::AuxTab {
                            tab,
                            from: (x, y),
                            moving: false,
                        };
                    }
                    HeaderHit::AuxClose(tab) => self.close_aux_tab(tab),
                    HeaderHit::OutlineFold => self.fold_all_outline(),
                    HeaderHit::SearchDialog => self.open_search_dialog_with(None),
                    HeaderHit::TerminalTab => {
                        self.ensure_open_terminal_tab();
                        self.relayout();
                        self.request_redraw();
                    }
                    HeaderHit::TerminalPicker => self.open_terminal_picker_menu(),
                    // 双击标签重命名。
                    HeaderHit::Tab(i) if self.click_count(x, y) == 2 => {
                        self.activate_terminal_tab(i);
                        self.open_terminal_rename(i);
                    }
                    HeaderHit::Tab(i) => {
                        let at = self.terminal.strip.along((x, y));
                        self.press_terminal_tab(i, at);
                    }
                    HeaderHit::Close(i) => self.close_terminal_tab_shown(i),
                    // 双击列表里拆分出的终端：换到前台并重命名它。
                    HeaderHit::Pane(i, at) if self.click_count(x, y) == 2 => {
                        self.select_terminal_pane(i, at);
                        self.open_terminal_rename(i);
                    }
                    HeaderHit::Pane(i, at) => self.select_terminal_pane(i, at),
                    HeaderHit::ClosePane(i, at) => self.close_terminal_pane_at(i, at),
                    HeaderHit::New => self.new_terminal_tab(),
                    HeaderHit::Restart => self.request_terminal_restart(),
                    HeaderHit::More => self.open_terminal_more_menu(),
                    HeaderHit::Maximize => {
                        let dock = self.terminal.group_dock(self.terminal.group_at);
                        self.toggle_terminal_maximized_dock(dock);
                    }
                    HeaderHit::Split => self.split_terminal(None),
                    HeaderHit::Hide => self.collapse_terminal_dock(),
                    HeaderHit::Panel => self.move_terminal_to_panel(),
                    HeaderHit::Run(_) | HeaderHit::Find(_) => {}
                }
            }
            Target::TerminalGroupSplit(index) if self.click_count(x, y) >= 2 => {
                self.reset_terminal_group_split(index);
            }
            Target::TerminalGroupSplit(index) => {
                self.pointer.drag = Drag::TerminalGroupSplit { index };
            }
            // 双击竖向终端列表的左边缘恢复默认宽度，单击按住开始拖动。
            Target::TerminalListEdge(_) if self.click_count(x, y) >= 2 => {
                self.reset_terminal_list_width();
            }
            Target::TerminalListEdge(group) => self.press_terminal_list_edge(group, x),
            Target::TerminalSplit(index) if self.click_count(x, y) >= 2 => {
                self.reset_terminal_split(index);
            }
            Target::TerminalSplit(index) => {
                self.pointer.drag = Drag::TerminalSplit { index };
            }
            Target::PaneDivider(index) if self.click_count(x, y) >= 2 => {
                self.reset_pane_divider(index);
            }
            Target::PaneDivider(index) => {
                self.pointer.drag = Drag::PaneDivider { index };
            }
            // 双击分隔线恢复为两边各占一半，单击按住开始拖动。
            Target::SplitDivider if self.click_count(x, y) >= 2 => {
                self.preview.split_share = None;
                self.relayout();
                self.request_redraw();
            }
            Target::SplitDivider => {
                let position = self.split_position();
                let (l, vertical) = (&self.layout, position.vertical());
                let first = if position.preview_first() {
                    l.split
                } else {
                    l.editor
                };
                self.pointer.drag = Drag::SplitDivider {
                    start: if vertical { y } else { x },
                    first: if vertical { first.h } else { first.w },
                };
            }
            Target::OutlineDivider => {
                let (start, size) = self.outline_drag_start(y);
                self.pointer.drag = Drag::OutlineDivider { start, size };
            }
            Target::OpenEditorsDivider if self.click_count(x, y) == 2 => {
                self.reset_open_editors_height();
            }
            Target::OpenEditorsDivider => {
                let (start, size) = self.open_editors_drag_start(y);
                self.pointer.drag = Drag::OpenEditorsDivider { start, size };
            }
            Target::SectionDivider(index) => {
                let size = (self.panels.sections.placed.get(index)).map_or(0.0, |s| s.body().h);
                self.pointer.drag = Drag::SectionDivider {
                    index,
                    start: y,
                    size,
                };
            }
            Target::CommitDrawerDivider(drawer) if self.click_count(x, y) == 2 => {
                self.reset_commit_drawer_height(drawer);
            }
            Target::CommitDrawerDivider(drawer) => {
                let parts = self.commit_parts();
                let area = match drawer {
                    crate::app::CommitDrawer::History => parts.history,
                    crate::app::CommitDrawer::Worktrees => parts.worktrees,
                    crate::app::CommitDrawer::Stashes => parts.stashes,
                };
                if let Some(area) = area {
                    self.pointer.drag = Drag::CommitDrawerDivider {
                        drawer,
                        start: y,
                        size: area.h,
                    };
                }
            }
            Target::GitPanel(PanelHit::Divider) if self.click_count(x, y) == 2 => {
                self.reset_git_panel_height();
            }
            Target::GitPanel(PanelHit::Divider) => {
                let size = self.layout.git_panel.h;
                self.pointer.drag = Drag::GitPanelDivider { start: y, size };
            }
            Target::GitPanel(hit) => self.press_git_panel(hit),
            Target::PluginPanelDivider => {
                let size = self.layout.plugin_panel.w;
                self.pointer.drag = Drag::PluginPanelDivider { start: x, size };
            }
            Target::Agent(target) => self.press_agent_target(target, x, y),
            Target::TerminalDivider(dock) => {
                // 最大化、还原途中按下时停在终点，从当前大小开始拖。
                self.terminal.dock_mut(dock).grow = None;
                let l = self.terminal_dock_card(dock);
                let (start, size) = if self.dock_right(dock) {
                    (x, l.w)
                } else {
                    (y, l.h)
                };
                self.pointer.drag = Drag::TerminalDivider { dock, start, size };
                self.terminal_dragging(true);
            }
        }
    }
}
