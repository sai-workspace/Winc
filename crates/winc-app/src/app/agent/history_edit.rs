//! 【Winc Agent】【历史用户消息就地编辑与分支重发】结合内置内核 `/tree` 节点切换能力：
//! - 支持在时间线中点击历史用户消息旁的编辑图标，原地切换为复用下方输入台壳体的多行编辑卡片；
//! - 保留并允许增删原消息图片（含剪贴板粘贴、系统文件/图片选择器、缩略图预览与原子占位删除）；
//! - 提交后先通知内置内核切换叶指针至该轮用户消息的父节点（首轮回退至 `"root"`），回放完成后自动发出改写消息以形成独立兄弟分支。

use std::path::{Path, PathBuf};

use winc_agent::acp::{AcpCommand, ImagePayload};
use winc_agent::completion::rewrite_skill_mentions_for_backend;
use winc_agent::transcript::{EntryKind, ImageChip};

use super::composer_atoms::{
    MAX_ATTACHED_IMAGES, MAX_UPLOAD_IMAGE_BYTES, attached_images_to_payloads_and_chips,
    is_supported_image_path, mime_for_image_path, parse_image_placeholder_seq,
};
use super::ide_bridge::AttachedImage;
use super::{AgentHit, App, Focus};
use crate::app::Pick;
use crate::field::{TextField, Unit};

/// 历史用户消息就地编辑状态（复用底部输入器的文本、图片附件与原子占位删除机制）。
pub(crate) struct HistoryMessageEditState {
    /// 正在就地编辑的时间线用户条目 ID。
    pub(crate) entry_id: u64,
    /// 该条用户消息在当前分支中的 0 基轮次序号（供内核定位其父节点）。
    pub(crate) user_turn_idx: usize,
    /// 多行编辑文本框。
    pub(crate) field: TextField,
    /// 原消息保留或新附加的图片列表（含解码缩略图与占位标签）。
    pub(crate) images: Vec<AttachedImage>,
    /// 图片占位编号单调递增游标（`[图片 #N]`）。
    pub(crate) next_image_seq: usize,
    /// 通过文件选择器或编辑保留的原子令牌集合（支持整块删除）。
    pub(crate) committed_atoms: Vec<String>,
    /// 标记当前是否由历史编辑卡片触发了系统文件选择器。
    pub(crate) picking_attachment: bool,
}

/// 等待 `/tree` 分支切换回放完成后立即发送的新分支提示词载荷。
#[derive(Debug, Clone)]
pub(crate) struct PendingBranchPrompt {
    /// 目标会话 ID（防止串写到已切换的会话）。
    pub(crate) session_id: String,
    /// 经过 `#skill` 改写后的完整发送文本。
    pub(crate) prompt_text: String,
    /// 展示在时间线用户气泡中的原始文本。
    pub(crate) display_text: String,
    /// 发送给模型的图片载荷列表。
    pub(crate) images: Vec<ImagePayload>,
    /// 渲染在用户气泡中的图片芯片列表。
    pub(crate) image_chips: Vec<ImageChip>,
}

impl App {
    /// 判断当前会话是否允许对历史用户消息进行编辑并分叉重发（需内置内核、空闲且存在活跃会话）。
    ///
    /// 返回:
    /// - 允许编辑历史用户消息时返回 `true`
    pub(crate) fn can_edit_agent_history(&self) -> bool {
        self.active_agent_is_builtin()
            && !self.agent.busy
            && !self.agent.connecting
            && self.agent.transcript.session_id.is_some()
    }

    /// 进入指定历史用户消息条目 `entry_id` 的就地编辑模式，完整还原文本与原消息图片。
    ///
    /// 参数:
    /// - `entry_id`: 目标用户消息的 `Entry::id`
    pub(crate) fn begin_agent_history_edit(&mut self, entry_id: u64) {
        if !self.can_edit_agent_history() {
            return;
        }
        // 1. 定位目标用户条目并计算其在当前分支中的 0 基用户轮次序号
        let mut user_turn_idx = 0usize;
        let mut found: Option<(String, Vec<ImageChip>)> = None;
        for entry in &self.agent.transcript.entries {
            if let EntryKind::User { images, .. } = &entry.kind {
                if entry.id == entry_id {
                    found = Some((entry.text.clone(), images.clone()));
                    break;
                }
                user_turn_idx += 1;
            }
        }
        let Some((text, chips)) = found else {
            return;
        };

        // 2. 将原消息图片芯片还原为可增删、可预览的 `AttachedImage` 列表
        let mut restored_images = Vec::with_capacity(chips.len());
        let mut max_seq = 0usize;
        for (idx, chip) in chips.into_iter().enumerate() {
            let raw_label = if chip.label.trim().is_empty() {
                super::composer_atoms::image_placeholder_label(idx + 1)
            } else {
                chip.label.clone()
            };
            if let Some(num) = parse_image_placeholder_seq(&raw_label) {
                max_seq = max_seq.max(num);
            } else {
                max_seq = max_seq.max(idx + 1);
            }
            // 若原消息正文未包含 `[图片 #N]` 占位文本（如纯图消息或旧会话回放），降级为非占位标签防止编辑正文时被误同步清理
            let label = if super::composer_atoms::is_image_placeholder_label(&raw_label)
                && !text.contains(&raw_label)
            {
                super::composer_atoms::image_placeholder_label(idx + 1)
            } else {
                raw_label
            };
            let source_path = chip
                .path
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from);
            let mut base64_data = chip.base64_data.clone().unwrap_or_default();
            let mut mime_type = chip
                .mime_type
                .clone()
                .unwrap_or_else(|| "image/png".to_owned());
            if base64_data.trim().is_empty()
                && let Some(path) = source_path.as_deref()
                && let Some((norm_b64, norm_mime)) = load_restored_image_payload(path)
            {
                base64_data = norm_b64;
                mime_type = norm_mime;
            }
            let thumb = resolve_restored_image_thumb(
                &self.agent.image_cache,
                entry_id,
                idx,
                &chip,
                &base64_data,
            );
            restored_images.push(AttachedImage {
                label,
                mime_type,
                base64_data,
                source_path,
                thumb,
            });
        }

        // 3. 初始化多行编辑文本框并将光标置于文末
        let mut field = TextField::multiline();
        field.set_text(&text);
        field.set_caret(field.text().len(), false);

        self.agent.history_edit = Some(HistoryMessageEditState {
            entry_id,
            user_turn_idx,
            field,
            images: restored_images,
            next_image_seq: max_seq,
            committed_atoms: Vec::new(),
            picking_attachment: false,
        });
        self.agent.pinned_hud_tab = None;
        self.agent.completion_menu = None;
        self.agent.completion_selected = 0;
        self.agent.completion_suppress_offset = None;
        self.focus = Focus::Agent(super::AgentFocus::HistoryEdit);
        self.reset_blink();
        self.request_redraw();
    }

    /// 退出历史用户消息就地编辑模式并将焦点归还底部输入台。
    pub(crate) fn cancel_agent_history_edit(&mut self) {
        if self.agent.history_edit.take().is_some() {
            self.hits.agent.history_edit_card = None;
            self.agent.completion_menu = None;
            self.agent.completion_selected = 0;
            self.agent.completion_suppress_offset = None;
            if self.focus == Focus::Agent(super::AgentFocus::HistoryEdit) {
                self.focus = Focus::Agent(super::AgentFocus::Composer);
            }
            self.reset_blink();
            self.request_redraw();
        }
    }

    /// 判断指定位置的左键点击是否落在历史消息就地编辑卡片内部（含内部滚动条、控件与关联补全浮窗，不应触发外部收起）。
    ///
    /// 参数:
    /// - `target`: 本次点击命中目标
    /// - `x`: 鼠标逻辑横坐标
    /// - `y`: 鼠标逻辑纵坐标
    ///
    /// 返回:
    /// - 命中编辑卡片内部或其所属滚动条/控件/补全浮窗返回 `true`，否则返回 `false`
    pub(in crate::app) fn click_keeps_agent_history_edit(
        &self,
        target: crate::app::input::mouse::Target,
        x: f32,
        y: f32,
    ) -> bool {
        if matches!(
            target,
            crate::app::input::mouse::Target::Scrollbar(
                winc_layout::Scrollbar::AgentHistoryEdit,
                _
            )
        ) {
            return true;
        }
        if matches!(
            target,
            crate::app::input::mouse::Target::Agent(
                super::pointer::AgentPointerTarget::CompletionBody
                    | super::pointer::AgentPointerTarget::Hit(
                        AgentHit::HistoryEditInput
                            | AgentHit::HistoryEditAttach
                            | AgentHit::HistoryEditPreviewImage(_)
                            | AgentHit::HistoryEditRemoveImage(_)
                            | AgentHit::HistoryEditCancel
                            | AgentHit::HistoryEditSubmit
                            | AgentHit::CompletionItem(_)
                    )
            )
        ) {
            return true;
        }
        if self
            .hits
            .agent
            .completion_card
            .is_some_and(|r| r.contains(x, y))
        {
            return true;
        }
        self.hits
            .agent
            .history_edit_card
            .is_some_and(|r| r.contains(x, y))
    }

    /// 当左键点在历史消息就地编辑卡片内空白处（如底部提示条或边距）时保持编辑框聚焦，不转交底层面板。
    ///
    /// 参数:
    /// - `x`: 鼠标逻辑横坐标
    /// - `y`: 鼠标逻辑纵坐标
    ///
    /// 返回:
    /// - 已由编辑卡片内部空白消费返回 `true`，否则返回 `false`
    pub(in crate::app) fn focus_agent_history_edit_card_at(&mut self, x: f32, y: f32) -> bool {
        if self.agent.history_edit.is_some()
            && self
                .hits
                .agent
                .history_edit_card
                .is_some_and(|r| r.contains(x, y))
        {
            self.focus = Focus::Agent(super::AgentFocus::HistoryEdit);
            self.request_redraw();
            return true;
        }
        false
    }

    /// 提交编辑后的历史用户消息：通知内置内核切换至该轮父节点并在回放完成后发送新消息。
    pub(crate) fn submit_agent_history_edit(&mut self) {
        let Some(edit) = self.agent.history_edit.as_ref() else {
            return;
        };
        let raw_text = edit.field.text().to_string();
        let trimmed = raw_text.trim();
        if trimmed.is_empty() && edit.images.is_empty() {
            return;
        }
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        if self.agent.busy {
            self.agent
                .push_toast("当前回合仍在执行中，请等待结束后再编辑重发", true);
            return;
        }

        // 0. 若改写为无附图的本地斜杠命令（如 `/model`、`/compact`、`/btw`），直接关闭编辑并执行该指令
        if edit.images.is_empty() && super::completion::is_local_slash_input(trimmed) {
            let cmd = trimmed.to_owned();
            self.cancel_agent_history_edit();
            self.execute_agent_input_text(cmd);
            return;
        }

        // 1. 消费编辑态数据并组装与主输入台一致的提示词及图片载荷
        let Some(edit) = self.agent.history_edit.take() else {
            return;
        };
        self.hits.agent.history_edit_card = None;
        self.agent.completion_menu = None;
        self.agent.completion_selected = 0;
        self.agent.completion_suppress_offset = None;
        let cwd = self.agent_cwd();
        let is_builtin = self.active_agent_is_builtin();
        let skills = self.agent.completion.skills_for(&cwd);
        let rewritten = rewrite_skill_mentions_for_backend(
            &raw_text,
            skills,
            &self.agent.available_commands,
            is_builtin,
        );
        let (images, image_chips) = attached_images_to_payloads_and_chips(edit.images);

        // 2. 暂存待发送的新分支提示词，并下发 `/tree` 节点切换至该轮用户消息的父节点
        self.agent.pending_branch_prompt = Some(PendingBranchPrompt {
            session_id: sid.clone(),
            prompt_text: rewritten,
            display_text: raw_text,
            images,
            image_chips,
        });
        if self.focus == Focus::Agent(super::AgentFocus::HistoryEdit) {
            self.focus = Focus::Agent(super::AgentFocus::Composer);
        }
        let target_id = format!("__before_user_turn__:{}", edit.user_turn_idx);
        let backend = self.active_agent_backend_id();
        if let Some(host) = &self.agent.host {
            let _ = host.send_to(
                &backend,
                AcpCommand::NavigateSessionTree {
                    session_id: sid,
                    target_id,
                },
            );
        }
        self.request_redraw();
    }

    /// 统一分派历史消息编辑相关控件点击（进入编辑、文本框点击、附件上传、删图、看图、取消与发送）。
    ///
    /// 参数:
    /// - `hit`: 命中的交互控件
    /// - `x`: 鼠标点击横坐标
    /// - `y`: 鼠标点击纵坐标
    pub(in crate::app) fn handle_agent_history_edit_hit(&mut self, hit: AgentHit, x: f32, y: f32) {
        match hit {
            AgentHit::UserBubble(_) => {}
            AgentHit::UserEdit(entry_id) => self.begin_agent_history_edit(entry_id),
            AgentHit::HistoryEditInput => {
                self.focus = Focus::Agent(super::AgentFocus::HistoryEdit);
                self.click_field(x, y);
                self.refresh_agent_completion();
                self.request_redraw();
            }
            AgentHit::HistoryEditAttach => {
                if let Some(st) = &mut self.agent.history_edit {
                    st.picking_attachment = true;
                }
                self.pick(Pick::AgentAttachFile);
            }
            AgentHit::HistoryEditPreviewImage(idx) => self.open_history_edit_image(idx),
            AgentHit::HistoryEditRemoveImage(idx) => self.remove_history_edit_image_at(idx),
            AgentHit::HistoryEditCancel => self.cancel_agent_history_edit(),
            AgentHit::HistoryEditSubmit => self.submit_agent_history_edit(),
            _ => {}
        }
    }

    /// 同步历史编辑框正文与已附加图片/原子令牌集合。
    pub(crate) fn sync_history_edit_atoms_and_images(&mut self) {
        let Some(st) = &mut self.agent.history_edit else {
            return;
        };
        let text = st.field.text().to_owned();
        st.images.retain(|img| {
            img.label.is_empty()
                || !super::composer_atoms::is_image_placeholder_label(&img.label)
                || text.contains(&img.label)
        });
        st.committed_atoms.retain(|tok| text.contains(tok.as_str()));
        if st.images.is_empty() && text.trim().is_empty() {
            st.next_image_seq = 0;
        }
    }

    /// 尝试从剪贴板读取图片并附加到当前打开的历史消息就地编辑框。
    ///
    /// 返回:
    /// - 剪贴板存在图片并已消费时返回 `true`
    pub(crate) fn paste_image_into_history_edit(&mut self) -> bool {
        if self.agent.history_edit.is_none() {
            return false;
        }
        let Some(png_bytes) = self.clipboard.png() else {
            return false;
        };
        let _ = self.insert_history_edit_image(&png_bytes, "image/png", None, "剪贴板图片");
        true
    }

    /// 将系统文件选择器选中的文件或图片附加到当前历史消息就地编辑框。
    ///
    /// 参数:
    /// - `path`: 本地文件路径
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：读取用户从系统文件选择器选中的本地文件或图片"
    )]
    pub(super) fn attach_history_edit_file_or_image(&mut self, path: &Path) {
        if let Some(st) = &mut self.agent.history_edit {
            st.picking_attachment = false;
        }
        if !path.is_file() {
            self.agent
                .push_toast(format!("无法读取所选文件：{}", path.display()), true);
            return;
        }
        if is_supported_image_path(path) {
            let meta_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
            if meta_len > MAX_UPLOAD_IMAGE_BYTES {
                self.agent
                    .push_toast("单张图片大小超过 25 MiB 上限，未附加", true);
                return;
            }
            let Ok(bytes) = std::fs::read(path) else {
                self.agent
                    .push_toast(format!("读取图片失败：{}", path.display()), true);
                return;
            };
            let mime = mime_for_image_path(path);
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("图片");
            let _ = self.insert_history_edit_image(&bytes, mime, Some(path.to_path_buf()), name);
            return;
        }

        let cwd = PathBuf::from(self.agent_cwd());
        let display = path
            .strip_prefix(&cwd)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let token = if display.chars().any(char::is_whitespace) {
            format!("@\"{display}\"")
        } else {
            format!("@{display}")
        };
        if let Some(st) = &mut self.agent.history_edit {
            if !st.committed_atoms.iter().any(|s| s == &token) {
                st.committed_atoms.push(token.clone());
            }
            insert_atom_into_field(&mut st.field, &token, true);
        }
        self.focus = Focus::Agent(super::AgentFocus::HistoryEdit);
        self.agent
            .push_toast(format!("已附加文件引用：{display}"), false);
        self.request_redraw();
    }

    /// 规范化图片并插入历史消息编辑框的缩略图列表与 `[图片 #N]` 占位文本。
    pub(super) fn insert_history_edit_image(
        &mut self,
        raw_bytes: &[u8],
        mime_type: &str,
        source_path: Option<PathBuf>,
        source_desc: &str,
    ) -> bool {
        let count = self
            .agent
            .history_edit
            .as_ref()
            .map_or(MAX_ATTACHED_IMAGES, |s| s.images.len());
        if count >= MAX_ATTACHED_IMAGES {
            self.agent.push_toast(
                format!("单条消息最多附加 {MAX_ATTACHED_IMAGES} 张图片"),
                true,
            );
            return false;
        }
        let norm = winc_agent::normalize_image_for_llm(raw_bytes, mime_type);
        let b64 = winc_agent::encode_base64(&norm.bytes);
        let thumb = winc_preview::image::decode_bytes(&norm.bytes).ok();

        let Some(st) = &mut self.agent.history_edit else {
            return false;
        };
        st.next_image_seq = st.next_image_seq.saturating_add(1);
        let label = super::composer_atoms::image_placeholder_label(st.next_image_seq);
        st.images.push(AttachedImage {
            label: label.clone(),
            mime_type: norm.mime_type,
            base64_data: b64,
            source_path,
            thumb,
        });
        insert_atom_into_field(&mut st.field, &label, false);
        self.focus = Focus::Agent(super::AgentFocus::HistoryEdit);
        self.agent
            .push_toast(format!("已附加 {source_desc} → {label}"), false);
        self.request_redraw();
        true
    }

    /// 在历史消息就地编辑框光标处插入已登记的 `@path` 原子令牌并聚焦卡片。
    pub(super) fn insert_history_edit_path_token(&mut self, token: &str, toast: String) {
        if let Some(st) = &mut self.agent.history_edit {
            if !st.committed_atoms.iter().any(|s| s == token) {
                st.committed_atoms.push(token.to_owned());
            }
            insert_atom_into_field(&mut st.field, token, true);
        }
        self.focus = Focus::Agent(super::AgentFocus::HistoryEdit);
        self.agent.push_toast(toast, false);
        self.request_redraw();
    }

    /// 移除历史消息编辑框中的第 `idx` 张图片并联动删除对应占位文本。
    fn remove_history_edit_image_at(&mut self, idx: usize) {
        let Some(st) = &mut self.agent.history_edit else {
            return;
        };
        if idx >= st.images.len() {
            return;
        }
        let removed = st.images.remove(idx);
        let text = st.field.text().to_owned();
        if !removed.label.is_empty()
            && let Some(pos) = text.find(&removed.label)
        {
            let mut start = pos;
            let mut end = pos + removed.label.len();
            if text.as_bytes().get(end) == Some(&b' ') {
                end += 1;
            } else if start > 0 && text.as_bytes().get(start - 1) == Some(&b' ') {
                start -= 1;
            }
            st.field.set_caret(start, false);
            st.field.set_caret(end, true);
            st.field.delete(Unit::Char, false);
        }
        self.sync_history_edit_atoms_and_images();
        self.request_redraw();
    }

    /// 点击历史消息编辑框中的第 `idx` 张图片缩略图打开系统看图器预览原图。
    fn open_history_edit_image(&mut self, idx: usize) {
        let Some(img) = self
            .agent
            .history_edit
            .as_ref()
            .and_then(|s| s.images.get(idx))
            .cloned()
        else {
            return;
        };
        let path_str = img
            .source_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        self.open_agent_image_viewer(
            &img.label,
            path_str.as_deref(),
            Some(img.mime_type.as_str()),
            Some(img.base64_data.as_str()),
        );
    }
}

/// 在多行文本框光标处插入原子令牌（必要时自动前补分隔空格）。
fn insert_atom_into_field(field: &mut TextField, token: &str, trailing_space: bool) {
    let caret = field.caret().min(field.text().len());
    let need_leading_space = caret > 0
        && field.text()[..caret]
            .chars()
            .next_back()
            .is_some_and(|ch| !ch.is_whitespace());
    let mut buf = String::with_capacity(token.len() + 2);
    if need_leading_space {
        buf.push(' ');
    }
    buf.push_str(token);
    if trailing_space {
        buf.push(' ');
    }
    field.insert(&buf);
}

/// 当历史图片芯片仅存路径未携带 Base64 时，从本地路径按需读取并规范化为模型可接收的载荷。
#[allow(
    clippy::disallowed_methods,
    reason = "只访问本机：还原历史用户消息引用的本地图片文件以支持重新发送"
)]
fn load_restored_image_payload(path: &Path) -> Option<(String, String)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_UPLOAD_IMAGE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let norm = winc_agent::normalize_image_for_llm(&bytes, mime_for_image_path(path));
    Some((winc_agent::encode_base64(&norm.bytes), norm.mime_type))
}

/// 为还原到编辑框中的历史图片优先复用已解码纹理缓存，缺失时按 Base64 或路径按需解码。
fn resolve_restored_image_thumb(
    cache: &std::collections::HashMap<String, super::AgentDecodedImage>,
    entry_id: u64,
    idx: usize,
    chip: &ImageChip,
    b64: &str,
) -> Option<winc_preview::image::Pixels> {
    let key = chip
        .path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|p| format!("user:{entry_id}:{idx}:{p}"))
        .unwrap_or_else(|| format!("user:{entry_id}:img:{idx}"));
    if let Some(hit) = cache.get(&key) {
        return Some(hit.pixels.clone());
    }
    if !b64.trim().is_empty()
        && let Some(raw) = winc_agent::decode_base64(b64)
        && let Ok(px) = winc_preview::image::decode_bytes(&raw)
    {
        return Some(px);
    }
    if let Some(p) = chip.path.as_deref().filter(|s| !s.trim().is_empty())
        && let Ok(px) = winc_preview::image::load_full(Path::new(p))
    {
        return Some(px);
    }
    None
}
