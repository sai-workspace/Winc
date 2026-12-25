//! 【Winc Agent】【右键坐标解析】根据鼠标逻辑坐标 `(x, y)` 自顶向下精确判定命中的 Agent 控件或内容区，
//! 覆盖弹窗、内联编辑、悬浮 HUD、顶栏标签、侧栏工作区与线程、输入框、托盘胶囊、排队条与时间线全元素。

use super::{AgentImageMenuSource, AgentMenuTarget};
use crate::app::agent::{AgentFocus, AgentHit, AgentModal};
use crate::app::{App, Focus};

impl App {
    /// 解析窗口坐标 `(x, y)` 处应弹出的 Agent 右键上下文菜单目标。
    ///
    /// 解析优先级：
    /// 1. 置顶模态浮层（图片查看器、系统提示词审查窗、弹窗文本输入域）；
    /// 2. 编辑器 `Ctrl/Cmd+K` 内联编辑浮条与补全弹窗；
    /// 3. 右上角悬浮 HUD 展开详情卡片；
    /// 4. 各类 Agent 文本输入框（自动聚焦但不破坏已有选区）；
    /// 5. 顶栏标签、侧栏工作区/线程、托盘胶囊、排队条及时间线内部显式控件；
    /// 6. 时间线卡片外框几何缓存（通知/思考/工具/代码块/助手正文/空白区）。
    ///
    /// 参数:
    /// - `x`: 窗口逻辑横坐标
    /// - `y`: 窗口逻辑纵坐标
    ///
    /// 返回:
    /// - 命中可用右键菜单区域时返回 `Some(AgentMenuTarget)`，否则返回 `None`
    pub(in crate::app) fn agent_context_target(
        &mut self,
        x: f32,
        y: f32,
    ) -> Option<AgentMenuTarget> {
        // 1. 模态浮层打开时仅响应浮层内有效目标，阻断底层界面穿透
        if self.agent.modal.is_some() {
            return self.resolve_agent_modal_context(x, y);
        }

        // 2. Ctrl/Cmd+K 内联编辑浮条与输入补全弹窗优先判定
        if self.agent.inline_edit.is_some()
            && self
                .hits
                .agent
                .inline_edit_card
                .is_some_and(|r| r.contains(x, y))
        {
            if self.agent_field_at(x, y) == Some(Focus::Agent(AgentFocus::InlineEdit)) {
                self.focus = Focus::Agent(AgentFocus::InlineEdit);
                return Some(AgentMenuTarget::InputField(AgentFocus::InlineEdit));
            }
            return None;
        }
        if self.agent.completion_menu.is_some()
            && self
                .hits
                .agent
                .completion_card
                .is_some_and(|r| r.contains(x, y))
        {
            return None;
        }

        // 3. 右上角悬浮 HUD 展开详情浮窗
        if let Some(card) = self.hits.agent.pinned_hud_card
            && card.contains(x, y)
        {
            return self.resolve_pinned_hud_card_context(x, y);
        }

        // 4. 所有可见 Agent 文本输入框（主输入台 / 历史编辑 / 侧栏筛选 / 提问自定义输入）
        if let Some(Focus::Agent(af)) = self.agent_field_at(x, y) {
            self.focus = Focus::Agent(af);
            return Some(AgentMenuTarget::InputField(af));
        }

        // 5. 显式命中控件分派
        if let Some(hit) = self.hits.agent.hit_at(x, y)
            && let Some(target) = self.resolve_agent_hit_context(hit, x, y)
        {
            return Some(target);
        }

        // 6. 待发排队消息整行与时间线主体几何缓存回退判定
        if let Some(&(_, idx)) = self
            .hits
            .agent
            .queued_rects
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
        {
            return Some(AgentMenuTarget::QueuedPrompt(idx));
        }

        if self.agent.open && self.hits.agent.timeline_rect.contains(x, y) {
            return Some(self.resolve_timeline_body_context(x, y));
        }

        None
    }

    /// 解析 Agent 置顶模态浮层内的右键目标（图片查看器、审查窗与弹窗表单输入域）。
    fn resolve_agent_modal_context(&mut self, x: f32, y: f32) -> Option<AgentMenuTarget> {
        let on_card = self.hits.agent.modal_card.is_some_and(|r| r.contains(x, y));
        if matches!(
            &self.agent.modal,
            Some(AgentModal::Connect(st))
                if st.editor.as_ref().is_some_and(|ed| ed.model_settings.is_some())
        ) {
            return self
                .hits
                .agent
                .hit_at(x, y)
                .and_then(|hit| self.resolve_agent_hit_context(hit, x, y));
        }
        let is_connect = matches!(self.agent.modal.as_ref(), Some(AgentModal::Connect(_)));
        if is_connect
            && let Some(hit) = self.hits.agent.hit_at(x, y)
            && let Some(target) = self.resolve_agent_hit_context(hit, x, y)
        {
            return Some(target);
        }
        match self.agent.modal.as_ref()? {
            AgentModal::ImageViewer(st) => {
                if on_card || st.stage_rect.contains(x, y) {
                    return Some(AgentMenuTarget::Image(AgentImageMenuSource::Viewer));
                }
                None
            }
            AgentModal::Inspector(_) => on_card.then_some(AgentMenuTarget::InspectorCard),
            _ => {
                if self.agent_field_at(x, y) == Some(Focus::Agent(AgentFocus::Modal)) {
                    self.focus_modal_field_for_context(x, y);
                    return Some(AgentMenuTarget::InputField(AgentFocus::Modal));
                }
                None
            }
        }
    }

    /// 右键落在弹窗输入域时确保切换到对应输入字段但不清空已有选区。
    fn focus_modal_field_for_context(&mut self, x: f32, y: f32) {
        self.focus = Focus::Agent(AgentFocus::Modal);
        let Some(modal) = self.agent.modal.as_mut() else {
            return;
        };
        match modal {
            AgentModal::Goal(g) => {
                if g.objective.view.area.contains(x, y) {
                    g.focused_field = 0;
                } else if g.token_budget.view.area.contains(x, y) {
                    g.focused_field = 1;
                } else if g.max_turns.view.area.contains(x, y) {
                    g.focused_field = 2;
                }
            }
            AgentModal::ModelPicker(p) => p.focus_field_at(x, y),
            AgentModal::Picker(_) => {}
            AgentModal::Jev(st) => {
                use crate::app::agent::jev_panel::JevFormField;
                let areas = [
                    (JevFormField::Endpoint, st.endpoint.view.area),
                    (JevFormField::ApiKey, st.api_key.view.area),
                    (JevFormField::Model, st.model.view.area),
                    (
                        JevFormField::RoutingThreshold,
                        st.routing_threshold.view.area,
                    ),
                    (
                        JevFormField::RoutingMaxTools,
                        st.routing_max_tools.view.area,
                    ),
                    (
                        JevFormField::RoutingMaxSkills,
                        st.routing_max_skills.view.area,
                    ),
                    (
                        JevFormField::RoutingMaxMemories,
                        st.routing_max_memories.view.area,
                    ),
                    (JevFormField::RoutingTimeout, st.routing_timeout.view.area),
                    (JevFormField::AuditMinProb, st.audit_min_prob.view.area),
                    (JevFormField::AuditMinConf, st.audit_min_conf.view.area),
                    (JevFormField::AuditTimeout, st.audit_timeout.view.area),
                ];
                if let Some((field, _)) = areas.into_iter().find(|(_, r)| r.contains(x, y)) {
                    st.focused = field;
                }
            }
            AgentModal::CodeMode(_) | AgentModal::PersonalHub(_) => {}
            AgentModal::PromptConfig(st) => {
                use crate::app::agent::prompt_config_panel::PromptConfigField;
                if st.instruction_file.view.area.contains(x, y) {
                    st.focused = PromptConfigField::InstructionFile;
                } else if st.base_prompt.view.area.contains(x, y) {
                    st.focused = PromptConfigField::BasePrompt;
                }
            }
            AgentModal::Memory(st) => {
                use crate::app::agent::memory_panel::MemoryFocusField;
                if st.filter.view.area.contains(x, y) {
                    st.focused = MemoryFocusField::Search;
                } else if let Some(ed) = &st.editor {
                    if ed.name.view.area.contains(x, y) {
                        st.focused = MemoryFocusField::EditorName;
                    } else if ed.body.view.area.contains(x, y) {
                        st.focused = MemoryFocusField::EditorBody;
                    }
                }
            }
            AgentModal::AcpConfig(st) => {
                use crate::app::agent::acp_panel::AcpFormField;
                if st.adding_custom && st.id_field.view.area.contains(x, y) {
                    st.focused = AcpFormField::Id;
                } else if st.label_field.view.area.contains(x, y) {
                    st.focused = AcpFormField::Label;
                } else if st.entry_field.view.area.contains(x, y) {
                    st.focused = AcpFormField::EntryCommand;
                } else if st.launch_field.view.area.contains(x, y) {
                    st.focused = AcpFormField::LaunchCommand;
                } else if st.env_field.view.area.contains(x, y) {
                    st.focused = AcpFormField::Env;
                }
            }
            AgentModal::Connect(st) => {
                if let Some(ed) = &mut st.editor {
                    if let Some(settings) = ed.model_settings.as_ref() {
                        let fields = [
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsName,
                                settings.name.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsBaseUrl,
                                settings.base_url.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsContextWindow,
                                settings.context_window.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsContextLimit,
                                settings.context_limit.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsMaxTokens,
                                settings.max_tokens.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsCostInput,
                                settings.cost_input.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsCostOutput,
                                settings.cost_output.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsCostCacheRead,
                                settings.cost_cache_read.view.area,
                            ),
                            (
                                crate::app::agent::ConnectFormField::ModelSettingsCostCacheWrite,
                                settings.cost_cache_write.view.area,
                            ),
                        ];
                        if let Some((field, _)) =
                            fields.into_iter().find(|(_, rect)| rect.contains(x, y))
                        {
                            ed.focused = field;
                        }
                        return;
                    }
                    let fields = [
                        (
                            crate::app::agent::ConnectFormField::ProviderId,
                            ed.provider_id.view.area,
                        ),
                        (
                            crate::app::agent::ConnectFormField::BaseUrl,
                            ed.base_url.view.area,
                        ),
                        (
                            crate::app::agent::ConnectFormField::ApiKey,
                            ed.api_key.view.area,
                        ),
                        (
                            crate::app::agent::ConnectFormField::ManualModelId,
                            ed.manual_model.view.area,
                        ),
                        (
                            crate::app::agent::ConnectFormField::ModelFilter,
                            ed.model_filter.view.area,
                        ),
                    ];
                    if let Some((f, _)) = fields.into_iter().find(|(_, r)| r.contains(x, y)) {
                        ed.focused = f;
                    }
                }
            }
            _ => {}
        }
    }

    /// 解析右上角悬浮 HUD 展开详情卡片内部的右键目标。
    fn resolve_pinned_hud_card_context(&self, x: f32, y: f32) -> Option<AgentMenuTarget> {
        if let Some(hit) = self.hits.agent.hit_at(x, y) {
            match hit {
                AgentHit::WorkerDetailOpen(idx)
                | AgentHit::ChildView(
                    crate::app::agent::subagent_view::ChildViewHit::OpenWorker(idx),
                ) => {
                    return Some(AgentMenuTarget::HudWorkers {
                        worker_idx: Some(idx),
                    });
                }
                AgentHit::ToolToggle(eid) => {
                    return Some(AgentMenuTarget::ToolCard { entry_id: eid });
                }
                AgentHit::ThreadSelect(idx) => {
                    return Some(AgentMenuTarget::ThreadRow { row_idx: idx });
                }
                _ => {}
            }
        }
        match self.agent.pinned_hud_tab {
            Some(3) => Some(AgentMenuTarget::HudGoal),
            Some(0) => Some(AgentMenuTarget::HudPlan),
            Some(2) => Some(AgentMenuTarget::HudWorkers { worker_idx: None }),
            _ => None,
        }
    }

    /// 将显式命中的 [`AgentHit`] 映射为精确的 [`AgentMenuTarget`]。
    fn resolve_agent_hit_context(
        &mut self,
        hit: AgentHit,
        x: f32,
        y: f32,
    ) -> Option<AgentMenuTarget> {
        match hit {
            AgentHit::Connect(crate::app::agent::ConnectHit::ToggleModel(pos))
                if let Some(AgentModal::Connect(st)) = self.agent.modal.as_ref()
                    && let Some(ed) = st.editor.as_ref()
                    && let Some(index) = ed.filtered_model_indices().get(pos)
                    && let Some(model) = ed.models.get(*index) =>
            {
                Some(AgentMenuTarget::ConnectModel(model.id.clone()))
            }
            // 1. 顶栏标签页与单会话标题胶囊
            AgentHit::AgentTab(idx) | AgentHit::AgentTabClose(idx) => Some(AgentMenuTarget::Tab {
                tab_idx: idx,
                single_mode: false,
            }),
            AgentHit::HeaderThreadSwitcher => {
                let tabs = self.agent_open_tabs();
                let active_idx = tabs.iter().position(|t| t.is_active).unwrap_or(0);
                Some(AgentMenuTarget::Tab {
                    tab_idx: active_idx,
                    single_mode: tabs.len() <= 1,
                })
            }

            // 2. 左侧边栏工作区、对话行与筛选输入
            AgentHit::SidebarProjectToggle => Some(AgentMenuTarget::Workspace { ws_idx: 0 }),
            AgentHit::SidebarWorkspaceToggle(wi) | AgentHit::SidebarWorkspaceNewThread(wi) => {
                Some(AgentMenuTarget::Workspace { ws_idx: wi })
            }
            AgentHit::ThreadSelect(idx)
            | AgentHit::ThreadClose(idx)
            | AgentHit::RecentResume(idx) => Some(AgentMenuTarget::ThreadRow { row_idx: idx }),
            AgentHit::SidebarFilterInput => {
                self.focus = Focus::Agent(AgentFocus::SidebarFilter);
                Some(AgentMenuTarget::InputField(AgentFocus::SidebarFilter))
            }

            // 3. 输入台顶栏环境胶囊、附件胶囊、粘贴折叠块、图片缩略图与输入框
            AgentHit::ComposerPickWorkspace => Some(AgentMenuTarget::ComposerWorkspace),
            AgentHit::ComposerGitBranch => Some(AgentMenuTarget::ComposerBranch),
            AgentHit::ComposerRemoveContext(idx) => Some(AgentMenuTarget::AttachedContext(idx)),
            AgentHit::ComposerExpandPaste(idx) | AgentHit::ComposerRemovePaste(idx) => {
                Some(AgentMenuTarget::PastedBlock(idx))
            }
            AgentHit::ComposerPreviewImage(idx) | AgentHit::ComposerRemoveImage(idx) => {
                Some(AgentMenuTarget::Image(AgentImageMenuSource::Composer(idx)))
            }
            AgentHit::HistoryEditPreviewImage(idx) | AgentHit::HistoryEditRemoveImage(idx) => Some(
                AgentMenuTarget::Image(AgentImageMenuSource::HistoryEdit(idx)),
            ),
            AgentHit::ComposerInput => {
                self.focus = Focus::Agent(AgentFocus::Composer);
                Some(AgentMenuTarget::InputField(AgentFocus::Composer))
            }
            AgentHit::HistoryEditInput => {
                self.focus = Focus::Agent(AgentFocus::HistoryEdit);
                Some(AgentMenuTarget::InputField(AgentFocus::HistoryEdit))
            }
            AgentHit::QueuedSteer(idx) | AgentHit::QueuedRemove(idx) => {
                Some(AgentMenuTarget::QueuedPrompt(idx))
            }

            // 4. 右上角悬浮 HUD 胶囊
            AgentHit::PinnedHudTab(3) | AgentHit::HeaderGoal | AgentHit::GoalTurnBadge(_) => {
                Some(AgentMenuTarget::HudGoal)
            }
            AgentHit::TogglePlan | AgentHit::PinnedHudTab(0) => Some(AgentMenuTarget::HudPlan),
            AgentHit::PinnedHudTab(2) => Some(AgentMenuTarget::HudWorkers { worker_idx: None }),
            AgentHit::WorkerDetailOpen(idx) => Some(AgentMenuTarget::HudWorkers {
                worker_idx: Some(idx),
            }),

            // 5. 时间线吸顶提问栏、用户气泡、图片、文件/Diff、代码块、工具、思考与报错卡
            AgentHit::StickyUserPrompt => Some(AgentMenuTarget::UserMessage {
                entry_id: self.hits.agent.sticky_prompt_entry_id.unwrap_or(0),
                from_sticky: true,
            }),
            AgentHit::UserImageOpen(eid, idx) => Some(AgentMenuTarget::Image(
                AgentImageMenuSource::UserBubble(eid, idx),
            )),
            AgentHit::ImagePreview(idx) => {
                Some(AgentMenuTarget::Image(AgentImageMenuSource::Inline(idx)))
            }
            AgentHit::ToolOpenFile(idx) => {
                let (path, line) = self.hits.agent.file_targets.get(idx)?.clone();
                Some(AgentMenuTarget::FileRef {
                    path,
                    line,
                    diff_idx: None,
                })
            }
            AgentHit::ToolOpenUrl(idx) => {
                let url = self.hits.agent.url_targets.get(idx)?.clone();
                let entry_id = self
                    .hits
                    .agent
                    .tool_rects
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                    .map(|&(_, eid)| eid);
                Some(AgentMenuTarget::WebLink { url, entry_id })
            }
            AgentHit::ToolDiffOpen(idx) => {
                let diff = self.hits.agent.tool_diffs.get(idx)?;
                Some(AgentMenuTarget::FileRef {
                    path: diff.path.clone(),
                    line: None,
                    diff_idx: Some(idx),
                })
            }
            AgentHit::CodeCopy(cid) | AgentHit::CodeInsert(cid) => {
                // 命令/CodeMode 工具卡上的复制按钮归属工具卡片，助手 Markdown 代码块归属助手正文
                if let Some(&(_, eid)) = self
                    .hits
                    .agent
                    .tool_rects
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(x, y))
                {
                    return Some(AgentMenuTarget::ToolCard { entry_id: eid });
                }
                self.focus = Focus::Agent(AgentFocus::Panel);
                let entry_id = self.assistant_entry_at(x, y).or(Some(cid >> 16));
                Some(AgentMenuTarget::AssistantText {
                    entry_id,
                    code_id: Some(cid),
                })
            }
            AgentHit::UserBubble(eid)
            | AgentHit::UserEdit(eid)
            | AgentHit::UserBubbleToggle(eid)
            | AgentHit::UserBubbleCopy(eid) => Some(AgentMenuTarget::UserMessage {
                entry_id: eid,
                from_sticky: false,
            }),
            AgentHit::ThoughtToggle(eid) | AgentHit::ThoughtCollapse(eid) => {
                Some(AgentMenuTarget::Thought { entry_id: eid })
            }
            AgentHit::ToolToggle(eid)
            | AgentHit::ToolCollapse(eid)
            | AgentHit::ToolOutputExpand(eid)
            | AgentHit::ToolOutputStep(eid)
            | AgentHit::ToolOutputPreview(eid)
            | AgentHit::ToolReadFullFile(eid) => Some(AgentMenuTarget::ToolCard { entry_id: eid }),
            AgentHit::NoticeCopy(eid) => Some(AgentMenuTarget::Notice {
                entry_id: eid,
                is_error: true,
            }),
            AgentHit::TurnWorkToggle(_)
            | AgentHit::ReadGroupToggle(_)
            | AgentHit::TurnChangesToggle(_)
            | AgentHit::PlanEntryToggle(_) => Some(AgentMenuTarget::TimelineBlank),
            _ => None,
        }
    }

    /// 解析时间线内容区主体几何缓存（无显式按钮命中时的回退判定）。
    fn resolve_timeline_body_context(&mut self, x: f32, y: f32) -> AgentMenuTarget {
        if let Some(&(_, eid, is_error)) = self
            .hits
            .agent
            .notice_rects
            .iter()
            .rev()
            .find(|(r, _, _)| r.contains(x, y))
        {
            return AgentMenuTarget::Notice {
                entry_id: eid,
                is_error,
            };
        }
        if let Some(&(_, eid)) = self
            .hits
            .agent
            .thought_rects
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
        {
            return AgentMenuTarget::Thought { entry_id: eid };
        }
        if let Some(&(_, eid)) = self
            .hits
            .agent
            .tool_rects
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
        {
            return AgentMenuTarget::ToolCard { entry_id: eid };
        }
        if let Some(&(_, cid)) = self
            .hits
            .agent
            .code_block_rects
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
        {
            self.focus = Focus::Agent(AgentFocus::Panel);
            let entry_id = self.assistant_entry_at(x, y).or(Some(cid >> 16));
            return AgentMenuTarget::AssistantText {
                entry_id,
                code_id: Some(cid),
            };
        }
        if let Some(eid) = self.assistant_entry_at(x, y) {
            self.focus = Focus::Agent(AgentFocus::Panel);
            return AgentMenuTarget::AssistantText {
                entry_id: Some(eid),
                code_id: None,
            };
        }
        if self.has_agent_text_selection() {
            self.focus = Focus::Agent(AgentFocus::Panel);
            let sel_entry = self.agent.text_selection.map(|s| s.head.entry_id);
            return AgentMenuTarget::AssistantText {
                entry_id: sel_entry,
                code_id: None,
            };
        }
        AgentMenuTarget::TimelineBlank
    }

    /// 查询坐标 `(x, y)` 命中的助手正文条目 ID。
    fn assistant_entry_at(&self, x: f32, y: f32) -> Option<u64> {
        self.assistant_text_pos_at(x, y, true)
            .map(|p| p.entry_id)
            .or_else(|| {
                self.hits
                    .agent
                    .assistant_boxes
                    .iter()
                    .rev()
                    .find(|b| b.rect.contains(x, y))
                    .map(|b| b.entry_id)
            })
    }
}
