//! 本帧绘制时记录的 Agent 区域命中目标，供鼠标点击、悬停和滚轮转发使用。
//!
//! 全部类型均为 `Copy` 轻量枚举（或通过数组下标索引附加数据），每帧绘制前在 [`Hits::clear`] 清空。

use std::sync::Arc;

use cpui_render::Rect;

use super::acp_panel::AcpConfigHit;
use super::btw_panel::BtwHit;
use super::codemode_panel::CodeModeHit;
use super::connect::ConnectHit;
use super::context_detail::ContextDetailHit;
use super::image_viewer::ImageViewerHit;
use super::memory_panel::MemoryModalHit;
use super::model_picker::ModelPickerHit;
use super::personal_panel::PersonalHit;
use super::prompt_config_panel::PromptConfigHit;
use super::subagent_view::ChildViewHit;

/// Agent 界面中的可点击与可悬停控件标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentHit {
    /// 顶栏多标签：切换到第 `idx` 个打开的 Agent 会话标签。
    AgentTab(usize),
    /// 顶栏多标签：关闭第 `idx` 个 Agent 会话标签。
    AgentTabClose(usize),
    /// 顶部标题栏按钮：切换会话列表下拉或跳转选择器。
    HeaderThreadSwitcher,
    /// 顶部新建会话按钮（`+`）。
    HeaderNewThread,
    /// 顶部打开 `/tree` 会话树。
    HeaderTree,
    /// 顶部打开 Personal Bots 与全局 `Needs You` 异步控制中心。
    HeaderPersonalHub,
    /// 打开 `/goal` 长程目标控制弹窗（位于右上角悬浮 HUD）。
    HeaderGoal,
    /// 切换 Cursor 右侧/左侧分栏停靠方向。
    HeaderDockSide,
    /// 【Winc Agent】【工作区】模式切换、导航和当前 Bot 的事项操作
    Workspace(super::workspace_mode::WorkspaceAction),
    /// 在空欢迎页顶栏点击隐藏空欢迎面板（让 Agent 占满工作列）。
    HideWelcomeEditor,
    /// 在 Agent 顶栏点击恢复显示被隐藏的欢迎/编辑面板。
    HeaderShowWelcome,
    /// 收起 Agent 停靠栏。
    HeaderClose,
    /// 切换新消息自动滚到底部。
    HeaderAutoFollow,
    /// 左侧用户消息跳转刻度轨道第 `idx` 轮标记（悬停弹出摘要卡，点击平滑滚动跳转）。
    OverviewTick(usize),
    /// 时间线顶部悬浮的最近一条已滚出用户消息条（点击平滑跳回该消息）。
    StickyUserPrompt,
    /// 时间线顶部悬浮的超长展开块粘滞标题栏（点击就地收起并锚定回标题原位）。
    StickyFoldCollapse,
    /// 在左侧线程栏 / 侧栏中选择第 `idx` 个并行线程槽位。
    ThreadSelect(usize),
    /// 在左侧线程栏 / 侧栏中关闭第 `idx` 个线程槽位。
    ThreadClose(usize),
    /// 恢复第 `idx` 个历史会话。
    RecentResume(usize),
    /// 聚焦侧栏/线程栏筛选输入框。
    SidebarFilterInput,
    /// 清空侧栏/线程栏筛选输入框。
    SidebarFilterClear,
    /// 侧栏：按后端来源筛选会话列表（`0=全部, 1=内置, 2=AGY, 3=Codex, 4=Claude`）。
    SidebarBackendFilter(u8),
    /// 侧栏：在「项目」分节头点击 `+` 加入新的工作区目录。
    SidebarAddWorkspace,
    /// 侧栏：折叠/展开第 `idx` 个工作区分组。
    SidebarWorkspaceToggle(usize),
    /// 侧栏：在第 `idx` 个工作区下快速新建对话。
    SidebarWorkspaceNewThread(usize),
    /// 侧栏：展开/收起第 `idx` 个工作区的全部历史对话。
    SidebarWorkspaceShowMore(usize),
    /// 侧栏：折叠/展开当前项目对话分组。
    SidebarProjectToggle,
    /// 侧栏：展开/收起当前项目更多历史对话。
    SidebarShowMore,
    /// 侧栏：折叠/展开「其他对话」分组。
    SidebarChatsToggle,
    /// 右上角悬浮状态栏胶囊切换：`0`=计划、`1`=改动文件、`2`=子代理与后台任务。
    PinnedHudTab(u8),
    /// 折叠或展开置顶 Plan / Todo 任务清单条。
    TogglePlan,
    /// 折叠或展开置顶 Changed Files 条（兼容历史交互入口）。
    #[allow(dead_code)]
    ToggleFilesStrip,
    /// 折叠或展开时间线中第 `item_id` 条思考块。
    ThoughtToggle(u64),
    /// 收起时间线中第 `item_id` 条超长展开思考块的底部快捷按钮。
    ThoughtCollapse(u64),
    /// 折叠或展开时间线中第 `item_id` 条工具块。
    ToolToggle(u64),
    /// 收起展开工具卡片的底部独立快捷操作（避免与顶部标题栏悬停态联动）。
    ToolCollapse(u64),
    /// 展开或收起时间线中第 `item_id` 条工具卡片的完整长输出（突破默认少量预览）。
    ToolOutputExpand(u64),
    /// 为读取/搜索工具卡片增量多展开一步（如 `+40 行`）。
    ToolOutputStep(u64),
    /// 将全量展开的读取/搜索工具卡片退回为少量预览（仅看前 16 行）。
    ToolOutputPreview(u64),
    /// 切换局部读取卡片为查看本地完整文件内容。
    ToolReadFullFile(u64),
    /// 展开或收起回合末尾「已改动 N 个文件」改动汇总列表卡片。
    TurnChangesToggle(u64),
    /// 展开或收起已完成回合最终答复前的全部工作过程（`worked 22s` 折叠条）。
    TurnWorkToggle(u64),
    /// 时间线中长程目标（Goal）每轮起点胶囊（点击打开 `/goal` 管理弹窗）。
    GoalTurnBadge(u64),
    /// 展开或收起时间线中第 `entry_id` 条内联计划更新行的完整步骤清单。
    PlanEntryToggle(u64),
    /// 折叠或展开时间线中第 `group_id` 组批量只读探索摘要。
    ReadGroupToggle(u64),
    /// 点击时间线中第 `diff_idx` 条工具差异打开原生标签对比。
    ToolDiffOpen(usize),
    /// 点击读取/探索工具卡片中的第 `file_idx` 项打开本地文件（可选定位行号）。
    ToolOpenFile(usize),
    /// 点击网络搜索或工具卡片中的第 `url_idx` 条网页链接，使用系统默认浏览器打开。
    ToolOpenUrl(usize),
    /// 复制时间线内第 `code_id` 个代码块。
    CodeCopy(u64),
    /// 将第 `code_id` 个代码块插入当前焦点编辑器。
    CodeInsert(u64),
    /// 复制时间线内第 `entry_id` 条错误提示正文。
    NoticeCopy(u64),
    /// 点击时间线内第 `image_idx` 张内联图片。
    ImagePreview(usize),
    /// 删除第 `idx` 条待发排队消息。
    QueuedRemove(usize),
    /// 将第 `idx` 条待发排队消息立即插话（Steer）发送。
    QueuedSteer(usize),
    /// 空状态卡片上的「连接模型 / 启动配置」行动按钮。
    EmptyConnectCta,
    /// 空状态快捷起始提示按钮 `idx`。
    EmptyStarter(usize),
    /// 权限审批抽屉第 `idx` 个决策选项。
    PermissionOption(usize),
    /// 切换权限审批详情到指定页，页码从零开始。
    PermissionPage(usize),
    /// `ask_user` 提问表单中选中第 `idx` 个选项。
    ElicitationOption(usize),
    /// 聚焦 `ask_user` 自定义输入文本框。
    ElicitationCustomInput,
    /// `ask_user` 按题号切换，末位为核对页。
    QuestionStep(usize),
    /// 跳过当前可选题。
    QuestionSkip,
    /// 提交 `ask_user` 表单。
    ElicitationSubmit,
    /// 取消 `ask_user` 表单。
    ElicitationCancel,
    /// 聚焦多行对话框输入器。
    ComposerInput,
    /// 切换多行输入区临时展开/收起高度。
    ComposerExpandToggle,
    /// 点击输入台第 `idx` 个大段粘贴折叠胶囊，原地还原为可编辑正文。
    ComposerExpandPaste(usize),
    /// 点击输入台第 `idx` 个大段粘贴折叠胶囊右侧 `×`，连同正文占位一并移除。
    ComposerRemovePaste(usize),
    /// 点击输入台 `+` 打开系统文件选择器上传文件或图片。
    ComposerAttachContext,
    /// 移除第 `idx` 个已附加编辑器上下文胶囊。
    ComposerRemoveContext(usize),
    /// 点击输入台第 `idx` 张待发送图片缩略图打开查看原图。
    ComposerPreviewImage(usize),
    /// 点击缩略图右上角关闭按钮移除第 `idx` 张待发送图片及其占位文本。
    ComposerRemoveImage(usize),
    /// 点击用户消息气泡中 `entry_id` 的第 `idx` 张图片打开查看原图。
    UserImageOpen(u64, usize),
    /// 悬停在用户消息气泡或下方操作栏。
    UserBubble(u64),
    /// 点击历史用户消息旁的编辑图标，原地展开复用输入台样式的编辑卡片。
    UserEdit(u64),
    /// 展开或收起长用户消息气泡全文（默认超过 8 行时折叠展示前 6 行）。
    UserBubbleToggle(u64),
    /// 复制用户消息的完整原文，包括折叠部分。
    UserBubbleCopy(u64),
    /// 点击历史用户消息就地编辑卡片的多行输入区。
    HistoryEditInput,
    /// 点击历史用户消息编辑卡片左下角 `+` 打开系统文件选择器附加文件或图片。
    HistoryEditAttach,
    /// 点击历史用户消息编辑卡片中第 `idx` 张图片缩略图查看原图。
    HistoryEditPreviewImage(usize),
    /// 点击历史用户消息编辑卡片中第 `idx` 张图片右上角 `×` 移除图片与占位文本。
    HistoryEditRemoveImage(usize),
    /// 取消历史用户消息就地编辑。
    HistoryEditCancel,
    /// 提交历史用户消息编辑：切换分支节点至该轮父节点并发送新消息。
    HistoryEditSubmit,
    /// 打开输入台顶部工作区切换器。
    ComposerPickWorkspace,
    /// 输入台顶条 Git 当前分支信息展示项（悬停查看完整分支名）。
    ComposerGitBranch,
    /// 输入台顶条 Code Mode 活跃状态徽标（点击打开 `/codemode` 配置弹窗）。
    ComposerCodeMode,
    /// 打开执行模式选择器（`/mode`）。
    ComposerPickMode,
    /// 打开模型选择器（`/model`）。
    ComposerPickModel,
    /// 打开思考深度选择器（`/effort`）。
    ComposerPickEffort,
    /// 输入台环形上下文容量指示器（悬停显示精确 Token 明细，点击弹出提示）。
    ComposerContextMeter,
    /// 提交输入消息或发送即时插话（Steer）。
    ComposerSubmit,
    /// 停止当前正在执行的回合。
    ComposerStop,
    /// 将当前会话中可移交的工具转到后台。
    ComposerBackground,
    /// 选中补全弹窗中的第 `idx` 项。
    CompletionItem(usize),
    /// 点击模态框半透明遮罩（可关闭类模态）。
    ModalBackdrop,
    /// 关闭当前模态框。
    ModalClose,
    /// `/connect` 与统一接入路由面板交互控件动作。
    Connect(ConnectHit),
    /// 通用选择器第 `idx` 行。
    PickerItem(usize),
    /// 会话选择器中第 `idx` 行右侧关闭按钮（关闭对应已打开的 Agent 标签）。
    PickerItemClose(usize),
    /// 会话选择器中第 idx 行右侧删除按钮（删除对应未激活的历史会话）。
    PickerItemDelete(usize),
    /// 选择器顶部内联搜索输入框（点击将输入焦点切回搜索栏）。
    PickerSearchField,
    /// 模型选择器：切换第 `idx` 个 ACP / 内核后端。
    PickerBackendTab(usize),
    /// 模型选择器：Magpie 风格分组/显隐/排序等细分控件动作。
    ModelPicker(ModelPickerHit),
    PickerContextToggle,
    /// 模型选择器：打开 `/connect` 新增供应商。
    PickerAddProvider,
    /// 工作区选择器顶部固定入口：浏览并加入/切换新的本地工作区目录。
    PickerAddWorkspace,
    /// 模型选择器底部栏：点击切换第 `idx` 个思考强度档位。
    PickerEffortOption(usize),
    /// 模型选择器底部栏：点击切换内置内核第 `idx` 个上下文上限预设档位。
    PickerContextOption(usize),
    /// 模型选择器底部栏：展开或收起自定义上下文上限输入框。
    PickerContextCustomToggle,
    /// 模型选择器底部栏：聚焦自定义上下文上限输入框。
    PickerContextInput,
    /// 模型选择器底部栏：校验并应用自定义上下文上限。
    PickerContextApply,
    /// `/tree` 节点列表第 `idx` 行（普通节点选中或折叠工具分组展开切换）。
    TreeItem(usize),
    /// `/tree` 顶栏一键切换「显示/隐藏全部工具节点」。
    TreeToggleAllTools,
    /// `/tree` 切换「生成摘要并跳转」。
    TreeSummarizeToggle,
    /// `/tree` 执行复制或跳转动作。
    TreeConfirm,
    /// `/goal` 输入字段切换（`0=target, 1=budget, 2=turns`）。
    GoalField(u8),
    /// `/goal` 切换自动续跑开关。
    GoalAutoToggle,
    /// `/goal` 启动目标。
    GoalStart,
    /// `/goal` 暂停目标。
    GoalPause,
    /// `/goal` 恢复目标。
    GoalResume,
    /// `/goal` 终止目标。
    GoalStop,
    /// `/system-prompt` 切换标签页（`false`=系统提示词，`true`=暴露工具 Schema）。
    InspectorTab(bool),
    /// `/system-prompt` 一键复制当前标签页全文。
    InspectorCopy,
    /// `/context` 上下文窗口：切换可视化视图（`false`=Treemap、`true`=网格）。
    ContextViewMode(bool),
    /// `/context` 上下文窗口：按分类筛选（`0`=全部、`1..=6`=对应分类）。
    ContextFilter(u8),
    /// `/context` 上下文窗口：点击 Treemap 区块下钻至对应条目或分类详情。
    ContextTile(usize),
    /// `/context` 上下文窗口：点击「内容」明细列表第 `item_idx` 行下钻查看完整正文与工具 Schema。
    ContextRow(usize),
    /// `/context` 上下文窗口：悬停趋势曲线上的第 `idx` 个请求点。
    ContextHistoryPoint(usize),
    /// `/context` 上下文窗口：详情内容视图内交互控件（返回、分类切换、手风琴、复制、展开更多）。
    ContextDetail(ContextDetailHit),
    /// `/context` 上下文窗口：切换「显示全部 N 项 / 收起」。
    ContextExpandAll,
    /// `/skills` 配置面板：搜索筛选输入框。
    SkillsSearchField,
    /// `/skills` 配置面板：按来源筛选标签（`0=全部`、`1=内置`、`2=外部`）。
    SkillsSourceFilter(u8),
    /// `/skills` 配置面板：设置来源默认暴露档（`builtin, exposure_slot`）。
    SkillsDefaultExposure(bool, u8),
    /// `/skills` 配置面板：设置第 `skill_idx` 项单技能暴露档（`skill_idx, exposure_slot`）。
    SkillsItemExposure(usize, u8),
    /// `/skills` 配置面板：清除第 `skill_idx` 项单技能覆盖。
    SkillsItemReset(usize),
    /// `/skills` 配置面板：恢复全部技能为默认策略。
    SkillsResetAll,
    /// `/skills` 配置面板：重新扫描技能目录并重载配置。
    SkillsReload,
    /// `/jev` 配置面板：点击聚焦第 `slot` 个表单输入字段。
    JevField(u8),
    /// `/jev` 配置面板：切换语义路由总开关。
    JevToggleRouting,
    /// `/jev` 配置面板：切换权限自动审核总开关。
    JevToggleAudit,
    /// `/jev` 配置面板：校验并保存配置至 `models.json` 后热重载内核。
    JevSave,
    /// `/jev` 配置面板：将表单恢复为默认参数。
    JevResetDefaults,
    /// `/acp config` 共享 ACP 配置面板交互动作。
    AcpConfig(AcpConfigHit),
    /// `/prompt-config` 内置提示词配置弹窗交互动作。
    PromptConfig(PromptConfigHit),
    /// `/memory` 跨会话记忆管理弹窗交互动作。
    Memory(MemoryModalHit),
    /// `/codemode` 持久 JS 沙箱配置弹窗交互动作。
    CodeMode(CodeModeHit),
    /// 侧栏：点击第 `idx` 个常驻 Personal Bot 直接进入或切换其持久化会话。
    SidebarBot(usize),
    /// `/bots`、`/inbox`、`/schedule` Personal Agent 控制中心交互动作。
    Personal(PersonalHit),
    /// 内置图片查看器浮层交互控件。
    ImageViewer(ImageViewerHit),
    /// `Ctrl/Cmd+K` 内联快速编辑：采纳或执行。
    InlineEditApply,
    /// `Ctrl/Cmd+K` 内联快速编辑：拒绝或关闭。
    InlineEditCancel,
    /// 点击 `Ctrl/Cmd+K` 内联输入框区域。
    InlineEditInput,
    /// 右上角 Worker HUD：点击第 `idx` 个托管 Worker 条目打开详情与控制浮卡。
    WorkerDetailOpen(usize),
    /// Worker 详情浮卡：合并隔离 Worktree 变更（`true` 为 squash 合并）。
    WorkerMerge(bool),
    /// Worker 详情浮卡：取消运行中 Worker 当前回合。
    WorkerCancel,
    /// Worker 详情浮卡：关闭并清理当前 Worker 及其 Worktree。
    WorkerClose,
    /// `/btw` 旁路追问浮卡交互控件。
    Btw(BtwHit),
    /// 子 Agent / Worker 工作视图切换与顶栏控制动作。
    ChildView(ChildViewHit),
    /// 设置内嵌「系统提示词审查」空态：一键启动内置会话并自动加载审查快照。
    SettingsSubpageStartSession,
}

impl AgentHit {
    /// 判断命中的控件是否归属浮层本身（模态框打开期间只有此类控件响应）。
    ///
    /// 返回:
    /// - `true` 表示属于模态框自身交互控件；`false` 表示属于底层主界面控件
    pub(crate) fn is_modal_hit(self) -> bool {
        matches!(
            self,
            Self::ModalBackdrop
                | Self::ModalClose
                | Self::Connect(_)
                | Self::PickerItem(_)
                | Self::PickerItemClose(_)
                | Self::PickerItemDelete(_)
                | Self::PickerSearchField
                | Self::PickerBackendTab(_)
                | Self::ModelPicker(_)
                | Self::PickerContextToggle
                | Self::PickerAddProvider
                | Self::PickerAddWorkspace
                | Self::PickerEffortOption(_)
                | Self::PickerContextOption(_)
                | Self::PickerContextCustomToggle
                | Self::PickerContextInput
                | Self::PickerContextApply
                | Self::TreeItem(_)
                | Self::TreeToggleAllTools
                | Self::TreeSummarizeToggle
                | Self::TreeConfirm
                | Self::GoalField(_)
                | Self::GoalAutoToggle
                | Self::GoalStart
                | Self::GoalPause
                | Self::GoalResume
                | Self::GoalStop
                | Self::InspectorTab(_)
                | Self::InspectorCopy
                | Self::ContextViewMode(_)
                | Self::ContextFilter(_)
                | Self::ContextTile(_)
                | Self::ContextRow(_)
                | Self::ContextHistoryPoint(_)
                | Self::ContextDetail(_)
                | Self::ContextExpandAll
                | Self::SkillsSearchField
                | Self::SkillsSourceFilter(_)
                | Self::SkillsDefaultExposure(..)
                | Self::SkillsItemExposure(..)
                | Self::SkillsItemReset(_)
                | Self::SkillsResetAll
                | Self::SkillsReload
                | Self::JevField(_)
                | Self::JevToggleRouting
                | Self::JevToggleAudit
                | Self::JevSave
                | Self::JevResetDefaults
                | Self::AcpConfig(_)
                | Self::PromptConfig(_)
                | Self::Memory(_)
                | Self::CodeMode(_)
                | Self::Personal(_)
                | Self::ImageViewer(_)
                | Self::WorkerMerge(_)
                | Self::WorkerCancel
                | Self::WorkerClose
                | Self::Btw(_)
                | Self::ChildView(ChildViewHit::OpenWorker(_))
                | Self::SettingsSubpageStartSession
        )
    }

    /// 判断该 Agent 交互控件悬停片刻后是否需要显示提示文字。
    ///
    /// 返回:
    /// - `true` 表示支持悬停提示；`false` 表示无需提示
    pub(crate) fn has_tooltip(self) -> bool {
        matches!(
            self,
            Self::HeaderThreadSwitcher
                | Self::AgentTab(_)
                | Self::AgentTabClose(_)
                | Self::PickerItem(_)
                | Self::ModelPicker(_)
                | Self::PickerItemClose(_)
                | Self::PickerItemDelete(_)
                | Self::PinnedHudTab(_)
                | Self::PickerBackendTab(_)
                | Self::PickerEffortOption(_)
                | Self::PickerContextToggle
                | Self::PickerAddProvider
                | Self::PickerAddWorkspace
                | Self::PickerContextOption(_)
                | Self::PickerContextCustomToggle
                | Self::InspectorCopy
                | Self::HeaderNewThread
                | Self::HeaderTree
                | Self::HeaderGoal
                | Self::GoalTurnBadge(_)
                | Self::Workspace(_)
                | Self::HeaderDockSide
                | Self::HideWelcomeEditor
                | Self::HeaderShowWelcome
                | Self::HeaderClose
                | Self::HeaderAutoFollow
                | Self::StickyUserPrompt
                | Self::StickyFoldCollapse
                | Self::SidebarAddWorkspace
                | Self::SidebarWorkspaceNewThread(_)
                | Self::ComposerPickWorkspace
                | Self::ComposerGitBranch
                | Self::ComposerCodeMode
                | Self::ToolOutputExpand(_)
                | Self::ToolOpenFile(_)
                | Self::ToolOpenUrl(_)
                | Self::PlanEntryToggle(_)
                | Self::TurnWorkToggle(_)
                | Self::TreeToggleAllTools
                | Self::ThreadClose(_)
                | Self::NoticeCopy(_)
                | Self::CodeCopy(_)
                | Self::CodeInsert(_)
                | Self::ComposerAttachContext
                | Self::ComposerPreviewImage(_)
                | Self::ComposerRemoveImage(_)
                | Self::UserImageOpen(_, _)
                | Self::UserBubbleCopy(_)
                | Self::UserEdit(_)
                | Self::HistoryEditAttach
                | Self::HistoryEditPreviewImage(_)
                | Self::HistoryEditRemoveImage(_)
                | Self::HistoryEditCancel
                | Self::HistoryEditSubmit
                | Self::ComposerPickMode
                | Self::ComposerPickModel
                | Self::ComposerPickEffort
                | Self::ComposerContextMeter
                | Self::ContextRow(_)
                | Self::ContextViewMode(_)
                | Self::ContextDetail(
                    ContextDetailHit::Back
                        | ContextDetailHit::CopyAll
                        | ContextDetailHit::CopyPiece(..)
                        | ContextDetailHit::ShowCategoryAll
                        | ContextDetailHit::OpenCategory(_)
                        | ContextDetailHit::CollapseStickyEntry(_)
                )
                | Self::ComposerSubmit
                | Self::ComposerStop
                | Self::ComposerBackground
                | Self::ImageViewer(
                    ImageViewerHit::RotateLeft
                        | ImageViewerHit::RotateRight
                        | ImageViewerHit::ZoomOut
                        | ImageViewerHit::ZoomIn
                        | ImageViewerHit::ResetFit
                        | ImageViewerHit::ActualSize
                        | ImageViewerHit::OpenExternal
                )
                | Self::Btw(BtwHit::Copy | BtwHit::Stop)
                | Self::ChildView(
                    ChildViewHit::Back
                        | ChildViewHit::OpenWorker(_)
                        | ChildViewHit::OpenSubagent(_)
                        | ChildViewHit::OpenWorkerDetail
                )
        )
    }

    /// 判断悬停该 Agent 控件时是否应切换为手形可点击指针样式。
    pub(in crate::app) fn is_pointer(self) -> bool {
        !matches!(
            self,
            Self::ComposerInput
                | Self::HistoryEditInput
                | Self::UserBubble(_)
                | Self::SidebarFilterInput
                | Self::InlineEditInput
                | Self::ElicitationCustomInput
                | Self::Connect(ConnectHit::SearchField | ConnectHit::EditorField(_))
                | Self::GoalField(_)
                | Self::SkillsSearchField
                | Self::JevField(_)
                | Self::AcpConfig(AcpConfigHit::Field(_))
                | Self::PromptConfig(PromptConfigHit::Field(_))
                | Self::CodeMode(CodeModeHit::YieldField)
                | Self::Personal(PersonalHit::CreateBotField)
                | Self::Btw(BtwHit::Input)
                | Self::ImageViewer(ImageViewerHit::Stage)
                | Self::ModelPicker(ModelPickerHit::OrderRow(_))
                | Self::PickerSearchField
                | Self::PickerContextInput
                | Self::ComposerGitBranch
                | Self::ContextHistoryPoint(_)
                | Self::ModalBackdrop
        )
    }
}

/// 本帧渲染的助手回复正文几何外框（用于精确像素级文字拖选命中）。
#[derive(Debug, Clone, Copy)]
pub(crate) struct AssistantTextBox {
    /// 对应 `Transcript` 中的助手条目 ID。
    pub(crate) entry_id: u64,
    /// 助手正文内容区外框（不含尾栏，窗口逻辑坐标）。
    pub(crate) rect: Rect,
}

/// 每帧收集到的 Agent 界面几何区域与索引表。
#[derive(Default)]
pub(crate) struct AgentHits {
    /// 全部交互控件矩形（靠前的命中优先级最高）。
    pub(crate) regions: Vec<(Rect, AgentHit)>,
    /// 本帧 Agent 面板主对话工作区外框（不含左侧并行线程栏）。
    pub(crate) main_area: Rect,
    /// 当前 Bot 事项侧栏占用的宽度
    pub(crate) overview_width: f32,
    /// 本帧底部悬浮输入台卡片矩形（供下拉浮层缺省锚定）。
    pub(crate) composer_card: Option<Rect>,
    pub(crate) question_scroll: Option<(Rect, f32)>,
    /// 本帧 Agent 面板对话时间线主体内容区矩形。
    pub(crate) timeline_rect: Rect,
    /// 本帧 Agent 面板时间线滚动条轨道矩形。
    pub(crate) scrollbar_track: Rect,
    /// 本帧 Agent 面板时间线滚动条滑块矩形。
    pub(crate) scrollbar_thumb: Rect,
    /// 本帧 Agent 左侧对话侧栏滚动条轨道矩形。
    pub(crate) sidebar_scrollbar_track: Rect,
    /// 本帧 Agent 左侧对话侧栏滚动条滑块矩形。
    pub(crate) sidebar_scrollbar_thumb: Rect,
    /// 本帧可见历史会话中最早需要更新时间文字的时刻
    pub(crate) sidebar_time_refresh: Option<std::time::Instant>,
    /// 本帧 Agent 局部浮层（分支树 / 审查窗 / 选择器 / 供应商列表）滚动条轨道矩形。
    pub(crate) modal_scrollbar_track: Rect,
    /// 本帧 Agent 局部浮层滚动条滑块矩形。
    pub(crate) modal_scrollbar_thumb: Rect,
    /// 本帧 Agent 局部浮层滚动内容总高度（逻辑像素）。
    pub(crate) modal_scroll_content: f32,
    /// 本帧 Agent 局部浮层滚动视口高度（逻辑像素）。
    pub(crate) modal_scroll_viewport: f32,
    /// 本帧 Agent 局部浮层离散行高（`> 0.0` 表示按行索引滚动，`0.0` 表示连续像素滚动）。
    pub(crate) modal_scroll_row_h: f32,
    /// 本帧底部多行输入台滚动条轨道、滑块与最大纵向滚动量（逻辑像素）。
    pub(crate) composer_scrollbar_track: Rect,
    pub(crate) composer_scrollbar_thumb: Rect,
    pub(crate) composer_scroll_max: f32,
    /// 本帧历史用户消息就地编辑卡片外框矩形（用于点击卡片外自动收起与卡片内空白保焦）。
    pub(crate) history_edit_card: Option<Rect>,
    /// 本帧历史用户消息就地编辑卡片滚动条轨道、滑块与最大纵向滚动量（逻辑像素）。
    pub(crate) history_edit_scrollbar_track: Rect,
    pub(crate) history_edit_scrollbar_thumb: Rect,
    pub(crate) history_edit_scroll_max: f32,
    /// 本帧补全弹窗整体矩形（防止点穿到时间线）。
    pub(crate) completion_card: Option<Rect>,
    /// 本帧模态框主体卡片矩形（区分卡片内外点击）。
    pub(crate) modal_card: Option<Rect>,
    /// 本帧右上角悬浮状态详情面板矩形（用于滚轮拦截与点击外部收起）。
    pub(crate) pinned_hud_card: Option<Rect>,
    /// 本帧 `Ctrl/Cmd+K` 内联编辑浮条矩形。
    pub(crate) inline_edit_card: Option<Rect>,
    /// 代码块编号与源码内容映射，供 `CodeCopy` / `CodeInsert` 即时取用。
    pub(crate) code_blocks: Vec<(u64, Arc<str>)>,
    /// 本帧可见的代码块卡片几何外框 `(矩形, 代码块 ID)`，供右键菜单精准定位代码块。
    pub(crate) code_block_rects: Vec<(Rect, u64)>,
    /// 本帧可见的工具卡片几何外框 `(矩形, 条目 ID)`，供展开态与折叠态右键操作。
    pub(crate) tool_rects: Vec<(Rect, u64)>,
    /// 本帧可见的思考条与展开思考正文几何外框 `(矩形, 条目 ID)`。
    pub(crate) thought_rects: Vec<(Rect, u64)>,
    /// 本帧可见的系统通知与错误卡片几何外框 `(矩形, 条目 ID, 是否错误)`。
    pub(crate) notice_rects: Vec<(Rect, u64, bool)>,
    /// 本帧可见的待发排队消息行几何外框 `(矩形, 排队索引)`。
    pub(crate) queued_rects: Vec<(Rect, usize)>,
    /// 助手回复编号与 Markdown 原文映射。
    pub(crate) assistant_texts: Vec<(u64, Arc<str>)>,
    /// 本帧可见的助手正文几何外框列表（按时间线由上到下顺序记录）。
    pub(crate) assistant_boxes: Vec<AssistantTextBox>,
    /// 工具 diffs 与图片 Key 列表，供时间线索引访问。
    pub(crate) image_keys: Vec<String>,
    /// 左侧线程栏/侧栏可滚动列表外框。
    pub(crate) thread_list_rect: Rect,
    /// 工具差异详情数组（用于从时间线行跳转 `DiffView`）。
    pub(crate) tool_diffs: Vec<winc_agent::acp::ToolDiff>,
    /// 读取/探索卡片文件跳转目标 `(路径, 可选起始行号)`。
    pub(crate) file_targets: Vec<(String, Option<usize>)>,
    /// 网络搜索结果卡片外链跳转目标（仅保留 `http`/`https` 网址）。
    pub(crate) url_targets: Vec<String>,
    /// 本帧上下文窗口 Treemap 区块目标与提示文本列表 `(分类槽位, 可选源明细下标, 提示文案)`。
    pub(crate) context_tile_tips: Vec<(u8, Option<usize>, String)>,
    /// 本帧左侧用户消息跳转轨道各轮次对应的内容纵向锚点（`content_top`，逻辑像素）。
    pub(crate) overview_targets: Vec<f32>,
    /// 本帧顶部悬浮用户消息条对应的目标内容纵向锚点（`content_top`，逻辑像素）。
    pub(crate) sticky_prompt_target: Option<f32>,
    /// 本帧顶部悬浮用户消息条对应的源用户消息 `Entry::id`（供右键分叉编辑与复制）。
    pub(crate) sticky_prompt_entry_id: Option<u64>,
    /// 本帧顶部吸顶用户消息条的完整纯文本内容（供悬停查看完整提问）。
    pub(crate) sticky_prompt_text: Option<String>,
    /// 本帧顶部吸顶用户消息条占据的高度（逻辑像素，`0.0` 表示未展示，供右上角 HUD 避让）。
    pub(crate) sticky_prompt_height: f32,
    /// 本帧顶部吸顶折叠标题栏对应的收起目标、原位锚点与提示文案。
    pub(crate) sticky_fold: Option<super::fold_state::StickyFoldTarget>,
    /// 本帧 Toast 浮层垂直定位基准（由 `draw_dock` 写入，供顶层 `draw_overlay_toast` 复用）。
    pub(crate) toast_anchor_y: f32,
    /// 本帧设置内嵌子页标题栏中的返回按钮与面包屑命中矩形列表。
    pub(crate) settings_back_rects: Vec<Rect>,
}

impl AgentHits {
    /// 清空全部本帧缓存并保留堆容量。
    pub(crate) fn clear(&mut self) {
        self.regions.clear();
        self.main_area = Rect::default();
        self.composer_card = None;
        self.question_scroll = None;
        self.timeline_rect = Rect::default();
        self.scrollbar_track = Rect::default();
        self.scrollbar_thumb = Rect::default();
        self.sidebar_scrollbar_track = Rect::default();
        self.sidebar_scrollbar_thumb = Rect::default();
        self.sidebar_time_refresh = None;
        self.modal_scrollbar_track = Rect::default();
        self.modal_scrollbar_thumb = Rect::default();
        self.modal_scroll_content = 0.0;
        self.modal_scroll_viewport = 0.0;
        self.modal_scroll_row_h = 0.0;
        self.composer_scrollbar_track = Rect::default();
        self.composer_scrollbar_thumb = Rect::default();
        self.composer_scroll_max = 0.0;
        self.history_edit_card = None;
        self.history_edit_scrollbar_track = Rect::default();
        self.history_edit_scrollbar_thumb = Rect::default();
        self.history_edit_scroll_max = 0.0;
        self.completion_card = None;
        self.modal_card = None;
        self.pinned_hud_card = None;
        self.inline_edit_card = None;
        self.code_blocks.clear();
        self.code_block_rects.clear();
        self.tool_rects.clear();
        self.thought_rects.clear();
        self.notice_rects.clear();
        self.queued_rects.clear();
        self.assistant_texts.clear();
        self.assistant_boxes.clear();
        self.image_keys.clear();
        self.thread_list_rect = Rect::default();
        self.tool_diffs.clear();
        self.file_targets.clear();
        self.url_targets.clear();
        self.context_tile_tips.clear();
        self.overview_targets.clear();
        self.sticky_prompt_target = None;
        self.sticky_prompt_entry_id = None;
        self.sticky_prompt_text = None;
        self.sticky_prompt_height = 0.0;
        self.sticky_fold = None;
        self.toast_anchor_y = 0.0;
        self.settings_back_rects.clear();
    }

    /// 记录一块可点击/悬停区域。
    pub(crate) fn push(&mut self, rect: Rect, hit: AgentHit) {
        self.regions.push((rect, hit));
    }

    /// 根据 `(x, y)` 返回最上层的命中目标。
    pub(crate) fn hit_at(&self, x: f32, y: f32) -> Option<AgentHit> {
        self.regions
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|&(_, target)| target)
    }

    /// 返回指定交互控件本帧的命中矩形（用于原生悬停提示精确定位）。
    pub(crate) fn hit_rect(&self, target: AgentHit) -> Option<Rect> {
        self.regions
            .iter()
            .rev()
            .find(|(_, hit)| *hit == target)
            .map(|&(rect, _)| rect)
    }

    /// 根据代码块 ID 获取完整源码文本。
    pub(crate) fn code_text(&self, id: u64) -> Option<Arc<str>> {
        self.code_blocks
            .iter()
            .rev()
            .find(|(cid, _)| *cid == id)
            .map(|(_, text)| Arc::clone(text))
    }

    /// 根据助手回复条目 ID 获取完整 Markdown 原文。
    pub(crate) fn assistant_text(&self, id: u64) -> Option<Arc<str>> {
        self.assistant_texts
            .iter()
            .rev()
            .find(|(eid, _)| *eid == id)
            .map(|(_, text)| Arc::clone(text))
    }
}
