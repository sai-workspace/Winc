//! 【Winc Agent】【供应商编辑器模型原厂分组】参考 Magpie `modelorder.js` 与 `renderModels`：
//! - 将已探测/手填模型按规范模型原厂（Anthropic / `OpenAI` / Google / `DeepSeek` / Qwen / 其他）分组；
//! - 组内按版本号新旧降序排列（「其他」组按自然数值升序）；
//! - 支持「全部 / 已选」视图过滤与超过 80 项时折叠未选模型（对齐 Magpie `showRest`）。

use std::collections::HashMap;

use winc_agent::kernel::discovery::DiscoveredModel;

use crate::app::agent::model_picker::{
    extract_context_short, infer_maker, maker_rank, sort_indices_by_version,
};
use crate::app::agent::model_search;

/// 未展开且未输入搜索词时，默认直接展示的最大芯片数量（对齐 Magpie `renderModels` 的 80 项阈值）。
pub(crate) const CHIP_COLLAPSE_LIMIT: usize = 80;

/// 供应商编辑器内模型清单的筛选视图模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum EditorModelFilter {
    /// 展示全部模型（已选与未选）
    #[default]
    All,
    /// 仅展示当前已勾选的模型
    Selected,
}

/// 单个原厂分组下的单条可点击模型芯片元数据。
#[derive(Debug, Clone)]
pub(crate) struct EditorModelChip {
    /// 该芯片在当前可见模型线性序列中的位置（对应 `ConnectHit::ToggleModel(visible_pos)`）。
    pub(crate) visible_pos: usize,
    /// 芯片主展示文本（优先可读名称，为空时回退原始 ID）。
    pub(crate) label: String,
    /// 供应商接口使用的原始模型 ID。
    pub(crate) model_id: String,
    /// 紧凑上下文容量短标（如 `128K`、`1M`；无则为空串）。
    pub(crate) context_short: String,
    /// 是否已勾选。
    pub(crate) selected: bool,
}

/// 按模型原厂归类的单个芯片分组（对应 Magpie `.mmaker` 分组标题与组内芯片）。
#[derive(Debug, Clone)]
pub(crate) struct EditorModelGroup {
    /// 原厂 `models.dev` 图标键（未知原厂为空串）。
    pub(crate) maker_key: String,
    /// 原厂展示名称（如 `"Anthropic"`、`"OpenAI"`、`"其他"`）。
    pub(crate) maker_label: String,
    /// 该组内匹配当前过滤条件的已选数量。
    pub(crate) selected_count: usize,
    /// 该组内当前可见的模型芯片列表。
    pub(crate) chips: Vec<EditorModelChip>,
}

/// 供应商编辑器内模型区域的完整结构化展示结果。
#[derive(Debug, Clone, Default)]
pub(crate) struct EditorModelListing {
    /// 全部匹配过滤条件的 `models` 原始下标（不受 80 项折叠截断影响，供全选/全不选统计）。
    pub(crate) matched_indices: Vec<usize>,
    /// 当前实际渲染在芯片区的 `models` 原始下标（与 `visible_pos` 一一对应，供点击与键盘导航）。
    pub(crate) visible_indices: Vec<usize>,
    /// 按 Magpie 原厂顺序排列的芯片分组。
    pub(crate) groups: Vec<EditorModelGroup>,
    /// 是否显示 `.mmaker` 原厂分组标题（仅单一未知「其他」分组时隐藏以保持简洁）。
    pub(crate) show_group_headers: bool,
    /// 因折叠截断而暂未绘制的其余未选模型数量。
    pub(crate) hidden_rest_count: usize,
}

/// 【供应商编辑器】【构建原厂分组模型列表】按搜索词、已选模式与折叠开关生成分组芯片数据。
///
/// 参数:
/// - `models`: 编辑器当前持有的全部模型
/// - `query`: 模型筛选框搜索词
/// - `filter_mode`: 全部 / 仅已选视图模式
/// - `expanded`: 用户是否已点击「展开其余模型」
///
/// 返回:
/// - 结构化 [`EditorModelListing`]
pub(crate) fn build_editor_model_listing(
    models: &[DiscoveredModel],
    query: &str,
    filter_mode: EditorModelFilter,
    expanded: bool,
) -> EditorModelListing {
    if models.is_empty() {
        return EditorModelListing::default();
    }

    // 1. 按搜索词排名并按「全部 / 仅已选」模式过滤基础下标
    let trimmed = query.trim();
    let ranked = model_search::rank(
        trimmed,
        models.iter().map(|m| [m.id.as_str(), m.name.as_str()]),
    );
    let matched_indices: Vec<usize> = ranked
        .into_iter()
        .filter(|&idx| match filter_mode {
            EditorModelFilter::All => true,
            EditorModelFilter::Selected => models[idx].selected,
        })
        .collect();
    if matched_indices.is_empty() {
        return EditorModelListing::default();
    }

    // 2. 按规范模型原厂分桶，并保留每桶对应的图标键与展示名
    let mut buckets: HashMap<String, (String, Vec<usize>)> = HashMap::new();
    for &idx in &matched_indices {
        let m = &models[idx];
        let (maker_key, maker_label) = infer_maker(&m.id, &m.name);
        buckets
            .entry(maker_key)
            .or_insert_with(|| (maker_label, Vec::new()))
            .1
            .push(idx);
    }

    // 3. 按 Magpie 原厂规范位次排列分组；无搜索词时组内按版本降序（其他组按自然序升序）
    let mut ordered_buckets: Vec<(String, String, Vec<usize>)> = buckets
        .into_iter()
        .map(|(k, (label, indices))| (k, label, indices))
        .collect();
    ordered_buckets.sort_by(|a, b| maker_rank(&a.0).cmp(&maker_rank(&b.0)).then_with(|| a.1.cmp(&b.1)));

    let has_query = !trimmed.is_empty();
    let mut visible_indices = Vec::new();
    let mut groups = Vec::new();
    let mut shown_count = 0usize;
    let mut hidden_rest_count = 0usize;

    for (maker_key, maker_label, mut indices) in ordered_buckets {
        if !has_query {
            let is_other = maker_key.is_empty();
            sort_indices_by_version(&mut indices, is_other, |i| {
                let m = &models[i];
                let lbl = chip_display_label(m);
                (lbl, m.id.as_str())
            });
        }

        let mut chips = Vec::new();
        let mut group_selected = 0usize;
        for orig_idx in indices {
            let m = &models[orig_idx];
            if m.selected {
                group_selected += 1;
            }
            // 超过折叠阈值后，已选模型与搜索命中仍始终保留展示，仅折叠其余未选模型
            if !expanded && !has_query && shown_count >= CHIP_COLLAPSE_LIMIT && !m.selected {
                hidden_rest_count += 1;
                continue;
            }
            let visible_pos = visible_indices.len();
            visible_indices.push(orig_idx);
            let ctx = format_model_context_short(m);
            let display_label = chip_display_label(m).to_owned();
            let model_id = m.id.trim().to_owned();
            chips.push(EditorModelChip {
                visible_pos,
                label: display_label,
                model_id,
                context_short: ctx,
                selected: m.selected,
            });
            shown_count += 1;
        }

        if !chips.is_empty() {
            groups.push(EditorModelGroup {
                maker_key,
                maker_label,
                selected_count: group_selected,
                chips,
            });
        }
    }

    // 4. 仅存在单一「其他」未知原厂分组时不重复展示多余标题行
    let show_group_headers =
        groups.len() > 1 || groups.first().is_some_and(|g| !g.maker_key.is_empty());

    EditorModelListing {
        matched_indices,
        visible_indices,
        groups,
        show_group_headers,
        hidden_rest_count,
    }
}

/// 返回芯片上展示的主模型名（优先非空展示名，否则使用原始 ID）。
fn chip_display_label(m: &DiscoveredModel) -> &str {
    let name = m.name.trim();
    if name.is_empty() {
        m.id.trim()
    } else {
        name
    }
}

/// 为模型提取紧凑上下文容量短标（如 `128K`、`1M`），无有效窗口信息时返回空串。
fn format_model_context_short(m: &DiscoveredModel) -> String {
    if m.context_window >= 1_000_000 {
        let millions = m.context_window as f64 / 1_000_000.0;
        if (millions - millions.round()).abs() < 0.05 {
            return format!("{}M", millions.round() as u64);
        }
        return format!("{millions:.1}M");
    }
    if m.context_window >= 1_000 {
        return format!("{}K", (m.context_window + 500) / 1_000);
    }
    extract_context_short(&m.metadata_badge())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, selected: bool) -> DiscoveredModel {
        DiscoveredModel {
            id: id.to_owned(),
            name: id.to_owned(),
            context_window: 128_000,
            max_tokens: 16_384,
            selected,
            ..Default::default()
        }
    }

    #[test]
    fn groups_by_maker_and_sorts_newest_version_first() {
        let models = vec![
            mk("gpt-4.1-mini", false),
            mk("claude-sonnet-4-5", true),
            mk("gpt-5.2", false),
            mk("deepseek-v3", false),
            mk("claude-opus-4-6", false),
            mk("my-custom-2", false),
            mk("my-custom-10", false),
        ];

        let listing = build_editor_model_listing(&models, "", EditorModelFilter::All, false);
        let group_labels: Vec<&str> = listing
            .groups
            .iter()
            .map(|g| g.maker_label.as_str())
            .collect();
        assert_eq!(group_labels, ["Anthropic", "OpenAI", "DeepSeek", "其他"]);
        assert!(listing.show_group_headers);

        // Anthropic 组内按版本降序（4.6 在 4.5 之前）
        let ant: Vec<&str> = listing.groups[0]
            .chips
            .iter()
            .map(|c| c.label.as_str())
            .collect();
        assert_eq!(ant, ["claude-opus-4-6", "claude-sonnet-4-5"]);

        // OpenAI 组内按版本降序（5.2 在 4.1 之前）
        let oai: Vec<&str> = listing.groups[1]
            .chips
            .iter()
            .map(|c| c.label.as_str())
            .collect();
        assert_eq!(oai, ["gpt-5.2", "gpt-4.1-mini"]);

        // 其他组按自然序升序（my-custom-2 在 my-custom-10 之前）
        let other: Vec<&str> = listing.groups[3]
            .chips
            .iter()
            .map(|c| c.label.as_str())
            .collect();
        assert_eq!(other, ["my-custom-2", "my-custom-10"]);
    }

    #[test]
    fn collapses_unselected_beyond_limit_while_keeping_selected_visible() {
        let mut models: Vec<DiscoveredModel> = (0..95)
            .map(|i| mk(&format!("custom-model-{i:02}"), i == 92))
            .collect();
        models[92].selected = true;

        let collapsed = build_editor_model_listing(&models, "", EditorModelFilter::All, false);
        assert_eq!(collapsed.matched_indices.len(), 95);
        assert_eq!(collapsed.visible_indices.len(), 81);
        assert_eq!(collapsed.hidden_rest_count, 14);
        assert!(
            collapsed.visible_indices.contains(&92),
            "超出默认上限的已选模型也必须始终可见"
        );

        let expanded = build_editor_model_listing(&models, "", EditorModelFilter::All, true);
        assert_eq!(expanded.visible_indices.len(), 95);
        assert_eq!(expanded.hidden_rest_count, 0);
    }

    #[test]
    fn hides_group_header_when_only_unknown_maker_exists() {
        let models = vec![mk("local-01", false), mk("local-02", true)];
        let listing = build_editor_model_listing(&models, "", EditorModelFilter::All, false);
        assert!(!listing.show_group_headers);
        assert_eq!(listing.groups.len(), 1);
    }
}
