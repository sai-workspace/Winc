//! 鼠标移动：悬停、各类拖动，以及拖选文字时的边缘自动滚动。

mod selection;

use super::*;

use crate::app::PICKER_ROW;
use crate::app::scroll::{ScrollTarget, set_scroll_line};

impl App {
    /// 记录鼠标所在的 Markdown 预览代码块和图片。
    pub(in crate::app) fn track_code_hover(&mut self, x: f32, y: f32) {
        if matches!(self.pointer.drag, Drag::MarkdownTocDivider { .. }) {
            if self.preview.markdown.code_hover.take().is_some()
                | self.preview.markdown.image_hover.take().is_some()
            {
                self.request_redraw();
            }
            return;
        }
        let code = (self.hits.markdown_codes.iter()).position(|r| r.contains(x, y));
        if code != self.preview.markdown.code_hover {
            self.preview.markdown.code_hover = code;
            self.request_redraw();
        }
        let image = self.image_hovered(x, y).map(|i| i.rect);
        if image != self.preview.markdown.image_hover {
            self.preview.markdown.image_hover = image;
            self.request_redraw();
        }
    }

    /// 处理鼠标移动到窗口坐标 (`x`, `y`)（逻辑像素）：更新悬停、指针样式和进行中的拖动。
    pub(in crate::app) fn on_mouse_move(&mut self, x: f32, y: f32) {
        let moved = self.pointer.mouse != (x, y);
        if self.drag_color_picker(x, y) {
            self.pointer.mouse = (x, y);
            return;
        }
        let prev_hover = self.pointer.hover;
        self.follow_pointer(x, y);
        if moved {
            self.select_hovered_place();
            self.restart_blame_hover(prev_hover != self.pointer.hover);
        }
    }

    /// [`Self::on_mouse_move`] 中更新悬停、指针样式和拖动的部分。
    fn follow_pointer(&mut self, x: f32, y: f32) {
        if self.pointer.mouse != (x, y) {
            self.overlays.tooltip.lsp_dismissed = false;
        }
        let (old_x, old_y) = self.pointer.mouse;
        // 追溯卡片中的「查看提交」同样如此。
        if let Some(card) = self.hits.blame_card
            && card.open.contains(old_x, old_y) != card.open.contains(x, y)
        {
            self.request_redraw();
        }
        // 诊断卡片的复制按钮随指针进出卡片显示、隐藏；它和「快速修复」在指针进出时改变底色。
        if let Some(card) = self.hits.lsp_diagnostic_card {
            let on = |rect: Option<cpui_render::Rect>, x, y| {
                rect.is_some_and(|rect| rect.contains(x, y))
            };
            let part = |x, y| {
                let inside = card.zone.contains(x, y);
                (inside, on(card.copy, x, y), on(card.fix, x, y))
            };
            if part(old_x, old_y) != part(x, y) {
                self.request_redraw();
            }
        }
        // 完整引用弹窗的悬停行与复制按钮随指针变化重绘；指针位于弹窗内时不穿透到下方列表行。
        if let Some(popover) = &self.git.log.refs_popover
            && !self.covered_by_overlay(x, y)
        {
            let hit_at = |px, py| {
                popover
                    .hits
                    .iter()
                    .find(|(r, _)| r.contains(px, py))
                    .map(|(_, t)| *t)
            };
            let changed = hit_at(old_x, old_y) != hit_at(x, y);
            let inside = popover.rect.contains(x, y);
            if changed {
                self.request_redraw();
            }
            if inside {
                self.pointer.mouse = (x, y);
                self.set_hover(Hover::None);
                self.update_cursor_icon();
                return;
            }
        }
        self.pointer.mouse = (x, y);
        self.update_scrollbar_hover(x, y);
        self.track_pdf_tools(x, y);
        // 在语言提示卡片中拖动选择文字：悬停的目标不变，卡片保持显示。
        if self.lsp_tip_drag(x, y) {
            self.update_cursor_icon();
            return;
        }

        // 鼠标离开顶栏时解除关闭标签期间锁定的宽度，标签重新排布。
        if y >= TOP_BAR_END && self.tabs.width_lock.take().is_some() {
            self.request_redraw();
        }

        // 窗口内的提示框和菜单位于最上层，打开期间只有它们响应悬停。
        if self.alert_mouse_move(x, y) || self.popup_mouse_move(x, y) {
            return;
        }
        // 「未提交的更改」中在某一段的差异上：交给那一段（按着鼠标时交给按下的那一段）。
        if self.combined_takes_pointer(x, y) && self.combined_mouse_move(x, y) {
            return;
        }
        // 对话框和设置浮层覆盖整个窗口：下方的按钮和文件树不响应悬停，只判断浮层内的各部分。
        if self.overlays.project_icon_dialog.is_some() {
            self.set_hover(Hover::None);
            self.update_cursor_icon();
            self.request_redraw();
            return;
        }
        if self.overlays.plugin_input.is_some() {
            self.hover_plugin_input(x, y);
            if self.pointer.drag == Drag::Field
                && let Some(field) = self.focused_field()
            {
                let pos = field.view.position_at_point(x, y);
                field.set_caret(pos, true);
                self.request_redraw();
            }
            return;
        }
        if self.overlays.form_dialog.is_some() {
            if self.picker_chooses_form_base() {
                if let Drag::Scrollbar { bar, grab } = self.pointer.drag {
                    self.drag_list_scrollbar(bar, y, grab);
                }
                self.set_hover(self.hover_at(x, y));
                self.update_cursor_icon();
                if self.pointer.drag == Drag::Field
                    && let Some(field) = self.focused_field()
                {
                    let pos = field.view.position_at_point(x, y);
                    field.set_caret(pos, true);
                    self.request_redraw();
                }
            } else {
                self.hover_form_dialog(x, y);
            }
            return;
        }
        if self.settings.open {
            // 拖动滚动条时下方的设置项不高亮；滑块在拖动和悬停时加深颜色。
            let hover = match self.pointer.drag {
                Drag::Scrollbar {
                    bar: bar @ (Scrollbar::Settings | Scrollbar::SettingsNav),
                    grab,
                } => {
                    self.drag_settings_scrollbar(bar, y, grab);
                    Some(Hover::Scrollbar(bar))
                }
                Drag::Scrollbar {
                    bar: Scrollbar::AgentModal,
                    grab,
                } => {
                    self.drag_agent_modal_scrollbar(y, grab);
                    Some(Hover::Scrollbar(Scrollbar::AgentModal))
                }
                Drag::SettingsCard { grab } => {
                    self.drag_settings_card(x, y, grab);
                    Some(Hover::None)
                }
                _ => None,
            };
            if let Some(hover) = hover {
                self.set_settings_pointer(None, hover);
            } else {
                self.update_settings_pointer(x, y);
            }

            if self.pointer.drag == Drag::Field
                && let Some(field) = self.focused_field()
            {
                let pos = field.view.position_at_point(x, y);
                field.set_caret(pos, true);
                self.request_redraw();
            }
            return;
        }

        // 鼠标位于全屏查看的图上或正在拖动图时，被遮住的部件不响应悬停。
        if self.diagram_view_mouse_move(x, y) {
            return;
        }

        self.track_tree_segment();
        if self.panels.tree.drag.is_some() {
            self.drag_tree_item(x, y);
        }
        if self.git.commit.drag.is_some() {
            self.drag_commit_item(x, y);
        }
        if self.tabs.drag.is_some() {
            self.drag_tab((x, y));
        }
        self.drag_terminal_tab(self.terminal.strip.along((x, y)));

        // 终端链接先于悬停更新：悬停目标按鼠标下的链接决定。
        if self.terminal.pointed.is_some() || self.terminal_group_focused_at(x, y) {
            self.update_terminal_link();
        }
        let (hover, target) = self.hover_here_with_target(x, y);
        self.set_hover(hover);
        self.update_text_link();
        self.update_cursor_icon_with_target(target);

        self.end_stale_text_drag();
        if (x, y) != (old_x, old_y) {
            self.hover_canvas();
        }
        match self.pointer.drag {
            Drag::PageCanvas => self.canvas_drag(),
            Drag::SearchDialog { grab } => self.move_search_dialog(x, y, grab),
            Drag::SearchDialogEdge { edge, from, rect } => {
                self.resize_search_dialog((x, y), edge, (from, rect));
            }
            Drag::Picture { at } => self.drag_picture(x, y, at),
            Drag::TerminalSelect | Drag::TerminalMouse(_) => self.terminal_mouse_drag(x, y),
            Drag::None if self.terminal_group_focused_at(x, y) => self.terminal_mouse_hover(x, y),
            Drag::Select { by_word, origin } => self.drag_select(x, y, by_word, origin),
            Drag::SelectSwitch {
                origin,
                units,
                columns,
                pending,
            } => {
                if !pending.is_some_and(|at| self.within_drag_slop(at, x, y)) {
                    self.drag_select_switch(x, y, (origin, units), columns);
                }
            }
            Drag::SelectLine { line } => self.drag_select_line(x, y, line),
            Drag::Columns { anchor } => self.drag_columns(x, y, anchor),
            Drag::AltClick { origin, pos, shift } => {
                if !self.within_drag_slop(origin, x, y) {
                    if shift || Self::alt_drag_selects_columns() {
                        self.select_columns(origin, Some((x, y)));
                    } else if self.toggle_cursor(pos) {
                        let unit = crate::app::diff::SelectUnit::Char;
                        let origin = (pos, pos);
                        self.start_text_drag(Drag::AddSelect { unit, origin });
                        self.drag_add_selection(x, y, unit, origin);
                    } else {
                        self.end_pointer_drag();
                    }
                }
            }
            Drag::AddSelect { unit, origin } => {
                self.drag_add_selection(x, y, unit, origin);
            }
            Drag::MoveText { press, at, .. } => self.drag_text(x, y, press, at),
            Drag::DiffSelect { unit, origin, add } => {
                self.drag_diff_select(x, y, unit, origin, add);
            }
            Drag::DiffColumns { anchor } => self.drag_diff_columns(x, y, anchor),
            Drag::DiffColumnClick { origin, anchor } => {
                if !self.within_drag_slop(origin, x, y) {
                    self.pointer.drag = Drag::DiffColumns { anchor };
                    self.drag_diff_columns(x, y, anchor);
                }
            }
            Drag::DiffSelectRead { side, unit, origin } => {
                self.drag_diff_select_read(x, y, side, unit, origin);
            }
            Drag::MergeSelectSide { side, unit, origin } => {
                self.drag_merge_side(side, unit, origin, x, y);
            }
            Drag::Splitter {
                start_x,
                start_width,
            } => {
                // 宽度拖到最小宽度的一半以下时收起侧栏，拖回该阈值以上时重新打开。
                // 收起时宽度恢复为拖动前的值，之后用 `⌘B` 打开时仍为拖动前的宽度。
                // 1. 【Winc Agent】【工具栏宽度】右侧工具栏向左拖动时增加宽度
                let width = if self.agent_workspace_mode() {
                    start_width + start_x - x
                } else {
                    start_width + x - start_x
                };
                let min = self.min_panel_width();
                if width < min / 2.0 {
                    if self.panels.sidebar.visible {
                        self.panels.sidebar.width = start_width;
                        self.set_sidebar(false);
                        if self.focus_in_sidebar() {
                            self.set_focus(Focus::Editor);
                        }
                    }
                    return;
                }
                let max = (self.layout.window.w - 320.0).max(min);
                self.panels.sidebar.width = width.clamp(min, max);
                if self.agent_workspace_mode() {
                    self.remember_agent_tool_width();
                }
                if self.panels.sidebar.visible {
                    self.relayout();
                    self.request_redraw();
                } else {
                    self.set_sidebar(true);
                }
            }
            Drag::OutlineDivider { start, size } => self.drag_outline_divider(start, size, y),
            Drag::OpenEditorsDivider { start, size } => {
                self.drag_open_editors_divider(start, size, y);
            }
            Drag::SectionDivider { index, start, size } => {
                self.drag_section_divider(index, (start, size), y);
            }
            Drag::CommitDrawerDivider {
                drawer,
                start,
                size,
            } => self.drag_commit_drawer(drawer, start, size, y),
            Drag::AuxTab { tab, from, moving } => {
                // 拖出一小段距离后才算拖动，点击标签不受影响。
                let far = (x - from.0).abs().max((y - from.1).abs()) > 4.0;
                if !moving && far {
                    self.pointer.drag = Drag::AuxTab {
                        tab,
                        from,
                        moving: true,
                    };
                }
                self.request_redraw();
            }
            Drag::GitPanelDivider { start, size } => self.drag_git_panel(size - (y - start)),
            Drag::DebugSplitter(index) => self.drag_debug_splitter(index, x, y),
            Drag::TerminalDivider { dock, start, size } => {
                // 向上（面板在右侧时向左）拖动使面板变大；按排版允许的范围限制后再记录，
                // 使记录的尺寸等于绘制的尺寸。拖过编辑区最小尺寸的一半时吸附为最大化，往回拖
                // 又松开吸附，从最大的平常尺寸继续拖。
                let right = self.dock_right(dock);
                let wanted = if right {
                    size - (x - start)
                } else {
                    size - (y - start)
                };
                let keep = if right {
                    crate::app::terminal::EDITOR_MIN_WIDTH
                } else {
                    crate::app::terminal::EDITOR_MIN
                };
                // 按平常的大小量一次，量的时候不算正在进行的吸附过渡。
                let state = self.terminal.dock_mut(dock);
                let was = state.maximized;
                let grow = state.grow.take();
                state.maximized = false;
                if right {
                    self.terminal.width = wanted;
                } else {
                    self.terminal.height = wanted.max(crate::app::terminal::MIN_HEIGHT);
                }
                self.relayout();
                let drawn = if right {
                    self.terminal_dock_card(dock).w
                } else {
                    self.terminal_dock_card(dock).h
                };
                if right {
                    self.terminal.width = drawn;
                } else {
                    self.terminal.height = drawn;
                }
                // 吸附、松开吸附时和 ⌘⇧↩ 一样过渡；状态不变时继续原来的过渡。
                let snap = drawn > 0.0 && wanted - drawn > keep / 2.0;
                let state = self.terminal.dock_mut(dock);
                state.maximized = was;
                state.grow = grow;
                if snap && !was {
                    self.focus_maximized_dock(dock);
                }
                self.set_terminal_maximized(dock, snap);
                self.relayout();
                self.request_redraw();
            }
            Drag::PluginPanelDivider { start, size } => self.drag_plugin_panel(size - (x - start)),
            Drag::MarkdownTocDivider { start, size } => {
                self.drag_markdown_toc(size + (x - start));
            }
            Drag::PaneDivider { index } => self.drag_pane_divider(index, (x, y)),
            Drag::TerminalSplit { index } => self.drag_terminal_split(index, (x, y)),
            Drag::TerminalGroupSplit { index } => self.drag_terminal_group_split(index, (x, y)),
            Drag::TerminalListEdge { group, start, size } => {
                self.drag_terminal_list_edge(group, (start, size), x);
            }
            Drag::SplitDivider { start, first } => {
                // 比例按分栏前编辑区的总宽度（上下分栏为总高度）计算，排版时再限制在两边的最小
                // 尺寸之间。
                let (l, vertical) = (&self.layout, self.split_position().vertical());
                let (total, at) = if vertical {
                    (l.editor.h + l.split.h + 1.0, y)
                } else {
                    (l.editor.w + l.split.w + 1.0, x)
                };
                if total > 0.0 {
                    let first = first + (at - start);
                    self.preview.split_share = Some((first / total).clamp(0.0, 1.0));
                    self.relayout();
                    self.request_redraw();
                }
            }
            Drag::LogColumn {
                start_x,
                start_width,
            } => self.drag_log_author_edge(x, (start_x, start_width)),
            Drag::LogRefsColumn {
                start_x,
                start_width,
            } => self.drag_log_refs_edge(x, (start_x, start_width)),
            Drag::LogDivider {
                start_x,
                start_width,
            } => {
                // 向左拖动使详情变宽；按排版允许的范围限制后再保存，使保存的宽度等于绘制的宽度。
                self.git.log.details_w = Some(start_width - (x - start_x));
                self.git.log.details_w = Some(self.log_parts().details.w);
                self.request_redraw();
            }
            Drag::DiffFiles {
                start_x,
                start_width,
            } => self.drag_log_files_edge(x, (start_x, start_width)),
            Drag::DiffSplit {
                start_x,
                start_left,
            } => self.drag_diff_split(x, start_x, start_left),
            Drag::LogBranches {
                start_x,
                start_width,
            } => {
                // 按排版允许的范围限制后再保存，使保存的宽度等于绘制的宽度。
                self.git.log.branches_w = Some(start_width + (x - start_x));
                let drawn = self.log_parts().branches_w;
                self.git.log.branches_w = (drawn > 0.0).then_some(drawn);
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: bar @ (Scrollbar::Tree | Scrollbar::TreeHorizontal),
                grab,
            } => {
                let tree = self.layout.tree;

                if bar == Scrollbar::TreeHorizontal {
                    let max = self.tree_max_scroll_x();

                    if let Some(thumb) = hscrollbar_thumb(
                        tree,
                        self.panels.tree.scroll_x,
                        self.panels.tree.content_w,
                    ) {
                        self.panels.tree.scroll_x =
                            scroll_for_thumb(tree.x, tree.w, thumb.w, x, grab, max);
                    }
                } else {
                    let rows = self.editor.workspace.as_ref().map_or(0, |w| w.rows().len());
                    let content = (rows as f32 + 1.0) * TREE_ROW;

                    if let Some(thumb) = scrollbar_thumb(tree, self.panels.tree.scroll, content) {
                        self.panels.tree.scroll = scroll_for_thumb(
                            tree.y,
                            tree.h,
                            thumb.h,
                            y,
                            grab,
                            tree_max_scroll(tree, rows),
                        );
                    }
                }

                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: bar @ (Scrollbar::Picker | Scrollbar::SearchResults),
                grab,
            } => self.drag_list_scrollbar(bar, y, grab),
            Drag::Scrollbar {
                bar: Scrollbar::SearchPreview,
                grab,
            } => self.drag_search_preview_scrollbar(x, grab),
            Drag::Scrollbar {
                bar: Scrollbar::Panel,
                grab,
            } => {
                let results = self.panel_parts().results;
                let content = (self.panels.global.rows().len() as f32 + 1.0) * TREE_ROW;
                if let Some(thumb) = scrollbar_thumb(results, 0.0, content) {
                    self.panels.global.scroll = scroll_for_thumb(
                        results.y,
                        results.h,
                        thumb.h,
                        y,
                        grab,
                        self.results_max_scroll(),
                    );
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::Commit,
                grab,
            } => {
                let list = self.commit_parts().list;
                let max = self.commit_max_scroll();
                if self.commit_shown()
                    && let Some(thumb) = scrollbar_thumb(list, 0.0, max + list.h)
                {
                    self.git.commit.scroll =
                        scroll_for_thumb(list.y, list.h, thumb.h, y, grab, max);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::LogBranches,
                grab,
            } => {
                let list = self.log_parts().branches;
                let max = self.git.log.branches_max;
                if let Some(thumb) = scrollbar_thumb(list, 0.0, max + list.h) {
                    self.git.log.branches_scroll =
                        scroll_for_thumb(list.y, list.h, thumb.h, y, grab, max);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::GitPanel,
                grab,
            } => {
                let list = self.log_parts().list;
                let (_, content) = self.panel_log_extent();
                if let Some(thumb) = scrollbar_thumb(list, 0.0, content) {
                    let max = content - list.h;
                    let px = scroll_for_thumb(list.y, list.h, thumb.h, y, grab, max);
                    self.scroll_panel_log_to(px);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::CommitHistory,
                grab,
            } => {
                let max = self.history_max_scroll();
                if let Some(rows) = self.history_rows_area()
                    && let Some(thumb) = scrollbar_thumb(rows, 0.0, max + rows.h)
                {
                    let scroll = scroll_for_thumb(rows.y, rows.h, thumb.h, y, grab, max);
                    self.set_pane_scroll(ScrollTarget::CommitHistory, scroll);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::Outline,
                grab,
            } => {
                let list = self.outline_list();
                let max = self.outline_max_scroll();
                if let Some(thumb) = scrollbar_thumb(list, 0.0, max + list.h) {
                    self.panels.outline.scroll =
                        scroll_for_thumb(list.y, list.h, thumb.h, y, grab, max);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::OpenEditors,
                grab,
            } => {
                let list = self.open_editors_list();
                let max = self.open_editors_max_scroll();
                if let Some(thumb) = scrollbar_thumb(list, 0.0, max + list.h) {
                    self.panels.open_editors.scroll =
                        scroll_for_thumb(list.y, list.h, thumb.h, y, grab, max);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::Debug(pane),
                grab,
            } => {
                let list = self.debug_parts().list(pane);
                let (max, content) = (self.debug_max_scroll(pane), self.debug_content(pane));
                if let Some(thumb) = scrollbar_thumb(list, 0.0, content) {
                    let scroll = scroll_for_thumb(list.y, list.h, thumb.h, y, grab, max);
                    self.set_debug_scroll(pane, scroll);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::Problems,
                grab,
            } => {
                let list = self.problems_list();
                let max = self.problems_max_scroll();
                if let Some(thumb) = scrollbar_thumb(list, 0.0, max + list.h) {
                    self.lsp.panel.scroll = scroll_for_thumb(list.y, list.h, thumb.h, y, grab, max);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::Terminal,
                grab,
            } => self.drag_terminal_scrollbar(y, grab),
            Drag::Scrollbar {
                bar: bar @ Scrollbar::Page(_),
                grab,
            } => self.drag_page_bar(bar, y, grab),
            Drag::Scrollbar {
                bar: Scrollbar::Markdown,
                grab,
            } => {
                let area = self.preview.markdown.area;
                let content = self.preview.markdown.height;
                if let Some(thumb) = scrollbar_thumb(area, 0.0, content) {
                    let max = content - area.h;
                    let to = scroll_for_thumb(area.y, area.h, thumb.h, y, grab, max);
                    self.scroll_markdown_to(to);
                }
            }
            Drag::Scrollbar {
                bar: Scrollbar::MarkdownTable,
                grab,
            } => self.drag_markdown_table_scrollbar(x, grab),
            Drag::Scrollbar {
                bar: Scrollbar::MarkdownToc,
                grab,
            } => self.drag_toc_scrollbar(y, grab),
            Drag::Scrollbar {
                bar: bar @ (Scrollbar::Table | Scrollbar::TableHorizontal),
                grab,
            } => self.drag_table_scrollbar(bar == Scrollbar::TableHorizontal, (x, y), grab),
            Drag::Scrollbar {
                bar: Scrollbar::PdfStrip,
                grab,
            } => {
                let (strip, content) = (self.preview.pdf.strip, self.preview.pdf.strip_height);
                if let Some(thumb) = scrollbar_thumb(strip, 0.0, content) {
                    let max = (content - strip.h).max(0.0);
                    self.preview.pdf.strip_scroll =
                        scroll_for_thumb(strip.y, strip.h, thumb.h, y, grab, max);
                    self.request_redraw();
                }
            }
            Drag::Scrollbar {
                bar: Scrollbar::Pdf,
                grab,
            } => {
                let area = self.preview.pdf.area;
                if let Some(thumb) = scrollbar_thumb(area, 0.0, self.preview.pdf.height) {
                    let max = self.preview.pdf.max_scroll();
                    self.preview.pdf.scroll =
                        scroll_for_thumb(area.y, area.h, thumb.h, y, grab, max);
                    self.request_redraw();
                }
            }
            Drag::Scrollbar {
                bar: Scrollbar::Editor,
                grab,
            } => {
                let track = self.scroll_track();
                let max = self.max_scroll_line();

                if let Some(thumb) = scrollbar_thumb(track, 0.0, self.content_height())
                    && let Some(doc) = self.editor.active_mut()
                {
                    let at = scroll_for_thumb(track.y, track.h, thumb.h, y, grab, 1.0);
                    set_scroll_line(doc, f64::from(at) * max);
                }

                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: Scrollbar::EditorHorizontal,
                grab,
            } => {
                let track = self.text_hscroll_track();
                let content = self.text_content_w;
                if let Some(doc) = self.editor.active_mut()
                    && let Some(thumb) = hscrollbar_thumb(track, doc.scroll_x, content)
                {
                    let max = content - track.w;
                    doc.scroll_x = scroll_for_thumb(track.x, track.w, thumb.w, x, grab, max);
                }
                self.request_redraw();
            }
            Drag::Scrollbar {
                bar: bar @ (Scrollbar::DiffLeftHorizontal | Scrollbar::DiffRightHorizontal),
                grab,
            } => {
                let side = usize::from(bar == Scrollbar::DiffRightHorizontal);
                if let Some(bars) = self.diff_hscroll()
                    && let Some((track, thumb)) = bars.thumb(side, 0.0)
                    && let Some(doc) = self.editor.active_mut()
                {
                    doc.scroll_x = scroll_for_thumb(track.x, track.w, thumb.w, x, grab, bars.max);
                } else if let Some((track, scroll_x, max_x)) = self.merge_side_hscroll(side)
                    && let Some(thumb) = hscrollbar_thumb(track, scroll_x, track.w + max_x)
                    && let Some(panes) = self.git.merge.panes.as_mut()
                {
                    panes.scroll_x[side] =
                        scroll_for_thumb(track.x, track.w, thumb.w, x, grab, max_x);
                }
                self.request_redraw();
            }
            // 设置浮层打开时已在前面的分支处理，不会执行到此处。
            Drag::Scrollbar {
                bar: Scrollbar::Settings | Scrollbar::SettingsNav,
                ..
            } => {}
            Drag::Minimap { from, scroll } => self.drag_minimap(y, from, scroll),
            Drag::LogText => self.drag_log_text(x, y),
            Drag::Hex => self.drag_hex(x, y),
            Drag::MarkdownText => self.drag_markdown(x, y),
            Drag::MarkdownBlock => self.drag_markdown_block(x, y),
            Drag::ImageResize => self.drag_image_resize(x),
            Drag::PageSlider { doc, rect, high } => self.drag_page_slider(doc, rect, high, false),
            Drag::PageScrub { doc, rect } => self.scrub_page(doc, rect, x),
            Drag::PageText { doc, code } => {
                if (x, y) != (old_x, old_y) || self.pointer.drag_scrolled_at.is_some() {
                    self.drag_page_text(doc, code);
                }
            }
            Drag::TableCells => self.drag_table(x, y),
            Drag::Field => {
                if let Some(field) = self.focused_field() {
                    let pos = field.view.position_at_point(x, y);
                    field.set_caret(pos, true);
                }

                self.request_redraw();
            }
            // 设置卡片在上面设置浮层打开时的分支中拖动；浮层已关闭时不再处理。
            Drag::None | Drag::SettingsCard { .. } => {}
            Drag::AgentDivider {
                anchor,
                start_width,
            } => self.drag_agent_divider(x, anchor, start_width),
            Drag::AgentText => self.drag_agent_assistant_text(x, y),
            Drag::AgentImagePan { anchor, start_pan } => {
                self.drag_agent_image_pan(x, y, anchor, start_pan);
            }
            Drag::AgentModelOrder => self.drag_agent_model_order(y),
            Drag::Scrollbar {
                bar: Scrollbar::AgentTimeline,
                grab,
            } => self.drag_agent_timeline_scrollbar(y, grab),
            Drag::Scrollbar {
                bar: Scrollbar::AgentSidebar,
                grab,
            } => self.drag_agent_sidebar_scrollbar(y, grab),
            Drag::Scrollbar {
                bar: Scrollbar::AgentModal,
                grab,
            } => self.drag_agent_modal_scrollbar(y, grab),
            Drag::Scrollbar {
                bar: Scrollbar::AgentComposer,
                grab,
            } => self.drag_agent_composer_scrollbar(y, grab),
            Drag::Scrollbar {
                bar: Scrollbar::AgentHistoryEdit,
                grab,
            } => self.drag_agent_history_edit_scrollbar(y, grab),
        }
    }

    /// 更新指针下方的设置控件，以及其悬停提示和光标形状。
    pub(in crate::app) fn update_settings_pointer(&mut self, x: f32, y: f32) {
        if self.overlays.has_dialog() || self.modal_open() {
            return;
        }
        if let Some(direction) = self.resize_edge_at(x, y) {
            self.set_settings_pointer(None, Hover::ResizeEdge(direction));
            return;
        }
        // 独立设置窗口中，指针在自绘的窗口按钮上时悬停于按钮，不指向下方的设置控件。
        if self.is_settings_window()
            && let Some(control) = self.window_control_at(x, y)
        {
            self.set_settings_pointer(None, Hover::WindowControl(control));
            return;
        }
        let part = self.settings_part_at(x, y);
        let hover = match part {
            None if self.settings_agent_subpage().is_some()
                && self.settings_layout().body.contains(x, y) =>
            {
                self.hover_settings_agent_subpage(x, y)
            }
            None => self
                .settings_scrollbar_at(x, y)
                .map_or(Hover::None, |(bar, _)| Hover::Scrollbar(bar)),
            _ => Hover::None,
        };
        self.set_settings_pointer(part, hover);
    }

    fn set_settings_pointer(&mut self, part: Option<SettingsPart>, hover: Hover) {
        if part != self.settings.hover {
            self.settings.hover = part;
            self.request_redraw();
        }
        self.set_hover(hover);
        if let Hover::ResizeEdge(direction) = hover {
            self.set_cursor_icon(resize_cursor(direction));
        } else {
            self.set_settings_cursor(part);
        }
    }

    fn drag_list_scrollbar(&mut self, bar: Scrollbar, y: f32, grab: f32) {
        let Some((list, _, content)) = self.list_extent(bar) else {
            return;
        };
        let Some(thumb) = scrollbar_thumb(list, 0.0, content) else {
            return;
        };
        let scroll = scroll_for_thumb(list.y, list.h, thumb.h, y, grab, content - list.h);
        match bar {
            // 位置浮窗只显示完整的行（见 `step_places`）。
            Scrollbar::Picker if self.overlays.picker.places().is_some() => {
                self.overlays.picker.scroll = (scroll / PICKER_ROW).round() * PICKER_ROW;
            }
            Scrollbar::Picker => self.overlays.picker.scroll = scroll,
            _ => self.search_dialog.scroll = scroll,
        }
        self.request_redraw();
    }
}
