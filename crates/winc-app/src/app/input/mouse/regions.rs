//! 各区域的点击：全局搜索面板、设置浮层、快速打开、输入框、文件树、编辑区。

mod settings;

use super::*;
use crate::app::diff::SelectUnit;
use crate::app::editor::definition::PlacesKind;
use winc_layout::PanelButton;

impl App {
    /// 返回侧栏顶部切换按钮、搜索面板、大纲（含编辑区右侧的大纲）、调试面板和问题面板中的
    /// 悬停目标。不在这些位置时返回 `None`。
    pub(super) fn panel_hover_at(&self, x: f32, y: f32) -> Option<Hover> {
        let sidebar = self.layout.sidebar;
        if self.outline_tab_shown() && self.layout.outline.contains(x, y) {
            return Some(hit(&self.hits.outline, x, y).map_or(Hover::None, Hover::Outline));
        }
        if self.open_editors_tab_shown() && self.layout.open_editors.contains(x, y) {
            return Some(hit(&self.hits.open_editors, x, y).map_or(Hover::None, Hover::OpenEditor));
        }
        if self.debug_tab_shown() && self.debug_parts().body.contains(x, y) {
            return Some(hit(&self.hits.debug, x, y).map_or(Hover::None, Hover::Debug));
        }
        if self.problems_tab_shown() && self.problems_list().contains(x, y) {
            return Some(hit(&self.hits.problems, x, y).map_or(Hover::None, Hover::Problem));
        }

        let spilled = self.in_commit_overflow(x, y) || self.in_result_overflow(x, y);
        if sidebar.right() <= 0.0 || !(sidebar.contains(x, y) || spilled) {
            return None;
        }

        if let Some(view) = self.sidebar_tab_at(x, y) {
            return Some(Hover::ViewTab(view));
        }
        // 第二行的项目和分支，三个视图都一样。
        if self.hits.project.contains(x, y) {
            return Some(Hover::ProjectName);
        }

        // 文件视图顶部的「已打开的编辑器」：分隔条由 `Target::Splitter` 处理。
        if self.layout.open_editors.contains(x, y) {
            if self.panels.sidebar.visible && self.layout.splitter.contains(x, y) {
                return None;
            }
            return Some(hit(&self.hits.open_editors, x, y).map_or(Hover::None, Hover::OpenEditor));
        }

        // 文件视图底部的大纲：按绘制时记下的位置找；分隔条由 `Target::Splitter` 处理。
        if self.layout.outline.contains(x, y) {
            if self.panels.sidebar.visible && self.layout.splitter.contains(x, y) {
                return None;
            }
            return Some(hit(&self.hits.outline, x, y).map_or(Hover::None, Hover::Outline));
        }

        if let Some(index) = self.section_header_at(x, y) {
            return Some(Hover::Section(index));
        }

        // 提交视图：输入框之外按绘制时记下的位置找。
        if self.commit_shown() && y >= self.panel_rect().y {
            // 分隔条由 `Target::Splitter` 处理，写全名的那一行除外（见 `on_sidebar_splitter`）。
            if self.on_sidebar_splitter(x, y) {
                return None;
            }
            return Some(hit(&self.hits.commit, x, y).map_or(Hover::None, Hover::Commit));
        }

        // 面板只负责顶栏以下、分隔条以左的区域；侧栏开关和分隔条由后面的判断处理。写全名的结果行
        // 覆盖在滚动条和分隔条之上，伸出侧栏的那一段同样属于这一行。
        let panel = self.panel_rect();
        let over_overflow = self.over_result_overflow_row(y);
        let on_splitter = self.on_sidebar_splitter(x, y);
        let in_panel = panel.contains(x, y) || self.in_result_overflow(x, y);

        if !in_panel || on_splitter {
            return None;
        }
        if !self.panel_shown() {
            return None;
        }
        // 没有打开目录、查找内容为空时结果列表的位置上是「打开目录」按钮。
        if (self.hits.search_open_folder).is_some_and(|rect| rect.contains(x, y)) {
            return Some(Hover::Panel(PanelButton::OpenFolder));
        }

        let parts = self.panel_parts();
        let g = &self.panels.global;

        if let Some(button) = parts.button_at(x, y, g.replace_open) {
            return Some(Hover::Panel(button));
        }

        if parts.results.contains(x, y) || (over_overflow && self.in_result_overflow(x, y)) {
            let index = self.result_row_at(y)?;
            let (replace, dismiss) = self.result_actions(index);

            return Some(if dismiss.contains(x, y) {
                Hover::RowAction(index, RowAction::Dismiss)
            } else if replace.is_some_and(|r| r.contains(x, y)) {
                Hover::RowAction(index, RowAction::Replace)
            } else {
                Hover::Result(index)
            });
        }

        Some(Hover::None)
    }

    /// 是否已处理对快速打开面板的点击。
    ///
    /// 点在面板内交给面板处理；点在面板外则关闭面板，不会同时点到下方的内容。
    /// 面板没有打开时返回 `false`。
    pub(super) fn click_picker(&mut self, x: f32, y: f32) -> bool {
        if !self.overlays.picker.open {
            return false;
        }

        let rect = self.layout.picker;

        if !rect.contains(x, y) {
            self.close_picker();
            return true;
        }

        if let Some(&(_, part)) = self
            .hits
            .picker_parts
            .iter()
            .find(|(r, _)| r.contains(x, y))
        {
            self.set_focus(Focus::Picker);
            self.press_picker_part(part);
            return true;
        }

        let parts = crate::app::workspace::picker::picker_parts(self, rect);

        if parts.bar.contains(x, y) {
            self.set_focus(Focus::Picker);
            // 位置浮窗中只有书签列表提供可点击的筛选框。
            let picker = &self.overlays.picker;
            if picker.places().is_none_or(|p| {
                p.kind == PlacesKind::Bookmarks && picker.input.view.area.contains(x, y)
            }) {
                self.click_field(x, y);
            }
            return true;
        }

        self.set_focus(Focus::Picker);

        if let Some(index) = parts.row_at(y, self.overlays.picker.scroll)
            && index < self.overlays.picker.hits.len()
        {
            // 分组标题点击没有反应。
            if self.picker_row_selectable(index) {
                self.overlays.picker.selected = index;
                // 单击偏好不影响跳转历史，也不覆盖命令指定的侧边打开。
                let beside = self.places_open_beside_on_click();
                if let Some(places) = self.overlays.picker.places_mut() {
                    places.beside |= beside && places.kind != PlacesKind::JumpHistory;
                }
                self.picker_accept();
            }
        }

        true
    }

    /// (`x`, `y`) 是否在可以拖动的侧栏分隔条上。
    ///
    /// 写全名的那一行（文件树、改动列表、搜索结果）画在分隔条之上：在这一行的高度内按下作用于
    /// 这一行，与看到的一致；其他高度仍可拖动分隔条。鼠标从编辑区一侧移到分隔条上时没有行在写
    /// 全名，分隔条照常可以拖动。
    pub(super) fn on_sidebar_splitter(&self, x: f32, y: f32) -> bool {
        self.panels.sidebar.visible
            && self.layout.splitter.contains(x, y)
            && !self.over_tree_overflow_row(y)
            && !self.over_commit_overflow_row(y)
            && !self.over_result_overflow_row(y)
    }

    /// 按下大纲中的一处：标题行、箭头、符号行按绘制时记下的位置处理，列表的空白处把焦点交给
    /// 大纲。
    fn click_outline(&mut self, x: f32, y: f32) {
        if let Some(target) = hit(&self.hits.outline, x, y) {
            // 标题行：松开时（没有拖到辅助栏）才展开或收起，按住拖动可以移到辅助栏。
            if target == crate::app::OutlineTarget::Header {
                self.pointer.drag = Drag::AuxTab {
                    tab: crate::app::AuxTab::Outline,
                    from: (x, y),
                    moving: false,
                };
                return;
            }
            self.press_outline(target);
        } else if self.outline_list().contains(x, y) {
            self.set_focus(Focus::Outline);
        }
        self.request_redraw();
    }

    /// 是否已处理对侧栏顶部切换按钮、搜索面板、大纲（含编辑区右侧的大纲）、调试面板或问题
    /// 面板的点击。
    pub(super) fn click_panel(&mut self, x: f32, y: f32) -> bool {
        let sidebar = self.layout.sidebar;
        if self.outline_tab_shown() && self.layout.outline.contains(x, y) {
            self.click_outline(x, y);
            return true;
        }
        if self.open_editors_tab_shown() && self.layout.open_editors.contains(x, y) {
            if let Some(target) = hit(&self.hits.open_editors, x, y) {
                self.press_open_editors(target);
            }
            return true;
        }
        if self.debug_tab_shown() && self.debug_parts().body.contains(x, y) {
            self.press_debug(x, y);
            return true;
        }
        if self.problems_tab_shown() && self.problems_list().contains(x, y) {
            self.press_problem(x, y);
            return true;
        }

        let spilled = self.in_commit_overflow(x, y) || self.in_result_overflow(x, y);
        if sidebar.right() <= 0.0 || !(sidebar.contains(x, y) || spilled) {
            return false;
        }

        // 点击切换按钮：已在该页时也把焦点交给它（文件树或搜索输入框）。
        if let Some(view) = self.sidebar_tab_at(x, y) {
            match view {
                SidebarView::Files => self.show_files(),
                SidebarView::Search => self.show_global_search(false, None),
                SidebarView::Commit => self.show_commit(),
                SidebarView::Agent => self.show_agent_sidebar(),
                SidebarView::Plugin(id) => self.show_plugin_view(id),
            }

            return true;
        }
        if self.hits.project.contains(x, y) {
            self.open_project_menu();
            return true;
        }

        if self.layout.open_editors.contains(x, y) {
            if self.panels.sidebar.visible && self.layout.splitter.contains(x, y) {
                return false;
            }
            if let Some(target) = hit(&self.hits.open_editors, x, y) {
                if target == crate::app::OpenEditorTarget::Header {
                    self.pointer.drag = Drag::AuxTab {
                        tab: crate::app::AuxTab::OpenEditors,
                        from: (x, y),
                        moving: false,
                    };
                    return true;
                }
                self.press_open_editors(target);
            }
            return true;
        }

        if self.layout.outline.contains(x, y) {
            if self.panels.sidebar.visible && self.layout.splitter.contains(x, y) {
                return false;
            }
            self.click_outline(x, y);
            return true;
        }
        if let Some(index) = self.section_header_at(x, y) {
            self.toggle_section(index);
            return true;
        }

        if self.commit_shown() && y >= self.panel_rect().y {
            if self.on_sidebar_splitter(x, y) {
                return false;
            }
            if let Some(focus) = self.field_at(x, y) {
                self.set_focus(focus);
                self.click_field(x, y);
            } else if let Some(target) = hit(&self.hits.commit, x, y)
                && !self.begin_commit_drag(target)
            {
                self.press_commit(target);
            }
            self.request_redraw();
            return true;
        }

        if self.panels.sidebar.view == SidebarView::Agent && y >= self.panel_rect().y {
            if self.on_sidebar_splitter(x, y) {
                return false;
            }
            if let Some(hit) = self.hits.agent.hit_at(x, y) {
                self.handle_agent_hit_click(hit, x, y);
            } else if self.agent_field_at(x, y)
                == Some(Focus::Agent(crate::app::AgentFocus::SidebarFilter))
            {
                self.focus = Focus::Agent(crate::app::AgentFocus::SidebarFilter);
                self.click_field(x, y);
            } else {
                self.focus = Focus::Agent(crate::app::AgentFocus::Panel);
            }
            self.request_redraw();
            return true;
        }

        if self.panels.sidebar.view != SidebarView::Search || y < self.panel_rect().y {
            return false;
        }

        // 分隔条在侧栏右边缘，由后面的分支处理；写全名的结果行覆盖在分隔条之上。
        if self.on_sidebar_splitter(x, y) {
            return false;
        }

        match self.panel_hover_at(x, y) {
            Some(Hover::Panel(button)) => self.press_panel_button(button),
            Some(Hover::RowAction(index, action)) => self.press_row_action(index, action),
            Some(Hover::Result(index)) => {
                let double = self.click_count(x, y) == 2;
                self.click_result(index, double);
            }
            _ => {
                if let Some(focus) = self.field_at(x, y) {
                    self.set_focus(focus);
                    self.click_field(x, y);
                }
            }
        }

        self.request_redraw();
        true
    }

    /// 返回鼠标所在输入框对应的焦点；只考虑正在显示的输入框。
    pub(in crate::app) fn field_at(&self, x: f32, y: f32) -> Option<Focus> {
        if let Some(focus) = self.agent_field_at(x, y) {
            return Some(focus);
        }
        let visible = [
            (Focus::Search, self.bars.find.open, &self.bars.find.input),
            (
                Focus::Replace,
                self.bars.find.open && self.bars.find.replace_open,
                &self.bars.find.replace_input,
            ),
        ];
        let prompt = self
            .bars
            .goto_input
            .as_ref()
            .map(|f| (Focus::Prompt, true, f));
        let tab_rename = self.tabs.rename.as_ref().map(|(_, field)| {
            let shown = self.tabs.rename_rect.is_some_and(|r| r.contains(x, y));
            (Focus::TabRename, shown, field)
        });
        let rename = self.terminal.rename.as_ref().map(|(id, field)| {
            let shown = if let Some(document) = self.terminal.editor_document() {
                self.editor.active().is_some_and(|doc| doc.id == document)
                    && self.terminal.tab().is_some_and(|tab| tab.id == *id)
                    && self.hits.tabs.iter().any(|hit| {
                        self.editor
                            .documents
                            .get(hit.index)
                            .is_some_and(|doc| doc.id == document)
                            && hit.tab.contains(x, y)
                    })
            } else {
                use crate::app::terminal::HeaderHit;
                self.hits.terminal.iter().any(|(rect, hit)| {
                    rect.contains(x, y)
                        && match *hit {
                            HeaderHit::Tab(index) => {
                                self.terminal.tabs.get(index).is_some_and(|t| t.id == *id)
                            }
                            HeaderHit::TerminalPicker => {
                                self.terminal.tab().is_some_and(|t| t.id == *id)
                            }
                            _ => false,
                        }
                })
            };
            (Focus::TerminalRename, shown, field)
        });
        let terminal_find =
            (self.terminal.find.as_ref()).map(|f| (Focus::TerminalFind, true, &f.field));
        let tree_filter = (self.panels.tree.filter.as_ref())
            .map(|f| (Focus::TreeFilter, self.layout.tree_filter.w > 0.0, f));
        let shown = self.panel_shown();
        let g = &self.panels.global;
        let panel = [
            (Focus::GlobalQuery, shown, &g.query),
            (Focus::GlobalReplace, shown && g.replace_open, &g.replace),
            (Focus::GlobalInclude, shown && g.details_open, &g.include),
            (Focus::GlobalExclude, shown && g.details_open, &g.exclude),
            (
                Focus::CommitMessage,
                self.commit_shown() && self.commit_compose_shown(),
                &self.git.commit.message,
            ),
        ];

        visible
            .into_iter()
            .chain(prompt)
            .chain(tab_rename)
            .chain(rename)
            .chain(terminal_find)
            .chain(tree_filter)
            .chain(panel)
            .find(|(_, shown, f)| *shown && f.view.area.contains(x, y))
            .map(|(focus, ..)| focus)
    }

    /// 处理对当前输入框的点击：单击放置光标（按住 `Shift` 时扩展选区），双击选词，三击全选。
    pub(in crate::app) fn click_field(&mut self, x: f32, y: f32) {
        let count = self.click_count(x, y);
        let shift = self.pointer.modifiers.shift_key();

        let Some(field) = self.focused_field() else {
            return;
        };
        let pos = field.view.position_at_point(x, y);

        match count {
            2 => field.select_word_at(pos),
            3 => field.select_all(),
            _ => {
                field.set_caret(pos, shift);
                self.pointer.drag = Drag::Field;
            }
        }

        self.reset_blink();
    }

    /// 处理在文件树一行上的按下：先选中该行。
    ///
    /// 松开时没有拖动才算单击，拖动则表示移动选中的各项（见 `TreeDrag`）。
    ///
    /// `⌘` 单击把这一行加入或移出选区，`⇧` 单击选中从上次单击的行到这一行；这两种只改选区，
    /// 不打开文件、不拖动。按在已经多选的一行上时先保留选区，好拖动全部；松开时没有拖动才只选
    /// 这一行。
    pub(super) fn click_tree(&mut self, x: f32, y: f32) {
        self.set_focus(Focus::Tree);
        let (command, shift, alt) = (
            self.command_held(),
            self.pointer.modifiers.shift_key(),
            self.pointer.modifiers.alt_key(),
        );

        // 点在最后一行下面的空白处：不选中任何一项，此时新建的内容放在根目录；
        // 双击则在根目录新建文件。
        if self.tree_blank_at(y) {
            let count = self.click_count(x, y);
            if let Some(ws) = &mut self.editor.workspace {
                if command || shift {
                    return;
                }
                ws.select(None);
                if count == 2 {
                    self.start_new_entry(false);
                }
            }
            return;
        }

        let Some(index) = self.tree_row_at(y) else {
            return;
        };
        let count = self.click_count(x, y);
        let sticky = self.tree_sticky_at(y).map(|s| s.level);
        let segment = self.tree_segment_at(index, x);
        let Some(ws) = &mut self.editor.workspace else {
            return;
        };
        if command {
            ws.toggle_selected(index);
            return;
        }
        if shift {
            ws.select_range(index);
            return;
        }
        if alt
            && let Some(row) = ws.rows().get(index)
            && row.kind != winc_editor::EntryKind::Dir
        {
            let path = row.path.clone();
            ws.select(Some(index));
            self.open_path_beside(&path);
            return;
        }
        if !(ws.multi_selected() && ws.is_selected(index)) {
            ws.select_segment(index, segment.as_deref());
        }
        let mut drag = TreeDrag::new(ws, index, (x, y));
        drag.sticky = sticky;
        drag.keep = count == 2;
        self.panels.tree.drag = Some(drag);
    }

    /// 处理对编辑区窗口坐标 (`x`, `y`)（逻辑像素）处的点击：放置光标，双击选词，三击或点击行号栏
    /// 选中整行。
    ///
    /// `⌘` 单击转到定义，其他平台上为 `Ctrl` 单击。
    pub(super) fn click_editor(&mut self, x: f32, y: f32) {
        let l = self.layout;

        if self.click_diff(x, y) {
            return;
        }
        if self.click_merge_side(x, y) {
            return;
        }
        self.clear_merge_side_selection();
        if self.hex_active() {
            return self.hex_press(x, y);
        }
        if let Some(hit) = self.swatch_at(x, y) {
            self.open_color_picker(hit);
            return;
        }
        self.set_focus(Focus::Editor);
        self.ime.preedit.clear();

        // 差异、图片、表格这类不显示文本的标签：点击只拿焦点，表格底部的工作表标签例外，点它会换工
        // 作表。文档中的文本看不见，在它上面放光标、转到定义都没有意义，放了光标还会把视图滚到看不
        // 见的光标那里。
        if !self.active_shows_text() {
            self.click_table(x, y);
            return;
        }

        let Some(pos) = self.pos_at(x.max(l.text.x), y) else {
            return;
        };

        let count = self.click_count(x, y);

        // `⌘` 单击打开链接或转到定义，其他平台上为 `Ctrl` 单击。
        let jump = self.command_held();
        // 搜索结果标签页：结果行支持双击或 `⌘`/`Ctrl` 单击跳回原始行列，文件分组标题支持
        // `⌘`/`Ctrl` 单击打开文件（保留标题行双击选词）。
        if !l.gutter.contains(x, y) && (count == 2 || jump) {
            let on_row = self
                .editor
                .active()
                .map(|doc| ((y - l.text.y) / self.fonts.line_height) as f64 + doc.scroll_line)
                .is_some_and(|row| row >= 0.0 && (row.floor() as usize) < self.row_count());
            if on_row
                && let Some((path, line, col)) = self.search_result_target_at(pos)
                && (jump || line.is_some())
            {
                self.set_focus(Focus::Editor);
                self.ime.preedit.clear();
                self.open_search_result_target(&path, line, col);
                return;
            }
        }
        // 内联提示：`⌘` 单击转到提示所指的位置，双击把提示写进代码。
        if !l.gutter.contains(x, y) && self.click_lsp_inlay((x, y), jump, count) {
            return;
        }
        if jump && !l.gutter.contains(x, y) {
            let beside = self.pointer.modifiers.alt_key();
            self.select(pos, pos);
            // 链接先于名字：不在链接上时转到定义；按住 Alt/Option 时在旁边窗格打开定义。
            if !self.open_link_at_caret() {
                if beside {
                    self.go_to_definition_beside();
                } else {
                    self.go_to_definition();
                }
            }
            return;
        }

        // `⇧⌥` 单击框出列或添加选区，按下拖动框出一列。`⌥` 单击添加或移除一个光标，按住拖动则添加
        // 一个选区，IDEA 方案中改为框出一列。
        let (shift, alt) = (
            self.pointer.modifiers.shift_key(),
            self.pointer.modifiers.alt_key(),
        );
        if alt && !l.gutter.contains(x, y) {
            if count > 1 && !shift {
                self.add_selection_at(pos, SelectUnit::of(count));
            } else {
                self.start_text_drag(Drag::AltClick {
                    origin: (x, y),
                    pos,
                    shift,
                });
            }
            return;
        }

        // 在选中的文字上按下：可能要拖动这段文字，选区保留到开始拖动或松开时再定。
        if count == 1 && !shift && !l.gutter.contains(x, y) && self.press_on_selection(x, y) {
            self.start_text_drag(Drag::MoveText {
                press: (x, y),
                at: pos,
                moving: false,
            });
            return;
        }

        // 点在行号栏上选中整行。
        let count = if l.gutter.contains(x, y) { 3 } else { count };
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        doc.goal_cell = None;
        // 普通的点击回到单光标（`⇧` 单击扩展的也只是主选区）；点之前的选区可以用 `⌘U` 退回。
        doc.record_cursors();
        doc.collapse_selections();

        match count {
            2 => {
                let (a, b) = movement::word_at(doc.text(), pos);
                doc.selection = Selection::new(a, b);
                self.start_text_drag(Drag::Select {
                    by_word: true,
                    origin: (a, b),
                });
            }
            3 => {
                let (line, _) = doc.text().pos_to_line_col(pos);
                let span = doc.text().line_span(line);
                doc.selection = Selection::new(span.start, span.end);
                self.start_text_drag(Drag::SelectLine { line });
            }
            _ => {
                let anchor = if shift { doc.selection.anchor } else { pos };
                doc.selection = Selection::new(anchor, pos);
                let units = self.line_at_units(x.max(self.layout.text.x), y);
                match units.filter(|_| !shift) {
                    Some(units) => self.start_text_drag(Drag::SelectSwitch {
                        origin: pos,
                        units,
                        columns: false,
                        pending: None,
                    }),
                    None => self.start_text_drag(Drag::Select {
                        by_word: false,
                        origin: (anchor, anchor),
                    }),
                }
            }
        }
    }

    /// 列选择共用按下位置。拖动从按下处开始，单击从主光标或上次列选择的锚点开始。
    pub(super) fn select_columns(&mut self, (x, y): (f32, f32), drag_to: Option<(f32, f32)>) {
        self.set_focus(Focus::Editor);
        self.ime.preedit.clear();
        let Some(press) = self.line_at_units(x.max(self.layout.text.x), y) else {
            return;
        };
        let tab_width = self.editor.active_tab_width();
        let Some(doc) = self.editor.active_mut() else {
            return;
        };
        doc.record_cursors();
        if let Some((x, y)) = drag_to {
            self.start_text_drag(Drag::Columns { anchor: press });
            self.drag_columns(x, y, press);
        } else {
            let anchor = doc.column_anchor_units(tab_width);
            doc.select_columns_units(anchor, press, tab_width);
            self.cursors_changed();
        }
    }
}
