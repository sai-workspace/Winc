//! 【Winc 工作区】【全局搜索】结果导航与键盘操作。

use super::*;

impl App {
    /// 处理对第 `index` 个结果行的单击：目录、文件行折叠或展开（按住 ⌥ 时目录里的各级一起），
    /// 匹配行打开文件并选中该处。
    pub(in crate::app) fn click_result(&mut self, index: usize, double: bool) {
        self.set_focus(Focus::Results);
        self.panels.global.select_row(index);

        match self.panels.global.rows().get(index) {
            Some(&ResultRow::Dir(_) | &ResultRow::File(_)) => {
                let collapse = !self.result_row_collapsed(index);
                let deep = self.pointer.modifiers.alt_key();
                self.fold_result_row(index, collapse, deep);
            }
            Some(&ResultRow::Match(..)) => self.open_result(index, double, double),
            None => {}
        }

        self.request_redraw();
    }

    /// 打开第 `index` 个结果行所在的文件；是匹配行时选中该处（见 [`App::select_target`]）并滚动
    /// 到中间。
    ///
    /// `focus_editor` 为 `false` 时焦点留在结果列表。`keep` 为 `false` 且启用了预览标签时在预览
    /// 标签中打开：逐条查看结果时复用同一个标签；双击、回车和菜单命令在普通标签中打开。
    pub(in crate::app) fn open_result(&mut self, index: usize, focus_editor: bool, keep: bool) {
        let Some(&row) = self.panels.global.rows().get(index) else {
            return;
        };
        // 目录行没有可以打开的文件。
        let Some(f) = row.file() else {
            return;
        };
        let file = &self.panels.global.engine.results[f];
        let path = file.path.clone();
        let target = match row {
            ResultRow::Match(_, m) => file.matches.get(m).map(|m| (m.line, m.cols.clone())),
            ResultRow::Dir(_) | ResultRow::File(_) => None,
        };

        let then = move |app: &mut App| {
            let Some((line, cols)) = target else {
                return;
            };
            app.center_line(line);

            if let Some(doc) = app.editor.active() {
                let text = doc.text();
                let line = line.min(text.line_count().saturating_sub(1));
                let start = text.line_start(line);
                let len = text.line_len(line);
                // 跨行匹配的结尾超出所在行，因此结尾位置不按行长截断。
                let end = (start + cols.end).min(text.end_pos());
                app.select_target(start + cols.start.min(len), end);
            }
        };
        if untitled_id(&path).is_some() {
            self.open_untitled_result(&path, then);
        } else if keep {
            self.open_path_then(&path, then);
        } else {
            self.preview_path_then(&path, then);
        }

        let focus = if focus_editor {
            Focus::Editor
        } else {
            Focus::Results
        };
        self.set_focus(focus);
        self.request_redraw();
    }

    /// 第 `line` 行不在可见范围内时，滚动到使它位于中间。
    fn center_line(&mut self, line: usize) {
        self.scroll_to_line(line, 0.5, true);
    }

    /// 在结果列表中移动选中的行，`delta` 为移动的行数（正数向下，负数向上），到两端后绕回。
    ///
    /// `open` 为 `true` 时同时打开选中的匹配。
    pub(in crate::app) fn step_result(&mut self, delta: isize, open: bool) {
        let rows = self.panels.global.rows().len();

        if rows == 0 {
            return;
        }

        let index = match self.panels.global.selected_row() {
            Some(i) => (i as isize + delta).rem_euclid(rows as isize) as usize,
            None if delta < 0 => rows - 1,
            None => 0,
        };

        self.panels.global.select_row(index);
        self.scroll_result_into_view(index);

        if open && matches!(self.panels.global.rows()[index], ResultRow::Match(..)) {
            self.open_result(index, false, false);
        }

        self.request_redraw();
    }

    /// 选中第 `index` 个结果行并滚动到可见；超出范围时停在最后一行，不绕回。
    ///
    /// 供 `Home`、`End`、`PageUp`、`PageDown` 使用，行为与文件树相同。
    pub(in crate::app) fn jump_result(&mut self, index: usize) {
        let rows = self.panels.global.rows().len();
        if rows == 0 {
            return;
        }
        let index = index.min(rows - 1);
        self.panels.global.select_row(index);
        self.scroll_result_into_view(index);
        self.browse_result();
        self.request_redraw();
    }

    /// 用方向键选中结果后显示选中的匹配，焦点留在结果列表；连续按键时只打开第一次和最后一次。
    pub(in crate::app) fn browse_result(&mut self) {
        let now = Instant::now();
        let quiet = self.panels.global.browse.is_none_or(|(due, _)| now >= due);
        self.panels.global.browse = Some((now + BROWSE_DELAY, !quiet));
        if quiet {
            self.show_selected_result();
        }
    }

    /// 防抖到期时打开最后选中的匹配；返回下一次需要唤醒的时刻。
    pub(in crate::app) fn poll_browse(&mut self, now: Instant) -> Option<Instant> {
        let (due, pending) = self.panels.global.browse?;
        if now < due {
            return Some(due);
        }
        self.panels.global.browse = None;
        if pending && self.focus == Focus::Results {
            self.show_selected_result();
        }
        None
    }

    /// 在预览标签（未开启时为普通标签）中打开选中的匹配，焦点留在结果列表。
    fn show_selected_result(&mut self) {
        let selected = self.panels.global.selected_row();
        if let Some(i) = selected
            && matches!(self.panels.global.rows().get(i), Some(ResultRow::Match(..)))
        {
            self.open_result(i, false, false);
        }
    }

    /// 处理 `⌘↓` / `⌘↑`（Windows、Linux 上为 `Ctrl`）：焦点移到面板中的下一个或上一个输入框，
    /// 最后一个输入框之后是结果列表，到两端后不绕回。
    pub(in crate::app) fn step_panel_focus(&mut self, backwards: bool) {
        let fields = self.panel_fields();
        let Some(at) = fields.iter().position(|&f| f == self.focus) else {
            return;
        };
        let next = if backwards {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        };
        let Some(&focus) = next.and_then(|i| fields.get(i)) else {
            return;
        };
        self.ime.field_preedit.clear();
        self.set_focus(focus);
        if focus == Focus::Results && self.panels.global.selected_row().is_none() {
            let rows = self.panels.global.rows();
            let first = rows.iter().position(|r| matches!(r, ResultRow::Match(..)));
            self.jump_result(first.unwrap_or(0));
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 返回结果列表翻一页移动的行数。
    ///
    /// 取可见整行数减一，使上一页的最后一行在翻页后仍然可见。
    pub(in crate::app) fn result_page(&self) -> usize {
        let visible = (self.panel_parts().results.h / TREE_ROW).floor() as usize;
        visible.saturating_sub(1).max(1)
    }

    /// 跳到下一处匹配（`backwards` 为 `true` 时为上一处），跳过目录行和文件行（`F4` / `⇧F4`）。
    ///
    /// 已折叠的目录和文件会先全部展开。
    pub(in crate::app) fn next_result(&mut self, backwards: bool) {
        if self.panels.global.engine.results.is_empty() {
            return;
        }

        // 已折叠的目录、文件中的匹配也必须能跳到，因此先全部展开。
        if !self.panels.global.collapsed.is_empty() {
            self.panels.global.collapsed.clear();
            self.panels.global.rebuild_rows();
        }

        let delta = if backwards { -1 } else { 1 };
        // 跳过目录行和文件行，停在下一处匹配上；结果里至少有一处匹配，最多绕一圈。
        for _ in 0..self.panels.global.rows().len() {
            self.step_result(delta, false);
            let g = &self.panels.global;
            if let Some(i) = g.selected_row()
                && matches!(g.rows()[i], ResultRow::Match(..))
            {
                break;
            }
        }

        if let Some(index) = self.panels.global.selected_row() {
            self.open_result(index, false, false);
        }
    }

    /// 输入框中的条件是否与当前结果不一致（条件已修改但尚未搜索）。
    pub(super) fn global_stale(&self) -> bool {
        let g = &self.panels.global;
        g.due.is_some() || g.engine.query() != Some(&g.current_query())
    }

    /// 处理查找输入框中的 `↩` / `⇧↩`：跳到下一处、上一处，焦点留在输入框。
    ///
    /// 条件改了还没有搜索时，先搜索。
    pub(in crate::app) fn step_from_field(&mut self, backwards: bool) {
        if self.global_stale() {
            self.run_global_search();
            return;
        }

        let focus = self.focus;
        self.next_result(backwards);
        self.set_focus(focus);
    }

    /// 处理替换输入框中的 `↩`：选中的是一处匹配时替换它并跳到下一处；没有选中匹配时只选中下一处，
    /// 再次执行才替换，使用户先看到再替换。
    ///
    /// 焦点留在替换输入框。
    pub(in crate::app) fn replace_from_field(&mut self) {
        if self.global_stale() {
            self.run_global_search();
            return;
        }

        let focus = self.focus;
        let selected = self.panels.global.selected_row();

        match selected.map(|i| (i, self.panels.global.rows()[i])) {
            Some((index, ResultRow::Match(..))) => {
                self.replace_row(index);

                // 替换后原位置上是下一处匹配；该文件的匹配都已替换时，
                // 原位置可能是下一个文件的文件行。
                match self.panels.global.selected_row() {
                    Some(i) if matches!(self.panels.global.rows()[i], ResultRow::Match(..)) => {
                        self.open_result(i, false, false);
                    }
                    Some(_) => self.next_result(false),
                    None => {}
                }
            }
            _ => self.next_result(false),
        }

        self.set_focus(focus);
    }

    /// 执行结果行菜单里的命令 `command`：作用于文件 `path` 的文件行（`m` 为 `None`），或其中
    /// 第 `m` 处匹配。
    ///
    /// 弹出菜单以后结果变了、这一行已经不在时什么也不做。
    pub(in crate::app) fn run_search_result_command(
        &mut self,
        command: MenuCommand,
        path: PathBuf,
        m: Option<usize>,
    ) {
        self.panels.global.selected = Some((path.clone(), m));
        let Some(index) = self.panels.global.selected_row() else {
            return;
        };
        match command {
            MenuCommand::OpenFiles => self.open_result(index, true, true),
            MenuCommand::CopyPath | MenuCommand::CopyRelativePath => {
                self.copy_path(&path, command == MenuCommand::CopyRelativePath);
            }
            MenuCommand::CopyFileName => self.copy_file_names(&[path]),
            MenuCommand::RevealInTree => {
                self.show_files();
                self.reveal_path(&path);
            }
            MenuCommand::Copy => self.copy_result_line(index),
            MenuCommand::ReplaceResult(_) => self.replace_row(index),
            MenuCommand::DismissResult => self.dismiss_row(index),
            MenuCommand::OpenSearchInEditor => self.open_search_results_in_editor(),
            _ => {}
        }
    }

    /// 把第 `index` 个结果行（匹配行）所在那一行的文字复制到剪贴板，不带行尾。
    ///
    /// 预览去掉了行首空白、可能截去两端，所以取原文：文件打开着时取文档里的（可能还没保存），
    /// 否则读磁盘上的文件；都取不到（超大文件、刚被删掉）时才用预览。
    fn copy_result_line(&mut self, index: usize) {
        let Some(&ResultRow::Match(f, m)) = self.panels.global.rows().get(index) else {
            return;
        };
        let file = &self.panels.global.engine.results[f];
        let found = &file.matches[m];
        let text = self
            .line_text(&file.path, found.line)
            .unwrap_or_else(|| found.preview.clone());
        self.set_clipboard(text, false);
        self.flash(t!("workspace-search-line-copied"));
    }

    /// 将当前全局搜索结果按文件与行号整理后打开到新的可编辑未命名标签页，便于二次搜索、编辑或保存。
    ///
    /// 已打开文档和较小的本地文件会读出完整行文（避免日志长行被侧栏预览截断），远端或超大文件
    /// 回退到预览文本，不阻塞界面线程。
    pub(in crate::app) fn open_search_results_in_editor(&mut self) {
        let engine = &self.panels.global.engine;
        if !engine.results.iter().any(|f| !f.matches.is_empty()) {
            return;
        }
        let query = self.panels.global.query.text().to_owned();
        let text = self.format_search_results(&query);
        let title = search_editor_title(&query);
        self.editor.open_untitled_with(&title, &text);
        self.set_focus(Focus::Editor);
        self.relayout();
        self.ensure_caret_visible();
        self.request_redraw();
    }

    /// 将当前全局搜索结果整理为按文件分组、行号右对齐的纯文本（同一行多处匹配仅输出一次）。
    fn format_search_results(&self, query: &str) -> String {
        use std::fmt::Write;

        const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
        const MAX_TOTAL_BYTES: u64 = 32 * 1024 * 1024;

        let engine = &self.panels.global.engine;
        let files = engine
            .results
            .iter()
            .filter(|f| !f.matches.is_empty())
            .count();
        let total: usize = engine.results.iter().map(|f| f.matches.len()).sum();
        let more = if engine.is_truncated() || engine.gave_up() || engine.remote_failed() {
            "+"
        } else {
            ""
        };
        let summary = t!(
            "workspace-search-summary",
            files = files,
            total = total,
            more = more
        );
        let mut out = String::new();
        let single = query.replace('\r', "").replace('\n', "↵");
        if single.is_empty() {
            let _ = writeln!(out, "# {summary}");
        } else {
            let _ = writeln!(out, "# {summary} — {single}");
        }
        let mut budget = MAX_TOTAL_BYTES;
        for file in &engine.results {
            if file.matches.is_empty() {
                continue;
            }
            out.push('\n');
            let _ = writeln!(out, "{}:", file.relative);
            let max_line = file.matches.last().map_or(1, |m| m.line + 1);
            let width = max_line.to_string().len().max(2);
            let open_rope = self
                .result_document(&file.path)
                .and_then(|doc| doc.text().rope());
            let disk_text = if open_rope.is_none()
                && untitled_id(&file.path).is_none()
                && !winc_backend::is_remote(&file.path)
            {
                winc_backend::fs::metadata(&file.path)
                    .ok()
                    .filter(|meta| meta.len <= MAX_FILE_BYTES && meta.len <= budget)
                    .and_then(|meta| {
                        let bytes = winc_backend::fs::read(&file.path).ok()?;
                        budget = budget.saturating_sub(meta.len);
                        Some(winc_editor::encoding::decode_unknown(&bytes).0)
                    })
            } else {
                None
            };
            let disk_lines: Option<Vec<&str>> = disk_text.as_deref().map(|t| t.lines().collect());
            let mut last_line = None;
            for m in &file.matches {
                if last_line == Some(m.line) {
                    continue;
                }
                last_line = Some(m.line);
                let line = if let Some(rope) = open_rope {
                    (m.line < rope.len_lines()).then(|| line_slice(rope, m.line).to_string())
                } else if let Some(lines) = &disk_lines {
                    lines.get(m.line).map(|s| (*s).to_owned())
                } else {
                    None
                };
                let text = line.as_deref().unwrap_or(&m.preview);
                let _ = writeln!(out, "  {:>width$}: {text}", m.line + 1);
            }
        }
        out
    }

    /// 返回文件 `path` 第 `line` 行（从 0 起）的文字，不带行尾；见 [`Self::copy_result_line`]。
    fn line_text(&self, path: &Path, line: usize) -> Option<String> {
        if let Some(doc) = self.result_document(path) {
            let rope = doc.text().rope()?;
            return (line < rope.len_lines()).then(|| line_slice(rope, line).to_string());
        }
        // 未命名文档的键不是路径，不读磁盘。
        if untitled_id(path).is_some() {
            return None;
        }
        let bytes = winc_backend::fs::read(path).ok()?;
        let (text, _) = winc_editor::encoding::decode_unknown(&bytes);
        text.lines().nth(line).map(str::to_owned)
    }

    /// 处理第 `index` 个结果行上悬停时出现的按钮 `action` 的点击。
    pub(in crate::app) fn press_row_action(&mut self, index: usize, action: RowAction) {
        match action {
            RowAction::Replace => self.replace_row(index),
            RowAction::Dismiss => self.dismiss_row(index),
        }
    }

    /// 返回侧栏中可依次用 `Tab` 切换的焦点：输入框，以及有结果时的结果列表。
    pub(super) fn panel_fields(&self) -> Vec<Focus> {
        let g = &self.panels.global;
        let mut fields = vec![Focus::GlobalQuery];

        if g.replace_open {
            fields.push(Focus::GlobalReplace);
        }

        if g.details_open {
            fields.extend([Focus::GlobalInclude, Focus::GlobalExclude]);
        }

        if !g.rows().is_empty() {
            fields.push(Focus::Results);
        }

        fields
    }

    /// 处理 `Tab` / `⇧Tab`：在面板的输入框和结果列表之间切换焦点。
    pub(in crate::app) fn cycle_panel_focus(&mut self, backwards: bool) {
        let fields = self.panel_fields();
        let at = fields.iter().position(|&f| f == self.focus).unwrap_or(0);
        let n = fields.len() as isize;
        let next = (at as isize + if backwards { -1 } else { 1 }).rem_euclid(n);
        self.set_focus(fields[next as usize]);

        if self.focus == Focus::Results && self.panels.global.selected.is_none() {
            self.panels.global.select_row(0);
        }

        self.ime.field_preedit.clear();
        self.reset_blink();
        self.request_redraw();
    }
}

/// 生成搜索结果标签页的标题：把多行查询压为单行，并在过长时截断。
fn search_editor_title(query: &str) -> String {
    const MAX_CHARS: usize = 24;
    let single = query.replace(['\r', '\n'], " ");
    let trimmed = single.trim();
    if trimmed.is_empty() {
        return t!("workspace-sidebar-search").to_owned();
    }
    let mut chars = trimmed.chars();
    let short: String = chars.by_ref().take(MAX_CHARS).collect();
    let shown = if chars.next().is_some() {
        format!("{short}…")
    } else {
        short
    };
    t!("workspace-search-editor-title", query = shown)
}

#[cfg(test)]
#[test]
fn open_search_results_in_editor_preserves_full_lines_and_deduplicates_matches() {
    use winc_editor::{FileResult, LineMatch};

    let dir = tempfile::tempdir().unwrap();
    let app_log = dir.path().join("app.log");
    let long_tail = format!("{} status=500", "x".repeat(200));
    let full_line = format!("ERROR: upstream ERROR {long_tail}");
    std::fs::write(&app_log, format!("{}{full_line}\n", "\n".repeat(11))).unwrap();

    let mut app = App::for_test(
        winc_editor::Editor::default(),
        winc_config::Config::default(),
    );
    app.panels.global.query.set_text("ERROR");
    app.panels.global.engine.results = vec![
        FileResult {
            path: app_log,
            relative: "logs/app.log".into(),
            matches: vec![
                LineMatch {
                    line: 11,
                    cols: 0..5,
                    preview: "ERROR: upstream ERROR xxx…".into(),
                    highlight: 0..5,
                },
                LineMatch {
                    line: 11,
                    cols: 16..21,
                    preview: "ERROR: upstream ERROR xxx…".into(),
                    highlight: 16..21,
                },
            ],
            lossy: false,
        },
        FileResult {
            path: dir.path().join("missing.log"),
            relative: "logs/missing.log".into(),
            matches: vec![LineMatch {
                line: 4,
                cols: 0..5,
                preview: "ERROR: fallback preview".into(),
                highlight: 0..5,
            }],
            lossy: false,
        },
    ];

    app.open_search_results_in_editor();
    let doc = app.editor.active().unwrap();
    assert!(!doc.readonly);
    assert!(!doc.is_dirty());
    assert_eq!(
        doc.name(),
        t!("workspace-search-editor-title", query = "ERROR")
    );
    let summary = t!(
        "workspace-search-summary",
        files = 2usize,
        total = 3usize,
        more = ""
    );
    let text = doc.text().substring(0, doc.text().end_pos());
    assert_eq!(
        text,
        format!(
            "# {summary} — ERROR\n\nlogs/app.log:\n  12: {full_line}\n\nlogs/missing.log:\n   5: ERROR: fallback preview\n"
        )
    );
}
