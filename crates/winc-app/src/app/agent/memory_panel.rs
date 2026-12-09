//! 【Winc Agent】【`/memory` 跨会话记忆管理 GUI 状态与热重载】
//! 专职负责读取、检索、新建、编辑、跨作用域迁移、删除项目记忆与全局记忆，并管理
//! `models.json -> memory` 的压缩后自动记忆提炼开关与内置内核 `__reload_memory__` 热重载。

use std::cell::RefCell;
use std::path::PathBuf;

use cpui_render::Rect;
use winc_agent::kernel::config_store::{
    load_memory_distill_config, save_memory_distill_config,
};
use winc_agent::kernel::session::memory_distill_config::MemoryDistillConfig;
use winc_agent::kernel::tools::memory::{
    MemoryEntrySummary, delete_scoped_memory, list_scoped_memory_summaries, read_scoped_memory,
    search_scoped_memories_bm25, write_scoped_memory,
};
use winc_agent::kernel::tools::memory_scope::{MemoryScope, resolve_project_memory_dir};

use super::App;
use super::modals::AgentModal;
use crate::app::Focus;
use crate::field::TextField;

/// `/memory` 记忆管理浮层内的可点击交互控件标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryModalHit {
    /// 点击聚焦顶部 BM25 / 关键词搜索框。
    SearchField,
    /// 切换作用域筛选分段器（`0=全部`、`1=项目`、`2=全局`）。
    ScopeFilter(u8),
    /// 翻转「压缩后自动提炼」开关并立即持久化至 `models.json`。
    ToggleAutoDistill,
    /// 选中筛选列表中的第 `vis_idx` 条记忆。
    SelectItem(usize),
    /// 进入新建记忆表单。
    NewMemory,
    /// 进入编辑当前选中记忆表单。
    EditSelected,
    /// 点击聚焦编辑表单的「记忆名称」单行输入框。
    EditorNameField,
    /// 点击聚焦编辑表单的「正文内容」多行输入框。
    EditorBodyField,
    /// 在编辑表单中切换目标作用域（`0=项目`、`1=全局`）。
    EditorScope(u8),
    /// 保存当前新建或编辑中的记忆。
    SaveEditor,
    /// 取消当前编辑返回预览。
    CancelEditor,
    /// 展开当前选中记忆的内联删除确认条。
    RequestDelete,
    /// 确认删除待删记忆。
    ConfirmDelete,
    /// 取消删除确认。
    CancelDelete,
    /// 复制当前选中记忆文件绝对路径。
    CopyPath,
    /// 重新扫描磁盘记忆与 `models.json` 配置。
    Reload,
}

/// `/memory` 面板作用域筛选维度（`0=全部`、`1=项目`、`2=全局`）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum MemoryScopeFilter {
    #[default]
    All,
    Project,
    Global,
}

impl MemoryScopeFilter {
    /// 从分段器槽位解析作用域筛选维度。
    pub(crate) const fn from_slot(slot: u8) -> Self {
        match slot {
            1 => Self::Project,
            2 => Self::Global,
            _ => Self::All,
        }
    }

    /// 转换为内核存储查询使用的可选作用域过滤参数。
    pub(crate) const fn as_scope(self) -> Option<MemoryScope> {
        match self {
            Self::All => None,
            Self::Project => Some(MemoryScope::Project),
            Self::Global => Some(MemoryScope::Global),
        }
    }

    /// 判断单条记忆摘要是否满足当前筛选条件。
    pub(crate) fn matches(self, item: &MemoryEntrySummary) -> bool {
        match self {
            Self::All => true,
            Self::Project => item.scope == MemoryScope::Project,
            Self::Global => item.scope == MemoryScope::Global,
        }
    }
}

/// `/memory` 浮层当前键盘焦点的目标输入框。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MemoryFocusField {
    Search,
    EditorName,
    EditorBody,
}

/// `/memory` 浮层右侧内联新建/编辑表单状态。
pub(crate) struct MemoryEditorForm {
    pub(crate) creating: bool,
    pub(crate) scope: MemoryScope,
    pub(crate) original_scope: Option<MemoryScope>,
    pub(crate) original_name: Option<String>,
    pub(crate) name: TextField,
    pub(crate) body: TextField,
}

/// 按 `(query, scope_filter, memories_rev)` 缓存的记忆筛选结果下标。
type MemoryFilterCacheEntry = (String, MemoryScopeFilter, u64, Vec<usize>);

/// `/memory` 桌面端跨会话记忆管理浮层状态机。
pub(crate) struct MemoryModalState {
    pub(crate) cwd: String,
    pub(crate) models_path: Option<PathBuf>,
    pub(crate) memories_dir: PathBuf,
    pub(crate) distill_config: MemoryDistillConfig,
    pub(crate) memories: Vec<MemoryEntrySummary>,
    pub(crate) filter: TextField,
    pub(crate) scope_filter: MemoryScopeFilter,
    pub(crate) selected: usize,
    pub(crate) list_scroll: f32,
    pub(crate) preview_scroll: f32,
    pub(crate) preview_body: String,
    pub(crate) editor: Option<MemoryEditorForm>,
    pub(crate) confirm_delete: Option<(MemoryScope, String)>,
    pub(crate) focused: MemoryFocusField,
    pub(crate) status_note: Option<(String, bool)>,
    /// 本帧左侧列表区矩形（用于按鼠标指针所在栏分发滚轮滚动）。
    pub(crate) list_area: Rect,
    /// 本帧右侧详情/编辑区矩形（用于按鼠标指针所在栏分发滚轮滚动）。
    pub(crate) detail_area: Rect,
    /// 记忆列表变更版本号（重载/保存/删除时递增以失效 BM25 筛选缓存）。
    pub(crate) memories_rev: u64,
    /// 按 `(query, scope_filter, memories_rev)` 缓存的筛选下标，消除每帧重复全目录 BM25 读盘。
    filtered_cache: RefCell<Option<MemoryFilterCacheEntry>>,
}

impl MemoryModalState {
    /// 统计当前列表中的项目记忆与全局记忆各自条数。
    pub(crate) fn scope_counts(&self) -> (usize, usize) {
        let mut proj = 0usize;
        let mut glob = 0usize;
        for item in &self.memories {
            match item.scope {
                MemoryScope::Project => proj += 1,
                MemoryScope::Global => glob += 1,
            }
        }
        (proj, glob)
    }

    /// 返回当前工作区对应的可读项目标签（若存在有效工作区）。
    pub(crate) fn project_label(&self) -> Option<String> {
        let trimmed = self.cwd.trim();
        if trimmed.is_empty() {
            return None;
        }
        resolve_project_memory_dir(&self.memories_dir, trimmed).map(|(id, _)| id.label)
    }

    /// 计算当前作用域筛选 + 搜索关键词匹配到的记忆原数组下标（命中缓存时 O(1) 返回，零磁盘 BM25 重扫）。
    pub(crate) fn filtered_indices(&self) -> Vec<usize> {
        let q = self.filter.text().trim();
        if let Some((cq, cscope, crev, cached)) = self.filtered_cache.borrow().as_ref()
            && cq == q
            && *cscope == self.scope_filter
            && *crev == self.memories_rev
        {
            return cached.clone();
        }
        let out = if q.is_empty() {
            self.memories
                .iter()
                .enumerate()
                .filter(|(_, item)| self.scope_filter.matches(item))
                .map(|(idx, _)| idx)
                .collect()
        } else {
            let cwd_opt = (!self.cwd.trim().is_empty()).then_some(self.cwd.as_str());
            let bm25_hits = search_scoped_memories_bm25(
                &self.memories_dir,
                cwd_opt,
                self.scope_filter.as_scope(),
                q,
                self.memories.len().max(1),
            );
            let mut out = Vec::new();
            for (meta, _, _) in bm25_hits {
                if let Some(pos) = self
                    .memories
                    .iter()
                    .position(|m| m.scope == meta.scope && m.name == meta.name)
                    && self.scope_filter.matches(&self.memories[pos])
                    && !out.contains(&pos)
                {
                    out.push(pos);
                }
            }
            let needle = q.to_ascii_lowercase();
            for (idx, item) in self.memories.iter().enumerate() {
                if !self.scope_filter.matches(item) || out.contains(&idx) {
                    continue;
                }
                if item.name.to_ascii_lowercase().contains(&needle)
                    || item.summary.to_ascii_lowercase().contains(&needle)
                    || item.scope.as_str().contains(&needle)
                    || item.scope.label_zh().contains(q)
                {
                    out.push(idx);
                }
            }
            out
        };
        *self.filtered_cache.borrow_mut() =
            Some((q.to_owned(), self.scope_filter, self.memories_rev, out.clone()));
        out
    }

    /// 返回当前选中的记忆摘要引用。
    pub(crate) fn selected_item(&self) -> Option<&MemoryEntrySummary> {
        let indices = self.filtered_indices();
        let &raw_idx = indices.get(self.selected)?;
        self.memories.get(raw_idx)
    }

    /// 钳制选中下标并刷新右侧缓存正文。
    pub(crate) fn sync_selected_preview(&mut self) {
        let count = self.filtered_indices().len();
        if count == 0 {
            self.selected = 0;
            self.list_scroll = 0.0;
            self.preview_scroll = 0.0;
            self.preview_body.clear();
            return;
        }
        if self.selected >= count {
            self.selected = count - 1;
        }
        self.preview_scroll = 0.0;
        let cwd_opt = (!self.cwd.trim().is_empty()).then_some(self.cwd.as_str());
        if let Some(item) = self.selected_item().cloned() {
            self.preview_body = read_scoped_memory(
                &self.memories_dir,
                cwd_opt,
                &item.name,
                Some(item.scope),
            )
            .map(|(_, _, body)| body)
            .unwrap_or_default();
        } else {
            self.preview_body.clear();
        }
    }

    /// 按作用域和名称重新聚焦列表中对应条目。
    pub(crate) fn focus_by_scope_and_name(&mut self, scope: MemoryScope, name: &str) {
        let indices = self.filtered_indices();
        if let Some(pos) = indices.iter().position(|&idx| {
            let item = &self.memories[idx];
            item.scope == scope && item.name.eq_ignore_ascii_case(name)
        }) {
            self.selected = pos;
        }
        self.sync_selected_preview();
    }

    /// 返回当前持有键盘焦点的输入框可变引用。
    pub(crate) fn focused_field_mut(&mut self) -> Option<&mut TextField> {
        match self.focused {
            MemoryFocusField::Search => Some(&mut self.filter),
            MemoryFocusField::EditorName => self.editor.as_mut().map(|ed| &mut ed.name),
            MemoryFocusField::EditorBody => self.editor.as_mut().map(|ed| &mut ed.body),
        }
    }

    /// 判断屏幕坐标 `(x, y)` 是否落在本弹窗任一可见文本框内。
    pub(crate) fn contains_field_point(&self, x: f32, y: f32) -> bool {
        if self.filter.view.area.contains(x, y) {
            return true;
        }
        if let Some(ed) = &self.editor {
            return ed.name.view.area.contains(x, y) || ed.body.view.area.contains(x, y);
        }
        false
    }
}

impl App {
    /// 打开 `/memory` 跨会话记忆管理浮层（使用默认 `models.json` 与记忆根目录）。
    pub(crate) fn open_agent_memory_modal(&mut self) {
        let models_path = self.agent_models_path();
        let memories_dir = winc_agent::paths::kernel_memories_dir();
        self.open_agent_memory_modal_with_paths(models_path, memories_dir);
    }

    /// 使用指定 `models.json` 与记忆目录路径打开 `/memory` 管理浮层（供常规入口与离线回归测试共用）。
    ///
    /// 参数:
    /// - `models_path`: 可选共享 `models.json` 路径
    /// - `memories_dir`: 跨会话记忆存储总根目录
    pub(crate) fn open_agent_memory_modal_with_paths(
        &mut self,
        models_path: Option<PathBuf>,
        memories_dir: PathBuf,
    ) {
        let cwd = self.agent_cwd();
        let cwd_opt = (!cwd.trim().is_empty()).then_some(cwd.as_str());
        let distill_config = load_memory_distill_config(models_path.as_deref());
        let memories = list_scoped_memory_summaries(&memories_dir, cwd_opt, None);

        let mut st = MemoryModalState {
            cwd,
            models_path,
            memories_dir,
            distill_config,
            memories,
            filter: TextField::default(),
            scope_filter: MemoryScopeFilter::All,
            selected: 0,
            list_scroll: 0.0,
            preview_scroll: 0.0,
            preview_body: String::new(),
            editor: None,
            confirm_delete: None,
            focused: MemoryFocusField::Search,
            status_note: None,
            list_area: Rect::new(0.0, 0.0, 0.0, 0.0),
            detail_area: Rect::new(0.0, 0.0, 0.0, 0.0),
            memories_rev: 1,
            filtered_cache: RefCell::new(None),
        };
        st.sync_selected_preview();
        self.agent.modal = Some(AgentModal::Memory(st));
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 重新扫描磁盘项目/全局记忆与 `models.json` 提炼配置，尽量保持当前选中条目不漂移。
    pub(crate) fn memory_modal_reload(&mut self) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            let prev = st.selected_item().map(|m| (m.scope, m.name.clone()));
            let cwd_opt = (!st.cwd.trim().is_empty()).then_some(st.cwd.as_str());
            st.distill_config = load_memory_distill_config(st.models_path.as_deref());
            st.memories = list_scoped_memory_summaries(&st.memories_dir, cwd_opt, None);
            st.memories_rev = st.memories_rev.wrapping_add(1);
            st.confirm_delete = None;
            if let Some((sc, name)) = prev {
                st.focus_by_scope_and_name(sc, &name);
            } else {
                st.sync_selected_preview();
            }
            st.status_note = Some(("已刷新项目与全局记忆清单".to_owned(), false));
        }
        self.notify_kernel_reload("__reload_memory__");
        self.request_redraw();
    }

    /// 切换 `/memory` 作用域筛选分段器（`0=全部`、`1=项目`、`2=全局`）。
    pub(crate) fn memory_modal_set_scope_filter(&mut self, slot: u8) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            st.scope_filter = MemoryScopeFilter::from_slot(slot);
            st.selected = 0;
            st.list_scroll = 0.0;
            st.confirm_delete = None;
            st.sync_selected_preview();
        }
        self.request_redraw();
    }

    /// 选中筛选列表中的第 `vis_idx` 条记忆并加载预览正文。
    pub(crate) fn memory_modal_select_filtered(&mut self, vis_idx: usize) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            st.selected = vis_idx;
            st.editor = None;
            st.confirm_delete = None;
            st.focused = MemoryFocusField::Search;
            st.sync_selected_preview();
        }
        self.request_redraw();
    }

    /// 步进移动 `/memory` 列表选中游标（键盘上下键导航）。
    pub(crate) fn memory_modal_step_selection(&mut self, delta: isize) -> bool {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            if st.editor.is_some() {
                return false;
            }
            let count = st.filtered_indices().len();
            if count > 0 {
                st.selected = (st.selected as isize + delta).rem_euclid(count as isize) as usize;
                st.confirm_delete = None;
                st.sync_selected_preview();
                self.request_redraw();
            }
            return true;
        }
        false
    }

    /// 打开新建记忆内联表单（作用域默认跟随当前筛选器或当前有效工作区）。
    pub(crate) fn memory_modal_start_new(&mut self) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            let default_scope = match st.scope_filter {
                MemoryScopeFilter::Global => MemoryScope::Global,
                MemoryScopeFilter::All | MemoryScopeFilter::Project => {
                    if !st.cwd.trim().is_empty() {
                        MemoryScope::Project
                    } else {
                        MemoryScope::Global
                    }
                }
            };
            st.confirm_delete = None;
            st.status_note = None;
            st.editor = Some(MemoryEditorForm {
                creating: true,
                scope: default_scope,
                original_scope: None,
                original_name: None,
                name: TextField::default(),
                body: TextField::multiline(),
            });
            st.focused = MemoryFocusField::EditorName;
        }
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 打开当前选中记忆的编辑表单（支持改名、改正文及跨项目/全局迁移）。
    pub(crate) fn memory_modal_start_edit(&mut self) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            let Some(item) = st.selected_item().cloned() else {
                st.status_note = Some(("当前没有可编辑的记忆条目".to_owned(), true));
                self.request_redraw();
                return;
            };
            let cwd_opt = (!st.cwd.trim().is_empty()).then_some(st.cwd.as_str());
            let body_text = read_scoped_memory(
                &st.memories_dir,
                cwd_opt,
                &item.name,
                Some(item.scope),
            )
            .map(|(_, _, body)| body)
            .unwrap_or_else(|_| st.preview_body.clone());
            let mut name_f = TextField::default();
            name_f.set_text(&item.name);
            name_f.set_caret(item.name.len(), false);
            let mut body_f = TextField::multiline();
            body_f.set_text(&body_text);
            body_f.set_caret(0, false);

            st.confirm_delete = None;
            st.status_note = None;
            st.editor = Some(MemoryEditorForm {
                creating: false,
                scope: item.scope,
                original_scope: Some(item.scope),
                original_name: Some(item.name),
                name: name_f,
                body: body_f,
            });
            st.focused = MemoryFocusField::EditorBody;
        }
        self.focus = Focus::Agent(super::AgentFocus::Modal);
        self.reset_blink();
        self.request_redraw();
    }

    /// 切换编辑表单的目标作用域（`Project` / `Global`）。
    pub(crate) fn memory_modal_set_editor_scope(&mut self, scope: MemoryScope) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            if scope == MemoryScope::Project && st.cwd.trim().is_empty() {
                st.status_note = Some(("当前会话无工作区目录，无法设为项目记忆".to_owned(), true));
                self.request_redraw();
                return;
            }
            if let Some(ed) = &mut st.editor {
                ed.scope = scope;
                st.status_note = None;
            }
        }
        self.request_redraw();
    }

    /// 校验并保存当前记忆编辑表单（支持新建、覆写、改名与跨作用域迁移）。
    pub(crate) fn memory_modal_save_editor(&mut self) {
        let mut toast: Option<(String, bool)> = None;
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            let Some(ed) = &st.editor else {
                return;
            };
            let raw_name = ed.name.text().trim().to_owned();
            let body = ed.body.text().to_owned();
            if raw_name.is_empty() {
                st.status_note = Some(("记忆名称不能为空".to_owned(), true));
                self.request_redraw();
                return;
            }
            let target_scope = ed.scope;
            let orig_scope = ed.original_scope;
            let orig_name = ed.original_name.clone();
            let creating = ed.creating;
            let cwd_opt = (!st.cwd.trim().is_empty()).then_some(st.cwd.as_str());

            match write_scoped_memory(&st.memories_dir, cwd_opt, target_scope, &raw_name, &body, false) {
                Ok((saved_scope, key, _)) => {
                    if let Some(old_name) = orig_name {
                        let old_scope = orig_scope.unwrap_or(saved_scope);
                        if old_name != key || old_scope != saved_scope {
                            let _ = delete_scoped_memory(
                                &st.memories_dir,
                                cwd_opt,
                                Some(old_scope),
                                &old_name,
                            );
                        }
                    }
                    st.editor = None;
                    st.focused = MemoryFocusField::Search;
                    if let Some(flt) = st.scope_filter.as_scope()
                        && flt != saved_scope
                    {
                        st.scope_filter = MemoryScopeFilter::All;
                    }
                    st.memories = list_scoped_memory_summaries(&st.memories_dir, cwd_opt, None);
                    st.memories_rev = st.memories_rev.wrapping_add(1);
                    st.focus_by_scope_and_name(saved_scope, &key);
                    let msg = format!(
                        "已{}{}记忆「{key}」",
                        if creating { "创建" } else { "更新" },
                        saved_scope.label_zh()
                    );
                    st.status_note = Some((msg.clone(), false));
                    toast = Some((msg, false));
                }
                Err(err) => {
                    st.status_note = Some((err.clone(), true));
                    toast = Some((err, true));
                }
            }
        }
        if let Some((msg, is_err)) = toast {
            self.agent.push_toast(msg, is_err);
        }
        self.request_redraw();
    }

    /// 取消当前记忆编辑并返回预览。
    pub(crate) fn memory_modal_cancel_editor(&mut self) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            st.editor = None;
            st.focused = MemoryFocusField::Search;
            st.status_note = None;
        }
        self.request_redraw();
    }

    /// 请求删除当前选中记忆（弹出内联二次确认条，不使用原生对话框）。
    pub(crate) fn memory_modal_request_delete(&mut self) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal
            && let Some(item) = st.selected_item()
        {
            st.confirm_delete = Some((item.scope, item.name.clone()));
            st.status_note = None;
        }
        self.request_redraw();
    }

    /// 确认删除待删记忆并刷新列表与预览。
    pub(crate) fn memory_modal_confirm_delete(&mut self) {
        let mut toast: Option<(String, bool)> = None;
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            let Some((scope, name)) = st.confirm_delete.take() else {
                return;
            };
            let cwd_opt = (!st.cwd.trim().is_empty()).then_some(st.cwd.as_str());
            match delete_scoped_memory(&st.memories_dir, cwd_opt, Some(scope), &name) {
                Ok((del_scope, key)) => {
                    st.memories = list_scoped_memory_summaries(&st.memories_dir, cwd_opt, None);
                    st.memories_rev = st.memories_rev.wrapping_add(1);
                    st.sync_selected_preview();
                    let msg = format!("已删除{}记忆「{key}」", del_scope.label_zh());
                    st.status_note = Some((msg.clone(), false));
                    toast = Some((msg, false));
                }
                Err(err) => {
                    st.status_note = Some((err.clone(), true));
                    toast = Some((err, true));
                }
            }
        }
        if let Some((msg, is_err)) = toast {
            self.agent.push_toast(msg, is_err);
        }
        self.request_redraw();
    }

    /// 取消删除确认。
    pub(crate) fn memory_modal_cancel_delete(&mut self) {
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            st.confirm_delete = None;
        }
        self.request_redraw();
    }

    /// 翻转「压缩后自动提炼」开关，增量写盘至 `models.json` 并热重载内核。
    pub(crate) fn memory_modal_toggle_auto_distill(&mut self) {
        let mut reload_kernel = false;
        let mut toast: Option<(String, bool)> = None;
        if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
            let mut next = st.distill_config.clone();
            next.auto_distill_on_compaction = !next.auto_distill_on_compaction;
            let save_res = match &st.models_path {
                Some(path) => save_memory_distill_config(path, &next),
                None => Ok(next.normalized()),
            };
            match save_res {
                Ok(saved) => {
                    st.distill_config = saved;
                    let state = if st.distill_config.auto_distill_on_compaction {
                        "开启"
                    } else {
                        "关闭"
                    };
                    let msg = format!("压缩后自动提炼项目/全局记忆已{state}");
                    st.status_note = Some((msg.clone(), false));
                    toast = Some((msg, false));
                    reload_kernel = true;
                }
                Err(err) => {
                    let msg = format!("保存记忆提炼配置失败：{err}");
                    st.status_note = Some((msg.clone(), true));
                    toast = Some((msg, true));
                }
            }
        }
        if reload_kernel {
            self.notify_kernel_reload("__reload_memory__");
        }
        if let Some((msg, is_err)) = toast {
            self.agent.push_toast(msg, is_err);
        }
        self.request_redraw();
    }

    /// 复制当前选中记忆文件的绝对路径到系统剪贴板。
    pub(crate) fn memory_modal_copy_path(&mut self) {
        let path_str = match &self.agent.modal {
            Some(AgentModal::Memory(st)) => st
                .selected_item()
                .map(|m| m.path.display().to_string()),
            _ => None,
        };
        if let Some(s) = path_str {
            self.copy_agent_text(&s);
        }
    }

    /// 处理 `/memory` 记忆管理浮层内的全部鼠标点击动作。
    ///
    /// 参数:
    /// - `action`: 命中的记忆弹窗控件动作
    /// - `x`: 点击逻辑横坐标
    /// - `y`: 点击逻辑纵坐标
    pub(crate) fn handle_agent_memory_hit(&mut self, action: MemoryModalHit, x: f32, y: f32) {
        match action {
            MemoryModalHit::SearchField => {
                if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
                    st.focused = MemoryFocusField::Search;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            MemoryModalHit::ScopeFilter(slot) => self.memory_modal_set_scope_filter(slot),
            MemoryModalHit::ToggleAutoDistill => self.memory_modal_toggle_auto_distill(),
            MemoryModalHit::SelectItem(vis_idx) => self.memory_modal_select_filtered(vis_idx),
            MemoryModalHit::NewMemory => self.memory_modal_start_new(),
            MemoryModalHit::EditSelected => self.memory_modal_start_edit(),
            MemoryModalHit::EditorNameField => {
                if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
                    st.focused = MemoryFocusField::EditorName;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            MemoryModalHit::EditorBodyField => {
                if let Some(AgentModal::Memory(st)) = &mut self.agent.modal {
                    st.focused = MemoryFocusField::EditorBody;
                }
                self.focus = Focus::Agent(super::AgentFocus::Modal);
                self.click_field(x, y);
                self.request_redraw();
            }
            MemoryModalHit::EditorScope(slot) => {
                let scope = if slot == 0 {
                    MemoryScope::Project
                } else {
                    MemoryScope::Global
                };
                self.memory_modal_set_editor_scope(scope);
            }
            MemoryModalHit::SaveEditor => self.memory_modal_save_editor(),
            MemoryModalHit::CancelEditor => self.memory_modal_cancel_editor(),
            MemoryModalHit::RequestDelete => self.memory_modal_request_delete(),
            MemoryModalHit::ConfirmDelete => self.memory_modal_confirm_delete(),
            MemoryModalHit::CancelDelete => self.memory_modal_cancel_delete(),
            MemoryModalHit::CopyPath => self.memory_modal_copy_path(),
            MemoryModalHit::Reload => self.memory_modal_reload(),
        }
    }
}
