//! 【Winc Agent】【顶部贴顶用户消息条】紧贴顶栏底边（`0px` 缝隙）的全宽吸顶上下文栏：
//! - 当长回复导致当前所读轮次的用户消息气泡滚出视口顶部时，全宽无缝吸顶在时间线顶沿，彻底杜绝上方漏字与横压正文；
//! - 底部以 1px 细分隔线与 6px 柔和向下渐隐过渡，滚动正文顺滑没入吸顶条下方；
//! - 内部内容严格对齐居中阅读列，左侧以克制轮次/提问微胶囊替代竖杠，中间清晰展示单行提问，右侧提供精致回跳胶囊。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind};

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::view::{truncate_end, ui_text_small};

/// 顶部贴顶用户消息条高度（紧凑克制的原生吸顶栏尺寸）。
pub(super) const STICKY_BAR_H: f32 = 34.0;
/// 吸顶条底边向下的柔和渐隐过渡带高度（逻辑像素）。
const STICKY_FADE_H: f32 = 6.0;
/// 允许渲染顶部吸顶条所需的最小时间线高度与可滚余量。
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

/// 经视口滚出判定后待渲染的顶部吸顶用户消息数据。
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StickyPromptData {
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
        EntryKind::User { images } => images.len(),
        _ => 0,
    };
    let cleaned = super::user_rich_parse::summarize_user_text(&entry.text);
    let collapsed = collapse_single_line(&cleaned);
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
        turn_index: idx + 1,
        total_turns: spans.len(),
        one_line,
        full_tip,
    })
}

/// 在时间线顶沿无缝贴顶绘制最近一条已滚出视口的用户消息条，返回占据的高度（未显示时返回 `0.0`）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 时间线可视区域
/// - `col_x`: 居中阅读列左边界
/// - `content_w`: 居中阅读列宽度
/// - `entries`: 当前会话条目快照
/// - `spans`: 本帧排版得到的全部用户气泡纵向跨度
/// - `scroll`: 当前时间线纵向滚动偏移
/// - `max_scroll`: 当前时间线最大可滚距离
///
/// 返回:
/// - 吸顶条实际占据高度（逻辑像素），未显示时为 `0.0`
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
) -> f32 {
    if rect.h < MIN_VIEWPORT_H || max_scroll <= MIN_SCROLL_OVERFLOW || content_w < 120.0 {
        return 0.0;
    }
    let top_band = STICKY_BAR_H + 4.0;
    let Some(sticky) = resolve_sticky_prompt(entries, spans, scroll, top_band) else {
        return 0.0;
    };

    // 1. 全宽无缝贴顶表面（0px 顶部缝隙，彻底遮挡上方滚出正文，底部配 1px 细分隔线与 6px 柔和渐隐）
    let bar = Rect::new(rect.x, rect.y.round(), rect.w, STICKY_BAR_H);
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hovered = matches!(app.pointer.hover, Hover::Agent(AgentHit::StickyUserPrompt));
    let bar_bg = ui::tinted_surface(p.editor_bg, p.text, if p.dark { 0.036 } else { 0.024 });
    frame.rect_clipped(bar, 0.0, bar_bg, rect);

    let bottom_line = Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0);
    frame.rect_clipped(bottom_line, 0.0, ui::soft_divider(p), rect);

    // 底部 3 阶柔和渐隐带，让滚入吸顶条下方的文本平滑过渡
    let fade_steps: [(f32, f32); 3] = if p.dark {
        [(0.0, 0.44), (2.0, 0.20), (4.0, 0.06)]
    } else {
        [(0.0, 0.52), (2.0, 0.24), (4.0, 0.08)]
    };
    for (dy, alpha) in fade_steps {
        let strip = Rect::new(bar.x, bar.bottom() + dy, bar.w, STICKY_FADE_H / 3.0);
        frame.rect_clipped(strip, 0.0, p.editor_bg.alpha(alpha), rect);
    }

    // 2. 内部内容严格对齐居中阅读列，悬停时点亮内缩圆角交互底垫
    let col_left = col_x.round().max(bar.x + 12.0);
    let col_right = (col_x + content_w).round().min(bar.right() - 12.0);
    let col_w = (col_right - col_left).max(80.0);
    let row_r = Rect::new(
        (col_left - 8.0).max(bar.x + 6.0),
        bar.y + 4.0,
        (col_w + 16.0).min(bar.w - 12.0),
        bar.h - 8.0,
    );
    if hovered {
        let hover_fill = ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.08 } else { 0.045 });
        frame.rect_clipped(row_r, 6.0, hover_fill, bar);
    }

    let cy = bar.y + (bar.h - 1.0) / 2.0;

    // 3. 左侧精致微胶囊徽章（多轮展示「第 N 轮」，单轮展示「提问」，摒弃生硬竖杠）
    let badge_lbl = if sticky.total_turns > 1 {
        format!("第 {} 轮", sticky.turn_index)
    } else {
        "提问".to_owned()
    };
    let badge_font = Font::ui(10.5);
    let bm = frame.metrics(badge_font);
    let badge_w = frame.measure(badge_font, &badge_lbl) + 12.0;
    let badge_h = 18.0;
    let badge_r = Rect::new(col_left, (cy - badge_h / 2.0).round(), badge_w, badge_h);
    let (badge_bg, badge_border, badge_ink) = if hovered {
        (
            ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.16 } else { 0.10 }),
            ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.36 } else { 0.26 }),
            p.accent,
        )
    } else {
        (ui::soft_surface(p), ui::soft_divider(p), p.text_muted)
    };
    ui::draw_bordered_card(frame, badge_r, 4.5, badge_border, badge_bg, bar);
    let badge_base = badge_r.y + (badge_r.h - bm.ascent - bm.descent) / 2.0 + bm.ascent;
    frame.text(badge_font, (badge_r.x + 6.0, badge_base), &badge_lbl, badge_ink, badge_r);

    // 4. 右侧轻量「回到提问」圆角胶囊按钮（窄栏自动收敛为纯向上箭头微按钮）
    let action_font = Font::ui(11.0);
    let am = frame.metrics(action_font);
    let action_h = 22.0;
    let show_action_label = col_w >= 260.0;
    let action_lbl = "回到提问";
    let action_w = if show_action_label {
        frame.measure(action_font, action_lbl) + 26.0
    } else {
        22.0
    };
    let action_r = Rect::new(
        (col_right - action_w).round(),
        (cy - action_h / 2.0).round(),
        action_w,
        action_h,
    );
    let (act_bg, act_border, act_ink) = if hovered {
        (
            ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.16 } else { 0.10 }),
            ui::tinted_surface(bar_bg, p.accent, if p.dark { 0.38 } else { 0.28 }),
            p.accent,
        )
    } else {
        (p.editor_bg, ui::soft_divider(p), p.text_muted)
    };
    ui::draw_bordered_card(frame, action_r, 6.0, act_border, act_bg, bar);
    if show_action_label {
        icons::chevron(
            frame,
            (action_r.x + 10.0, cy),
            4.6,
            Direction::Up,
            act_ink,
            action_r,
        );
        let a_base = action_r.y + (action_r.h - am.ascent - am.descent) / 2.0 + am.ascent;
        frame.text(action_font, (action_r.x + 17.5, a_base), action_lbl, act_ink, action_r);
    } else {
        icons::chevron(
            frame,
            (action_r.x + action_r.w / 2.0, cy),
            4.8,
            Direction::Up,
            act_ink,
            action_r,
        );
    }

    // 5. 中间清晰主色单行提问正文（高可读对比度，不再发灰发虚）
    let text_x = badge_r.right() + 9.0;
    let text_avail = (action_r.x - 12.0 - text_x).max(32.0);
    let shown = truncate_end(frame, &sticky.one_line, app.fonts.ui_small, text_avail);
    let text_col = if hovered {
        p.text
    } else {
        p.text.alpha(0.90)
    };
    let text_box = Rect::new(text_x, bar.y, text_avail, bar.h - 1.0);
    ui_text_small(frame, app, text_x, text_box, &shown, text_col, bar);

    // 6. 登记本帧点击跳转锚点、完整悬停提示文案、占据高度与整条交互热区
    app.hits.agent.sticky_prompt_target = Some(sticky.content_top);
    app.hits.agent.sticky_prompt_text = Some(sticky.full_tip);
    app.hits.agent.sticky_prompt_height = STICKY_BAR_H;
    app.hits
        .agent
        .push(bar.intersect(rect), AgentHit::StickyUserPrompt);
    STICKY_BAR_H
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
        let s2 = resolve_sticky_prompt(&entries, &spans, 700.0, 38.0).expect("应切换显示第二轮吸顶条");
        assert_eq!(s2.one_line, "第二轮提问：核对架构");
        assert_eq!(s2.turn_index, 2);
        assert_eq!(s2.total_turns, 2);
        assert!((s2.content_top - 620.0).abs() < 0.01);
    }
}
