//! 【Winc Agent】【模型检索】统一命令、模型浮层和供应商编辑器的候选排序。

use winc_agent::acp::ConfigOption;

use super::modals::AgentPickerItem;

impl AgentPickerItem {
    /// 从内置模型完整引用提取供应商，外部后端的路径不作为来源。
    pub(crate) fn provider(&self) -> &str {
        self.id
            .split_once('/')
            .map(|(provider, _)| provider)
            .filter(|&provider| {
                self.badge == provider || self.badge.strip_prefix("当前 · ") == Some(provider)
            })
            .unwrap_or("")
    }
}

/// 返回快捷列表原始下标，优先当前模型，再按供应商各选一项，最后按原顺序补足。
pub(super) fn shortcuts(items: &[AgentPickerItem]) -> Vec<usize> {
    let mut result: Vec<_> = items
        .iter()
        .position(|item| item.active)
        .into_iter()
        .collect();
    for distinct in [true, false] {
        for (i, item) in items.iter().enumerate() {
            if result.len() == 5 {
                return result;
            }
            if result.contains(&i)
                || (distinct
                    && result
                        .iter()
                        .any(|&j| items[j].provider() == item.provider()))
            {
                continue;
            }
            result.push(i);
        }
    }
    result
}

/// 用模型配置和内置路由标识构造列表，保留完整 ID 供提交时使用。
pub(super) fn model_items(opt: &ConfigOption, builtin: bool) -> Vec<AgentPickerItem> {
    opt.options
        .iter()
        .map(|choice| {
            let active = choice.value == opt.current_value;
            let provider = choice
                .value
                .split_once('/')
                .map(|(id, _)| id.trim())
                .filter(|id| builtin && !id.is_empty());
            let badge = match (active, provider) {
                (true, Some(id)) => format!("当前 · {id}"),
                (true, None) => "当前".into(),
                (false, Some(id)) => id.to_owned(),
                _ => String::new(),
            };
            AgentPickerItem {
                id: choice.value.clone(),
                label: choice.name.clone(),
                detail: choice.description.clone(),
                badge,
                active,
            }
        })
        .collect()
}

/// 计算单个小写关键词在字段中的匹配级别，数值越小越优先。
fn score(field: &str, term: &str) -> Option<usize> {
    if field == term {
        return Some(0);
    }
    if field.starts_with(term) {
        return Some(1);
    }
    if field.contains(term) {
        return Some(2);
    }
    // 1. 支持 gpt41 等省略分隔符的输入，优先紧密的子序列
    let mut chars = field.chars();
    let mut gaps = 0;
    for ch in term.chars() {
        gaps += chars.position(|c| c == ch)?;
    }
    Some(3 + gaps)
}

/// 按查询词匹配每行的多个字段，返回稳定排序的原始下标。空查询保留原顺序。
pub(super) fn rank<'a, const N: usize>(
    query: &str,
    rows: impl Iterator<Item = [&'a str; N]>,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return (0..rows.count()).collect();
    }
    let mut matches = Vec::new();
    for (idx, row) in rows.enumerate() {
        let fields = row.map(str::to_lowercase);
        let cost: Option<usize> = query
            .split_whitespace()
            .map(|term| fields.iter().filter_map(|field| score(field, term)).min())
            .sum();
        if let Some(cost) = cost {
            matches.push((cost, idx));
        }
    }
    matches.sort_unstable();
    matches.into_iter().map(|(_, idx)| idx).collect()
}

/// 返回完整引用中的模型部分，保留中转服务模型名自带的斜杠。
fn model_id(id: &str) -> &str {
    id.split_once('/').map_or(id, |(_, model)| model)
}

/// 用查询词搜索浮层的名称、引用和说明，返回候选原始下标。
pub(super) fn matches(items: &[AgentPickerItem], query: &str) -> Vec<usize> {
    rank(
        query,
        items.iter().map(|item| {
            [
                item.id.as_str(),
                model_id(&item.id),
                &item.label,
                &item.detail,
                &item.badge,
            ]
        }),
    )
}

/// 为命令解析唯一目标下标。完整引用优先，名称冲突时交由用户确认。
pub(super) fn unique(items: &[AgentPickerItem], query: &str) -> Option<usize> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let mut exact = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.id.eq_ignore_ascii_case(query));
    if let Some((index, _)) = exact.next() {
        return exact.next().is_none().then_some(index);
    }
    let mut names = items.iter().enumerate().filter(|(_, item)| {
        item.label.eq_ignore_ascii_case(query) || model_id(&item.id).eq_ignore_ascii_case(query)
    });
    if let Some((index, _)) = names.next() {
        return names.next().is_none().then_some(index);
    }
    // 2. 地址、上下文等说明只用于浏览，不单独作为直接切换的依据
    let found = matches(items, query);
    let &[index] = found.as_slice() else {
        return None;
    };
    let item = &items[index];
    (!rank(query, std::iter::once([item.id.as_str(), &item.label])).is_empty()).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::agent::modals::{AgentPickerKind, AgentPickerState};

    /// 按指定引用生成测试候选，模拟多家供应商提供同一模型。
    fn item(id: &str) -> AgentPickerItem {
        AgentPickerItem {
            id: id.into(),
            label: model_id(id).into(),
            active: false,
            badge: String::new(),
            detail: "128k".into(),
        }
    }

    /// 完整引用和唯一名称优先，同名、描述和空匹配不能静默切换。
    #[test]
    fn resolves_only_unambiguous_names() {
        let items = [item("a/gpt-4.1-mini"), item("a/gpt-4.1"), item("b/gpt-4.1")];
        assert_eq!(matches(&items, "GPT-4.1"), [1, 2, 0]);
        assert_eq!(unique(&items, "GPT-4.1"), None);
        assert_eq!(unique(&items, "A/gpt-4.1"), Some(1));
        assert_eq!(unique(&items, "gpt41mi"), Some(0));
        assert_eq!(unique(&items, "b gpt41"), Some(2));
        assert_eq!(unique(&items[..1], "128k"), None);
        assert_eq!(unique(&items, "unknown"), None);
        assert_eq!(matches(&items, ""), [0, 1, 2]);
    }

    /// 后端刷新列表时按完整 ID 保留选择，清空搜索后恢复当前模型。
    #[test]
    fn keeps_selection_across_refresh() {
        let mut picker = AgentPickerState::new(AgentPickerKind::Model, String::new(), vec![], 0);
        let mut active = item("b/sonnet");
        active.active = true;
        picker.refresh_models(vec![item("a/sonnet"), active.clone()]);
        assert_eq!(picker.selected, 1);
        picker.filter.set_text("son");
        picker.sync_filter();
        picker.refresh_models(vec![active, item("a/sonnet")]);
        assert_eq!(picker.selected, 1);
        picker.filter.set_text("");
        picker.sync_filter();
        assert_eq!(picker.selected, 0);
    }
}
