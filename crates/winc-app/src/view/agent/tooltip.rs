//! 【Winc Agent】【原生悬停提示】统一承接 Agent 面板全部控件的动态悬停提示与快捷键标注，
//! 覆盖顶栏动作、上下文容量环精确 Token 明细、模型/模式/深度选择器与回复复制操作。

use cpui_render::Rect;

use crate::app::agent::AgentHit;
use crate::app::agent::usage_stats::UsageAction;
use crate::app::{App, Hover};
use winc_config::TokenUnit;
use winc_keymap::Action;
use winc_layout::with_key;

/// 返回鼠标当前悬停的 Agent 控件定位框与提示文案；无对应提示时返回 `None`。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - `(锚点矩形, 提示文本)`
pub(in crate::view) fn agent_tip(app: &App) -> Option<(Rect, String)> {
    let Hover::Agent(hit) = app.pointer.hover else {
        return None;
    };
    let rect = app.hits.agent.hit_rect(hit)?;
    let label = tooltip_text(app, hit)?;
    Some((rect, label))
}

/// 根据具体 `AgentHit` 生成带实时状态与快捷键的中文提示文案。
///
/// 参数:
/// - `app`: 应用状态
/// - `hit`: 命中的 Agent 控件枚举
///
/// 返回:
/// - 提示文案；无需显示提示时返回 `None`
fn tooltip_text(app: &App, hit: AgentHit) -> Option<String> {
    let text = match hit {
        AgentHit::Workspace(action) => action.tooltip(app),
        AgentHit::HeaderThreadSwitcher if app.active_agent_is_builtin() => {
            "切换对话、查看会话树和用量统计 (/sessions)".to_owned()
        }
        AgentHit::HeaderThreadSwitcher => "切换对话和查看用量统计 (/sessions)".to_owned(),
        AgentHit::AgentTab(idx) => {
            if let Some(tab) = app.agent_open_tabs().get(idx) {
                let badge = winc_agent::backend_display_badge(&tab.backend);
                if tab.is_active {
                    format!("当前标签：{}（{badge}）", tab.title)
                } else {
                    format!("切换到标签：{}（{badge}）", tab.title)
                }
            } else {
                "切换到此并行 Agent 标签".to_owned()
            }
        }
        AgentHit::AgentTabClose(_) | AgentHit::PickerItemClose(_) => {
            "关闭此 Agent 会话标签".to_owned()
        }
        AgentHit::PickerItemDelete(_) => "删除此历史会话".to_owned(),
        AgentHit::PickerItemSelect(_) => winc_i18n::t!("agent-session-select-hint").to_owned(),
        AgentHit::PickerSessionTree => "查看当前对话的历史与分支 (/tree)".to_owned(),
        AgentHit::PickerUsage => winc_i18n::t!("agent-usage-tip").to_owned(),
        AgentHit::PinnedHudTab(2) => "查看运行中的内置 Worker、子代理与后台任务".to_owned(),
        AgentHit::PinnedHudTab(3) => {
            if let Some(goal) = &app.agent.current_goal {
                let short: String = goal.objective.chars().take(90).collect();
                format!("{} · {short}", super::goal_status::rounds(goal))
            } else {
                "持续模式已开启，下一项普通任务将自动建立目标".to_owned()
            }
        }
        AgentHit::PickerItem(pos) => {
            let Some(crate::app::agent::AgentModal::ModelPicker(p)) = &app.agent.modal else {
                return None;
            };
            let item = p.items.get(*p.visible_model_indices().get(pos)?)?;
            item.tooltip_text()
        }
        AgentHit::ModelPicker(mp) => {
            use crate::app::agent::model_picker::{ModelGroupBy, ModelPickerHit, ModelPickerTab};
            let Some(crate::app::agent::AgentModal::ModelPicker(p)) = &app.agent.modal else {
                return None;
            };
            match mp {
                ModelPickerHit::GroupBy(ModelGroupBy::Provider) => {
                    "按已配置的供应商分组展示模型".to_owned()
                }
                ModelPickerHit::GroupBy(ModelGroupBy::Maker) => {
                    "按模型原厂（Anthropic / OpenAI / DeepSeek 等）分类展示".to_owned()
                }
                ModelPickerHit::Tab(ModelPickerTab::All) => {
                    "查看全部模型（可勾选或取消列表显示）".to_owned()
                }
                ModelPickerHit::Tab(ModelPickerTab::Shown) => {
                    "仅查看当前已勾选显示的模型".to_owned()
                }
                ModelPickerHit::Tab(ModelPickerTab::Order) => {
                    "拖拽或使用 Alt+↑/↓ 调整已显示模型的排列顺序".to_owned()
                }
                ModelPickerHit::RailAll => match p.group_by {
                    ModelGroupBy::Provider => "查看全部供应商下的模型".to_owned(),
                    ModelGroupBy::Maker => "查看全部厂商下的模型".to_owned(),
                },
                ModelPickerHit::RailAllCheck => {
                    let (_, _, all_free_shown, _) = p.total_counts();
                    if all_free_shown {
                        "隐藏全部非当前模型（需二次确认）".to_owned()
                    } else {
                        "显示全部已隐藏模型（需二次确认）".to_owned()
                    }
                }
                ModelPickerHit::RailGroup(idx) => {
                    let g = p.groups().get(idx)?;
                    let (shown, total, _, _) = p.group_counts(idx);
                    format!("{}（{shown}/{total}）", g.label)
                }
                ModelPickerHit::RailGroupCheck(idx) | ModelPickerHit::GroupToggleAll(idx) => {
                    let g = p.groups().get(idx)?;
                    let (_, _, all_free_shown, has_free) = p.group_counts(idx);
                    if !has_free {
                        format!("{}：当前模型使用中，无法隐藏", g.label)
                    } else if all_free_shown {
                        format!("{}：全部隐藏", g.label)
                    } else {
                        format!("{}：全部显示", g.label)
                    }
                }
                ModelPickerHit::GroupFold(idx) => {
                    let g = p.groups().get(idx)?;
                    format!("折叠或展开 {}", g.label)
                }
                ModelPickerHit::ModelCheck(pos) => {
                    let item = p.items.get(*p.visible_model_indices().get(pos)?)?;
                    if item.active {
                        "当前正在使用该模型，无法隐藏".to_owned()
                    } else if p.is_hidden(item) {
                        "勾选后在「已显示」模型列表中展示".to_owned()
                    } else {
                        "取消勾选后从「已显示」模型列表中隐藏".to_owned()
                    }
                }
                ModelPickerHit::OrderRow(pos) => {
                    let item = p.items.get(*p.ordered_shown_indices().get(pos)?)?;
                    format!("{} · 拖拽移动或按 Alt+↑/↓ 调整顺序", item.display_label())
                }
                ModelPickerHit::OrderMoveUp(_) => "上移一位 (Alt+↑)".to_owned(),
                ModelPickerHit::OrderMoveDown(_) => "下移一位 (Alt+↓)".to_owned(),
                ModelPickerHit::ToggleOnlyPicked => {
                    if p.only_picked {
                        "已开启：仅显示手动勾选的模型，后续新增模型默认保持隐藏".to_owned()
                    } else {
                        "已关闭：后续新增模型默认显示；开启后仅展示手动勾选的模型".to_owned()
                    }
                }
                ModelPickerHit::HideAll => "隐藏全部非当前模型（需点击两次确认）".to_owned(),
                ModelPickerHit::ShowAll => "恢复显示全部被隐藏的模型（需点击两次确认）".to_owned(),
                ModelPickerHit::ResetOrder => "清除自定义顺序，恢复默认智能排序".to_owned(),
            }
        }
        AgentHit::Connect(ch) => {
            use crate::app::agent::connect::presets::{
                KeyPillStatus, PROVIDER_PRESETS, key_pill_status,
            };
            use crate::app::agent::connect::{ConnectHit, EditorModelFilter};
            let Some(crate::app::agent::AgentModal::Connect(st)) = &app.agent.modal else {
                return None;
            };
            match ch {
                ConnectHit::PickPreset(idx) => {
                    let preset = PROVIDER_PRESETS.get(idx)?;
                    let added = if st.is_preset_added(preset.id) {
                        "已添加 · 点击编辑配置"
                    } else if preset.no_key {
                        "本机服务 · 默认免密钥"
                    } else {
                        "点击快速接入"
                    };
                    format!("{} · {}\n{} · {added}", preset.name, preset.note, preset.base_url)
                }
                ConnectHit::EditProvider(idx) => {
                    let rec = st.snapshot.providers.get(idx)?;
                    let key_desc = match key_pill_status(rec) {
                        KeyPillStatus::Set(masked) => format!("密钥 {masked}"),
                        KeyPillStatus::NoKey => "免密钥".to_owned(),
                        KeyPillStatus::Missing => "未配置密钥".to_owned(),
                    };
                    format!(
                        "{}（{} 个模型 · {key_desc}）\n点击编辑配置",
                        rec.base_url,
                        rec.models.len()
                    )
                }
                ConnectHit::ActivateProvider(idx) => {
                    let rec = st.snapshot.providers.get(idx)?;
                    if rec.is_default_provider && app.active_agent_backend_id() == "builtin" {
                        format!("当前默认路由供应商：{}", rec.id)
                    } else {
                        format!("切换当前会话与默认启动路由至 {}", rec.id)
                    }
                }
                ConnectHit::CopyModelSettingsId => {
                    let settings = st.editor.as_ref()?.model_settings.as_ref()?;
                    format!("{}\n点击复制模型 ID", settings.model_id)
                }
                ConnectHit::ToggleModel(pos) => {
                    let ed = st.editor.as_ref()?;
                    let orig = *ed.filtered_model_indices().get(pos)?;
                    provider_model_tip(ed.models.get(orig)?)
                }
                ConnectHit::SetModelFilterMode(EditorModelFilter::All) => {
                    "显示全部可用模型（含未勾选）".to_owned()
                }
                ConnectHit::SetModelFilterMode(EditorModelFilter::Selected) => {
                    "仅查看当前已勾选的模型".to_owned()
                }
                ConnectHit::ExpandAllModels => "展开其余未显示的模型芯片".to_owned(),
                ConnectHit::FetchModels => {
                    "请求供应商 /models 接口自动获取模型清单并匹配能力元信息".to_owned()
                }
                ConnectHit::TestConnection => {
                    "向已选或首个模型发送最小测试请求，校验地址、协议与密钥连通性".to_owned()
                }
                ConnectHit::OpenCustomEditor | ConnectHit::OpenCustomWithQuery => {
                    "手动填写任意 OpenAI / Responses / Anthropic / Gemini 兼容服务".to_owned()
                }
                _ => return None,
            }
        }
        AgentHit::PickerBackendTab(i) => {
            let Some(crate::app::agent::AgentModal::ModelPicker(p)) = &app.agent.modal else {
                return None;
            };
            let tab = p.route_tabs.get(i)?;
            if tab.is_local_provider {
                "切换到本地供应商内核".to_owned()
            } else {
                format!("切换后端 · {}", tab.label)
            }
        }
        AgentHit::PickerContextToggle => app.agent_model_context_limit_view()?.summary_label,
        AgentHit::PickerEffortOption(i) => {
            let opt = app.agent.config_options.iter().find(|c| c.id == "thought_level" || c.category == "thought_level")?;
            format!("思考强度 · {}", opt.options.get(i)?.name)
        }
        AgentHit::PickerAddProvider => "管理本地供应商与 ACP 路由 (/connect · /acp config)".to_owned(),
        AgentHit::PickerAddWorkspace => "浏览本地文件夹并在该工作区新建对话".to_owned(),
        AgentHit::PickerContextOption(opt_idx) => {
            let opt = crate::app::agent::model_context::find_context_limit_option(
                &app.agent.config_options,
            )?;
            let choice = opt.options.get(opt_idx)?;
            if !choice.description.trim().is_empty() {
                format!("上下文上限 {}：{}", choice.name, choice.description)
            } else {
                format!("设置上下文上限为 {}", choice.name)
            }
        }
        AgentHit::PickerContextCustomToggle => {
            "输入自定义上下文上限（支持 128k、256k、1m 或 max）".to_owned()
        }
        AgentHit::InspectorCopy => "复制当前审查页全文".to_owned(),
        AgentHit::HeaderPersonalHub => {
            if app.agent.personal_inbox_pending > 0 {
                format!(
                    "Personal Bots 与 Needs You（{} 条待处理，/inbox）",
                    app.agent.personal_inbox_pending
                )
            } else {
                "Personal Bots、Needs You 与 Up Next 控制中心 (/bots)".to_owned()
            }
        }
        AgentHit::ChildView(crate::app::agent::subagent_view::ChildViewHit::OpenWorktreeInIde) => {
            "在 Winc 编辑器、差异视图与终端中一键接管此 Worker 的隔离 Git Worktree".to_owned()
        }
        AgentHit::HeaderNewThread => with_key(
            winc_i18n::t!("agent-menu-new-thread"),
            Some(Action::NewAgentThread),
        ),
        AgentHit::PermissionOption(idx) => {
            let perm = app.agent.permission.as_ref()?;
            let opt = perm.req.options.get(idx)?;
            format!("{}（快捷键 {}）", opt.name, idx + 1)
        }
        AgentHit::ElicitationOption(_) | AgentHit::ElicitationSubmit => {
            let el = app.agent.elicitation.as_ref()?;
            if !el.is_review() { return None; }
            el.current_field()?.title.clone()
        }
        AgentHit::Usage(UsageAction::Refresh) => winc_i18n::t!("agent-usage-refresh").to_owned(),
        AgentHit::Usage(UsageAction::Back) => winc_i18n::t!("agent-usage-back-tip").to_owned(),
        AgentHit::Usage(UsageAction::Unit(TokenUnit::Chinese)) => {
            winc_i18n::t!("agent-usage-unit-chinese").to_owned()
        }
        AgentHit::Usage(UsageAction::Unit(TokenUnit::International)) => {
            winc_i18n::t!("agent-usage-unit-international").to_owned()
        }
        AgentHit::Usage(UsageAction::Expand(index)) => {
            let page = app.agent.workspace_ui.usage.as_ref()?;
            let report = page.loader.snapshot.as_ref()?.report(page.period);
            let row = page.group.rows(report).get(index)?;
            if row.model.is_empty() {
                row.provider.clone()
            } else {
                format!("{}  /  {}", row.model, row.provider)
            }
        }
        AgentHit::HeaderGoal | AgentHit::GoalTurnBadge(_) => {
            if let Some(goal) = &app.agent.current_goal {
                format!("长程目标：{}", goal.objective)
            } else {
                "设定长程自治目标 (/goal)".to_owned()
            }
        }
        AgentHit::HeaderDockSide => {
            if app.agent.dock_left {
                "切换 Agent 至右侧停靠".to_owned()
            } else {
                "切换 Agent 至左侧停靠".to_owned()
            }
        }
        AgentHit::HideWelcomeEditor => "隐藏空欢迎面板，由 Agent 占满工作区（打开任意文件自动恢复编辑区）".to_owned(),
        AgentHit::HeaderShowWelcome => "恢复显示欢迎/编辑面板".to_owned(),
        AgentHit::HeaderClose => with_key("收起 Agent 面板", Some(Action::ToggleAgent)),
        AgentHit::HeaderAutoFollow => "滚动到底部并恢复自动跟随".to_owned(),
        AgentHit::StickyUserPrompt => {
            if let Some(full) = app.hits.agent.sticky_prompt_text.as_deref() {
                format!("{full}（点击跳回原消息）")
            } else {
                "点击跳回该条用户消息".to_owned()
            }
        }
        AgentHit::StickyFoldCollapse => app
            .hits
            .agent
            .sticky_fold
            .as_ref()
            .map(|t| t.tooltip.clone())
            .unwrap_or_else(|| "点击收起当前展开内容并返回顶部".to_owned()),
        AgentHit::SidebarAddWorkspace => winc_i18n::t!("agent-sidebar-add-project").to_owned(),
        AgentHit::SidebarFilterClear => winc_i18n::t!("agent-sidebar-clear-search").to_owned(),
        AgentHit::SidebarProjectToggle | AgentHit::SidebarWorkspaceToggle(_) => {
            let index = match hit {
                AgentHit::SidebarWorkspaceToggle(i) => i,
                _ => 0,
            };
            app.agent_workspace_items()
                .get(index)?
                .path
                .display()
                .to_string()
        }
        AgentHit::SidebarDeleteSelected => {
            winc_i18n::t!("agent-session-delete-selected").to_owned()
        }
        AgentHit::SidebarClearSelection => {
            winc_i18n::t!("agent-session-cancel-selection").to_owned()
        }
        AgentHit::SidebarBackendFilter(slot) => {
            use crate::app::agent::sidebar_filter::SourceFilter;
            let source = SourceFilter::from_slot(slot)?;
            match source {
                SourceFilter::All => winc_i18n::t!("agent-sidebar-all-tip").to_owned(),
                SourceFilter::Acp => winc_i18n::t!("agent-sidebar-acp-tip").to_owned(),
                SourceFilter::Backend(_) => {
                    winc_i18n::t!("agent-sidebar-backend-tip", source = source.label())
                }
            }
        }
        AgentHit::SidebarWorkspaceNewThread(_) => {
            winc_i18n::t!("agent-menu-new-thread-in-ws").to_owned()
        }
        AgentHit::ComposerPickWorkspace => "选择工作区并在指定工作区新建对话".to_owned(),
        AgentHit::ComposerGitBranch => {
            let br = app.agent_active_git_branch()?;
            if br.detached {
                format!("Git 分离头指针：{}", br.label)
            } else if br.is_worktree {
                format!("当前 Git 分支：{}（Worktree）", br.label)
            } else {
                format!("当前 Git 分支：{}", br.label)
            }
        }
        AgentHit::ComposerCodeMode => {
            let mode = crate::app::agent::codemode_panel::tool_mode_label_zh(
                app.current_agent_code_mode(),
            );
            format!("Code Mode 当前状态：{mode}（点击配置 /codemode）")
        }
        AgentHit::ToolOutputExpand(_) => "全部展开或收起工具预览内容".to_owned(),
        AgentHit::ToolOutputStep(_) => "继续增量展开更多行".to_owned(),
        AgentHit::ToolOutputPreview(_) => "退回少量预览（仅展示前 16 行）".to_owned(),
        AgentHit::ToolReadFullFile(_) => "加载并查看本地完整文件内容".to_owned(),
        AgentHit::ToolCollapse(_) => "收起工具卡片".to_owned(),
        AgentHit::ThoughtCollapse(_) => "收起展开的长思考过程".to_owned(),
        AgentHit::TurnChangesToggle(_) => "展开或收起本轮改动文件清单".to_owned(),
        AgentHit::TurnWorkToggle(turn_id) => {
            if app.agent.fold_state.is_turn_work_expanded(turn_id) {
                "收起本轮最终答复前的工作过程".to_owned()
            } else {
                "展开查看本轮最终答复前的思考、工具与中间内容".to_owned()
            }
        }
        AgentHit::ToolOpenFile(idx) => match app.hits.agent.file_targets.get(idx) {
            Some((path, Some(line))) => format!("打开文件：{path}:{line}"),
            Some((path, None)) => format!("打开路径：{path}"),
            None => "打开目标路径".to_owned(),
        },
        AgentHit::ToolOpenUrl(idx) => match app.hits.agent.url_targets.get(idx) {
            Some(url) => format!("在浏览器中打开：{url}"),
            None => "在浏览器中打开网页".to_owned(),
        },
        AgentHit::PlanEntryToggle(_) => "展开或收起该步骤快照的完整任务列表".to_owned(),
        AgentHit::TreeToggleAllTools => "切换是否显示全部工具调用节点".to_owned(),
        AgentHit::ThreadSelect(_) | AgentHit::RecentResume(_) => {
            let (target, tip) = app.hits.agent.thread_tip.as_ref()?;
            (*target == hit).then(|| tip.clone())?
        }
        AgentHit::ThreadClose(_) => winc_i18n::t!("agent-sidebar-close-tab").to_owned(),
        AgentHit::NoticeCopy(_) => "复制错误信息".to_owned(),
        AgentHit::CodeCopy(_) => "复制代码到剪贴板".to_owned(),
        AgentHit::CodeInsert(_) => "插入当前焦点编辑器光标处".to_owned(),
        AgentHit::ComposerAttachContext => "打开系统文件选择器，上传文件或图片".to_owned(),
        AgentHit::ComposerExpandToggle => {
            if app.agent.composer_expanded {
                "收起输入区至常规高度".to_owned()
            } else {
                "展开输入区以便编辑长内容".to_owned()
            }
        }
        AgentHit::ComposerExpandPaste(idx) => {
            if let Some(blk) = app.agent.pasted_blocks.get(idx) {
                let preview = blk.preview_line();
                if preview.is_empty() {
                    format!("点击展开已折叠内容（{} 行 / {} 字）", blk.line_count, blk.char_count)
                } else {
                    format!(
                        "点击展开编辑（{} 行 / {} 字）：{preview}",
                        blk.line_count, blk.char_count
                    )
                }
            } else {
                "点击展开大段粘贴内容".to_owned()
            }
        }
        AgentHit::ComposerRemovePaste(_) => "移除该段大文本粘贴内容".to_owned(),
        AgentHit::UserBubbleToggle(entry_id) => {
            if app.agent.fold_state.is_user_bubble_expanded(entry_id) {
                "收起长用户消息气泡".to_owned()
            } else {
                "展开查看完整用户消息内容".to_owned()
            }
        }
        AgentHit::UserBubbleCopy(_) => "复制完整用户消息原文".to_owned(),
        AgentHit::ComposerPreviewImage(idx) => {
            if let Some(img) = app.agent.attached_images.get(idx) {
                format!("点击查看原图 · {}", img.label)
            } else {
                "点击查看原图".to_owned()
            }
        }
        AgentHit::ComposerRemoveImage(idx) => {
            if let Some(img) = app.agent.attached_images.get(idx) {
                format!("移除 {} 及输入框占位文本", img.label)
            } else {
                "移除此图片".to_owned()
            }
        }
        AgentHit::UserImageOpen(_, _) => "点击查看大图（支持拖动、缩放与旋转）".to_owned(),
        AgentHit::ImageViewer(act) => match act {
            crate::app::agent::image_viewer::ImageViewerHit::RotateLeft => {
                "逆时针旋转 90° (Shift+R)".to_owned()
            }
            crate::app::agent::image_viewer::ImageViewerHit::RotateRight => {
                "顺时针旋转 90° (R)".to_owned()
            }
            crate::app::agent::image_viewer::ImageViewerHit::ZoomOut => "缩小 (-)".to_owned(),
            crate::app::agent::image_viewer::ImageViewerHit::ZoomIn => "放大 (+)".to_owned(),
            crate::app::agent::image_viewer::ImageViewerHit::ResetFit => {
                "恢复适配窗口 (0)".to_owned()
            }
            crate::app::agent::image_viewer::ImageViewerHit::ActualSize => {
                "1:1 原始像素尺寸 (1)".to_owned()
            }
            crate::app::agent::image_viewer::ImageViewerHit::OpenExternal => {
                "使用系统默认看图器打开".to_owned()
            }
            crate::app::agent::image_viewer::ImageViewerHit::Stage => String::new(),
        },
        AgentHit::ComposerPickMode => {
            let label = app.agent_mode_label();
            format!("切换执行权限模式（当前：{label}）")
        }
        AgentHit::ComposerPickModel => {
            let route = if app.active_agent_backend_id() == "builtin" { "本地供应商 · " } else { "ACP/" };
            format!("切换路由与模型（当前路由：{route}{}）", app.current_agent_composer_model_label())
        }
        AgentHit::ComposerPickEffort => match app.current_agent_effort_label() {
            Some(eff) => format!("调整推理思考深度（当前：{eff}）"),
            None => "调整推理思考深度 (/effort)".to_owned(),
        },
        AgentHit::ComposerContextMeter => {
            let used = app.agent.transcript.context_used;
            let win = app.agent.transcript.context_window;
            if win == 0 {
                return None;
            }
            let pct = ((used as f64 / win as f64) * 100.0)
                .clamp(0.0, 100.0)
                .round() as u32;
            format!(
                "上下文容量：{} / {} tokens ({pct}%) · 点击查看分布详情",
                format_compact_tokens(used),
                format_compact_tokens(win)
            )
        }
        AgentHit::ContextTile(idx) => {
            app.hits
                .agent
                .context_tile_tips
                .get(idx)
                .map(|(_, _, tip)| tip.clone())?
        }
        AgentHit::ContextRow(idx) => {
            if let Some(crate::app::agent::AgentModal::Context(ctx)) = &app.agent.modal
                && let Some(item) = ctx.snapshot.items.get(idx)
            {
                format!(
                    "{} · {}（{}）· 点击查看详细内容",
                    item.name,
                    crate::app::agent::context_window::format_ctx_tokens(item.tokens),
                    item.category.label()
                )
            } else {
                "点击查看详细内容".to_owned()
            }
        }
        AgentHit::ContextDetail(act) => match act {
            crate::app::agent::context_detail::ContextDetailHit::Back => {
                "返回上下文窗口总览 (Esc)".to_owned()
            }
            crate::app::agent::context_detail::ContextDetailHit::CopyAll => {
                "复制当前详情页完整内容".to_owned()
            }
            crate::app::agent::context_detail::ContextDetailHit::CopyPiece(..) => {
                "复制该段完整正文".to_owned()
            }
            crate::app::agent::context_detail::ContextDetailHit::ShowCategoryAll => {
                "切换查看该分类下全部条目".to_owned()
            }
            crate::app::agent::context_detail::ContextDetailHit::OpenCategory(cat) => {
                format!("点击查看「{}」详细内容", cat.label())
            }
            crate::app::agent::context_detail::ContextDetailHit::CollapseStickyEntry(_) => {
                "点击收起当前展开片段并返回顶部".to_owned()
            }
            _ => return None,
        },
        AgentHit::ContextViewMode(is_grid) => {
            if is_grid {
                "切换为 400 格单元网格占比视图".to_owned()
            } else {
                "切换为 Treemap 分类区块视图".to_owned()
            }
        }
        AgentHit::ComposerSubmit => {
            if app.agent.busy {
                "发送即时插话引导 (Steer)".to_owned()
            } else {
                "发送消息 (Enter)".to_owned()
            }
        }
        AgentHit::ComposerStop => "中断当前模型执行 (Esc)".to_owned(),
        AgentHit::ComposerBackground => "将当前会话运行中的搜索和命令转到后台，完成后通知 (/bg-tools)".to_owned(),
        AgentHit::UserEdit(_) => "编辑此历史消息并切换分支重发".to_owned(),
        AgentHit::HistoryEditAttach => "上传文件或图片到本条消息".to_owned(),
        AgentHit::HistoryEditPreviewImage(_) => "点击查看原图".to_owned(),
        AgentHit::HistoryEditRemoveImage(_) => "移除该图片及其占位文本".to_owned(),
        AgentHit::HistoryEditCancel => "取消编辑 (Esc)".to_owned(),
        AgentHit::HistoryEditSubmit => "切换分支节点并发送新消息 (Enter)".to_owned(),
        AgentHit::Btw(act) => match act {
            crate::app::agent::btw_panel::BtwHit::Copy => "复制当前旁路追问回答正文".to_owned(),
            crate::app::agent::btw_panel::BtwHit::Stop => {
                "中止当前旁路追问（不影响运行中的主回合）".to_owned()
            }
            _ => return None,
        },
        AgentHit::ChildView(act) => match act {
            crate::app::agent::subagent_view::ChildViewHit::Back => {
                "退出子 Agent 视图并返回主会话 (Esc)".to_owned()
            }
            crate::app::agent::subagent_view::ChildViewHit::OpenWorker(_) => {
                "切换至该托管 Worker 的实时工作渲染视图".to_owned()
            }
            crate::app::agent::subagent_view::ChildViewHit::OpenSubagent(_) => {
                "切换至该子代理的工作渲染视图".to_owned()
            }
            crate::app::agent::subagent_view::ChildViewHit::OpenWorkerDetail => {
                "打开 Worker 元信息与 Worktree 控制摘要".to_owned()
            }
            _ => return None,
        },
        _ => return None,
    };
    Some(text)
}

/// 【Winc Agent】【模型悬停详情】按供应商返回的 model 生成提示，未提供的容量和协议不占行。
fn provider_model_tip(model: &winc_agent::kernel::discovery::DiscoveredModel) -> String {
    use crate::app::agent::connect::{
        model_settings::thinking_level_label, presets::protocol_short_label,
    };
    use crate::app::agent::model_picker::infer_maker;
    use winc_agent::kernel::discovery::ProtocolChoice;

    // 1. 【Winc Agent】【模型识别】优先显示能区分同名模型的原始标识
    let name = model.name.trim();
    let id = model.id.trim();
    let mut lines = Vec::new();
    if !name.is_empty() && name != id {
        lines.push(format!("模型名称：{name}"));
    }
    if !id.is_empty() {
        lines.push(format!("模型 ID：{id}"));
    }
    let (key, maker) = infer_maker(id, name);
    if !key.is_empty() {
        lines.push(format!("模型厂商：{maker}"));
    }

    // 2. 【Winc Agent】【模型能力】按实际 Token 数显示，避免缺失值或不足一千的数值显示为零
    let mut limits = Vec::new();
    if model.context_window > 0 {
        limits.push(format!("上下文窗口 {} Token", model.context_window));
    }
    if model.max_tokens > 0 {
        limits.push(format!("最大输出 {} Token", model.max_tokens));
    }
    if !limits.is_empty() {
        lines.push(limits.join(" · "));
    }
    let mut capabilities = Vec::new();
    if let Some(api) = model.api {
        capabilities.push(protocol_short_label(ProtocolChoice::from_wire_api(api)).to_owned());
    }
    if model.supports_images {
        capabilities.push("图片输入".to_owned());
    }
    if model.reasoning {
        let levels = model
            .thinking_levels
            .iter()
            .copied()
            .map(thinking_level_label)
            .collect::<Vec<_>>();
        capabilities.push(if levels.is_empty() {
            "推理".to_owned()
        } else {
            format!("推理（{}）", levels.join("、"))
        });
    }
    if model.is_non_chat {
        capabilities.push("非对话".to_owned());
    }
    if !capabilities.is_empty() {
        lines.push(capabilities.join(" · "));
    }
    let action = if model.selected {
        "已勾选 · 点击取消"
    } else {
        "未勾选 · 点击加入"
    };
    lines.push(format!("{action} · 右键选择「模型高级设置」"));
    lines.join("\n")
}

/// 将 Token 数格式化为易读紧凑文本（如 `42.0k`、`1.0M`）。
fn format_compact_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}k", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}
