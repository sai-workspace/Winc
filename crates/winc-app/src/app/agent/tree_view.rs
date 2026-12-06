//! 【Winc Agent】【会话分支树过滤与折叠模型】为 `/tree` 分支视图构建高信噪比树形展示行：
//! - 默认将高频 `ToolResult`、`MicroCompact` 及纯工具派发中间跳折叠为可点击展开的「工具调用」分组行；
//! - 仅在真实分支分叉点（`child_count > 1`）与展开的工具子节点处递进视觉缩进，消除线性链路多余竖线；
//! - 统一承接键盘上下选择、回车展开/跳转以及滚轮/滚动条游标钳位。

use std::collections::{HashMap, HashSet};

use winc_agent::acp::{SessionTreeNode, SessionTreeNodeKind, SessionTreeSnapshot};

/// `/tree` 会话树分支检查器状态。
pub(crate) struct TreeViewerState {
    /// 内核返回的只读会话分支树快照。
    pub(crate) snapshot: SessionTreeSnapshot,
    /// 当前选中行在 `display_rows()` 中的下标。
    pub(crate) selected: usize,
    /// 列表首行滚动下标（按展示行计）。
    pub(crate) scroll: usize,
    /// 是否以「分叉为独立新会话」模式执行确认动作。
    pub(crate) fork_mode: bool,
    /// 是否全局展开显示全部工具调用节点（默认 `false`，隐藏工具节点以保持树形简洁）。
    pub(crate) show_all_tools: bool,
    /// 已单独点击展开的工具分组 ID 集合（键为该分组首个工具节点的 `id`）。
    pub(crate) expanded_tool_groups: HashSet<String>,
}

/// 分支树列表单行展示项：可导航实体节点或折叠的工具调用分组行。
#[derive(Debug, Clone)]
pub(crate) enum TreeDisplayRow {
    /// 可选中、可原地切换或分叉的真实会话节点。
    Node {
        /// 在 `snapshot.nodes` 中的原始下标。
        node_idx: usize,
        /// 压缩后的视觉缩进层级（0..=6）。
        visual_depth: usize,
        /// 是否为已展开工具分组内的子节点。
        is_tool_child: bool,
    },
    /// 可点击展开/收起的隐藏工具节点分组摘要行。
    ToolGroup {
        /// 分组唯一标识（首个隐藏节点 ID）。
        group_id: String,
        /// 视觉缩进层级（0..=6）。
        visual_depth: usize,
        /// 当前是否已展开显示组内明细。
        expanded: bool,
        /// 组内是否存在处于当前激活路径上的节点。
        on_active_path: bool,
        /// 简短工具名预览摘要。
        summary: String,
    },
}

impl TreeViewerState {
    /// 基于会话快照初始化分支树状态，默认隐藏工具节点并选中最新可见主干节点。
    ///
    /// 参数:
    /// - `snapshot`: 内核返回的会话树快照
    ///
    /// 返回:
    /// - 初始化完成的 `TreeViewerState`
    pub(crate) fn new(snapshot: SessionTreeSnapshot) -> Self {
        let mut state = Self {
            snapshot,
            selected: 0,
            scroll: 0,
            fork_mode: false,
            show_all_tools: false,
            expanded_tool_groups: HashSet::new(),
        };
        let rows = state.display_rows();
        // 1. 优先将初始选中项定位至当前激活叶节点所在行
        if let Some(active_pos) = rows.iter().rposition(|row| match row {
            TreeDisplayRow::Node { node_idx, .. } => {
                state.snapshot.nodes.get(*node_idx).is_some_and(|n| n.is_active_leaf)
            }
            TreeDisplayRow::ToolGroup { .. } => false,
        }) {
            state.selected = active_pos;
        } else {
            state.selected = rows.len().saturating_sub(1);
        }
        state.scroll = state.selected.saturating_sub(8);
        state
    }

    /// 构建当前过滤与折叠态下可见的树形展示行序列。
    ///
    /// 返回:
    /// - 按先序排列的展示行列表
    pub(crate) fn display_rows(&self) -> Vec<TreeDisplayRow> {
        let nodes = &self.snapshot.nodes;
        if nodes.is_empty() {
            return Vec::new();
        }
        // 1. 计算真实分支缩进层级：仅在父节点存在多分支分叉时缩进 +1，避免线性长对话堆叠无意义竖线
        let branch_depths = compute_branch_depths(nodes);

        if self.show_all_tools {
            return nodes
                .iter()
                .enumerate()
                .map(|(node_idx, node)| TreeDisplayRow::Node {
                    node_idx,
                    visual_depth: branch_depths[node_idx].min(6),
                    is_tool_child: is_collapsible_tool_node(node),
                })
                .collect();
        }

        // 2. 将连续的工具调用与结果节点折叠为可点击展开的分组行
        let mut out = Vec::with_capacity(nodes.len());
        let mut i = 0;
        while i < nodes.len() {
            if is_collapsible_tool_node(&nodes[i]) {
                let start = i;
                while i < nodes.len() && is_collapsible_tool_node(&nodes[i]) {
                    i += 1;
                }
                let group_slice = &nodes[start..i];
                let group_id = group_slice[0].id.clone();
                let expanded = self.expanded_tool_groups.contains(&group_id);
                let base_depth = branch_depths[start].min(5);
                let on_active = group_slice.iter().any(|n| n.on_active_path);
                let summary = summarize_tool_group(group_slice);
                out.push(TreeDisplayRow::ToolGroup {
                    group_id,
                    visual_depth: base_depth,
                    expanded,
                    on_active_path: on_active,
                    summary,
                });
                if expanded {
                    for idx in start..i {
                        out.push(TreeDisplayRow::Node {
                            node_idx: idx,
                            visual_depth: (base_depth + 1).min(6),
                            is_tool_child: true,
                        });
                    }
                }
            } else {
                out.push(TreeDisplayRow::Node {
                    node_idx: i,
                    visual_depth: branch_depths[i].min(6),
                    is_tool_child: false,
                });
                i += 1;
            }
        }
        out
    }

    /// 切换指定工具分组的展开或折叠状态，并确保选中游标与滚动偏移保持在有效范围内。
    ///
    /// 参数:
    /// - `group_id`: 工具分组标识
    pub(crate) fn toggle_tool_group(&mut self, group_id: &str) {
        if !self.expanded_tool_groups.remove(group_id) {
            self.expanded_tool_groups.insert(group_id.to_owned());
        }
        let len = self.display_rows().len();
        if len > 0 {
            self.selected = self.selected.min(len - 1);
            self.scroll = self.scroll.min(len - 1);
        }
    }

    /// 切换是否全局显示所有工具节点，并重新钳位选中行与滚动位置。
    pub(crate) fn toggle_all_tools(&mut self) {
        self.show_all_tools = !self.show_all_tools;
        let len = self.display_rows().len();
        if len > 0 {
            self.selected = self.selected.min(len - 1);
            self.scroll = self.scroll.min(len - 1);
        } else {
            self.selected = 0;
            self.scroll = 0;
        }
    }

    /// 返回当前选中行对应的真实节点 ID（若选中行是工具折叠分组则返回 `None`）。
    ///
    /// 返回:
    /// - 可导航节点 ID，或 `None`
    pub(crate) fn selected_node_id(&self) -> Option<String> {
        let rows = self.display_rows();
        match rows.get(self.selected) {
            Some(TreeDisplayRow::Node { node_idx, .. }) => {
                self.snapshot.nodes.get(*node_idx).map(|n| n.id.clone())
            }
            _ => None,
        }
    }

    /// 沿当前可见展示行列表移动选中游标（支持上下键循环与自动滚入视口）。
    ///
    /// 参数:
    /// - `delta`: 移动步数（正数向下，负数向上）
    pub(crate) fn step_selection(&mut self, delta: isize) {
        let count = self.display_rows().len();
        if count == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + 10 {
            self.scroll = self.selected.saturating_sub(9);
        }
    }
}

/// 判定节点是否属于默认应折叠隐藏的工具调用/结果节点。
///
/// 规则:
/// - `ToolResult` 与 `MicroCompact` 始终归类为工具噪声节点（除非为当前激活叶节点或分叉点）；
/// - 摘要以「调用工具:」开头的纯派发 `Assistant` 中间跳且非激活叶/分叉点时一并归入折叠组。
fn is_collapsible_tool_node(node: &SessionTreeNode) -> bool {
    if node.is_active_leaf || node.child_count > 1 {
        return false;
    }
    match node.kind {
        SessionTreeNodeKind::ToolResult | SessionTreeNodeKind::MicroCompact => true,
        SessionTreeNodeKind::Assistant => {
            let s = node.summary.trim();
            s.starts_with("调用工具:") || s.starts_with("调用工具：")
        }
        _ => false,
    }
}

/// 计算每个节点基于「真实分支分叉次数」的紧凑视觉层级。
fn compute_branch_depths(nodes: &[SessionTreeNode]) -> Vec<usize> {
    let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(nodes.len());
    for (i, n) in nodes.iter().enumerate() {
        id_to_idx.insert(n.id.as_str(), i);
    }
    let mut depths = vec![0usize; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        if let Some(pid) = node.parent_id.as_deref()
            && let Some(&pidx) = id_to_idx.get(pid)
        {
            let parent = &nodes[pidx];
            depths[i] = depths[pidx] + usize::from(parent.child_count > 1);
        }
    }
    depths
}

/// 为折叠的工具节点分组生成简短易读的摘要（提炼去重工具名）。
fn summarize_tool_group(nodes: &[SessionTreeNode]) -> String {
    let mut names: Vec<String> = Vec::new();
    for n in nodes {
        let raw = n.summary.trim();
        let extracted = if let Some(rest) = raw
            .strip_prefix("调用工具:")
            .or_else(|| raw.strip_prefix("调用工具："))
        {
            rest.split([',', '，'])
                .next()
                .map(str::trim)
                .unwrap_or("")
        } else {
            raw.split([' ', '(', '（', ':'])
                .next()
                .map(str::trim)
                .unwrap_or("")
        };
        if !extracted.is_empty() && !names.iter().any(|x| x == extracted) {
            names.push(extracted.to_owned());
            if names.len() >= 3 {
                break;
            }
        }
    }
    if names.is_empty() {
        format!("工具节点 · {} 项（点击展开）", nodes.len())
    } else {
        format!("工具节点 · {} 项（{}）", nodes.len(), names.join("、"))
    }
}
