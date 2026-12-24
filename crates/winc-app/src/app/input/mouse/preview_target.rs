//! 鼠标命中编辑区标注与 Markdown/PDF 预览区域的辅助识别。

use super::*;

impl App {
    /// 检测坐标 `(x, y)` 是否命中编辑区行内标注、Markdown 交互元素或 LaTeX/PDF 控件。
    pub(super) fn editor_preview_mark_at(
        &self,
        x: f32,
        y: f32,
        toc: Option<crate::app::preview::markdown::TocTarget>,
    ) -> Option<Target> {
        let l = &self.layout;
        if let Some((rect, line)) = self.hits.inline_blame
            && rect.contains(x, y)
        {
            return Some(Target::InlineBlame(line));
        }
        if let Some(key) = hit(&self.hits.plugin_notes, x, y) {
            return Some(Target::PluginNote(key));
        }
        if let Some(line) = self.latex_problem_at(x, y) {
            return Some(Target::LatexProblem(line));
        }
        if let Some(line) = self.blame_at(x, y) {
            return Some(Target::Blame(line));
        }
        if let Some(hunk) = self.change_mark_at(x, y) {
            return Some(Target::ChangeMark(hunk));
        }
        if self.line_numbers_shown()
            && let Some(line) = hit(&self.hits.http_runs, x, y)
        {
            return Some(Target::HttpRun(line));
        }
        if let Some(line) = self.breakpoint_slot_at(x, y) {
            return Some(Target::Breakpoint(line));
        }
        if self.editor.active.is_some()
            && self.active_shows_text()
            && l.gutter.contains(x, y)
            && y >= l.text.y
        {
            return Some(Target::Gutter);
        }
        if self.log_active() && self.log_parts().details.contains(x, y) {
            return Some(Target::LogText);
        }
        if let Some((element, side)) = self.markdown_insert_at(x, y) {
            return Some(Target::MarkdownInsert(element, side));
        }
        if let Some(block) = self.markdown_handle_at(x, y) {
            return Some(Target::MarkdownHandle(block));
        }
        if let Some(target) = toc {
            return Some(Target::MarkdownToc(target));
        }
        if self.image_handle_at(x, y).is_some() {
            return Some(Target::ImageHandle);
        }
        if let Some(link) = self.markdown_link_at(x, y)
            && (!self.markdown_live()
                || self.markdown_link_is_control(link)
                || if cfg!(target_os = "macos") {
                    self.pointer.modifiers.super_key()
                } else {
                    self.pointer.modifiers.control_key()
                })
        {
            return Some(Target::MarkdownLink(link));
        }
        if self.hits.gif_toggle.contains(x, y) && self.gif_playing().is_some() {
            return Some(Target::GifToggle);
        }
        if let Some(tool) = hit(&self.hits.pdf_tools, x, y) {
            return Some(Target::PdfTool(tool));
        }
        if self.hits.latex_status.contains(x, y) {
            return Some(Target::LatexStatus);
        }
        let command = if cfg!(target_os = "macos") {
            self.pointer.modifiers.super_key()
        } else {
            self.pointer.modifiers.control_key()
        };
        if command && self.preview.pdf.area.contains(x, y) && self.latex_pdf().is_some() {
            return Some(Target::LatexSource);
        }
        None
    }
}
