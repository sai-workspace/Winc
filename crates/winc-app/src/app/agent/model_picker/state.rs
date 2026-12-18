//! 【Winc Agent】【模型选择器核心状态与查询】承载 Magpie 风格双列模型列表的状态数据结构、
//! 初始化装配、计数统计、自动折叠以及右侧分组/排序展示行构建（变更操作见 `state_ops`）。

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use cpui_render::Rect;

use super::catalog::{ModelGroup, build_groups, order_join};
use super::prefs::ModelPickerPrefs;
use super::{
    BulkArmKind, ContextLimitEditorState, ModelEntry, ModelGroupBy, ModelPickerFocus,
    ModelPickerTab,
};
use crate::app::agent::sessions::AgentRouteTab;
use crate::field::TextField;

/// 底栏「全部隐藏 / 全部显示」首次点击后的二次确认有效时长（对齐 Magpie 4000ms）。
const BULK_ARM_TIMEOUT: Duration = Duration::from_secs(4);
/// 单组模型数超过该阈值且不含当前生效模型时，首次展开「全部」自动折叠（对齐 Magpie `> 8`）。
const AUTO_FOLD_THRESHOLD: usize = 8;

/// 【模型选择器】【右侧列表展示行】统一描述分组标题行与模型候选行。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DisplayRow {
    /// 可折叠分组标题行。
    GroupHeader {
        group_idx: usize,
        folded: bool,
        shown_count: usize,
        total_count: usize,
        all_free_shown: bool,
        has_free: bool,
    },
    /// 单个模型候选行（`row_pos` 仅对模型行连续递增，供键盘 `selected` 与点击命中对齐）。
    Model {
        item_idx: usize,
        group_idx: usize,
        row_pos: usize,
    },
}

/// 【模型选择器】【排序视图拖拽态】记录当前正在拖动的排序行信息。
#[derive(Debug, Clone)]
pub(crate) struct OrderDragState {
    /// 正在拖动的模型完整 ID。
    pub(crate) model_id: String,
    /// 当前逻辑行号（位于 `ordered_shown_indices()` 中）。
    pub(crate) current_pos: usize,
    /// 最新指针纵向逻辑坐标。
    pub(crate) current_y: f32,
    /// 是否已发生实际位移（区分单纯点击选中与拖拽排序）。
    pub(crate) moved: bool,
}

/// 【Winc Agent】【模型选择器状态】独立承载 `/model` 浮层的全部运行时状态。
pub(crate) struct ModelPickerState {
    /// 当前活跃后端规范标识（如 `"builtin"`、`"codex"`、`"claude"`）。
    pub(crate) backend_id: String,
    /// 标题栏展示的后端/路由名称（如 `"本地供应商"`、`"Codex"`、`"Claude Code"`）。
    pub(crate) backend_label: String,
    /// 全量模型列表（存在自定义排序时按拼合后的顺序存放）。
    pub(crate) items: Vec<ModelEntry>,
    /// 后端原始下发顺序的模型 ID 快照（供「默认排序」还原）。
    pub(super) default_order_ids: Vec<String>,
    /// 本地供应商 ID（小写）到接口地址的映射，供左侧与列表图标精确识别厂商徽标。
    pub(crate) provider_base_urls: HashMap<String, String>,
    /// 运行时后端路由标签列表（本地供应商 + 外部 ACP 后端）。
    pub(crate) route_tabs: Vec<AgentRouteTab>,
    /// 当前分组维度（按供应商 / 按厂商）。
    pub(crate) group_by: ModelGroupBy,
    /// 当前视图标签（全部 / 已显示 / 排序）。
    pub(crate) tab: ModelPickerTab,
    /// 左侧栏当前选中的分组键（`None` 表示「全部供应商 / 全部厂商」）。
    pub(crate) picked_group: Option<String>,
    /// 按当前 `group_by` 与排序状态构建的分组缓存。
    pub(crate) groups: Vec<ModelGroup>,
    /// 手动或自动折叠的分组键集合。
    pub(crate) shut_groups: HashSet<String>,
    /// 已执行过首次自动折叠的分组维度集合（每种维度仅自动折叠一次）。
    auto_folded_modes: HashSet<ModelGroupBy>,
    /// 当前隐藏的非活跃模型完整 ID 集合。
    pub(crate) hidden_ids: HashSet<String>,
    /// 「已显示」标签内本次刚取消勾选的暂留模型 ID（切换标签前留在原地防跳动）。
    pub(crate) held_ids: HashSet<String>,
    /// 是否开启「只显示我勾选的模型」（白名单模式）。
    pub(crate) only_picked: bool,
    /// 当前是否已应用自定义显示顺序。
    pub(crate) has_custom_order: bool,
    /// 底栏批量隐藏/显示的二次确认武装状态。
    pub(crate) armed_bulk: Option<(BulkArmKind, Instant)>,
    /// 排序视图中的鼠标实时拖拽状态。
    pub(crate) order_drag: Option<OrderDragState>,
    /// 顶部搜索输入框。
    pub(crate) filter: TextField,
    /// 上一次同步过的搜索文本，用于感知编辑并重置列表滚动。
    pub(crate) last_filter: String,
    /// 键盘输入焦点归属。
    pub(crate) focus: ModelPickerFocus,
    /// 当前键盘高亮的模型行下标（不含分组标题）。
    pub(crate) selected: usize,
    /// 右侧列表纵向滚动偏移。
    pub(crate) scroll: f32,
    /// 右侧列表最大可滚偏移。
    pub(crate) max_scroll: f32,
    /// 是否需要在下一帧将 `selected` 滚入可见区。
    pub(crate) reveal_selected: bool,
    /// 右侧列表视口矩形（供排序拖拽将纵坐标换算为目标行）。
    pub(crate) list_area: Rect,
    /// 左侧分组导航栏纵向滚动偏移。
    pub(crate) rail_scroll: f32,
    /// 左侧分组导航栏最大可滚偏移。
    pub(crate) rail_max: f32,
    /// 左侧分组导航栏区域矩形（供滚轮按鼠标位置独立分流）。
    pub(crate) rail_area: Rect,
    /// 底部内置内核上下文上限折叠面板子状态。
    pub(crate) context: ContextLimitEditorState,
}

impl ModelPickerState {
    /// 使用默认偏好构造模型选择器状态（供离线单元测试使用）。
    ///
    /// 参数:
    /// - `items`: 模型候选清单
    /// - `route_tabs`: 运行时路由标签列表
    ///
    /// 返回:
    /// - 初始化完成的 [`ModelPickerState`]
    #[cfg(test)]
    pub(crate) fn new(items: Vec<ModelEntry>, route_tabs: Vec<AgentRouteTab>) -> Self {
        Self::with_context(
            "builtin".into(),
            "本地供应商".into(),
            items,
            route_tabs,
            &ModelPickerPrefs::default(),
            HashMap::new(),
        )
    }

    /// 结合持久化偏好与供应商地址元数据构造完整的 Magpie 风格模型选择器状态。
    ///
    /// 参数:
    /// - `backend_id`: 当前规范后端标识
    /// - `backend_label`: 标题栏展示路由名称
    /// - `items`: 后端下发的模型候选清单
    /// - `route_tabs`: 运行时路由标签列表
    /// - `prefs`: 已加载的全局与分后端偏好
    /// - `provider_base_urls`: 本地供应商 ID 到基础 URL 映射
    ///
    /// 返回:
    /// - 完成分组、显隐与排序初始化的 [`ModelPickerState`]
    pub(crate) fn with_context(
        backend_id: String,
        backend_label: String,
        mut items: Vec<ModelEntry>,
        route_tabs: Vec<AgentRouteTab>,
        prefs: &ModelPickerPrefs,
        provider_base_urls: HashMap<String, String>,
    ) -> Self {
        let default_order_ids: Vec<String> = items.iter().map(|m| m.id.clone()).collect();
        let backend_prefs = prefs.backend_prefs(&backend_id);

        // 1. 解析当前生效的隐藏模型集合（当前使用模型始终不可隐藏）
        let mut hidden_ids = HashSet::new();
        for m in &items {
            if backend_prefs.is_hidden(&m.id, m.active) {
                hidden_ids.insert(m.id.clone());
            }
        }

        // 2. 若已保存自定义顺序，按 custom_order + orderJoin 重排 items
        let has_custom_order = !backend_prefs.custom_order.is_empty();
        if has_custom_order {
            apply_saved_order(&mut items, &backend_prefs.custom_order, &hidden_ids);
        }

        // 3. 若用户已隐藏部分模型或开启白名单，默认进入「已显示」聚焦常用模型，否则进入「全部」
        let initial_tab = if !hidden_ids.is_empty() || backend_prefs.only_picked {
            ModelPickerTab::Shown
        } else {
            ModelPickerTab::All
        };

        let mut picker = Self {
            backend_id,
            backend_label,
            items,
            default_order_ids,
            provider_base_urls,
            route_tabs,
            group_by: prefs.group_by(),
            tab: initial_tab,
            picked_group: None,
            groups: Vec::new(),
            shut_groups: HashSet::new(),
            auto_folded_modes: HashSet::new(),
            hidden_ids,
            held_ids: HashSet::new(),
            only_picked: backend_prefs.only_picked,
            has_custom_order,
            armed_bulk: None,
            order_drag: None,
            filter: TextField::default(),
            last_filter: String::new(),
            focus: ModelPickerFocus::Search,
            selected: 0,
            scroll: 0.0,
            max_scroll: 0.0,
            reveal_selected: true,
            list_area: Rect::default(),
            rail_scroll: 0.0,
            rail_max: 0.0,
            rail_area: Rect::default(),
            context: ContextLimitEditorState::default(),
        };
        picker.rebuild_groups();
        picker.apply_auto_fold();
        picker.selected = picker.active_model_row_position();
        picker
    }

    /// 判断模型是否处于隐藏状态（当前生效模型始终返回 `false`）。
    ///
    /// 参数:
    /// - `item`: 模型条目引用
    ///
    /// 返回:
    /// - `true` 表示模型被隐藏
    pub(crate) fn is_hidden(&self, item: &ModelEntry) -> bool {
        !item.active && self.hidden_ids.contains(&item.id)
    }

    /// 返回当前卡片宽度下是否应展示左侧分组导航栏（排序模式下自动隐藏）。
    ///
    /// 参数:
    /// - `card_w`: 浮卡逻辑宽度
    ///
    /// 返回:
    /// - `true` 表示启用双列分栏布局
    pub(crate) fn shows_rail(&self, card_w: f32) -> bool {
        self.tab != ModelPickerTab::Order
            && card_w >= 460.0
            && (self.groups.len() >= 2 || self.route_tabs.len() > 1)
    }

    /// 判断当前是否处于「排序」视图。
    ///
    /// 返回:
    /// - 处于 [`ModelPickerTab::Order`] 时返回 `true`
    pub(crate) fn is_ordering(&self) -> bool {
        self.tab == ModelPickerTab::Order
    }

    /// 返回按当前分组方式构建的全量分组切片。
    ///
    /// 返回:
    /// - [`ModelGroup`] 切片
    pub(crate) fn groups(&self) -> &[ModelGroup] {
        &self.groups
    }

    /// 按供应商 ID 查询已缓存的接口 Base URL，供厂商图标推导使用。
    ///
    /// 参数:
    /// - `provider_id`: 供应商 ID
    ///
    /// 返回:
    /// - 匹配到的基础地址切片，未命中返回空串
    pub(crate) fn provider_base_url(&self, provider_id: &str) -> &str {
        self.provider_base_urls
            .get(&provider_id.to_ascii_lowercase())
            .map_or("", String::as_str)
    }

    /// 统计单个分组的显示数、总数、非活跃全显状态与是否存在可切换项。
    ///
    /// 参数:
    /// - `group_idx`: `self.groups` 中的分组下标
    ///
    /// 返回:
    /// - `(shown_count, total_count, all_free_shown, has_free)`
    pub(crate) fn group_counts(&self, group_idx: usize) -> (usize, usize, bool, bool) {
        let Some(g) = self.groups.get(group_idx) else {
            return (0, 0, true, false);
        };
        self.slice_counts(&g.model_indices)
    }

    /// 统计全部模型的显示数、总数、非活跃全显状态与是否存在可切换项。
    ///
    /// 返回:
    /// - `(shown_count, total_count, all_free_shown, has_free)`
    pub(crate) fn total_counts(&self) -> (usize, usize, bool, bool) {
        let mut shown = 0usize;
        let mut free = 0usize;
        let mut free_shown = 0usize;
        for m in &self.items {
            let is_shown = !self.is_hidden(m);
            if is_shown {
                shown += 1;
            }
            if !m.active {
                free += 1;
                if is_shown {
                    free_shown += 1;
                }
            }
        }
        (shown, self.items.len(), free > 0 && free_shown == free, free > 0)
    }

    /// 统计隐藏模型数与可隐藏（非活跃且当前已显示）模型数，供底栏按钮禁用态与确认文案使用。
    ///
    /// 返回:
    /// - `(hidden_count, hideable_count)`
    pub(crate) fn bulk_counts(&self) -> (usize, usize) {
        let hidden = self.items.iter().filter(|m| self.is_hidden(m)).count();
        let hideable = self
            .items
            .iter()
            .filter(|m| !m.active && !self.is_hidden(m))
            .count();
        (hidden, hideable)
    }

    /// 返回尚未超时的底栏二次确认武装状态。
    ///
    /// 返回:
    /// - 仍在 4 秒有效期内的 [`BulkArmKind`]，过期则返回 `None`
    pub(crate) fn armed_bulk_active(&self) -> Option<BulkArmKind> {
        self.armed_bulk
            .and_then(|(kind, at)| (at.elapsed() < BULK_ARM_TIMEOUT).then_some(kind))
    }

    /// 清除任何待确认的批量全显/全隐武装状态。
    pub(crate) fn disarm_bulk(&mut self) {
        self.armed_bulk = None;
    }

    /// 构造「全部 / 已显示」视图下右侧列表的有序展示行（分组标题 + 缩进模型行）。
    ///
    /// 返回:
    /// - 有序的 [`DisplayRow`] 列表
    pub(crate) fn display_rows(&self) -> Vec<DisplayRow> {
        let query = self.filter.text().trim();
        let searching = !query.is_empty();
        let only_shown = self.tab == ModelPickerTab::Shown;

        // 1. 有搜索词时预先计算模糊匹配排名，保留每个候选的相关性次序
        let search_rank: Option<HashMap<usize, usize>> = if searching {
            let matched = crate::app::agent::model_search::matches(&self.items, query);
            Some(
                matched
                    .into_iter()
                    .enumerate()
                    .map(|(rank, idx)| (idx, rank))
                    .collect(),
            )
        } else {
            None
        };
        let query_lower = query.to_ascii_lowercase();

        let mut rows = Vec::new();
        let mut model_pos = 0usize;

        // 2. 逐分组过滤与组装（搜索时跨全部分组且强制展开；选中单个分组时仅显示该组且不折叠）
        for (g_idx, g) in self.groups.iter().enumerate() {
            if !searching
                && let Some(picked) = self.picked_group.as_deref()
                && g.key != picked
            {
                continue;
            }
            let group_label_matched =
                searching && g.label.to_ascii_lowercase().contains(&query_lower);

            let mut matched_models: Vec<(usize, usize)> = Vec::new();
            for (local_i, &item_idx) in g.model_indices.iter().enumerate() {
                let item = &self.items[item_idx];
                if only_shown && self.is_hidden(item) && !self.held_ids.contains(&item.id) {
                    continue;
                }
                if let Some(ranks) = &search_rank {
                    if let Some(&r) = ranks.get(&item_idx) {
                        matched_models.push((r, item_idx));
                    } else if group_label_matched {
                        matched_models.push((usize::MAX / 2 + local_i, item_idx));
                    }
                } else {
                    matched_models.push((local_i, item_idx));
                }
            }
            if matched_models.is_empty() {
                continue;
            }
            if searching {
                matched_models.sort_by_key(|&(rank, _)| rank);
            }

            let (shown_count, total_count, all_free_shown, has_free) =
                self.slice_counts(&g.model_indices);
            let folded =
                !searching && self.picked_group.is_none() && self.shut_groups.contains(&g.key);

            rows.push(DisplayRow::GroupHeader {
                group_idx: g_idx,
                folded,
                shown_count,
                total_count,
                all_free_shown,
                has_free,
            });
            if !folded {
                for (_, item_idx) in matched_models {
                    rows.push(DisplayRow::Model {
                        item_idx,
                        group_idx: g_idx,
                        row_pos: model_pos,
                    });
                    model_pos += 1;
                }
            }
        }
        rows
    }

    /// 返回当前可见模型行的 `items` 下标列表（供键盘导航、提示查询与测试断言复用）。
    ///
    /// 返回:
    /// - 当前视图下按展示顺序排列的 `self.items` 下标列表
    pub(crate) fn visible_model_indices(&self) -> Vec<usize> {
        if self.is_ordering() {
            return self.ordered_shown_indices();
        }
        self.display_rows()
            .into_iter()
            .filter_map(|row| match row {
                DisplayRow::Model { item_idx, .. } => Some(item_idx),
                DisplayRow::GroupHeader { .. } => None,
            })
            .collect()
    }

    /// 返回「排序」视图下的已显示模型有序下标列表。
    ///
    /// 返回:
    /// - 所有当前未隐藏模型在 `self.items` 中的顺序下标
    pub(crate) fn ordered_shown_indices(&self) -> Vec<usize> {
        if self.has_custom_order {
            return self
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, m)| (!self.is_hidden(m)).then_some(i))
                .collect();
        }
        let mut out = Vec::new();
        for g in &self.groups {
            for &idx in &g.model_indices {
                if !self.is_hidden(&self.items[idx]) {
                    out.push(idx);
                }
            }
        }
        out
    }

    pub(super) fn rebuild_groups(&mut self) {
        self.groups = build_groups(
            &self.items,
            self.group_by,
            self.has_custom_order,
            &self.backend_label,
        );
    }

    /// 首次进入某分组模式时，自动折叠条目超过 8 项且不含当前生效模型的长分组。
    pub(super) fn apply_auto_fold(&mut self) {
        if !self.auto_folded_modes.insert(self.group_by) {
            return;
        }
        if self.groups.len() <= 1 {
            return;
        }
        for g in &self.groups {
            if g.model_indices.len() > AUTO_FOLD_THRESHOLD
                && !g.model_indices.iter().any(|&i| self.items[i].active)
            {
                self.shut_groups.insert(g.key.clone());
            }
        }
    }

    pub(super) fn slice_counts(&self, indices: &[usize]) -> (usize, usize, bool, bool) {
        let mut shown = 0usize;
        let mut free = 0usize;
        let mut free_shown = 0usize;
        for &idx in indices {
            let m = &self.items[idx];
            let is_shown = !self.is_hidden(m);
            if is_shown {
                shown += 1;
            }
            if !m.active {
                free += 1;
                if is_shown {
                    free_shown += 1;
                }
            }
        }
        (shown, indices.len(), free > 0 && free_shown == free, free > 0)
    }

    pub(super) fn active_model_row_position(&self) -> usize {
        self.visible_model_indices()
            .iter()
            .position(|&i| self.items[i].active)
            .unwrap_or(0)
    }
}

/// 将已保存的 `custom_order` 与新增模型及隐藏模型经 `orderJoin` 拼合并重排 `items`。
pub(super) fn apply_saved_order(
    items: &mut Vec<ModelEntry>,
    custom_order: &[String],
    hidden_ids: &HashSet<String>,
) {
    let rank: HashMap<&str, usize> = custom_order
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut shown: Vec<usize> = items
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (m.active || !hidden_ids.contains(&m.id)).then_some(i))
        .collect();
    let hidden: Vec<usize> = items
        .iter()
        .enumerate()
        .filter_map(|(i, m)| (!m.active && hidden_ids.contains(&m.id)).then_some(i))
        .collect();
    shown.sort_by_key(|&i| (rank.get(items[i].id.as_str()).copied().unwrap_or(usize::MAX), i));
    let joined = order_join(&shown, &hidden, items);
    reorder_vec_by_indices(items, &joined);
}

/// 按给定无重复下标排列重排向量。
pub(super) fn reorder_vec_by_indices<T>(items: &mut Vec<T>, order: &[usize]) {
    if order.len() != items.len() {
        return;
    }
    let mut slots: Vec<Option<T>> = items.drain(..).map(Some).collect();
    for &idx in order {
        if let Some(val) = slots.get_mut(idx).and_then(Option::take) {
            items.push(val);
        }
    }
    for rem in slots.into_iter().flatten() {
        items.push(rem);
    }
}
