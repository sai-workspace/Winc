//! 桌面 Agent 工作区核心状态、后端懒加载宿主、停靠面板控制与多模块入口。
//!
//! 本模块不直接引用任何 `crate::view` 类型，与 Winc 的逻辑/绘制分层严格一致。

pub mod acp_panel;
pub(crate) mod workspace_mode;
pub(crate) mod bot_overview;
pub mod async_turn;
pub mod btw_panel;
mod child_history;
mod child_tabs;
pub mod codemode_panel;
pub mod web_panel;
pub mod commands;
mod execution_mode;
pub mod completion;
pub mod composer;
pub mod composer_atoms;
pub mod composer_paste;
pub mod connect;
pub mod context_collect;
pub mod context_detail;
pub mod context_menu;
pub mod context_treemap;
pub mod context_window;
pub mod daemon_bots;
pub mod daemon_mirror;
pub mod elicitation;
pub mod event_updates;
pub mod events;
pub mod external_completion;
pub mod focus;
pub mod fold_state;
pub mod git_branch;
pub mod history_edit;
mod history_edit_input;
pub mod hits;
pub mod ide_bridge;
pub mod image_viewer;
pub mod jev_panel;
pub mod memory_panel;
mod modal_focus;
pub mod modals;
pub mod model_context;
pub mod model_logos;
pub mod model_picker;
mod model_search;
pub mod panel_motion;
pub mod path_links;
mod path_links_cache;
mod path_links_parse;
pub mod personal_panel;
pub mod pointer;
mod prediction;
pub mod prompt_config_panel;
pub mod scroll_fx;
mod session_delete;
mod session_picker_keys;
mod session_sync;
pub mod sessions;
pub mod settings_embed;
pub(crate) mod sidebar_filter;
pub(crate) mod sidebar_selection;
pub mod skills_panel;
mod steer;
pub mod subagent_view;
mod subagent_view_ops;
pub mod tabs;
mod tabs_ops;
pub mod tabs_query;
pub mod text_select;
pub mod tree_view;
pub mod typeset_cache;
pub(crate) mod usage_stats;
pub mod worker_hud;
mod worker_permission;
pub mod workspaces;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Instant;

use winc_agent::acp::{
    ConfigOption, ImagePayload, ModeInfo, SessionSummary, SlashCommandInfo, SystemPromptSnapshot,
    ThreadGoal, ToolDiff, TurnUsage,
};
use winc_agent::background::BackgroundTracker;
use winc_agent::completion::{CompletionCache, CompletionMenu};
use winc_agent::subagent::Tracker as SubagentTracker;
use winc_agent::{AgentHost, AgentPrefs, BuiltinLaunchConfig, QueuedMode, Transcript, WincAiBridge};
use winc_preview::image::Pixels;

use super::animation::{Clock, SIDEBAR_ANIMATION};
use super::{App, Focus, UserEvent};
use crate::field::TextField;

pub(crate) use connect::{ConnectFormField, ConnectHit, RouteHubTab};
pub use composer_atoms::AgentDropTarget;
pub use focus::AgentFocus;
pub(crate) use hits::{AgentHit, AgentHits};
pub(crate) use ide_bridge::{AttachedContext, AttachedImage, InlineEditState};
pub(crate) use modals::{AgentModal, AgentPickerKind, ElicitationModalState, PermissionModalState};
pub(crate) use model_picker::ModelPickerHit;
pub(crate) use panel_motion::AgentPanelMotion;
pub(crate) use sessions::ThreadSlot;
pub(crate) use settings_embed::SettingsAgentSubpage;
pub(crate) use typeset_cache::AgentMarkdownCache;

/// 右侧 Agent 停靠栏默认宽度（逻辑像素）。
pub(crate) const DEFAULT_AGENT_WIDTH: f32 = 440.0;
/// 右侧 Agent 停靠栏最窄宽度（逻辑像素）。
pub(crate) const MIN_AGENT_WIDTH: f32 = 300.0;
/// Agent 停靠栏打开时给编辑区至少保留的宽度（逻辑像素）。
pub(crate) const AGENT_EDITOR_MIN_WIDTH: f32 = 320.0;
/// 发送队列中的单条待发消息。
#[derive(Debug, Clone)]
pub(crate) struct QueuedPrompt {
    pub text: String,
    pub display_text: String,
    pub images: Vec<ImagePayload>,
    pub image_chips: Vec<winc_agent::transcript::ImageChip>,
    pub pushed_to_transcript: bool,
}

/// Agent 消息与工具内联解码图片缓存条目。
pub(crate) struct AgentDecodedImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

/// 挂在 [`App`] 上的桌面 Agent 总状态。
pub struct AgentState {
    /// 右侧 Agent 停靠栏是否打开。
    pub(crate) open: bool,
    /// Agent 是否占满编辑区一栏（Codex Desktop 双栏宽屏工作区模式）。
    pub(crate) maximized: bool,
    pub(crate) workspace_ui: workspace_mode::WorkspaceUi,
    /// Agent 停靠栏是否位于编辑区左侧（`false` 为右侧停靠，`true` 为左侧停靠）。
    pub(crate) dock_left: bool,
    /// Agent 打开且编辑区无任何已打开文件标签时，是否隐藏空欢迎面板。
    pub(crate) hide_welcome_editor: bool,
    /// 右侧停靠栏目标宽度（逻辑像素）。
    pub(crate) width: f32,
    /// 打开/关闭侧滑过渡动画。
    pub(crate) motion: Option<AgentPanelMotion>,
    /// 最大化/还原过渡时钟。
    pub(crate) grow: Option<Clock>,
    /// 用户曾主动打开或触发过 Agent，用于显示状态栏与侧栏入口。
    pub(crate) activated: bool,
    /// 惰性初始化的后端宿主控制器（未打开 Agent 时为 `None`，零启动开销）。
    pub(crate) host: Option<AgentHost>,
    /// 最近一次绑定后端的工作目录。
    pub(crate) last_cwd: Option<String>,
    /// 持久化用户偏好。
    pub(crate) prefs: AgentPrefs,
    /// 持久化模型列表分组、显隐与排序偏好（落盘于 `model_picker.json`）。
    pub(crate) model_picker_prefs: model_picker::ModelPickerPrefs,
    /// 当前是否正在生成或执行工具。
    pub(crate) busy: bool,
    /// 是否正等待会话就绪。
    pub(crate) connecting: bool,
    /// 后端名称与版本横幅。
    pub(crate) agent_banner: String,
    /// 当前前台激活标签的稳定唯一键（与 `tab_order` 及 `parallel_sessions` 对应）。
    pub(crate) active_tab_key: String,
    /// 自增标签键序号。
    pub(crate) next_tab_seq: u64,
    /// 顶栏已打开多标签的稳定左到右顺序列表。
    pub(crate) tab_order: Vec<String>,
    /// 顶栏多会话标签条横向滚动偏移（逻辑像素）。
    pub(crate) agent_tabs_scroll: f32,
    /// 上一次绘制得到的顶栏标签条最大横向滚动距离（逻辑像素）。
    pub(crate) agent_tabs_max_scroll: f32,
    /// 已自动滚动到的激活标签键、视口宽度与内容宽度快照。
    pub(crate) agent_tabs_reveal: Option<(String, f32, f32)>,
    /// 当前前台标签所属后端规范短标识（`builtin` / `agy` / `codex` / `claude` 等）。
    pub(crate) active_backend: String,
    /// 当前前台标签对应的完整后端启动规格串。
    pub(crate) active_backend_spec: String,
    /// 已完成 `Initialized` 握手的后端规范标识集合。
    pub(crate) initialized_backends: HashSet<String>,
    /// 各后端最近上报的名称与版本横幅缓存。
    pub(crate) backend_banners: HashMap<String, String>,
    /// 已关闭但仍在等待建连的标签对应的待丢弃 `SessionReady` 计数（按后端规范标识索引）。
    pub(crate) discarded_session_ready: HashMap<String, usize>,
    /// 空白未发消息标签快速改切工作区后，需优先丢弃的旧在途 `NewSession` 计数（按后端规范标识索引）。
    pub(crate) superseded_fg_sessions: HashMap<String, usize>,
    /// 活跃会话的完整对话流。
    pub(crate) transcript: Transcript,
    /// 后台并行会话槽位（按稳定 `tab_key` 索引，允许混合驻留不同 ACP/内核会话）。
    pub(crate) parallel_sessions: HashMap<String, ThreadSlot>,
    /// 合并本机多后端与各在线宿主后的历史会话清单。
    pub(crate) recent_sessions: Vec<SessionSummary>,
    /// 最近一次后台异步扫描得到的本机多后端磁盘历史会话缓存。
    pub(crate) discovered_disk_sessions: Vec<SessionSummary>,
    /// 上一次后台磁盘会话扫描完成时间戳（供建连阶段冷却去抖）。
    pub(crate) last_disk_session_scan: Option<Instant>,
    /// 各在线后端最近一次上报的原始会话清单（按后端规范标识分桶保存）。
    pub(crate) host_sessions_by_backend: HashMap<String, Vec<SessionSummary>>,
    /// 建连后需要恢复的历史会话 ID。
    pub(crate) pending_resume: Option<String>,
    /// 建连后恢复历史会话时优先绑定的工作目录。
    pub(crate) pending_resume_cwd: Option<String>,
    /// 当前活跃回合开始时间（用于底部统一流光状态行展示整数秒耗时）。
    pub(crate) turn_started_at: Option<Instant>,
    /// 自增 Prompt 请求编号。
    pub(crate) next_prompt_id: u64,
    /// 当前已派发但尚未收尾的 Prompt ID 队列。
    pub(crate) in_flight_prompts: VecDeque<u64>,
    /// 待发送队列。
    pub(crate) prompt_queue: VecDeque<QueuedPrompt>,
    /// 排队策略（排队等待 vs 即时插话引导）。
    pub(crate) queued_mode: QueuedMode,
    /// 多行对话输入器（原生支持 IME、换行、选区与撤销）。
    pub(crate) composer: TextField,
    /// 最近提交的用户输入历史，供空输入时按上键回填。
    pub(crate) input_history: Vec<String>,
    /// 输入器附加的编辑器上下文胶囊（文件、选区、LSP 诊断）。
    pub(crate) attached_contexts: Vec<AttachedContext>,
    /// 输入器附加的待发截图列表。
    pub(crate) attached_images: Vec<AttachedImage>,
    /// 本草稿内单调递增的图片占位编号（生成 `[图片 #1]`、`[图片 #2]`）。
    pub(crate) next_image_seq: usize,
    /// 已通过补全或文件选择器提交的 `#skill` / `@path` 原子令牌清单（供单键原子删除）。
    pub(crate) composer_committed_atoms: Vec<String>,
    /// 大段粘贴折叠后的原始正文存储表（发送前自动还原，退格删除占位文本时同步回收）。
    pub(crate) pasted_blocks: Vec<composer_paste::PastedTextBlock>,
    /// 本草稿内单调递增的大段粘贴块编号（生成 `[已粘贴 #1 · 42行]`）。
    pub(crate) next_paste_seq: usize,
    /// 输入台是否处于临时展开高输入区模式（发送或清空后自动恢复常态）。
    pub(crate) composer_expanded: bool,
    /// `/`, `#`, `@` 三触发符补全引擎缓存。
    pub(crate) completion: CompletionCache,
    /// 工作区外 `@` 路径单层浅目录 LRU 补全缓存。
    pub(crate) external_completion: external_completion::ExternalPathCompletionCache,
    /// 当前激活的补全弹窗列表。
    pub(crate) completion_menu: Option<CompletionMenu>,
    /// 补全列表选中行索引。
    pub(crate) completion_selected: usize,
    /// 上一次渲染同步补全列表的位置快照。
    pub(crate) completion_suppress_offset: Option<usize>,
    /// 后端上报的可用斜杠命令。
    pub(crate) available_commands: Vec<SlashCommandInfo>,
    /// 后端上报的可配置选项（model / effort / mode / jev / tools 等）。
    pub(crate) config_options: Vec<ConfigOption>,
    /// 后端上报的执行模式列表。
    pub(crate) modes: Vec<ModeInfo>,
    /// 当前激活的执行模式 ID。
    pub(crate) current_mode: String,
    /// 当 `configOptions` 缺省时由后端报告的兜底模型名。
    pub(crate) fallback_model_name: String,
    /// 后端报告的订阅层级（如 Pro / Max）。
    pub(crate) tier: Option<String>,
    /// 上次是否已完成过模型思考等级同步（`model_key`）。
    pub(crate) last_auto_applied_thought: Option<String>,
    /// 当前阻塞等待审批的权限弹窗状态。
    pub(crate) permission: Option<PermissionModalState>,
    /// 当前阻塞等待填写的 `ask_user` 表单状态。
    pub(crate) elicitation: Option<ElicitationModalState>,
    /// 当前打开的高级交互浮层（Connect / Picker / Tree / Goal / Inspector）。
    pub(crate) modal: Option<AgentModal>,
    /// 编辑器 `Cmd/Ctrl+K` 内联快速编辑浮条状态。
    pub(crate) inline_edit: Option<InlineEditState>,
    /// 后台长任务追踪器。
    pub(crate) background: BackgroundTracker,
    /// 子代理生命周期与日志观察器。
    pub(crate) subagents: SubagentTracker,
    /// 已拦截转成置顶 Plan 条的 Todo 调用 ID 集合。
    pub(crate) todo_call_ids: HashSet<String>,
    /// 当前会话绑定的长程自治目标（`/goal`）。
    pub(crate) current_goal: Option<ThreadGoal>,
    /// 异步续跑（后台完成后唤醒空转会话）的最近活动时间戳。
    pub(crate) async_turn_last_event: Option<Instant>,
    pub(crate) async_turn_saw_usage: bool,
    /// 默认是否折叠思考块与任务清单。
    pub(crate) thought_compact: bool,
    pub(crate) todos_compact: bool,
    /// 用户偏好的思考等级与执行模式（新建/恢复会话自动套用）。
    pub(crate) preferred_thought_level: Option<String>,
    pub(crate) preferred_execution_mode: Option<String>,
    /// 展开态读取/检索卡片的逐级揭示行数与回合改动列表折叠态。
    pub(crate) fold_state: fold_state::TimelineFoldState,
    /// 用户显式展开/折叠的条目集合。
    pub(crate) expanded_thoughts: HashSet<u64>,
    pub(crate) expanded_tools: HashSet<u64>,
    /// 已点击「展开全部输出」的长输出工具条目 ID 集合。
    pub(crate) expanded_full_outputs: HashSet<u64>,
    /// 已在时间线中展开查看完整任务清单的 Plan 条目 ID 集合。
    pub(crate) expanded_plans: HashSet<u64>,
    pub(crate) expanded_read_groups: HashSet<u64>,
    /// 用户主动在 Agent 中切换的目标工作区覆盖目录（优先于编辑器当前目录）。
    pub(crate) workspace_override: Option<PathBuf>,
    /// 左侧「项目」分节中已加入的多工作区目录列表。
    pub(crate) workspaces: Vec<PathBuf>,
    /// 侧栏中已折叠收起的工作区路径键集合。
    pub(crate) collapsed_workspaces: HashSet<String>,
    /// 侧栏中已点击「展开更多」显示全部对话的工作区路径键集合。
    pub(crate) expanded_all_workspaces: HashSet<String>,
    /// 置顶 Plan 条是否展开全文。
    pub(crate) plan_expanded: bool,
    /// 置顶 Changed Files 条是否展开文件列表。
    pub(crate) files_strip_expanded: bool,
    /// 右上角悬浮状态面板当前展开的标签页：`Some(0)` 计划、`Some(1)` 改动文件、`Some(2)` 子代理。
    pub(crate) pinned_hud_tab: Option<u8>,
    /// 对话时间线纵向滚动偏移（逻辑像素）。
    pub(crate) timeline_scroll: f32,
    /// 对话时间线平滑滚动目标偏移（逻辑像素）。
    pub(crate) timeline_scroll_target: Option<f32>,
    /// 对话时间线最大可滚动距离（绘制帧更新）。
    pub(crate) timeline_max_scroll: f32,
    /// 左侧并行线程列表纵向滚动偏移（逻辑像素）。
    pub(crate) thread_list_scroll: f32,
    /// 左侧并行线程列表平滑滚动目标偏移（逻辑像素）。
    pub(crate) thread_list_scroll_target: Option<f32>,
    /// 左侧并行线程列表最大可滚动距离（绘制帧更新）。
    pub(crate) thread_list_max_scroll: f32,
    /// 平滑滚动插值上一帧时间戳。
    pub(crate) scroll_glide_at: Option<Instant>,
    /// 离散列表（浮层选择器 / 分支树）滚轮像素累计器。
    pub(crate) modal_wheel_accum: f32,
    /// 筛选结果默认展开，手动收起的分组不影响普通会话列表。
    pub(crate) filtered_collapsed_workspaces: HashSet<String>,
    pub(crate) filtered_chats_collapsed: bool,
    /// 左侧「其他对话」折叠分组是否展开。
    pub(crate) sidebar_chats_expanded: bool,
    /// 新消息到达时自动吸附滚动到底部。
    pub(crate) auto_follow: bool,
    /// 当前激活会话的每请求上下文占用历史点（供上下文窗口底部趋势折线图使用）。
    /// 当前激活会话累计请求计数。
    pub(crate) context_requests: u32,
    /// 最近一轮上报的精确 Token 用量（含 `cached_read_tokens` 缓存命中数）。
    pub(crate) last_turn_usage: Option<TurnUsage>,
    /// 最近一次获取的内置内核系统提示词与工具暴露快照（供上下文窗口精确拆分使用）。
    pub(crate) last_system_prompt: Option<SystemPromptSnapshot>,
    /// 标记当前下发的 `InspectSystemPrompt` 是否仅用于静默刷新上下文窗口而非打开纯文本审查页。
    pub(crate) pending_context_refresh: bool,
    /// 本会话内累计通过工具修改过的文件差异快照（按路径去重更新）。
    pub(crate) changed_files: Vec<ToolDiff>,
    /// 异步 markdown + `winc_typeset` 排版缓存。
    pub(crate) markdown_cache: AgentMarkdownCache,
    /// 当前在助手回复正文中拖选的文本选区。
    pub(crate) text_selection: Option<text_select::AgentTextSelection>,
    /// 本帧内解码的工具图片像素缓存（带容量上限防止长会话内存泄漏）。
    pub(crate) image_cache: HashMap<String, AgentDecodedImage>,
    /// 已解码失败的图片缓存键集合（负向缓存：避免缺失/损坏图片每帧重复触盘或 base64 解码）。
    pub(crate) image_decode_failed: HashSet<String>,
    /// 来自 `models.dev` 的模型 SVG 图标与着色光栅化缓存。
    pub(crate) model_logos: model_logos::ModelLogoCache,
    /// 面板内轻提示消息 `(文本, 是否错误, 触发时间)`。
    pub(crate) toast: Option<(String, bool, Instant)>,
    /// 自增 Connect 探测请求号。
    pub(crate) next_connect_request_id: u64,
    /// 当内置内核尚未完成 `SessionReady` 时暂存的 `models.json` 热重载请求（含可选目标 `provider/model`）。
    pub(crate) pending_builtin_model_reload: Option<Option<String>>,
    /// 从 AI 设置触发系统提示词审查时，若会话尚在建连则待 `SessionReady` 后自动拉起审查浮层。
    pub(crate) pending_system_prompt_inspect: bool,
    /// 正在就地编辑的历史用户消息状态（提交后切换分支节点并发送新消息）。
    pub(crate) history_edit: Option<history_edit::HistoryMessageEditState>,
    /// 等待 `/tree` 分支回放完成后立即发送的新分支提示词载荷。
    pub(crate) pending_branch_prompt: Option<history_edit::PendingBranchPrompt>,
    /// 等待 Tree 分支回放完成后带回输入框的用户正文。
    pub(crate) pending_tree_input: Option<String>,
    /// 左侧线程栏当前选中的筛选关键字（空表示显示全部）。
    pub(crate) sidebar_filter: TextField,
    /// 侧栏会话来源条件，切换工作区模式时保留。
    pub(crate) sidebar_backend_filter: sidebar_filter::SourceFilter,
    /// 统一 `WorkerRuntime` 托管的并行/异构 Worker 快照列表（展示于右上角 Worker HUD）。
    pub(crate) managed_workers: Vec<winc_agent::WorkerDetailSnapshot>,
    /// 自增 `/btw` 旁路追问请求序号。
    pub(crate) next_btw_id: u64,
    /// 当前切入的子 Agent / Worker 实时工作视图状态（`None` 表示处于主会话视图）。
    pub(crate) child_view: Option<subagent_view::ChildAgentViewState>,
    pub(crate) child_tabs: Vec<child_tabs::ChildTab>,
    /// 缓存的内置内核 Code Mode 暴露模式（避免绘制帧频繁读盘 `models.json`）。
    pub(crate) cached_code_mode: winc_agent::kernel::tools::exposure::ToolMode,
    /// 是否已完成过 `cached_code_mode` 的首次磁盘读取（避免每次开关面板重复读盘）。
    pub(crate) code_mode_loaded: bool,
    /// 本轮是否执行过可能修改工作区文件的工具（只读回合结束时不触发全量缓存失效与工作区重载）。
    pub(crate) turn_touched_workspace: bool,
    /// 当前在「设置 → AI」框架内嵌激活的 Agent 配置子页（`None` 表示普通设置列表）。
    pub(crate) settings_subpage: Option<SettingsAgentSubpage>,
    /// 缓存的全局 `Needs You` 待处理条目数量（用于顶栏轻量徽标展示）。
    pub(crate) personal_inbox_pending: usize,
    pub(crate) schedule_jobs: HashMap<String, winc_agent::schedule::ScheduleJob>,
    /// 当前对话绑定的活跃 Personal Bot（`(id, name)`，`None` 表示普通交互会话）。
    pub(crate) active_bot: Option<(String, String)>,
    /// 待在 `SessionReady` 后补发的 `__bind_bot__` 标识。
    pub(crate) pending_bot_bind: Option<String>,
    /// 左侧 Agent 侧栏独立「Bots」分区的轻量缓存快照（零每帧读盘）。
    pub(crate) sidebar_bots: Vec<daemon_bots::SidebarBotEntry>,
    /// 左侧侧栏多选中的冷历史会话键集合（`backend|session_id`）。
    pub(crate) sidebar_selected_sessions: HashSet<String>,
    /// 正在处理来自 `sai daemon` 的下行 `Prompt` 时置为 `true`，防止回环回声重复上报。
    pub(crate) suppress_mirror_prompt: bool,
}

impl Default for AgentState {
    fn default() -> Self {
        let prefs = AgentPrefs::load();
        let input_history = prefs.input_history.clone();
        let mut composer = TextField::multiline();
        composer.set_history(input_history.clone());
        let mut transcript = Transcript::new();
        transcript.default_thought_display = if prefs.thought_compact {
            winc_agent::transcript::ThoughtDisplay::Collapsed
        } else {
            winc_agent::transcript::ThoughtDisplay::Preview
        };
        transcript.default_plan_expanded = !prefs.todos_compact;

        Self {
            open: false,
            maximized: false,
            workspace_ui: Default::default(),
            dock_left: false,
            hide_welcome_editor: true,
            width: DEFAULT_AGENT_WIDTH,
            motion: None,
            grow: None,
            activated: false,
            host: None,
            last_cwd: None,
            queued_mode: prefs.queued_mode,
            thought_compact: prefs.thought_compact,
            todos_compact: prefs.todos_compact,
            preferred_thought_level: prefs.thought_level.clone(),
            preferred_execution_mode: prefs.execution_mode.clone(),
            prefs,
            model_picker_prefs: model_picker::ModelPickerPrefs::load(),
            busy: false,
            connecting: false,
            agent_banner: "sai-kernel".into(),
            active_tab_key: "tab-1".into(),
            next_tab_seq: 2,
            tab_order: vec!["tab-1".into()],
            agent_tabs_scroll: 0.0,
            agent_tabs_max_scroll: 0.0,
            agent_tabs_reveal: None,
            active_backend: "builtin".into(),
            active_backend_spec: "builtin".into(),
            initialized_backends: HashSet::new(),
            backend_banners: HashMap::new(),
            discarded_session_ready: HashMap::new(),
            superseded_fg_sessions: HashMap::new(),
            transcript,
            parallel_sessions: HashMap::new(),
            recent_sessions: Vec::new(),
            discovered_disk_sessions: Vec::new(),
            last_disk_session_scan: None,
            host_sessions_by_backend: HashMap::new(),
            pending_resume: None,
            pending_resume_cwd: None,
            turn_started_at: None,
            next_prompt_id: 1,
            in_flight_prompts: VecDeque::new(),
            prompt_queue: VecDeque::new(),
            composer,
            input_history,
            attached_contexts: Vec::new(),
            attached_images: Vec::new(),
            next_image_seq: 0,
            composer_committed_atoms: Vec::new(),
            pasted_blocks: Vec::new(),
            next_paste_seq: 0,
            composer_expanded: false,
            completion: CompletionCache::default(),
            external_completion: external_completion::ExternalPathCompletionCache::default(),
            completion_menu: None,
            completion_selected: 0,
            completion_suppress_offset: None,
            available_commands: Vec::new(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: String::from("default"),
            fallback_model_name: String::new(),
            tier: None,
            last_auto_applied_thought: None,
            permission: None,
            elicitation: None,
            modal: None,
            inline_edit: None,
            history_edit: None,
            pending_branch_prompt: None,
            pending_tree_input: None,
            background: BackgroundTracker::default(),
            subagents: SubagentTracker::default(),
            todo_call_ids: HashSet::new(),
            current_goal: None,
            async_turn_last_event: None,
            async_turn_saw_usage: false,
            fold_state: fold_state::TimelineFoldState::default(),
            expanded_thoughts: HashSet::new(),
            expanded_tools: HashSet::new(),
            expanded_full_outputs: HashSet::new(),
            expanded_plans: HashSet::new(),
            expanded_read_groups: HashSet::new(),
            workspace_override: None,
            workspaces: Vec::new(),
            collapsed_workspaces: HashSet::new(),
            expanded_all_workspaces: HashSet::new(),
            plan_expanded: false,
            files_strip_expanded: false,
            pinned_hud_tab: None,
            timeline_scroll: 0.0,
            timeline_scroll_target: None,
            timeline_max_scroll: 0.0,
            thread_list_scroll: 0.0,
            thread_list_scroll_target: None,
            thread_list_max_scroll: 0.0,
            scroll_glide_at: None,
            modal_wheel_accum: 0.0,
            filtered_collapsed_workspaces: HashSet::new(),
            filtered_chats_collapsed: false,
            sidebar_chats_expanded: false,
            auto_follow: true,
            context_requests: 0,
            last_turn_usage: None,
            last_system_prompt: None,
            pending_context_refresh: false,
            changed_files: Vec::new(),
            markdown_cache: AgentMarkdownCache::default(),
            text_selection: None,
            image_cache: HashMap::new(),
            image_decode_failed: HashSet::new(),
            model_logos: model_logos::ModelLogoCache::default(),
            toast: None,
            next_connect_request_id: 1,
            pending_builtin_model_reload: None,
            pending_system_prompt_inspect: false,
            sidebar_filter: TextField::default(),
            sidebar_backend_filter: sidebar_filter::SourceFilter::All,
            managed_workers: Vec::new(),
            next_btw_id: 1,
            child_view: None,
            child_tabs: Vec::new(),
            cached_code_mode: winc_agent::kernel::tools::exposure::ToolMode::Direct,
            code_mode_loaded: false,
            turn_touched_workspace: false,
            settings_subpage: None,
            personal_inbox_pending: 0,
            schedule_jobs: HashMap::new(),
            active_bot: None,
            pending_bot_bind: None,
            sidebar_bots: Vec::new(),
            sidebar_selected_sessions: HashSet::new(),
            suppress_mirror_prompt: false,
        }
    }
}

impl AgentState {
    /// 判断对话输入框与面板在当前是否应接收 Enter 直接发送消息。
    pub(crate) fn submit_with_enter(&self, config: &winc_config::Config) -> bool {
        config.agent_submit_with_enter.unwrap_or(true)
    }

    /// 记录并去重更新最近工具改写过的文件差异（用于顶栏 Changed Files 快速预览与回看）。
    pub(crate) fn record_tool_diffs(&mut self, diffs: &[ToolDiff]) {
        for diff in diffs {
            if let Some(existing) = self.changed_files.iter_mut().find(|d| d.path == diff.path) {
                existing.new_text = diff.new_text.clone();
            } else {
                self.changed_files.push(diff.clone());
            }
        }
    }

    /// 推送一条短暂显示在 Agent 顶栏/底部的状态提示。
    pub(crate) fn push_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some((message.into(), is_error, Instant::now()));
    }
}

impl App {
    /// 判断 Agent 功能模块是否对用户可见（配置开启，或用户已打开/激活过）。
    pub(crate) fn agent_enabled(&self) -> bool {
        self.config.agent_enabled == Some(true) || self.agent.activated || self.agent.open
    }

    /// 返回 Agent 停靠栏最大化动画进度（`0.0..=1.0`）。
    pub(crate) fn agent_fill(&self) -> f32 {
        match self.agent.grow {
            Some(clock) if self.agent.maximized => clock.progress(),
            Some(clock) => 1.0 - clock.progress(),
            None if self.agent.maximized && !self.agent.workspace_ui.editor => 1.0,
            None => 0.0,
        }
    }

    /// 返回 Agent 停靠栏的展开比例（`0.0..=1.0`）以及是否独占编辑器主栏。
    pub(crate) fn agent_shown(&self) -> f32 {
        match &self.agent.motion {
            Some(motion) => motion.share(self.agent.open),
            None => f32::from(u8::from(self.agent.open)),
        }
    }

    /// 返回当前是否允许用户点击状态栏按钮切换 Agent 停靠栏。
    pub(crate) fn agent_button(&self) -> bool {
        self.agent_enabled()
    }

    /// 返回当前 Winc 实例读写 `models.json` 的权威路径（兼容无 `sai` 独立安装与 Windows 便携版）。
    pub(crate) fn agent_models_path(&self) -> Option<PathBuf> {
        connect::store_path::resolve_winc_models_path()
    }

    /// 由 Winc 的 `ai.*` 设置、Agent 偏好与统一配置路径组装内置内核启动配置。
    pub(crate) fn agent_launch_config(&self) -> BuiltinLaunchConfig {
        let storage = connect::store_path::resolve_winc_launch_storage_paths();
        let winc_bridge = if self.config.agent_bridge_winc_ai != Some(false) {
            Some(WincAiBridge {
                protocol: self.config.ai_protocol.map(|p| p.key().to_string()),
                base_url: self.config.ai_base_url.clone(),
                api_key: self.config.ai_api_key.clone(),
                model: self.config.ai_model.clone(),
                headers: self
                    .config
                    .ai_headers
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            })
        } else {
            None
        };
        BuiltinLaunchConfig {
            compaction_reports: true,
            input_predictions: true,
            fallback_instruction_file: self.agent.prefs.instruction_file.as_ref().map(PathBuf::from),
            models_path: storage.models_path,
            sessions_dir: storage.sessions_dir,
            memories_dir: storage.memories_dir,
            winc_bridge,
            ..BuiltinLaunchConfig::default()
        }
    }

    /// 切换右侧 Agent 停靠栏打开/关闭状态；打开时自动将焦点移入多行输入框。
    pub(crate) fn toggle_agent(&mut self) {
        if self.agent.open && self.focus.in_agent() {
            self.close_agent();
        } else {
            self.open_agent();
        }
    }

    /// 打开 Agent 停靠栏并惰性初始化内核；若当前处于无打开文件的欢迎页，则自动隐藏欢迎页。
    pub(crate) fn open_agent(&mut self) {
        let was_open = self.agent.open;
        let from = self.agent_shown();
        self.agent.open = true;
        self.agent.activated = true;
        if !was_open {
            self.update_state(|state| state.agent_open = true);
        }
        if !was_open && self.editor.active.is_none() {
            self.agent.hide_welcome_editor = true;
            self.state.agent_hide_welcome = true;
        }
        self.ensure_agent_started();
        if !self.agent.code_mode_loaded {
            self.refresh_cached_agent_code_mode();
        }
        if self.agent.recent_sessions.is_empty() {
            self.request_async_session_discovery(false);
        }
        if !cfg!(test) && self.agent.sidebar_bots.is_empty() {
            self.refresh_agent_sidebar_bots_disk_only();
        }
        if !was_open {
            self.agent.motion = self
                .clock(SIDEBAR_ANIMATION)
                .map(|clock| AgentPanelMotion { from, clock });
        }
        // 【Winc Agent】【返回对话】从编辑器附加选区或诊断时显示对话输入框
        self.agent.workspace_ui.usage = None;
        self.focus = self.agent_content_focus();
        self.reset_blink();
        self.relayout();
        self.request_redraw();
    }

    /// 收起右侧 Agent 停靠栏（保留后台运行中的会话与任务状态）。
    pub(crate) fn close_agent(&mut self) {
        if !self.agent.open {
            return;
        }
        let from = self.agent_shown();
        self.cancel_agent_btw_request_only();
        self.agent.maximized = false;
        self.restore_ide_view();
        self.agent.workspace_ui = Default::default();
        self.agent.open = false;
        if !self.is_agent_modal_embedded_in_settings() {
            self.agent.modal = None;
            self.agent.pending_system_prompt_inspect = false;
        }
        self.agent.completion_menu = None;
        self.agent.timeline_scroll_target = None;
        self.agent.thread_list_scroll_target = None;
        self.update_state(|state| { state.agent_open = false; state.agent_maximized = false; });
        self.agent.motion = self
            .clock(SIDEBAR_ANIMATION)
            .map(|clock| AgentPanelMotion { from, clock });
        if self.focus.in_agent() {
            self.focus = Focus::Editor;
        }
        self.relayout();
        self.request_redraw();
    }

    /// 切换 Agent 停靠方向（编辑区左侧 / 右侧）并持久化至状态。
    pub(crate) fn toggle_agent_dock_side(&mut self) {
        if !self.agent.open {
            self.open_agent();
        }
        self.agent.dock_left = !self.agent.dock_left;
        self.state.agent_dock_left = self.agent.dock_left;
        self.relayout();
        self.request_redraw();
    }

    /// 设置是否在 Agent 打开且无文件标签时隐藏空欢迎面板并持久化至状态。
    ///
    /// 参数:
    /// - `hide`: `true` 隐藏空欢迎页让 Agent 占满工作列；`false` 恢复显示欢迎页
    pub(crate) fn set_agent_hide_welcome(&mut self, hide: bool) {
        self.agent.hide_welcome_editor = hide;
        self.state.agent_hide_welcome = hide;
        self.relayout();
        self.request_redraw();
    }

    /// 当前是否正处于「Agent 已打开且自动隐藏空欢迎面板」状态（打开任意文件后自动恢复编辑区）。
    pub(crate) fn agent_hiding_welcome(&self) -> bool {
        self.agent.open && !self.agent.workspace_ui.editor && self.agent.hide_welcome_editor && self.editor.active.is_none()
    }
}
