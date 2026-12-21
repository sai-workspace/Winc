//! 【Winc Agent】【时间线与图片右键指令执行】承接助手正文、代码块、用户气泡、工具卡片、
//! 文件/差异链接、思考过程、通知/报错卡片、各类图片与整段对话 Markdown 导出的执行逻辑。

use std::path::PathBuf;

use winc_agent::transcript::{Entry, EntryKind};

use super::{AgentImageMenuSource, AgentMenuCommand, AgentMenuTarget};
use crate::app::agent::composer_atoms::materialize_image_for_view;
use crate::app::agent::image_viewer::ImageViewerHit;
use crate::app::agent::{AgentFocus, AgentHit, AgentModal};
use crate::app::input::context_menu::MenuCommand;
use crate::app::{App, Focus};

/// 提炼工具调用卡片最有价值的输入文本（优先命令字符串或 Code Mode JS 代码，其次原始参数 JSON）。
///
/// 参数:
/// - `entry`: 工具条目
///
/// 返回:
/// - 非空时返回可复制的命令/参数文本
pub(super) fn extract_tool_input_text(entry: &Entry) -> Option<String> {
    let EntryKind::Tool {
        title, raw_input, ..
    } = &entry.kind
    else {
        return None;
    };
    if let Some(v) = raw_input {
        for key in ["code", "command", "cmd", "script", "pattern", "query", "url"] {
            if let Some(s) = v.get(key).and_then(|x| x.as_str())
                && !s.trim().is_empty()
            {
                return Some(s.to_owned());
            }
        }
        if let Ok(pretty) = serde_json::to_string_pretty(v)
            && !pretty.trim().is_empty()
            && pretty != "null"
        {
            return Some(pretty);
        }
    }
    (!title.trim().is_empty()).then(|| title.clone())
}

/// 提炼工具调用卡片关联的主要本地文件路径（优先 diffs 首路径，其次 `raw_input` 路径字段）。
///
/// 参数:
/// - `entry`: 工具条目
///
/// 返回:
/// - 存在路径时返回路径字符串
pub(super) fn extract_tool_primary_path(entry: &Entry) -> Option<String> {
    let EntryKind::Tool {
        raw_input, diffs, ..
    } = &entry.kind
    else {
        return None;
    };
    if let Some(first) = diffs.first()
        && !first.path.trim().is_empty()
    {
        return Some(first.path.clone());
    }
    if let Some(v) = raw_input {
        for key in [
            "file_path",
            "path",
            "target_file",
            "filepath",
            "file",
            "directory",
        ] {
            if let Some(s) = v.get(key).and_then(|x| x.as_str())
                && !s.trim().is_empty()
            {
                return Some(s.to_owned());
            }
        }
    }
    None
}

/// 解析图片右键目标对应的元数据 `(本地路径, MIME 类型, Base64 数据)`。
fn resolve_image_meta(
    app: &App,
    src: AgentImageMenuSource,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    match src {
        AgentImageMenuSource::UserBubble(eid, idx) => {
            let entry = app.agent.transcript.entries.iter().find(|e| e.id == eid)?;
            let EntryKind::User { images, .. } = &entry.kind else {
                return None;
            };
            let img = images.get(idx)?;
            Some((img.path.clone(), img.mime_type.clone(), img.base64_data.clone()))
        }
        AgentImageMenuSource::Inline(idx) => {
            let key = app.hits.agent.image_keys.get(idx)?;
            // 从时间线工具图片中匹配对应的缓存键（优先精确 path，其次 `entry:id:img:i`）
            for entry in &app.agent.transcript.entries {
                if let EntryKind::Tool { images, .. } = &entry.kind {
                    for (i, img) in images.iter().enumerate() {
                        let k = img
                            .path
                            .clone()
                            .unwrap_or_else(|| format!("entry:{}:img:{i}", entry.id));
                        if &k == key {
                            return Some((
                                img.path.clone(),
                                img.mime_type.clone(),
                                img.base64_data.clone(),
                            ));
                        }
                    }
                }
            }
            let pb = PathBuf::from(key);
            #[allow(clippy::disallowed_methods, reason = "Agent 内联图片仅位于本机路径或临时缓存")]
            let is_local_file = pb.is_file();
            is_local_file.then(|| (Some(key.clone()), None, None))
        }
        AgentImageMenuSource::Composer(idx) => {
            let img = app.agent.attached_images.get(idx)?;
            Some((
                img.source_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                Some(img.mime_type.clone()),
                Some(img.base64_data.clone()),
            ))
        }
        AgentImageMenuSource::HistoryEdit(idx) => {
            let st = app.agent.history_edit.as_ref()?;
            let img = st.images.get(idx)?;
            Some((
                img.source_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                Some(img.mime_type.clone()),
                Some(img.base64_data.clone()),
            ))
        }
        AgentImageMenuSource::Viewer => {
            let Some(AgentModal::ImageViewer(st)) = &app.agent.modal else {
                return None;
            };
            Some((
                st.source_path.as_ref().map(|p| p.to_string_lossy().into_owned()),
                st.mime_type.clone(),
                st.base64_data.clone(),
            ))
        }
    }
}

/// 判断目标图片是否带有磁盘本地文件路径（用于决定「显示位置 / 复制路径」启用态）。
pub(super) fn image_has_local_path(app: &App, src: AgentImageMenuSource) -> bool {
    resolve_image_meta(app, src)
        .and_then(|(path, _, _)| path)
        .is_some_and(|p| !p.trim().is_empty())
}

impl App {
    /// 执行时间线内容区、卡片、文件引用与图片右键命令。
    ///
    /// 参数:
    /// - `target`: 命中的时间线或图片目标
    /// - `command`: 用户选中的右键命令
    pub(super) fn run_agent_timeline_context_command(
        &mut self,
        target: AgentMenuTarget,
        command: MenuCommand,
    ) {
        match target {
            AgentMenuTarget::AssistantText { entry_id, code_id } => {
                self.run_assistant_text_menu(entry_id, code_id, command);
            }
            AgentMenuTarget::UserMessage {
                entry_id,
                from_sticky,
            } => self.run_user_message_menu(entry_id, from_sticky, command),
            AgentMenuTarget::ToolCard { entry_id } => {
                self.run_tool_card_menu(entry_id, command);
            }
            AgentMenuTarget::FileRef {
                path,
                line,
                diff_idx,
            } => self.run_file_ref_menu(&path, line, diff_idx, command),
            AgentMenuTarget::WebLink { url, entry_id } => {
                self.run_web_link_menu(&url, entry_id, command);
            }
            AgentMenuTarget::Thought { entry_id } => {
                self.run_thought_menu(entry_id, command);
            }
            AgentMenuTarget::Notice { entry_id, .. } => {
                self.run_notice_menu(entry_id, command);
            }
            AgentMenuTarget::Image(src) => self.run_image_menu(src, command),
            AgentMenuTarget::TimelineBlank => self.run_timeline_blank_menu(command),
            _ => {}
        }
    }

    /// 执行助手正文与代码块右键命令。
    fn run_assistant_text_menu(
        &mut self,
        entry_id: Option<u64>,
        code_id: Option<u64>,
        command: MenuCommand,
    ) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Copy => {
                let _ = self.copy_agent_text_selection();
            }
            Global::SelectAll => {
                if let Some(eid) = entry_id
                    && let Some(cached) = self.agent.markdown_cache.entries.get(&eid)
                    && cached.total_chars > 0
                {
                    self.agent.text_selection = Some(
                        crate::app::agent::text_select::AgentTextSelection {
                            anchor: crate::app::agent::text_select::AssistantTextPos {
                                entry_id: eid,
                                char_offset: 0,
                            },
                            head: crate::app::agent::text_select::AssistantTextPos {
                                entry_id: eid,
                                char_offset: cached.total_chars,
                            },
                        },
                    );
                    self.request_redraw();
                } else {
                    let _ = self.select_all_agent_assistant_entry();
                }
            }
            Global::Agent(Cmd::CopyFullReply) => {
                if let Some(text) = entry_id.and_then(|id| self.resolve_entry_text(id)) {
                    self.copy_agent_text(&text);
                }
            }
            Global::Agent(Cmd::QuoteToComposer) => {
                let source = self
                    .agent_selected_text()
                    .or_else(|| entry_id.and_then(|id| self.resolve_entry_text(id)));
                if let Some(raw) = source {
                    let quoted = raw
                        .trim()
                        .lines()
                        .take(12)
                        .map(|l| format!("> {l}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    self.append_text_to_composer(&format!("{quoted}\n\n"));
                }
            }
            Global::Agent(Cmd::CopyCodeBlock) => {
                if let Some(cid) = code_id
                    && let Some(code) = self.hits.agent.code_text(cid)
                {
                    self.copy_agent_text(&code);
                }
            }
            Global::Agent(Cmd::InsertCodeBlock) => {
                if let Some(cid) = code_id
                    && let Some(code) = self.hits.agent.code_text(cid)
                {
                    self.insert_code_into_active_editor(&code);
                }
            }
            Global::Agent(Cmd::CopyTranscript) => self.copy_full_transcript_markdown(),
            Global::Agent(Cmd::ScrollToBottom) => self.scroll_agent_timeline_to_bottom(),
            _ => {}
        }
    }

    /// 执行用户消息气泡与顶部吸顶栏右键命令。
    fn run_user_message_menu(
        &mut self,
        entry_id: u64,
        from_sticky: bool,
        command: MenuCommand,
    ) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::JumpToPrompt) if from_sticky => {
                self.jump_to_agent_sticky_prompt();
            }
            Global::Agent(Cmd::CopyUserMessage) => {
                let text = self
                    .resolve_entry_text(entry_id)
                    .or_else(|| from_sticky.then(|| self.hits.agent.sticky_prompt_text.clone()).flatten());
                if let Some(text) = text {
                    self.copy_agent_text(&text);
                }
            }
            Global::Agent(Cmd::EditUserMessage) => {
                if self.can_edit_agent_history() && entry_id > 0 {
                    self.begin_agent_history_edit(entry_id);
                }
            }
            Global::Agent(Cmd::ReuseToComposer) => {
                let text = self
                    .resolve_entry_text(entry_id)
                    .or_else(|| from_sticky.then(|| self.hits.agent.sticky_prompt_text.clone()).flatten());
                if let Some(text) = text {
                    self.agent.composer.set_text(&text);
                    self.agent.composer.set_caret(text.len(), false);
                    self.on_agent_composer_changed();
                    self.focus = Focus::Agent(AgentFocus::Composer);
                    self.request_redraw();
                }
            }
            Global::Agent(Cmd::ToggleExpand) => {
                self.handle_agent_hit_click(AgentHit::UserBubbleToggle(entry_id), 0.0, 0.0);
            }
            _ => {}
        }
    }

    /// 执行工具调用卡片右键命令。
    fn run_tool_card_menu(&mut self, entry_id: u64, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        let entry = self
            .agent
            .transcript
            .entries
            .iter()
            .find(|e| e.id == entry_id)
            .cloned();
        let Some(entry) = entry else {
            return;
        };

        match command {
            Global::Agent(Cmd::ToggleExpand) => {
                self.handle_agent_hit_click(AgentHit::ToolToggle(entry_id), 0.0, 0.0);
            }
            Global::Agent(Cmd::CopyToolInput) => {
                if let Some(text) = extract_tool_input_text(&entry) {
                    self.copy_agent_text(&text);
                }
            }
            Global::Agent(Cmd::CopyToolOutput) => {
                if let EntryKind::Tool { output, .. } = &entry.kind
                    && !output.trim().is_empty()
                {
                    self.copy_agent_text(output);
                }
            }
            Global::Agent(Cmd::OpenToolDiff) => {
                if let EntryKind::Tool { diffs, .. } = &entry.kind
                    && let Some(first) = diffs.first()
                {
                    self.open_agent_diff(first);
                }
            }
            Global::Agent(Cmd::OpenToolFile) => {
                if let Some(path) = extract_tool_primary_path(&entry) {
                    self.open_agent_location(&path, None);
                }
            }
            Global::Agent(Cmd::AttachFileToComposer) => {
                if let Some(path) = extract_tool_primary_path(&entry) {
                    let resolved = self.resolve_agent_path(&path);
                    self.attach_agent_file_or_image(&resolved);
                }
            }
            Global::CopyPath => {
                if let Some(path) = extract_tool_primary_path(&entry) {
                    self.copy_agent_text(&path);
                }
            }
            Global::Reveal => {
                if let Some(path) = extract_tool_primary_path(&entry) {
                    let resolved = self.resolve_agent_path(&path);
                    self.reveal_in_file_manager(&resolved);
                }
            }
            _ => {}
        }
    }

    /// 执行文件跳转链接与改动差异行右键命令。
    fn run_file_ref_menu(
        &mut self,
        path: &str,
        line: Option<usize>,
        diff_idx: Option<usize>,
        command: MenuCommand,
    ) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::OpenToolDiff) => {
                if let Some(idx) = diff_idx
                    && let Some(diff) = self.hits.agent.tool_diffs.get(idx).cloned()
                {
                    self.open_agent_diff(&diff);
                }
            }
            Global::Agent(Cmd::OpenToolFile) => self.open_agent_location(path, line),
            Global::OpenWithDefaultApp => {
                let resolved = self.resolve_agent_path(path);
                self.open_with_default_app(&resolved);
            }
            Global::Agent(Cmd::AttachFileToComposer) => {
                let resolved = self.resolve_agent_path(path);
                self.attach_agent_file_or_image(&resolved);
            }
            Global::CopyPath => {
                let resolved = self.resolve_agent_path(path);
                self.copy_path(&resolved, false);
            }
            Global::CopyRelativePath => {
                let resolved = self.resolve_agent_path(path);
                if self.relative_path(&resolved).is_some() {
                    self.copy_path(&resolved, true);
                } else {
                    let cwd = self.agent_cwd();
                    if !cwd.trim().is_empty()
                        && let Ok(rel) = resolved.strip_prefix(&cwd)
                    {
                        let rel_str = rel.to_string_lossy().replace('\\', "/");
                        self.set_clipboard(rel_str, false);
                        self.flash(winc_i18n::t!("menu-copied-relative-path"));
                    }
                }
            }
            Global::RevealInTree => {
                let resolved = self.resolve_agent_path(path);
                self.show_files();
                self.reveal_path(&resolved);
            }
            Global::Reveal => {
                let resolved = self.resolve_agent_path(path);
                self.reveal_in_file_manager(&resolved);
            }
            _ => {}
        }
    }

    /// 执行网络搜索外链右键菜单命令（默认浏览器打开、复制链接、复制原始搜索输出）。
    fn run_web_link_menu(&mut self, url: &str, entry_id: Option<u64>, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::OpenWithDefaultApp => {
                if let Err(err) = crate::system::open_url(url) {
                    self.agent.push_toast(format!("无法打开网页链接：{err}"), true);
                    self.request_redraw();
                }
            }
            Global::CopyLinkUrl => {
                self.set_clipboard(url.to_owned(), false);
                self.agent.push_toast("已复制链接地址", false);
                self.request_redraw();
            }
            Global::Agent(Cmd::CopyToolOutput) => {
                if let Some(eid) = entry_id {
                    self.run_tool_card_menu(eid, command);
                }
            }
            _ => {}
        }
    }

    /// 执行思考过程条与展开正文右键命令。
    fn run_thought_menu(&mut self, entry_id: u64, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::ToggleExpand) => {
                self.handle_agent_hit_click(AgentHit::ThoughtToggle(entry_id), 0.0, 0.0);
            }
            Global::Agent(Cmd::CopyThought) => {
                if let Some(text) = self.resolve_entry_text(entry_id) {
                    self.copy_agent_text(&text);
                }
            }
            _ => {}
        }
    }

    /// 执行系统通知与错误提示卡片右键命令。
    fn run_notice_menu(&mut self, entry_id: u64, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::CopyNotice) => {
                if let Some(text) = self.resolve_entry_text(entry_id) {
                    self.copy_agent_text(&text);
                }
            }
            Global::Agent(Cmd::AskAgentFixError) => {
                if let Some(text) = self.resolve_entry_text(entry_id) {
                    let prompt = format!("请帮助排查并解决以下报错：\n```\n{}\n```", text.trim());
                    self.agent.composer.set_text(&prompt);
                    self.agent.composer.set_caret(prompt.len(), false);
                    self.on_agent_composer_changed();
                    self.focus = Focus::Agent(AgentFocus::Composer);
                    self.request_redraw();
                }
            }
            _ => {}
        }
    }

    /// 执行各类图片缩略图与内置图片查看器右键命令。
    fn run_image_menu(&mut self, src: AgentImageMenuSource, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::ViewImage) => match src {
                AgentImageMenuSource::UserBubble(eid, idx) => {
                    self.handle_agent_hit_click(AgentHit::UserImageOpen(eid, idx), 0.0, 0.0);
                }
                AgentImageMenuSource::Inline(idx) => {
                    self.handle_agent_hit_click(AgentHit::ImagePreview(idx), 0.0, 0.0);
                }
                AgentImageMenuSource::Composer(idx) => {
                    self.handle_agent_hit_click(AgentHit::ComposerPreviewImage(idx), 0.0, 0.0);
                }
                AgentImageMenuSource::HistoryEdit(idx) => {
                    self.handle_agent_hit_click(AgentHit::HistoryEditPreviewImage(idx), 0.0, 0.0);
                }
                AgentImageMenuSource::Viewer => {}
            },
            Global::CopyImage => {
                if let Some((path, mime, b64)) = resolve_image_meta(self, src) {
                    match materialize_image_for_view(
                        path.as_deref(),
                        mime.as_deref(),
                        b64.as_deref(),
                    ) {
                        Ok(file) => {
                            self.copy_image_file(file);
                            self.agent.push_toast("正在复制图片到剪贴板", false);
                        }
                        Err(err) => self.agent.push_toast(err, true),
                    }
                    self.request_redraw();
                }
            }
            Global::OpenWithDefaultApp => {
                if let Some((path, mime, b64)) = resolve_image_meta(self, src) {
                    match materialize_image_for_view(
                        path.as_deref(),
                        mime.as_deref(),
                        b64.as_deref(),
                    ) {
                        Ok(file) => self.open_with_default_app(&file),
                        Err(err) => self.agent.push_toast(err, true),
                    }
                    self.request_redraw();
                }
            }
            Global::Reveal => {
                if let Some((Some(path), _, _)) = resolve_image_meta(self, src) {
                    self.reveal_in_file_manager(&PathBuf::from(path));
                }
            }
            Global::CopyPath => {
                if let Some((Some(path), _, _)) = resolve_image_meta(self, src) {
                    self.copy_agent_text(&path);
                }
            }
            Global::Agent(Cmd::RemoveImage) => match src {
                AgentImageMenuSource::Composer(idx) => {
                    self.handle_agent_hit_click(AgentHit::ComposerRemoveImage(idx), 0.0, 0.0);
                }
                AgentImageMenuSource::HistoryEdit(idx) => {
                    self.handle_agent_hit_click(AgentHit::HistoryEditRemoveImage(idx), 0.0, 0.0);
                }
                _ => {}
            },
            Global::Agent(Cmd::ImageFit) => {
                self.handle_agent_hit_click(
                    AgentHit::ImageViewer(ImageViewerHit::ResetFit),
                    0.0,
                    0.0,
                );
            }
            Global::Agent(Cmd::ImageActualSize) => {
                self.handle_agent_hit_click(
                    AgentHit::ImageViewer(ImageViewerHit::ActualSize),
                    0.0,
                    0.0,
                );
            }
            Global::Agent(Cmd::ImageRotateLeft) => {
                self.handle_agent_hit_click(
                    AgentHit::ImageViewer(ImageViewerHit::RotateLeft),
                    0.0,
                    0.0,
                );
            }
            Global::Agent(Cmd::ImageRotateRight) => {
                self.handle_agent_hit_click(
                    AgentHit::ImageViewer(ImageViewerHit::RotateRight),
                    0.0,
                    0.0,
                );
            }
            _ => {}
        }
    }

    /// 执行时间线空白区全局视图控制命令。
    fn run_timeline_blank_menu(&mut self, command: MenuCommand) {
        use AgentMenuCommand as Cmd;
        use MenuCommand as Global;

        match command {
            Global::Agent(Cmd::CopyTranscript) => self.copy_full_transcript_markdown(),
            Global::Agent(Cmd::ExpandAllCards) => {
                for entry in &self.agent.transcript.entries {
                    match entry.kind {
                        EntryKind::Thought { .. } => {
                            self.agent.expanded_thoughts.insert(entry.id);
                        }
                        EntryKind::Tool { .. } => {
                            self.agent.expanded_tools.insert(entry.id);
                        }
                        _ => {}
                    }
                }
                self.request_redraw();
            }
            Global::Agent(Cmd::CollapseAllCards) => {
                self.agent.expanded_thoughts.clear();
                self.agent.expanded_tools.clear();
                self.agent.expanded_full_outputs.clear();
                self.request_redraw();
            }
            Global::Agent(Cmd::ScrollToTop) => {
                self.agent.auto_follow = false;
                self.agent.timeline_scroll_target = None;
                self.agent.timeline_scroll = 0.0;
                self.request_redraw();
            }
            Global::Agent(Cmd::ScrollToBottom) => self.scroll_agent_timeline_to_bottom(),
            Global::Agent(Cmd::ToggleAutoFollow) => {
                self.handle_agent_hit_click(AgentHit::HeaderAutoFollow, 0.0, 0.0);
            }
            Global::Agent(Cmd::NewThread) => self.new_agent_thread(),
            Global::Agent(Cmd::OpenTree) => self.execute_agent_input_text("/tree".into()),
            Global::Agent(Cmd::OpenContext) => self.execute_agent_input_text("/context".into()),
            _ => {}
        }
    }

    /// 将当前会话全部主要用户与助手条目整理为标准 Markdown 并写入剪贴板。
    fn copy_full_transcript_markdown(&mut self) {
        let mut sections = Vec::new();
        for entry in &self.agent.transcript.entries {
            match &entry.kind {
                EntryKind::User { .. } if !entry.text.trim().is_empty() => {
                    sections.push(format!("## User\n\n{}", entry.text.trim()));
                }
                EntryKind::Assistant { .. } if !entry.text.trim().is_empty() => {
                    sections.push(format!("## Assistant\n\n{}", entry.text.trim()));
                }
                EntryKind::Notice { is_error: true } if !entry.text.trim().is_empty() => {
                    sections.push(format!("> Error: {}", entry.text.trim()));
                }
                _ => {}
            }
        }
        if sections.is_empty() {
            return;
        }
        let joined = sections.join("\n\n---\n\n");
        let _ = self.clipboard.set_text(joined, false);
        self.agent.push_toast("已复制完整对话 (Markdown)", false);
        self.request_redraw();
    }

    /// 将时间线滚动到底部并开启自动跟随。
    fn scroll_agent_timeline_to_bottom(&mut self) {
        self.agent.auto_follow = true;
        self.agent.timeline_scroll_target = None;
        self.agent.timeline_scroll = self.agent.timeline_max_scroll;
        self.request_redraw();
    }

    /// 将文本追加至底部主输入框并切换焦点以便继续输入。
    fn append_text_to_composer(&mut self, snippet: &str) {
        let existing = self.agent.composer.text().to_owned();
        let next = if existing.trim().is_empty() {
            snippet.to_owned()
        } else if existing.ends_with('\n') {
            format!("{existing}{snippet}")
        } else {
            format!("{existing}\n{snippet}")
        };
        self.agent.composer.set_text(&next);
        self.agent.composer.set_caret(next.len(), false);
        self.on_agent_composer_changed();
        self.focus = Focus::Agent(AgentFocus::Composer);
        self.request_redraw();
    }

    /// 查询条目 ID 对应的非空正文文本。
    fn resolve_entry_text(&self, entry_id: u64) -> Option<String> {
        self.agent
            .transcript
            .entries
            .iter()
            .find(|e| e.id == entry_id)
            .map(|e| e.text.clone())
            .filter(|t| !t.trim().is_empty())
            .or_else(|| {
                self.hits
                    .agent
                    .assistant_text(entry_id)
                    .map(|s| s.to_string())
            })
    }

    /// 将相对路径或 `~/` 路径基于当前 Agent 工作区补全为绝对路径。
    pub(super) fn resolve_agent_path(&self, raw: &str) -> PathBuf {
        let pb = crate::app::agent::path_links::expand_tilde_path(raw);
        if pb.is_absolute() {
            return pb;
        }
        let cwd = self.agent_cwd();
        if cwd.trim().is_empty() {
            pb
        } else {
            PathBuf::from(cwd).join(pb)
        }
    }
}
