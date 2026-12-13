//! 【文件树】【行定位与滚动】

use super::*;

impl App {
    /// 侧栏中放不下的名称是否用提示框显示，而不是悬停时展开（`ui.expandLongNames`）。
    pub(crate) fn long_names_in_tooltip(&self) -> bool {
        self.config.ui_expand_long_names == Some(false)
    }

    /// 返回可能需要展开显示全名的文件树行序号：鼠标悬停在文件树的行或分隔条上时，
    /// 鼠标纵坐标所在的行。
    ///
    /// 动画中和拖动时不展开，返回 `None`。
    pub(crate) fn overflow_candidate(&self) -> Option<usize> {
        let idle = self.panels.sidebar.motion.is_none() && matches!(self.pointer.drag, Drag::None);
        // 拖动文件时没有悬停目标，放不下的名称同样要显示，才看得到、放得进那几级目录。
        // 鼠标在分隔条上时只保持已展开的那一行：从编辑区一侧移到分隔条上不展开，分隔条可以拖动。
        let (_, y) = self.pointer.mouse;
        let pointing = match self.pointer.hover {
            Hover::TreeRow(_) => true,
            Hover::Splitter => self.over_tree_overflow_row(y),
            _ => false,
        } || self.tree_dragging().is_some_and(|drag| drag.active);
        let tree = self.layout.tree;

        if !(idle && pointing && (tree.y..tree.bottom()).contains(&y)) {
            return None;
        }

        // 展开、收起的动画中其他行在移动；正在展开、收起的这一行不动，继续显示完整名称。
        let row = self.tree_row_at(y)?;
        match &self.panels.tree.motion {
            Some(motion) if motion.parent != row => None,
            _ => Some(row),
        }
    }

    /// 文件树中 `y` 位置对应第几个条目；被固定在顶部的目录覆盖的区域算作该目录。
    pub(in crate::app) fn tree_row_at(&self, y: f32) -> Option<usize> {
        if let Some(sticky) = self.tree_sticky_at(y) {
            return Some(sticky.index);
        }
        match self.tree_slot_at(y) {
            TreeSlot::Entry(index) => Some(index),
            _ => None,
        }
    }

    /// 固定在顶部、位于 `y` 处的目录。
    ///
    /// 被推上去的层与其上一层重叠时，绘制在上方的是上一层。
    pub(in crate::app) fn tree_sticky_at(&self, y: f32) -> Option<StickyRow> {
        if y < self.layout.tree.y {
            return None;
        }
        self.tree_sticky()
            .into_iter()
            .find(|s| (s.rect.y..s.rect.bottom()).contains(&y))
    }

    /// 纵坐标 `y` 是否在文件树最后一行下方的空白区域内。
    pub(in crate::app) fn tree_blank_at(&self, y: f32) -> bool {
        self.tree_sticky_at(y).is_none() && matches!(self.tree_slot_at(y), TreeSlot::Empty)
    }

    /// 返回文件树中纵坐标 `y` 处的槽位，不考虑固定在顶部的目录。
    ///
    /// 排布规则与绘制（`view/workspace/sidebar.rs` 的 `draw_tree`）相同：目录展开或收起的动画中，
    /// 子行位置不变，只露出已显示的那一段，下方的行向上收起尚未显示的高度；正在收回的子行
    /// 已不在文件树中，对应 [`TreeSlot::Removed`]；新建时插入的那一行也不是条目，
    /// 对应 [`TreeSlot::Inserted`]。
    pub(super) fn tree_slot_at(&self, y: f32) -> TreeSlot {
        let Some(ws) = self.editor.workspace.as_ref() else {
            return TreeSlot::Empty;
        };
        let rows = ws.rows().len();
        let content_y = y - self.layout.tree.y + self.panels.tree.scroll;

        if content_y < 0.0 {
            return TreeSlot::Empty;
        }

        let motion = self.panels.tree.motion.as_ref().filter(|m| m.parent < rows);
        let shift = motion.map_or(0.0, |m| {
            let (_, end) = m.block();
            let hidden = m.hidden();
            if content_y >= end as f32 * TREE_ROW - hidden {
                hidden
            } else {
                0.0
            }
        });
        let v = ((content_y + shift) / TREE_ROW).floor() as usize;

        // 新建时插入的那一行不是条目，该行下方的行在数据中的序号要减 1。
        let v = match self.inserted_row() {
            Some(at) if v == at => return TreeSlot::Inserted,
            Some(at) if v > at => v - 1,
            _ => v,
        };

        let index = match motion {
            Some(m) if !m.removed.is_empty() && v >= m.block().0 => {
                if v < m.block().1 {
                    return TreeSlot::Removed;
                }
                v - m.removed.len()
            }
            _ => v,
        };
        if index < rows {
            TreeSlot::Entry(index)
        } else {
            TreeSlot::Empty
        }
    }

    /// 返回第 `index` 个条目所在行的上沿在窗口中的纵坐标（逻辑像素），排布规则与绘制相同。
    pub(crate) fn tree_row_top(&self, index: usize) -> f32 {
        let rows = self
            .editor
            .workspace
            .as_ref()
            .map_or(0, |ws| ws.rows().len());
        let motion = self.panels.tree.motion.as_ref().filter(|m| m.parent < rows);
        let mut v = index;
        if let Some(m) = motion.filter(|m| index > m.parent) {
            v += m.removed.len();
        }
        if self.inserted_row().is_some_and(|at| v >= at) {
            v += 1;
        }
        let block = motion.map(TreeMotion::block);
        let hidden = motion.map_or(0.0, TreeMotion::hidden);
        let scroll = crate::layout::drawn_scroll(self.panels.tree.scroll);
        tree_row_slot(self.layout.tree, scroll, v, block, hidden)
            .0
            .y
    }

    /// 返回文件树顶部最多固定的层数：不超过树高的 40%，也不超过 [`STICKY_MAX`]。
    pub(super) fn tree_sticky_max(&self) -> usize {
        if self.config.tree_sticky_scroll == Some(false) {
            return 0;
        }
        ((self.layout.tree.h * 0.4 / TREE_ROW).floor() as usize).min(STICKY_MAX)
    }

    /// 返回固定在文件树顶部的目录，外层在前。
    ///
    /// 逐层向下查找：已经固定了 n 层时，取紧挨着这些层下方露出的那一行；该行在第 n 层的上级
    /// 目录就是下一个固定的目录；如果该行本身是已展开的目录，且上沿已滚到固定区域之下，则
    /// 固定该行自己。目录最后一行的下沿滚到固定位置之下时，该目录被向上推；被推上去的这一层
    /// 之下不再固定其他目录。
    pub(crate) fn tree_sticky(&self) -> Vec<StickyRow> {
        let Some(ws) = self.editor.workspace.as_ref() else {
            return Vec::new();
        };
        let rows = ws.rows();
        let tree = self.layout.tree;
        let mut stack: Vec<StickyRow> = Vec::new();

        while stack.len() < self.tree_sticky_max() {
            let level = stack.len();
            let top = tree.y + level as f32 * TREE_ROW;
            // 露出的是输入名字的那一行时，取它所在的目录；是正在收回的子行时，取被收起的目录。
            let first = match self.tree_slot_at(top) {
                TreeSlot::Entry(index) => index,
                TreeSlot::Inserted => match self.name_input_row() {
                    Some((index, _)) if index > 0 => index - 1,
                    _ => break,
                },
                TreeSlot::Removed => match &self.panels.tree.motion {
                    Some(m) => m.parent,
                    None => break,
                },
                TreeSlot::Empty => break,
            };

            let entry = &rows[first];
            // 顺着上级往上走到第 `level` 层，不往回扫一整段兄弟行。
            let index = if entry.depth > level {
                let mut i = first;
                while rows[i].depth > level
                    && let Some(parent) = rows[i].parent
                {
                    i = parent;
                }
                if rows[i].depth != level {
                    break;
                }
                i
            } else if entry.depth == level
                && entry.kind == EntryKind::Dir
                && entry.expanded
                && self.tree_row_top(first) < top - 0.5
            {
                first
            } else {
                break;
            };

            let count = rows[index].end - index - 1;
            if count == 0 {
                break;
            }
            let bottom = self.tree_row_top(index + count) + TREE_ROW;
            let y = top.min(bottom - TREE_ROW);
            stack.push(StickyRow {
                index,
                level,
                rect: Rect::new(tree.x, y, tree.w, TREE_ROW),
            });
            if y < top {
                break;
            }
        }

        stack
    }

    /// 点击固定在顶部的目录时先调用：滚动文件树，使该目录的实际行（条目 `index`）停在该目录被
    /// 固定的位置（第 `level` 层，从 0 起），画面看起来没有移动；之后再展开或收起。
    pub(in crate::app::workspace) fn settle_sticky(&mut self, index: usize, level: usize) {
        let target = self.layout.tree.y + level as f32 * TREE_ROW;
        self.panels.tree.scroll =
            (self.panels.tree.scroll + self.tree_row_top(index) - target).max(0.0);
    }

    /// 返回文件树中输入名字那一行的（行号，缩进层级），均从 0 起：新建时是目标目录子树的第一行
    /// （插入的行），改名时是原条目所在的行。
    ///
    /// 按当前的各行计算，后台刷新增删条目后随目标移动；目标已不在树中时为 `None`。
    pub(crate) fn name_input_row(&self) -> Option<(usize, usize)> {
        let entry = self.panels.name_input.as_ref()?;
        let ws = self.editor.workspace.as_ref()?;
        let (path, below) = match &entry.rename {
            Some((path, _)) => (path, 0),
            None if entry.dir == ws.root => return Some((0, 0)),
            None => (&entry.dir, 1),
        };
        let at = ws.row_of(path)?;
        Some((at + below, ws.rows()[at].depth + below))
    }

    /// 返回新建时插入文件树的那一行所在的槽位序号。
    ///
    /// 改名是在原来那一行上进行，不插入行，此时返回 `None`。
    pub(super) fn inserted_row(&self) -> Option<usize> {
        let entry = self.panels.name_input.as_ref()?;
        let (index, _) = self.name_input_row()?;
        entry.rename.is_none().then_some(index)
    }

    /// 返回第 `index` 个条目绘制在第几个槽位：位于新建时插入的那一行之后的条目向下挪一格。
    pub(crate) fn tree_slot_of(&self, index: usize) -> usize {
        match self.inserted_row() {
            Some(at) if index >= at => index + 1,
            _ => index,
        }
    }

    /// 滚动文件树，使第 `index` 个条目可见；已经可见时不动，`center` 为 `true` 时把该条目放到中间。
    ///
    /// 条目滚到上方时，该条目的各级上级目录会固定在顶部，因此要停在这些固定行之下，不能被遮住。
    pub(in crate::app) fn scroll_tree_to(&mut self, index: usize, center: bool) {
        let depth = self
            .editor
            .workspace
            .as_ref()
            .and_then(|ws| ws.rows().get(index))
            .map_or(0, |e| e.depth);
        self.scroll_tree_to_slot(self.tree_slot_of(index), depth, center);
    }

    /// 滚动文件树，使第 `slot` 个槽位可见，该槽位位于第 `depth` 层。
    ///
    /// 新建时插入的那一行还没有条目序号，用槽位定位。
    pub(super) fn scroll_tree_to_slot(&mut self, slot: usize, depth: usize, center: bool) {
        let tree_h = self.layout.tree.h;
        let y = slot as f32 * TREE_ROW;
        let above = depth.min(self.tree_sticky_max()) as f32 * TREE_ROW;
        let visible = y >= self.panels.tree.scroll + above
            && y + TREE_ROW <= self.panels.tree.scroll + tree_h;

        let before = self.panels.tree.scroll;
        self.panels.tree.scroll = match (visible, center) {
            (true, _) => self.panels.tree.scroll,
            (false, true) => (y - tree_h / 2.0).max(0.0),
            (false, false) => {
                scroll_to_show(self.panels.tree.scroll, y - above, y + TREE_ROW, tree_h).max(0.0)
            }
        };
        self.glide_pane(ScrollTarget::Tree, before);
    }
}
