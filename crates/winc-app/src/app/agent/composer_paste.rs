//! 【Winc Agent】【输入台大段粘贴自动折叠引擎】
//! 1. 拦截 `Cmd/Ctrl+V` 文本粘贴，达到阈值（`>= 8 行` 或 `>= 600 字符`）时折叠为原子占位 `[已粘贴 #N · M行]`；
//! 2. 支持 `Cmd/Ctrl+Shift+V` 原样直贴不折叠、点击胶囊还原正文、单键退格整块删除与自动回收；
//! 3. 发送消息或插话引导前将正文中的折叠占位无缝展开为完整原文投递给后端。

use crate::field::Unit;

use super::App;

/// 触发大段粘贴自动折叠的最小逻辑行数阈值。
pub(crate) const LARGE_PASTE_MIN_LINES: usize = 8;
/// 触发大段粘贴自动折叠的最小字符数阈值。
pub(crate) const LARGE_PASTE_MIN_CHARS: usize = 600;

/// 存储在输入台内存中的单条已折叠大段粘贴原文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PastedTextBlock {
    /// 单调递增序号（用于生成 `[已粘贴 #1 · 42行]`）。
    pub(crate) seq: usize,
    /// 插入输入框正文的原子占位标签。
    pub(crate) label: String,
    /// 原始粘贴文本（已归一化 `\r\n` -> `\n`）。
    pub(crate) content: String,
    /// 逻辑行数（按 `\n` 计数，至少为 1）。
    pub(crate) line_count: usize,
    /// Unicode 标量字符数。
    pub(crate) char_count: usize,
}

impl PastedTextBlock {
    /// 返回用于悬停提示的首行非空摘要片段（最多 72 个字符）。
    pub(crate) fn preview_line(&self) -> String {
        let first = self
            .content
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("");
        let mut out = String::new();
        for (idx, ch) in first.chars().enumerate() {
            if idx >= 72 {
                out.push('…');
                break;
            }
            out.push(ch);
        }
        out
    }
}

/// 归一化剪贴板文本换行符（`\r\n` / `\r` 统一转为 `\n`）。
pub(crate) fn normalize_pasted_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// 判断粘贴文本是否达到自动折叠为原子胶囊的阈值（`>= 8 行` 或 `>= 600 字符`）。
///
/// 参数:
/// - `normalized`: 已归一化换行的纯文本
///
/// 返回:
/// - 达到折叠阈值时返回 `true`
pub(crate) fn should_fold_pasted_text(normalized: &str) -> bool {
    let lines = count_logical_lines(normalized);
    if lines >= LARGE_PASTE_MIN_LINES {
        return true;
    }
    normalized.chars().count() >= LARGE_PASTE_MIN_CHARS
}

/// 统计归一化文本的逻辑行数（空串返回 0，否则按 `\n` 数量 + 1）。
pub(crate) fn count_logical_lines(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    text.as_bytes().iter().filter(|&&b| b == b'\n').count() + 1
}

/// 将草稿正文中的所有已折叠占位标签替换为对应的完整原文。
///
/// 参数:
/// - `text`: 输入框原始正文
/// - `blocks`: 当前草稿关联的大段粘贴块列表
///
/// 返回:
/// - 已还原全部大段粘贴原文的完整文本
pub(crate) fn expand_pasted_placeholders(text: &str, blocks: &[PastedTextBlock]) -> String {
    if blocks.is_empty() || text.is_empty() {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    for block in blocks {
        if !block.label.is_empty() && out.contains(&block.label) {
            out = out.replace(&block.label, &block.content);
        }
    }
    out
}

impl App {
    /// 尝试从系统剪贴板读取纯文本并按阈值折叠插入到 Agent 输入框；返回是否已消费粘贴动作。
    ///
    /// 参数:
    /// - `allow_fold`: `true` 表示按常规 `Cmd/Ctrl+V` 策略对大段文本自动折叠；`false` 表示 `Shift+V` 强制原样直贴
    ///
    /// 返回:
    /// - 剪贴板存在非空文本并已完成插入时返回 `true`
    pub(crate) fn paste_text_into_agent_composer(&mut self, allow_fold: bool) -> bool {
        let Some(raw) = self.clipboard.text() else {
            return false;
        };
        if raw.is_empty() {
            return false;
        }
        self.insert_pasted_text_into_composer(&raw, allow_fold);
        true
    }

    /// 【Winc Agent】【输入台大段粘贴】将给定文本按阈值折叠为原子胶囊或直接写入输入框。
    ///
    /// 参数:
    /// - `raw`: 待粘贴原始文本
    /// - `allow_fold`: 是否允许超过阈值时自动折叠
    pub(crate) fn insert_pasted_text_into_composer(&mut self, raw: &str, allow_fold: bool) {
        let normalized = normalize_pasted_newlines(raw);
        if normalized.is_empty() {
            return;
        }

        // 1. 未达阈值或用户显式 Shift+V 原样粘贴时直接写入多行输入框
        if !allow_fold || !should_fold_pasted_text(&normalized) {
            self.agent.composer.insert(&normalized);
            self.on_agent_composer_changed();
            return;
        }

        // 2. 达到阈值：登记至 `pasted_blocks` 并在光标处插入紧凑原子占位 `[已粘贴 #N · M行]`
        self.agent.next_paste_seq = self.agent.next_paste_seq.saturating_add(1);
        let seq = self.agent.next_paste_seq;
        let line_count = count_logical_lines(&normalized).max(1);
        let char_count = normalized.chars().count();
        let label = format!("[已粘贴 #{seq} · {line_count}行]");
        self.agent.pasted_blocks.push(PastedTextBlock {
            seq,
            label: label.clone(),
            content: normalized,
            line_count,
            char_count,
        });

        let needs_space_before = self.agent.composer.caret() > 0
            && !self.agent.composer.text()[..self.agent.composer.caret()]
                .ends_with(char::is_whitespace);
        let inserted = if needs_space_before {
            format!(" {label} ")
        } else {
            format!("{label} ")
        };
        self.agent.composer.insert(&inserted);
        self.agent.push_toast(
            format!("已折叠大段粘贴（{line_count} 行 / {char_count} 字），点击胶囊可展开编辑"),
            false,
        );
        self.on_agent_composer_changed();
    }

    /// 同步回收已从输入框正文中删除的折叠粘贴块，并在正文清空时重置序号与展开高度。
    pub(crate) fn sync_composer_pasted_blocks(&mut self) {
        let text = self.agent.composer.text();
        self.agent
            .pasted_blocks
            .retain(|blk| !blk.label.is_empty() && text.contains(&blk.label));
        if self.agent.pasted_blocks.is_empty() && text.trim().is_empty() {
            self.agent.next_paste_seq = 0;
        }
        if text.trim().is_empty() && self.agent.composer_expanded {
            self.agent.composer_expanded = false;
        }
    }

    /// 点击输入台大段粘贴胶囊主体：将该折叠块原地还原为可编辑正文。
    ///
    /// 参数:
    /// - `idx`: `pasted_blocks` 下标
    pub(crate) fn expand_composer_pasted_block(&mut self, idx: usize) {
        if idx >= self.agent.pasted_blocks.len() {
            return;
        }
        let block = self.agent.pasted_blocks.remove(idx);
        let text = self.agent.composer.text().to_owned();
        if let Some(pos) = text.find(&block.label) {
            let end = pos + block.label.len();
            self.agent.composer.set_caret(pos, false);
            self.agent.composer.set_caret(end, true);
            self.agent.composer.insert(&block.content);
        } else {
            self.agent.composer.insert(&block.content);
        }
        self.focus = crate::app::Focus::Agent(super::AgentFocus::Composer);
        self.on_agent_composer_changed();
    }

    /// 点击输入台大段粘贴胶囊右侧 `×`：移除该粘贴块及其在正文中的原子占位文本。
    ///
    /// 参数:
    /// - `idx`: `pasted_blocks` 下标
    pub(crate) fn remove_composer_pasted_block(&mut self, idx: usize) {
        if idx >= self.agent.pasted_blocks.len() {
            return;
        }
        let block = self.agent.pasted_blocks.remove(idx);
        let text = self.agent.composer.text().to_owned();
        if let Some(pos) = text.find(&block.label) {
            let mut start = pos;
            let mut end = pos + block.label.len();
            if text.as_bytes().get(end) == Some(&b' ') {
                end += 1;
            } else if start > 0 && text.as_bytes().get(start - 1) == Some(&b' ') {
                start -= 1;
            }
            self.agent.composer.set_caret(start, false);
            self.agent.composer.set_caret(end, true);
            self.agent.composer.delete(Unit::Char, false);
        }
        self.on_agent_composer_changed();
    }

    /// 切换输入台临时展开/收起高度模式。
    pub(crate) fn toggle_agent_composer_expanded(&mut self) {
        self.agent.composer_expanded = !self.agent.composer_expanded;
        self.focus = crate::app::Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_threshold_and_placeholder_expansion_work() {
        let short = "line1\nline2\nline3";
        assert!(!should_fold_pasted_text(short));

        let eight_lines = (1..=8).map(|i| format!("row {i}")).collect::<Vec<_>>().join("\n");
        assert!(should_fold_pasted_text(&eight_lines));

        let long_single = "a".repeat(LARGE_PASTE_MIN_CHARS);
        assert!(should_fold_pasted_text(&long_single));

        let block = PastedTextBlock {
            seq: 1,
            label: "[已粘贴 #1 · 8行]".into(),
            content: eight_lines.clone(),
            line_count: 8,
            char_count: eight_lines.len(),
        };
        let expanded = expand_pasted_placeholders("请排查：\n[已粘贴 #1 · 8行]\n谢谢", &[block]);
        assert_eq!(expanded, format!("请排查：\n{eight_lines}\n谢谢"));
    }
}
