//! 助手 Markdown 消息排版缓存（复用 `winc-preview::markdown` 与 `winc-typeset`）。
//!
//! 按消息 ID 与内容长度缓存解析结果与排版块，确保流式增量与 60fps 滚动时零重复全量重排。

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui_render::{Color, Frame};
use winc_preview::markdown::Block;
use winc_typeset::{Colors, Cx, Env, LaidBlock, Memo};

use super::path_links::{PathProbeCache, enrich_markdown_blocks_with_roots};
use crate::theme::PROSE_FONT;

/// 代码块顶部操作栏高度（逻辑像素，展示语言标签与复制/插入按钮）。
pub(crate) const CODE_BLOCK_HEADER_H: f32 = 28.0;

/// 单条助手消息的 Markdown 解析与排版缓存条目。
pub(crate) struct CachedMarkdownEntry {
    pub(crate) source_len: usize,
    pub(crate) width_bits: u32,
    pub(crate) dark: bool,
    pub(crate) base_size_bits: u32,
    pub(crate) cwd_hash: u64,
    pub(crate) probe_epoch: u64,
    /// `(纵坐标偏移, 横坐标偏移, 已排版块)`，与绘制层严格一一对齐。
    pub(crate) blocks: Vec<(f32, f32, Arc<LaidBlock>)>,
    /// 各块文本在当前消息展平字符流中的起始字符偏移（供精确字符拖选与高亮使用）。
    pub(crate) block_starts: Vec<usize>,
    /// 当前消息全部可拖选字符总数。
    pub(crate) total_chars: usize,
    pub(crate) total_height: f32,
    /// 代码块原文及起止坐标，供「复制 / 插入编辑器」交互按钮命中。
    pub(crate) code_blocks: Vec<CodeBlockMeta>,
    /// 已完成本地路径注记的 Markdown AST 块（仅宽屏缩放/主题切换时直接复用，零重复解析与磁盘探测）。
    parsed_blocks: Vec<Block>,
}

/// 零堆分配计算 `cwd` 与有序去重额外根目录的组合指纹（用于每帧排版缓存快判）。
///
/// 参数:
/// - `cwd`: 当前活跃工作区根目录
/// - `extra`: 有序去重的额外工作区根目录迭代器
///
/// 返回:
/// - 与根目录列表顺序和内容对应的 64 位哈希值
pub(crate) fn hash_path_roots<'a>(
    cwd: &Path,
    extra: impl IntoIterator<Item = &'a Path>,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    cwd.hash(&mut hasher);
    let mut count = 0usize;
    for root in extra {
        root.hash(&mut hasher);
        count += 1;
    }
    count.hash(&mut hasher);
    hasher.finish()
}

/// 助手回复中抽取出的独立代码块元信息。
#[derive(Debug, Clone)]
pub(crate) struct CodeBlockMeta {
    pub(crate) lang: String,
    pub(crate) code: String,
    /// 相对本条消息顶部的代码卡片起始纵坐标（逻辑像素）。
    pub(crate) top_y: f32,
    /// 代码正文排版块高度（不含顶部操作栏，逻辑像素）。
    pub(crate) body_h: f32,
}

/// Agent 对话流的 Markdown 解析与字形缓存容器。
#[derive(Default)]
pub(crate) struct AgentMarkdownCache {
    pub(crate) entries: HashMap<u64, CachedMarkdownEntry>,
    pub(crate) memo: Memo,
    pub(crate) path_probe: PathProbeCache,
}

impl AgentMarkdownCache {
    /// 清空全部已缓存的消息排版结果与本地路径探测状态。
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.memo = Memo::default();
        self.path_probe.invalidate();
    }

    /// 刷新路径探测纪元号（磁盘文件增删后触发已缓存消息按需重验可点击路径）。
    pub(crate) fn bump_probe_epoch(&mut self) {
        self.path_probe.invalidate();
    }

    /// 零堆分配检查指定消息排版缓存是否与当前文本长度、列宽、字号、主题、工作区指纹及探测纪元完全一致。
    ///
    /// 参数:
    /// - `entry_id`: 助手消息条目 ID
    /// - `source_len`: 消息源文本字节长度
    /// - `width`: 居中阅读列逻辑宽度
    /// - `base_size`: 正文字号（逻辑像素）
    /// - `dark`: 当前是否为暗色主题
    /// - `cwd_hash`: 由 [`hash_path_roots`] 计算的工作区根目录指纹
    ///
    /// 返回:
    /// - 缓存完全新鲜可直接跳过重排时返回 `true`
    pub(crate) fn is_fresh(
        &self,
        entry_id: u64,
        source_len: usize,
        width: f32,
        base_size: f32,
        dark: bool,
        cwd_hash: u64,
    ) -> bool {
        let w_bits = width.max(80.0).round().to_bits();
        let b_bits = base_size.round().to_bits();
        let probe_epoch = self.path_probe.epoch;
        self.entries.get(&entry_id).is_some_and(|e| {
            e.source_len == source_len
                && e.width_bits == w_bits
                && e.dark == dark
                && e.base_size_bits == b_bits
                && e.cwd_hash == cwd_hash
                && e.probe_epoch == probe_epoch
        })
    }

    /// 取得或按当前主题/宽度/工作区重排指定 `entry_id` 的助手 Markdown 正文。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn get_or_layout(
        &mut self,
        entry_id: u64,
        text: &str,
        cwd: &Path,
        extra_roots: &[PathBuf],
        width: f32,
        base_size: f32,
        frame: &mut Frame<'_>,
        text_color: Color,
        muted_color: Color,
        accent_color: Color,
        surface: Color,
        dark: bool,
        token: &dyn Fn(winc_syntax::TokenKind) -> Color,
    ) -> &CachedMarkdownEntry {
        let w_bits = width.max(80.0).round().to_bits();
        let b_bits = base_size.round().to_bits();
        let cwd_hash = hash_path_roots(cwd, extra_roots.iter().map(PathBuf::as_path));
        let probe_epoch = self.path_probe.epoch;
        if self.is_fresh(entry_id, text.len(), width, base_size, dark, cwd_hash) {
            return self.entries.get(&entry_id).expect("checked above");
        }

        self.memo.prepare(winc_typeset::memo_key(|h| {
            w_bits.hash(h);
            b_bits.hash(h);
            dark.hash(h);
        }));

        // 1. 若仅列宽/字号/明暗主题变化而文本长度、工作区指纹与探测纪元未变，直接复用已增强 AST，零重解析与零磁盘探测
        let reused_blocks = self.entries.remove(&entry_id).and_then(|old| {
            (old.source_len == text.len()
                && old.cwd_hash == cwd_hash
                && old.probe_epoch == probe_epoch)
                .then_some(old.parsed_blocks)
        });
        let parsed_blocks = match reused_blocks {
            Some(blocks) => blocks,
            None => {
                let mut parsed = winc_preview::markdown::parse(text);
                enrich_markdown_blocks_with_roots(
                    &mut parsed.blocks,
                    cwd,
                    extra_roots,
                    &mut self.path_probe,
                );
                parsed.blocks
            }
        };
        let empty_images = HashMap::new();
        let empty_toggled = HashSet::new();
        let no_image_path = |_: &str| None;
        let mut cx = Cx {
            frame,
            base: base_size,
            prose: PROSE_FONT,
            token,
            surface,
            accent: accent_color,
            colors: Colors::new(text_color, muted_color, accent_color, dark),
            dark,
            images: &empty_images,
            image_path: &no_image_path,
            wanted: Vec::new(),
            memo: &mut self.memo,
            toggled: &empty_toggled,
            text: String::new(),
            chars: 0,
            raw: None,
            cell: None,
            preedit: false,
            line_numbers: false,
            tall: 0.0,
            repeat: 0,
            toggles: HashMap::new(),
            bleed: (0.0, 0.0),
        };
        let env = Env {
            color: text_color,
            depth: 0,
        };

        let mut blocks = Vec::with_capacity(parsed_blocks.len());
        let mut block_starts = Vec::with_capacity(parsed_blocks.len());
        let mut total_chars = 0usize;
        let mut code_blocks = Vec::new();
        let mut y = 0.0f32;
        let lay_width = width.max(80.0);

        for block in &parsed_blocks {
            let mut out = winc_typeset::Out::default();
            cx.text.clear();
            cx.chars = 0;
            cx.toggles.clear();
            cx.memo.take_touched();
            let is_code = matches!(block, Block::Code { .. });
            let block_w = if is_code {
                (lay_width - 2.0).max(78.0)
            } else {
                lay_width
            };
            let flow = cx.block(block, 0.0, 0.0, block_w, env, &mut out);
            let h = flow.height;
            let (block_x, block_y) = if let Block::Code { lang, text, .. } = block {
                let card_top = y;
                code_blocks.push(CodeBlockMeta {
                    lang: lang.clone(),
                    code: text.clone(),
                    top_y: card_top,
                    body_h: h,
                });
                y += CODE_BLOCK_HEADER_H;
                (1.0, y)
            } else {
                (0.0, y)
            };
            let laid = LaidBlock::new(
                h,
                out.items,
                out.anchors,
                cx.text.as_str().into(),
                cx.chars,
                cx.memo.take_touched(),
            );
            block_starts.push(total_chars);
            total_chars += laid.chars;
            blocks.push((block_y, block_x, Arc::new(laid)));
            y += h + if is_code { 8.0 } else { 6.0 };
        }

        let entry = CachedMarkdownEntry {
            source_len: text.len(),
            width_bits: w_bits,
            dark,
            base_size_bits: b_bits,
            cwd_hash,
            probe_epoch,
            blocks,
            block_starts,
            total_chars,
            total_height: y.max(base_size * 1.4),
            code_blocks,
            parsed_blocks,
        };
        self.entries.insert(entry_id, entry);
        self.entries.get(&entry_id).expect("just inserted")
    }
}
