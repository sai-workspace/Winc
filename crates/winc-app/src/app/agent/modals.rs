//! Agent 交互抽屉与浮层状态管理：
//! - 粘性权限审批抽屉（含 Jev 审计升级标识与快捷回复）
//! - `ask_user` 多题 Elicitation 交互表单
//! - 可搜索 `/model`、`/effort`、`/mode`、`/acp`、`/sessions` 选择器
//! - `/tree` 树状历史跳转与分支分叉视图
//! - `/goal` 长程目标控制弹窗
//! - `/system-prompt` 系统提示词与工具架构审查浮层

use std::collections::HashSet;

use serde_json::{Map, Value};
use winc_agent::acp::{
    AcpCommand, ElicitationField, ElicitationFieldKind, ElicitationRequest, GoalCommandOp,
    PermissionRequest, SessionTreeSnapshot, SystemPromptSnapshot, ThreadGoalStatus,
};
use winc_agent::transcript::{QuestionAnswer, QuestionRecord, QuestionRecordItem};

use super::connect::ConnectModalState;
pub(crate) use super::tree_view::{TreeDisplayRow, TreeViewerState};
use super::App;
use crate::app::Focus;
use crate::field::TextField;

/// 权限审批抽屉状态。
pub(crate) struct PermissionModalState {
    pub(crate) req: PermissionRequest,
    pub(crate) selected_idx: usize,
}

impl PermissionModalState {
    pub(crate) fn new(req: PermissionRequest) -> Self {
        Self {
            req,
            selected_idx: 0,
        }
    }
}

/// `ask_user` 提问抽屉状态。
pub(crate) struct ElicitationModalState {
    pub(crate) req: ElicitationRequest,
    pub(crate) field_index: usize,
    /// 各题选中的预设选项索引集合。
    pub(crate) selections: Vec<HashSet<usize>>,
    /// 各题聚焦高亮的选项位置（含末尾自定义输入槽）。
    pub(crate) cursors: Vec<usize>,
    /// 各题用户自填自由输入。
    pub(crate) custom_inputs: Vec<TextField>,
    pub(crate) editing_custom: bool,
}

impl ElicitationModalState {
    pub(crate) fn new(req: ElicitationRequest) -> Self {
        let count = req.fields.len().max(1);
        let selections = vec![HashSet::new(); count];
        let cursors = vec![0; count];
        let mut custom_inputs = Vec::with_capacity(count);
        for f in &req.fields {
            let mut tf = TextField::default();
            match &f.kind {
                ElicitationFieldKind::Text { default }
                | ElicitationFieldKind::Number { default, .. }
                    if !default.is_empty() =>
                {
                    tf.set_text(default);
                }
                _ => {}
            }
            custom_inputs.push(tf);
        }
        if custom_inputs.is_empty() {
            custom_inputs.push(TextField::default());
        }
        Self {
            req,
            field_index: 0,
            selections,
            cursors,
            custom_inputs,
            editing_custom: false,
        }
    }

    pub(crate) fn current_field(&self) -> Option<&ElicitationField> {
        self.req.fields.get(self.field_index)
    }

    pub(crate) fn custom_option_index(&self, field_idx: usize) -> usize {
        self.req
            .fields
            .get(field_idx)
            .map_or(0, |f| match &f.kind {
                ElicitationFieldKind::SingleSelect(opts)
                | ElicitationFieldKind::MultiSelect { options: opts, .. } => opts.len(),
                _ => 0,
            })
    }
}

pub(crate) use super::model_context::{AgentPickerItem, AgentPickerKind, AgentPickerState};

/// `/goal` 长程自治目标设置弹窗状态。
pub(crate) struct GoalModalState {
    pub(crate) objective: TextField,
    pub(crate) token_budget: TextField,
    pub(crate) max_turns: TextField,
    pub(crate) auto_continue: bool,
    /// 当前编辑焦点的输入字段序号：`0=objective`, `1=token_budget`, `2=max_turns`。
    pub(crate) focused_field: usize,
}

/// `/system-prompt` 提示词与工具架构审查浮层状态。
pub(crate) struct InspectorModalState {
    pub(crate) snapshot: SystemPromptSnapshot,
    pub(crate) scroll: f32,
    pub(crate) show_tools: bool,
}

/// Agent 全局交互浮层枚举（每次至多打开一个，绘制在主窗口居中浮卡中）。
#[allow(clippy::large_enum_variant)]
pub(crate) enum AgentModal {
    Connect(ConnectModalState),
    Picker(AgentPickerState),
    Tree(TreeViewerState),
    Goal(GoalModalState),
    Inspector(InspectorModalState),
    Context(super::context_window::ContextWindowModalState),
    Skills(super::skills_panel::SkillsModalState),
    Memory(super::memory_panel::MemoryModalState),
    Jev(super::jev_panel::JevModalState),
    AcpConfig(super::acp_panel::AcpConfigModalState),
    PromptConfig(super::prompt_config_panel::PromptConfigModalState),
    CodeMode(super::codemode_panel::CodeModeModalState),
    ImageViewer(super::image_viewer::ImageViewerState),
    WorkerDetail(super::worker_hud::WorkerDetailModalState),
    Btw(super::btw_panel::BtwModalState),
    PersonalHub(Box<super::personal_panel::PersonalHubModalState>),
}

impl App {
    /// 快速回复当前权限审批抽屉（支持索引点击或快捷键 Y/A/N）。
    pub(crate) fn answer_agent_permission(&mut self, option_index: Option<usize>) {
        let Some(perm) = self.agent.permission.take() else {
            return;
        };
        let option_id = option_index.and_then(|i| perm.req.options.get(i)).map(|o| o.option_id.clone());
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::AnswerPermission {
                rpc_id: perm.req.rpc_id,
                option_id,
            });
        }
        self.request_redraw();
    }

    /// 在 `ask_user` 提问表单多题之间前后翻题。
    pub(crate) fn step_agent_elicitation(&mut self, delta: isize) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        if el.req.fields.is_empty() {
            return;
        }
        let len = el.req.fields.len() as isize;
        el.field_index = (el.field_index as isize + delta).rem_euclid(len) as usize;
        el.editing_custom = matches!(
            el.req.fields.get(el.field_index).map(|f| &f.kind),
            Some(ElicitationFieldKind::Text { .. } | ElicitationFieldKind::Number { .. })
        );
        self.request_redraw();
    }

    /// 切换 Elicitation 当前题目中指定选项的选中态；单选模式可直接点击即选中。
    pub(crate) fn elicitation_toggle_option(&mut self, option_idx: usize) {
        let Some(el) = &mut self.agent.elicitation else {
            return;
        };
        let fidx = el.field_index;
        let Some(field) = el.req.fields.get(fidx) else {
            return;
        };
        let custom_idx = el.custom_option_index(fidx);
        if option_idx == custom_idx {
            el.editing_custom = true;
            if let Some(c) = el.cursors.get_mut(fidx) {
                *c = option_idx;
            }
            self.focus = Focus::Agent(super::AgentFocus::Modal);
            self.request_redraw();
            return;
        }
        el.editing_custom = false;
        match &field.kind {
            ElicitationFieldKind::MultiSelect { .. } => {
                let set = &mut el.selections[fidx];
                if set.contains(&option_idx) {
                    set.remove(&option_idx);
                } else {
                    set.insert(option_idx);
                }
            }
            _ => {
                el.selections[fidx].clear();
                el.selections[fidx].insert(option_idx);
            }
        }
        self.request_redraw();
    }

    ///  提交当前 Elicitation 问答表单（`accept`）或拒绝（`cancel`）。
    pub(crate) fn submit_agent_elicitation(&mut self, accept: bool) {
        let Some(el) = self.agent.elicitation.take() else {
            return;
        };
        if !accept {
            if let Some(host) = &self.agent.host {
                host.send(AcpCommand::AnswerElicitation {
                    rpc_id: el.req.rpc_id,
                    action: "cancel".into(),
                    content: None,
                });
            }
            self.agent.transcript.record_question_answer(QuestionRecord {
                message: el.req.message,
                url: el.req.url,
                pending: false,
                cancelled: true,
                items: Vec::new(),
                raw_output: None,
            });
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.request_redraw();
            return;
        }

        let mut content = Map::new();
        let mut records = Vec::new();
        for (i, field) in el.req.fields.iter().enumerate() {
            let sel = &el.selections[i];
            let custom = el.custom_inputs[i].text().trim().to_string();
            let (val, option_labels, answer) = match &field.kind {
                ElicitationFieldKind::MultiSelect { options: opts, .. } => {
                    let mut picked_vals = Vec::new();
                    let mut picked_labels = Vec::new();
                    for &idx in sel {
                        if let Some(o) = opts.get(idx) {
                            picked_vals.push(o.value.clone());
                            picked_labels.push(o.label.clone());
                        }
                    }
                    if !custom.is_empty() {
                        picked_vals.push(custom.clone());
                        picked_labels.push(custom.clone());
                    }
                    let labels: Vec<String> = opts.iter().map(|o| o.label.clone()).collect();
                    (
                        Value::Array(picked_vals.into_iter().map(Value::String).collect()),
                        labels,
                        QuestionAnswer::Selected(picked_labels),
                    )
                }
                ElicitationFieldKind::SingleSelect(opts) => {
                    let (chosen_val, chosen_label) = if !custom.is_empty() {
                        (custom.clone(), custom)
                    } else if let Some(o) = sel.iter().next().and_then(|&idx| opts.get(idx)) {
                        (o.value.clone(), o.label.clone())
                    } else {
                        (String::new(), String::new())
                    };
                    let labels: Vec<String> = opts.iter().map(|o| o.label.clone()).collect();
                    (
                        Value::String(chosen_val),
                        labels,
                        if chosen_label.is_empty() {
                            QuestionAnswer::Unanswered
                        } else {
                            QuestionAnswer::Selected(vec![chosen_label])
                        },
                    )
                }
                ElicitationFieldKind::Boolean { default } => {
                    let b = if sel.is_empty() { *default } else { sel.contains(&0) };
                    (
                        Value::Bool(b),
                        vec!["是".into(), "否".into()],
                        QuestionAnswer::Boolean(b),
                    )
                }
                ElicitationFieldKind::Number { integer, .. } => {
                    let num_val = if *integer {
                        custom
                            .parse::<i64>()
                            .map(Value::from)
                            .unwrap_or_else(|_| Value::String(custom.clone()))
                    } else {
                        custom
                            .parse::<f64>()
                            .ok()
                            .and_then(serde_json::Number::from_f64)
                            .map(Value::Number)
                            .unwrap_or_else(|| Value::String(custom.clone()))
                    };
                    (num_val, Vec::new(), QuestionAnswer::Text(custom))
                }
                ElicitationFieldKind::Text { .. } => (
                    Value::String(custom.clone()),
                    Vec::new(),
                    QuestionAnswer::Text(custom),
                ),
            };
            records.push(QuestionRecordItem {
                question: field.title.clone(),
                description: field.description.clone(),
                options: option_labels,
                answer,
            });
            content.insert(field.key.clone(), val);
        }

        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::AnswerElicitation {
                rpc_id: el.req.rpc_id,
                action: "accept".into(),
                content: Some(Value::Object(content)),
            });
        }
        self.agent.transcript.record_question_answer(QuestionRecord {
            message: el.req.message,
            url: el.req.url,
            pending: false,
            cancelled: false,
            items: records,
            raw_output: None,
        });
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 打开指定类别的 Agent 搜索选择器（模型、思考深度、模式、后端、会话历史）。
    pub(crate) fn open_agent_picker(&mut self, kind: AgentPickerKind) {
        self.ensure_agent_started();
        let (title, items): (String, Vec<AgentPickerItem>) = match kind {
            AgentPickerKind::Model => {
                let is_builtin = self.active_agent_backend_id() == "builtin";
                let opt = self
                    .agent
                    .config_options
                    .iter()
                    .find(|c| c.id == "model" || c.category == "model");
                let list = opt
                    .map(|c| {
                        c.options
                            .iter()
                            .map(|o| {
                                let is_cur = o.value == c.current_value;
                                let prov_tag = is_builtin
                                    .then(|| o.value.split_once('/').map(|(prov, _)| prov.trim()))
                                    .flatten()
                                    .filter(|s| !s.is_empty());
                                let badge = match (is_cur, prov_tag) {
                                    (true, Some(prov)) => format!("当前 · {prov}"),
                                    (true, None) => "当前".into(),
                                    (false, Some(prov)) => prov.to_owned(),
                                    (false, None) => String::new(),
                                };
                                AgentPickerItem {
                                    id: o.value.clone(),
                                    label: o.name.clone(),
                                    detail: o.description.clone(),
                                    badge,
                                    active: is_cur,
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                ("切换路由与模型 (/model · /connect)".into(), list)
            }
            AgentPickerKind::Effort => {
                let opt = self
                    .agent
                    .config_options
                    .iter()
                    .find(|c| c.id == "thought_level" || c.category == "thought_level");
                let list = opt
                    .map(|c| {
                        c.options
                            .iter()
                            .map(|o| AgentPickerItem {
                                id: o.value.clone(),
                                label: o.name.clone(),
                                detail: o.description.clone(),
                                badge: if o.value == c.current_value {
                                    "当前".into()
                                } else {
                                    "".into()
                                },
                                active: o.value == c.current_value,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                ("思考深度 (/effort)".into(), list)
            }
            AgentPickerKind::Mode => {
                let list = self
                    .agent
                    .modes
                    .iter()
                    .map(|m| AgentPickerItem {
                        id: m.id.clone(),
                        label: m.name.clone(),
                        detail: m.description.clone(),
                        badge: if m.id == self.agent.current_mode {
                            "当前".into()
                        } else {
                            "".into()
                        },
                        active: m.id == self.agent.current_mode,
                    })
                    .collect();
                ("执行权限模式 (/mode)".into(), list)
            }
            AgentPickerKind::Backend => {
                let list = self.build_agent_backend_picker_items();
                ("切换 Agent 后端 (/acp)".into(), list)
            }
            AgentPickerKind::Session => {
                let list = self.build_session_picker_items();
                ("全部后端历史会话与并行线程 (/sessions)".into(), list)
            }
            AgentPickerKind::Workspace => {
                self.open_agent_workspace_picker();
                return;
            }
        };

        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        let mut picker = AgentPickerState::new(kind, title, items, selected);
        if kind == AgentPickerKind::Model {
            picker.route_tabs = self.agent_route_tabs();
        }
        self.agent.modal = Some(AgentModal::Picker(picker));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 确认并应用 Picker 中选中的项。
    pub(crate) fn commit_agent_picker_selection(&mut self, filtered_idx: Option<usize>) {
        let Some(AgentModal::Picker(picker)) = self.agent.modal.take() else {
            return;
        };
        let target_idx = filtered_idx.unwrap_or(picker.selected);
        let chosen = picker
            .filtered_indices()
            .get(target_idx)
            .and_then(|&orig_idx| picker.items.get(orig_idx))
            .cloned();
        if let Some(item) = chosen {
            match picker.kind {
                AgentPickerKind::Model => self.apply_agent_config_option("model", &item.id),
                AgentPickerKind::Effort => {
                    self.apply_agent_config_option("thought_level", &item.id);
                }
                AgentPickerKind::Mode => self.apply_agent_mode(&item.id),
                AgentPickerKind::Backend => {
                    if item.id == super::acp_panel::ACP_PICKER_OPEN_CONFIG_ID {
                        self.open_agent_acp_modal();
                        return;
                    }
                    self.switch_agent_backend(&item.id);
                }
                AgentPickerKind::Session => {
                    if let Some(tab_key) = item.id.strip_prefix("tab|") {
                        self.activate_agent_tab_by_key(tab_key);
                    } else if let Some((backend, sid)) = item.id.split_once('|') {
                        self.switch_or_resume_agent_thread_for_backend(sid, Some(backend), None);
                    } else {
                        self.switch_or_resume_agent_thread(&item.id);
                    }
                }
                AgentPickerKind::Workspace => {
                    self.switch_agent_workspace(std::path::PathBuf::from(item.id));
                }
            }
        }
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 构造 `/sessions` 选择器候选项（已打开多内核标签使用 `tab|<tab_key>` 标识以支持直达切换与关闭）。
    fn build_session_picker_items(&self) -> Vec<AgentPickerItem> {
        self.agent_all_thread_rows()
            .into_iter()
            .map(|r| {
                let b = winc_agent::backend_display_badge(&r.backend);
                let badge = if r.is_active { format!("当前 · {b}") } else { b };
                let id = match r.tab_key {
                    Some(key) => format!("tab|{key}"),
                    None => format!("{}|{}", r.backend, r.session_id),
                };
                AgentPickerItem {
                    id,
                    label: r.title,
                    detail: r.subtitle,
                    badge,
                    active: r.is_active,
                }
            })
            .collect()
    }

    /// 在 `/sessions` 会话选择器中关闭指定筛选下标对应的已打开标签，并原地刷新列表保持浮层展开。
    ///
    /// 参数:
    /// - `filtered_idx`: 当前筛选结果中的行下标
    pub(crate) fn close_agent_picker_session_tab(&mut self, filtered_idx: usize) {
        let tab_key = {
            let Some(AgentModal::Picker(picker)) = &self.agent.modal else {
                return;
            };
            if picker.kind != AgentPickerKind::Session {
                return;
            }
            let filtered = picker.filtered_indices();
            filtered
                .get(filtered_idx)
                .and_then(|&orig| picker.items.get(orig))
                .and_then(|item| item.id.strip_prefix("tab|"))
                .map(ToOwned::to_owned)
        };
        let Some(key) = tab_key else {
            return;
        };
        self.close_agent_tab_by_key(&key);
        let refreshed = self.build_session_picker_items();
        if let Some(AgentModal::Picker(picker)) = &mut self.agent.modal
            && picker.kind == AgentPickerKind::Session
        {
            picker.items = refreshed;
            let len = picker.filtered_indices().len();
            if len == 0 {
                picker.selected = 0;
            } else {
                picker.selected = picker.selected.min(len - 1);
            }
        }
        self.request_redraw();
    }

    /// 打开 `/tree` 会话分支树弹窗（默认折叠隐藏工具节点，按需点击展开）。
    pub(crate) fn open_agent_tree_modal(&mut self, snapshot: SessionTreeSnapshot) {
        self.agent.modal = Some(AgentModal::Tree(TreeViewerState::new(snapshot)));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 在 `/tree` 视图中跳转到目标节点（`fork == false`）或分叉到新会话（`fork == true`）。
    pub(crate) fn act_agent_tree_node(&mut self, node_id: &str, fork: bool) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        if let Some(host) = &self.agent.host {
            if fork {
                host.send(AcpCommand::ForkSessionFromNode {
                    session_id: sid,
                    target_id: Some(node_id.to_string()),
                });
            } else {
                host.send(AcpCommand::NavigateSessionTree {
                    session_id: sid,
                    target_id: node_id.to_string(),
                });
            }
        }
        self.agent.modal = None;
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 打开 `/goal` 长程目标设置/管理弹窗。
    pub(crate) fn open_agent_goal_modal(&mut self) {
        let mut objective = TextField::default();
        let mut budget = TextField::default();
        let mut turns = TextField::default();
        let auto = self
            .agent
            .current_goal
            .as_ref()
            .is_some_and(|g| matches!(g.status, ThreadGoalStatus::Active));
        if let Some(g) = &self.agent.current_goal {
            objective.set_text(&g.objective);
            if let Some(b) = g.token_budget {
                budget.set_text(&b.to_string());
            }
        }
        turns.set_text("12");
        self.agent.modal = Some(AgentModal::Goal(GoalModalState {
            objective,
            token_budget: budget,
            max_turns: turns,
            auto_continue: auto,
            focused_field: 0,
        }));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 提交或管理 `/goal` 长程目标动作（新建、修改、暂停、恢复或清除）。
    pub(crate) fn submit_agent_goal(&mut self, op: GoalCommandOp) {
        let Some(sid) = self.agent.transcript.session_id.clone() else {
            return;
        };
        let op = match op {
            GoalCommandOp::Set { .. } => {
                let (objective, budget) = match &self.agent.modal {
                    Some(AgentModal::Goal(g)) => (
                        g.objective.text().trim().to_string(),
                        g.token_budget.text().trim().parse::<u64>().ok(),
                    ),
                    _ => (String::new(), None),
                };
                if objective.is_empty() {
                    self.agent.push_toast("请填写自治目标描述", true);
                    return;
                }
                if self.agent.current_goal.is_some() {
                    GoalCommandOp::Edit {
                        objective,
                        token_budget: budget,
                        status: ThreadGoalStatus::Active,
                    }
                } else {
                    GoalCommandOp::Set {
                        objective,
                        token_budget: budget,
                    }
                }
            }
            other => other,
        };
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::GoalOp {
                session_id: sid,
                op,
            });
        }
        self.agent.modal = None;
        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.request_redraw();
    }

    /// 打开 `/system-prompt` 审查弹窗。
    pub(crate) fn open_agent_system_prompt_modal(&mut self, snapshot: SystemPromptSnapshot) {
        self.agent.modal = Some(AgentModal::Inspector(InspectorModalState {
            snapshot,
            scroll: 0.0,
            show_tools: false,
        }));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.request_redraw();
    }

    /// 关闭当前激活的 Agent 模态弹窗并将焦点还给输入框；若处于设置内嵌子页则返回「设置 → AI」。
    pub(crate) fn close_agent_modal(&mut self) -> bool {
        if self.is_agent_modal_embedded_in_settings() {
            return self.exit_settings_agent_subpage();
        }
        if matches!(self.agent.modal, Some(AgentModal::Btw(_))) {
            self.cancel_agent_btw_request_only();
        }
        if self.agent.modal.take().is_some() {
            self.focus = Focus::Agent(if self.agent.child_view.is_some() {
                super::AgentFocus::Panel
            } else {
                super::AgentFocus::Composer
            });
            self.request_redraw();
            return true;
        }
        false
    }

    /// 返回当前 `AgentModal` 持有焦点的输入框引用（供键盘/输入法统一驱动）。
    pub(crate) fn agent_modal_focused_field_mut(&mut self) -> Option<&mut TextField> {
        if let Some(AgentModal::Connect(_)) = &self.agent.modal {
            return self.connect_focused_field_mut();
        }
        match &mut self.agent.modal {
            Some(AgentModal::Picker(p)) => {
                if p.context_custom_open && p.context_focus {
                    Some(&mut p.context_input)
                } else if p.shows_search() {
                    Some(&mut p.filter)
                } else {
                    None
                }
            }
            Some(AgentModal::Goal(g)) => match g.focused_field {
                1 => Some(&mut g.token_budget),
                2 => Some(&mut g.max_turns),
                _ => Some(&mut g.objective),
            },
            Some(AgentModal::Skills(st)) => Some(&mut st.filter),
            Some(AgentModal::Memory(st)) => st.focused_field_mut(),
            Some(AgentModal::Jev(st)) => Some(st.focused_field_mut()),
            Some(AgentModal::AcpConfig(st)) => st.focused_field_mut(),
            Some(AgentModal::PromptConfig(st)) => Some(st.focused_field_mut()),
            Some(AgentModal::CodeMode(st)) if st.yield_focused => Some(&mut st.yield_ms),
            Some(AgentModal::PersonalHub(st)) if st.create_focused => Some(&mut st.create_id),
            Some(AgentModal::Btw(st)) => Some(&mut st.input),
            _ => {
                if let Some(el) = &mut self.agent.elicitation
                    && el.editing_custom
                {
                    return el.custom_inputs.get_mut(el.field_index);
                }
                None
            }
        }
    }
}
