//! 【Winc Agent】【会话分支树拓扑与折叠模型】为 `/tree` 分支视图构建真实树形拓扑展示行：
//! - 默认将高频 `ToolResult`、`MicroCompact` 及纯工具派发中间跳折叠为可点击展开的「工具」分组行；
//! - 为每一行精确计算父子贯通主干与分叉肘线拓扑（`ancestor_continues`、`connects_from_parent`、
//!   `is_last_child`、`has_continuation_below`），让单线主干贯通、真实分叉与展开工具组呈现标准树形结构；
//! - 统一承接键盘上下选择、回车展开/跳转以及滚轮/滚动条游标钳位。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use winc_agent::acp::{SessionTreeNode, SessionTreeNodeKind, SessionTreeSnapshot};

/// 缓存的树形展示行条目 `(show_all_tools, layout_rev, expanded_len, rows)`。
type TreeRowsCacheEntry = (bool, u64, usize, Arc<Vec<TreeDisplayRow>>);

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
    /// 折叠态变更版本号（用于在 `toggle_tool_group` / `toggle_all_tools` 后失效拓扑缓存）。
    layout_rev: u64,
    /// 缓存的树形展示行序列 `(show_all_tools, layout_rev, expanded_len, Arc<Vec<TreeDisplayRow>>)`。
    cached_rows: RefCell<Option<TreeRowsCacheEntry>>,
}

/// 单行树形连线拓扑元数据（驱动 `│`、`├─`、`└─` 与激活路径着色的精确绘制）。
#[derive(Debug, Clone)]
pub(crate) struct TreeRowTopology {
    /// 当前行缩进层级（`0..=6`）
    pub(crate) depth: usize,
    /// 每一祖先列 `0..depth` 是否在当前行之后仍有未闭合的同级分支（绘制贯通竖线 `│`）
    pub(crate) ancestor_continues: Vec<bool>,
    /// 本行是否与父节点处于同一列（线性直连主干 `│`）而非分叉右移新列（`├─` / `└─`）
    pub(crate) same_column_as_parent: bool,
    /// 当 `same_column_as_parent == false` 时，是否为父节点下最后一个展示子分支（`└─` vs `├─`）
    pub(crate) is_last_child: bool,
    /// 当前行圆点顶部是否承接父连线（根节点为 `false`）
    pub(crate) has_parent: bool,
    /// 当前行圆点下方是否引出同列直系子节点或分叉支干（向下绘制半段竖线）
    pub(crate) has_child_below: bool,
    /// 当前行是否处于激活路径上（连线高亮）
    pub(crate) on_active_path: bool,
    /// 当前节点自身是否为多分叉父节点（展示分支数徽标）
    pub(crate) branch_children: usize,
}

/// 分支树列表单行展示项：可导航实体节点或折叠的工具调用分组行。
#[derive(Debug, Clone)]
pub(crate) enum TreeDisplayRow {
    /// 可选中、可原地切换或分叉的真实会话节点。
    Node {
        /// 在 `snapshot.nodes` 中的原始下标。
        node_idx: usize,
        /// 是否为已展开工具分组内的子节点。
        is_tool_child: bool,
        /// 真实树形连线拓扑元数据。
        topo: TreeRowTopology,
    },
    /// 可点击展开/收起的隐藏工具节点分组摘要行。
    ToolGroup {
        /// 分组唯一标识（首个隐藏节点 ID）。
        group_id: String,
        /// 当前是否已展开显示组内明细。
        expanded: bool,
        /// 组内节点总数。
        count: usize,
        /// 简短工具名预览摘要。
        summary: String,
        /// 真实树形连线拓扑元数据。
        topo: TreeRowTopology,
    },
}

impl TreeDisplayRow {
    /// 返回该展示行的树形拓扑元数据引用。
    pub(crate) fn topo(&self) -> &TreeRowTopology {
        match self {
            Self::Node { topo, .. } | Self::ToolGroup { topo, .. } => topo,
        }
    }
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
            layout_rev: 0,
            cached_rows: RefCell::new(None),
        };
        let rows = state.display_rows();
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
        state.scroll = state.selected.saturating_sub(6);
        state
    }

    /// 构建或复用当前过滤与折叠态下带有完整父子拓扑连线的树形展示行序列。
    ///
    /// 返回:
    /// - 按 DFS 先序排列、含精准连线元数据的共享展示行列表 `Arc<Vec<TreeDisplayRow>>`
    pub(crate) fn display_rows(&self) -> Arc<Vec<TreeDisplayRow>> {
        let exp_len = self.expanded_tool_groups.len();
        if let Some((cached_all, cached_rev, cached_exp_len, rows)) =
            self.cached_rows.borrow().as_ref()
            && *cached_all == self.show_all_tools
            && *cached_rev == self.layout_rev
            && *cached_exp_len == exp_len
        {
            return Arc::clone(rows);
        }
        let computed = Arc::new(self.compute_display_rows());
        *self.cached_rows.borrow_mut() = Some((
            self.show_all_tools,
            self.layout_rev,
            exp_len,
            Arc::clone(&computed),
        ));
        computed
    }

    /// 实际计算当前树拓扑展示行（仅在折叠状态变更时运行一次）。
    fn compute_display_rows(&self) -> Vec<TreeDisplayRow> {
        let nodes = &self.snapshot.nodes;
        if nodes.is_empty() {
            return Vec::new();
        }

        // 1. 计算每个节点基于「真实分支分叉次数」的紧凑树层级
        let mut node_id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(nodes.len());
        for (idx, n) in nodes.iter().enumerate() {
            node_id_to_idx.insert(n.id.as_str(), idx);
        }
        let branch_depths = compute_branch_depths(nodes, &node_id_to_idx);

        enum TempRow {
            Node {
                node_idx: usize,
                is_tool_child: bool,
                parent_key: Option<String>,
                depth: usize,
                on_active: bool,
                branch_children: usize,
            },
            Group {
                group_id: String,
                parent_key: Option<String>,
                depth: usize,
                on_active: bool,
                hidden: Vec<usize>,
            },
        }

        fn nearest_non_collapsible_ancestor<'a>(
            node: &'a SessionTreeNode,
            nodes: &'a [SessionTreeNode],
            id_to_idx: &HashMap<&str, usize>,
        ) -> Option<&'a str> {
            let mut cursor = node.parent_id.as_deref();
            let mut hops = 0usize;
            while let Some(pid) = cursor {
                if hops > nodes.len() {
                    break;
                }
                hops += 1;
                let &pidx = id_to_idx.get(pid)?;
                if !is_collapsible_tool_node(&nodes[pidx]) {
                    return Some(pid);
                }
                cursor = nodes[pidx].parent_id.as_deref();
            }
            None
        }

        // 2. 先按原始 DFS 顺序归并主节点与按最近可见父节点聚合的工具分组
        let mut temp_rows: Vec<TempRow> = Vec::with_capacity(nodes.len());
        if self.show_all_tools {
            for (idx, node) in nodes.iter().enumerate() {
                temp_rows.push(TempRow::Node {
                    node_idx: idx,
                    is_tool_child: is_collapsible_tool_node(node),
                    parent_key: node.parent_id.clone(),
                    depth: branch_depths[idx].min(6),
                    on_active: node.on_active_path,
                    branch_children: if node.child_count > 1 {
                        node.child_count
                    } else {
                        0
                    },
                });
            }
        } else {
            let mut group_by_parent: HashMap<String, usize> = HashMap::new();
            for (idx, node) in nodes.iter().enumerate() {
                if is_collapsible_tool_node(node) {
                    let parent_id = nearest_non_collapsible_ancestor(node, nodes, &node_id_to_idx);
                    let group_key = parent_id.unwrap_or("__root__").to_owned();
                    if let Some(&temp_idx) = group_by_parent.get(&group_key) {
                        if let TempRow::Group {
                            hidden,
                            on_active,
                            ..
                        } = &mut temp_rows[temp_idx]
                        {
                            hidden.push(idx);
                            *on_active |= node.on_active_path;
                        }
                    } else {
                        let temp_idx = temp_rows.len();
                        group_by_parent.insert(group_key, temp_idx);
                        temp_rows.push(TempRow::Group {
                            group_id: node.id.clone(),
                            parent_key: parent_id.map(str::to_owned),
                            depth: branch_depths[idx].min(6),
                            on_active: node.on_active_path,
                            hidden: vec![idx],
                        });
                    }
                } else {
                    let parent_id = nearest_non_collapsible_ancestor(node, nodes, &node_id_to_idx);
                    temp_rows.push(TempRow::Node {
                        node_idx: idx,
                        is_tool_child: false,
                        parent_key: parent_id.map(str::to_owned),
                        depth: branch_depths[idx].min(6),
                        on_active: node.on_active_path,
                        branch_children: if node.child_count > 1 {
                            node.child_count
                        } else {
                            0
                        },
                    });
                }
            }
        }

        // 3. 展开为逻辑展示行：工具分组头行下按需插入组内工具节点
        enum RawRow {
            Node {
                node_idx: usize,
                is_tool_child: bool,
                logical_parent_row: Option<usize>,
                depth: usize,
                on_active: bool,
                branch_children: usize,
            },
            ToolGroup {
                group_id: String,
                expanded: bool,
                count: usize,
                summary: String,
                logical_parent_row: Option<usize>,
                depth: usize,
                on_active: bool,
            },
        }

        let mut key_to_row: HashMap<String, usize> = HashMap::with_capacity(nodes.len());
        let mut raw_rows: Vec<RawRow> = Vec::with_capacity(nodes.len());
        for temp in temp_rows {
            match temp {
                TempRow::Node {
                    node_idx,
                    is_tool_child,
                    parent_key,
                    depth,
                    on_active,
                    branch_children,
                } => {
                    let parent_row = parent_key.and_then(|key| key_to_row.get(&key).copied());
                    let row_idx = raw_rows.len();
                    key_to_row.insert(nodes[node_idx].id.clone(), row_idx);
                    raw_rows.push(RawRow::Node {
                        node_idx,
                        is_tool_child,
                        logical_parent_row: parent_row,
                        depth,
                        on_active,
                        branch_children,
                    });
                }
                TempRow::Group {
                    group_id,
                    parent_key,
                    depth,
                    on_active,
                    hidden,
                } => {
                    let expanded = self.expanded_tool_groups.contains(&group_id);
                    let parent_row = parent_key.and_then(|key| key_to_row.get(&key).copied());
                    let summary = summarize_tool_group(nodes, &hidden);
                    let group_row_idx = raw_rows.len();
                    raw_rows.push(RawRow::ToolGroup {
                        group_id,
                        expanded,
                        count: hidden.len(),
                        summary,
                        logical_parent_row: parent_row,
                        depth,
                        on_active,
                    });
                    if expanded {
                        for hidden_idx in hidden {
                            raw_rows.push(RawRow::Node {
                                node_idx: hidden_idx,
                                is_tool_child: true,
                                logical_parent_row: Some(group_row_idx),
                                depth: (depth + 1).min(6),
                                on_active: nodes[hidden_idx].on_active_path,
                                branch_children: 0,
                            });
                        }
                    }
                }
            }
        }

        // 4. 基于展示行父子关系计算每行的精确树形连线（同父最后子项、祖先持续竖线、下方延续干线）
        let n_rows = raw_rows.len();
        let parent_of: Vec<Option<usize>> = raw_rows
            .iter()
            .map(|r| match r {
                RawRow::Node {
                    logical_parent_row, ..
                }
                | RawRow::ToolGroup {
                    logical_parent_row, ..
                } => *logical_parent_row,
            })
            .collect();
        let depth_of: Vec<usize> = raw_rows
            .iter()
            .map(|r| match r {
                RawRow::Node { depth, .. } | RawRow::ToolGroup { depth, .. } => *depth,
            })
            .collect();

        let mut children_of: Vec<Vec<usize>> = vec![Vec::new(); n_rows];
        for (idx, p) in parent_of.iter().enumerate() {
            if let Some(pidx) = p {
                children_of[*pidx].push(idx);
            }
        }

        let mut out = Vec::with_capacity(n_rows);
        for (idx, raw) in raw_rows.into_iter().enumerate() {
            let depth = depth_of[idx];
            let p_row = parent_of[idx];
            let same_col = p_row.is_some_and(|pr| depth_of[pr] == depth);
            let is_last_child = p_row.is_none_or(|pr| {
                children_of[pr]
                    .iter()
                    .rev()
                    .find(|&&c| depth_of[c] == depth)
                    .copied()
                    == Some(idx)
            });
            let has_child_below = !children_of[idx].is_empty();

            // 为每个祖先层级 `d in 0..depth` 判断该分支通道在当前行后是否还有未结束的兄弟节点
            let mut ancestor_continues = vec![false; depth];
            let mut walk = p_row;
            let mut hops = 0usize;
            while let Some(anc) = walk {
                let anc_d = depth_of[anc];
                if anc_d < depth {
                    let has_later_child = children_of[anc].iter().any(|&c| c > idx);
                    if has_later_child {
                        ancestor_continues[anc_d] = true;
                    }
                }
                if hops > n_rows {
                    break;
                }
                hops += 1;
                walk = parent_of[anc];
            }

            let (on_active, branch_children) = match &raw {
                RawRow::Node {
                    on_active,
                    branch_children,
                    ..
                } => (*on_active, *branch_children),
                RawRow::ToolGroup { on_active, .. } => (*on_active, 0),
            };
            let topo = TreeRowTopology {
                depth,
                ancestor_continues,
                same_column_as_parent: same_col,
                is_last_child,
                has_parent: p_row.is_some(),
                has_child_below,
                on_active_path: on_active,
                branch_children,
            };
            match raw {
                RawRow::Node {
                    node_idx,
                    is_tool_child,
                    ..
                } => out.push(TreeDisplayRow::Node {
                    node_idx,
                    is_tool_child,
                    topo,
                }),
                RawRow::ToolGroup {
                    group_id,
                    expanded,
                    count,
                    summary,
                    ..
                } => out.push(TreeDisplayRow::ToolGroup {
                    group_id,
                    expanded,
                    count,
                    summary,
                    topo,
                }),
            }
        }
        out
    }

    /// 切换指定工具分组的展开或折叠状态，并确保选中游标与滚动偏移保持在有效范围内。
    pub(crate) fn toggle_tool_group(&mut self, group_id: &str) {
        if !self.expanded_tool_groups.remove(group_id) {
            self.expanded_tool_groups.insert(group_id.to_owned());
        }
        self.layout_rev = self.layout_rev.wrapping_add(1);
        let len = self.display_rows().len();
        if len > 0 {
            self.selected = self.selected.min(len - 1);
            self.scroll = self.scroll.min(len - 1);
        }
    }

    /// 切换是否全局显示所有工具节点，并重新钳位选中行与滚动位置。
    pub(crate) fn toggle_all_tools(&mut self) {
        self.show_all_tools = !self.show_all_tools;
        self.layout_rev = self.layout_rev.wrapping_add(1);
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
    pub(crate) fn step_selection(&mut self, delta: isize) {
        let count = self.display_rows().len();
        if count == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + 9 {
            self.scroll = self.selected.saturating_sub(8);
        }
    }
}

/// 判定节点是否属于默认应折叠隐藏的工具调用/结果节点（含同时输出正文与工具调用的助手节点）。
fn is_collapsible_tool_node(node: &SessionTreeNode) -> bool {
    match node.kind {
        SessionTreeNodeKind::ToolResult | SessionTreeNodeKind::MicroCompact => true,
        SessionTreeNodeKind::Assistant => node.has_tool_calls,
        _ => false,
    }
}

/// 计算每个节点基于「真实分支分叉次数」的紧凑树层级（根为 0；分叉点子节点深度 +1）。
fn compute_branch_depths(
    nodes: &[SessionTreeNode],
    id_to_idx: &HashMap<&str, usize>,
) -> Vec<usize> {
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
fn summarize_tool_group(nodes: &[SessionTreeNode], indices: &[usize]) -> String {
    let mut names: Vec<String> = Vec::new();
    for &idx in indices {
        let Some(n) = nodes.get(idx) else {
            continue;
        };
        let raw = n.summary.trim();
        let extracted = if let Some(rest) = raw
            .strip_prefix("调用工具:")
            .or_else(|| raw.strip_prefix("调用工具："))
        {
            rest.split([',', '，'])
                .next()
                .map(str::trim)
                .unwrap_or("")
        } else if n.kind == SessionTreeNodeKind::ToolResult {
            raw.split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        } else {
            ""
        };
        if !extracted.is_empty() && !names.iter().any(|x| x == extracted) {
            names.push(extracted.to_owned());
        }
        if names.len() >= 3 {
            break;
        }
    }
    if names.is_empty() {
        format!("{} 个工具节点", indices.len())
    } else if indices.len() > names.len() {
        format!("{} 等 {} 项", names.join("、"), indices.len())
    } else {
        format!("{} · {} 项", names.join("、"), indices.len())
    }
}
