//! 【Winc Agent】【AI 回复文本拖选与复制】基于 `winc_typeset::LaidBlock` 精确逐字符宽度，
//! 支持在助手回复的段落、标题、列表、引用与代码块上自由拖选、双击选词、三击选段、
//! 跨消息连续拖选与 `Ctrl/Cmd+C` 复制。

use winc_typeset::Item;

use super::typeset_cache::CachedMarkdownEntry;
use super::{App, Focus};
use crate::app::Drag;
use crate::app::preview::markdown::laid::line_box;

/// 助手回复文本选区的单个端点（条目 ID + 该条目展平字符流中的字符偏移）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AssistantTextPos {
    pub(crate) entry_id: u64,
    pub(crate) char_offset: usize,
}

/// 助手回复文本拖选区（支持正向、反向及跨多条助手消息连续选区）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AgentTextSelection {
    pub(crate) anchor: AssistantTextPos,
    pub(crate) head: AssistantTextPos,
}

impl App {
    /// 判断当前是否存在非空的 AI 回复文本选区。
    pub(crate) fn has_agent_text_selection(&self) -> bool {
        self.agent
            .text_selection
            .is_some_and(|sel| sel.anchor != sel.head)
    }

    /// 清除当前 AI 回复文本选区。
    pub(crate) fn clear_agent_text_selection(&mut self) {
        if self.agent.text_selection.take().is_some() {
            self.request_redraw();
        }
    }

    /// 在窗口坐标 `(x, y)` 处定位助手回复文本的精确字符位置。
    ///
    /// 参数:
    /// - `x`: 窗口逻辑横坐标
    /// - `y`: 窗口逻辑纵坐标
    /// - `strict`: 为 `true` 时仅在指针位于助手正文矩形内（含 8px 左右容差）时命中；为 `false` 时供拖拽期间吸附至最近条目
    ///
    /// 返回:
    /// - 命中的 `(entry_id, char_offset)`
    pub(crate) fn assistant_text_pos_at(
        &self,
        x: f32,
        y: f32,
        strict: bool,
    ) -> Option<AssistantTextPos> {
        let boxes = &self.hits.agent.assistant_boxes;
        if boxes.is_empty() {
            return None;
        }
        let timeline = self.hits.agent.timeline_rect;
        if strict && !timeline.contains(x, y) {
            return None;
        }

        // 1. 选取目标助手正文框（严格模式要求落在框内，拖拽模式取纵向距离最近的一条）
        let target_box = if strict {
            boxes.iter().find(|b| {
                let slack = 8.0;
                x >= b.rect.x - slack
                    && x <= b.rect.right() + slack
                    && y >= b.rect.y - 2.0
                    && y <= b.rect.bottom() + 2.0
            })?
        } else {
            boxes.iter().min_by(|a, b| {
                let da = (a.rect.y - y).max(y - a.rect.bottom()).max(0.0);
                let db = (b.rect.y - y).max(y - b.rect.bottom()).max(0.0);
                da.total_cmp(&db)
            })?
        };

        let cached = self.agent.markdown_cache.entries.get(&target_box.entry_id)?;
        let offset = char_offset_in_cached(cached, target_box.rect.x, target_box.rect.y, x, y)?;
        Some(AssistantTextPos {
            entry_id: target_box.entry_id,
            char_offset: offset,
        })
    }

    /// 处理在 AI 回复正文上的鼠标左键按下：单击定位起点、双击选词、三击选中整段、`Shift` 扩展选区。
    ///
    /// 参数:
    /// - `x`: 窗口逻辑横坐标
    /// - `y`: 窗口逻辑纵坐标
    ///
    /// 返回:
    /// - `true` 表示命中助手正文并已启动拖选；`false` 表示未命中助手正文
    pub(crate) fn press_agent_assistant_text(&mut self, x: f32, y: f32) -> bool {
        let Some(pos) = self.assistant_text_pos_at(x, y, true) else {
            return false;
        };
        let count = self.click_count(x, y);
        let shift = self.pointer.modifiers.shift_key();
        let next = if count >= 3 {
            self.assistant_block_range(pos)
        } else if count == 2 {
            self.assistant_word_range(pos)
        } else if shift
            && let Some(prev) = self.agent.text_selection
        {
            AgentTextSelection {
                anchor: prev.anchor,
                head: pos,
            }
        } else {
            AgentTextSelection {
                anchor: pos,
                head: pos,
            }
        };
        self.agent.text_selection = Some(next);
        self.focus = Focus::Agent(super::AgentFocus::Panel);
        self.pointer.drag = Drag::AgentText;
        self.request_redraw();
        true
    }

    /// 拖动鼠标期间实时更新 AI 回复文本选区终点，并在贴近视口上下沿时微幅滚动时间线。
    ///
    /// 参数:
    /// - `x`: 当前窗口逻辑横坐标
    /// - `y`: 当前窗口逻辑纵坐标
    pub(in crate::app) fn drag_agent_assistant_text(&mut self, x: f32, y: f32) {
        let timeline = self.hits.agent.timeline_rect;
        if timeline.h > 40.0 && self.agent.timeline_max_scroll > 0.0 {
            if y < timeline.y + 18.0 {
                self.agent.auto_follow = false;
                self.agent.timeline_scroll_target = None;
                self.agent.timeline_scroll = (self.agent.timeline_scroll - 16.0).max(0.0);
            } else if y > timeline.bottom() - 18.0 {
                self.agent.timeline_scroll_target = None;
                self.agent.timeline_scroll =
                    (self.agent.timeline_scroll + 16.0).min(self.agent.timeline_max_scroll);
                self.agent.auto_follow =
                    self.agent.timeline_scroll >= self.agent.timeline_max_scroll - 2.0;
            }
        }
        if let Some(pos) = self.assistant_text_pos_at(x, y, false)
            && let Some(sel) = &mut self.agent.text_selection
            && sel.head != pos
        {
            sel.head = pos;
            self.request_redraw();
        }
    }

    /// 计算指定助手条目在当前选区下需要绘制高亮底色的字符范围 `[from, to)`。
    ///
    /// 参数:
    /// - `entry_id`: 助手条目 ID
    /// - `total_chars`: 该条目展平后的总字符数
    ///
    /// 返回:
    /// - 有重叠选区时返回 `Some((start_char, end_char))`
    pub(crate) fn agent_text_selection_for_entry(
        &self,
        entry_id: u64,
        total_chars: usize,
    ) -> Option<(usize, usize)> {
        let (start, end) = self.ordered_agent_text_selection()?;
        if start == end || total_chars == 0 {
            return None;
        }
        if start.entry_id == end.entry_id {
            if entry_id != start.entry_id {
                return None;
            }
            let a = start.char_offset.min(total_chars);
            let b = end.char_offset.min(total_chars);
            return (a < b).then_some((a, b));
        }
        // `Transcript` 条目 ID 严格单调递增，O(1) 比较即可判定跨消息选区区间，避免绘制阶段 O(N^2) 扫描
        if entry_id < start.entry_id || entry_id > end.entry_id {
            return None;
        }
        if entry_id == start.entry_id {
            let a = start.char_offset.min(total_chars);
            (a < total_chars).then_some((a, total_chars))
        } else if entry_id == end.entry_id {
            let b = end.char_offset.min(total_chars);
            (b > 0).then_some((0, b))
        } else {
            Some((0, total_chars))
        }
    }

    /// 抽取当前 AI 回复选区对应的纯文本内容（支持跨块与跨消息拼接）。
    ///
    /// 返回:
    /// - 选区非空时返回选中文本字符串
    pub(crate) fn agent_selected_text(&self) -> Option<String> {
        let (start, end) = self.ordered_agent_text_selection()?;
        if start == end {
            return None;
        }
        let s_idx = self.entry_order_index(start.entry_id)?;
        let e_idx = self.entry_order_index(end.entry_id)?;
        let mut out = String::new();

        for entry in &self.agent.transcript.entries[s_idx..=e_idx] {
            let Some(cached) = self.agent.markdown_cache.entries.get(&entry.id) else {
                continue;
            };
            let Some((a, b)) = self.agent_text_selection_for_entry(entry.id, cached.total_chars)
            else {
                continue;
            };
            let piece = extract_cached_text(cached, a, b);
            if piece.is_empty() {
                continue;
            }
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&piece);
        }
        let trimmed = out.trim_end_matches('\n');
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    /// 将当前拖选中的 AI 回复文本写入系统剪贴板并给出轻提示。
    ///
    /// 返回:
    /// - `true` 表示已成功复制非空选区
    pub(crate) fn copy_agent_text_selection(&mut self) -> bool {
        let Some(text) = self.agent_selected_text() else {
            return false;
        };
        let _ = self.clipboard.set_text(text, false);
        self.agent.push_toast("已复制选中内容", false);
        self.request_redraw();
        true
    }

    /// 全选当前选中（或最后一条）AI 回复的完整正文（`Ctrl/Cmd+A`）。
    ///
    /// 返回:
    /// - `true` 表示成功选中一条助手回复
    pub(crate) fn select_all_agent_assistant_entry(&mut self) -> bool {
        let target_id = self
            .agent
            .text_selection
            .map(|s| s.head.entry_id)
            .or_else(|| {
                self.hits
                    .agent
                    .assistant_boxes
                    .last()
                    .map(|b| b.entry_id)
            });
        let Some(entry_id) = target_id else {
            return false;
        };
        let Some(cached) = self.agent.markdown_cache.entries.get(&entry_id) else {
            return false;
        };
        if cached.total_chars == 0 {
            return false;
        }
        self.agent.text_selection = Some(AgentTextSelection {
            anchor: AssistantTextPos {
                entry_id,
                char_offset: 0,
            },
            head: AssistantTextPos {
                entry_id,
                char_offset: cached.total_chars,
            },
        });
        self.request_redraw();
        true
    }

    /// 按对话时间线先后顺序返回规范化的 `(起点, 终点)`（基于严格递增 `entry_id` 实现 O(1) 排序）。
    fn ordered_agent_text_selection(&self) -> Option<(AssistantTextPos, AssistantTextPos)> {
        let sel = self.agent.text_selection?;
        if (sel.anchor.entry_id, sel.anchor.char_offset)
            <= (sel.head.entry_id, sel.head.char_offset)
        {
            Some((sel.anchor, sel.head))
        } else {
            Some((sel.head, sel.anchor))
        }
    }

    /// 查询条目 ID 在当前对话 `entries` 中的顺序下标（利用单调递增 ID 优先二分查找）。
    fn entry_order_index(&self, entry_id: u64) -> Option<usize> {
        self.agent
            .transcript
            .entries
            .binary_search_by_key(&entry_id, |e| e.id)
            .ok()
            .or_else(|| {
                self.agent
                    .transcript
                    .entries
                    .iter()
                    .position(|e| e.id == entry_id)
            })
    }

    /// 计算双击位置所属的连续词范围（字母数字下划线 / 连续中日韩字符 / 单标点）。
    fn assistant_word_range(&self, pos: AssistantTextPos) -> AgentTextSelection {
        let Some(cached) = self.agent.markdown_cache.entries.get(&pos.entry_id) else {
            return AgentTextSelection {
                anchor: pos,
                head: pos,
            };
        };
        let all = extract_cached_text(cached, 0, cached.total_chars);
        let chars: Vec<char> = all.chars().collect();
        if chars.is_empty() {
            return AgentTextSelection {
                anchor: pos,
                head: pos,
            };
        }
        let idx = pos.char_offset.min(chars.len().saturating_sub(1));
        let kind = char_word_class(chars[idx]);
        let mut lo = idx;
        while lo > 0 && char_word_class(chars[lo - 1]) == kind && kind != 0 {
            lo -= 1;
        }
        let mut hi = idx + 1;
        while hi < chars.len() && char_word_class(chars[hi]) == kind && kind != 0 {
            hi += 1;
        }
        AgentTextSelection {
            anchor: AssistantTextPos {
                entry_id: pos.entry_id,
                char_offset: lo,
            },
            head: AssistantTextPos {
                entry_id: pos.entry_id,
                char_offset: hi,
            },
        }
    }

    /// 计算三击位置所属 Markdown 块的起止字符范围。
    fn assistant_block_range(&self, pos: AssistantTextPos) -> AgentTextSelection {
        let Some(cached) = self.agent.markdown_cache.entries.get(&pos.entry_id) else {
            return AgentTextSelection {
                anchor: pos,
                head: pos,
            };
        };
        let bi = cached
            .block_starts
            .partition_point(|&s| s <= pos.char_offset)
            .saturating_sub(1);
        let lo = cached.block_starts.get(bi).copied().unwrap_or(0);
        let hi = cached
            .blocks
            .get(bi)
            .map_or(lo, |(_, _, b)| lo + b.chars);
        AgentTextSelection {
            anchor: AssistantTextPos {
                entry_id: pos.entry_id,
                char_offset: lo,
            },
            head: AssistantTextPos {
                entry_id: pos.entry_id,
                char_offset: hi,
            },
        }
    }
}

/// 在单条已排版助手缓存中按 `(x, y)` 二分定位目标垂直块并查找距离最近的字符缝偏移。
fn char_offset_in_cached(
    cached: &CachedMarkdownEntry,
    origin_x: f32,
    origin_y: f32,
    x: f32,
    y: f32,
) -> Option<usize> {
    if cached.blocks.is_empty() {
        return None;
    }
    // 1. `blocks` 严格按 `block_top` 升序排列，先二分定位包含 `y` 的邻域块（至多检查 3 个块，替代全消息线性扫描）
    let pivot = cached
        .blocks
        .partition_point(|(top, _, block)| origin_y + *top + block.height < y);
    let lo = pivot.saturating_sub(1);
    let hi = (pivot + 1).min(cached.blocks.len().saturating_sub(1));

    let mut best: Option<((f32, f32), usize)> = None;
    for idx in lo..=hi {
        let (block_top, block_left, block) = &cached.blocks[idx];
        let b_start = cached.block_starts.get(idx).copied().unwrap_or(0);
        let bx = origin_x + *block_left;
        let by = origin_y + *block_top;
        for item in &block.items {
            let Item::Text {
                x: ix,
                baseline,
                font,
                span: Some(span),
                ..
            } = item
            else {
                continue;
            };
            let (y0, h) = line_box(by + *baseline, font.size);
            let dy = (y0 - y).max(y - (y0 + h)).max(0.0);
            if best.is_some_and(|((bdy, _), _)| bdy < dy) {
                continue;
            }
            let sx = bx + *ix;
            let width: f32 = span.advances.iter().sum();
            let dx = (sx - x).max(x - (sx + width)).max(0.0);
            if best.is_some_and(|(d, _)| d <= (dy, dx)) {
                continue;
            }
            let mut pen = sx;
            let mut at = span.advances.len();
            for (k, w) in span.advances.iter().enumerate() {
                if x < pen + w / 2.0 {
                    at = k;
                    break;
                }
                pen += w;
            }
            best = Some(((dy, dx), b_start + span.start + at));
        }
    }
    best.map(|(_, offset)| offset)
}

/// 从单条助手排版缓存中按字符范围 `[from, to)` 抽取展平文本。
fn extract_cached_text(cached: &CachedMarkdownEntry, from: usize, to: usize) -> String {
    if from >= to || cached.blocks.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    let first = cached
        .block_starts
        .partition_point(|&s| s <= from)
        .saturating_sub(1);
    for (i, (_, _, block)) in cached.blocks.iter().enumerate().skip(first) {
        let start = cached.block_starts[i];
        if start >= to {
            break;
        }
        let a = from.saturating_sub(start);
        let b = (to - start).min(block.chars);
        if a < b {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.extend(block.text.chars().skip(a).take(b - a));
        }
    }
    out
}

/// 区分字符词类用于双击选词：`1`=ASCII 词符、`2`=CJK 文字、`3`=空白、`0`=其他单字符。
fn char_word_class(c: char) -> u8 {
    if c.is_ascii_alphanumeric() || c == '_' {
        1
    } else if ('\u{4E00}'..='\u{9FFF}').contains(&c)
        || ('\u{3400}'..='\u{4DBF}').contains(&c)
        || ('\u{3040}'..='\u{30FF}').contains(&c)
        || ('\u{AC00}'..='\u{D7AF}').contains(&c)
    {
        2
    } else if c.is_whitespace() {
        3
    } else {
        0
    }
}
