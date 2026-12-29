//! 【时间线】【吸顶提问】定位滚出视口的当前提问，显示轮次、摘要和原消息跳转入口。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind};
use winc_i18n::t;

use super::sticky_bar::{self, Action};
use crate::app::App;
use crate::icons;
use crate::view::{truncate_end, ui_text_small};

/// 单条用户消息气泡在时间线内容坐标系中的纵向跨度。
#[derive(Debug, Clone, Copy)]
pub(super) struct UserBubbleSpan {
    /// 对应的 `Entry::id`。
    pub(super) entry_id: u64,
    /// 用户气泡顶部在内容坐标系中的纵坐标（逻辑像素）。
    pub(super) content_top: f32,
    /// 用户气泡底部在内容坐标系中的纵坐标（逻辑像素）。
    pub(super) content_bottom: f32,
}

/// 经视口滚出判定后待渲染的顶部吸顶用户消息数据。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StickyPromptData {
    /// 源用户消息条目 ID。
    pub(super) entry_id: u64,
    /// 目标用户消息在内容坐标系中的顶部纵坐标（用于点击回跳）。
    pub(super) content_top: f32,
    /// 当前轮次序号（从 1 开始）。
    pub(super) turn_index: usize,
    /// 会话总用户轮次数。
    pub(super) total_turns: usize,
    /// 压缩为紧凑单行后的用户提问摘要。
    pub(super) one_line: String,
    /// 供悬停提示使用的较完整纯文本摘要。
    pub(super) full_tip: String,
}

/// 根据当前滚动偏移与各用户气泡跨度，解析需要吸顶在顶部的最近一条已滚出用户消息。
///
/// 规则：
/// 1. 仅选取起点已到达或越过视口顶部保护带（`content_top <= scroll + top_band`）的最后一条用户消息；
/// 2. 若该条用户气泡仍有可见部分留在视口中（`content_bottom > scroll + 4.0`），返回 `None` 避免重复或遮挡；
/// 3. 仅当其已完全滚出视口顶沿时返回吸顶条数据及轮次序号。
///
/// 参数:
/// - `entries`: 当前会话条目切片
/// - `spans`: 本帧排版得到的全部用户气泡纵向跨度
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `top_band`: 吸顶条自身占据的顶部保护带高度（逻辑像素）
///
/// 返回:
/// - 需要吸顶展示时返回 `Some(StickyPromptData)`，否则返回 `None`
pub(super) fn resolve_sticky_prompt(
    entries: &[Entry],
    spans: &[UserBubbleSpan],
    scroll: f32,
    top_band: f32,
) -> Option<StickyPromptData> {
    if scroll <= 2.0 || spans.is_empty() {
        return None;
    }

    // 1. 寻找已进入或越过视口顶部保护带的最近一条用户消息及其轮次序号
    let (idx, candidate) = spans
        .iter()
        .enumerate()
        .rev()
        .find(|(_, s)| s.content_top <= scroll + top_band)?;

    // 2. 该气泡本身仍露出在视口顶部时隐藏吸顶条，避免同一句话重复显示或遮挡下一轮气泡
    if candidate.content_bottom > scroll + 4.0 {
        return None;
    }

    // 3. 构造单行紧凑文案与悬停完整提示（支持纯图片消息兜底）
    let entry = entries.iter().find(|e| e.id == candidate.entry_id)?;
    let img_count = match &entry.kind {
        EntryKind::User { images, .. } => images.len(),
        _ => 0,
    };
    let cleaned = super::user_rich_parse::summarize_user_text(&entry.text);
    let collapsed = collapse_single_line(&cleaned);
    let one_line = if !collapsed.is_empty() {
        collapsed
    } else if img_count > 0 {
        crate::app::agent::composer_atoms::image_count_label(img_count)
    } else {
        return None;
    };
    let full_tip = clip_chars(&one_line, 180);

    Some(StickyPromptData {
        entry_id: candidate.entry_id,
        content_top: candidate.content_top,
        turn_index: idx + 1,
        total_turns: spans.len(),
        one_line,
        full_tip,
    })
}

/// 【时间线】【吸顶提问】在 frame 的 row 中绘制 sticky，将原消息与滚动锚点写入 app，无返回值。
pub(super) fn draw_sticky_prompt_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    sticky: StickyPromptData,
) {
    let layout = sticky_bar::draw_row(app, frame, row, Action::Jump);
    let p = &app.palette;
    let ink = if layout.hovered { p.text } else { p.text_muted };
    icons::chat(frame, layout.icon, ink, row);

    // 1. 【时间线】【提问摘要】多轮时显示轮次，列宽不足时将空间留给提问原文
    let size = app.fonts.ui_small;
    let area = layout.text;
    let mut x = area.x;
    if sticky.total_turns > 1 {
        let turn = t!("agent-sticky-turn", turn = sticky.turn_index);
        let width = frame.measure(Font::ui(size), &turn);
        if area.w - width >= size * 8.0 {
            ui_text_small(frame, app, x, row, &turn, p.text_muted, area);
            x += width + 10.0;
        }
    }
    let shown = truncate_end(frame, &sticky.one_line, size, area.right() - x);
    ui_text_small(frame, app, x, row, &shown, p.text, area);

    // 2. 【时间线】【提问回跳】保留原始锚点和悬停摘要，避免使用截断后的行文字
    app.hits.agent.sticky_prompt_target = Some(sticky.content_top);
    app.hits.agent.sticky_prompt_entry_id = Some(sticky.entry_id);
    app.hits.agent.sticky_prompt_text = Some(sticky.full_tip);
}

/// 将多行用户提问压缩为紧凑单行文本。
fn collapse_single_line(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 按 Unicode 字符数截断文本并在超出时追加省略号。
fn clip_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_entry(id: u64, text: &str) -> Entry {
        Entry {
            id,
            text: text.to_owned(),
            kind: EntryKind::User { images: Vec::new(), steer: false },
        }
    }

    #[test]
    fn sticky_prompt_appears_only_when_user_bubble_scrolled_above_viewport() {
        let entries = vec![
            user_entry(1, "第一轮提问\n含多行换行"),
            user_entry(2, "第二轮提问：核对架构"),
        ];
        let spans = vec![
            UserBubbleSpan {
                entry_id: 1,
                content_top: 16.0,
                content_bottom: 56.0,
            },
            UserBubbleSpan {
                entry_id: 2,
                content_top: 620.0,
                content_bottom: 660.0,
            },
        ];

        // 1. 仍在顶部或第一轮气泡尚在视口内时隐藏
        assert!(resolve_sticky_prompt(&entries, &spans, 0.0, 38.0).is_none());
        assert!(resolve_sticky_prompt(&entries, &spans, 30.0, 38.0).is_none());

        // 2. 第一轮气泡滚出顶沿后显示第一轮紧凑单行提问及轮次编号
        let s1 = resolve_sticky_prompt(&entries, &spans, 220.0, 38.0).expect("应显示第一轮吸顶条");
        assert_eq!(s1.one_line, "第一轮提问 含多行换行");
        assert_eq!(s1.turn_index, 1);
        assert_eq!(s1.total_turns, 2);
        assert!((s1.content_top - 16.0).abs() < 0.01);

        // 3. 当第二轮气泡进入视口顶部保护带时自动隐藏，避免第一轮吸顶条盖住第二轮气泡
        assert!(resolve_sticky_prompt(&entries, &spans, 590.0, 38.0).is_none());
        assert!(resolve_sticky_prompt(&entries, &spans, 635.0, 38.0).is_none());

        // 4. 第二轮气泡完全滚出顶沿后切换显示第二轮提问
        let s2 =
            resolve_sticky_prompt(&entries, &spans, 700.0, 38.0).expect("应切换显示第二轮吸顶条");
        assert_eq!(s2.one_line, "第二轮提问：核对架构");
        assert_eq!(s2.turn_index, 2);
        assert_eq!(s2.total_turns, 2);
        assert!((s2.content_top - 620.0).abs() < 0.01);
    }
}
