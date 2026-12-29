//! 【Winc Agent】【会话标题】截取包含搜索词的标题片段，保留原始大小写和完整字素。

use crate::view::truncate_end;
use cpui_render::{Font, Frame};
use std::borrow::Cow;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// 【Winc Agent】【标题预览】用 frame 按字号 size 和宽度 width 截取 text，返回可见文字及匹配 query 的字符下标。
pub(super) fn preview<'a>(
    frame: &mut Frame<'_>,
    text: &'a str,
    query: &str,
    size: f32,
    width: f32,
) -> (Cow<'a, str>, Vec<usize>) {
    let mut body = truncate_end(frame, text, size, width);
    let hits = match_ranges(text, query);
    let Some(first) = hits.first() else {
        return (body, Vec::new());
    };
    // 1. 【Winc Agent】【标题预览】命中超出可见前缀时移动起点，两端都为省略号留出宽度
    let mut start = 0;
    if matches!(body, Cow::Owned(_)) && first.end > body.trim_end_matches('…').len() {
        let font = Font::ui(size);
        let ellipsis = frame.measure(font, "…");
        let room = width - ellipsis - frame.measure(font, &text[first.clone()]);
        let suffix = frame.measure(font, &text[first.end..]);
        let mut left = room - suffix.min((room * 0.5).max(ellipsis));
        start = first.start;
        for (at, g) in text[..start].grapheme_indices(true).rev() {
            left -= frame.measure(font, g);
            if left < 0.0 {
                break;
            }
            start = at;
        }
        if start > 0 {
            body = truncate_end(frame, &text[start..], size, (width - ellipsis).max(0.0));
        }
    }
    // 2. 【Winc Agent】【标题着色】将原文字节范围映射到可见字符下标，跳过两端新增的省略号
    let visible = match &body {
        Cow::Owned(short) => short.strip_suffix('…').unwrap_or(short),
        Cow::Borrowed(full) => *full,
    };
    let mut marks = Vec::new();
    let mut ranges = hits.iter().peekable();
    for (i, (at, _)) in visible.char_indices().enumerate() {
        while ranges.peek().is_some_and(|r| r.end <= start + at) {
            ranges.next();
        }
        if ranges.peek().is_some_and(|r| r.contains(&(start + at))) {
            marks.push(usize::from(start > 0) + i);
        }
    }
    if start > 0 {
        body.to_mut().insert(0, '…');
    }
    (body, marks)
}

/// 【Winc Agent】【标题命中】按搜索的小写规则匹配 query，返回 text 中覆盖完整字素的原始字节范围。
fn match_ranges(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    let query = query.to_lowercase();
    let mut matches = lower.match_indices(&query).peekable();
    let mut hits = Vec::new();
    let mut offset = 0;
    let mut start = None;
    // 1. 【Winc Agent】【标题命中】单个原字符可能对应多个小写字符，按字素累计小写后的字节长度
    for (at, g) in text.grapheme_indices(true) {
        if matches.peek().is_none() {
            break;
        }
        offset += g
            .chars()
            .flat_map(char::to_lowercase)
            .map(char::len_utf8)
            .sum::<usize>();
        while let Some(&(pos, _)) = matches.peek() {
            if pos >= offset {
                break;
            }
            let begin = *start.get_or_insert(at);
            if pos + query.len() > offset {
                break;
            }
            hits.push(begin..at + g.len());
            start = None;
            matches.next();
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 【Winc Agent】【标题检索】无参数，验证大小写展开、组合字符和重复命中均保持原字素，无返回值。
    #[test]
    fn session_sidebar_title_matches_whole_graphemes() {
        let text = "İ中文Cafe\u{301} 和 CAFÉ";
        let pieces = |query| {
            match_ranges(text, query)
                .into_iter()
                .map(|r| &text[r])
                .collect::<Vec<_>>()
        };
        assert_eq!(pieces("i"), ["İ"]);
        assert_eq!(pieces("文ca"), ["文Ca"]);
        assert_eq!(pieces("e"), ["e\u{301}"]);
        assert_eq!(pieces("caf"), ["Caf", "CAF"]);
        assert!(pieces("").is_empty());
    }
}
