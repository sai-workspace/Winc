//! 【Winc Agent】【会话来源】侧栏共用的来源标签、筛选选项与会话检索。

use super::App;
use super::sessions::ThreadListRow;
use winc_i18n::t;

/// 来源条件始终按规范后端标识匹配，避免同名模型或同编号会话相互干扰。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceFilter {
    All,
    Acp,
    Backend(&'static str),
}

/// 侧栏筛选按钮，保留已有按钮编号，显示顺序按来源类别和具体后端分组。
pub(crate) const FILTERS: [(u8, SourceFilter); 6] = [
    (0, SourceFilter::All),
    (1, SourceFilter::Backend("builtin")),
    (5, SourceFilter::Acp),
    (2, SourceFilter::Backend("agy")),
    (3, SourceFilter::Backend("codex")),
    (4, SourceFilter::Backend("claude")),
];

/// 【Winc Agent】【来源名称】按规范标识 id 返回筛选项与会话行共用的后端名称。
fn backend_label(id: &str) -> String {
    if id == "builtin" {
        t!("agent-sidebar-builtin").to_owned()
    } else {
        winc_agent::backend_display_badge(id)
    }
}

impl SourceFilter {
    /// 【Winc Agent】【来源筛选】返回当前筛选项在界面上显示的短名称。
    pub(crate) fn label(self) -> String {
        match self {
            Self::All => t!("agent-sidebar-all").to_owned(),
            Self::Acp => "ACP".to_owned(),
            Self::Backend(id) => backend_label(id),
        }
    }

    /// 【Winc Agent】【来源筛选】返回按钮编号 slot 的条件，未知编号不改变当前选择。
    pub(crate) fn from_slot(slot: u8) -> Option<Self> {
        FILTERS
            .iter()
            .find(|entry| entry.0 == slot)
            .map(|entry| entry.1)
    }

    /// 【Winc Agent】【来源筛选】返回会话 row 是否属于当前来源。
    fn matches(self, row: &ThreadListRow) -> bool {
        match self {
            Self::All => true,
            Self::Acp => row.is_acp(),
            Self::Backend(id) => row.backend == id,
        }
    }
}

impl ThreadListRow {
    /// 【Winc Agent】【识别来源】根据本行所属后端判断是否为外部 ACP，守护进程单独归类。
    fn is_acp(&self) -> bool {
        !matches!(self.backend.as_str(), "" | "builtin" | "daemon")
    }

    /// 【Winc Agent】【来源显示】返回徽标、搜索和悬停提示共用的来源名称。
    pub(crate) fn source_label(&self) -> String {
        let label = backend_label(&self.backend);
        if self.is_acp() {
            format!("ACP · {label}")
        } else {
            label
        }
    }

    /// 【Winc Agent】【会话搜索】返回会话内容摘要和归属信息是否包含已转为小写的 query。
    fn matches_query(&self, query: &str) -> bool {
        query.is_empty()
            || [
                &self.title,
                &self.subtitle,
                &self.session_id,
                &self.backend,
                &self.cwd,
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(query))
            || self.source_label().to_lowercase().contains(query)
    }
}

impl App {
    /// 【Winc Agent】【筛选状态】返回侧栏当前是否设置了搜索词或限定了来源。
    pub(crate) fn sidebar_filtering(&self) -> bool {
        self.agent.sidebar_backend_filter != SourceFilter::All
            || !self.agent.sidebar_filter.text().trim().is_empty()
    }

    /// 【Winc Agent】【项目分组】按 idx 切换项目分组的折叠状态，筛选时只调整当前结果，无返回值。
    pub(super) fn toggle_sidebar_project(&mut self, idx: usize) {
        let items = self.agent_workspace_items();
        let Some(ws) = items.get(idx) else { return };
        let key = super::workspaces::normalize_ws_key(&ws.path.to_string_lossy());
        let collapsed = if self.sidebar_filtering() {
            &mut self.agent.filtered_collapsed_workspaces
        } else {
            &mut self.agent.collapsed_workspaces
        };
        if !collapsed.remove(&key) {
            collapsed.insert(key);
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【展开更多】按 idx 对应的项目路径切换展示条数，项目重新排序后仍保留原选择，无返回值。
    pub(super) fn toggle_sidebar_show_all(&mut self, idx: usize) {
        let items = self.agent_workspace_items();
        let Some(ws) = items.get(idx) else { return };
        let key = super::workspaces::normalize_ws_key(&ws.path.to_string_lossy());
        if !self.agent.expanded_all_workspaces.remove(&key) {
            self.agent.expanded_all_workspaces.insert(key);
        }
        self.request_redraw();
    }

    /// 【Winc Agent】【会话侧栏】返回当前筛选结果，绘制、切换、关闭和右键操作共用同一份行号规则。
    pub(crate) fn agent_thread_rows(&self) -> Vec<ThreadListRow> {
        // 1. 【Winc Agent】【会话侧栏】合并当前会话、后台标签、历史和子会话
        let mut rows = self.agent_all_thread_rows();
        self.insert_sidebar_children(&mut rows);
        if self.agent_workspace_mode() {
            let children = rows.iter().any(ThreadListRow::is_child);
            // 2. 【Winc Agent】【项目导航】常驻 Bot 有专属入口，保留子任务返回主会话所需的行
            rows.retain(|row| {
                let active = row.tab_key.as_ref() == Some(&self.agent.active_tab_key);
                if row.is_child() || (children && active) {
                    return true;
                }
                let bound = if active {
                    self.agent.active_bot.is_some()
                } else {
                    row.tab_key
                        .as_ref()
                        .and_then(|key| self.agent.parallel_sessions.get(key))
                        .is_some_and(|slot| slot.active_bot.is_some())
                };
                !(bound || row.backend == "daemon" && row.session_id.starts_with("bot_"))
            });
        }
        // 3. 【Winc Agent】【会话侧栏】按来源和关键字联合筛选，保持原有顺序
        if self.sidebar_filtering() {
            let query = self.agent.sidebar_filter.text().trim().to_lowercase();
            let source = self.agent.sidebar_backend_filter;
            rows.retain(|row| source.matches(row) && row.matches_query(&query));
        }
        rows
    }
}
