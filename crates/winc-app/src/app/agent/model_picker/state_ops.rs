//! 【Winc Agent】【模型选择器状态变更与交互操作】承接 `ModelPickerState` 的全部写操作：
//! - 搜索同步、分组/标签/左栏/折叠切换、显隐勾选与批量二段确认；
//! - 排序移位与默认排序复位、偏好导出与后端清单原地刷新；
//! - 键盘焦点/导航（Esc / Tab / Enter / 上下键）与双区独立滚轮控制。

use std::collections::HashMap;
use std::time::Instant;

use super::catalog::order_join;
use super::prefs::BackendModelPrefs;
use super::state::{ModelPickerState, apply_saved_order, reorder_vec_by_indices};
use super::{
    BulkArmKind, ModelEntry, ModelGroupBy, ModelPickerEnterAction, ModelPickerFocus,
    ModelPickerTab,
};
use crate::field::TextField;

impl ModelPickerState {
    /// 同步搜索词变更，重置滚动并重新定位高亮行。
    pub(crate) fn sync_filter(&mut self) {
        if self.last_filter != self.filter.text() {
            self.last_filter = self.filter.text().to_owned();
            self.disarm_bulk();
            self.scroll = 0.0;
            self.selected = if self.last_filter.is_empty() {
                self.active_model_row_position()
            } else {
                0
            };
            self.reveal_selected = true;
        }
    }

    /// 预填查询词并立即同步筛选状态（供 `/model <歧义词>` 命令复用）。
    ///
    /// 参数:
    /// - `query`: 初始搜索查询串
    pub(crate) fn set_query(&mut self, query: &str) {
        self.tab = ModelPickerTab::All;
        self.filter.set_text(query);
        self.filter.set_caret(query.len(), false);
        self.focus = ModelPickerFocus::Search;
        self.sync_filter();
    }

    /// 切换分组维度（按供应商 / 按厂商），保留各自首次自动折叠并复位左侧选中。
    ///
    /// 参数:
    /// - `group_by`: 目标分组维度
    ///
    /// 返回:
    /// - 分组维度发生变化时返回 `true`
    pub(crate) fn set_group_by(&mut self, group_by: ModelGroupBy) -> bool {
        if self.group_by == group_by {
            return false;
        }
        self.disarm_bulk();
        self.group_by = group_by;
        self.picked_group = None;
        self.rebuild_groups();
        self.apply_auto_fold();
        self.scroll = 0.0;
        self.rail_scroll = 0.0;
        self.selected = self.active_model_row_position();
        self.reveal_selected = true;
        true
    }

    /// 切换工具栏主视图标签（全部 / 已显示 / 排序），清空暂留集与拖拽态。
    ///
    /// 参数:
    /// - `tab`: 目标主视图标签
    pub(crate) fn set_tab(&mut self, tab: ModelPickerTab) {
        self.disarm_bulk();
        self.order_drag = None;
        self.held_ids.clear();
        self.tab = tab;
        self.scroll = 0.0;
        self.selected = self.active_model_row_position();
        self.reveal_selected = true;
    }

    /// 在左侧栏选中指定分组（`None` 表示回到「全部供应商 / 全部厂商」），同时清空搜索词。
    ///
    /// 参数:
    /// - `group_idx`: 目标分组在 `self.groups` 中的下标；`None` 表示全部
    pub(crate) fn select_rail_group(&mut self, group_idx: Option<usize>) {
        self.disarm_bulk();
        self.picked_group = group_idx
            .and_then(|idx| self.groups.get(idx))
            .map(|g| g.key.clone());
        self.filter.set_text("");
        self.last_filter.clear();
        self.focus = ModelPickerFocus::Search;
        self.scroll = 0.0;
        self.selected = self.active_model_row_position();
        self.reveal_selected = true;
    }

    /// 折叠或展开右侧指定分组标题。
    ///
    /// 参数:
    /// - `group_idx`: `self.groups` 中的分组下标
    pub(crate) fn toggle_group_fold(&mut self, group_idx: usize) {
        self.disarm_bulk();
        let Some(key) = self.groups.get(group_idx).map(|g| g.key.clone()) else {
            return;
        };
        if !self.shut_groups.remove(&key) {
            self.shut_groups.insert(key);
        }
        let visible_len = self.visible_model_indices().len();
        if visible_len == 0 {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(visible_len - 1);
        }
    }

    /// 切换指定模型行的显示/隐藏状态（当前使用模型锁定不可隐藏）。
    ///
    /// 参数:
    /// - `row_pos`: 当前可见模型行位置
    ///
    /// 返回:
    /// - 显隐状态发生变更时返回 `true`
    pub(crate) fn toggle_model_visibility(&mut self, row_pos: usize) -> bool {
        self.disarm_bulk();
        let Some(&item_idx) = self.visible_model_indices().get(row_pos) else {
            return false;
        };
        let Some(item) = self.items.get(item_idx) else {
            return false;
        };
        if item.active {
            return false;
        }
        let id = item.id.clone();
        if self.hidden_ids.remove(&id) {
            self.held_ids.remove(&id);
        } else {
            self.hidden_ids.insert(id.clone());
            if self.tab == ModelPickerTab::Shown {
                self.held_ids.insert(id);
            }
        }
        true
    }

    /// 一键显示或隐藏指定分组内的全部可选（非活跃）模型。
    ///
    /// 参数:
    /// - `group_idx`: `self.groups` 中的分组下标
    ///
    /// 返回:
    /// - 至少有一个模型状态变化时返回 `true`
    pub(crate) fn toggle_group_visibility(&mut self, group_idx: usize) -> bool {
        self.disarm_bulk();
        let Some(indices) = self.groups.get(group_idx).map(|g| g.model_indices.clone()) else {
            return false;
        };
        let (_, _, all_free_shown, has_free) = self.slice_counts(&indices);
        if !has_free {
            return false;
        }
        let hide_target = all_free_shown;
        for idx in indices {
            let item = &self.items[idx];
            if item.active {
                continue;
            }
            if hide_target {
                self.hidden_ids.insert(item.id.clone());
                if self.tab == ModelPickerTab::Shown {
                    self.held_ids.insert(item.id.clone());
                }
            } else {
                self.hidden_ids.remove(&item.id);
                self.held_ids.remove(&item.id);
            }
        }
        true
    }

    /// 执行「全部隐藏 / 全部显示」两步确认（首次点击武装 4 秒，第二次点击生效）。
    ///
    /// 参数:
    /// - `kind`: 批量动作类型
    ///
    /// 返回:
    /// - 二次确认执行并修改了显隐状态时返回 `true`；仅进入武装或无项可改时返回 `false`
    pub(crate) fn arm_or_execute_bulk(&mut self, kind: BulkArmKind) -> bool {
        let (hidden_count, hideable_count) = self.bulk_counts();
        let applicable = match kind {
            BulkArmKind::HideAll => hideable_count > 0,
            BulkArmKind::ShowAll => hidden_count > 0,
        };
        if !applicable {
            self.disarm_bulk();
            return false;
        }
        if self.armed_bulk_active() == Some(kind) {
            self.disarm_bulk();
            match kind {
                BulkArmKind::HideAll => {
                    for m in &self.items {
                        if !m.active {
                            self.hidden_ids.insert(m.id.clone());
                            if self.tab == ModelPickerTab::Shown {
                                self.held_ids.insert(m.id.clone());
                            }
                        }
                    }
                }
                BulkArmKind::ShowAll => {
                    self.hidden_ids.clear();
                    self.held_ids.clear();
                }
            }
            return true;
        }
        self.armed_bulk = Some((kind, Instant::now()));
        false
    }

    /// 切换「只显示我勾选的模型」白名单开关（不改变当前可见集合，仅改变新增模型策略）。
    pub(crate) fn toggle_only_picked(&mut self) {
        self.disarm_bulk();
        self.only_picked = !self.only_picked;
    }

    /// 在「排序」视图中将第 `from_pos` 条已显示模型移动至 `to_pos`，并用 `orderJoin` 拼合隐藏项。
    ///
    /// 参数:
    /// - `from_pos`: 原始位置
    /// - `to_pos`: 目标位置
    ///
    /// 返回:
    /// - 顺序实际发生变化时返回 `true`
    pub(crate) fn move_order_item(&mut self, from_pos: usize, to_pos: usize) -> bool {
        let mut shown = self.ordered_shown_indices();
        if shown.is_empty() || from_pos >= shown.len() {
            return false;
        }
        let clamped_to = to_pos.min(shown.len() - 1);
        if from_pos == clamped_to {
            return false;
        }
        let moved = shown.remove(from_pos);
        shown.insert(clamped_to, moved);

        let hidden: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, m)| self.is_hidden(m).then_some(i))
            .collect();
        let joined = order_join(&shown, &hidden, &self.items);
        reorder_vec_by_indices(&mut self.items, &joined);

        self.has_custom_order = true;
        self.rebuild_groups();
        self.selected = clamped_to;
        self.reveal_selected = true;
        if let Some(drag) = &mut self.order_drag {
            drag.current_pos = clamped_to;
            drag.moved = true;
        }
        true
    }

    /// 清除自定义显示顺序，恢复默认智能版本号排序。
    ///
    /// 返回:
    /// - 原本存在自定义排序并成功重置时返回 `true`
    pub(crate) fn reset_custom_order(&mut self) -> bool {
        if !self.has_custom_order {
            return false;
        }
        let pos_map: HashMap<&str, usize> = self
            .default_order_ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        self.items
            .sort_by_key(|m| pos_map.get(m.id.as_str()).copied().unwrap_or(usize::MAX));
        self.has_custom_order = false;
        self.order_drag = None;
        self.rebuild_groups();
        self.selected = self.active_model_row_position();
        self.reveal_selected = true;
        true
    }

    /// 导出当前后端的显隐与排序持久化配置，供写回 `model_picker.json`。
    ///
    /// 返回:
    /// - 同步完成的 [`BackendModelPrefs`]
    pub(crate) fn export_backend_prefs(&self) -> BackendModelPrefs {
        let mut out = BackendModelPrefs {
            hidden: Vec::new(),
            picked: Vec::new(),
            only_picked: self.only_picked,
            custom_order: if self.has_custom_order {
                self.ordered_shown_indices()
                    .into_iter()
                    .map(|i| self.items[i].id.clone())
                    .collect()
            } else {
                Vec::new()
            },
        };
        out.sync_visibility(&self.items, &self.hidden_ids);
        out
    }

    /// 展开或收起底部上下文上限调节面板。
    pub(crate) fn toggle_context_panel(&mut self) {
        self.disarm_bulk();
        self.context.open = !self.context.open;
        if !self.context.open {
            self.context.custom_open = false;
            self.context.error = None;
        }
        self.focus = ModelPickerFocus::Search;
        self.reveal_selected = true;
    }

    /// 展开或收起自定义上下文上限输入框，并在展开时按需预填当前覆盖值。
    ///
    /// 参数:
    /// - `prefill`: 可选预填文本
    pub(crate) fn toggle_context_custom(&mut self, prefill: Option<String>) {
        self.disarm_bulk();
        self.context.custom_open = !self.context.custom_open;
        self.context.error = None;
        if self.context.custom_open {
            self.context.input.set_text(prefill.as_deref().unwrap_or(""));
            self.focus = ModelPickerFocus::ContextInput;
        } else {
            self.focus = ModelPickerFocus::Search;
        }
    }

    /// 将键盘输入焦点切换到搜索框。
    pub(crate) fn focus_search(&mut self) {
        self.focus = ModelPickerFocus::Search;
    }

    /// 展开并聚焦自定义上下文上限输入框。
    pub(crate) fn focus_context_input(&mut self) {
        self.context.open = true;
        self.context.custom_open = true;
        self.context.error = None;
        self.focus = ModelPickerFocus::ContextInput;
    }

    /// 处理 `Escape` 逐级回退：武装确认 -> 自定义输入 -> 搜索词 -> 上下文面板 -> 排序模式 -> 分组筛选；全部清空后返回 `false`。
    ///
    /// 返回:
    /// - `true` 表示事件已消费；`false` 表示允许外部关闭浮层
    pub(crate) fn on_escape(&mut self) -> bool {
        if self.armed_bulk_active().is_some() {
            self.disarm_bulk();
            return true;
        }
        if self.context.custom_open {
            self.context.custom_open = false;
            self.context.error = None;
            self.focus = ModelPickerFocus::Search;
            return true;
        }
        if !self.filter.text().is_empty() {
            self.filter.set_text("");
            self.sync_filter();
            return true;
        }
        if self.context.open {
            self.context.open = false;
            return true;
        }
        if self.tab == ModelPickerTab::Order {
            self.set_tab(ModelPickerTab::All);
            return true;
        }
        if self.picked_group.is_some() {
            self.select_rail_group(None);
            return true;
        }
        false
    }

    /// 处理 `Tab` 在「全部 / 已显示 / 排序」标签间轮换（编辑自定义上下文时不拦截）。
    ///
    /// 返回:
    /// - `true` 表示已处理
    pub(crate) fn on_tab(&mut self) -> bool {
        if self.focus == ModelPickerFocus::ContextInput {
            return false;
        }
        let next = match self.tab {
            ModelPickerTab::All => ModelPickerTab::Shown,
            ModelPickerTab::Shown => ModelPickerTab::Order,
            ModelPickerTab::Order => ModelPickerTab::All,
        };
        self.set_tab(next);
        true
    }

    /// 判定按下 `Enter` 时的目标动作。
    ///
    /// 返回:
    /// - [`ModelPickerEnterAction`]
    pub(crate) fn on_enter(&self) -> ModelPickerEnterAction {
        if self.context.custom_open && self.focus == ModelPickerFocus::ContextInput {
            ModelPickerEnterAction::SubmitCustomContext
        } else {
            ModelPickerEnterAction::CommitSelectedModel
        }
    }

    /// 按上下方向键移动高亮行游标，返回是否需要重绘。
    ///
    /// 参数:
    /// - `delta`: 移动步长（`-1` 向上，`+1` 向下）
    ///
    /// 返回:
    /// - 存在可选行并更新游标时返回 `true`
    pub(crate) fn step(&mut self, delta: isize) -> bool {
        self.sync_filter();
        let count = self.visible_model_indices().len();
        if count > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
            self.reveal_selected = true;
            return true;
        }
        false
    }

    /// 返回当前持有输入焦点的文本框引用（排序模式下隐藏搜索框，仅在编辑上下文时返回输入）。
    ///
    /// 返回:
    /// - 当前活跃文本框可变引用
    pub(crate) fn focused_field_mut(&mut self) -> Option<&mut TextField> {
        match self.focus {
            ModelPickerFocus::ContextInput if self.context.custom_open => {
                Some(&mut self.context.input)
            }
            _ if !self.is_ordering() => Some(&mut self.filter),
            _ => None,
        }
    }

    /// 当前聚焦文本框发生编辑后的联动处理。
    pub(crate) fn on_field_edited(&mut self) {
        match self.focus {
            ModelPickerFocus::ContextInput if self.context.custom_open => {
                self.context.error = None;
            }
            _ => self.sync_filter(),
        }
    }

    /// 检测坐标是否命中浮层内任意可见文本框。
    ///
    /// 参数:
    /// - `x`: 逻辑横坐标
    /// - `y`: 逻辑纵坐标
    ///
    /// 返回:
    /// - 命中可见文本框时返回 `true`
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        (!self.is_ordering() && self.filter.view.area.contains(x, y))
            || (self.context.custom_open && self.context.input.view.area.contains(x, y))
    }

    /// 根据右键坐标切换浮层内焦点文本框。
    ///
    /// 参数:
    /// - `x`: 逻辑横坐标
    /// - `y`: 逻辑纵坐标
    pub(crate) fn focus_field_at(&mut self, x: f32, y: f32) {
        if self.context.custom_open && self.context.input.view.area.contains(x, y) {
            self.focus = ModelPickerFocus::ContextInput;
        } else if !self.is_ordering() && self.filter.view.area.contains(x, y) {
            self.focus = ModelPickerFocus::Search;
        }
    }

    /// 处理滚轮事件：按指针位置分流至左侧分组栏或右侧模型列表，返回滚动偏移是否变化。
    ///
    /// 参数:
    /// - `x`: 指针横坐标
    /// - `y`: 指针纵坐标
    /// - `dy`: 纵向滚轮增量
    /// - `fallback_max`: 右侧列表最大滚动量兜底值
    ///
    /// 返回:
    /// - 任一滚动偏移变化时返回 `true`
    pub(crate) fn scroll_at(&mut self, x: f32, y: f32, dy: f32, fallback_max: f32) -> bool {
        if !self.is_ordering() && self.rail_area.contains(x, y) && self.rail_max > 0.0 {
            let next = (self.rail_scroll - dy).clamp(0.0, self.rail_max);
            if (next - self.rail_scroll).abs() > 0.01 {
                self.rail_scroll = next;
                return true;
            }
            return false;
        }
        let max = self.max_scroll.max(fallback_max);
        if max > 0.0 {
            let next = (self.scroll - dy).clamp(0.0, max);
            if (next - self.scroll).abs() > 0.01 {
                self.scroll = next;
                self.reveal_selected = false;
                return true;
            }
        }
        false
    }

    /// 响应滚动条拖拽更新列表偏移。
    ///
    /// 参数:
    /// - `target_px`: 目标滚动偏移（逻辑像素）
    pub(crate) fn set_scroll_from_scrollbar(&mut self, target_px: f32) {
        self.scroll = target_px;
        self.reveal_selected = false;
    }

    /// 获取待提交切换的模型完整 ID（优先使用点击行号，否则取当前键盘选中行）。
    ///
    /// 参数:
    /// - `row_pos`: 可选显式点击行位置
    ///
    /// 返回:
    /// - 匹配到的完整模型 ID
    pub(crate) fn selected_model_id(&mut self, row_pos: Option<usize>) -> Option<String> {
        self.sync_filter();
        let target = row_pos.unwrap_or(self.selected);
        self.visible_model_indices()
            .get(target)
            .and_then(|&orig_idx| self.items.get(orig_idx))
            .map(|entry| entry.id.clone())
    }

    /// 确保给定模型在显隐集合中为可见状态（用于用户主动切换至一个曾被隐藏的模型）。
    ///
    /// 参数:
    /// - `model_id`: 即将切换激活的完整模型 ID
    pub(crate) fn ensure_visible(&mut self, model_id: &str) {
        self.hidden_ids.remove(model_id);
        self.held_ids.remove(model_id);
    }

    /// 用后端最新下发的模型清单原地刷新列表，保留既有显隐偏好、自定义顺序与高亮定位。
    ///
    /// 参数:
    /// - `items`: 后端最新下发的模型条目列表
    /// - `backend_prefs`: 当前后端已保存的模型偏好
    pub(crate) fn refresh_models(
        &mut self,
        mut items: Vec<ModelEntry>,
        backend_prefs: &BackendModelPrefs,
    ) {
        self.sync_filter();
        let old_id = self
            .visible_model_indices()
            .get(self.selected)
            .and_then(|&i| self.items.get(i))
            .map(|e| e.id.clone());

        self.default_order_ids = items.iter().map(|m| m.id.clone()).collect();
        self.only_picked = backend_prefs.only_picked;
        self.hidden_ids.clear();
        for m in &items {
            if backend_prefs.is_hidden(&m.id, m.active) {
                self.hidden_ids.insert(m.id.clone());
            }
        }
        if !backend_prefs.custom_order.is_empty() {
            apply_saved_order(&mut items, &backend_prefs.custom_order, &self.hidden_ids);
            self.has_custom_order = true;
        }
        self.items = items;
        self.rebuild_groups();

        if let Some(picked) = self.picked_group.as_deref()
            && !self.groups.iter().any(|g| g.key == picked)
        {
            self.picked_group = None;
        }

        let visible = self.visible_model_indices();
        let next = visible
            .iter()
            .position(|&i| Some(&self.items[i].id) == old_id.as_ref())
            .or_else(|| visible.iter().position(|&i| self.items[i].active))
            .unwrap_or(0);
        self.reveal_selected |= next != self.selected;
        self.selected = next;
    }
}

#[cfg(test)]
mod tests {
    use cpui_render::Rect;

    use super::*;
    use crate::app::agent::model_picker::{extract_context_short, infer_maker};

    fn entry(id: &str, provider: Option<&str>, label: &str, active: bool) -> ModelEntry {
        let model_name = provider
            .and_then(|p| id.strip_prefix(p).and_then(|s| s.strip_prefix('/')))
            .unwrap_or(id)
            .to_owned();
        let (maker_key, maker_label) = infer_maker(id, label);
        ModelEntry {
            id: id.into(),
            provider: provider.map(ToOwned::to_owned),
            model_name,
            label: label.into(),
            detail: "1m ctx".into(),
            active,
            maker_key,
            maker_label,
            context_short: extract_context_short("1m ctx"),
        }
    }

    #[test]
    fn grouping_visibility_held_and_bulk_two_step_confirmation() {
        let items = vec![
            entry("wb/deepseek-v4.1-flash", Some("wb"), "DeepSeek V4.1 Flash", true),
            entry("wb/hy4", Some("wb"), "Hy4", false),
            entry("rsia/gpt-5.2", Some("rsia"), "GPT-5.2", false),
            entry("rsia/claude-sonnet-4-5", Some("rsia"), "Claude Sonnet 4.5", false),
        ];
        let mut picker = ModelPickerState::new(items, vec![]);
        assert_eq!(picker.groups().len(), 2);
        assert_eq!(picker.total_counts(), (4, 4, true, true));

        picker.set_tab(ModelPickerTab::Shown);
        assert!(picker.toggle_model_visibility(1));
        assert_eq!(picker.total_counts().0, 3);
        assert_eq!(picker.visible_model_indices().len(), 4);

        picker.set_tab(ModelPickerTab::All);
        picker.set_tab(ModelPickerTab::Shown);
        assert_eq!(picker.visible_model_indices().len(), 3);

        assert!(!picker.toggle_model_visibility(0));

        assert!(!picker.arm_or_execute_bulk(BulkArmKind::HideAll));
        assert_eq!(picker.armed_bulk_active(), Some(BulkArmKind::HideAll));
        assert!(picker.arm_or_execute_bulk(BulkArmKind::HideAll));
        assert_eq!(picker.total_counts().0, 1);

        assert!(picker.set_group_by(ModelGroupBy::Maker));
        let maker_labels: Vec<&str> = picker.groups().iter().map(|g| g.label.as_str()).collect();
        assert_eq!(maker_labels, ["Anthropic", "OpenAI", "DeepSeek", "其他"]);
    }

    #[test]
    fn order_move_and_reset_restore_default_order() {
        let items = vec![
            entry("a/gpt-4.1", Some("a"), "GPT-4.1", true),
            entry("a/gpt-5.2", Some("a"), "GPT-5.2", false),
            entry("b/claude-sonnet-4-5", Some("b"), "Claude Sonnet 4.5", false),
        ];
        let mut picker = ModelPickerState::new(items, vec![]);
        picker.set_tab(ModelPickerTab::Order);
        let before: Vec<String> = picker
            .ordered_shown_indices()
            .into_iter()
            .map(|i| picker.items[i].id.clone())
            .collect();
        assert_eq!(before, ["a/gpt-5.2", "a/gpt-4.1", "b/claude-sonnet-4-5"]);

        assert!(picker.move_order_item(2, 0));
        assert!(picker.has_custom_order);
        let after: Vec<String> = picker
            .ordered_shown_indices()
            .into_iter()
            .map(|i| picker.items[i].id.clone())
            .collect();
        assert_eq!(after, ["b/claude-sonnet-4-5", "a/gpt-5.2", "a/gpt-4.1"]);

        assert!(picker.reset_custom_order());
        assert!(!picker.has_custom_order);
        let restored: Vec<String> = picker
            .ordered_shown_indices()
            .into_iter()
            .map(|i| picker.items[i].id.clone())
            .collect();
        assert_eq!(restored, ["a/gpt-5.2", "a/gpt-4.1", "b/claude-sonnet-4-5"]);
    }

    #[test]
    fn scroll_routes_independently_between_rail_and_list() {
        let mut picker = ModelPickerState::new(vec![], vec![]);
        picker.rail_area = Rect::new(0.0, 0.0, 180.0, 220.0);
        picker.rail_max = 120.0;
        picker.max_scroll = 260.0;

        assert!(picker.scroll_at(20.0, 40.0, -30.0, 0.0));
        assert_eq!(picker.rail_scroll, 30.0);
        assert_eq!(picker.scroll, 0.0);

        assert!(picker.scroll_at(240.0, 40.0, -50.0, 0.0));
        assert_eq!(picker.rail_scroll, 30.0);
        assert_eq!(picker.scroll, 50.0);
        assert!(!picker.reveal_selected);
    }
}
