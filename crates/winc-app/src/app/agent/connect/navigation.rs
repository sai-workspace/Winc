//! 【Winc Agent】【供应商导航与预设分类】管理已配置列表筛选、模型反查、
//! Magpie 三分类预设网格索引（模型厂商 / 聚合中转 / 本机服务）、键盘游标与回退。

use super::presets::{PROVIDER_PRESETS, ProviderKind, find_preset_by_id};
use super::{ConnectFormField, ConnectHit, ConnectModalState, ProviderEditorState, ProvidersView};
use crate::app::agent::model_search::rank;

/// 添加供应商预设页中的单个分类区块（对应 Magpie 的 Vendors / Relays / On this machine）。
#[derive(Debug, Clone)]
pub(crate) struct PresetSection {
    /// 分组标题（如 `"模型厂商"`）。
    pub(crate) title: &'static str,
    /// 分组一句话说明。
    pub(crate) subtitle: &'static str,
    /// 匹配当前搜索词的 `PROVIDER_PRESETS` 原始下标列表。
    pub(crate) indices: Vec<usize>,
}

/// 记录当前筛选结果内的位置，滚轮滚动不改变键盘选区。
#[derive(Default)]
pub(crate) struct ListCursor {
    pub(crate) index: usize,
    pub(crate) reveal: bool,
    query: String,
}

impl ListCursor {
    /// 按当前搜索词和条目数校准游标，输入新词时定位首项。
    ///
    /// 参数:
    /// - `query`: 当前搜索关键词
    /// - `count`: 当前可见条目总数
    pub(crate) fn sync(&mut self, query: &str, count: usize) {
        if self.query != query {
            self.query = query.to_owned();
            self.index = 0;
            self.reveal = true;
        }
        self.index = self.index.min(count.saturating_sub(1));
    }

    /// 依据可用条目数和有符号位移移动游标。
    fn step(&mut self, count: usize, delta: isize) {
        self.index = self
            .index
            .saturating_add_signed(delta)
            .min(count.saturating_sub(1));
        self.reveal = true;
    }

    /// 依据条目顶部、高度及视口高度调整滚动距离，仅在键盘操作时触发。
    ///
    /// 参数:
    /// - `scroll`: 当前垂直滚动偏移量
    /// - `top`: 目标项相对内容顶部的纵坐标
    /// - `height`: 目标项高度
    /// - `viewport`: 滚动视口高度
    pub(crate) fn reveal_row(&mut self, scroll: &mut f32, top: f32, height: f32, viewport: f32) {
        if std::mem::take(&mut self.reveal) {
            *scroll = scroll.min(top).max(top + height - viewport);
        }
    }
}

impl ConnectModalState {
    /// 判断是否已接入供应商且当前位于列表页；首次未配置任何供应商时直接展示分类预设页。
    pub(crate) fn shows_table(&self) -> bool {
        self.view == ProvidersView::List && !self.snapshot.providers.is_empty()
    }

    /// 【供应商目录】【构建三分类预设区块】按「模型厂商 / 聚合中转 / 本机服务」分组，
    /// 保留已添加预设以便通过绿点标示并支持直接点击编辑（对齐 Magpie `renderAdd`）。
    ///
    /// 返回:
    /// - 非空的 [`PresetSection`] 列表
    pub(crate) fn preset_sections(&self) -> Vec<PresetSection> {
        let query = self.search.text();
        let trimmed = query.trim();

        // 1. 搜索词为空时保持各分类静态顺序；输入搜索词时按相关性筛选
        let matched: Vec<usize> = if trimmed.is_empty() {
            (0..PROVIDER_PRESETS.len()).collect()
        } else {
            let presets = PROVIDER_PRESETS
                .iter()
                .map(|p| [p.id, p.name, p.base_url, p.note, p.kind.section_meta().0]);
            rank(trimmed, presets)
        };

        // 2. 按 Magpie 推荐顺序分桶：模型厂商 -> 聚合中转 -> 本机服务
        const SECTION_ORDER: [ProviderKind; 3] = [
            ProviderKind::Vendor,
            ProviderKind::Relay,
            ProviderKind::Local,
        ];
        let mut sections = Vec::with_capacity(3);
        for kind in SECTION_ORDER {
            let indices: Vec<usize> = matched
                .iter()
                .copied()
                .filter(|&i| PROVIDER_PRESETS[i].kind == kind)
                .collect();
            if !indices.is_empty() {
                let (title, subtitle) = kind.section_meta();
                sections.push(PresetSection {
                    title,
                    subtitle,
                    indices,
                });
            }
        }
        sections
    }

    /// 【供应商列表】【模型反查命中】当用户在已配置列表页输入模型关键词时，返回该供应商命中的模型 ID。
    ///
    /// 参数:
    /// - `provider_idx`: `snapshot.providers` 中的供应商下标
    ///
    /// 返回:
    /// - 命中的模型 ID 列表（搜索词为空或已命中供应商自身名称/地址时返回空列表）
    pub(crate) fn matched_models_for_provider(&self, provider_idx: usize) -> Vec<String> {
        let trimmed = self.search.text().trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let Some(rec) = self.snapshot.providers.get(provider_idx) else {
            return Vec::new();
        };
        let preset_name = find_preset_by_id(&rec.id).map_or("", |p| p.name);
        let own_matched = !rank(
            trimmed,
            std::iter::once([
                rec.id.as_str(),
                preset_name,
                rec.host.as_str(),
                rec.base_url.as_str(),
            ]),
        )
        .is_empty();
        if own_matched {
            return Vec::new();
        }
        rank(
            trimmed,
            rec.models.iter().map(|m| [m.name.as_str(), m.id.as_str()]),
        )
        .into_iter()
        .filter_map(|mi| rec.models.get(mi).map(|m| m.id.clone()))
        .collect()
    }

    /// 返回当前目录视图下可由键盘 `↑↓` 与 `Enter` 激活的有序条目列表。
    ///
    /// 返回:
    /// - 与当前视图渲染顺序完全一致的 [`ConnectHit`] 列表
    pub(crate) fn rows(&self) -> Vec<ConnectHit> {
        let query = self.search.text();
        let trimmed = query.trim();
        let mut rows = Vec::new();

        if self.shows_table() {
            let providers = self.snapshot.providers.iter().map(|rec| {
                let name = find_preset_by_id(&rec.id).map_or("", |p| p.name);
                [rec.id.as_str(), name, &rec.host, &rec.base_url]
            });
            rows.extend(
                rank(trimmed, providers)
                    .into_iter()
                    .map(ConnectHit::EditProvider),
            );
            // 1. 支持从模型名称或 ID 反查已配置的供应商
            if !trimmed.is_empty() {
                for (i, rec) in self.snapshot.providers.iter().enumerate() {
                    let hit = ConnectHit::EditProvider(i);
                    if !rows.contains(&hit)
                        && !rank(
                            trimmed,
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

        // 2. 初次接入与「添加供应商」预设网格按分类顺序展平，保证方向键顺序与视觉网格一致
        for section in self.preset_sections() {
            for idx in section.indices {
                rows.push(ConnectHit::PickPreset(idx));
            }
        }
        if rows.is_empty() && !trimmed.is_empty() {
            rows.push(ConnectHit::OpenCustomWithQuery);
        } else if trimmed.is_empty() || "自定义 custom".contains(&trimmed.to_lowercase()) {
            rows.push(ConnectHit::OpenCustomEditor);
        }
        rows
    }

    /// 依据来源动作打开编辑草稿，记录返回来源并重置上次探测状态。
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

    /// 切换到指定目录视图并重置搜索框与编辑草稿。
    pub(super) fn show_directory(&mut self, view: ProvidersView) {
        self.view = view;
        self.editor = None;
        self.search.set_text("");
        self.scroll = 0.0;
        self.cursor = ListCursor::default();
        self.status_note = None;
    }

    /// 【Winc Agent】【供应商路由】返回当前页的滚动偏移引用，切换子页时保留父页的位置。
    pub(crate) fn active_scroll_mut(&mut self) -> &mut f32 {
        if let Some(settings) = self
            .editor
            .as_mut()
            .and_then(|ed| ed.model_settings.as_mut())
        {
            &mut settings.scroll
        } else {
            &mut self.scroll
        }
    }

    /// 【Winc Agent】【供应商路由】关闭模型子页并保留供应商草稿，返回本次是否发生回退。
    pub(crate) fn leave_model_settings(&mut self) -> bool {
        self.editor
            .as_mut()
            .and_then(|ed| ed.model_settings.take())
            .is_some()
    }

    /// 从编辑器返回来源目录，或从预设页返回已配置供应商列表。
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

    /// 按位移移动目录项或编辑器模型芯片游标，返回是否消费方向键。
    ///
    /// 参数:
    /// - `delta`: 有符号步进位移（正数向下，负数向上）
    ///
    /// 返回:
    /// - 消费方向键时返回 `true`
    pub(crate) fn step(&mut self, delta: isize) -> bool {
        if let Some(ed) = &mut self.editor {
            if ed.model_settings.is_some() || ed.focused != ConnectFormField::ModelFilter {
                return false;
            }
            let listing = ed.model_listing();
            let count = listing.visible_indices.len();
            ed.cursor.sync(ed.model_filter.text(), count);
            ed.cursor.step(count, delta);
        } else {
            let count = self.rows().len();
            self.cursor.sync(self.search.text(), count);
            self.cursor.step(count, delta);
        }
        true
    }

    /// 按当前焦点解析回车动作：列表/预设页打开选中项，模型筛选框勾选芯片，不误触发保存落盘。
    pub(super) fn enter_action(&mut self) -> Option<ConnectHit> {
        let Some(ed) = &mut self.editor else {
            let rows = self.rows();
            self.cursor.sync(self.search.text(), rows.len());
            return rows.get(self.cursor.index).copied();
        };
        if ed.model_settings.is_some() {
            return Some(ConnectHit::SaveModelSettings);
        }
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
