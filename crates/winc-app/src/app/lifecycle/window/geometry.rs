//! 【窗口】【工作区布局】分配编辑器、Agent、终端和浮层的可用空间。

use super::*;

impl App {
    /// 计算 Agent 停靠栏（支持左侧/右侧停靠）、隐藏空欢迎页占满或 Codex 宽屏工作区的布局矩形与可拖分隔条。
    pub(super) fn place_agent(&mut self) {
        let l = &self.layout;
        let column = Rect::new(
            l.top_bar.x,
            l.top_bar.y,
            l.top_bar.w,
            l.editor.bottom() - l.top_bar.y,
        );
        self.layout.agent = Rect::default();
        self.layout.agent_divider = Rect::default();
        let shown = self.agent_shown();
        if shown <= 0.0 || column.w <= 0.0 || column.h <= 0.0 {
            return;
        }
        let workspace = self.agent_workspace_mode();
        let dock_left = workspace || self.agent.dock_left;
        let hiding_welcome = self.agent_hiding_welcome();
        let full = self.agent_fill();
        if full >= 1.0 || hiding_welcome {
            self.layout.column = column;
            let slide = 1.0 - shown;
            let dx = ((column.w + ISLAND_GAP) * slide).round();
            let ax = if dock_left {
                column.x - dx
            } else {
                column.x + dx
            };
            self.layout.agent = Rect::new(ax, column.y, column.w, column.h);
            if shown >= 1.0 {
                let l = &mut self.layout;
                for rect in [
                    &mut l.top_bar,
                    &mut l.tabs,
                    &mut l.editor,
                    &mut l.gutter,
                    &mut l.text,
                ] {
                    rect.w = 0.0;
                }
                l.search = Rect::default();
            }
            return;
        }
        let room = self.layout.editor.w - agent::AGENT_EDITOR_MIN_WIDTH - ISLAND_GAP;
        if room < agent::MIN_AGENT_WIDTH {
            if workspace && self.agent.workspace_ui.editor {
                return;
            }
            // 窗口较窄无法与编辑区并排停靠时，自动以单栏覆盖编辑列，确保半屏平铺窗口点击打开立即可见
            if column.w >= agent::MIN_AGENT_WIDTH {
                self.layout.column = column;
                let slide = 1.0 - shown;
                let dx = ((column.w + ISLAND_GAP) * slide).round();
                let ax = if dock_left {
                    column.x - dx
                } else {
                    column.x + dx
                };
                self.layout.agent = Rect::new(ax, column.y, column.w, column.h);
                if shown >= 1.0 {
                    let l = &mut self.layout;
                    for rect in [
                        &mut l.top_bar,
                        &mut l.tabs,
                        &mut l.editor,
                        &mut l.gutter,
                        &mut l.text,
                    ] {
                        rect.w = 0.0;
                    }
                    l.search = Rect::default();
                }
            }
            return;
        }
        let w = match self.agent.width {
            _ if workspace => self.workspace_chat_width(column.w - ISLAND_GAP),
            w if w > 0.0 => w,
            _ => agent::DEFAULT_AGENT_WIDTH,
        };
        let l = &mut self.layout;
        let w = w.clamp(agent::MIN_AGENT_WIDTH, room);
        let shrink = ((w + ISLAND_GAP) * shown).round();
        let top = l.top_bar.y;
        let h = l.editor.bottom() - top;

        let (mut card, divider) = if dock_left {
            for rect in [&mut l.top_bar, &mut l.tabs, &mut l.editor, &mut l.text] {
                rect.x += shrink;
                rect.w = (rect.w - shrink).max(0.0);
            }
            l.gutter.x += shrink;
            let slide_out = ((w + ISLAND_GAP) * (1.0 - shown)).round();
            let left_card = Rect::new(column.x - slide_out, top, w, h);
            let div = if shown < 1.0 {
                Rect::default()
            } else {
                Rect::new(left_card.right(), top, ISLAND_GAP, h)
            };
            (left_card, div)
        } else {
            for rect in [&mut l.top_bar, &mut l.tabs, &mut l.editor, &mut l.text] {
                rect.w = (rect.w - shrink).max(0.0);
            }
            l.search.x -= shrink;
            let right_card = Rect::new(l.editor.right() + ISLAND_GAP, top, w, h);
            let div = if shown < 1.0 {
                Rect::default()
            } else {
                Rect::new(l.editor.right(), top, ISLAND_GAP, h)
            };
            (right_card, div)
        };

        if full > 0.0 {
            self.layout.column = column;
            let mix = |a: f32, b: f32| (a + (b - a) * full).round();
            card = Rect::new(
                mix(card.x, column.x),
                mix(card.y, column.y),
                mix(card.w, column.w),
                mix(card.h, column.h),
            );
            self.layout.agent = card;
            self.layout.agent_divider = Rect::default();
        } else {
            self.layout.agent = card;
            self.layout.agent_divider = divider;
        }
    }

    /// 右上角的提示、冲突卡片和输入条所在的区域：平常是编辑区；面板铺满编辑区一栏时是面板
    /// 标签栏以下的内容区域。最大化、还原途中按同一进度在两者之间过渡，不随面板的边移动。
    pub(crate) fn overlay_area(&self) -> Rect {
        let editor = self.layout.editor;
        let Some(dock) = self.terminal.fullscreen_dock() else {
            return editor;
        };
        let fill = self.terminal.dock(dock).fill();
        let dock_card = self.terminal_dock_card(dock);
        if fill <= 0.0 || dock_card.w <= 0.0 {
            return editor;
        }
        let card = if self.terminal.group_dock(self.terminal.group_at) == dock
            && !self.terminal_in_editor()
        {
            self.terminal_content_card_in(self.layout.column)
        } else {
            self.layout.column
        };
        let top = card.y + terminal::header_height(card);
        let full = Rect::new(card.x, top, card.w, card.bottom() - top);
        if fill >= 1.0 {
            return full;
        }
        let mix = |a: f32, b: f32| (a + (b - a) * fill).round();
        let (x, y) = (mix(editor.x, full.x), mix(editor.y, full.y));
        let (right, bottom) = (
            mix(editor.right(), full.right()),
            mix(editor.bottom(), full.bottom()),
        );
        Rect::new(x, y, right - x, bottom - y)
    }

    /// 右上角浮层的上边界（不含留白）：编辑区或面板的查找条打开时是查找条的下边；最大化、
    /// 还原途中是区域的上边。
    pub(crate) fn overlay_top(&self) -> f32 {
        let area = self.overlay_area();
        if area != self.layout.editor {
            if self
                .terminal
                .fullscreen_dock()
                .is_some_and(|dock| self.terminal.dock(dock).grow.is_some())
            {
                return area.y;
            }
            return self.terminal_find_bar().map_or(area.y, |bar| bar.bottom());
        }
        if self.layout.search.h > 0.0 {
            self.layout.search.bottom()
        } else {
            area.y
        }
    }
}
