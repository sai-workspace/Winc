//! 【鼠标】【命中测试】识别窗口控件、面板与触摸拖动区域。

use super::*;

impl App {
    /// 把顶栏当前的命中测试区域同步给窗口过程。
    ///
    /// 窗口过程只读取同步后的副本，不借用 [`App`]；系统拖动窗口的模态循环期间重入窗口过程时，
    /// 不会与应用状态的借用冲突。
    #[cfg(windows)]
    pub(crate) fn sync_window_input(&self) {
        if let Some(input) = &self.input.touch.window_input {
            input.update(self.window_hit_test());
        }
    }

    /// 返回提供给系统命中测试的顶栏区域划分。
    ///
    /// 系统在落指时即按命中测试的结果决定是否接管窗口拖动，因此该划分必须在落指前同步；
    /// 独立设置窗口只交给系统处理边框，标题栏的搜索框、按钮和拖动仍由设置页处理。
    #[cfg(windows)]
    pub(in crate::app) fn window_hit_test(&self) -> crate::windows::WindowHitTest {
        if self.touch_intercepted() || self.input.touch.active() {
            return Default::default();
        }
        // 窗口过程只除以系统 DPI；布局区域需先乘应用缩放，与其输入坐标保持一致。
        let zoom = self.zoom();
        let resize_border = self.resize_border() * zoom;
        if self.settings.open {
            return crate::windows::WindowHitTest {
                resize_border,
                ..Default::default()
            };
        }
        let new_file_area = (self.config.new_file_on_double_click == Some(true))
            .then_some(self.layout.tabs)
            .filter(|r| r.w > 0.0 && r.h > 0.0)
            .map(|r| cpui_render::Rect::new(r.x * zoom, r.y * zoom, r.w * zoom, r.h * zoom));
        crate::windows::WindowHitTest {
            caption_height: TOP_BAR_END * zoom,
            resize_border,
            control_gap: TAB_GAP * zoom,
            client: self
                .caption_controls()
                .into_iter()
                .map(|r| cpui_render::Rect::new(r.x * zoom, r.y * zoom, r.w * zoom, r.h * zoom))
                .collect(),
            new_file_area,
        }
    }

    /// 是否位于顶栏的空白处：点 (`x`, `y`)（逻辑像素）在顶栏范围内，且不属于任何控件。
    pub(in crate::app) fn over_title_bar(&self, x: f32, y: f32) -> bool {
        matches!(self.target_at(x, y), Target::TitleBar)
    }

    /// 是否在双击顶栏空白处横坐标 `x`（逻辑像素）的位置时切换窗口的最大化。
    ///
    /// 位于某个控件所在的列时不切换，见 [`in_control_column`](winc_layout::in_control_column)；
    /// 相邻控件的间距不超过 `TAB_GAP`，按该宽度把间隙并入两侧的列。
    pub(in crate::app) fn title_bar_double_click_zooms(&self, x: f32) -> bool {
        !winc_layout::in_control_column(&self.caption_controls(), TAB_GAP, x)
    }

    /// 返回 Git 面板及其上沿的间距中 (`x`, `y`) 处的目标：上沿、标题行的按钮和标签、日志的滚动条
    /// 和可点击的部分、详情中的文字，都不是时为面板本身；不在面板中时为 `None`。
    pub(super) fn git_panel_target(&self, x: f32, y: f32) -> Option<Target> {
        use crate::app::git::panel::PanelHit;
        if self.layout.git_divider.contains(x, y) {
            return Some(Target::GitPanel(PanelHit::Divider));
        }
        if !self.in_git_panel(x, y) {
            return None;
        }
        Some(self.git_panel_part(x, y))
    }

    /// 返回 Git 面板中 (`x`, `y`) 处的部分，见 [`Self::git_panel_target`]。
    pub(super) fn git_panel_part(&self, x: f32, y: f32) -> Target {
        use crate::app::git::panel::PanelHit;
        if let Some(hit) = hit(&self.hits.git_panel, x, y) {
            return Target::GitPanel(hit);
        }
        let log_bar = |bar| matches!(bar, Scrollbar::GitPanel | Scrollbar::LogBranches);
        if let Some((bar, grab)) = self.scrollbar_at(x, y).filter(|(bar, _)| log_bar(*bar)) {
            return Target::Scrollbar(bar, grab);
        }
        if let Some(target) = hit(&self.hits.log, x, y) {
            return Target::Log(target);
        }
        if self.log_parts().details.contains(x, y) {
            return Target::LogText;
        }
        Target::GitPanel(PanelHit::Body)
    }

    /// 返回顶栏范围内按客户区处理的控件矩形（逻辑像素）。
    ///
    /// 结果为布局坐标；交给窗口过程前由 `window_hit_test` 乘以界面缩放倍数。
    /// 顶栏中其余部分由系统按标题栏处理。结果必须覆盖 `target_at` 在顶栏内返回的全部
    /// 控件目标（顶栏空白与窗口边缘除外），由测试 `caption_controls_cover_top_bar_targets`
    /// 检查。
    pub(in crate::app) fn caption_controls(&self) -> Vec<cpui_render::Rect> {
        let l = &self.layout;
        let mut client = vec![
            l.sidebar_button,
            l.plugin_panel,
            l.plugin_panel_divider,
            l.terminal_divider,
            l.other_terminal_divider,
            l.agent_divider,
            l.split_divider,
            l.search,
            self.hits.project,
            self.outline_divider(),
        ];
        client.extend((0..self.panels.sections.placed.len()).map(|i| self.section_divider(i)));
        // 不由应用绘制标题栏时没有窗口按钮，`window_control_areas` 返回的矩形不对应任何控件。
        if self.window.controls {
            client.extend(self.window_control_areas().map(|(r, _)| r));
        }
        client.extend(self.tab_bar_controls());
        client.extend(self.background_tab_controls());
        client.extend(self.pane_divider_grips());
        client.extend(self.sidebar_tabs().map(|(r, _)| r));
        client.extend(self.hits.tree_tools.iter().map(|(r, _)| *r));
        client.extend(self.hits.terminal.iter().map(|(r, _)| *r));
        client.extend(self.hits.terminal_groups.iter().flatten().map(|(r, _)| *r));
        client.extend(self.hits.agent.regions.iter().map(|(r, _)| *r));
        if let Some(modal) = self.hits.agent.modal_card {
            client.push(modal);
        }
        client.extend(self.hits.merge.iter().map(|(r, _)| *r));
        client.extend(self.hits.crumbs.iter().map(|(r, _)| *r));
        client.extend(self.hits.status.iter().map(|(r, _)| *r));
        client.extend(self.hits.plugin_sidebar.iter().map(|(r, _)| *r));
        client.extend(self.hits.notices.iter().map(|hit| hit.card));
        client.extend(
            [
                self.hits.changes_card,
                self.hits.merge_card,
                self.hits.conflict_card.as_ref().map(|(r, _)| *r),
                self.hits.tree_more,
            ]
            .into_iter()
            .flatten(),
        );
        if self.panels.sidebar.visible {
            client.push(l.splitter);
        }
        client.retain(|r| r.w > 0.0 && r.h > 0.0 && r.y < TOP_BAR_END && r.bottom() > 0.0);
        client
    }

    /// 前台窗格标签栏中的控件，包括终端和日志的「移至面板」按钮。
    pub(in crate::app) fn tab_bar_controls(&self) -> Vec<cpui_render::Rect> {
        let l = &self.layout;
        let mut controls = vec![self.tabs.new_tab];
        controls.extend(self.tabs.nav.into_iter().flatten());
        controls.extend(self.tabs.list);
        controls.extend(self.bar_button_rects());
        controls.extend(
            self.hits
                .tabs
                .iter()
                .map(|h| h.tab.intersect(self.tabs.view)),
        );
        if l.plugin_toolbar.w > 0.0 {
            controls.push(l.plugin_toolbar);
        }
        if self.can_show_preview() {
            controls.push(l.preview);
        }
        if l.terminal_return.w > 0.0 {
            controls.push(l.terminal_return);
        }
        controls
    }

    /// 是否有对话框、弹出菜单等浮层打开；此时触摸由浮层接收，不开始窗口操作或控件拖动。
    pub(in crate::app) fn touch_intercepted(&self) -> bool {
        self.overlays.alert.is_some()
            || self.popup().is_some()
            || self.overlays.has_dialog()
            || self.overlays.picker.open
            || self.panels.name_input.is_some()
    }

    /// 窗口内的提示框或菜单是否处于打开状态；二者位于最上层且为模态，打开期间下方的部件不响应鼠标。
    pub(in crate::app) fn modal_open(&self) -> bool {
        self.overlays.alert.is_some() || self.popup().is_some()
    }

    /// 返回在 (`x`, `y`) 落指时立即开始的窗口操作：顶栏空白处移动窗口，窗口边缘调整大小。
    ///
    /// 窗口操作不参与内容滚动与长按菜单的识别。浮层打开时返回 `None`。
    pub(in crate::app) fn touch_window_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<crate::app::input::touch::WindowTouch> {
        use crate::app::input::touch::WindowTouch;
        if self.touch_intercepted() {
            return None;
        }
        if self.settings.open {
            return self.resize_edge_at(x, y).map(WindowTouch::Resize);
        }
        match self.target_at(x, y) {
            Target::TitleBar => Some(WindowTouch::Move),
            Target::ResizeEdge(direction) => Some(WindowTouch::Resize(direction)),
            _ => None,
        }
    }

    /// 是否在 (`x`, `y`) 落指后立即开始拖动，适用于滚动条、缩略图、分隔条和设置卡片的顶部一条。
    ///
    /// 列表、按钮和文字需要先区分点按与滑动，不在落指时开始拖动。
    pub(in crate::app) fn touch_drag_at(&self, x: f32, y: f32) -> bool {
        if self.touch_intercepted() {
            return false;
        }
        if self.settings.open {
            let layout = self.settings_layout();
            return self.settings_part_at(x, y).is_none()
                && (self.settings_scrollbar_at(x, y).is_some()
                    || layout.title_strip().contains(x, y));
        }
        if self.on_diagram_view(x, y) {
            return false;
        }
        matches!(
            self.target_at(x, y),
            Target::Scrollbar(..)
                | Target::MarkdownHandle(_)
                | Target::Minimap
                | Target::Splitter
                | Target::TerminalDivider(_)
                | Target::PluginPanelDivider
                | Target::Agent(AgentPointerTarget::Divider)
                | Target::GitPanel(crate::app::git::panel::PanelHit::Divider)
                | Target::OutlineDivider
                | Target::SectionDivider(_)
                | Target::CommitDrawerDivider(_)
                | Target::SplitDivider
                | Target::PaneDivider(_)
                | Target::TerminalSplit(_)
                | Target::TerminalGroupSplit(_)
                | Target::TerminalListEdge(_)
                | Target::Log(crate::app::git::log::LogTarget::Divider)
                | Target::Log(crate::app::git::log::LogTarget::BranchesEdge)
                | Target::Log(crate::app::git::log::LogTarget::AuthorEdge)
                | Target::Log(crate::app::git::log::LogTarget::RefsEdge)
                | Target::Diff(crate::app::DiffTarget::FilesEdge | crate::app::DiffTarget::Split)
        )
    }
}
