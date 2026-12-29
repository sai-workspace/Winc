//! 鼠标位置的目标判断：点击与悬停共用的目标判断、悬停高亮和指针样式。

mod controls;
mod kind;
mod scrollbars;

use super::*;
use crate::app::agent::pointer::AgentPointerTarget;
use crate::app::lsp::tip::TipCard;
pub(in crate::app) use kind::{MarkdownTip, Target};

impl App {
    /// 返回窗口坐标 (`x`, `y`)（逻辑像素）处的悬停目标。
    pub(in crate::app) fn hover_at(&self, x: f32, y: f32) -> Hover {
        self.hover_at_with_target(x, y).0
    }

    /// 返回窗口坐标 (`x`, `y`)（逻辑像素）处的悬停目标与底层 [`Target`]，供指针样式直接复用。
    ///
    /// 参数:
    /// - `x`: 鼠标逻辑横坐标
    /// - `y`: 鼠标逻辑纵坐标
    ///
    /// 返回:
    /// - `(悬停目标, 可选已解析的底层命中 Target)`
    pub(in crate::app) fn hover_at_with_target(&self, x: f32, y: f32) -> (Hover, Option<Target>) {
        let l = &self.layout;
        // 窗口内的提示框、菜单和项目图标弹窗位于最上层，打开期间下方的部件不产生悬停。
        if self.modal_open() || self.overlays.project_icon_dialog.is_some() {
            return (Hover::None, None);
        }
        // 颜色选择器浮窗覆盖在编辑区上方，指针位于浮窗内时不触发下方部件悬停。
        if self
            .overlays
            .color_picker
            .as_ref()
            .is_some_and(|p| p.parts(l.window.w, l.window.h).panel.contains(x, y))
        {
            return (Hover::None, None);
        }
        // 提交完整引用弹窗覆盖在日志列表上方，指针位于弹窗内时不触发下方行与提示框悬停。
        if self
            .git
            .log
            .refs_popover
            .as_ref()
            .is_some_and(|p| p.rect.contains(x, y) && !self.covered_by_overlay(x, y))
        {
            return (Hover::None, None);
        }
        // 诊断卡片中有选区时指针可以离开卡片，仍指着该诊断。
        if let hover @ Hover::LspDiagnostic(_) = self.pointer.hover
            && self.lsp_tip_holds(TipCard::Diagnostic)
        {
            return (hover, None);
        }

        // 拖动滚动条时鼠标会经过文件树的行和编辑区，悬停保持在这根滚动条上，下方的内容不高亮。
        // 拖动文件树中的项或标签时没有悬停目标；文件树中高亮的是放置目标目录，而不是鼠标所在的行。
        match self.pointer.drag {
            Drag::Scrollbar { bar, .. } => return (Hover::Scrollbar(bar), None),
            Drag::MarkdownTocDivider { .. } => {
                return (
                    Hover::MarkdownToc(crate::app::preview::markdown::TocTarget::Divider),
                    None,
                );
            }
            Drag::DiffSplit { .. } => return (Hover::None, None),
            _ if self.tree_dragging().is_some()
                || self.commit_dragging().is_some()
                || self.tab_dragging() =>
            {
                return (Hover::None, None);
            }
            _ => {}
        }

        let target = self.target_at(x, y);
        let hover = match target {
            Target::WindowControl(control) => Hover::WindowControl(control),
            Target::ResizeEdge(direction) => Hover::ResizeEdge(direction),
            Target::Notice(id) => Hover::Notice(id),
            Target::NoticeButton(id, secondary) => Hover::NoticeButton(id, secondary),
            Target::NoticeClose(id) => Hover::NoticeClose(id),
            Target::Change(target) => Hover::Change(target),
            Target::Merge(target) => Hover::Merge(target),
            Target::Conflict(action) => Hover::ConflictButton(action),
            Target::SearchDialog(part) => Hover::SearchDialog(part),
            Target::SearchDock(part) => Hover::SearchDock(part),
            Target::Picker
                if let Some(&(_, part)) =
                    (self.hits.picker_parts.iter()).find(|(rect, _)| rect.contains(x, y)) =>
            {
                Hover::PickerPart(part)
            }
            Target::Picker => crate::app::workspace::picker::picker_parts(self, l.picker)
                .row_at(y, self.overlays.picker.scroll)
                .filter(|&i| i < self.overlays.picker.hits.len())
                .map_or(Hover::None, Hover::PickerRow),
            Target::TreeMore => Hover::TreeMore,
            Target::Scrollbar(bar, _) => Hover::Scrollbar(bar),
            Target::Minimap => Hover::Minimap,
            Target::Panel(hover) => hover,
            Target::Search => l
                .search_parts()
                .button_at(x, y)
                .map_or(Hover::None, Hover::Search),
            Target::Splitter => Hover::Splitter,
            Target::TreeTool(tool) => Hover::TreeTool(tool),
            Target::ProjectName => Hover::ProjectName,
            Target::SidebarButton => Hover::SidebarButton,
            Target::TabNav(forward) => Hover::TabNav(forward),
            Target::NewTab => Hover::NewTab,
            Target::TabList => Hover::TabList,
            Target::PreviewProviders => Hover::Preview(winc_editor::PreviewMode::Preview),
            Target::Preview(mode) => Hover::Preview(mode),
            Target::BarButton(id) => Hover::BarButton(id),
            Target::MarkdownLink(link) => Hover::MarkdownLink(link),
            Target::Suggest(row) => Hover::Suggest(row),
            Target::SelectionTool(tool) => Hover::SelectionTool(tool),
            Target::MarkdownToc(target) => Hover::MarkdownToc(target),
            Target::MarkdownText(Some(MarkdownTip::Link(link))) => Hover::MarkdownLinkText(link),
            Target::MarkdownText(Some(MarkdownTip::Image(image))) => Hover::MarkdownImage(image),
            Target::ImageHandle => Hover::ImageHandle,
            Target::MarkdownHandle(_) => Hover::None,
            Target::MarkdownInsert(element, side) => Hover::MarkdownInsert(element, side),
            Target::MarkdownText(None) | Target::PdfThumb(_) | Target::Picture | Target::Table => {
                Hover::None
            }
            Target::GifToggle => Hover::GifToggle,
            Target::PdfTool(tool) => Hover::PdfTool(tool),
            Target::LatexStatus => Hover::LatexStatus,
            Target::LatexProblem(line) => Hover::LatexProblem(line),
            Target::LatexSource => Hover::None,
            Target::Tab(index, on_close) => Hover::Tab(index, on_close),
            Target::RulerChange(hunk) => Hover::RulerChange(hunk),
            // 指针从诊断移到诊断卡片上时仍指着该诊断，卡片保持显示。
            Target::LspCopy | Target::LspFix | Target::LspTip(_) => match self.pointer.hover {
                hover @ Hover::LspDiagnostic(_) if self.lsp_tip_holds(TipCard::Diagnostic) => hover,
                _ => Hover::None,
            },
            Target::Crumb(index) => Hover::Crumb(index),
            Target::Status(item) => Hover::Status(item),
            Target::StatusMessage => Hover::StatusMessage,
            Target::Tree(row) => row.map_or(Hover::None, Hover::TreeRow),
            Target::Placeholder(action) => Hover::Placeholder(action),
            Target::PluginPage(index) => Hover::PluginPage(index),
            Target::Diff(target) => Hover::Diff(target),
            Target::Combined(target) => Hover::Combined(target),
            Target::Log(target) => Hover::Log(target),
            Target::Start(action) => Hover::Start(action),
            Target::Sticky(row) => Hover::Sticky(row.depth),
            Target::Folded(line) => Hover::Folded(line),
            Target::HttpRun(line) => Hover::HttpRun(line),
            Target::PluginNote(key) => Hover::PluginNote(key),
            Target::LongLine(line) => Hover::LongLine(line),
            Target::Blame(line) => Hover::Blame(line),
            Target::InlineBlame(line) => Hover::InlineBlame(line),
            // 指针从标注移到追溯卡片上时仍指着该标注，卡片保持显示。
            Target::BlameCard | Target::BlameOpen(_) => match self.pointer.hover {
                hover @ Hover::InlineBlame(_) => hover,
                _ => Hover::None,
            },
            Target::ChangeMark(hunk) => Hover::ChangeMark(hunk),
            Target::Editor if let Some(hit) = self.inlay_hit(x, y) => Hover::Inlay(hit.spot),
            Target::Editor | Target::Gutter | Target::CombinedBody | Target::Breakpoint(_)
                if let Some(index) = self
                    .hits
                    .lsp_diagnostics
                    .iter()
                    .position(|hit| hit.rect.contains(x, y)) =>
            {
                Hover::LspDiagnostic(index)
            }
            Target::CombinedBody => Hover::None,
            Target::Gutter => Hover::Gutter,
            Target::Breakpoint(line) => Hover::Breakpoint(line),
            Target::TerminalDivider(dock) => Hover::TerminalDivider(dock),
            Target::PluginPanelDivider => Hover::PluginPanelDivider,
            Target::GitPanel(hit) => Hover::GitPanel(hit),
            Target::OutlineDivider => Hover::OutlineDivider,
            Target::OpenEditorsDivider => Hover::OpenEditorsDivider,
            Target::SectionDivider(index) => Hover::SectionDivider(index),
            Target::CommitDrawerDivider(drawer) => Hover::CommitDrawerDivider(drawer),
            Target::SplitDivider => Hover::SplitDivider,
            Target::PaneDivider(index) => Hover::PaneDivider(index),
            Target::TerminalSplit(index) => Hover::TerminalSplit(index),
            Target::TerminalGroupSplit(index) => Hover::TerminalGroupSplit(index),
            Target::TerminalListEdge(group) => Hover::TerminalListEdge(group),
            Target::TerminalHeader(hit) => Hover::TerminalHeader(hit),
            Target::TerminalBlock(hit) => Hover::TerminalBlock(hit),
            Target::Agent(AgentPointerTarget::Hit(hit)) => Hover::Agent(hit),
            Target::Agent(AgentPointerTarget::Divider) => Hover::AgentDivider,
            Target::Agent(_) => Hover::None,
            Target::Terminal => (self.terminal.pointed.as_ref()).map_or(Hover::None, |link| {
                Hover::TerminalLink(link.line, link.start)
            }),
            // 遮挡下方但没有按钮的区域，以及没有悬停效果的部件：输入条、顶栏空白、编辑区文字。
            Target::Blocked
            | Target::Prompt
            | Target::TreeFilter
            | Target::TitleBar
            | Target::LogText
            | Target::Editor
            | Target::None => Hover::None,
        };
        (hover, Some(target))
    }

    /// 返回窗口坐标 (`x`, `y`)（逻辑像素）处最上层的可交互目标。
    ///
    /// 悬停（[`App::hover_at`]）与左键按下（[`App::on_mouse_down`]）都以此为准。判断顺序与绘制
    /// 层次相反，上层的部件先判断；顺序只在此处定义，新增部件只需在此处放到正确的位置。
    ///
    /// 只依据位置，不区分按键；设置浮层、右键和中键由调用方先行处理。
    /// 鼠标是否在编辑区显示的文字上（没有被浮层、面板挡住）。
    pub(in crate::app) fn over_editor_text(&self) -> bool {
        let (x, y) = self.pointer.mouse;
        self.active_shows_text() && matches!(self.target_at(x, y), Target::Editor)
    }

    /// 返回指针处要查询释义的文字、它的起点与基线（逻辑像素）和字号：指针在选区上时为选中的文字，
    /// 否则为所在的词，中文等连写的文字由系统分词。不在编辑区或终端的文字上时返回 `None`。
    #[cfg(target_os = "macos")]
    pub(in crate::app) fn look_up_target(&self) -> Option<(String, (f32, f32), f32)> {
        // 选区更长时（字符）按词查询，词更长时不查询，不把大段文字交给系统。
        const LIMIT: usize = 256;
        if self.settings.open || self.overlays.has_dialog() {
            return None;
        }
        let (x, y) = self.pointer.mouse;
        let (text, row, size, metrics) = if self.over_editor_text() {
            let doc = self.editor.active()?;
            let at = self.pos_under(x, y)?;
            let picked = Some((doc.selection.from(), doc.selection.to()))
                .filter(|&(from, to)| (from..to).contains(&at) && to - from <= LIMIT);
            let (mut from, mut to) =
                picked.unwrap_or_else(|| winc_core::movement::word_at(doc.text(), at));
            // 行尾之后的空白处归到行末，不在词上。
            if !(from..to).contains(&at) || to - from > LIMIT {
                return None;
            }
            if picked.is_none()
                && let Some(word) =
                    crate::macos::system_word_at(&doc.text_range(from, to)?, at - from)
            {
                (from, to) = (from + word.start, from + word.end);
            }
            let (left, top) = self.anchor_point(from)?;
            let row = cpui_render::Rect::new(left, top, 0.0, self.fonts.line_height);
            let text = doc.text_range(from, to)?;
            (text, row, self.fonts.code, &self.metrics.mono)
        } else if matches!(self.target_at(x, y), Target::Terminal) {
            let (text, row) = self.terminal_text_under(x, y)?;
            (text, row, self.fonts.terminal, &self.metrics.terminal)
        } else {
            return None;
        };
        let baseline = crate::view::baseline_in(row, metrics.ascent, metrics.descent);
        text.contains(char::is_alphanumeric)
            .then_some((text, (row.x, baseline), size))
    }

    /// 鼠标在 `(x, y)` 时交不交给「未提交的更改」中的段：落在某一段的正文上，上面没有面板、
    /// 对话框、查找栏、滚动条等；按着鼠标拖动时一直交给按下的那一段。
    pub(in crate::app) fn combined_takes_pointer(&self, x: f32, y: f32) -> bool {
        if self.combined_dragging() {
            return true;
        }
        !self.settings.open
            && !self.overlays.has_dialog()
            && matches!(self.target_at(x, y), Target::CombinedBody | Target::Diff(_))
    }

    /// `(x, y)` 是否在浮于编辑区和侧栏之上的快速打开面板或在文件中查找的对话框上。
    pub(in crate::app) fn on_floating_panel(&self, x: f32, y: f32) -> bool {
        (self.overlays.picker.open && self.layout.picker.contains(x, y))
            || self.search_dialog_part_at(x, y).is_some()
    }

    /// `(x, y)` 是否在盖住窗格和终端的面板上：快速打开面板、查找对话框或最大化的 Git 面板。
    pub(in crate::app) fn panel_covers(&self, x: f32, y: f32) -> bool {
        (self.git.panel.full && self.in_git_panel(x, y)) || self.on_floating_panel(x, y)
    }

    pub(super) fn target_at(&self, x: f32, y: f32) -> Target {
        if self.picker_chooses_form_base() {
            if let Some(target) = self.list_scrollbar_at(Scrollbar::Picker, x, y) {
                return target;
            }
            return if self.layout.picker.contains(x, y) {
                Target::Picker
            } else {
                Target::Blocked
            };
        }
        let l = &self.layout;
        // 提示框和菜单自身的悬停与点击由调用方先行处理。
        if self.modal_open() {
            return Target::Blocked;
        }
        // 窗口最外圈的细边用于改变窗口大小，位于所有部件之上；窗口按钮位于顶栏两端。
        if let Some(direction) = self.resize_edge_at(x, y) {
            return Target::ResizeEdge(direction);
        }
        if let Some(control) = self.window_control_at(x, y) {
            return Target::WindowControl(control);
        }
        // Agent 交互模态浮层、Ctrl/Cmd+K 内联编辑条置于工作区底层之前。
        if self.agent.modal.is_some() {
            if let Some((bar, grab)) = self.agent_modal_scrollbar_at(x, y, SCROLLBAR_HIT) {
                return Target::Scrollbar(bar, grab);
            }
            if let Some(target) = self.agent_pointer_target_at(x, y) {
                return Target::Agent(target);
            }
        }
        if self.agent.inline_edit.is_some()
            && self
                .hits
                .agent
                .inline_edit_card
                .is_some_and(|r| r.contains(x, y))
            && let Some(target) = self.agent_pointer_target_at(x, y)
        {
            return Target::Agent(target);
        }
        // 最大化的 Git 面板盖住了编辑区：编辑区里的补全、选区工具、改动卡片和冲突按钮在面板下面，
        // 不响应；提示条、快速打开面板和查找对话框仍在面板上面。
        let under_panel = self.git.panel.full && self.in_git_panel(x, y);
        // 选区工具、改动卡片和冲突标记行上的按钮还画在快速打开面板和查找对话框下面。
        let covered = || under_panel || self.on_floating_panel(x, y);
        // 链接地址的补全列表浮在文字上。
        if let Some(card) = self.hits.suggest_card
            && card.contains(x, y)
            && !under_panel
        {
            return hit(&self.hits.suggest, x, y).map_or(Target::Blocked, Target::Suggest);
        }
        // 候选的说明卡片：滚动、选择其中的文字，遮挡下方的文字。
        if self
            .hits
            .suggest_doc
            .is_some_and(|card| card.contains(x, y))
            && !under_panel
        {
            return self
                .lsp_tip_at(x, y)
                .map_or(Target::Blocked, Target::LspTip);
        }
        if let Some(card) = self.hits.selection_card
            && card.contains(x, y)
            && !covered()
        {
            let tool = hit(&self.hits.selection_tools, x, y);
            return tool.map_or(Target::Blocked, Target::SelectionTool);
        }
        // 浮于编辑区之上的卡片和提示条：只响应其中的按钮，卡片的其余区域遮挡下方的部件。
        if let Some(card) = self.hits.changes_card
            && card.contains(x, y)
            && !covered()
        {
            return hit(&self.hits.changes, x, y).map_or(Target::Blocked, Target::Change);
        }
        if let Some(hit) = self.hits.notices.iter().find(|hit| hit.card.contains(x, y)) {
            let at = |rect: Option<cpui_render::Rect>| rect.is_some_and(|rect| rect.contains(x, y));
            if at(hit.button) {
                return Target::NoticeButton(hit.id, crate::app::NoticeButton::Primary);
            }
            if at(hit.secondary) {
                return Target::NoticeButton(hit.id, crate::app::NoticeButton::Secondary);
            }
            if at(hit.fix) {
                return Target::NoticeButton(hit.id, crate::app::NoticeButton::MoveOptions);
            }
            if at(hit.close) {
                return Target::NoticeClose(hit.id);
            }
            return Target::Notice(hit.id);
        }
        // 诊断卡片右上角的复制按钮。
        if let Some(copy) = self.hits.lsp_diagnostic_card.and_then(|card| card.copy)
            && copy.contains(x, y)
            && !under_panel
        {
            return Target::LspCopy;
        }
        // 诊断卡片中的「快速修复」打开代码操作菜单。
        if let Some(fix) = self.hits.lsp_diagnostic_card.and_then(|card| card.fix)
            && fix.contains(x, y)
            && !under_panel
        {
            return Target::LspFix;
        }
        // 行尾追溯卡片：「查看提交」可点，其余部分遮挡下方的文字。
        if let Some(card) = self.hits.blame_card
            && card.holds(x, y)
            && !under_panel
        {
            return match card.open.contains(x, y) {
                true => Target::BlameOpen(card.line),
                false => Target::BlameCard,
            };
        }
        // 语言提示卡片：滚动、选择其中的文字和点击链接，遮挡下方的文字。
        if let Some(index) = self.lsp_tip_at(x, y)
            && !under_panel
        {
            return Target::LspTip(index);
        }
        // 合并冲突的按钮既位于卡片上，也位于冲突标记行上。卡片画在快速打开面板和查找对话框上面。
        let on_merge_card = self.hits.merge_card.is_some_and(|card| card.contains(x, y));
        if let Some(target) = hit(&self.hits.merge, x, y)
            && !under_panel
            && (on_merge_card || !covered())
        {
            return Target::Merge(target);
        }
        if on_merge_card && !under_panel {
            return Target::Blocked;
        }
        if let Some((card, buttons)) = &self.hits.conflict_card
            && card.contains(x, y)
            && !under_panel
        {
            return buttons
                .iter()
                .find(|(rect, _)| rect.contains(x, y))
                .map_or(Target::Blocked, |&(_, action)| Target::Conflict(action));
        }
        // 快速打开面板位于编辑区和侧栏之上；结果列表的滚动条位于行的右端，先于行判断。
        if self.overlays.picker.open && l.picker.contains(x, y) {
            return (self.list_scrollbar_at(Scrollbar::Picker, x, y)).unwrap_or(Target::Picker);
        }
        // 在文件中查找的对话框浮在编辑区和侧栏之上。
        if let Some(part) = self.search_dialog_part_at(x, y) {
            return self
                .search_preview_scrollbar_at(x, y)
                .or_else(|| self.list_scrollbar_at(Scrollbar::SearchResults, x, y))
                .unwrap_or(Target::SearchDialog(part));
        }
        // Git 面板最大化时盖在侧栏、编辑区和终端上面：先于它们判断。
        if let Some(target) = self.git_panel_target(x, y) {
            return target;
        }
        if self.hits.tree_more.is_some_and(|more| more.contains(x, y)) {
            return Target::TreeMore;
        }
        // 搜索结果、改动列表的滚动条位于行的右端，先于行判断。显示全名的那一行覆盖在滚动条
        // 之上：鼠标移到这一行的右端时全名保持显示，按下作用于这一行。
        let over_commit_row = self.over_commit_overflow_row(y);
        let over_result_row = self.over_result_overflow_row(y);
        let side = |bar| {
            matches!(
                bar,
                Scrollbar::Panel
                    | Scrollbar::Commit
                    | Scrollbar::CommitHistory
                    | Scrollbar::GitPanel
                    | Scrollbar::Outline
                    | Scrollbar::OpenEditors
                    | Scrollbar::LogBranches
                    | Scrollbar::Debug(_)
                    | Scrollbar::Problems
            )
        };
        if let Some((bar, grab)) = self.scrollbar_at(x, y).filter(|(bar, _)| side(*bar))
            && !(over_commit_row && bar == Scrollbar::Commit)
            && !(over_result_row && bar == Scrollbar::Panel)
        {
            return Target::Scrollbar(bar, grab);
        }
        // 「已打开」标题行的上沿跨在文件树和列表之间，先于两者判定。
        if self.open_editors_divider().contains(x, y) {
            return Target::OpenEditorsDivider;
        }
        // 大纲标题行的上沿跨在文件树和大纲之间，先于两者判定。
        if self.outline_divider().contains(x, y) {
            return Target::OutlineDivider;
        }
        if let Some(index) = self.section_divider_at(x, y) {
            return Target::SectionDivider(index);
        }
        // 提交视图中提交历史、工作树与储藏区域的上沿分隔线，先于标题行和相邻列表判定。
        if let Some(drawer) = self.commit_drawer_divider_at(x, y) {
            return Target::CommitDrawerDivider(drawer);
        }
        if let Some(hover) = self.panel_hover_at(x, y) {
            return Target::Panel(hover);
        }
        // 跳转条绘制在查找条之上（窄窗口中两者会重叠）；正在输入名称的行位于文件树中。
        if (self.bars.goto_input.is_some()
            && self.hits.prompt_bar.is_some_and(|r| r.contains(x, y)))
            || self.name_input_rect().is_some_and(|r| r.contains(x, y))
        {
            return Target::Prompt;
        }
        if l.search.contains(x, y) {
            return Target::Search;
        }
        // 写全名的那一行画在分隔条之上，在这一行的高度内按下作用于这一行；其他高度拖动分隔条。
        let over_row = self.over_tree_overflow_row(y);
        if self.on_sidebar_splitter(x, y) {
            return Target::Splitter;
        }
        if let Some(tool) = hit(&self.hits.tree_tools, x, y) {
            return Target::TreeTool(tool);
        }
        if self.hits.project.contains(x, y) {
            return Target::ProjectName;
        }
        if l.sidebar_button.contains(x, y) {
            return Target::SidebarButton;
        }
        // 不再显示的按钮在收起的动画过程中不响应点击。
        if let Some(id) = self.bar_button_at(x, y) {
            return Target::BarButton(id);
        }
        if let Some([back, forward]) = self.tabs.nav {
            if back.contains(x, y) {
                return Target::TabNav(false);
            }
            if forward.contains(x, y) {
                return Target::TabNav(true);
            }
        }
        if self.tabs.new_tab.contains(x, y) {
            return Target::NewTab;
        }
        if self.tabs.list.is_some_and(|r| r.contains(x, y)) {
            return Target::TabList;
        }
        // 切换到不可预览的文件后，三段切换收起的动画过程中不响应点击。
        if l.preview.contains(x, y) && self.can_show_preview() {
            use winc_editor::PreviewMode::*;
            let mut group = l.preview;
            group.w = (group.w - self.provider_width()).max(0.);
            if x >= group.right() && self.provider_width() > 0. {
                return Target::PreviewProviders;
            }
            let segments = winc_layout::preview_segments(group);
            // 按钮之间的空隙归属于距离较近的一段，否则点击空隙时没有响应。
            let gap = |s: &cpui_render::Rect| (s.x - x).max(x - s.right()).max(0.0);
            let at = (0..3)
                .min_by(|&a, &b| gap(&segments[a]).total_cmp(&gap(&segments[b])))
                .unwrap_or(0);
            return Target::Preview([Source, Split, Preview][at]);
        }
        if l.terminal_return.contains(x, y) && self.editor.active().is_some_and(|doc| doc.terminal)
        {
            return Target::TerminalHeader(crate::app::terminal::HeaderHit::Panel);
        }
        if l.terminal_return.contains(x, y)
            && self.editor.active().is_some_and(|doc| doc.log.is_some())
        {
            return Target::GitPanel(crate::app::git::panel::PanelHit::ToPanel);
        }
        if self.field_at(x, y) == Some(Focus::TerminalRename)
            && self.editor.active().is_some_and(|doc| doc.terminal)
        {
            return Target::TerminalHeader(crate::app::terminal::HeaderHit::Tab(
                self.terminal.active,
            ));
        }
        if self.field_at(x, y) == Some(Focus::TabRename) {
            return Target::Prompt;
        }
        if let Some((index, on_close)) = self.tab_at(x, y) {
            return Target::Tab(index, on_close);
        }
        // 概览标尺上的 Git 改动标记位于滑块左侧，先于滚动条判断。滚动条叠在文件树最下一行和
        // 编辑区右侧文字之上，在这些区域内按下时拖动的是滚动条。
        if let Some((hunk, _)) = self.ruler_change_at(x, y) {
            return Target::RulerChange(hunk);
        }
        // 展开的行覆盖文件树的滚动条，鼠标进入滚动条时该行不收起；展开的标题列表覆盖宽表格的
        // 水平滚动条，鼠标经过该滚动条时列表同样不收起。下方判定标题列表时沿用此处的命中结果。
        let toc = (self.preview.markdown.area.contains(x, y))
            .then(|| hit(&self.hits.markdown_toc, x, y))
            .flatten();
        let over_toc = toc.is_some();
        if let Some((bar, grab)) = self.scrollbar_at(x, y).filter(|(bar, _)| {
            !(over_row && *bar == Scrollbar::Tree
                || over_commit_row && *bar == Scrollbar::Commit
                || over_toc && *bar == Scrollbar::MarkdownTable)
        }) {
            return Target::Scrollbar(bar, grab);
        }
        if l.minimap.contains(x, y) {
            return Target::Minimap;
        }
        if let Some(index) = hit(&self.hits.crumbs, x, y) {
            return Target::Crumb(index);
        }
        if let Some(item) = hit(&self.hits.status, x, y) {
            return Target::Status(item);
        }
        if self.hits.status_message.is_some_and(|r| r.contains(x, y)) {
            return Target::StatusMessage;
        }
        // 终端面板位于右侧时，其标签栏和分隔间距位于顶栏所在的行，需要先于「按下拖动窗口」判断。
        if l.terminal_divider.contains(x, y) {
            return Target::TerminalDivider(crate::app::terminal::Dock::Primary);
        }
        if l.other_terminal_divider.contains(x, y) {
            return Target::TerminalDivider(crate::app::terminal::Dock::Other);
        }
        if l.plugin_panel_divider.contains(x, y) {
            return Target::PluginPanelDivider;
        }
        if l.split_divider.contains(x, y) {
            return Target::SplitDivider;
        }
        if let Some(index) = self.pane_divider_at(x, y) {
            return Target::PaneDivider(index);
        }
        if let Some(index) = self.terminal_group_split_at(x, y) {
            return Target::TerminalGroupSplit(index);
        }
        if let Some(index) = self.terminal_split_at(x, y) {
            return Target::TerminalSplit(index);
        }
        if let Some(hit) = hit(self.terminal_hits_at(x, y), x, y) {
            return Target::TerminalHeader(hit);
        }
        if let Some(group) = self.terminal_list_edge_at(x, y) {
            return Target::TerminalListEdge(group);
        }
        if let Some((bar, grab)) = self
            .agent_input_scrollbar_at(x, y, SCROLLBAR_HIT)
            .or_else(|| self.agent_sidebar_scrollbar_at(x, y, SCROLLBAR_HIT))
            .or_else(|| self.agent_scrollbar_at(x, y, SCROLLBAR_HIT))
        {
            return Target::Scrollbar(bar, grab);
        }
        if let Some(target) = self.agent_pointer_target_at(x, y) {
            return Target::Agent(target);
        }
        // 插件面板在顶栏所在的一行里也不拖动窗口。
        if y < TOP_BAR_END && !l.plugin_panel.contains(x, y) {
            // 前台以外窗格的标签栏控件：按下时先切换到该窗格（见 `on_mouse_down`）。
            if self.background_tab_controls().any(|r| r.contains(x, y)) {
                return Target::Blocked;
            }
            return Target::TitleBar;
        }
        if let Some(part) = self.docked_part_at(x, y) {
            return self
                .search_preview_scrollbar_at(x, y)
                .or_else(|| self.list_scrollbar_at(Scrollbar::SearchResults, x, y))
                .unwrap_or(Target::SearchDock(part));
        }
        if self.terminal_contains(x, y) {
            if self
                .terminal_tab_list()
                .is_some_and(|list| list.contains(x, y))
            {
                return Target::Blocked;
            }
            return match self.terminal_block_hit(x, y) {
                Some(hit) => Target::TerminalBlock(hit),
                None => Target::Terminal,
            };
        }
        if l.tree_filter.contains(x, y) {
            return Target::TreeFilter;
        }
        if l.tree.contains(x, y) || self.in_tree_overflow(x, y) {
            return Target::Tree(self.tree_row_at(y));
        }
        if let Some(action) = hit(&self.hits.placeholder, x, y) {
            return Target::Placeholder(action);
        }
        if let Some((_, range)) = self.hits.page_popover_at(x, y) {
            if let Some(index) = range.into_iter().find(|&i| {
                self.hits.plugin_page.get(i).is_some_and(|(rect, _)| {
                    rect.contains(x, y) && self.page_hit_at(i, (x, y)).is_some()
                })
            }) {
                return Target::PluginPage(index);
            }
            return Target::Blocked;
        }
        if let Some(index) = self
            .hits
            .plugin_page
            .iter()
            .enumerate()
            .find_map(|(i, (rect, _))| {
                (rect.contains(x, y) && self.page_hit_at(i, (x, y)).is_some()).then_some(i)
            })
        {
            return Target::PluginPage(index);
        }
        if let Some(target) = hit(&self.hits.diff, x, y) {
            return Target::Diff(target);
        }
        if let Some(target) = hit(&self.hits.combined, x, y) {
            return Target::Combined(target);
        }
        // 「未提交的更改」标签下面是一个空文档：点在别处不落到它上面。在某一段的部件上时按
        // 差异的部件悬停（显示行勾选框、加深展开按钮）。
        if self.combined_active() && self.layout.editor.contains(x, y) {
            return match self.combined_section_target(x, y) {
                Some(target) => Target::Diff(target),
                None => Target::CombinedBody,
            };
        }
        if let Some(target) = hit(&self.hits.log, x, y) {
            return Target::Log(target);
        }
        if let Some(action) = hit(&self.hits.start, x, y) {
            return Target::Start(action);
        }
        if let Some(row) = self.sticky_at(x, y) {
            return Target::Sticky(row);
        }
        if let Some(line) = self.folded_at(x, y) {
            return Target::Folded(line);
        }
        if let Some(line) = hit(&self.hits.long_lines, x, y) {
            return Target::LongLine(line);
        }
        if let Some(mark) = self.editor_preview_mark_at(x, y, toc) {
            return mark;
        }
        if self.preview.pdf.strip.contains(x, y) {
            let thumb = self
                .hits
                .pdf_thumbs
                .iter()
                .find(|(rect, _)| rect.contains(x, y));
            return thumb.map_or(Target::Blocked, |&(_, to)| Target::PdfThumb(to));
        }
        // 在预览上按下时选择文字并获得焦点，以便用键盘滚动和复制。可编辑的预览中停在链接上时
        // 记下是哪个链接，用来提示地址。
        if self.preview.markdown.area.contains(x, y) {
            let tip = self
                .markdown_link_at(x, y)
                .map(MarkdownTip::Link)
                .or_else(|| self.markdown_image_title_at(x, y).map(MarkdownTip::Image));
            return Target::MarkdownText(tip);
        }
        if self.picture_at(x, y) {
            return Target::Picture;
        }
        if self.active_shows_text() && self.table_at(x, y) {
            return Target::Table;
        }
        if (l.editor.contains(x, y)
            || (self.merge_panes_placed()
                && self.git.merge.pane_rects.iter().any(|r| r.contains(x, y))))
            && self.editor.active.is_some()
        {
            return Target::Editor;
        }
        Target::None
    }

    /// 滚动条滑块是否以加深的颜色绘制：鼠标位于滑块上，或正在拖动滑块。
    pub(crate) fn scrollbar_active(&self, bar: Scrollbar) -> bool {
        self.pointer.hover == Hover::Scrollbar(bar)
            || matches!(self.pointer.drag, Drag::Scrollbar { bar: dragged, .. } if dragged == bar)
    }

    /// 纵坐标 `y` 是否位于正在显示完整名称的行上；该行位于最上层，覆盖分隔条和文件树的滚动条。
    ///
    /// 只有已展开的行优先。沿边缘上下移动到其他行时，该行尚未展开，滚动条正常响应。
    pub(in crate::app) fn over_tree_overflow_row(&self, y: f32) -> bool {
        self.panels.sidebar.view == SidebarView::Files
            && self
                .panels
                .tree
                .overflow
                .is_some_and(|(rect, _)| (rect.y..rect.bottom()).contains(&y))
    }

    /// 窗口坐标 (`x`, `y`)（逻辑像素）是否位于文件树中显示不全的文件名
    /// 向右展开、覆盖到编辑区上方的区域内。
    pub(in crate::app) fn in_tree_overflow(&self, x: f32, y: f32) -> bool {
        self.panels.sidebar.view == SidebarView::Files
            && self
                .panels
                .tree
                .overflow
                .is_some_and(|(rect, _)| rect.contains(x, y))
    }

    /// 按鼠标当前位置重新判断悬停目标和指针样式；每绘制完一帧调用一次。
    ///
    /// 悬停通常只在鼠标移动时判断。界面因按键而变化（`Esc` 关闭面板、提示条到时消失、输入使
    /// 文字滚动）而鼠标未动时，原悬停目标可能已不存在或已换成其他部件；不重新判断时，下次打开
    /// 面板会高亮上次的行。判断依据刚绘制完的一帧记录的各矩形；悬停变化时再绘制一帧后即稳定。
    pub(in crate::app) fn refresh_hover(&mut self) {
        if !self.pointer.cursor_inside || self.settings.open || self.overlays.has_dialog() {
            return;
        }
        let (x, y) = self.pointer.mouse;
        self.track_markdown_drag_hover(x, y);
        let (hover, target) = self.hover_at_with_target(x, y);
        if hover != self.pointer.hover {
            self.set_hover(hover);
            self.update_cursor_icon_with_target(target);
        }
        if self.link_modifier() {
            self.update_text_link();
        }
        self.track_tree_segment();
    }

    /// `(x, y)` 处最上层的部件是否遮挡下方且自身没有右键菜单：卡片、补全列表、工具栏、标题
    /// 列表、在文件中查找的对话框和辅助栏的「搜索」标签，以及输入条。右键点在这些部件上时
    /// 不弹出下方部件的菜单。
    pub(in crate::app) fn blocks_context_menu(&self, x: f32, y: f32) -> bool {
        use crate::app::git::merge::MergeTarget;
        let target = self.target_at(x, y);
        // 三栏审阅两侧的逐行追溯在已提交的行上有自己的菜单。
        if matches!(target, Target::Merge(MergeTarget::BlameCell(..))) {
            return self.blamed_line_at(x, y).is_none();
        }
        matches!(
            target,
            Target::Blocked
                | Target::Notice(_)
                | Target::NoticeButton(..)
                | Target::NoticeClose(_)
                | Target::Change(_)
                | Target::Merge(_)
                | Target::Conflict(_)
                | Target::Suggest(_)
                | Target::SelectionTool(_)
                | Target::MarkdownToc(_)
                | Target::SearchDialog(_)
                | Target::SearchDock(_)
                | Target::Agent(_)
                | Target::Prompt
                | Target::TreeFilter
                | Target::Search
        )
    }
}
