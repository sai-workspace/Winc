//! 【Winc Agent】【模型选择器交互动作】承接 `App` 侧打开浮层、切换模型、持久化显隐/排序偏好、
//! 排序视图鼠标拖拽与 `Alt+↑/↓` 键盘移位、以及全部模型浮层控件点击分派。

use std::collections::HashMap;

use super::{BulkArmKind, ModelPickerHit, ModelPickerState, OrderDragState};
use crate::app::agent::modals::AgentModal;
use crate::app::agent::model_context::find_context_limit_option;
use crate::app::agent::{AgentHit, App, Focus};
use crate::app::Drag;

/// 排序视图每行逻辑高度（需与视图层 `ORDER_ROW_H` 保持一致）。
pub(crate) const MODEL_ORDER_ROW_H: f32 = 32.0;

impl App {
    /// 【Winc Agent】【模型选择器】打开独立的 Magpie 风格 `/model` 模型选择与管理浮层。
    pub(crate) fn open_agent_model_picker(&mut self) {
        self.ensure_agent_started();
        let backend_id = self.active_agent_backend_id();
        let is_builtin = backend_id == "builtin";
        let backend_label = if is_builtin {
            "本地供应商".to_owned()
        } else {
            winc_agent::backend_display_badge(&backend_id)
        };

        // 1. 提取当前后端下发的模型选项清单，并补充本地供应商 Base URL 以增强图标识别
        let items = self
            .agent
            .config_options
            .iter()
            .find(|c| c.id == "model" || c.category == "model")
            .map(|c| crate::app::agent::model_search::model_entries(c, is_builtin))
            .unwrap_or_default();
        let provider_base_urls = if is_builtin && !cfg!(test) {
            let path = self.agent_models_path();
            winc_agent::provider_store::load_local_providers_snapshot(path.as_deref())
                .providers
                .into_iter()
                .map(|p| (p.id.to_ascii_lowercase(), p.base_url))
                .collect()
        } else {
            HashMap::new()
        };
        let route_tabs = self.agent_route_tabs();

        // 2. 结合持久化模型列表偏好构造状态机并切入模态焦点
        let picker = ModelPickerState::with_context(
            backend_id,
            backend_label,
            items,
            route_tabs,
            &self.agent.model_picker_prefs,
            provider_base_urls,
        );
        self.agent.modal = Some(AgentModal::ModelPicker(picker));
        self.focus = Focus::Agent(crate::app::agent::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 【Winc Agent】【模型选择器】确认并切换至指定行模型；若该模型曾被隐藏则同步恢复为可见。
    ///
    /// 参数:
    /// - `row_pos`: 显式点击的模型行号；`None` 表示提交当前键盘高亮行
    pub(crate) fn commit_agent_model_selection(&mut self, row_pos: Option<usize>) {
        let Some(AgentModal::ModelPicker(mut picker)) = self.agent.modal.take() else {
            return;
        };
        let Some(model_id) = picker.selected_model_id(row_pos) else {
            self.agent.modal = Some(AgentModal::ModelPicker(picker));
            self.request_redraw();
            return;
        };

        // 1. 若用户从「全部」视图直接选择了曾被隐藏的模型，自动解除隐藏并落盘偏好
        if picker.hidden_ids.contains(&model_id) {
            picker.ensure_visible(&model_id);
            let backend_id = picker.backend_id.clone();
            let exported = picker.export_backend_prefs();
            self.agent
                .model_picker_prefs
                .set_backend_prefs(&backend_id, exported);
            self.agent.model_picker_prefs.save();
        }

        // 2. 向后端下发模型切换指令并归还输入焦点
        self.apply_model_value(&model_id);
        self.focus = Focus::Agent(crate::app::agent::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 【Winc Agent】【模型选择器】将当前打开浮层的分组、显隐与排序状态同步持久化至 `model_picker.json`。
    pub(crate) fn persist_open_model_picker_prefs(&mut self) {
        let snapshot = match &self.agent.modal {
            Some(AgentModal::ModelPicker(p)) => {
                Some((p.backend_id.clone(), p.group_by, p.export_backend_prefs()))
            }
            _ => None,
        };
        let Some((backend_id, group_by, backend_prefs)) = snapshot else {
            return;
        };
        self.agent.model_picker_prefs.set_group_by(group_by);
        self.agent
            .model_picker_prefs
            .set_backend_prefs(&backend_id, backend_prefs);
        self.agent.model_picker_prefs.save();
    }

    /// 【Winc Agent】【模型选择器】响应排序视图内 `Alt+↑/↓` 键盘快捷键上下移位。
    ///
    /// 参数:
    /// - `delta`: 移位方向（`-1` 上移，`+1` 下移）
    ///
    /// 返回:
    /// - 处于排序视图并消费该快捷键时返回 `true`
    pub(in crate::app) fn move_agent_model_order_selected(&mut self, delta: isize) -> bool {
        let (active_ordering, moved) = match &mut self.agent.modal {
            Some(AgentModal::ModelPicker(p)) if p.is_ordering() => {
                let len = p.ordered_shown_indices().len();
                if len <= 1 || p.selected >= len {
                    return true;
                }
                let target = (p.selected as isize + delta).clamp(0, (len - 1) as isize) as usize;
                (true, p.move_order_item(p.selected, target))
            }
            _ => return false,
        };
        if moved {
            self.persist_open_model_picker_prefs();
        }
        if active_ordering {
            self.request_redraw();
        }
        active_ordering
    }

    /// 【Winc Agent】【模型选择器】在排序视图拖拽行期间随鼠标纵坐标实时换位。
    ///
    /// 参数:
    /// - `y`: 当前鼠标逻辑纵坐标
    pub(in crate::app) fn drag_agent_model_order(&mut self, y: f32) {
        let moved = match &mut self.agent.modal {
            Some(AgentModal::ModelPicker(p)) if p.is_ordering() => {
                let list_area = p.list_area;
                let scroll = p.scroll;
                let shown_len = p.ordered_shown_indices().len();
                if shown_len <= 1 {
                    return;
                }
                let Some(from_pos) = p.order_drag.as_mut().map(|drag| {
                    drag.current_y = y;
                    drag.current_pos
                }) else {
                    return;
                };
                let rel_y = (y - list_area.y - 4.0 + scroll).max(0.0);
                let target_pos = ((rel_y / MODEL_ORDER_ROW_H).floor() as usize).min(shown_len - 1);
                if target_pos != from_pos {
                    p.move_order_item(from_pos, target_pos)
                } else {
                    false
                }
            }
            _ => return,
        };
        if moved {
            self.persist_open_model_picker_prefs();
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【模型选择器】松开左键结束排序视图的鼠标拖拽并清理拖拽视觉态。
    pub(in crate::app) fn finish_agent_model_order_drag(&mut self) {
        if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
            p.order_drag = None;
            self.request_redraw();
        }
    }

    /// 【Winc Agent】【模型选择器】统一分派模型浮层内全部控件点击动作。
    ///
    /// 参数:
    /// - `hit`: 命中的 [`AgentHit`]
    /// - `x`: 点击逻辑横坐标
    /// - `y`: 点击逻辑纵坐标
    pub(in crate::app) fn handle_agent_model_picker_hit(&mut self, hit: AgentHit, x: f32, y: f32) {
        match hit {
            AgentHit::ModelPicker(mp_hit) => self.handle_magpie_model_picker_hit(mp_hit, y),
            AgentHit::PickerBackendTab(idx) => {
                let target = match &self.agent.modal {
                    Some(AgentModal::ModelPicker(p)) => p
                        .route_tabs
                        .get(idx)
                        .map(|tab| (tab.spec_id.clone(), tab.active)),
                    _ => None,
                };
                if let Some((spec, active)) = target
                    && !active
                {
                    let _ = self.close_agent_modal();
                    self.switch_agent_backend(&spec);
                }
            }
            AgentHit::PickerAddProvider => {
                let _ = self.close_agent_modal();
                self.open_agent_route_hub();
            }
            AgentHit::PickerSearchField => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.focus_search();
                }
                self.focus = Focus::Agent(crate::app::agent::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::PickerContextToggle => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.toggle_context_panel();
                }
                self.request_redraw();
            }
            AgentHit::PickerEffortOption(idx) => {
                let chosen = self
                    .agent
                    .config_options
                    .iter()
                    .find(|c| c.id == "thought_level" || c.category == "thought_level")
                    .and_then(|opt| {
                        opt.options
                            .get(idx)
                            .map(|c| (opt.id.clone(), c.value.clone()))
                    });
                if let Some((cid, val)) = chosen {
                    self.apply_agent_config_option(&cid, &val);
                    self.request_redraw();
                }
            }
            AgentHit::PickerContextOption(opt_idx) => {
                let chosen =
                    find_context_limit_option(&self.agent.config_options).and_then(|opt| {
                        opt.options
                            .get(opt_idx)
                            .map(|c| (opt.id.clone(), c.value.clone()))
                    });
                if let Some((cid, val)) = chosen {
                    self.apply_agent_context_limit_value(&cid, &val);
                }
            }
            AgentHit::PickerContextCustomToggle => {
                let prefill = self.agent_model_context_limit_view().and_then(|v| {
                    v.active_custom_label.or_else(|| {
                        v.is_overridden.then(|| {
                            winc_agent::kernel::context_budget::format_context_tokens(
                                v.effective_tokens,
                            )
                        })
                    })
                });
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.toggle_context_custom(prefill);
                }
                self.focus = Focus::Agent(crate::app::agent::AgentFocus::Modal);
                self.reset_blink();
                self.request_redraw();
            }
            AgentHit::PickerContextInput => {
                if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
                    p.focus_context_input();
                }
                self.focus = Focus::Agent(crate::app::agent::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            AgentHit::PickerContextApply => {
                self.submit_agent_model_custom_context();
            }
            _ => {}
        }
    }

    /// 处理 Magpie 风格模型列表专属控件点击与拖拽启动。
    fn handle_magpie_model_picker_hit(&mut self, hit: ModelPickerHit, y: f32) {
        let mut need_save = false;
        let mut start_drag = false;

        if let Some(AgentModal::ModelPicker(p)) = &mut self.agent.modal {
            match hit {
                ModelPickerHit::GroupBy(mode) => {
                    need_save = p.set_group_by(mode);
                }
                ModelPickerHit::Tab(tab) => {
                    p.set_tab(tab);
                }
                ModelPickerHit::RailAll => {
                    p.select_rail_group(None);
                }
                ModelPickerHit::RailAllCheck => {
                    let (_, _, all_free_shown, _) = p.total_counts();
                    let kind = if all_free_shown {
                        BulkArmKind::HideAll
                    } else {
                        BulkArmKind::ShowAll
                    };
                    need_save = p.arm_or_execute_bulk(kind);
                }
                ModelPickerHit::RailGroup(idx) => {
                    p.select_rail_group(Some(idx));
                }
                ModelPickerHit::RailGroupCheck(idx) | ModelPickerHit::GroupToggleAll(idx) => {
                    need_save = p.toggle_group_visibility(idx);
                }
                ModelPickerHit::GroupFold(idx) => {
                    p.toggle_group_fold(idx);
                }
                ModelPickerHit::ModelCheck(row_pos) => {
                    need_save = p.toggle_model_visibility(row_pos);
                }
                ModelPickerHit::OrderRow(order_pos) => {
                    let shown = p.ordered_shown_indices();
                    if let Some(&item_idx) = shown.get(order_pos) {
                        p.selected = order_pos;
                        p.order_drag = Some(OrderDragState {
                            model_id: p.items[item_idx].id.clone(),
                            current_pos: order_pos,
                            current_y: y,
                            moved: false,
                        });
                        start_drag = true;
                    }
                }
                ModelPickerHit::OrderMoveUp(order_pos) => {
                    if order_pos > 0 {
                        need_save = p.move_order_item(order_pos, order_pos - 1);
                    }
                }
                ModelPickerHit::OrderMoveDown(order_pos) => {
                    need_save = p.move_order_item(order_pos, order_pos + 1);
                }
                ModelPickerHit::ToggleOnlyPicked => {
                    p.toggle_only_picked();
                    need_save = true;
                }
                ModelPickerHit::HideAll => {
                    need_save = p.arm_or_execute_bulk(BulkArmKind::HideAll);
                }
                ModelPickerHit::ShowAll => {
                    need_save = p.arm_or_execute_bulk(BulkArmKind::ShowAll);
                }
                ModelPickerHit::ResetOrder => {
                    need_save = p.reset_custom_order();
                }
            }
        }

        if start_drag {
            self.pointer.drag = Drag::AgentModelOrder;
        }
        if need_save {
            self.persist_open_model_picker_prefs();
        }
        self.focus = Focus::Agent(crate::app::agent::AgentFocus::Modal);
        self.request_redraw();
    }
}
