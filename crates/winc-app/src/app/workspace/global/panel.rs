//! 【Winc 工作区】【全局搜索】布局与搜索输入。

use super::*;

impl App {
    /// 返回侧栏中顶栏以下的区域，搜索面板绘制在这里。
    pub(crate) fn panel_rect(&self) -> Rect {
        let s = self.layout.sidebar;
        let top = self.layout.sidebar_header.y.max(TOP_BAR_END);
        Rect::new(s.x, top, s.w, (s.bottom() - top).max(0.0))
    }

    /// 返回搜索面板各部分的布局。
    pub(crate) fn panel_parts(&self) -> PanelParts {
        let g = &self.panels.global;
        // 搜完了没有结果时不写统计行，结果列表里居中写「没有找到结果」（`draw_empty_state`）。
        let summary =
            (!g.query.text().is_empty() && !self.no_search_results()) || g.engine.error().is_some();
        let (replace, details) = (g.replace_share(), g.details_share());
        PanelParts::new(
            self.panel_rect(),
            replace,
            details,
            summary,
            g.field_heights(),
            self.editor.workspace.is_some(),
            self.hits.project_right,
        )
    }

    /// 记下查找、替换输入框折成的行数；变化时框高从当前高度过渡到新高度。
    pub(crate) fn set_search_field_lines(&mut self, lines: (usize, usize)) {
        if lines == self.panels.global.field_lines {
            return;
        }
        let settled = self.panels.global.settled_field_heights();
        let (from_q, from_r) = self.panels.global.field_heights();
        self.panels.global.field_lines = lines;
        // 行数变了、高度不变（超过最多行数之后）时不用过渡。
        if self.panels.global.settled_field_heights() == settled {
            return;
        }
        let clock = self.clock(crate::app::animation::TREE_ANIMATION);
        self.panels.global.field_motion = clock.map(|c| (from_q, from_r, c));
        self.clamp_results_scroll();
    }

    /// 在每帧绘制前检查替换行与「包含」「排除」两行的展开状态，变化时开始展开或收起的动画。
    ///
    /// 与 [`App::track_modules`] 相同，按上一帧的状态比较，切换开关的代码无需各自记录。
    pub(in crate::app) fn track_search_rows(&mut self) {
        let g = &self.panels.global;
        let changed = g.replace_fx.changed(g.replace_open) || g.details_fx.changed(g.details_open);
        let primed = std::mem::replace(&mut self.panels.global.fx_primed, true);
        let clock = if primed && changed {
            self.clock(TREE_ANIMATION)
        } else {
            None
        };
        let g = &mut self.panels.global;
        g.replace_fx.track(g.replace_open, clock);
        g.details_fx.track(g.details_open, clock);
    }

    /// 是否已搜索完成但没有任何结果，且没有出错。
    pub(crate) fn no_search_results(&self) -> bool {
        let g = &self.panels.global;
        !g.query.text().is_empty()
            && g.engine.total() == 0
            && !g.engine.is_running()
            && g.due.is_none()
            && g.engine.error().is_none()
    }

    /// 搜索控件是否正在显示：侧栏正在显示搜索视图。
    pub(crate) fn panel_shown(&self) -> bool {
        self.panels.sidebar.view == SidebarView::Search && self.layout.sidebar.right() > 0.0
    }

    /// 把侧栏切换到视图 `view`（文件树或搜索）。
    pub(in crate::app) fn set_sidebar_view(&mut self, view: SidebarView) {
        if self.panels.sidebar.view == view {
            return;
        }

        self.blur_sidebar_page();
        let from = std::mem::replace(&mut self.panels.sidebar.view, view);
        self.panels.sidebar.view_slide = self
            .clock(crate::app::animation::VIEW_SLIDE)
            .map(|clock| (from, clock));
        self.finish_name_input();
        self.relayout();

        // 切回文件树时，按设置定位从搜索中打开的当前文件，滚动文件树使其可见。
        if view == SidebarView::Files {
            self.clamp_tree_scroll();
            self.auto_reveal_active();
        }
        // 其他位置的状态和增删行数只在提交视图里看得见，看不见的时候没有读。
        if view == SidebarView::Commit {
            self.git_read_summaries();
            self.git_count_lines();
        }

        self.request_redraw();
    }

    /// 把侧栏切换到文件树，并把焦点交给文件树。
    pub(in crate::app) fn show_files(&mut self) {
        self.set_sidebar_view(SidebarView::Files);

        if !self.panels.sidebar.visible {
            self.set_sidebar(true);
        }

        self.set_focus(Focus::Tree);
        self.request_redraw();
    }

    /// 切换文件侧栏的显示与隐藏（`⌘1` / `Alt+1`、`⇧⌘E`）：侧栏已显示文件树时收起侧栏，
    /// 否则切换到文件树并聚焦。
    pub(in crate::app) fn toggle_files(&mut self) {
        if self.panels.sidebar.visible && self.panels.sidebar.view == SidebarView::Files {
            self.toggle_sidebar();
        } else {
            self.show_files();
            self.remember_session();
        }
    }

    /// 把侧栏切换到搜索面板，并把焦点放进查找输入框（`⇧⌘F` / `⇧⌘H`）。
    ///
    /// 焦点在编辑区、有合适的选区（没有选区时为光标所在的词）时，用它作为查找内容（见
    /// [`Self::files_search_seed`]）。`replace` 为 `true` 时同时展开替换行；此时如果已有查找内容，
    /// 焦点放进替换输入框。没有打开目录时只在打开的文件中搜索。
    pub(in crate::app) fn open_global_search(&mut self, replace: bool) {
        let seed = self.files_search_seed();
        self.show_global_search(replace, seed);
    }

    /// 同 [`Self::open_global_search`]，查找内容换成 `seed`；为 `None` 时沿用上一次的查询并全选。
    ///
    /// 点击侧栏的搜索按钮时不预填：只是切到这一页。
    pub(in crate::app) fn show_global_search(&mut self, replace: bool, seed: Option<String>) {
        self.set_sidebar_view(SidebarView::Search);
        self.sync_search_history_fields();
        let restored = if let Some((case, word, regex)) = self.panels.global.saved_options.take() {
            (
                self.panels.global.case_sensitive,
                self.panels.global.whole_word,
                self.panels.global.regex,
            ) = (case, word, regex);
            true
        } else {
            false
        };

        if !self.panels.sidebar.visible {
            self.set_sidebar(true);
        }

        if let Some(seed) = seed
            && seed != self.panels.global.query.text()
        {
            self.remember_query(SearchHistorySource::Panel);
            self.panels.global.query.set_text(&seed);
            self.global_changed(true);
        } else {
            self.panels.global.query.select_all();
            if restored && !self.panels.global.query.text().is_empty() {
                self.global_changed(true);
            }
        }

        if replace {
            self.panels.global.replace_open = true;
        }

        let focus = if replace && !self.panels.global.query.text().is_empty() {
            self.panels.global.replace.select_all();
            Focus::GlobalReplace
        } else {
            Focus::GlobalQuery
        };
        self.set_focus(focus);
        self.ime.field_preedit.clear();
        self.relayout();
        self.reset_blink();
        self.request_redraw();
    }

    /// 处理查找条件的变化：`now` 为 `true` 时立即搜索，否则等待 [`SEARCH_DELAY`] 之后再搜索。
    ///
    /// 查找内容删空时立即搜索：统计行随输入框清空而消失，结果列表须在同一帧清除，
    /// 避免延迟期间仍显示旧结果。
    pub(in crate::app) fn global_changed(&mut self, now: bool) {
        if now || self.panels.global.query.text().is_empty() {
            self.run_global_search();
        } else {
            self.panels.global.due = Some(Instant::now() + SEARCH_DELAY);
        }

        self.request_redraw();
    }

    /// 侧栏和对话框共用的后台搜索进展通知。
    pub(in crate::app::workspace) fn search_wake(&self) -> impl Fn() + Send + Sync + use<> {
        let proxy = self.link.proxy.clone();
        move || {
            if let Some(proxy) = &proxy {
                let _ = proxy.send_event(UserEvent::Searched);
            }
        }
    }

    /// 按输入框中的条件从头搜索整个目录，或只搜打开的文件（见 [`Self::searches_open_only`]）。
    pub(in crate::app) fn run_global_search(&mut self) {
        self.panels.global.due = None;
        let root = self.editor.root();
        let query = self.panels.global.current_query();
        let wake = self.search_wake();
        self.panels
            .global
            .engine
            .set_extra_folders(self.extra_folders());
        if self.searches_open_only() {
            let (files, untitled) = Self::open_search_documents(self.searchable_documents());
            self.panels
                .global
                .engine
                .start_in_open(root, &query, files, untitled, wake);
        } else if let Some(root) = root {
            let dirty = self.dirty_ropes();
            self.panels.global.engine.start(root, &query, dirty, wake);
        }
        self.panels.global.search_start = self.panels.global.engine.version();
        self.panels.global.scroll = 0.0;
        self.panels.global.selected = None;
        self.panels.global.rebuild_rows();
        self.request_redraw();
    }

    /// 文件或目录 `paths` 被改名、移动或删除（`deleted`）之后调用。
    ///
    /// 结果中仍记录着旧路径：点击会打开不存在的文件，替换也会作用到旧路径上。不涉及结果中的文件
    /// 时不处理，删除时只移除其中的结果，其余情况重新搜索一遍。
    pub(in crate::app) fn result_paths_changed(&mut self, paths: &[PathBuf], deleted: bool) {
        self.search_dialog.outdated |= self.search_dialog.engine.lists_under(paths);
        if !self.panels.global.engine.lists_under(paths) {
            return;
        }
        let selected = self.panels.global.selected_row();
        if deleted && self.panels.global.engine.remove_under(paths) {
            self.engine_results_changed(selected);
        } else {
            self.files_changed_under_results();
        }
    }

    /// 不能确定哪些文件有变化时调用，有结果时按当前条件重新搜索一遍。
    pub(in crate::app) fn files_changed_under_results(&mut self) {
        self.search_dialog.outdated = true;
        if self.panels.global.engine.query().is_some() {
            self.run_global_search();
        }
    }

    /// 处理后台搜索的进展：有新结果时重新生成结果行并重绘。
    ///
    /// 后台重新搜索一批文件后，选中的那一处可能已经不在结果中：改为选中原位置上的行，与替换、
    /// 移除结果之后相同（见 [`Self::after_results_changed`]）。
    pub(in crate::app) fn poll_global(&mut self) {
        let selected = self.panels.global.selected_row();
        if self.panels.global.engine.poll() {
            self.engine_results_changed(selected);
        }
    }

    /// 引擎中的结果变化后重新生成结果行。`selected` 是变化之前选中的行，它已不存在时改选同一位置
    /// 的行。
    pub(in crate::app) fn engine_results_changed(&mut self, selected: Option<usize>) {
        self.sync_result_rows();
        if let Some(index) = selected
            && self.panels.global.selected_row().is_none()
        {
            self.after_results_changed(index);
        }
        self.clamp_results_scroll();
        self.request_redraw();
    }

    /// 返回结果列表的最大滚动位置（逻辑像素）；末尾多留一行（`TREE_ROW`）空白。
    pub(in crate::app) fn results_max_scroll(&self) -> f32 {
        let rows = self.panels.global.rows().len() as f32;
        ((rows + 1.0) * TREE_ROW - self.panel_parts().results.h).max(0.0)
    }

    pub(super) fn clamp_results_scroll(&mut self) {
        self.panels.global.scroll = self
            .panels
            .global
            .scroll
            .clamp(0.0, self.results_max_scroll());
    }

    /// 返回窗口纵坐标 `y`（逻辑像素）处的结果行序号；没有对应的行时返回 `None`。
    pub(in crate::app) fn result_row_at(&self, y: f32) -> Option<usize> {
        let results = self.panel_parts().results;
        let index = ((y - results.y + self.panels.global.scroll) / TREE_ROW).floor();
        (index >= 0.0 && (index as usize) < self.panels.global.rows().len())
            .then_some(index as usize)
    }

    /// 返回第 `index` 个结果行的「替换」（替换行展开时才有）和「从结果中移除」按钮：写全名的
    /// 那一行在全名之后，其余在行的右端。
    pub(crate) fn result_actions(&self, index: usize) -> (Option<Rect>, Rect) {
        match self.panels.global.overflow {
            Some(overflow) if overflow.index == index => overflow.actions,
            _ => winc_layout::row_actions(
                self.result_row_rect(index),
                self.panels.global.replace_open,
            ),
        }
    }

    /// `y` 是否在写全名的结果行的高度内：该行覆盖在滚动条和分隔条之上。
    pub(crate) fn over_result_overflow_row(&self, y: f32) -> bool {
        self.panel_shown()
            && (self.panels.global.overflow)
                .map(|o| self.result_row_rect(o.index))
                .is_some_and(|row| (row.y..row.bottom()).contains(&y))
    }

    /// (`x`, `y`) 是否在写全名的结果行伸出侧栏的那一段内。
    pub(in crate::app) fn in_result_overflow(&self, x: f32, y: f32) -> bool {
        self.panel_shown()
            && (self.panels.global.overflow)
                .and_then(|o| o.spill)
                .is_some_and(|r| r.contains(x, y))
    }

    /// 返回第 `index` 个结果行在窗口中的矩形。
    pub(crate) fn result_row_rect(&self, index: usize) -> Rect {
        let results = self.panel_parts().results;
        let y = results.y + index as f32 * TREE_ROW - self.panels.global.scroll;
        Rect::new(results.x, y, results.w, TREE_ROW)
    }

    /// 滚动结果列表，使第 `index` 个结果行进入可见范围。
    pub(in crate::app) fn scroll_result_into_view(&mut self, index: usize) {
        let h = self.panel_parts().results.h;
        let y = index as f32 * TREE_ROW;
        let before = self.panels.global.scroll;
        self.panels.global.scroll = scroll_to_show(self.panels.global.scroll, y, y + TREE_ROW, h);
        self.clamp_results_scroll();
        self.glide_pane(ScrollTarget::Results, before);
    }

    pub(crate) fn panel_tool_enabled(&self, tool: PanelTool) -> bool {
        match tool {
            PanelTool::Refresh | PanelTool::Layout | PanelTool::More => true,
            PanelTool::OpenDialog => self.editor.workspace.is_some(),
            PanelTool::Clear | PanelTool::OpenInEditor | PanelTool::CollapseAll => {
                !self.panels.global.engine.results.is_empty()
            }
        }
    }

    pub(crate) fn panel_tool_label(&self, tool: PanelTool) -> &'static str {
        match tool {
            PanelTool::Refresh => t!("workspace-search-tool-refresh"),
            PanelTool::Clear => t!("workspace-search-tool-clear"),
            PanelTool::OpenInEditor => t!("workspace-search-tool-open-in-editor"),
            PanelTool::OpenDialog => t!("workspace-search-tool-open-dialog"),
            PanelTool::More => t!("workspace-tip-more-actions"),
            PanelTool::Layout if self.search_tree() => t!("workspace-tip-show-as-list"),
            PanelTool::Layout => t!("workspace-tip-show-as-tree"),
            PanelTool::CollapseAll if self.panels.global.all_collapsed() => {
                t!("workspace-search-tool-expand-all")
            }
            PanelTool::CollapseAll => t!("workspace-search-tool-collapse-all"),
        }
    }

    /// 处理搜索面板上按钮 `button` 的点击。
    pub(in crate::app) fn press_panel_button(&mut self, button: PanelButton) {
        let g = &mut self.panels.global;

        match button {
            PanelButton::OpenFolder => self.pick_search_folder(),
            // 没有打开目录时这些按钮不显示或置灰：只能搜打开的文件，也没有对话框的范围。
            PanelButton::Ignored
            | PanelButton::OpenOnly
            | PanelButton::Tool(PanelTool::OpenDialog)
                if self.editor.workspace.is_none() => {}
            PanelButton::Tool(PanelTool::More) => {
                use crate::app::input::context_menu::{MenuButton, MenuTarget, menu_below};
                if let Some((rect, _)) = self
                    .panel_parts()
                    .tools
                    .into_iter()
                    .find(|(_, tool)| *tool == PanelTool::More)
                {
                    self.open_button_menu(
                        MenuButton::SearchMore,
                        MenuTarget::SearchTools,
                        menu_below(rect),
                    );
                }
            }
            PanelButton::Tool(PanelTool::Refresh) => self.run_global_search(),
            PanelButton::Tool(PanelTool::Clear) => {
                g.engine.clear();
                g.query.remember();
                g.query.set_text("");
                g.rebuild_rows();
                g.selected = None;
                g.scroll = 0.0;
                g.due = None;
                self.set_focus(Focus::GlobalQuery);
            }
            PanelButton::Tool(PanelTool::OpenInEditor) => self.open_search_results_in_editor(),
            PanelButton::Tool(PanelTool::OpenDialog) => self.open_search_dialog_from_panel(),
            PanelButton::Tool(PanelTool::Layout) => self.toggle_search_tree(),
            PanelButton::Tool(PanelTool::CollapseAll) => self.toggle_all_results(),
            PanelButton::Expand => {
                g.replace_open = !g.replace_open;
                let focus = if g.replace_open {
                    Focus::GlobalReplace
                } else {
                    Focus::GlobalQuery
                };
                self.set_focus(focus);
            }
            PanelButton::History => self.open_search_history(SearchHistorySource::Panel),
            PanelButton::Case | PanelButton::Word | PanelButton::Regex => {
                match button {
                    PanelButton::Case => g.case_sensitive = !g.case_sensitive,
                    PanelButton::Word => g.whole_word = !g.whole_word,
                    PanelButton::Regex => g.regex = !g.regex,
                    _ => {}
                }
                g.saved_options = None;
                let (case, word, regex) = (g.case_sensitive, g.whole_word, g.regex);
                self.remember_search_options(case, word, regex);
                self.global_changed(true);
            }
            PanelButton::Ignored => {
                g.include_ignored = !g.include_ignored;
                self.global_changed(true);
            }
            PanelButton::OpenOnly => {
                g.open_only = !g.open_only;
                self.global_changed(true);
            }
            PanelButton::Mask => {
                g.mask_off = !g.mask_off;
                self.global_changed(true);
            }
            PanelButton::Details => {
                g.details_open = !g.details_open;

                if g.details_open {
                    self.set_focus(Focus::GlobalInclude);
                } else if matches!(self.focus, Focus::GlobalInclude | Focus::GlobalExclude) {
                    self.set_focus(Focus::GlobalQuery);
                }
            }
            PanelButton::ReplaceAll => self.ask_replace_all(),
        }

        self.clamp_results_scroll();
        self.reset_blink();
        self.request_redraw();
    }
}
