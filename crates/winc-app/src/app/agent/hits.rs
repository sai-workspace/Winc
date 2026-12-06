//! 本帧绘制时记录的 Agent 区域命中目标，供鼠标点击、悬停和滚轮转发使用。
//!
//! 全部类型均为 `Copy` 轻量枚举（或通过数组下标索引附加数据），每帧绘制前在 [`Hits::clear`] 清空。

use std::sync::Arc;

use cpui_render::Rect;

use super::ConnectFormField;

/// Agent 界面中的可点击与可悬停控件标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentHit {
    /// 顶部标题栏按钮：切换会话列表下拉或跳转选择器。
    HeaderThreadSwitcher,
    /// 顶部新建会话按钮（`+`）。
    HeaderNewThread,
    /// 顶部打开 `/tree` 会话树。
    HeaderTree,
    /// 顶部打开 `/connect` 供应商向导。
    HeaderConnect,
    /// 顶部打开 `/goal` 长程目标控制弹窗。
    HeaderGoal,
    /// 顶部打开 `/system-prompt` 提示词审查器。
    HeaderInspector,
    /// 切换 Cursor 右侧分栏 / Codex 宽屏双栏最大化。
    HeaderMaximize,
    /// 收起右侧 Agent 停靠栏。
    HeaderClose,
    /// 切换新消息自动滚到底部。
    HeaderAutoFollow,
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
    /// 折叠或展开置顶 Plan / Todo 任务清单条。
    TogglePlan,
    /// 折叠或展开置顶 Changed Files 条。
    ToggleFilesStrip,
    /// 点击变更文件列表第 `idx` 项打开原生差异视图。
    OpenChangedDiff(usize),
    /// 折叠或展开时间线中第 `item_id` 条思考块。
    ThoughtToggle(u64),
    /// 折叠或展开时间线中第 `item_id` 条工具块。
    ToolToggle(u64),
    /// 折叠或展开时间线中第 `group_id` 组批量只读探索摘要。
    ReadGroupToggle(u64),
    /// 点击时间线中第 `diff_idx` 条工具差异打开原生标签对比。
    ToolDiffOpen(usize),
    /// 复制时间线内第 `code_id` 个代码块。
    CodeCopy(u64),
    /// 将第 `code_id` 个代码块插入当前焦点编辑器。
    CodeInsert(u64),
    /// 复制时间线内第 `entry_id` 条助手回复全文。
    AssistantCopy(u64),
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
    /// `ask_user` 提问表单中选中第 `idx` 个选项。
    ElicitationOption(usize),
    /// 聚焦 `ask_user` 自定义输入文本框。
    ElicitationCustomInput,
    /// `ask_user` 上一题。
    ElicitationPrev,
    /// `ask_user` 下一题。
    ElicitationNext,
    /// 提交 `ask_user` 表单。
    ElicitationSubmit,
    /// 取消 `ask_user` 表单。
    ElicitationCancel,
    /// 聚焦多行对话框输入器。
    ComposerInput,
    /// 打开或快速附加当前活动文件及诊断上下文。
    ComposerAttachContext,
    /// 切换「自动附带当前文件选区与诊断」。
    ComposerToggleAutoAttach,
    /// 移除第 `idx` 个已附加编辑器上下文胶囊。
    ComposerRemoveContext(usize),
    /// 移除第 `idx` 张待发送截图。
    ComposerRemoveImage(usize),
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
    /// 选中补全弹窗中的第 `idx` 项。
    CompletionItem(usize),
    /// 点击模态框半透明遮罩（可关闭类模态）。
    ModalBackdrop,
    /// 关闭当前模态框。
    ModalClose,
    /// `/connect` 预设供应商卡片第 `idx` 项。
    ConnectPreset(usize),
    /// `/connect` 表单输入字段。
    ConnectField(ConnectFormField),
    /// `/connect` 协议切换按钮。
    ConnectProtocolToggle,
    /// `/connect` 上一步。
    ConnectBack,
    /// `/connect` 下一步 / 立即连接测试。
    ConnectNext,
    /// `/connect` 直接保存写入配置。
    ConnectSave,
    /// `/connect` 选择探索返回的模型列表第 `idx` 项。
    ConnectModel(usize),
    /// 通用选择器第 `idx` 行。
    PickerItem(usize),
    /// `/tree` 节点列表第 `idx` 行。
    TreeItem(usize),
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
    /// `/system-prompt` 切换查看工具 Schema 列表。
    InspectorToggleTools,
    /// `Ctrl/Cmd+K` 内联快速编辑：采纳或执行。
    InlineEditApply,
    /// `Ctrl/Cmd+K` 内联快速编辑：拒绝或关闭。
    InlineEditCancel,
    /// 点击 `Ctrl/Cmd+K` 内联输入框区域。
    InlineEditInput,
}

/// 每帧收集到的 Agent 界面几何区域与索引表。
#[derive(Default)]
pub(crate) struct AgentHits {
    /// 全部交互控件矩形（靠前的命中优先级最高）。
    pub(crate) regions: Vec<(Rect, AgentHit)>,
    /// 本帧 Agent 面板主对话工作区外框（不含左侧并行线程栏）。
    pub(crate) main_area: Rect,
    /// 本帧底部悬浮输入台卡片矩形（供下拉浮层缺省锚定）。
    pub(crate) composer_card: Option<Rect>,
    /// 本帧 Agent 面板对话时间线主体内容区矩形。
    pub(crate) timeline_rect: Rect,
    /// 本帧 Agent 面板时间线滚动条轨道矩形。
    pub(crate) scrollbar_track: Rect,
    /// 本帧 Agent 面板时间线滚动条滑块矩形。
    pub(crate) scrollbar_thumb: Rect,
    /// 本帧补全弹窗整体矩形（防止点穿到时间线）。
    pub(crate) completion_card: Option<Rect>,
    /// 本帧模态框主体卡片矩形（区分卡片内外点击）。
    pub(crate) modal_card: Option<Rect>,
    /// 本帧 `Ctrl/Cmd+K` 内联编辑浮条矩形。
    pub(crate) inline_edit_card: Option<Rect>,
    /// 代码块编号与源码内容映射，供 `CodeCopy` / `CodeInsert` 即时取用。
    pub(crate) code_blocks: Vec<(u64, Arc<str>)>,
    /// 助手回复编号与 Markdown 原文映射，供 `AssistantCopy` 即时复制。
    pub(crate) assistant_texts: Vec<(u64, Arc<str>)>,
    /// 工具 diffs 与图片 Key 列表，供时间线索引访问。
    pub(crate) image_keys: Vec<String>,
    /// 左侧线程栏/侧栏可滚动列表外框。
    pub(crate) thread_list_rect: Rect,
    /// 工具差异详情数组（用于从时间线行跳转 `DiffView`）。
    pub(crate) tool_diffs: Vec<winc_agent::acp::ToolDiff>,
}

impl AgentHits {
    /// 清空全部本帧缓存并保留堆容量。
    pub(crate) fn clear(&mut self) {
        self.regions.clear();
        self.main_area = Rect::default();
        self.composer_card = None;
        self.timeline_rect = Rect::default();
        self.scrollbar_track = Rect::default();
        self.scrollbar_thumb = Rect::default();
        self.completion_card = None;
        self.modal_card = None;
        self.inline_edit_card = None;
        self.code_blocks.clear();
        self.assistant_texts.clear();
        self.image_keys.clear();
        self.thread_list_rect = Rect::default();
        self.tool_diffs.clear();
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
