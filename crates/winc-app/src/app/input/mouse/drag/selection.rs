//! 【Winc 编辑器】【鼠标拖选】管理文字选择与拖动时的边缘滚动。

use super::*;

impl App {
    /// 处理无修饰键的单击拖选：`⇧⌥` 按下时从按下处框选一列，松开时回到从按下处开始的普通选区。
    /// IDEA 方案中只按 `⌥` 也框选一列。
    ///
    /// `press` 是按下处的字符偏移和（行，显示列），`columns` 为当前是否处于列选择。
    pub(super) fn drag_select_switch(
        &mut self,
        x: f32,
        y: f32,
        press: (usize, (usize, usize)),
        columns: bool,
    ) {
        let (origin, units) = press;
        let held = self.drag_column_modifiers();
        if held != columns {
            self.pointer.drag = Drag::SelectSwitch {
                origin,
                units,
                columns: held,
                pending: None,
            };
            if let Some(doc) = self.editor.active_mut() {
                if held {
                    doc.record_cursors();
                } else {
                    // 去掉列选择产生的其余光标，只留下主选区。
                    doc.set_selections(vec![doc.selection], 0);
                }
            }
        }
        if held {
            self.drag_columns(x, y, units);
        } else {
            self.drag_select(x, y, false, (origin, origin));
        }
    }

    fn drag_column_modifiers(&self) -> bool {
        self.pointer.modifiers.alt_key()
            && (self.pointer.modifiers.shift_key() || Self::alt_drag_selects_columns())
    }

    /// 修饰键变化时，无修饰键的单击拖选按新的修饰键状态在普通选区与列选择之间切换。
    pub(in crate::app) fn text_drag_modifiers_changed(&mut self) {
        let held = self.drag_column_modifiers();
        let Drag::SelectSwitch {
            columns,
            ref mut pending,
            ..
        } = self.pointer.drag
        else {
            return;
        };
        if cfg!(target_os = "macos") && !columns {
            // 单独按修饰键时保留普通选区，继续拖动才允许转为列选择。
            *pending = held.then_some(self.pointer.mouse);
            return;
        }
        let (x, y) = self.pointer.mouse;
        self.on_mouse_move(x, y);
    }

    pub(super) fn within_drag_slop(&self, origin: (f32, f32), x: f32, y: f32) -> bool {
        let slop = self.repeat_slop();
        (x - origin.0).abs() < slop && (y - origin.1).abs() < slop
    }

    /// 处理拖选：鼠标拖到编辑区上下边缘之外时自动滚动。
    ///
    /// `by_word` 为 `true` 时按词扩展选区；`origin` 为拖选起始范围的起点和终点（字符偏移）。
    pub(super) fn drag_select(&mut self, x: f32, y: f32, by_word: bool, origin: (usize, usize)) {
        let t = self.layout.text;
        let scrolled = self.scroll_while_dragging(Some(x), y);

        if let Some(pos) = self.pos_at(
            x.clamp(t.x, t.right()),
            y.clamp(t.y, (t.bottom() - 1.0).max(t.y)),
        ) && let Some(doc) = self.editor.active_mut()
        {
            doc.selection = if !by_word {
                Selection::new(origin.0, pos)
            } else if pos < origin.0 {
                Selection::new(origin.1, movement::word_at(doc.text(), pos).0)
            } else {
                Selection::new(origin.0, movement::word_at(doc.text(), pos).1)
            };
        }

        // 只有拖出边缘并随之滚动时，才需要重新计算横向可滚动的范围
        // （需要测量所有可见行的宽度）。
        if scrolled {
            self.clamp_scroll();
        }
        self.reset_blink();
        self.request_redraw();
    }

    /// 拖选时鼠标位于编辑区边缘之外，按超出的距离滚动；返回鼠标是否在边缘之外。
    ///
    /// `x` 为 `None` 时只按上下边缘滚动（拖选整行）。
    ///
    /// 滚动量按经过的时间计算（速度见 [`drag_scroll_speed`]），而不按鼠标事件的次数，因此鼠标
    /// 停在边缘外不动时仍逐帧滚动（[`App::drag_autoscrolling`]），滚动速度也不受鼠标晃动快慢影响。
    pub(in crate::app) fn scroll_while_dragging(&mut self, x: Option<f32>, y: f32) -> bool {
        let t = self.layout.text;
        let right = self.text_hscroll_track().right();
        let rect = cpui_render::Rect::new(t.x, t.y, (right - t.x).max(0.0), t.h);
        self.scroll_outside_rect(rect, x, y)
    }

    /// 拖选时鼠标位于区域 `rect` 边缘之外，按超出的距离滚动；返回鼠标是否在边缘之外。
    ///
    /// `x` 为 `None` 时只按上下边缘滚动（例如拖选整行）。
    pub(in crate::app) fn scroll_outside_rect(
        &mut self,
        rect: cpui_render::Rect,
        x: Option<f32>,
        y: f32,
    ) -> bool {
        let outside = if y < rect.y {
            y - rect.y
        } else if y > rect.bottom() {
            y - rect.bottom()
        } else {
            0.0
        };
        let outside_x = x.map_or(0.0, |x| {
            if x < rect.x {
                x - rect.x
            } else if x > rect.right() {
                x - rect.right()
            } else {
                0.0
            }
        });
        if outside == 0.0 && outside_x == 0.0 {
            self.pointer.drag_scrolled_at = None;
            return false;
        }
        let now = Instant::now();
        // 刚拖出边缘时立即滚动一帧的量；距上次滚动的间隔（如主线程阻塞后）最多按 100 ms 计算。
        let elapsed = self
            .pointer
            .drag_scrolled_at
            .map_or(self.frame.frame_interval, |at| now - at)
            .min(std::time::Duration::from_millis(100));
        self.pointer.drag_scrolled_at = Some(now);
        let lh = self.fonts.line_height;
        let cell = self.metrics.cell;
        let seconds = elapsed.as_secs_f32();
        let max = self.max_scroll_line();
        if let Some(doc) = self.editor.active_mut() {
            if outside != 0.0 {
                let step = drag_scroll_speed(outside.abs() / lh) * seconds;
                let row = doc.scroll_line + f64::from(step.copysign(outside));
                set_scroll_line(doc, row.clamp(0.0, max));
            }
            if outside_x != 0.0 {
                let step = drag_scroll_speed(outside_x.abs() / cell) * cell * seconds;
                doc.scroll_x = (doc.scroll_x + step.copysign(outside_x)).max(0.0);
            }
        }
        true
    }

    /// 开始编辑区中的文本拖动 `drag`，记下当前文档及其版本号。
    pub(in crate::app) fn start_text_drag(&mut self, drag: Drag) {
        self.pointer.drag = drag;
        self.pointer.text_drag_doc = self.editor.active().map(|d| (d.id, d.revision));
    }

    /// 文本拖动开始后当前文档被编辑（任何途径：输入、Vim、重新载入、格式化）或换成了其他文档
    /// 时结束拖动：拖动记下的偏移已不对应现在的文本，继续使用会选中无关的一段。
    pub(in crate::app) fn end_stale_text_drag(&mut self) {
        let now = self.editor.active().map(|d| (d.id, d.revision));
        if !self.pointer.drag.on_text() || now.is_some() && now == self.pointer.text_drag_doc {
            return;
        }
        self.pointer.drag = Drag::None;
        self.pointer.drag_scrolled_at = None;
        self.update_cursor_icon();
    }

    /// 每帧绘制前调用：拖选停在编辑区边缘之外时，即使鼠标不动也按经过的时间滚动并扩展选区。
    pub(in crate::app) fn continue_drag_scroll(&mut self) {
        if self.drag_autoscrolling() {
            let (x, y) = self.pointer.mouse;
            self.on_mouse_move(x, y);
        }
    }

    /// 是否需要逐帧自动滚动：正在拖选、列选择或拖动文字，鼠标位于编辑区边缘之外，且该方向仍可
    /// 滚动；拖动预览中的块时见 [`App::markdown_drag_autoscrolling`]。
    pub(in crate::app) fn drag_autoscrolling(&self) -> bool {
        if matches!(self.pointer.drag, Drag::PageText { .. }) {
            return self.pointer.drag_scrolled_at.is_some();
        }
        if self.pointer.drag == Drag::MarkdownBlock {
            return self.markdown_drag_autoscrolling();
        }
        if self.diff_drag_autoscrolling() {
            return true;
        }
        if self.pointer.drag == Drag::TerminalSelect {
            let view = self.terminal_view();
            let y = self.pointer.mouse.1;
            let Some((position, limit)) = self.terminal.tab().map(|t| t.scroll_position()) else {
                return false;
            };
            return (y < view.y && position < limit) || (y >= view.bottom() && position > 0.0);
        }
        // 在选区上按下、还没有开始拖动文字时不滚动。
        let selecting = self.pointer.drag.on_text()
            && !self.pointer.drag.pending_selection()
            && !matches!(self.pointer.drag, Drag::MoveText { moving: false, .. });
        let (t, (x, y)) = (self.layout.text, self.pointer.mouse);
        let Some(doc) = self.editor.active() else {
            return false;
        };
        // 拖选整行与横向位置无关。
        let sideways = !matches!(self.pointer.drag, Drag::SelectLine { .. });
        let track = self.text_hscroll_track();
        selecting
            && ((y < t.y && doc.scroll_line > 0.0)
                || (y > t.bottom() && doc.scroll_line < self.max_scroll_line())
                || (sideways && x < t.x && doc.scroll_x > 0.0)
                || (sideways && x > track.right() && doc.scroll_x < self.text_content_w - track.w))
    }

    /// 拖选整行：三击或点击行号栏之后，按光标所在行与按下的那一行重选整段行。
    pub(super) fn drag_select_line(&mut self, x: f32, y: f32, anchor: usize) {
        let t = self.layout.text;
        let scrolled = self.scroll_while_dragging(None, y);

        if let Some(pos) = self.pos_at(x, y.clamp(t.y, (t.bottom() - 1.0).max(t.y)))
            && let Some(doc) = self.editor.active_mut()
        {
            let line = doc.text().pos_to_line_col(pos).0;
            let (first, last) = if line < anchor {
                (line, anchor)
            } else {
                (anchor, line)
            };
            let start = doc.text().line_start(first);
            let end = doc.text().line_span(last).end;
            doc.selection = Selection::new(start, end);
        }

        if scrolled {
            self.clamp_scroll();
        }
        self.reset_blink();
        self.request_redraw();
    }
}

/// 返回鼠标超出编辑区边缘 `lines` 行时的滚动速度（行/秒）。
///
/// 紧贴边缘时为 6 行/秒，每远一行增加 6 行/秒，上限 120 行/秒。取自调参：刚超出边缘时可以
/// 逐行查看内容，拖远后可以快速到达文档两端。
fn drag_scroll_speed(lines: f32) -> f32 {
    (6.0 + 6.0 * lines).min(120.0)
}

impl App {
    /// 返回拖选超出边缘 `lines` 行时这一帧滚动的行数；距上次滚动的间隔最多按 100 ms 计算。
    pub(in crate::app) fn drag_scroll_lines(&mut self, lines: f32) -> f32 {
        let now = Instant::now();
        let elapsed = self
            .pointer
            .drag_scrolled_at
            .map_or(self.frame.frame_interval, |at| now - at)
            .min(std::time::Duration::from_millis(100));
        self.pointer.drag_scrolled_at = Some(now);
        drag_scroll_speed(lines) * elapsed.as_secs_f32()
    }
}
