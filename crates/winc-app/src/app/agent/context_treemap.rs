//! 【Winc Agent】【上下文 Treemap 布局与数值格式化】实现按六大语义分类聚合的双层
//! Squarified Treemap 切分引擎（确保同色系区块自然聚簇、微小非零分类保持可见条带）、
//! 上下文紧凑 Token 格式化以及离线快照测试样本构造。

use cpui_render::Rect;

use super::context_window::{ContextBreakdownItem, ContextCategory};
#[cfg(test)]
use super::context_window::ContextWindowSnapshot;

/// Treemap 布局输出的单个圆角矩形区块。
#[derive(Debug, Clone)]
pub(crate) struct TreemapTile {
    pub(crate) rect: Rect,
    pub(crate) category: ContextCategory,
    pub(crate) label: String,
    pub(crate) tokens: u64,
}

/// 将上下文明细项按六大分类先分区、再在各分类内运行 Squarified Treemap 切分，
/// 使同色系区块紧邻成组且所有非零分类均可清晰辨识。
///
/// 参数:
/// - `items`: 上下文明细列表
/// - `area`: 已用上下文在图表中的绘制矩形
///
/// 返回:
/// - 所有非零面积区块的精确矩形与元信息
pub(crate) fn build_treemap_tiles(items: &[ContextBreakdownItem], area: Rect) -> Vec<TreemapTile> {
    if area.w < 8.0 || area.h < 8.0 || items.is_empty() {
        return Vec::new();
    }

    // 1. 按固定语义展示顺序聚合六大分类，并给极小非零分类（如文件/工具结果）保留可读视觉下限权重
    struct CatGroup {
        category: ContextCategory,
        actual_tokens: u64,
        visual_weight: f64,
        entries: Vec<(String, u64)>,
    }

    let raw_total: u64 = items.iter().map(|i| i.tokens).sum();
    if raw_total == 0 {
        return Vec::new();
    }
    let min_cat_weight = (raw_total as f64) * 0.022;
    let mut groups: Vec<CatGroup> = Vec::new();

    for cat in ContextCategory::ALL {
        let mut cat_items: Vec<&ContextBreakdownItem> = items
            .iter()
            .filter(|i| i.category == cat && i.tokens > 0)
            .collect();
        cat_items.sort_by_key(|i| std::cmp::Reverse(i.tokens));
        if cat_items.is_empty() {
            continue;
        }
        let cat_sum: u64 = cat_items.iter().map(|i| i.tokens).sum();
        let max_direct = match cat {
            ContextCategory::Conversation | ContextCategory::Tools => 3,
            ContextCategory::SystemPrompt => 2,
            _ => 1,
        };
        let mut entries: Vec<(String, u64)> = Vec::new();
        for item in cat_items.iter().take(max_direct) {
            let title = if item.count > 1 {
                format!("{} ×{}", item.name, item.count)
            } else {
                item.name.clone()
            };
            entries.push((title, item.tokens));
        }
        if cat_items.len() > max_direct {
            let tail = &cat_items[max_direct..];
            let tail_tokens: u64 = tail.iter().map(|i| i.tokens).sum();
            if tail_tokens > 0 {
                entries.push((format!("另外 {} 项", tail.len()), tail_tokens));
            }
        }
        groups.push(CatGroup {
            category: cat,
            actual_tokens: cat_sum,
            visual_weight: (cat_sum as f64).max(min_cat_weight),
            entries,
        });
    }
    if groups.is_empty() {
        return Vec::new();
    }

    // 2. 外层按分类视觉权重执行 Squarified 切分（较大分类优先靠左，极小分类自然收束在右缘）
    groups.sort_by(|a, b| {
        b.actual_tokens
            .cmp(&a.actual_tokens)
            .then_with(|| a.category.filter_slot().cmp(&b.category.filter_slot()))
    });
    let cat_weights: Vec<f64> = groups.iter().map(|g| g.visual_weight).collect();
    let cat_rects = squarify_weights(&cat_weights, area);

    // 3. 内层在每个分类的独立区域内再执行 Squarified 切分，使同色区块紧致聚簇
    let mut out = Vec::new();
    for (group, cat_rect) in groups.into_iter().zip(cat_rects) {
        if cat_rect.w < 3.0 || cat_rect.h < 3.0 {
            continue;
        }
        let min_entry_w = (group.actual_tokens as f64) * 0.06;
        let entry_weights: Vec<f64> = group
            .entries
            .iter()
            .map(|(_, tok)| (*tok as f64).max(min_entry_w))
            .collect();
        let sub_rects = squarify_weights(&entry_weights, cat_rect);
        for ((label, tokens), rect) in group.entries.into_iter().zip(sub_rects) {
            if rect.w >= 2.0 && rect.h >= 2.0 {
                out.push(TreemapTile {
                    rect,
                    category: group.category,
                    label,
                    tokens,
                });
            }
        }
    }
    out
}

/// 标准 Squarified Treemap 核心数值切分器：按权重切片将矩形 `area` 切分为等长矩形数组。
///
/// 参数:
/// - `weights`: 按降序或分组序排列的正权重切片
/// - `area`: 待切分的父矩形
///
/// 返回:
/// - 与 `weights` 一一对应的子矩形列表
fn squarify_weights(weights: &[f64], area: Rect) -> Vec<Rect> {
    let total: f64 = weights.iter().copied().filter(|w| *w > 0.0).sum();
    if weights.is_empty() || total <= 0.0 || area.w <= 0.5 || area.h <= 0.5 {
        return vec![Rect::new(area.x, area.y, 0.0, 0.0); weights.len()];
    }

    let mut out = Vec::with_capacity(weights.len());
    let mut rem = area;
    let mut idx = 0usize;
    let mut rem_total = total;

    while idx < weights.len() && rem.w >= 0.5 && rem.h >= 0.5 && rem_total > 0.0 {
        let horizontal_strip = rem.w < rem.h;
        let side = if horizontal_strip { rem.w } else { rem.h } as f64;
        let rem_area = (rem.w as f64) * (rem.h as f64);

        let mut row_end = idx + 1;
        let mut row_sum = weights[idx].max(0.0);
        let mut best_worst = worst_aspect(&weights[idx..row_end], row_sum, rem_total, rem_area, side);

        while row_end < weights.len() {
            let next_sum = row_sum + weights[row_end].max(0.0);
            let next_worst =
                worst_aspect(&weights[idx..=row_end], next_sum, rem_total, rem_area, side);
            if next_worst <= best_worst {
                row_sum = next_sum;
                best_worst = next_worst;
                row_end += 1;
            } else {
                break;
            }
        }

        let frac = (row_sum / rem_total).clamp(0.0, 1.0) as f32;
        if horizontal_strip {
            let strip_h = (rem.h * frac).max(1.0).min(rem.h);
            let mut x = rem.x;
            for (k, w_val) in weights[idx..row_end].iter().enumerate() {
                let w = if k + 1 == row_end - idx {
                    (rem.right() - x).max(0.0)
                } else {
                    (rem.w * (*w_val / row_sum) as f32).max(1.0)
                };
                out.push(Rect::new(x, rem.y, w, strip_h));
                x += w;
            }
            rem = Rect::new(rem.x, rem.y + strip_h, rem.w, (rem.h - strip_h).max(0.0));
        } else {
            let strip_w = (rem.w * frac).max(1.0).min(rem.w);
            let mut y = rem.y;
            for (k, w_val) in weights[idx..row_end].iter().enumerate() {
                let h = if k + 1 == row_end - idx {
                    (rem.bottom() - y).max(0.0)
                } else {
                    (rem.h * (*w_val / row_sum) as f32).max(1.0)
                };
                out.push(Rect::new(rem.x, y, strip_w, h));
                y += h;
            }
            rem = Rect::new(rem.x + strip_w, rem.y, (rem.w - strip_w).max(0.0), rem.h);
        }

        rem_total -= row_sum;
        idx = row_end;
    }

    while out.len() < weights.len() {
        out.push(Rect::new(rem.x, rem.y, 0.0, 0.0));
    }
    out
}

/// 计算候选行在当前剩余矩形中的最差长宽比（越小越接近正方形）。
fn worst_aspect(row: &[f64], row_sum: f64, rem_total: f64, rem_area: f64, side: f64) -> f64 {
    if row.is_empty() || row_sum <= 0.0 || rem_total <= 0.0 || side <= 0.0 {
        return f64::INFINITY;
    }
    let scale = rem_area / rem_total;
    let s2 = side * side;
    let r_area = row_sum * scale;
    let r2 = r_area * r_area;
    let mut max_a = 0.0_f64;
    let mut min_a = f64::INFINITY;
    for w in row {
        let a = (*w * scale).max(1.0);
        max_a = max_a.max(a);
        min_a = min_a.min(a);
    }
    ((s2 * max_a) / r2).max(r2 / (s2 * min_a))
}

/// 将 Token 数格式化为大写紧凑字符串（如 `38.9K`、`960K`、`2K`、`1.3M`、`461`）。
///
/// 参数:
/// - `tokens`: 原始 Token 计数
///
/// 返回:
/// - 格式化后的短字符串
pub(crate) fn format_ctx_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let m = tokens as f64 / 1_000_000.0;
        if (m - m.round()).abs() < 0.05 {
            format!("{}M", m.round() as u64)
        } else {
            format!("{m:.1}M")
        }
    } else if tokens >= 1_000 {
        let k = tokens as f64 / 1_000.0;
        if k >= 100.0 || (k - k.round()).abs() < 0.05 {
            format!("{}K", k.round() as u64)
        } else {
            format!("{k:.1}K")
        }
    } else {
        tokens.to_string()
    }
}

/// 生成供视觉与交互回归测试使用的标准上下文窗口快照样本。
#[cfg(test)]
pub(crate) fn sample_context_snapshot_for_test() -> ContextWindowSnapshot {
    let items = vec![
        ContextBreakdownItem {
            name: "t3_code".into(),
            category: ContextCategory::Tools,
            tokens: 8_700,
            count: 65,
            tag: Some("MCP".into()),
        },
        ContextBreakdownItem {
            name: "第 3 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 7_300,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "第 4 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 4_500,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "agent 提示词".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 3_500,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "技能".into(),
            category: ContextCategory::Skills,
            tokens: 2_900,
            count: 1,
            tag: Some("skills".into()),
        },
        ContextBreakdownItem {
            name: "第 1 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 2_000,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "collaboration".into(),
            category: ContextCategory::Tools,
            tokens: 1_300,
            count: 6,
            tag: Some("namespace".into()),
        },
        ContextBreakdownItem {
            name: "cua_repl".into(),
            category: ContextCategory::Tools,
            tokens: 1_100,
            count: 2,
            tag: Some("MCP".into()),
        },
        ContextBreakdownItem {
            name: "系统指令与规则".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 1_050,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "工作区环境上下文".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 1_050,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "运行期安全策略".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 1_000,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "fs_tools".into(),
            category: ContextCategory::Tools,
            tokens: 950,
            count: 6,
            tag: Some("namespace".into()),
        },
        ContextBreakdownItem {
            name: "shell_exec".into(),
            category: ContextCategory::Tools,
            tokens: 850,
            count: 4,
            tag: Some("namespace".into()),
        },
        ContextBreakdownItem {
            name: "git_ops".into(),
            category: ContextCategory::Tools,
            tokens: 800,
            count: 4,
            tag: Some("namespace".into()),
        },
        ContextBreakdownItem {
            name: "第 2 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 700,
            count: 1,
            tag: None,
        },
        ContextBreakdownItem {
            name: "search_tools".into(),
            category: ContextCategory::Tools,
            tokens: 700,
            count: 3,
            tag: Some("namespace".into()),
        },
        ContextBreakdownItem {
            name: "工具输出摘要".into(),
            category: ContextCategory::ToolResults,
            tokens: 461,
            count: 4,
            tag: None,
        },
        ContextBreakdownItem {
            name: "文件引用".into(),
            category: ContextCategory::Files,
            tokens: 1,
            count: 1,
            tag: None,
        },
    ];
    ContextWindowSnapshot {
        backend_label: "Codex".into(),
        backend_id: "codex".into(),
        model_label: "workbuddy/hy4std".into(),
        session_title: "Greeting".into(),
        session_short_id: "1796417339271".into(),
        counted: true,
        used_tokens: 38_900,
        window_tokens: 960_000,
        cached_tokens: 38_700,
        fresh_tokens: 203,
        items,
        history_points: vec![
            8_200, 11_500, 14_800, 19_400, 24_200, 28_600, 31_400, 33_900, 35_800, 37_200, 38_100,
            38_900,
        ],
        turn_count: 4,
        request_count: 24,
    }
}
