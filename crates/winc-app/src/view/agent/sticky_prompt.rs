//! 【Winc Agent】【顶部悬浮用户消息条】参考 `agy-tui` 与 `miyu-tui` 顶部黏性提问条：
//! - 当长回复导致当前所读轮次的用户消息气泡滚出视口顶部时，在阅读列顶部浮现一条紧凑单行提问条；
//! - 若该用户气泡或下一轮用户气泡仍部分露在视口顶部区域，则自动隐藏避免重复遮挡；
//! - 点击悬浮条退出自动跟随并平滑缓动跳回原用户消息位置，同时自动避让右上角悬浮 HUD。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind};

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::view::{truncate_end, ui_text_small};

/// 顶部悬浮用户消息条高度（紧凑单行桌面尺寸）。
const STICKY_BAR_H: f32 = 30.0;
/// 悬浮条顶部距时间线可视区顶沿的默认留白。
const STICKY_TOP_MARGIN: f32 = 8.0;
/// 存在右上角悬浮 HUD 时，悬浮条下移避让的纵向起点。
const STICKY_BELOW_HUD_TOP: f32 = 44.0;
/// 允许渲染顶部悬浮条所需的最小时间线高度与可滚余量。
const MIN_VIEWPORT_H: f32 = 140.0;
const MIN_SCROLL_OVERFLOW: f32 = 12.0;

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

/// 经视口滚出判定后待渲染的顶部悬浮用户消息数据。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StickyPromptData {
    /// 目标用户消息在内容坐标系中的顶部纵坐标（用于点击回跳）。
    pub(super) content_top: f32,
    /// 压缩为紧凑单行后的用户提问摘要。
    pub(super) one_line: String,
    /// 供悬停提示使用的较完整纯文本摘要。
    pub(super) full_tip: String,
}

/// 根据当前滚动偏移与各用户气泡跨度，解析需要钉在顶部的最近一条已滚出用户消息。
///
/// 规则（参考 `miyu-tui` 与 `agy-tui`）：
/// 1. 仅选取起点已到达或越过视口顶部悬浮带（`content_top <= scroll + top_band`）的最后一条用户消息；
/// 2. 若该条用户气泡仍有可见部分留在视口中（`content_bottom > scroll + 4.0`），返回 `None` 避免重复或遮挡；
/// 3. 仅当其已完全滚出视口顶沿时返回悬浮条数据。
///
/// 参数:
/// - `entries`: 当前会话条目切片
/// - `spans`: 本帧排版得到的全部用户气泡纵向跨度
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `top_band`: 悬浮条自身占据的顶部保护带高度（逻辑像素）
///
/// 返回:
/// - 需要悬浮展示时返回 `Some(StickyPromptData)`，否则返回 `None`
pub(super) fn resolve_sticky_prompt(
    entries: &[Entry],
    spans: &[UserBubbleSpan],
    scroll: f32,
    top_band: f32,
) -> Option<StickyPromptData> {
    if scroll <= 2.0 || spans.is_empty() {
        return None;
    }

    // 1. 寻找已进入或越过视口顶部保护带的最近一条用户消息
    let candidate = spans
        .iter()
        .rev()
        .find(|s| s.content_top <= scroll + top_band)?;

    // 2. 该气泡本身仍露出在视口顶部时隐藏悬浮条，避免同一句话重复显示或遮挡下一轮气泡
    if candidate.content_bottom > scroll + 4.0 {
        return None;
    }

    // 3. 构造单行紧凑文案与悬停完整提示（支持纯图片消息兜底）
    let entry = entries.iter().find(|e| e.id == candidate.entry_id)?;
    let img_count = match &entry.kind {
        EntryKind::User { images } => images.len(),
        _ => 0,
    };
    let collapsed = collapse_single_line(&entry.text);
    let one_line = if !collapsed.is_empty() {
        collapsed
    } else if img_count > 0 {
        format!("[图片 ×{img_count}]")
    } else {
        return None;
    };
    let full_tip = clip_chars(&one_line, 180);

    Some(StickyPromptData {
        content_top: candidate.content_top,
        one_line,
        full_tip,
    })
}

/// 在时间线居中阅读列顶部绘制悬浮的最近一条已滚出用户消息条。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 时间线可视区域
/// - `col_x`: 居中阅读列左边界
/// - `content_w`: 居中阅读列宽度
/// - `entries`: 当前会话条目快照
/// - `spans`: 本帧排版得到的全部用户气泡跨度
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `max_scroll`: 当前时间线最大可滚距离
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_sticky_prompt(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    col_x: f32,
    content_w: f32,
    entries: &[Entry],
    spans: &[UserBubbleSpan],
    scroll: f32,
    max_scroll: f32,
) {
    if rect.h < MIN_VIEWPORT_H || max_scroll <= MIN_SCROLL_OVERFLOW || content_w < 120.0 {
        return;
    }
    let top_offset = if super::pinned::has_floating_hud(app) {
        STICKY_BELOW_HUD_TOP
    } else {
        STICKY_TOP_MARGIN
    };
    let top_band = top_offset + STICKY_BAR_H + 4.0;
    let Some(sticky) = resolve_sticky_prompt(entries, spans, scroll, top_band) else {
        return;
    };

    // 1. 计算与阅读列对齐的紧凑悬浮圆角条外框（避让右上角悬浮 HUD）
    let bar = Rect::new(
        col_x.round(),
        (rect.y + top_offset).round(),
        content_w.round(),
        STICKY_BAR_H,
    );
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hovered = matches!(app.pointer.hover, Hover::Agent(AgentHit::StickyUserPrompt));
    let base_bg = ui::elevated_surface(p);
    let bg = if hovered {
        ui::tinted_surface(base_bg, p.accent, if p.dark { 0.08 } else { 0.04 })
    } else {
        base_bg
    };
    let border = if hovered {
        p.accent.alpha(0.45)
    } else {
        ui::hairline(p)
    };
    ui::draw_elevated_card(frame, bar, 9.0, border, bg, p.shadow, rect);

    let cy = bar.y + bar.h / 2.0;

    // 2. 左侧内缩圆角微竖条（静谧提示提问语义，不使用尖角外描边）
    let pill_col = if hovered {
        p.accent
    } else {
        p.text_dim.alpha(0.55)
    };
    let pill = Rect::new(bar.x + 11.0, (cy - 6.5).round(), 2.5, 13.0);
    frame.rect_clipped(pill, 1.25, pill_col, bar);

    // 3. 右侧静谧「回到提问」向上回跳提示（窄栏自动退化为单箭头）
    let hint_col = if hovered { p.accent } else { p.text_dim };
    let font = Font::ui(app.fonts.ui_small);
    let right_reserved = if bar.w >= 260.0 {
        let lbl = "回到提问";
        let lw = frame.measure(font, lbl);
        let arrow_x = bar.right() - 14.0;
        let lbl_x = arrow_x - lw - 7.0;
        ui_text_small(frame, app, lbl_x, bar, lbl, hint_col, bar);
        icons::chevron(frame, (arrow_x, cy), 4.8, Direction::Up, hint_col, bar);
        bar.right() - lbl_x + 10.0
    } else {
        let arrow_x = bar.right() - 13.0;
        icons::chevron(frame, (arrow_x, cy), 4.8, Direction::Up, hint_col, bar);
        24.0
    };

    // 4. 中间单行用户提问摘要正文
    let text_x = bar.x + 21.0;
    let text_avail = (bar.right() - right_reserved - text_x).max(32.0);
    let shown = truncate_end(frame, &sticky.one_line, app.fonts.ui_small, text_avail);
    let text_col = if hovered { p.text } else { p.text_muted };
    ui_text_small(frame, app, text_x, bar, &shown, text_col, bar);

    // 5. 登记本帧点击跳转锚点、完整悬停提示文案与交互热区
    app.hits.agent.sticky_prompt_target = Some(sticky.content_top);
    app.hits.agent.sticky_prompt_text = Some(sticky.full_tip);
    app.hits
        .agent
        .push(bar.intersect(rect), AgentHit::StickyUserPrompt);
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
            kind: EntryKind::User { images: Vec::new() },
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
        assert!(resolve_sticky_prompt(&entries, &spans, 0.0, 42.0).is_none());
        assert!(resolve_sticky_prompt(&entries, &spans, 30.0, 42.0).is_none());

        // 2. 第一轮气泡滚出顶沿后显示第一轮紧凑单行提问
        let s1 = resolve_sticky_prompt(&entries, &spans, 220.0, 42.0).expect("应显示第一轮悬浮条");
        assert_eq!(s1.one_line, "第一轮提问 含多行换行");
        assert!((s1.content_top - 16.0).abs() < 0.01);

        // 3. 当第二轮气泡进入视口顶部保护带时自动隐藏，避免第一轮悬浮条盖住第二轮气泡
        assert!(resolve_sticky_prompt(&entries, &spans, 590.0, 42.0).is_none());
        assert!(resolve_sticky_prompt(&entries, &spans, 635.0, 42.0).is_none());

        // 4. 第二轮气泡完全滚出顶沿后切换显示第二轮提问
        let s2 = resolve_sticky_prompt(&entries, &spans, 700.0, 42.0).expect("应切换显示第二轮悬浮条");
        assert_eq!(s2.one_line, "第二轮提问：核对架构");
        assert!((s2.content_top - 620.0).abs() < 0.01);
    }
}
