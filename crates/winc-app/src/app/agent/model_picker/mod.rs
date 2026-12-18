//! 【Winc Agent】【模型选择器模块】参考 Magpie 模型列表组件重构的独立模型选择与管理状态层：
//! - 规范模型原厂识别、分组与 `orderJoin` 拼合（`catalog`）；
//! - 版本号解析、自然数值排序与上下文容量短标提取（`version`）；
//! - 按后端持久化的显隐白/黑名单与自定义显示顺序（`prefs`）；
//! - 双列导航、自动折叠、搜索筛选与视图行构建（`state`）；
//! - 显隐切换、排序移动、批量二段确认、键盘与滚轮交互（`state_ops`）；
//! - `App` 侧打开、切换、持久化与控件点击/拖拽动作（`actions`）。

mod actions;
pub(crate) mod catalog;
pub(crate) mod prefs;
mod state;
mod state_ops;
mod version;

pub(crate) use catalog::{infer_maker, maker_rank};
#[cfg(test)]
pub(crate) use prefs::BackendModelPrefs;
pub(crate) use prefs::ModelPickerPrefs;
pub(crate) use state::{DisplayRow, ModelPickerState, OrderDragState};
pub(crate) use version::{extract_context_short, sort_indices_by_version};

use crate::field::TextField;

/// 【Winc Agent】【模型选择器】结构化模型候选项，显式拆分供应商、原厂厂商、展示名与容量短标。
#[derive(Debug, Clone)]
pub(crate) struct ModelEntry {
    /// 提交给后端的完整模型引用（如 `"workbuddy/deepseek-v4.1-flash"` 或外部后端原始值）。
    pub(crate) id: String,
    /// 结构化的本地供应商标识；仅内置内核存在 `provider/` 前缀时为 `Some`。
    pub(crate) provider: Option<String>,
    /// 剥离本地供应商前缀后的模型标识（供展示兜底与名称检索）。
    pub(crate) model_name: String,
    /// 后端上报的展示名称（空或与 `id` 一致时视图层回退 `model_name`）。
    pub(crate) label: String,
    /// 附加说明（如协议、上下文容量、思考能力等，供搜索与悬停查看）。
    pub(crate) detail: String,
    /// 是否为当前会话正在使用的生效模型（始终展示且不可隐藏）。
    pub(crate) active: bool,
    /// 推导出的模型原厂图标键（如 `"deepseek"` / `"anthropic"`；未知厂商为空串）。
    pub(crate) maker_key: String,
    /// 推导出的模型原厂分组显示名（如 `"DeepSeek"` / `"Anthropic"` / `"其他"`）。
    pub(crate) maker_label: String,
    /// 紧凑上下文容量短标（如 `"1M"`、`"960K"`、`"200K"`；无容量信息时为空串）。
    pub(crate) context_short: String,
}

impl ModelEntry {
    /// 返回本地供应商标识切片，无归属供应商时返回空串。
    ///
    /// 返回:
    /// - 供应商 ID 切片
    pub(crate) fn provider_str(&self) -> &str {
        self.provider.as_deref().unwrap_or("")
    }

    /// 返回行内展示名称：优先使用有区分度的 `label`，否则回退纯模型名 `model_name`。
    ///
    /// 返回:
    /// - 用于列表主列显示的模型名称切片
    pub(crate) fn display_label(&self) -> &str {
        let trimmed = self.label.trim();
        if trimmed.is_empty() || trimmed == self.id {
            &self.model_name
        } else {
            trimmed
        }
    }

    /// 构造模型行主体的悬停完整提示文案（含当前模型状态与完整模型引用）。
    ///
    /// 返回:
    /// - 多行悬停提示文本
    pub(crate) fn tooltip_text(&self) -> String {
        let label = self.label.trim();
        let mut text = if label.is_empty() || label == self.id {
            self.id.clone()
        } else {
            format!("{label}\n{}", self.id)
        };
        if self.active {
            text.insert_str(0, "当前模型 · ");
        }
        text
    }
}

/// 【Winc Agent】【模型选择器】顶栏分组维度切换（对齐 Magpie「按供应商 | 按厂商」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ModelGroupBy {
    /// 按已配置的供应商分桶展示。
    Provider,
    /// 按模型原厂（Anthropic / `OpenAI` / Google / `DeepSeek` 等）分桶展示。
    Maker,
}

/// 【Winc Agent】【模型选择器】工具栏主视图分段（对齐 Magpie「全部 | 已显示 | 排序」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ModelPickerTab {
    /// 展示全部模型（已隐藏模型置灰可重新勾选）。
    All,
    /// 仅展示当前已勾选显示的模型（本次刚取消的项暂留原地防跳动）。
    Shown,
    /// 扁平排序视图：支持鼠标拖拽与 `Alt+↑/↓` 自定义显示顺序。
    Order,
}

/// 【Winc Agent】【模型选择器】浮层内文本输入焦点归属。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelPickerFocus {
    /// 顶部模型搜索框。
    Search,
    /// 底部自定义上下文上限输入框。
    ContextInput,
}

/// 【Winc Agent】【模型选择器】在浮层中按下回车时应执行的语义动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ModelPickerEnterAction {
    /// 提交自定义上下文上限文本。
    SubmitCustomContext,
    /// 确认切换当前高亮模型。
    CommitSelectedModel,
}

/// 【Winc Agent】【模型选择器】底栏批量操作二段确认状态分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BulkArmKind {
    /// 首次点击「全部隐藏」后等待二次确认。
    HideAll,
    /// 首次点击「全部显示」后等待二次确认。
    ShowAll,
}

/// 【Winc Agent】【模型选择器】底栏上下文上限折叠面板与自定义输入子状态。
#[derive(Default)]
pub(crate) struct ContextLimitEditorState {
    /// 是否展开预设档位与自定义入口区。
    pub(crate) open: bool,
    /// 是否展开自定义 Token 上限输入框。
    pub(crate) custom_open: bool,
    /// 自定义上下文上限文本框（支持 `128k` / `256k` / `1m` / `max`）。
    pub(crate) input: TextField,
    /// 输入校验失败时的行内错误提示。
    pub(crate) error: Option<String>,
}

/// 【Winc Agent】【模型选择器】Magpie 风格双列模型列表的细粒度控件命中枚举。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelPickerHit {
    /// 切换顶栏分组方式（按供应商 / 按厂商）。
    GroupBy(ModelGroupBy),
    /// 切换工具栏视图标签（全部 / 已显示 / 排序）。
    Tab(ModelPickerTab),
    /// 点击左侧栏顶部「全部供应商 / 全部厂商」导航行。
    RailAll,
    /// 点击左侧栏顶部「全部」三态复选框。
    RailAllCheck,
    /// 点击左侧栏第 `idx` 个分组导航行。
    RailGroup(usize),
    /// 点击左侧栏第 `idx` 个分组的三态复选框（一键显隐该分组全部可选模型）。
    RailGroupCheck(usize),
    /// 点击右侧第 `idx` 个分组标题的折叠/展开开关。
    GroupFold(usize),
    /// 点击右侧第 `idx` 个分组标题悬停显示的「全部隐藏 / 全部显示」快捷按钮。
    GroupToggleAll(usize),
    /// 点击右侧第 `row_pos` 条模型行末端的勾选按钮（仅切换显示状态，不关闭浮层）。
    ModelCheck(usize),
    /// 按住或悬停排序视图中的第 `order_pos` 条模型行（支持拖拽排序）。
    OrderRow(usize),
    /// 点击排序视图第 `order_pos` 条模型行的上移按钮。
    OrderMoveUp(usize),
    /// 点击排序视图第 `order_pos` 条模型行的下移按钮。
    OrderMoveDown(usize),
    /// 切换底栏「只显示我勾选的模型」白名单开关。
    ToggleOnlyPicked,
    /// 点击底栏「全部隐藏」（两步确认）。
    HideAll,
    /// 点击底栏「全部显示」（两步确认）。
    ShowAll,
    /// 点击排序视图底栏「默认排序」恢复智能排序。
    ResetOrder,
}
