//! 【Winc Agent】【右键上下文菜单模型】统一定义 Agent 全部交互区域的右键目标（`AgentMenuTarget`）、
//! 专属菜单指令（`AgentMenuCommand`）、本地化标签映射与开关勾选状态查询。

mod actions;
mod build;
mod resolve;
mod timeline_ops;

use winc_i18n::t;

use super::{AgentFocus, App};

/// Agent 图片右键菜单的来源位置，决定可用操作（如查看原图、移除附图或旋转缩放）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentImageMenuSource {
    /// 历史用户消息气泡中的第 `idx` 张附图。
    UserBubble(u64, usize),
    /// 时间线工具输出中的第 `idx` 张内联图片。
    Inline(usize),
    /// 主输入台待发送的第 `idx` 张图片缩略图。
    Composer(usize),
    /// 历史消息就地编辑卡片中的第 `idx` 张图片缩略图。
    HistoryEdit(usize),
    /// 已打开的内置图片查看器画布。
    Viewer,
}

/// Agent 界面各区域的右键上下文菜单目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentMenuTarget {
    /// 顶栏 Agent 多标签页或单会话胶囊切换器。
    Tab { tab_idx: usize, single_mode: bool },
    /// 侧栏「项目」下的工作区目录分组行。
    Workspace { ws_idx: usize },
    /// 侧栏打开中的线程或历史对话行。
    ThreadRow { row_idx: usize },
    /// 时间线助手回复正文（可选同时命中代码块卡片）。
    AssistantText {
        entry_id: Option<u64>,
        code_id: Option<u64>,
    },
    /// 时间线用户消息气泡或顶部近期提问吸顶栏。
    UserMessage { entry_id: u64, from_sticky: bool },
    /// 时间线工具调用卡片（命令 / Code Mode / 读写 / 搜索 / 编辑差异）。
    ToolCard { entry_id: u64 },
    /// 时间线文件跳转链接或文件改动差异行。
    FileRef {
        path: String,
        line: Option<usize>,
        diff_idx: Option<usize>,
    },
    /// 时间线网络搜索结果外链条目。
    WebLink {
        url: String,
        entry_id: Option<u64>,
    },
    /// 时间线思考过程折叠行或展开正文。
    Thought { entry_id: u64 },
    /// 时间线系统通知或错误提示卡片。
    Notice { entry_id: u64, is_error: bool },
    /// Agent 各类图片缩略图与内置图片查看器画布。
    Image(AgentImageMenuSource),
    /// 时间线空白处或全局视图控制。
    TimelineBlank,
    /// Agent 全部文本输入框（主输入台、历史编辑、侧栏筛选、内联编辑、弹窗表单）。
    InputField(AgentFocus),
    /// 输入台顶部工作区目录胶囊。
    ComposerWorkspace,
    /// 输入台顶部 Git 分支胶囊。
    ComposerBranch,
    /// 输入台手动附加上下文胶囊。
    AttachedContext(usize),
    /// 输入台大段粘贴折叠胶囊。
    PastedBlock(usize),
    /// 输入台上方待发排队消息行。
    QueuedPrompt(usize),
    /// 悬浮 HUD 长程目标胶囊或其展开浮窗。
    HudGoal,
    /// 悬浮 HUD 执行计划胶囊或其展开浮窗。
    HudPlan,
    /// 悬浮 HUD Worker / 子代理胶囊或浮窗内具体 Worker 行。
    HudWorkers { worker_idx: Option<usize> },
    /// `/system-prompt` 系统提示词审查浮窗内容区。
    InspectorCard,
    /// 本地供应商编辑器中的单个模型胶囊。
    ConnectModel(String),
}

/// Agent 专属右键菜单命令集合（通用剪贴板/关闭/路径/终端命令直接复用顶层 `MenuCommand`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentMenuCommand {
    /// 新建 Agent 对话标签。
    NewThread,
    /// 【Winc Agent】【模式切换】切换窗口布局，保留当前活动标签
    SwitchMode { to_agent: bool },
    /// 在目标工作区下新建对话标签。
    NewThreadInWorkspace,
    /// 切换当前活跃标签页到目标工作区。
    SwitchWorkspace,
    /// 打开工作区切换浮层。
    ChooseWorkspace,
    /// 从左侧项目列表移除手动添加的工作区。
    RemoveWorkspace,
    /// 切换或恢复目标历史会话。
    OpenThread,
    /// 复制会话标题。
    CopyTitle,
    /// 复制会话 ID。
    CopySessionId,
    /// 打开 `/tree` 会话分支树。
    OpenTree,
    /// 打开 `/context` 上下文窗口。
    OpenContext,
    /// 复制整条助手回复的完整 Markdown 原文。
    CopyFullReply,
    /// 将选区或当前回复摘要作为引用块填入输入框。
    QuoteToComposer,
    /// 复制命中的代码块源码。
    CopyCodeBlock,
    /// 将命中的代码块插入当前活动编辑器。
    InsertCodeBlock,
    /// 导出并复制完整对话记录为 Markdown。
    CopyTranscript,
    /// 从吸顶栏平滑跳回原用户消息。
    JumpToPrompt,
    /// 复制用户消息完整原文。
    CopyUserMessage,
    /// 就地编辑该条历史用户消息并从此节点分叉。
    EditUserMessage,
    /// 将该条用户消息填入底部输入框以便微调重发。
    ReuseToComposer,
    /// 展开或收起当前卡片/分组/长消息。
    ToggleExpand,
    /// 复制工具调用命令、JS 源码或原始 JSON 参数。
    CopyToolInput,
    /// 复制工具调用输出结果。
    CopyToolOutput,
    /// 打开工具关联的原生差异对比标签。
    OpenToolDiff,
    /// 在编辑器中打开关联文件（含行号定位）。
    OpenToolFile,
    /// 将该文件附加为当前对话上下文。
    AttachFileToComposer,
    /// 复制思考过程完整文本。
    CopyThought,
    /// 复制通知或错误提示正文。
    CopyNotice,
    /// 将报错正文整理后发送给 Agent 协助排查。
    AskAgentFixError,
    /// 在内置图片查看器中打开原图。
    ViewImage,
    /// 从输入台或历史编辑卡片中移除图片。
    RemoveImage,
    /// 图片查看器：适应窗口。
    ImageFit,
    /// 图片查看器：切换 100% 原始尺寸。
    ImageActualSize,
    /// 图片查看器：逆时针旋转 90°。
    ImageRotateLeft,
    /// 图片查看器：顺时针旋转 90°。
    ImageRotateRight,
    /// 展开当前会话全部思考与工具卡片。
    ExpandAllCards,
    /// 折叠当前会话全部思考与工具卡片。
    CollapseAllCards,
    /// 滚动时间线至顶部。
    ScrollToTop,
    /// 滚动时间线至底部。
    ScrollToBottom,
    /// 开关新消息自动跟随滚动。
    ToggleAutoFollow,
    /// 清空当前聚焦的文本输入框。
    ClearInput,
    /// 撤销输入框最近一次编辑。
    Undo,
    /// 重做输入框最近一次撤销。
    Redo,
    /// 打开系统文件选择器附加文件或图片。
    AttachFile,
    /// 附加当前活动编辑器文件或选区。
    AttachActiveEditor,
    /// 展开或恢复主输入框高度。
    ToggleComposerExpand,
    /// 复制当前 Git 分支名称。
    CopyBranchName,
    /// 移除指定的手动附加上下文胶囊。
    RemoveContext,
    /// 清空全部手动附加上下文胶囊。
    ClearContexts,
    /// 将大段粘贴折叠胶囊原地还原为可编辑文本。
    ExpandPastedBlock,
    /// 复制大段粘贴折叠块的原始文本。
    CopyPastedBlock,
    /// 移除大段粘贴折叠块及其正文占位。
    RemovePastedBlock,
    /// 将排队消息立即插话发送。
    SteerQueued,
    /// 将排队消息撤回至输入框继续编辑。
    PopQueuedToComposer,
    /// 复制排队消息原文。
    CopyQueued,
    /// 移除该条排队消息。
    RemoveQueued,
    /// 清空全部待发排队消息。
    ClearQueue,
    /// 展开或收起悬浮 HUD 详情面板。
    ToggleHudDetail,
    /// 打开 `/goal` 长程目标配置弹窗。
    GoalConfig,
    /// 暂停运行中的长程目标。
    GoalPause,
    /// 恢复已暂停的长程目标。
    GoalResume,
    /// 终止并清空长程目标。
    GoalStop,
    /// 复制长程目标描述文本。
    CopyGoal,
    /// 以 Markdown 清单格式复制当前执行计划。
    CopyPlan,
    /// 打开托管 Worker 详情控制浮卡。
    WorkerDetail,
    /// 取消托管 Worker 当前执行回合。
    WorkerCancel,
    /// 关闭并清理托管 Worker 及其 Worktree。
    WorkerClose,
    /// 复制 `/system-prompt` 当前标签页全部正文。
    CopyInspector,
    /// 删除未激活的历史会话本地记录。
    DeleteSession,
    /// 将未激活的历史会话加入/移出侧栏多选。
    SelectSession,
    /// 打开本地供应商单模型高级设置。
    ConnectModelSettings,
    /// 测试指定的本地供应商模型。
    TestConnectModel,
    /// 复制本地供应商单模型 ID。
    CopyConnectModelId,
    /// 复制 provider/model 形式的完整模型 ID。
    CopyFullConnectModelId,
}

impl AgentMenuCommand {
    /// 返回菜单项对应的本地化显示文本。
    ///
    /// 返回:
    /// - 本地化字符串切片
    pub fn label(self) -> &'static str {
        match self {
            Self::NewThread => t!("agent-menu-new-thread"),
            Self::SwitchMode { to_agent } => super::workspace_mode::switch_mode_label(to_agent),
            Self::NewThreadInWorkspace => t!("agent-menu-new-thread-in-ws"),
            Self::SwitchWorkspace => t!("agent-menu-switch-ws"),
            Self::ChooseWorkspace => t!("agent-menu-choose-ws"),
            Self::RemoveWorkspace => t!("agent-menu-remove-ws"),
            Self::OpenThread => t!("agent-menu-open-thread"),
            Self::CopyTitle => t!("agent-menu-copy-title"),
            Self::CopySessionId => t!("agent-menu-copy-session-id"),
            Self::OpenTree => t!("agent-menu-open-tree"),
            Self::OpenContext => t!("agent-menu-open-context"),
            Self::CopyFullReply => t!("agent-menu-copy-full-reply"),
            Self::QuoteToComposer => t!("agent-menu-quote-to-composer"),
            Self::CopyCodeBlock => t!("agent-menu-copy-code-block"),
            Self::InsertCodeBlock => t!("agent-menu-insert-code-block"),
            Self::CopyTranscript => t!("agent-menu-copy-transcript"),
            Self::JumpToPrompt => t!("agent-menu-jump-to-prompt"),
            Self::CopyUserMessage => t!("agent-menu-copy-user-message"),
            Self::EditUserMessage => t!("agent-menu-edit-user-message"),
            Self::ReuseToComposer => t!("agent-menu-reuse-to-composer"),
            Self::ToggleExpand => t!("agent-menu-toggle-expand"),
            Self::CopyToolInput => t!("agent-menu-copy-tool-input"),
            Self::CopyToolOutput => t!("agent-menu-copy-tool-output"),
            Self::OpenToolDiff => t!("agent-menu-open-tool-diff"),
            Self::OpenToolFile => t!("agent-menu-open-tool-file"),
            Self::AttachFileToComposer => t!("agent-menu-attach-file-context"),
            Self::CopyThought => t!("agent-menu-copy-thought"),
            Self::CopyNotice => t!("agent-menu-copy-notice"),
            Self::AskAgentFixError => t!("agent-menu-ask-fix-error"),
            Self::ViewImage => t!("agent-menu-view-image"),
            Self::RemoveImage => t!("agent-menu-remove-image"),
            Self::ImageFit => t!("agent-menu-image-fit"),
            Self::ImageActualSize => t!("agent-menu-image-actual"),
            Self::ImageRotateLeft => t!("agent-menu-image-rotate-left"),
            Self::ImageRotateRight => t!("agent-menu-image-rotate-right"),
            Self::ExpandAllCards => t!("agent-menu-expand-all-cards"),
            Self::CollapseAllCards => t!("agent-menu-collapse-all-cards"),
            Self::ScrollToTop => t!("agent-menu-scroll-top"),
            Self::ScrollToBottom => t!("agent-menu-scroll-bottom"),
            Self::ToggleAutoFollow => t!("agent-menu-auto-follow"),
            Self::ClearInput => t!("agent-menu-clear-input"),
            Self::Undo => t!("cmd-undo"),
            Self::Redo => t!("cmd-redo"),
            Self::AttachFile => t!("agent-menu-attach-file"),
            Self::AttachActiveEditor => t!("agent-menu-attach-active-editor"),
            Self::ToggleComposerExpand => t!("agent-menu-toggle-composer-expand"),
            Self::CopyBranchName => t!("agent-menu-copy-branch"),
            Self::RemoveContext => t!("agent-menu-remove-context"),
            Self::ClearContexts => t!("agent-menu-clear-contexts"),
            Self::ExpandPastedBlock => t!("agent-menu-expand-pasted"),
            Self::CopyPastedBlock => t!("agent-menu-copy-pasted"),
            Self::RemovePastedBlock => t!("agent-menu-remove-pasted"),
            Self::SteerQueued => t!("agent-menu-steer-queued"),
            Self::PopQueuedToComposer => t!("agent-menu-pop-queued"),
            Self::CopyQueued => t!("agent-menu-copy-queued"),
            Self::RemoveQueued => t!("agent-menu-remove-queued"),
            Self::ClearQueue => t!("agent-menu-clear-queue"),
            Self::ToggleHudDetail => t!("agent-menu-toggle-hud-detail"),
            Self::GoalConfig => t!("agent-menu-goal-config"),
            Self::GoalPause => t!("agent-menu-goal-pause"),
            Self::GoalResume => t!("agent-menu-goal-resume"),
            Self::GoalStop => t!("agent-menu-goal-stop"),
            Self::CopyGoal => t!("agent-menu-copy-goal"),
            Self::CopyPlan => t!("agent-menu-copy-plan"),
            Self::WorkerDetail => t!("agent-menu-worker-detail"),
            Self::WorkerCancel => t!("agent-menu-worker-cancel"),
            Self::WorkerClose => t!("agent-menu-worker-close"),
            Self::CopyInspector => t!("agent-menu-copy-inspector"),
            Self::DeleteSession => t!("agent-menu-delete-session"),
            Self::SelectSession => t!("agent-menu-select-session"),
            Self::ConnectModelSettings => t!("agent-menu-model-settings"),
            Self::TestConnectModel => t!("agent-menu-test-model"),
            Self::CopyConnectModelId => t!("agent-menu-copy-model-id"),
            Self::CopyFullConnectModelId => t!("agent-menu-copy-full-model-id"),
        }
    }
}

impl App {
    /// 返回 Agent 开关型右键菜单项的勾选状态；非开关类返回 `None`。
    ///
    /// 参数:
    /// - `cmd`: Agent 右键菜单命令
    ///
    /// 返回:
    /// - 开关项返回 `Some(是否勾选)`，其余返回 `None`
    pub(in crate::app) fn agent_menu_check(&self, cmd: AgentMenuCommand) -> Option<bool> {
        match cmd {
            AgentMenuCommand::ToggleAutoFollow => Some(self.agent.auto_follow),
            AgentMenuCommand::ToggleComposerExpand => Some(self.agent.composer_expanded),
            _ => None,
        }
    }
}
