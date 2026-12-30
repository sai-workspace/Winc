//! Agent 交互抽屉与浮层状态管理：
//! - 粘性权限审批抽屉（含 Jev 审计升级标识与快捷回复）
//! - `ask_user` 多题 Elicitation 交互表单
//! - 可搜索 `/model`、`/effort`、`/mode`、`/acp`、`/sessions` 选择器
//! - `/tree` 树状历史跳转与分支分叉视图
//! - `/goal` 长程目标控制弹窗
//! - `/system-prompt` 系统提示词与工具架构审查浮层

use winc_agent::acp::{
    AcpCommand, GoalCommandOp, PermissionRequest, SessionTreeSnapshot, SystemPromptSnapshot,
    ThreadGoalStatus,
};

use super::connect::ConnectModalState;
pub(crate) use super::elicitation::ElicitationModalState;
pub(crate) use super::model_picker::ModelPickerState;
pub(crate) use super::tree_view::{TreeDisplayRow, TreeViewerState};
use super::App;
use crate::app::Focus;
use crate::field::TextField;
use winc_i18n::t;

/// 会话选择器中折叠未打开历史会话的「更多」控制行 ID。
pub(crate) const SESSION_PICKER_MORE_ID: &str = "__session_history_more__";

/// 权限审批抽屉状态。
pub(crate) struct PermissionModalState {
    pub(crate) req: PermissionRequest,
    pub(crate) selected_idx: usize,
    pub(crate) detail_page: usize,
}

impl PermissionModalState {
    pub(crate) fn new(req: PermissionRequest) -> Self {
        Self {
            req,
            selected_idx: 0,
            detail_page: 0,
        }
    }
}

/// 通用单列下拉选择器分类（独立模型与路由浮层已拆分至 `AgentModal::ModelPicker`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentPickerKind {
    Width,
    Prediction,
    Effort,
    Mode,
    Backend,
    Session,
    Workspace,
}

/// 通用选择器列表单行数据。
#[derive(Debug, Clone)]
pub(crate) struct AgentPickerItem {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) badge: String,
    pub(crate) active: bool,
}

/// 解析会话选择器历史会话条目 ID 中的后端与会话 ID。
///
/// 参数:
/// - id: 选择器条目 ID（已打开标签为 tab 前缀，历史会话为 后端|会话ID 格式）
///
/// 返回:
/// - 历史会话条目返回 Some((backend, `session_id`))；已打开标签或格式不合法返回 None
pub(crate) fn session_picker_history_target(id: &str) -> Option<(&str, &str)> {
    if id.starts_with("tab|") {
        return None;
    }
    let (backend, session_id) = id.split_once('|')?;
    let backend = backend.trim();
    let session_id = session_id.trim();
    (!backend.is_empty() && !session_id.is_empty()).then_some((backend, session_id))
}

/// 判断会话选择器条目是否为可删除的历史冷会话。
///
/// 参数:
/// - kind: 当前选择器类别
/// - item: 选择器候选条目
///
/// 返回:
/// - 会话选择器中的未激活历史条目返回 true
pub(crate) fn is_deletable_session_item(kind: AgentPickerKind, item: &AgentPickerItem) -> bool {
    kind == AgentPickerKind::Session
        && !item.active
        && session_picker_history_target(&item.id).is_some()
}

/// 纯粹的通用单列下拉选择器浮层状态。
pub(crate) struct AgentPickerState {
    pub(crate) kind: AgentPickerKind,
    pub(crate) title: String,
    pub(crate) items: Vec<AgentPickerItem>,
    pub(crate) filter: TextField,
    pub(crate) selected: usize,
    /// 【Winc Agent】【会话批量删除】保存会话选择器中已勾选的冷历史条目 ID。
    pub(crate) selected_session_ids: std::collections::HashSet<String>,
    /// 【Winc Agent】【会话选择器】是否已展开「更多历史会话」折叠区。
    pub(crate) session_more_expanded: bool,
    /// 列表纵向内容滚动偏移（逻辑像素；由滚轮/滚动条独立驱动，不强制切换选中条目）。
    pub(crate) scroll: f32,
    /// 上一帧绘制计算出的最大纵向可滚偏移（逻辑像素，供滚轮即刻钳位）。
    pub(crate) max_scroll: f32,
    /// 是否需在下一帧绘制时将 `selected` 滚入可见区域（仅首次打开、键盘导航或筛选变化时置位）。
    pub(crate) reveal_selected: bool,
    /// 上一帧绘制时的搜索筛选词快照，用于感知输入变化并复位滚动偏移。
    pub(crate) last_filter: String,
}

impl AgentPickerState {
    /// 构造通用下拉选择器状态。
    pub(crate) fn new(
        kind: AgentPickerKind,
        title: String,
        items: Vec<AgentPickerItem>,
        selected: usize,
    ) -> Self {
        Self {
            kind,
            title,
            items,
            filter: TextField::default(),
            selected,
            selected_session_ids: std::collections::HashSet::new(),
            session_more_expanded: false,
            scroll: 0.0,
            max_scroll: 0.0,
            reveal_selected: true,
            last_filter: String::new(),
        }
    }

    /// 判断当前选择器是否需要显示内联搜索框（会话列表或超过 6 项时启用，短列表直接紧凑展示）。
    pub(crate) fn shows_search(&self) -> bool {
        matches!(self.kind, AgentPickerKind::Session) || self.items.len() > 6
    }

    /// 按当前筛选词返回匹配条目在 `items` 中的下标列表。
    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        if !self.shows_search() {
            return (0..self.items.len()).collect();
        }
        let q = self.filter.text().trim().to_ascii_lowercase();
        if self.kind == AgentPickerKind::Session {
            // 1. 【Winc Agent】【会话选择器】空筛选且未展开时优先展示已打开标签，其余历史会话收入「更多」
            if q.is_empty() && !self.session_more_expanded {
                let mut indices: Vec<usize> = self
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.id.starts_with("tab|"))
                    .map(|(idx, _)| idx)
                    .collect();
                if let Some(more) = self
                    .items
                    .iter()
                    .position(|item| item.id == SESSION_PICKER_MORE_ID)
                {
                    indices.push(more);
                }
                return indices;
            }
            // 2. 搜索覆盖全部真实会话，展开后展示全部真实会话，并隐藏「更多」控制行
            return self
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.id != SESSION_PICKER_MORE_ID)
                .filter(|(_, item)| {
                    q.is_empty()
                        || item.label.to_ascii_lowercase().contains(&q)
                        || item.id.to_ascii_lowercase().contains(&q)
                        || item.detail.to_ascii_lowercase().contains(&q)
                        || item.badge.to_ascii_lowercase().contains(&q)
                })
                .map(|(idx, _)| idx)
                .collect();
        }
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                q.is_empty()
                    || item.label.to_ascii_lowercase().contains(&q)
                    || item.id.to_ascii_lowercase().contains(&q)
                    || item.detail.to_ascii_lowercase().contains(&q)
                    || item.badge.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// 在绘制、移动和确认前同步查询词变化，避免连续输入时使用上一帧行号。
    pub(crate) fn sync_filter(&mut self) {
        if self.shows_search() && self.last_filter != self.filter.text() {
            self.last_filter = self.filter.text().to_owned();
            self.scroll = 0.0;
            self.selected = 0;
            self.reveal_selected = true;
        }
    }

    /// 按方向键循环移动选中行，返回是否需要重绘。
    pub(crate) fn step(&mut self, delta: isize) -> bool {
        self.sync_filter();
        let count = self.filtered_indices().len();
        if count > 0 {
            self.selected = (self.selected as isize + delta).rem_euclid(count as isize) as usize;
            self.reveal_selected = true;
            return true;
        }
        false
    }

    /// 返回当前搜索框引用（仅启用搜索栏时可聚焦）。
    pub(crate) fn focused_field_mut(&mut self) -> Option<&mut TextField> {
        self.shows_search().then_some(&mut self.filter)
    }

    /// 检测坐标是否命中可见搜索输入框。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        self.shows_search() && self.filter.view.area.contains(x, y)
    }

    /// 响应滚轮滚动列表内容，返回滚动偏移是否发生变化。
    pub(crate) fn scroll_by(&mut self, dy: f32, fallback_max: f32) -> bool {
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
}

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
    ModelPicker(ModelPickerState),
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
    Web(super::web_panel::WebModalState),
    ImageViewer(super::image_viewer::ImageViewerState),
    WorkerDetail(super::worker_hud::WorkerDetailModalState),
    Btw(super::btw_panel::BtwModalState),
    PersonalHub(Box<super::personal_panel::PersonalHubModalState>),
}

impl App {
    /// 【Winc Agent】【审批翻页】只更新当前审批的详情页码 page，不提交选项或修改选中项。
    pub(crate) fn show_permission_page(&mut self, page: usize) {
        if let Some(perm) = self.agent.permission.as_mut().filter(|p| !p.is_bot_review()) {
            perm.detail_page = page;
            self.request_redraw();
        }
    }

    /// 快速回复当前权限审批抽屉（支持索引点击或快捷键 Y/A/N）。
    pub(crate) fn answer_agent_permission(&mut self, option_index: Option<usize>) {
        let Some(perm) = self.agent.permission.take_if(|card| !card.is_bot_review()) else {
            return;
        };
        let option_id = option_index.and_then(|i| perm.req.options.get(i)).map(|o| o.option_id.clone());
        if let Some(host) = &self.agent.host {
            host.send(AcpCommand::AnswerPermission {
                rpc_id: perm.req.rpc_id,
                option_id,
            });
        }
        self.sync_worker_questions();
        self.request_redraw();
    }

    /// 打开指定类别的 Agent 通用下拉选择器（思考深度、模式、后端、会话历史、宽度等）。
    pub(crate) fn open_agent_picker(&mut self, kind: AgentPickerKind) {
        // 【Winc Agent】【会话菜单】已有标签和历史缓存足够展示列表，避免启动默认后端覆盖当前会话来源
        if !matches!(kind, AgentPickerKind::Session | AgentPickerKind::Prediction) {
            self.ensure_agent_started();
        }
        let (title, items): (String, Vec<AgentPickerItem>) = match kind {
            AgentPickerKind::Prediction => {
                let Some(items) = self.agent_prediction_items() else {
                    return;
                };
                ("输入预测模型".into(), items)
            }
            AgentPickerKind::Width => {
                use winc_agent::prefs::DisplayWidth::{Full, Narrow, Wide};
                let items = [Narrow, Wide, Full].into_iter().map(|width| AgentPickerItem {
                    id: width.label().into(),
                    label: width.label().into(),
                    detail: String::new(),
                    badge: String::new(),
                    active: width == self.agent.prefs.display_width,
                }).collect();
                ("显示宽度".into(), items)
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
                let list = super::execution_mode::choices(&self.agent.config_options, &self.agent.modes)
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
                ("执行权限模式 (/perm)".into(), list)
            }
            AgentPickerKind::Backend => {
                let list = self.build_agent_backend_picker_items();
                ("切换 Agent 后端 (/acp)".into(), list)
            }
            AgentPickerKind::Session => {
                let list = self.build_session_picker_items();
                (t!("agent-session-switch").into(), list)
            }
            AgentPickerKind::Workspace => {
                self.open_agent_workspace_picker();
                return;
            }
        };

        let selected = items.iter().position(|i| i.active).unwrap_or(0);
        let picker = AgentPickerState::new(kind, title, items, selected);
        self.agent.modal = Some(AgentModal::Picker(picker));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 确认并应用 Picker 中选中的项。
    pub(crate) fn commit_agent_picker_selection(&mut self, filtered_idx: Option<usize>) {
        let Some(AgentModal::Picker(mut picker)) = self.agent.modal.take() else {
            return;
        };
        picker.sync_filter();
        let target_idx = filtered_idx.unwrap_or(picker.selected);
        let chosen = picker
            .filtered_indices()
            .get(target_idx)
            .and_then(|&orig_idx| picker.items.get(orig_idx))
            .cloned();
        if let Some(item) = chosen {
            if picker.kind == AgentPickerKind::Session && item.id == SESSION_PICKER_MORE_ID {
                picker.session_more_expanded = true;
                let filtered = picker.filtered_indices();
                picker.selected = filtered
                    .iter()
                    .position(|&orig| !picker.items[orig].id.starts_with("tab|"))
                    .unwrap_or(0);
                picker.reveal_selected = true;
                self.agent.modal = Some(AgentModal::Picker(picker));
                self.request_redraw();
                return;
            }
            match picker.kind {
                AgentPickerKind::Width => self.set_agent_width(&item.id),
                AgentPickerKind::Prediction => self.handle_agent_prediction_command(&item.id),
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
    pub(crate) fn build_session_picker_items(&self) -> Vec<AgentPickerItem> {
        let rows = self.agent_all_thread_rows();
        let mut items = Vec::with_capacity(rows.len() + 1);
        let mut history_count = 0usize;
        // 1. 【Winc Agent】【会话选择器】按已打开标签在前、历史会话在后的顺序构建候选项
        for is_open in [true, false] {
            for r in rows.iter().filter(|r| r.tab_key.is_some() == is_open) {
                if !is_open {
                    history_count += 1;
                }
                let b = winc_agent::backend_display_badge(&r.backend);
                let badge = if r.is_active { format!("当前 · {b}") } else { b };
                let id = match &r.tab_key {
                    Some(key) => format!("tab|{key}"),
                    None => format!("{}|{}", r.backend, r.session_id),
                };
                items.push(AgentPickerItem {
                    id,
                    label: r.title.clone(),
                    detail: r.subtitle.clone(),
                    badge,
                    active: r.is_active,
                });
            }
        }
        // 2. 存在未在标签中打开的历史会话时追加折叠入口
        if history_count > 0 {
            items.push(AgentPickerItem {
                id: SESSION_PICKER_MORE_ID.into(),
                label: t!("agent-session-more-history", count = history_count),
                detail: String::new(),
                badge: String::new(),
                active: false,
            });
        }
        items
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
        let user_text = (!fork)
            .then(|| {
                self.agent.modal.as_ref().and_then(|modal| match modal {
                    AgentModal::Tree(tree) => tree
                        .snapshot
                        .nodes
                        .iter()
                        .find(|node| node.id == node_id)
                        .and_then(|node| node.user_text.clone()),
                    _ => None,
                })
            })
            .flatten();
        self.agent.pending_tree_input = user_text.filter(|text| !text.trim().is_empty());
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
            self.focus = self.agent_content_focus();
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
            Some(AgentModal::ModelPicker(p)) => p.focused_field_mut(),
            Some(AgentModal::Picker(p)) => p.focused_field_mut(),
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
            Some(AgentModal::Web(st)) => Some(st.focused_field_mut()),
            Some(AgentModal::PersonalHub(st)) => st.active_field_mut(),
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
