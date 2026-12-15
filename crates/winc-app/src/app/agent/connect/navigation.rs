//! 【Winc Agent】【供应商导航】统一搜索结果、键盘选择和编辑器回退。

use super::presets::{PROVIDER_PRESETS, find_preset_by_id};
use super::{ConnectFormField, ConnectHit, ConnectModalState, ProviderEditorState, ProvidersView};
use crate::app::agent::model_search::rank;

/// 记录当前筛选结果内的行号，滚轮滚动不改变键盘选区。
#[derive(Default)]
pub(crate) struct ListCursor {
    pub(crate) index: usize,
    pub(crate) reveal: bool,
    query: String,
}

impl ListCursor {
    /// 按当前搜索词和行数校准游标，输入新词时定位首项。
    pub(crate) fn sync(&mut self, query: &str, count: usize) {
        if self.query != query {
            self.query = query.to_owned();
            self.index = 0;
            self.reveal = true;
        }
        self.index = self.index.min(count.saturating_sub(1));
    }

    /// 依据可用行数和有符号位移移动游标。
    fn step(&mut self, count: usize, delta: isize) {
        self.index = self
            .index
            .saturating_add_signed(delta)
            .min(count.saturating_sub(1));
        self.reveal = true;
    }

    /// 依据内容顶部、行高及视口高度调整滚动距离，仅在键盘操作时触发。
    pub(crate) fn reveal_row(&mut self, scroll: &mut f32, top: f32, height: f32, viewport: f32) {
        if std::mem::take(&mut self.reveal) {
            *scroll = scroll.min(top).max(top + height - viewport);
        }
    }
}

impl ConnectModalState {
    /// 判断是否已接入供应商，首次接入时直接展示预设。
    pub(crate) fn shows_table(&self) -> bool {
        self.view == ProvidersView::List && !self.snapshot.providers.is_empty()
    }

    /// 返回当前页面的可操作行。已配置列表和新增目录分别筛选。
    pub(crate) fn rows(&self) -> Vec<ConnectHit> {
        let query = self.search.text();
        let mut rows = Vec::new();
        if self.shows_table() {
            let providers = self.snapshot.providers.iter().map(|rec| {
                let name = find_preset_by_id(&rec.id).map_or("", |p| p.name);
                [rec.id.as_str(), name, &rec.host, &rec.base_url]
            });
            rows.extend(
                rank(query, providers)
                    .into_iter()
                    .map(ConnectHit::EditProvider),
            );
            // 1. 支持从模型名称反查已配置的供应商
            if !query.trim().is_empty() {
                for (i, rec) in self.snapshot.providers.iter().enumerate() {
                    let hit = ConnectHit::EditProvider(i);
                    if !rows.contains(&hit)
                        && !rank(
                            query,
                            rec.models.iter().map(|m| [m.name.as_str(), m.id.as_str()]),
                        )
                        .is_empty()
                    {
                        rows.push(hit);
                    }
                }
            }
            return rows;
        }
        // 2. 初次接入和添加供应商共用预设目录
        let presets = PROVIDER_PRESETS
            .iter()
            .map(|p| [p.id, p.name, p.base_url, p.note, p.kind.section_meta().0]);
        let mut indices = rank(query, presets);
        if query.trim().is_empty() {
            // 3. 首屏覆盖本机、直连和中转服务，搜索时仍按匹配度排序
            const FEATURED: &[&str] = &[
                "ollama",
                "deepseek",
                "openai",
                "anthropic",
                "google",
                "qwen",
                "openrouter",
                "lmstudio",
            ];
            indices.sort_by_key(|&i| {
                FEATURED
                    .iter()
                    .position(|&id| id == PROVIDER_PRESETS[i].id)
                    .unwrap_or(usize::MAX)
            });
        }
        for i in indices {
            if !self.is_preset_added(PROVIDER_PRESETS[i].id) {
                rows.push(ConnectHit::PickPreset(i));
            }
        }
        if query.trim().is_empty() || "自定义 custom".contains(&query.trim().to_lowercase()) {
            rows.push(ConnectHit::OpenCustomEditor);
        }
        rows
    }

    /// 依据来源动作打开草稿，保存返回位置并隔离上次探测请求。
    pub(super) fn open_editor(&mut self, editor: ProviderEditorState, hit: ConnectHit) {
        self.editor_origin = self.view;
        self.cursor.index = self.rows().iter().position(|&row| row == hit).unwrap_or(0);
        self.cursor.query = self.search.text().to_owned();
        self.request_id = 0;
        self.editor = Some(editor);
        self.view = ProvidersView::Editor;
        self.scroll = 0.0;
        self.status_note = None;
    }

    /// 切换到指定目录并清除上一页的筛选和草稿。
    pub(super) fn show_directory(&mut self, view: ProvidersView) {
        self.view = view;
        self.editor = None;
        self.search.set_text("");
        self.scroll = 0.0;
        self.cursor = ListCursor::default();
        self.status_note = None;
    }

    /// 返回草稿来源页或供应商总览，恢复列表选中项。
    pub(super) fn back(&mut self) {
        if self.view == ProvidersView::Editor {
            self.view = self.editor_origin;
            self.editor = None;
            self.scroll = 0.0;
            self.cursor.reveal = true;
            self.status_note = None;
        } else {
            self.show_directory(ProvidersView::List);
        }
    }

    /// 按位移移动目录或模型游标，返回是否消费方向键。
    pub(crate) fn step(&mut self, delta: isize) -> bool {
        if let Some(ed) = &mut self.editor {
            if ed.focused != ConnectFormField::ModelFilter {
                return false;
            }
            let count = ed.filtered_model_indices().len();
            ed.cursor.sync(ed.model_filter.text(), count);
            ed.cursor.step(count, delta);
        } else {
            let count = self.rows().len();
            self.cursor.sync(self.search.text(), count);
            self.cursor.step(count, delta);
        }
        true
    }

    /// 按当前焦点解析回车操作，搜索只打开或勾选条目，不写入配置。
    pub(super) fn enter_action(&mut self) -> Option<ConnectHit> {
        let Some(ed) = &mut self.editor else {
            let rows = self.rows();
            self.cursor.sync(self.search.text(), rows.len());
            return rows.get(self.cursor.index).copied();
        };
        match ed.focused {
            ConnectFormField::ModelFilter => {
                let count = ed.filtered_model_indices().len();
                ed.cursor.sync(ed.model_filter.text(), count);
                (count > 0).then_some(ConnectHit::ToggleModel(ed.cursor.index))
            }
            ConnectFormField::ManualModelId if !ed.manual_model.text().trim().is_empty() => {
                Some(ConnectHit::AddManualModel)
            }
            _ if ed.models.is_empty() && !ed.fetching => Some(ConnectHit::FetchModels),
            _ => {
                if !ed.models.is_empty() {
                    ed.focused = ConnectFormField::ModelFilter;
                    ed.cursor.reveal = true;
                }
                None
            }
        }
    }
}
