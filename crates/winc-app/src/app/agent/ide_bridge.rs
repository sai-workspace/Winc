//! Winc IDE 深度融合桥接：
//! 1. 提取当前活跃文件、选中代码与 LSP 诊断快照生成上下文胶囊；
//! 2. 联动原生 `DiffView` 打开 Agent 的 `ToolDiff` 与累计改动；
//! 3. 代码块一键复制 / 插入活跃编辑器；
//! 4. 工具写盘后自动唤醒 `reread` 与 Git 状态刷新；
//! 5. Cursor 风格 `Ctrl/Cmd+K` 编辑器内联快速编辑浮条与直达编辑流。

use std::path::PathBuf;

use winc_agent::acp::ToolDiff;
use winc_core::Lines;
use winc_editor::Command;
use winc_editor::diff_view::{DiffSide, DiffView};
use winc_lsp::Severity;
use winc_preview::image::Pixels;

use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// 对话输入器中用户或编辑器附加的结构化上下文胶囊。
#[derive(Debug, Clone)]
pub(crate) struct AttachedContext {
    pub(crate) label: String,
    pub(crate) line_range: Option<(usize, usize)>,
    pub(crate) body: String,
    pub(crate) kind: AttachedContextKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttachedContextKind {
    File,
    Selection,
    Diagnostics,
}

/// 附加到 Agent 输入栏的图片预览与编码载荷（保留 TUI 风格 `[图片 #N]` 占位标记与可选原始路径）。
#[derive(Clone)]
pub(crate) struct AttachedImage {
    pub(crate) label: String,
    pub(crate) mime_type: String,
    pub(crate) base64_data: String,
    pub(crate) source_path: Option<PathBuf>,
    pub(crate) thumb: Option<Pixels>,
}

/// 编辑器内联快速编辑（`Cmd/Ctrl+K`）状态。
pub(crate) struct InlineEditState {
    pub(crate) input: TextField,
    pub(crate) file_path: Option<PathBuf>,
    pub(crate) file_label: String,
    pub(crate) start_line: usize,
    pub(crate) end_line: usize,
    pub(crate) original_text: String,
    pub(crate) status_hint: String,
}

impl App {
    /// 读取当前焦点的活跃文件名称与选区行范围摘要，用于输入栏自适应上下文芯片。
    pub(crate) fn active_editor_context_badge(&self) -> Option<(String, usize)> {
        let doc = self.editor.active()?;
        if !doc.shows_text() {
            return None;
        }
        let name = doc
            .path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("未命名")
            .to_string();
        let text = doc.text();
        let (from, to) = (doc.selection.from(), doc.selection.to());
        let l1 = text.line_of(from) + 1;
        let l2 = text.line_of(to) + 1;
        let diag_count = doc
            .lsp_diagnostics(0..usize::MAX)
            .filter(|(_, d)| matches!(d.severity, Some(Severity::Error | Severity::Warning)))
            .count();
        let label = if from != to {
            format!("{name}:{l1}-{l2}")
        } else {
            format!("{name}:{l1}")
        };
        Some((label, diag_count))
    }

    /// 将当前活跃文档或选区捕获为可删除的上下文胶囊并加入输入器。
    pub(crate) fn attach_active_editor_context(&mut self) {
        let Some(doc) = self.editor.active() else {
            self.agent.push_toast("当前没有打开文本文件", true);
            return;
        };
        if !doc.shows_text() {
            self.agent.push_toast("当前标签页不支持文本上下文提取", true);
            return;
        }
        let path = doc.path.clone();
        let rel = path
            .as_deref()
            .and_then(|p| self.relative_path(p))
            .or_else(|| path.as_deref().map(|p| p.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "untitled".into());
        let text = doc.text();
        let (from, to) = (doc.selection.from(), doc.selection.to());
        let (body, kind, lines, label) = if from != to {
            let l1 = text.line_of(from) + 1;
            let l2 = text.line_of(to) + 1;
            let snippet = text
                .rope()
                .map(|r| {
                    let chars = r.len_chars();
                    r.slice(from.min(chars)..to.min(chars)).to_string()
                })
                .unwrap_or_default();
            (
                snippet,
                AttachedContextKind::Selection,
                Some((l1, l2)),
                format!("{rel}:{l1}-{l2}"),
            )
        } else {
            let l1 = text.line_of(from) + 1;
            let total = text.line_count();
            let lo = l1.saturating_sub(40).max(1);
            let hi = (l1 + 40).min(total.max(1));
            let mut buf = String::new();
            for line_idx in (lo - 1)..hi {
                buf.push_str(&text.line_content(line_idx).slice().to_string());
                buf.push('\n');
            }
            (
                buf,
                AttachedContextKind::File,
                Some((lo, hi)),
                format!("{rel}:{l1}"),
            )
        };
        self.agent.attached_contexts.retain(|c| c.label != label);
        self.agent.attached_contexts.push(AttachedContext {
            label,
            line_range: lines,
            body,
            kind,
        });
        self.open_agent();
        self.request_redraw();
    }

    /// 采集当前文档的 LSP 诊断错误与警告摘要附加给 Agent，并触发诊断修复对话。
    pub(crate) fn send_active_diagnostics_to_agent(&mut self) {
        let Some(doc) = self.editor.active() else {
            return;
        };
        let path = doc.path.clone();
        let rel = path
            .as_deref()
            .and_then(|p| self.relative_path(p))
            .unwrap_or_else(|| "当前文件".into());
        let text = doc.text();
        let mut lines_out = Vec::new();
        for (range, diag) in doc.lsp_diagnostics(0..usize::MAX) {
            let sev = match diag.severity {
                Some(Severity::Error) => "ERROR",
                Some(Severity::Warning) => "WARN",
                Some(Severity::Information) => "INFO",
                Some(Severity::Hint) | None => continue,
            };
            let line_no = text.line_of(range.start) + 1;
            lines_out.push(format!("[{sev}] {rel}:{line_no}: {}", diag.message));
            if lines_out.len() >= 24 {
                break;
            }
        }
        if lines_out.is_empty() {
            self.agent.push_toast("当前文件暂无 LSP 错误或警告诊断", false);
            return;
        }
        let diag_body = lines_out.join("\n");
        self.agent.attached_contexts.push(AttachedContext {
            label: format!("LSP 诊断 ({})", lines_out.len()),
            line_range: None,
            body: diag_body,
            kind: AttachedContextKind::Diagnostics,
        });
        self.open_agent();
        self.agent
            .composer
            .set_text("请分析并修复上述 LSP 诊断问题。");
        self.on_agent_composer_changed();
    }

    /// 一键将编辑器选区发送到 Agent 并聚焦输入器（`SendSelectionToAgent`）。
    pub(crate) fn send_selection_to_agent(&mut self) {
        self.attach_active_editor_context();
    }

    /// 组装最终发送给后端模型的消息正文与用于用户消息气泡展示的富文案（保留引用文件、选区与诊断标记）。
    ///
    /// 参数:
    /// - `user_text`: 用户在输入框中输入的原始正文（允许为空）
    ///
    /// 返回:
    /// - `(模型发送正文, 用户气泡展示文案)`
    pub(crate) fn build_prompt_and_display_with_attachments(
        &mut self,
        user_text: &str,
    ) -> (String, String) {
        let mut blocks = Vec::new();
        let mut display_refs = Vec::new();
        let attached = std::mem::take(&mut self.agent.attached_contexts);

        // 1. 组装后端 XML 上下文块，并同步保留人类可读且可供气泡胶囊渲染的引用标记
        for ctx in attached {
            let tag = match ctx.kind {
                AttachedContextKind::Selection => "selection",
                AttachedContextKind::File => "file_context",
                AttachedContextKind::Diagnostics => "lsp_diagnostics",
            };
            let range_attr = ctx
                .line_range
                .map(|(a, b)| format!(" lines=\"{a}-{b}\""))
                .unwrap_or_default();
            blocks.push(format!(
                "<{tag} ref=\"{}\"{range_attr}>\n{}\n</{tag}>",
                ctx.label,
                ctx.body.trim_end()
            ));

            let ref_token = match ctx.kind {
                AttachedContextKind::Selection | AttachedContextKind::File => {
                    let clean = ctx.label.trim();
                    if clean.chars().any(char::is_whitespace) {
                        format!("@\"{clean}\"")
                    } else {
                        format!("@{clean}")
                    }
                }
                AttachedContextKind::Diagnostics => format!("[{}]", ctx.label.trim()),
            };
            if !ref_token.is_empty() && !user_text.contains(&ref_token) {
                display_refs.push(ref_token);
            }
        }

        // 2. 若未手动附加胶囊且开启自动附带当前文件，向后端补充光标位置上下文（不污染用户展示气泡）
        if blocks.is_empty()
            && self.agent.auto_attach_active
            && let Some(doc) = self.editor.active()
            && doc.shows_text()
            && let Some(path) = doc.path.as_deref()
        {
            let text = doc.text();
            let line = text.line_of(doc.selection.head) + 1;
            let rel = self
                .relative_path(path)
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            if !user_text.contains(&rel) {
                blocks.push(format!(
                    "<active_editor file=\"{rel}\" cursor_line=\"{line}\" />"
                ));
            }
        }

        let prompt_body = if blocks.is_empty() {
            user_text.to_string()
        } else if user_text.trim().is_empty() {
            blocks.join("\n")
        } else {
            format!("{}\n\n{user_text}", blocks.join("\n"))
        };

        let display_text = if display_refs.is_empty() {
            user_text.to_string()
        } else if user_text.trim().is_empty() {
            display_refs.join(" ")
        } else {
            format!("{}\n{user_text}", display_refs.join(" "))
        };

        (prompt_body, display_text)
    }

    /// 使用 Winc 原生并排差异视图打开 Agent 工具返回的 `ToolDiff`。
    pub(crate) fn open_agent_diff(&mut self, diff: &ToolDiff) {
        if self.agent.open && self.agent.maximized {
            self.agent.maximized = false;
            self.state.agent_maximized = false;
        }
        let path_buf = PathBuf::from(&diff.path);
        let name = path_buf
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&diff.path)
            .to_owned();
        let language = winc_syntax::detect(&name);
        let old_side = DiffSide::new("修改前", &diff.old_text, None, language);
        let new_side = DiffSide::new("修改后", &diff.new_text, Some(path_buf), language);
        let view = DiffView::new(old_side, new_side);
        self.show_compare(&format!("Agent · {name}"), view);
    }

    /// 在 Winc 主编辑器打开 Agent 引用路径并定位至指定行。
    pub(crate) fn open_agent_location(&mut self, raw_path: &str, line_1based: Option<usize>) {
        if self.agent.open && self.agent.maximized {
            self.agent.maximized = false;
            self.state.agent_maximized = false;
        }
        let candidate = super::path_links::expand_tilde_path(raw_path);
        let path = if candidate.is_absolute() {
            candidate
        } else {
            PathBuf::from(self.agent_cwd()).join(candidate)
        };
        #[allow(
            clippy::disallowed_methods,
            reason = "Agent 本地路径跳转在非文件场景下判断目录以便调用本机文件管理器"
        )]
        if path.is_dir() {
            self.reveal_in_file_manager(&path);
            return;
        }
        if !self.may_be_file(&path) {
            self.flash(format!("无法定位文件：{}", path.display()));
            return;
        }
        if let Some(line1) = line_1based {
            let line0 = line1.saturating_sub(1);
            self.open_path_then(&path, move |app| {
                let Some(doc) = app.editor.active() else {
                    return;
                };
                let text = doc.text();
                let line = line0.min(text.line_count().saturating_sub(1));
                let pos = text.line_col_to_pos(line, 0);
                app.focus = Focus::Editor;
                app.scroll_to_line(line, 0.35, false);
                app.select(pos, pos);
            });
        } else {
            self.open_path(&path);
            self.focus = Focus::Editor;
        }
    }

    /// 使用系统默认浏览器打开 Agent 搜索卡片中记录的第 `idx` 条网页链接（仅放行 `http`/`https`）。
    ///
    /// 参数:
    /// - `idx`: `app.hits.agent.url_targets` 中的链接下标
    pub(crate) fn open_agent_url_target(&mut self, idx: usize) {
        let Some(url) = self.hits.agent.url_targets.get(idx).cloned() else {
            return;
        };
        if let Err(err) = crate::system::open_url(&url) {
            self.agent.push_toast(format!("无法打开网页链接：{err}"), true);
            self.request_redraw();
        }
    }

    /// 复制 Agent 代码块文本或消息正文到系统剪贴板。
    pub(crate) fn copy_agent_text(&mut self, text: &str) {
        let _ = self.clipboard.set_text(text.to_string(), false);
        self.agent.push_toast("已复制代码到剪贴板", false);
        self.request_redraw();
    }

    /// 将 Agent 回复的代码片段直接插入（或替换选区）到当前活跃编辑器光标处。
    pub(crate) fn insert_code_into_active_editor(&mut self, code: &str) {
        if self.editor.active().is_none_or(|d| !d.shows_text()) {
            self.agent.push_toast("请先在左侧编辑器打开目标文本文件", true);
            return;
        }
        if self.agent.open && self.agent.maximized {
            self.agent.maximized = false;
            self.state.agent_maximized = false;
            self.relayout();
        }
        self.focus = Focus::Editor;
        self.run(Command::Insert(code.to_string()));
        self.agent.push_toast("已插入当前编辑器光标处", false);
        self.request_redraw();
    }

    /// Agent 修改工作区磁盘文件后唤醒 Winc 自动重载未脏文档、刷新路径链接探测并更新 Git 改动状态。
    pub(crate) fn sync_agent_workspace_changes(&mut self) {
        self.agent.markdown_cache.bump_probe_epoch();
        self.files_changed();
        self.request_redraw();
    }

    /// 在当前编辑器打开 Cursor 风格 `Ctrl/Cmd+K` 内联快速编辑提示条。
    pub(crate) fn open_agent_inline_edit(&mut self) {
        let Some(doc) = self.editor.active() else {
            self.flash("请先打开要内联修改的文本文件");
            return;
        };
        if !doc.shows_text() {
            return;
        }
        let text = doc.text();
        let (from, to) = (doc.selection.from(), doc.selection.to());
        let l1 = text.line_of(from) + 1;
        let l2 = text.line_of(to) + 1;
        let snippet = if from != to {
            text.rope()
                .map(|r| {
                    let c = r.len_chars();
                    r.slice(from.min(c)..to.min(c)).to_string()
                })
                .unwrap_or_default()
        } else {
            text.line_content(text.line_of(from)).slice().to_string()
        };
        let file_label = doc
            .path
            .as_deref()
            .and_then(|p| self.relative_path(p))
            .unwrap_or_else(|| "当前文件".into());

        let mut input = TextField::default();
        input.set_text("");
        self.agent.inline_edit = Some(InlineEditState {
            input,
            file_path: doc.path.clone(),
            file_label,
            start_line: l1,
            end_line: l2,
            original_text: snippet,
            status_hint: format!("第 {l1}-{l2} 行 · 输入修改指令，Enter 交给 Agent 直接重构"),
        });
        self.focus = Focus::Agent(super::AgentFocus::InlineEdit);
        self.reset_blink();
        self.request_redraw();
    }

    /// 提交编辑器内联编辑指令（`Ctrl/Cmd+K`），附加精准文件行号并唤醒 Agent 执行文件修改。
    pub(crate) fn submit_agent_inline_edit(&mut self) {
        let Some(state) = self.agent.inline_edit.take() else {
            return;
        };
        let instruction = state.input.text().trim().to_string();
        if instruction.is_empty() {
            self.focus = Focus::Editor;
            self.request_redraw();
            return;
        }
        let target_ref = state
            .file_path
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or(state.file_label.clone());
        let prompt = format!(
            "[Inline Edit Request]\n目标文件: `{target_ref}` (第 {}-{} 行)\n选区源码:\n```\n{}\n```\n请直接只针对该目标范围完成以下修改，并简洁说明改动：\n{}",
            state.start_line,
            state.end_line,
            state.original_text.trim_end(),
            instruction
        );
        self.open_agent();
        self.send_or_queue_agent_prompt(
            prompt,
            format!("Inline Edit `{}`:{}-{}: {}", state.file_label, state.start_line, state.end_line, instruction),
            Vec::new(),
        );
    }

    /// 取消并关闭编辑器内联编辑浮条（`Esc`）。
    pub(crate) fn close_agent_inline_edit(&mut self) {
        if self.agent.inline_edit.take().is_some() {
            self.focus = Focus::Editor;
            self.request_redraw();
        }
    }
}
