//! 【Winc Agent】【模型原厂分类与分组构建】参考 Magpie `modelorder.js` 实现：
//! - 规范模型原厂（Maker）识别与稳定排序；
//! - 按供应商或按原厂分桶构建 [`ModelGroup`]；
//! - `orderJoin` 拖拽排序拼合（隐藏模型紧随所属分组最后一条已显示模型）。

use std::collections::HashMap;

use super::version::sort_group_by_version;
use super::{ModelEntry, ModelGroupBy};

/// 规范模型原厂有序清单 `(models.dev 图标键, 界面分组展示名)`，顺序对齐 Magpie `MAKERS`。
const MAKERS: &[(&str, &str)] = &[
    ("anthropic", "Anthropic"),
    ("openai", "OpenAI"),
    ("google", "Google"),
    ("deepseek", "DeepSeek"),
    ("xai", "xAI"),
    ("alibaba", "Qwen"),
    ("moonshotai", "Moonshot AI"),
    ("zhipuai", "Zhipu"),
    ("minimax", "MiniMax"),
    ("mistral", "Mistral"),
    ("meta", "Meta"),
    ("volcengine", "ByteDance"),
    ("xiaomi", "Xiaomi"),
    ("stepfun", "StepFun"),
    ("tencent-tokenhub", "Tencent"),
];

/// 【Winc Agent】【模型分组】供左栏与右栏共用的结构化分组桶。
#[derive(Debug, Clone)]
pub(crate) struct ModelGroup {
    /// 稳定分组键（供应商模式为供应商 ID，厂商模式带 `\0` 前缀防冲突）。
    pub(crate) key: String,
    /// 展示标题（如 `"WorkBuddy"`、`"Anthropic"`、`"其他"`）。
    pub(crate) label: String,
    /// 图标解析标识（供应商 ID 或原厂 `models.dev` 键；`"其他"` 为空串）。
    pub(crate) icon_hint: String,
    /// 是否属于「按厂商」分组。
    pub(crate) is_maker: bool,
    /// 该分组下模型在 `ModelPickerState::items` 中的有序下标列表。
    pub(crate) model_indices: Vec<usize>,
}

/// 【模型分类】【原厂规范排序位次】返回原厂键在 Magpie 规范顺序中的排序位次，未知原厂排在末尾。
///
/// 参数:
/// - `key`: 原厂 `models.dev` 键（空串表示「其他」）
///
/// 返回:
/// - 排序位次（越小越靠前）
pub(crate) fn maker_rank(key: &str) -> usize {
    if key.is_empty() {
        return MAKERS.len();
    }
    MAKERS
        .iter()
        .position(|&(k, _)| k == key)
        .unwrap_or(MAKERS.len())
}

/// 【模型分类】【推导模型原厂】根据原始模型 ID 与展示名识别原厂图标键与分组显示名。
///
/// 参数:
/// - `raw_id`: 完整模型引用（可能包含 `provider/` 前缀）
/// - `display_name`: 后端展示名称
///
/// 返回:
/// - `(原厂图标键, 分组显示名)`；未识别原厂时图标键为空串、显示名为 `"其他"`
pub(crate) fn infer_maker(raw_id: &str, display_name: &str) -> (String, String) {
    // 1. 提取剥离最外层本地供应商前缀后的模型核心段
    let model_slug = raw_id
        .trim()
        .rsplit('/')
        .next()
        .unwrap_or(raw_id)
        .trim();

    // 2. 优先按模型核心段识别原厂，再以展示名与中转内层段兜底
    let matched = detect_maker_key(model_slug)
        .or_else(|| detect_maker_key(display_name))
        .or_else(|| {
            let segs: Vec<&str> = raw_id
                .split('/')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if segs.len() >= 3 {
                detect_maker_key(segs[segs.len() - 2])
            } else {
                None
            }
        });

    if let Some(key) = matched
        && let Some(&(_, label)) = MAKERS.iter().find(|&&(k, _)| k == key)
    {
        return (key.to_owned(), label.to_owned());
    }
    (String::new(), "其他".to_owned())
}

/// 【模型分类】【构建分组与排序】按当前分组方式与自定义排序状态将模型分桶并排序。
///
/// 参数:
/// - `items`: 全量模型列表
/// - `group_by`: 分组维度（按供应商 / 按厂商）
/// - `has_custom_order`: 是否已存在用户手动拖拽的自定义顺序
/// - `fallback_group`: 模型无 `provider` 前缀时在「按供应商」模式下的兜底分组名
///
/// 返回:
/// - 有序的 [`ModelGroup`] 分组列表
pub(crate) fn build_groups(
    items: &[ModelEntry],
    group_by: ModelGroupBy,
    has_custom_order: bool,
    fallback_group: &str,
) -> Vec<ModelGroup> {
    match group_by {
        ModelGroupBy::Provider => build_provider_groups(items, has_custom_order, fallback_group),
        ModelGroupBy::Maker => build_maker_groups(items, has_custom_order),
    }
}

/// 【模型排序】【拖拽顺序拼合】对齐 Magpie `orderJoin`：已显示模型按拖拽顺序排列，
/// 隐藏模型紧随其所属分组最后一条已显示模型之后，确保重新勾选时落在合理位置。
///
/// 参数:
/// - `shown_indices`: 用户排序后的已显示模型下标序列
/// - `hidden_indices`: 当前已隐藏模型下标序列
/// - `items`: 全量模型列表
///
/// 返回:
/// - 合并后的完整模型下标序列
pub(crate) fn order_join(
    shown_indices: &[usize],
    hidden_indices: &[usize],
    items: &[ModelEntry],
) -> Vec<usize> {
    let mut last_by_provider: HashMap<&str, usize> = HashMap::new();
    for (pos, &idx) in shown_indices.iter().enumerate() {
        if let Some(item) = items.get(idx) {
            last_by_provider.insert(item.provider_str(), pos);
        }
    }
    let mut buckets: Vec<Vec<usize>> = shown_indices.iter().map(|&idx| vec![idx]).collect();
    let mut tail = Vec::new();
    for &idx in hidden_indices {
        let prov = items.get(idx).map_or("", ModelEntry::provider_str);
        if let Some(&pos) = last_by_provider.get(prov) {
            buckets[pos].push(idx);
        } else {
            tail.push(idx);
        }
    }
    let mut out = Vec::with_capacity(shown_indices.len() + hidden_indices.len());
    for mut b in buckets {
        out.append(&mut b);
    }
    out.append(&mut tail);
    out
}

/// 按供应商分组；未设置自定义排序时，组内按版本号新旧排序。
fn build_provider_groups(
    items: &[ModelEntry],
    has_custom_order: bool,
    fallback_group: &str,
) -> Vec<ModelGroup> {
    let mut groups: Vec<ModelGroup> = Vec::new();
    let mut index_map: HashMap<String, usize> = HashMap::new();
    let fallback = if fallback_group.trim().is_empty() {
        "可用模型"
    } else {
        fallback_group.trim()
    };

    for (idx, item) in items.iter().enumerate() {
        let prov = item.provider_str();
        let (key, label, icon_hint) = if prov.is_empty() {
            (fallback.to_owned(), fallback.to_owned(), fallback.to_owned())
        } else {
            (prov.to_owned(), prov.to_owned(), prov.to_owned())
        };
        if let Some(&g_idx) = index_map.get(&key) {
            groups[g_idx].model_indices.push(idx);
        } else {
            let g_idx = groups.len();
            index_map.insert(key.clone(), g_idx);
            groups.push(ModelGroup {
                key,
                label,
                icon_hint,
                is_maker: false,
                model_indices: vec![idx],
            });
        }
    }

    if !has_custom_order {
        for g in &mut groups {
            sort_group_by_version(&mut g.model_indices, items, false);
        }
    }
    groups
}

/// 按模型原厂（Maker）分组，遵循 Magpie `MAKERS` 固定顺序，「其他」置末并按自然名称排序。
fn build_maker_groups(items: &[ModelEntry], has_custom_order: bool) -> Vec<ModelGroup> {
    let mut buckets: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, item) in items.iter().enumerate() {
        buckets
            .entry(item.maker_key.clone())
            .or_default()
            .push(idx);
    }

    let mut groups = Vec::new();
    for &(key, label) in MAKERS {
        if let Some(mut indices) = buckets.remove(key) {
            if !has_custom_order {
                sort_group_by_version(&mut indices, items, false);
            }
            groups.push(ModelGroup {
                key: format!("\0{key}"),
                label: label.to_owned(),
                icon_hint: key.to_owned(),
                is_maker: true,
                model_indices: indices,
            });
        }
    }

    if let Some(mut others) = buckets.remove("") {
        if !has_custom_order {
            sort_group_by_version(&mut others, items, true);
        }
        groups.push(ModelGroup {
            key: "\0".to_owned(),
            label: "其他".to_owned(),
            icon_hint: String::new(),
            is_maker: true,
            model_indices: others,
        });
    }
    groups
}

/// 识别模型名称对应的 `models.dev` 规范原厂键（仅覆盖明确原厂特征）。
fn detect_maker_key(input: &str) -> Option<&'static str> {
    let lower = input.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains("deepseek") {
        return Some("deepseek");
    }
    if lower.contains("claude") || lower.contains("anthropic") {
        return Some("anthropic");
    }
    if lower.contains("gemini")
        || lower.contains("gemma")
        || lower.contains("imagen")
        || has_word_token(&lower, "palm")
    {
        return Some("google");
    }
    if lower.contains("gpt")
        || lower.contains("chatgpt")
        || lower.contains("codex")
        || lower.contains("openai")
        || has_openai_o_series(&lower)
    {
        return Some("openai");
    }
    if lower.contains("qwen")
        || has_word_token(&lower, "qwq")
        || has_word_token(&lower, "qvq")
        || lower.contains("wanx")
    {
        return Some("alibaba");
    }
    if lower.contains("glm") || lower.contains("chatglm") || lower.contains("zhipu") {
        return Some("zhipuai");
    }
    if lower.contains("kimi") || lower.contains("moonshot") {
        return Some("moonshotai");
    }
    if lower.contains("minimax") || has_word_token(&lower, "abab") {
        return Some("minimax");
    }
    if lower.contains("grok") || has_word_token(&lower, "xai") {
        return Some("xai");
    }
    if lower.contains("mistral")
        || lower.contains("mixtral")
        || lower.contains("codestral")
        || lower.contains("devstral")
        || lower.contains("pixtral")
        || lower.contains("ministral")
        || lower.contains("magistral")
    {
        return Some("mistral");
    }
    if lower.contains("llama") {
        return Some("meta");
    }
    if lower.contains("doubao") || lower.contains("bytedance") || has_word_token(&lower, "seed") {
        return Some("volcengine");
    }
    if lower.contains("mimo") || lower.contains("xiaomi") {
        return Some("xiaomi");
    }
    if lower.contains("stepfun") || lower.starts_with("step-") || lower.contains("/step-") {
        return Some("stepfun");
    }
    if lower.contains("hunyuan") {
        return Some("tencent-tokenhub");
    }
    None
}

fn has_word_token(lower: &str, token: &str) -> bool {
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part == token)
}

fn has_openai_o_series(lower: &str) -> bool {
    lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| matches!(part, "o1" | "o3" | "o4"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::model_picker::extract_context_short;

    fn mk(id: &str, provider: Option<&str>, label: &str, detail: &str) -> ModelEntry {
        let model_name = provider
            .and_then(|p| id.strip_prefix(p).and_then(|s| s.strip_prefix('/')))
            .unwrap_or(id)
            .to_owned();
        let (maker_key, maker_label) = infer_maker(id, label);
        ModelEntry {
            id: id.into(),
            provider: provider.map(ToOwned::to_owned),
            model_name,
            label: label.into(),
            detail: detail.into(),
            active: false,
            maker_key,
            maker_label,
            context_short: extract_context_short(detail),
        }
    }

    #[test]
    fn maker_inference_and_version_sorting_match_magpie() {
        let items = vec![
            mk("p/gpt-4.1", Some("p"), "GPT-4.1", "1m ctx"),
            mk("p/gpt-5.2-preview", Some("p"), "GPT-5.2 Preview", "256k ctx"),
            mk("p/gpt-5.2", Some("p"), "GPT-5.2", "400k ctx"),
            mk("p/claude-sonnet-4-5", Some("p"), "Claude Sonnet 4.5", "200k ctx"),
            mk("p/hy4", Some("p"), "Hy4", "960k ctx"),
            mk("p/deepseek-v4.1-flash", Some("p"), "DeepSeek V4.1 Flash", "1m ctx"),
        ];

        assert_eq!(items[0].context_short, "1M");
        assert_eq!(items[4].context_short, "960K");
        assert_eq!(items[4].maker_key, "");
        assert_eq!(items[5].maker_key, "deepseek");

        let by_maker = build_groups(&items, ModelGroupBy::Maker, false, "本地");
        let labels: Vec<&str> = by_maker.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["Anthropic", "OpenAI", "DeepSeek", "其他"]);

        let openai = &by_maker[1];
        let openai_names: Vec<&str> = openai
            .model_indices
            .iter()
            .map(|&i| items[i].display_label())
            .collect();
        assert_eq!(openai_names, ["GPT-5.2", "GPT-5.2 Preview", "GPT-4.1"]);
    }

    #[test]
    fn order_join_keeps_hidden_models_with_their_provider() {
        let items = vec![
            mk("a/m1", Some("a"), "M1", ""),
            mk("a/m2", Some("a"), "M2", ""),
            mk("b/m3", Some("b"), "M3", ""),
            mk("b/m4", Some("b"), "M4", ""),
        ];
        let joined = order_join(&[2, 0], &[1, 3], &items);
        assert_eq!(joined, [2, 3, 0, 1]);
    }
}
