//! 助手 Markdown 消息排版缓存（复用 `winc-preview::markdown` 与 `winc-typeset`）。
//!
//! 按消息 ID 与内容长度缓存解析结果与排版块，确保流式增量与 60fps 滚动时零重复全量重排。

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use cpui_render::{Color, Frame};
use winc_preview::markdown::Block;
use winc_typeset::{Colors, Cx, Env, LaidBlock, Memo};

use super::path_links::{PathProbeCache, enrich_markdown_blocks};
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

    /// 取得或按当前主题/宽度/工作区重排指定 `entry_id` 的助手 Markdown 正文。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn get_or_layout(
        &mut self,
        entry_id: u64,
        text: &str,
        cwd: &Path,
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
        let mut cwd_hasher = std::collections::hash_map::DefaultHasher::new();
        cwd.hash(&mut cwd_hasher);
        let cwd_hash = cwd_hasher.finish();
        let probe_epoch = self.path_probe.epoch;
        let valid = self.entries.get(&entry_id).is_some_and(|e| {
            e.source_len == text.len()
                && e.width_bits == w_bits
                && e.dark == dark
                && e.base_size_bits == b_bits
                && e.cwd_hash == cwd_hash
                && e.probe_epoch == probe_epoch
        });
        if valid {
            return self.entries.get(&entry_id).expect("checked above");
        }

        self.memo.prepare(winc_typeset::memo_key(|h| {
            w_bits.hash(h);
            b_bits.hash(h);
            dark.hash(h);
        }));

        let mut parsed = winc_preview::markdown::parse(text);
        enrich_markdown_blocks(&mut parsed.blocks, cwd, &mut self.path_probe);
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

        let mut blocks = Vec::with_capacity(parsed.blocks.len());
        let mut block_starts = Vec::with_capacity(parsed.blocks.len());
        let mut total_chars = 0usize;
        let mut code_blocks = Vec::new();
        let mut y = 0.0f32;
        let lay_width = width.max(80.0);

        for block in &parsed.blocks {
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
        };
        self.entries.insert(entry_id, entry);
        self.entries.get(&entry_id).expect("just inserted")
    }
}
