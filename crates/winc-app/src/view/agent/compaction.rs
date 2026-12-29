//! 【上下文压缩】【桌面结果】首次显示简短预览，标题用于展开完整内容或收起正文。

use std::sync::Arc;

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

const HEADER: f32 = 24.0;
const BODY_INSET: f32 = 20.0;
const PREVIEW_LINES: usize = 3;
const PREVIEW_BYTES: usize = 2048;

struct ResultLayout {
    lines: Arc<Vec<String>>,
    visible: usize,
    line_height: f32,
    more: bool,
}

impl ResultLayout {
    /// 【上下文压缩】【结果排版】按 app 中的展示状态、frame 字体和列宽 width 排版 entry，返回正文布局。
    fn new(app: &App, frame: &mut Frame<'_>, entry: &Entry, width: f32) -> Self {
        let transcript = &app.agent.transcript;
        let preview = transcript.compaction_pending(entry.id);
        let size = app.fonts.ui_small;
        // 1. 【上下文压缩】【预览范围】首次只测量开头的有限文本，手动展开后才排版完整摘要
        let body = entry.text.trim();
        let text = if transcript.compaction_expanded(entry.id) != Some(true) {
            ""
        } else if preview {
            &body[..body.floor_char_boundary(PREVIEW_BYTES)]
        } else {
            body
        };
        let lines = if text.is_empty() {
            Arc::default()
        } else {
            wrap_text_lines(frame, text, size, width - BODY_INSET - 4.0)
        };
        // 2. 【上下文压缩】【可见行数】短摘要一次显示完，长摘要保留展开入口
        let visible = if preview {
            lines.len().min(PREVIEW_LINES)
        } else {
            lines.len()
        };
        let more = preview && (visible < lines.len() || text.len() < body.len());
        Self {
            lines,
            visible,
            line_height: (size + 6.0).max(18.0),
            more,
        }
    }
}

/// 【上下文压缩】【测量结果】根据 app、frame、条目 entry 和列宽 width 返回标题与正文总高度。
pub(super) fn measure(app: &App, frame: &mut Frame<'_>, entry: &Entry, width: f32) -> f32 {
    let layout = ResultLayout::new(app, frame, entry, width);
    HEADER + layout.visible as f32 * layout.line_height
}

/// 【上下文压缩】【绘制结果】在 frame 的 rect 中按 app 主题绘制 entry，限制在 clip 内并登记标题热区，无返回值。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, entry: &Entry, rect: Rect, clip: Rect) {
    let clip = rect.intersect(clip);
    if clip.h <= 0.0 || clip.w <= 0.0 {
        return;
    }
    let layout = ResultLayout::new(app, frame, entry, rect.w);
    let head = Rect::new(rect.x, rect.y, rect.w, HEADER);
    let size = app.fonts.ui_small;
    // 1. 【上下文压缩】【完成标题】手动回执和旧后端空标记没有独立正文，不显示展开按钮
    let expand = layout.more || layout.visible == 0;
    let hit = AgentHit::CompactionToggle {
        id: entry.id,
        expand,
    };
    let interactive = !entry.text.is_empty();
    let label = if !interactive {
        t!("agent-context-compacted")
    } else if layout.more {
        t!("agent-compaction-expand")
    } else if expand {
        t!("agent-compaction-summary")
    } else {
        t!("agent-compaction-collapse")
    };
    let label = truncate_end(frame, label, size, (rect.w - BODY_INSET - 20.0).max(0.0));
    let text_w = frame.measure(Font::ui(size), &label);
    let x = head.x + BODY_INSET;
    let y = head.y + HEADER / 2.0;
    let hovered = interactive && matches!(app.pointer.hover, Hover::Agent(h) if h == hit);
    let fg = if hovered {
        app.palette.accent
    } else {
        app.palette.text_muted
    };
    icons::check(frame, (head.x + 8.0, y), 9.0, app.palette.git_added, clip);
    ui_text_small(frame, app, x, head, &label, fg, clip);
    if interactive {
        let dir = if expand {
            Direction::Right
        } else {
            Direction::Down
        };
        icons::chevron(frame, (x + text_w + 9.0, y), 5.5, dir, fg, clip);
        let target = head.intersect(clip);
        if target.h > 0.0 {
            app.hits.agent.push(target, hit);
        }
    }
    // 2. 【上下文压缩】【结果正文】仅绘制视口内的行，长预览的最后一行留出省略号
    let first = ((clip.y - head.bottom()) / layout.line_height).floor() as usize;
    for (i, line) in layout
        .lines
        .iter()
        .take(layout.visible)
        .enumerate()
        .skip(first)
    {
        let top = head.bottom() + i as f32 * layout.line_height;
        if top >= clip.bottom() {
            break;
        }
        let row = Rect::new(x, top, rect.w - BODY_INSET, layout.line_height);
        let line = line.strip_prefix("## ").unwrap_or(line);
        let last;
        let shown = if layout.more && i + 1 == layout.visible {
            last = format!("{}…", line.trim_end());
            truncate_end(frame, &last, size, (row.w - 4.0).max(0.0))
        } else {
            line.into()
        };
        ui_text_small(frame, app, x, row, &shown, app.palette.text_muted, clip);
    }
}
