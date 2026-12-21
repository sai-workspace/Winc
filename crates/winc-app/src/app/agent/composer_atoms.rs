//! 【Winc Agent】【输入器原子令牌与媒体附件引擎】参考 TUI 输入与图片体验：
//! 1. 系统文件选择器上传图片或本地文件（图片自动压缩编码并写入 `[图片 #N]` 占位文本，普通文件写入 `@path`）；
//! 2. `[图片 #N]`、`#skill`、`@path` 整块原子删除（Backspace / Delete）与光标整块跳过；
//! 3. 输入框占位文本与缩略图列表双向同步；
//! 4. 输入框缩略图与用户气泡图片统一点击调用系统看图器查看原图（Base64 自动落盘缓存）。

use std::path::{Path, PathBuf};

use cpui_render::Rect;
use unicode_segmentation::UnicodeSegmentation;
use winc_agent::acp::ImagePayload;
use winc_agent::transcript::{EntryKind, ImageChip};

use super::App;
use super::ide_bridge::AttachedImage;
use crate::app::{Focus, Pick};
use crate::field::Unit;

/// 允许通过系统文件选择器附加的单个图片最大原始字节数（25 MiB）。
pub(super) const MAX_UPLOAD_IMAGE_BYTES: u64 = 25 * 1024 * 1024;
/// 单条消息允许附加的最大图片数量。
pub(super) const MAX_ATTACHED_IMAGES: usize = 8;

mod image_placeholder;
pub(crate) use image_placeholder::{
    image_count_label, image_placeholder_label, is_image_placeholder_label,
    parse_image_placeholder_seq,
};

/// 可接收拖入文件、目录或图片的 Agent 输入框目标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentDropTarget {
    /// 底部主对话输入台（或可交互 Worker 子视图输入台）。
    Composer,
    /// 时间线内展开的历史用户消息就地编辑卡片。
    HistoryEdit,
}

/// 输入框中的原子元素类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ComposerAtomKind {
    Image,
    Skill,
    File,
    PastedText,
}

/// 输入框文本内已解析出的单个原子元素字节区间（保证位于 UTF-8 字符边界）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ComposerAtomSpan {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) kind: ComposerAtomKind,
}

/// 判断路径扩展名是否属于支持的位图图片格式。
///
/// 参数:
/// - `path`: 本地文件路径
///
/// 返回:
/// - 扩展名为常见图片格式时返回 `true`
pub(crate) fn is_supported_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
    )
}

/// 根据文件扩展名推断标准图片 MIME 类型。
pub(super) fn mime_for_image_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        _ => "image/png",
    }
}

/// 根据 MIME 类型返回落盘临时查看文件所需的扩展名。
fn ext_for_mime(mime: Option<&str>) -> &'static str {
    match mime.unwrap_or("image/png").to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        _ => "png",
    }
}

/// 格式化供 Agent `@` 引用使用的展示路径与原子令牌（优先相对 `cwd`，含空白自动加双引号）。
pub(super) fn format_agent_path_token(cwd: &str, path: &Path) -> (String, String) {
    let display = if winc_backend::is_remote(path) {
        winc_backend::native_lossy(path).into_owned()
    } else {
        let cwd_path = PathBuf::from(cwd);
        path.strip_prefix(&cwd_path)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|| path.to_string_lossy().into_owned())
    };
    let token = if display.chars().any(char::is_whitespace) {
        format!("@\"{display}\"")
    } else {
        format!("@{display}")
    };
    (display, token)
}

/// 校验并读取本机图片字节，返回 `(bytes, mime_type, display_name)`。
#[allow(
    clippy::disallowed_methods,
    reason = "只访问本机：读取用户选择或拖入的本机图片文件"
)]
pub(super) fn read_upload_image_bytes(path: &Path) -> Result<(Vec<u8>, &'static str, String), String> {
    let meta_len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if meta_len > MAX_UPLOAD_IMAGE_BYTES {
        return Err("单张图片大小超过 25 MiB 上限，未附加".to_owned());
    }
    let bytes = std::fs::read(path).map_err(|_| format!("读取图片失败：{}", path.display()))?;
    let mime = mime_for_image_path(path);
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("图片")
        .to_owned();
    Ok((bytes, mime, name))
}

/// 将待发图片附件列表同时转换为发送给模型的 `ImagePayload` 与用于时间线用户气泡展示的 `ImageChip`。
///
/// 参数:
/// - `attached`: 待消费的输入台图片列表
///
/// 返回:
/// - `(模型发送载荷列表, 用户气泡展示芯片列表)`
pub(crate) fn attached_images_to_payloads_and_chips(
    attached: Vec<AttachedImage>,
) -> (Vec<ImagePayload>, Vec<ImageChip>) {
    let mut payloads = Vec::with_capacity(attached.len());
    let mut chips = Vec::with_capacity(attached.len());
    for (idx, img) in attached.into_iter().enumerate() {
        let label = if img.label.trim().is_empty() {
            image_placeholder_label(idx + 1)
        } else {
            img.label
        };
        let path = img
            .source_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned());
        payloads.push(ImagePayload {
            mime_type: img.mime_type.clone(),
            base64_data: img.base64_data.clone(),
        });
        chips.push(ImageChip {
            label,
            path,
            mime_type: Some(img.mime_type),
            base64_data: Some(img.base64_data),
            expanded: true,
        });
    }
    (payloads, chips)
}

/// 扫描输入文本，返回全部 `[图片 #N]`、`#skill` 与 `@path` 原子元素的有序无重叠字节区间。
///
/// 参数:
/// - `text`: 输入框完整正文
/// - `image_labels`: 当前附加图片对应的占位文本列表（如 `"[图片 #1]"`）
/// - `committed_tokens`: 已通过补全或文件选择器提交的 `#...` / `@...` 原子令牌
///
/// 返回:
/// - 按 `start` 升序排列的原子区间向量
pub(crate) fn find_composer_atom_spans(
    text: &str,
    image_labels: &[String],
    pasted_labels: &[String],
    committed_tokens: &[String],
) -> Vec<ComposerAtomSpan> {
    let mut spans: Vec<ComposerAtomSpan> = Vec::new();
    let overlaps = |list: &[ComposerAtomSpan], s: usize, e: usize| {
        list.iter().any(|it| s < it.end && e > it.start)
    };

    // 1. 优先匹配已登记的图片占位标记（如 `[图片 #1]`）与大段粘贴折叠占位标记（如 `[已粘贴 #1 · 42行]`）
    for label in image_labels {
        if label.is_empty() {
            continue;
        }
        for (start, _) in text.match_indices(label.as_str()) {
            let end = start + label.len();
            if !overlaps(&spans, start, end) {
                spans.push(ComposerAtomSpan {
                    start,
                    end,
                    kind: ComposerAtomKind::Image,
                });
            }
        }
    }
    for label in pasted_labels {
        if label.is_empty() {
            continue;
        }
        for (start, _) in text.match_indices(label.as_str()) {
            let end = start + label.len();
            if !overlaps(&spans, start, end) {
                spans.push(ComposerAtomSpan {
                    start,
                    end,
                    kind: ComposerAtomKind::PastedText,
                });
            }
        }
    }

    // 2. 匹配已提交的 `#skill` / `@path` 原子令牌（要求前导为文本起点或空白，避免误伤邮箱/URL）
    for token in committed_tokens {
        let tok = token.trim();
        let kind = if tok.starts_with('#') && tok.len() >= 2 {
            ComposerAtomKind::Skill
        } else if tok.starts_with('@') && tok.len() >= 2 {
            ComposerAtomKind::File
        } else {
            continue;
        };
        for (start, _) in text.match_indices(tok) {
            let end = start + tok.len();
            if !preceded_by_boundary(text, start) || !followed_by_boundary(text, end) {
                continue;
            }
            if !overlaps(&spans, start, end) {
                spans.push(ComposerAtomSpan { start, end, kind });
            }
        }
    }

    // 3. 扫描其余已完成界定（其后已有空白符分隔）的 `#<skill>`、`@<path>` 与 `@"<quoted path>"`
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'#' || b == b'@') && preceded_by_boundary(text, i) {
            let kind = if b == b'#' {
                ComposerAtomKind::Skill
            } else {
                ComposerAtomKind::File
            };
            let end = if b == b'@' && bytes.get(i + 1) == Some(&b'"') {
                // 带引号路径：`@"path with spaces/a.txt"`
                text[i + 2..]
                    .find('"')
                    .map(|rel| i + 2 + rel + 1)
                    .unwrap_or(i + 1)
            } else {
                let mut e = i + 1;
                while e < bytes.len() {
                    let ch = text[e..].chars().next().unwrap_or(' ');
                    if ch.is_whitespace() {
                        break;
                    }
                    e += ch.len_utf8();
                }
                e
            };
            // 仅当长度 >= 2 且其后已由空白字符定界时自动归为原子块，以免干扰正在输入中的 `#`/`@` 过滤词
            let delimited_after = text[end..].chars().next().is_some_and(char::is_whitespace);
            if end > i + 1 && delimited_after && !overlaps(&spans, i, end) {
                spans.push(ComposerAtomSpan {
                    start: i,
                    end,
                    kind,
                });
                i = end;
                continue;
            }
        }
        let step = text[i..].chars().next().map_or(1, char::len_utf8);
        i += step;
    }

    spans.sort_by_key(|s| s.start);
    spans
}

/// 判断字节偏移 `pos` 左侧是否为文本开头或空白字符。
fn preceded_by_boundary(text: &str, pos: usize) -> bool {
    if pos == 0 {
        return true;
    }
    text[..pos]
        .chars()
        .next_back()
        .is_some_and(char::is_whitespace)
}

/// 判断字节偏移 `pos` 右侧是否为文本末尾或空白字符。
fn followed_by_boundary(text: &str, pos: usize) -> bool {
    if pos >= text.len() {
        return true;
    }
    text[pos..].chars().next().is_some_and(char::is_whitespace)
}

/// 解析可交由系统看图器打开的本地图片路径；若仅有 Base64 内存数据则按内容哈希落盘至临时目录。
///
/// 参数:
/// - `path`: 可选本地原图路径
/// - `mime_type`: 可选 MIME 类型
/// - `base64_data`: 可选 Base64 编码字节串
///
/// 返回:
/// - 成功返回可打开的本地文件路径，失败返回中文错误说明
#[allow(
    clippy::disallowed_methods,
    reason = "只访问本机：将内存 Base64 图片落盘至本机临时目录以交由系统看图器打开"
)]
pub(crate) fn materialize_image_for_view(
    path: Option<&str>,
    mime_type: Option<&str>,
    base64_data: Option<&str>,
) -> Result<PathBuf, String> {
    if let Some(p) = path
        && !p.trim().is_empty()
    {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Ok(pb);
        }
    }
    let b64 = base64_data
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "图片数据不可用，无法打开预览".to_owned())?;
    let raw = winc_agent::decode_base64(b64).ok_or_else(|| "图片数据解码失败".to_owned())?;
    let hash = fnv1a_64(&raw);
    let ext = ext_for_mime(mime_type);
    let dir = std::env::temp_dir().join("winc-agent-images");
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建图片预览缓存目录失败：{e}"))?;
    let file = dir.join(format!("img-{hash:016x}.{ext}"));
    if !file.is_file() {
        std::fs::write(&file, &raw).map_err(|e| format!("写入临时图片失败：{e}"))?;
    }
    Ok(file)
}

/// 对字节切片计算确定性 64 位 FNV-1a 哈希，避免重复点击同图时反复生成临时文件。
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl App {
    /// 判断逻辑坐标 `(x, y)` 是否命中当前可见且未被浮层遮挡的 Agent 输入框放置目标。
    pub(crate) fn agent_drop_target(&self, x: f32, y: f32) -> Option<AgentDropTarget> {
        if !self.agent.open
            || self.layout.agent.w <= 0.0
            || self.layout.agent.h <= 0.0
            || !self.layout.agent.contains(x, y)
            || self.overlay_covers(x, y)
            || self.hub_page().is_some()
            || self.agent.modal.is_some()
            || (self.git_panel_shown() && self.layout.git_panel.contains(x, y))
        {
            return None;
        }
        if self.agent.history_edit.is_some()
            && self
                .hits
                .agent
                .history_edit_card
                .is_some_and(|r| r.contains(x, y))
        {
            return Some(AgentDropTarget::HistoryEdit);
        }
        if (self.agent.child_view.is_none() || self.interactive_child_worker().is_some())
            && self
                .hits
                .agent
                .composer_card
                .is_some_and(|r| r.contains(x, y))
        {
            return Some(AgentDropTarget::Composer);
        }
        None
    }

    /// 返回指定 Agent 拖放目标当前帧对应的卡片矩形（用于绘制放置高亮）。
    pub(crate) fn agent_drop_rect(&self, target: AgentDropTarget) -> Option<Rect> {
        match target {
            AgentDropTarget::Composer => self.hits.agent.composer_card,
            AgentDropTarget::HistoryEdit => self.hits.agent.history_edit_card,
        }
    }

    /// 将拖入 Agent 输入框的文件、目录或图片附加到对应目标：
    /// - 本机图片文件在主输入台与历史编辑框下编码挂载并插入 `[图片 #N]`；
    /// - 可交互 Worker 子视图仅支持文本，自动降级为 `@path` 引用；
    /// - 普通文件、目录与远端路径插入 `@path` 原子引用并聚焦目标输入框。
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：检查拖入本机路径类型并读取本机图片文件"
    )]
    pub(crate) fn drop_path_on_agent(&mut self, target: AgentDropTarget, path: &Path) {
        let remote = winc_backend::is_remote(path);
        let (is_file, is_dir) = if remote {
            (false, false)
        } else {
            let is_file = path.is_file();
            let is_dir = !is_file && path.is_dir();
            if !is_file && !is_dir {
                self.agent
                    .push_toast(format!("无法读取所拖入路径：{}", path.display()), true);
                self.request_redraw();
                return;
            }
            (is_file, is_dir)
        };

        let is_image = is_file && is_supported_image_path(path);
        let worker_text_only =
            target == AgentDropTarget::Composer && self.agent.child_view.is_some();
        if is_image && !worker_text_only {
            match read_upload_image_bytes(path) {
                Ok((bytes, mime, name)) => match target {
                    AgentDropTarget::Composer => {
                        let _ = self.insert_composer_image(
                            &bytes,
                            mime,
                            Some(path.to_path_buf()),
                            &name,
                        );
                    }
                    AgentDropTarget::HistoryEdit => {
                        let _ = self.insert_history_edit_image(
                            &bytes,
                            mime,
                            Some(path.to_path_buf()),
                            &name,
                        );
                    }
                },
                Err(msg) => {
                    self.agent.push_toast(msg, true);
                    self.request_redraw();
                }
            }
            return;
        }

        let cwd = self.agent_cwd();
        let (display, token) = format_agent_path_token(&cwd, path);
        let toast = if is_image && worker_text_only {
            format!("Worker 仅支持文本消息，已插入路径引用：{display}")
        } else if remote {
            format!("已附加路径引用：{display}")
        } else if is_dir {
            format!("已附加目录引用：{display}")
        } else {
            format!("已附加文件引用：{display}")
        };
        match target {
            AgentDropTarget::Composer => {
                self.register_committed_composer_atom(&token);
                self.insert_composer_atom_text(&token, true);
                self.focus = Focus::Agent(super::AgentFocus::Composer);
                self.agent.push_toast(toast, false);
                self.on_agent_composer_changed();
            }
            AgentDropTarget::HistoryEdit => {
                self.insert_history_edit_path_token(&token, toast);
            }
        }
    }

    /// 点击输入台 `+` 按钮：打开原生系统文件选择器，供用户上传本地文件或图片。
    pub(crate) fn pick_agent_attachment(&mut self) {
        self.pick(Pick::AgentAttachFile);
    }

    /// 接收系统文件选择器返回的路径：图片走 TUI 风格缩略图+`[图片 #N]` 占位文本，普通文件走 `@path` 原子引用。
    ///
    /// 参数:
    /// - `path`: 用户选中的本地文件路径
    #[allow(
        clippy::disallowed_methods,
        reason = "只访问本机：读取用户从系统文件选择器选中的本机文件或图片"
    )]
    pub(crate) fn attach_agent_file_or_image(&mut self, path: &Path) {
        if self
            .agent
            .history_edit
            .as_ref()
            .is_some_and(|st| st.picking_attachment)
        {
            self.attach_history_edit_file_or_image(path);
            return;
        }
        if !path.is_file() {
            self.agent
                .push_toast(format!("无法读取所选文件：{}", path.display()), true);
            return;
        }
        self.open_agent();
        if is_supported_image_path(path) {
            match read_upload_image_bytes(path) {
                Ok((bytes, mime, name)) => {
                    let _ = self.insert_composer_image(
                        &bytes,
                        mime,
                        Some(path.to_path_buf()),
                        &name,
                    );
                }
                Err(msg) => self.agent.push_toast(msg, true),
            }
            return;
        }

        // 普通文件：优先相对于当前 Agent 工作区生成 `@rel/path`，含空格时加双引号并登记为原子令牌
        let cwd = self.agent_cwd();
        let (display, token) = format_agent_path_token(&cwd, path);
        self.register_committed_composer_atom(&token);
        self.insert_composer_atom_text(&token, true);
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.agent
            .push_toast(format!("已附加文件引用：{display}"), false);
        self.on_agent_composer_changed();
    }

    /// 将图片字节规范化编码后挂载至输入台缩略图列表，并在输入框光标处插入 `[图片 #N]` 占位文本。
    ///
    /// 参数:
    /// - `raw_bytes`: 原始图片字节（PNG/JPEG/WebP 等）
    /// - `mime_type`: 原始 MIME 类型
    /// - `source_path`: 可选原始磁盘路径（便于点击看图直达原文件）
    /// - `source_desc`: 提示文案中的来源名称（如文件名或 `"剪贴板图片"`）
    ///
    /// 返回:
    /// - 成功挂载返回 `true`
    pub(crate) fn insert_composer_image(
        &mut self,
        raw_bytes: &[u8],
        mime_type: &str,
        source_path: Option<PathBuf>,
        source_desc: &str,
    ) -> bool {
        if self.agent.attached_images.len() >= MAX_ATTACHED_IMAGES {
            self.agent.push_toast(
                format!("单条消息最多附加 {MAX_ATTACHED_IMAGES} 张图片"),
                true,
            );
            return false;
        }
        let norm = winc_agent::normalize_image_for_llm(raw_bytes, mime_type);
        let b64 = winc_agent::encode_base64(&norm.bytes);
        let preview = winc_preview::image::decode_bytes(&norm.bytes).ok();

        // 1. 生成与 TUI 一致的单调递增占位文本 `[图片 #N]`
        self.agent.next_image_seq = self.agent.next_image_seq.saturating_add(1);
        let label = image_placeholder_label(self.agent.next_image_seq);

        self.agent.attached_images.push(AttachedImage {
            label: label.clone(),
            mime_type: norm.mime_type,
            base64_data: b64,
            source_path,
            thumb: preview,
        });

        // 2. 在光标处插入占位文本（贴近已有文字或前一个占位符时自动前补一个空格，末尾不留多余空格便于一键退格）
        self.insert_composer_atom_text(&label, false);

        self.focus = Focus::Agent(super::AgentFocus::Composer);
        if let (true, Some((ow, oh)), Some((fw, fh))) =
            (norm.resized, norm.orig_dims, norm.final_dims)
        {
            self.agent.push_toast(
                format!("{source_desc} 已从 {ow}×{oh} 缩放至 {fw}×{fh}"),
                false,
            );
        }
        self.on_agent_composer_changed();
        true
    }

    /// 在输入框当前光标处插入原子占位文本（必要时前补分隔空格，避免粘连前文或前一个原子块）。
    fn insert_composer_atom_text(&mut self, token: &str, trailing_space: bool) {
        let caret = self
            .agent
            .composer
            .caret()
            .min(self.agent.composer.text().len());
        let need_leading_space = caret > 0
            && self.agent.composer.text()[..caret]
                .chars()
                .next_back()
                .is_some_and(|ch| !ch.is_whitespace());
        let mut insert_buf = String::with_capacity(token.len() + 2);
        if need_leading_space {
            insert_buf.push(' ');
        }
        insert_buf.push_str(token);
        if trailing_space {
            insert_buf.push(' ');
        }
        self.agent.composer.insert(&insert_buf);
    }

    /// 登记一个已提交的 `#skill` 或 `@path` 原子令牌，确保后续退格/删除时整块原子移除。
    pub(crate) fn register_committed_composer_atom(&mut self, raw: &str) {
        let tok = raw.trim();
        if tok.len() >= 2
            && (tok.starts_with('#') || tok.starts_with('@'))
            && !self.agent.composer_committed_atoms.iter().any(|s| s == tok)
        {
            self.agent.composer_committed_atoms.push(tok.to_owned());
        }
    }

    /// 返回当前输入台全部活跃原子区间（`[图片 #N]`、`[已粘贴 #N · M行]`、`#skill`、`@path`）。
    pub(crate) fn composer_atom_spans(&self) -> Vec<ComposerAtomSpan> {
        let image_labels: Vec<String> = self
            .agent
            .attached_images
            .iter()
            .map(|img| img.label.clone())
            .collect();
        let pasted_labels: Vec<String> = self
            .agent
            .pasted_blocks
            .iter()
            .map(|blk| blk.label.clone())
            .collect();
        find_composer_atom_spans(
            self.agent.composer.text(),
            &image_labels,
            &pasted_labels,
            &self.agent.composer_committed_atoms,
        )
    }

    /// 尝试在输入框执行原子退格/前向删除（`forward = false` 为 Backspace，`true` 为 Delete）。
    ///
    /// 返回:
    /// - 命中原子元素并已完成整块删除时返回 `true`，否则交回常规字符删除
    pub(crate) fn composer_try_atomic_delete(&mut self, forward: bool) -> bool {
        let (sel_from, sel_to) = self.agent.composer.selection();
        if sel_from != sel_to {
            return false;
        }
        let caret = self.agent.composer.caret();
        // 补全菜单开启且光标正在编辑当前触发词时，允许逐字退格修正搜索词
        if let Some(menu) = &self.agent.completion_menu
            && caret > menu.replace_start
        {
            return false;
        }
        let text = self.agent.composer.text();
        let bytes = text.as_bytes();
        let spans = self.composer_atom_spans();

        let target: Option<(usize, usize)> = if !forward {
            spans.into_iter().find_map(|sp| {
                if sp.start < caret && caret <= sp.end {
                    Some((sp.start, sp.end))
                } else if sp.end + 1 == caret && bytes.get(sp.end) == Some(&b' ') {
                    // 刚补全完 `#skill ` / `@file ` 或 `[图片 #1] ` 后按一次退格即连带尾部单空格整块移除
                    Some((sp.start, caret))
                } else {
                    None
                }
            })
        } else {
            spans.into_iter().find_map(|sp| {
                if sp.start <= caret && caret < sp.end {
                    let end = if bytes.get(sp.end) == Some(&b' ') {
                        sp.end + 1
                    } else {
                        sp.end
                    };
                    Some((sp.start, end))
                } else {
                    None
                }
            })
        };

        let Some((del_start, del_end)) = target else {
            return false;
        };

        self.agent.composer.set_caret(del_start, false);
        self.agent.composer.set_caret(del_end, true);
        self.agent.composer.delete(Unit::Char, false);
        self.sync_composer_atoms_and_images();
        self.on_agent_composer_changed();
        true
    }

    /// 左右方向键跨越原子元素时整块跳过，防止光标停留在 `[图片 #1]`、`#skill`、`@path` 内部。
    ///
    /// 参数:
    /// - `forward`: `false` 为左箭头，`true` 为右箭头
    /// - `shift`: 是否正在扩展文本选区
    ///
    /// 返回:
    /// - 若由原子跳转处理则返回 `true`
    pub(crate) fn composer_try_atomic_arrow(&mut self, forward: bool, shift: bool) -> bool {
        if shift || self.agent.completion_menu.is_some() {
            return false;
        }
        let (sel_from, sel_to) = self.agent.composer.selection();
        if sel_from != sel_to {
            return false;
        }
        let text = self.agent.composer.text();
        let caret = self.agent.composer.caret();
        let spans = self.composer_atom_spans();
        if !forward {
            if caret == 0 {
                return false;
            }
            let prev = text[..caret]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i);
            if let Some(sp) = spans.into_iter().find(|s| prev >= s.start && prev < s.end) {
                self.agent.composer.set_caret(sp.start, false);
                self.request_redraw();
                return true;
            }
        } else if caret < text.len()
            && let Some(sp) = spans
                .into_iter()
                .find(|s| caret >= s.start && caret < s.end)
        {
            self.agent.composer.set_caret(sp.end, false);
            self.request_redraw();
            return true;
        }
        false
    }

    /// 同步输入台正文与已附加图片/原子令牌集合：正文被剪切、全选清空或退格删掉占位文本时自动裁剪对应附件。
    pub(crate) fn sync_composer_atoms_and_images(&mut self) {
        let text = self.agent.composer.text().to_owned();
        self.agent.attached_images.retain(|img| {
            img.label.is_empty()
                || !is_image_placeholder_label(&img.label)
                || text.contains(&img.label)
        });
        self.agent
            .composer_committed_atoms
            .retain(|tok| text.contains(tok.as_str()));
        if self.agent.attached_images.is_empty() && text.trim().is_empty() {
            self.agent.next_image_seq = 0;
        }
        self.sync_composer_pasted_blocks();
    }

    /// 点击输入台缩略图右上角 `×`：移除该图片并联动删除输入框正文中的 `[图片 #N]` 占位文本。
    pub(crate) fn remove_composer_image_at(&mut self, idx: usize) {
        if idx >= self.agent.attached_images.len() {
            return;
        }
        let removed = self.agent.attached_images.remove(idx);
        // 1. 【Winc Agent】【附件移除】从末尾删除同一图片的全部正文引用，保留其他图片原有编号
        while !removed.label.is_empty()
            && let Some(pos) = self.agent.composer.text().rfind(&removed.label)
        {
            let text = self.agent.composer.text();
            let mut start = pos;
            let mut end = pos + removed.label.len();
            if text.as_bytes().get(end) == Some(&b' ') {
                end += 1;
            } else if start > 0 && text.as_bytes().get(start - 1) == Some(&b' ') {
                start -= 1;
            }
            self.agent.composer.set_caret(start, false);
            self.agent.composer.set_caret(end, true);
            self.agent.composer.delete(Unit::Char, false);
        }
        self.sync_composer_atoms_and_images();
        self.on_agent_composer_changed();
    }

    /// 点击输入台第 `idx` 张图片缩略图：在内置图片查看器中打开原图（支持拖动、缩放与旋转）。
    pub(crate) fn open_composer_image(&mut self, idx: usize) {
        let Some(img) = self.agent.attached_images.get(idx).cloned() else {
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

    /// 点击时间线用户气泡内 `entry_id` 的第 `image_idx` 张图片：在内置图片查看器中打开原图。
    pub(crate) fn open_user_bubble_image(&mut self, entry_id: u64, image_idx: usize) {
        let chip = self
            .agent
            .transcript
            .entries
            .iter()
            .find(|e| e.id == entry_id)
            .and_then(|e| match &e.kind {
                EntryKind::User { images, .. } => images.get(image_idx).cloned(),
                _ => None,
            });
        let Some(chip) = chip else {
            return;
        };
        self.open_agent_image_viewer(
            &chip.label,
            chip.path.as_deref(),
            chip.mime_type.as_deref(),
            chip.base64_data.as_deref(),
        );
    }

    /// 在 Winc 内置图片查看器浮层中打开指定图片（支持拖动、缩放、旋转及外部回退）。
    pub(super) fn open_agent_image_viewer(
        &mut self,
        label: &str,
        path: Option<&str>,
        mime_type: Option<&str>,
        base64_data: Option<&str>,
    ) {
        self.open_builtin_image_viewer(label, path, mime_type, base64_data);
    }
}
