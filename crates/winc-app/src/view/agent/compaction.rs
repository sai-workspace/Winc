//! 【上下文压缩】【桌面分割线】历史记录只绘制标记，自动压缩可在原位查看已提交的摘要。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::Entry;
use winc_i18n::t;

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::view::{truncate_end, ui_text_small};

mod live;
pub(super) use live::LivePreview;

const HEADER: f32 = 22.0;

/// 【上下文压缩】【测量摘要】按 app 的展开状态和列宽 width 在 frame 中测量 entry，返回分割线与正文总高度。
pub(super) fn measure(app: &App, frame: &mut Frame<'_>, entry: &Entry, width: f32) -> f32 {
    if entry.text.is_empty() || app.agent.transcript.compaction_expanded(entry.id) != Some(true) {
        return HEADER;
    }
    let size = app.fonts.ui_small;
    let lines = wrap_text_lines(frame, &entry.text, size, width - 12.0);
    HEADER + lines.len() as f32 * (size + 6.0).max(18.0)
}

/// 【上下文压缩】【绘制分割线】按 app 主题在 frame 的 rect 内绘制 entry 并登记展开热区，限制在 clip 内，无返回值。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, entry: &Entry, rect: Rect, clip: Rect) {
    let clip = rect.intersect(clip);
    if clip.h <= 0.0 || clip.w <= 0.0 {
        return;
    }
    let head = Rect::new(rect.x, rect.y, rect.w, HEADER);
    let expanded = app.agent.transcript.compaction_expanded(entry.id);
    let hit = AgentHit::CompactionToggle(entry.id);
    let hovered = matches!(app.pointer.hover, Hover::Agent(h) if h == hit);
    let size = app.fonts.ui_small;
    // 1. 【上下文压缩】【交互标题】手动压缩的正文由后续命令回执展示，空标记不登记热区
    let label = if expanded.is_some() {
        t!("agent-compaction-summary")
    } else {
        t!("agent-context-compacted")
    };
    let label = truncate_end(frame, label, size, (rect.w - 44.0).max(0.0));
    let text_w = frame.measure(Font::ui(size), &label);
    let width = text_w + if expanded.is_some() { 14.0 } else { 0.0 };
    let x = (rect.x + (rect.w - width) / 2.0).round();
    let y = (rect.y + HEADER / 2.0).round();
    let color = ui::soft_divider(&app.palette);
    for (left, right) in [(rect.x, x - 10.0), (x + width + 10.0, rect.right())] {
        if right > left {
            frame.rect_clipped(Rect::new(left, y, right - left, 1.0), 0.0, color, clip);
        }
    }
    let fg = if hovered {
        app.palette.accent
    } else {
        app.palette.text_muted
    };
    ui_text_small(frame, app, x, head, &label, fg, clip);
    let Some(open) = expanded else {
        return;
    };
    let dir = if open {
        Direction::Down
    } else {
        Direction::Right
    };
    icons::chevron(frame, (x + text_w + 9.0, y), 5.5, dir, fg, clip);
    let target = head.intersect(clip);
    if target.h > 0.0 {
        app.hits.agent.push(target, hit);
    }
    if !open {
        return;
    }
    // 2. 【上下文压缩】【展开摘要】复用测量阶段的折行结果，只提交视口内的行
    let lines = wrap_text_lines(frame, &entry.text, size, rect.w - 12.0);
    let height = (size + 6.0).max(18.0);
    let first = ((clip.y - head.bottom()) / height).floor() as usize;
    for (i, line) in lines.iter().enumerate().skip(first) {
        let top = head.bottom() + i as f32 * height;
        if top >= clip.bottom() {
            break;
        }
        let row = Rect::new(rect.x, top, rect.w, height);
        ui_text_small(
            frame,
            app,
            rect.x + 4.0,
            row,
            line,
            app.palette.text_muted,
            clip,
        );
    }
}
