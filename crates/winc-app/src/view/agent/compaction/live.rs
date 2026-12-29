//! 【上下文压缩】【实时预览】在时间线末尾显示当前候选，保持滚动位置和普通回复状态不变。

use std::sync::Arc;

use cpui_render::{Frame, Rect};
use winc_i18n::t;

use super::{ui, wrap_text_lines};
use crate::app::App;
use crate::icons;
use crate::view::{truncate_end, ui_text_small};

const HEADER: f32 = 24.0;
const MAX_LINES: usize = 4;
const TAIL_BYTES: usize = 2048;

pub(in crate::view::agent) struct LivePreview {
    label: &'static str,
    lines: Arc<Vec<String>>,
    line_height: f32,
    visible: usize,
}

/// 【上下文压缩】【截取末段】从 text 末尾按 UTF-8 边界取有限文本，返回用于折行的切片，不复制完整候选。
fn tail(text: &str) -> &str {
    let start = text.ceil_char_boundary(text.len().saturating_sub(TAIL_BYTES));
    text[start..].trim_end()
}

impl LivePreview {
    /// 【上下文压缩】【测量进度】根据 app 当前会话、frame 字体、列宽 width 和视口高度 height 返回本帧预览，无压缩时返回空。
    pub(in crate::view::agent) fn layout(
        app: &App,
        frame: &mut Frame<'_>,
        width: f32,
        height: f32,
    ) -> Option<Self> {
        let transcript = &app.agent.transcript;
        let text = tail(transcript.compaction_preview()?);
        let label = if transcript.compaction_retrying() {
            t!("agent-compaction-retrying")
        } else if text.is_empty() {
            t!("agent-compaction-waiting")
        } else {
            t!("agent-compaction-streaming")
        };
        // 1. 【上下文压缩】【实时折行】只排版可见尾段，不把逐次增长的完整摘要写入折行缓存
        let size = app.fonts.ui_small;
        let line_height = (size + 6.0).max(18.0);
        let lines = if text.is_empty() {
            Arc::default()
        } else {
            wrap_text_lines(frame, text, size, width - super::BODY_INSET - 4.0)
        };
        let room = ((height - HEADER - 24.0) / line_height).floor() as usize;
        let visible = lines.len().min(MAX_LINES).min(room);
        Some(Self {
            label,
            lines,
            line_height,
            visible,
        })
    }

    /// 【上下文压缩】【预览高度】返回标题与可见正文所占的逻辑像素高度，无参数。
    pub(in crate::view::agent) fn height(&self) -> f32 {
        HEADER + self.visible as f32 * self.line_height
    }

    /// 【上下文压缩】【绘制进度】在 frame 的 rect 内按 app 主题显示阶段和最新正文，以 clip 限定可见范围，无返回值。
    pub(in crate::view::agent) fn draw(
        &self,
        app: &App,
        frame: &mut Frame<'_>,
        rect: Rect,
        clip: Rect,
    ) {
        let clip = rect.intersect(clip);
        if clip.h <= 0.0 || clip.w <= 0.0 {
            return;
        }
        let p = &app.palette;
        let head = Rect::new(rect.x, rect.y, rect.w, HEADER);
        let label = truncate_end(
            frame,
            self.label,
            app.fonts.ui_small,
            (rect.w - super::BODY_INSET - 4.0).max(0.0),
        );
        icons::spinner(
            frame,
            (head.x + 8.0, head.y + HEADER / 2.0),
            4.5,
            icons::spin_turn(),
            p.accent,
            clip,
        );
        ui::draw_shimmer_text(
            app,
            frame,
            head.x + super::BODY_INSET,
            head,
            &label,
            p.text_muted,
            p.accent,
            clip,
        );
        let first = self.lines.len() - self.visible;
        for (i, line) in self.lines[first..].iter().enumerate() {
            let y = head.bottom() + i as f32 * self.line_height;
            let row = Rect::new(rect.x, y, rect.w, self.line_height);
            ui_text_small(
                frame,
                app,
                rect.x + super::BODY_INSET,
                row,
                line,
                p.text_muted,
                clip,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 【上下文压缩】【预览边界】多字节长文本保留最后的有效字符并限制折行量，无参数及返回值。
    #[test]
    fn compaction_tail_is_bounded_and_preserves_utf8() {
        let text = format!("{}最新一行\r\n", "长摘要".repeat(2000));
        let shown = tail(&text);
        assert!(shown.ends_with("最新一行"));
        assert!(shown.len() <= TAIL_BYTES);
    }
}
