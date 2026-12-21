//! 【Winc Agent】【Magpie 对齐 Treemap 与 400 格单元网格布局引擎】
//! 完整复刻 `magpie/internal/gui/assets/context.js` 中的：
//! - `share.powf(0.35)` 柔和非线性已用面积映射；
//! - `TILE_FLOOR = 700` + `TILE_SIDE = 16` 多轮反窄条松弛迭代 + `TILE_MIN = 1500` 尾项聚合成「另外 N 项」；
//! - `CELLS = 400` 最大余数法点阵单元格分配算法；
//! - 上下文紧凑 Token 格式化与离线回归测试样本。

use cpui_render::Rect;

#[cfg(test)]
use super::context_detail::{ContextDetailPiece, ContextPieceRole};
use super::context_window::{ContextBreakdownItem, ContextCategory, ContextWindowSnapshot};

/// Magpie `CELLS = 400`（25×16 单元网格）。
pub(crate) const WAFFLE_CELLS: usize = 400;
/// 单项独立成块的最小面积阈值（逻辑平方像素，对应 Magpie `TILE_MIN = 1500`）。
const TILE_MIN_AREA: f64 = 1500.0;
/// 单个分类最大独立子块数（对应 Magpie `TILE_MAX = 12`）。
const TILE_MAX_PER_PART: usize = 12;
/// 任意分类区块最小视觉面积下限（对应 Magpie `TILE_FLOOR = 700`）。
const TILE_FLOOR_AREA: f64 = 700.0;
/// 任意分类区块最小边长下限（对应 Magpie `TILE_SIDE = 16`）。
const TILE_MIN_SIDE: f32 = 16.0;

/// Treemap 布局输出的单个圆角矩形区块。
#[derive(Debug, Clone)]
pub(crate) struct TreemapTile {
    pub(crate) rect: Rect,
    pub(crate) category: ContextCategory,
    pub(crate) label: String,
    pub(crate) tokens: u64,
    /// 若该区块对应单条明细项则携带 `snapshot.items` 下标，聚合项（如「另外 N 项」）为 `None`
    pub(crate) item_index: Option<usize>,
}

/// 按 Magpie `tilesOf` 算法计算已用占比宽度曲线 `share.powf(0.35)`。
pub(crate) fn magpie_used_width_fraction(used_tokens: u64, window_tokens: u64, total_w: f32) -> f32 {
    let scale = window_tokens.max(used_tokens).max(1);
    if used_tokens == 0 || total_w <= 1.0 {
        return 0.0;
    }
    if used_tokens >= scale {
        return 1.0;
    }
    let share = (used_tokens as f64 / scale as f64).clamp(0.0, 1.0);
    let len = (total_w as f64 * share.powf(0.35)).max((total_w as f64).min(36.0));
    (len as f32 / total_w).clamp(0.0, 1.0)
}

/// 按 Magpie `tilesOf` 实现双层 Squarified Treemap（带反窄条迭代与 `TILE_MIN` 尾项合并）。
///
/// 参数:
/// - `items`: 上下文明细列表
/// - `area`: 已用上下文在图表中的绘制矩形
///
/// 返回:
/// - 所有可见区块的精确矩形与元信息
pub(crate) fn build_treemap_tiles(items: &[ContextBreakdownItem], area: Rect) -> Vec<TreemapTile> {
    if area.w < 8.0 || area.h < 8.0 || items.is_empty() {
        return Vec::new();
    }

    struct PartBucket<'a> {
        category: ContextCategory,
        tokens: u64,
        items: Vec<(usize, &'a ContextBreakdownItem)>,
    }

    // 1. 按 Magpie 固定 `PARTS` 顺序汇总非零分类（确保同色系始终处于稳定区域）
    let mut parts: Vec<PartBucket<'_>> = Vec::new();
    for cat in ContextCategory::ALL {
        let mut list: Vec<(usize, &ContextBreakdownItem)> = items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.category == cat && i.tokens > 0)
            .collect();
        if list.is_empty() {
            continue;
        }
        list.sort_by_key(|(_, i)| std::cmp::Reverse(i.tokens));
        let tok: u64 = list.iter().map(|(_, i)| i.tokens).sum();
        parts.push(PartBucket {
            category: cat,
            tokens: tok,
            items: list,
        });
    }
    if parts.is_empty() {
        return Vec::new();
    }

    // 2. 外层分类先施加 `TILE_FLOOR_AREA` 面积下限，再最多迭代 8 轮消除窄于 `TILE_MIN_SIDE` 的细条
    let total_area = (area.w as f64) * (area.h as f64);
    let mut part_weights: Vec<f64> = floored_weights(
        &parts.iter().map(|p| p.tokens as f64).collect::<Vec<_>>(),
        total_area,
    );
    let mut part_rects = squarify_weights(&part_weights, area);
    for _ in 0..8 {
        let mut any_thin = false;
        for (idx, r) in part_rects.iter().enumerate() {
            let min_s = r.w.min(r.h);
            if min_s < TILE_MIN_SIDE {
                any_thin = true;
                part_weights[idx] *= (TILE_MIN_SIDE as f64 / (min_s.max(1.0) as f64)) * 1.05;
            }
        }
        if !any_thin {
            break;
        }
        part_rects = squarify_weights(&part_weights, area);
    }

    // 3. 内层在各分类矩形内按 `TILE_MIN_AREA` 筛选独立块并将长尾合并为「另外 N 项」
    let mut out = Vec::new();
    for (part, prect) in parts.into_iter().zip(part_rects) {
        let p_area = (prect.w as f64) * (prect.h as f64);
        if prect.w < 3.0 || prect.h < 3.0 {
            continue;
        }
        if part.items.is_empty() || p_area < TILE_MIN_AREA * 2.0 {
            let (label, item_index) = if part.items.len() == 1 {
                (format_tile_item_name(part.items[0].1), Some(part.items[0].0))
            } else {
                (part.category.label().to_owned(), None)
            };
            out.push(TreemapTile {
                rect: prect,
                category: part.category,
                label,
                tokens: part.tokens,
                item_index,
            });
            continue;
        }

        let isum = part.tokens.max(1) as f64;
        let mut kept: Vec<(usize, &ContextBreakdownItem)> = Vec::new();
        let mut rest: Vec<(usize, &ContextBreakdownItem)> = Vec::new();
        for &(orig_idx, it) in &part.items {
            if kept.len() < TILE_MAX_PER_PART
                && ((it.tokens as f64 / isum) * p_area) >= TILE_MIN_AREA
            {
                kept.push((orig_idx, it));
            } else {
                rest.push((orig_idx, it));
            }
        }

        let mut sub_labels: Vec<(String, u64, Option<usize>)> = kept
            .iter()
            .map(|&(orig_idx, it)| (format_tile_item_name(it), it.tokens, Some(orig_idx)))
            .collect();
        if rest.len() == 1 && kept.is_empty() {
            sub_labels.push((
                format_tile_item_name(rest[0].1),
                rest[0].1.tokens,
                Some(rest[0].0),
            ));
        } else if !rest.is_empty() {
            let rest_tok: u64 = rest.iter().map(|(_, i)| i.tokens).sum();
            sub_labels.push((format!("另外 {} 项", rest.len()), rest_tok, None));
        }

        let sub_w = floored_weights(
            &sub_labels.iter().map(|(_, t, _)| *t as f64).collect::<Vec<_>>(),
            p_area,
        );
        let laid = squarify_weights(&sub_w, prect);
        if laid.iter().any(|q| q.w.min(q.h) < 14.0) {
            out.push(TreemapTile {
                rect: prect,
                category: part.category,
                label: part.category.label().to_owned(),
                tokens: part.tokens,
                item_index: None,
            });
            continue;
        }
        for ((label, tokens, item_index), rect) in sub_labels.into_iter().zip(laid) {
            if rect.w >= 2.0 && rect.h >= 2.0 {
                out.push(TreemapTile {
                    rect,
                    category: part.category,
                    label,
                    tokens,
                    item_index,
                });
            }
        }
    }
    out
}

/// 按 Magpie `cellsOf` 最大余数法将上下文窗口映射为 400 个等权网格单元（每个非零分类至少占 1 格）。
///
/// 参数:
/// - `snap`: 当前上下文窗口快照
///
/// 返回:
/// - 长度为 `400` 的分类选项数组（`None` 表示剩余空间）
pub(crate) fn build_waffle_cells(snap: &ContextWindowSnapshot) -> Vec<Option<ContextCategory>> {
    let scale = snap.window_tokens.max(snap.used_tokens).max(1);
    let used_cells = ((snap.used_tokens as f64 / scale as f64) * WAFFLE_CELLS as f64)
        .round()
        .clamp(0.0, WAFFLE_CELLS as f64) as usize;

    let active: Vec<(ContextCategory, u64)> = ContextCategory::ALL
        .iter()
        .filter_map(|&cat| {
            let tok = snap.category_tokens(cat);
            (tok > 0).then_some((cat, tok))
        })
        .collect();

    if active.is_empty() || used_cells == 0 {
        return vec![None; WAFFLE_CELLS];
    }

    let target_used = used_cells.max(active.len()).min(WAFFLE_CELLS);
    let sum: f64 = active.iter().map(|(_, t)| *t as f64).sum::<f64>().max(1.0);
    let want: Vec<f64> = active
        .iter()
        .map(|(_, t)| (*t as f64 / sum) * target_used as f64)
        .collect();
    let mut got: Vec<usize> = want.iter().map(|w| (w.floor() as usize).max(1)).collect();

    let mut cur_sum: usize = got.iter().sum();
    if cur_sum < target_used {
        let mut remainders: Vec<(f64, usize)> = want
            .iter()
            .enumerate()
            .map(|(i, w)| (w - w.floor(), i))
            .collect();
        remainders.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut j = 0usize;
        while cur_sum < target_used && !remainders.is_empty() {
            got[remainders[j % remainders.len()].1] += 1;
            cur_sum += 1;
            j += 1;
        }
    } else if cur_sum > target_used {
        for g in got.iter_mut().rev() {
            while cur_sum > target_used && *g > 1 {
                *g -= 1;
                cur_sum -= 1;
            }
        }
    }

    let mut cells = Vec::with_capacity(WAFFLE_CELLS);
    for ((cat, _), count) in active.into_iter().zip(got) {
        for _ in 0..count {
            if cells.len() < WAFFLE_CELLS {
                cells.push(Some(cat));
            }
        }
    }
    while cells.len() < WAFFLE_CELLS {
        cells.push(None);
    }
    cells
}

/// 格式化 Treemap 区块标题（文件/记忆路径仅取文件名，聚合项附加 `×N`）。
fn format_tile_item_name(it: &ContextBreakdownItem) -> String {
    let base = if matches!(it.category, ContextCategory::Files | ContextCategory::Memory)
        && let Some(pos) = it.name.rfind('/')
        && pos + 1 < it.name.len()
    {
        &it.name[pos + 1..]
    } else {
        it.name.as_str()
    };
    if it.count > 1 {
        format!("{base} ×{}", it.count)
    } else {
        base.to_owned()
    }
}

/// 为权重切片施加最小面积下限（对应 Magpie `floored(vals, area)`）。
fn floored_weights(vals: &[f64], area: f64) -> Vec<f64> {
    let sum: f64 = vals.iter().copied().sum();
    if sum <= 0.0 {
        return vals.to_vec();
    }
    let lo = (sum * TILE_FLOOR_AREA) / area.max(1.0);
    vals.iter().map(|v| v.max(lo)).collect()
}

/// 标准 Squarified Treemap 核心数值切分器（对齐 Magpie `squarify`）。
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
        let mut best_worst =
            worst_aspect(&weights[idx..row_end], row_sum, rem_total, rem_area, side);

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

/// 计算候选行在当前剩余矩形中的最差长宽比。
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

/// 对齐 Magpie `fmtK`：将 Token 数格式化为大写紧凑字符串（如 `38.9K`、`960K`、`2K`、`1.3M`、`461`）。
pub(crate) fn format_ctx_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let m = tokens as f64 / 1_000_000.0;
        if tokens >= 10_000_000 {
            trim_trailing_zero(format!("{m:.1}")) + "M"
        } else {
            trim_trailing_zero(format!("{m:.2}")) + "M"
        }
    } else if tokens >= 1_000 {
        let k = tokens as f64 / 1_000.0;
        if tokens >= 100_000 {
            format!("{}K", k.round() as u64)
        } else {
            trim_trailing_zero(format!("{k:.1}")) + "K"
        }
    } else {
        tokens.to_string()
    }
}

fn trim_trailing_zero(s: String) -> String {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

/// 生成供视觉与交互回归测试使用的标准上下文窗口快照样本（合计严格等于 `38_900`）。
#[cfg(test)]
pub(crate) fn sample_context_snapshot_for_test() -> ContextWindowSnapshot {
    let mk_piece = |role: ContextPieceRole, name: &str, meta: &str, tokens: u64, text: &str| {
        ContextDetailPiece {
            role,
            name: name.to_owned(),
            meta: meta.to_owned(),
            tokens,
            text: text.to_owned(),
        }
    };
    let items = vec![
        ContextBreakdownItem {
            name: "t3_code".into(),
            category: ContextCategory::Tools,
            tokens: 8_700,
            count: 65,
            tag: Some("MCP".into()),
            pieces: vec![
                mk_piece(
                    ContextPieceRole::ToolDef,
                    "mcp__t3_code__search",
                    "直连工具 · mcp",
                    2_600,
                    "=== 工具描述 ===\n按语义与符号关系检索工作区代码。\n\n=== 参数 Schema (JSON) ===\n{\n  \"type\": \"object\",\n  \"properties\": {\n    \"query\": { \"type\": \"string\" },\n    \"limit\": { \"type\": \"integer\" }\n  },\n  \"required\": [\"query\"]\n}",
                ),
                mk_piece(
                    ContextPieceRole::ToolDef,
                    "mcp__t3_code__outline",
                    "直连工具 · mcp",
                    1_400,
                    "=== 工具描述 ===\n提取文件或模块的符号大纲。\n\n=== 参数 Schema (JSON) ===\n{\n  \"type\": \"object\",\n  \"properties\": { \"path\": { \"type\": \"string\" } },\n  \"required\": [\"path\"]\n}",
                ),
            ],
        },
        ContextBreakdownItem {
            name: "第 3 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 7_300,
            count: 1,
            tag: None,
            pieces: vec![
                mk_piece(
                    ContextPieceRole::User,
                    "第 3 轮提问",
                    "",
                    1_200,
                    "参考 magpie，上下文窗口里面可以继续点详细的内容，直接看提示词内容和工具内容。",
                ),
                mk_piece(
                    ContextPieceRole::Assistant,
                    "",
                    "",
                    6_100,
                    "已按 magpie `ctxtext.js` 补全详情钻取视图，支持查看系统提示词、工具 Schema 与调用输出。",
                ),
            ],
        },
        ContextBreakdownItem {
            name: "第 4 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 4_500,
            count: 1,
            tag: None,
            pieces: vec![mk_piece(
                ContextPieceRole::User,
                "第 4 轮提问",
                "",
                4_500,
                "核对一下亮暗主题排版与滚动条表现。",
            )],
        },
        ContextBreakdownItem {
            name: "agent 提示词".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 3_500,
            count: 1,
            tag: None,
            pieces: vec![mk_piece(
                ContextPieceRole::System,
                "system_prompt",
                "workbuddy/hy4std · openai-responses · KV 已冻结",
                3_500,
                "## Role\nYou are an expert coding assistant operating inside Winc.\n\n## Rules\n1. Prefer minimal, well-structured modules under 750 lines.\n2. Verify every change with clippy and unit tests.",
            )],
        },
        ContextBreakdownItem {
            name: "技能".into(),
            category: ContextCategory::Skills,
            tokens: 2_900,
            count: 1,
            tag: Some("skills".into()),
            pieces: vec![mk_piece(
                ContextPieceRole::Skill,
                "<available_skills>",
                "共 12 个可用技能",
                2_900,
                "<available_skills>\n- fast-context: semantic code retrieval\n- code-review: standards & spec review\n</available_skills>",
            )],
        },
        ContextBreakdownItem {
            name: "第 1 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 2_000,
            count: 1,
            tag: None,
            pieces: vec![mk_piece(ContextPieceRole::User, "第 1 轮提问", "", 2_000, "你好")],
        },
        ContextBreakdownItem {
            name: "collaboration".into(),
            category: ContextCategory::Tools,
            tokens: 1_300,
            count: 6,
            tag: Some("namespace".into()),
            pieces: vec![mk_piece(
                ContextPieceRole::ToolDef,
                "spawn_worker",
                "直连工具 · collaboration",
                1_300,
                "=== 工具描述 ===\n启动并行子代理处理独立任务。",
            )],
        },
        ContextBreakdownItem {
            name: "cua_repl".into(),
            category: ContextCategory::Tools,
            tokens: 1_100,
            count: 2,
            tag: Some("MCP".into()),
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "系统指令与规则".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 1_050,
            count: 1,
            tag: None,
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "工作区环境上下文".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 1_050,
            count: 1,
            tag: None,
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "运行期安全策略".into(),
            category: ContextCategory::SystemPrompt,
            tokens: 1_000,
            count: 1,
            tag: None,
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "fs_tools".into(),
            category: ContextCategory::Tools,
            tokens: 950,
            count: 6,
            tag: Some("namespace".into()),
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "shell_exec".into(),
            category: ContextCategory::Tools,
            tokens: 850,
            count: 4,
            tag: Some("namespace".into()),
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "git_ops".into(),
            category: ContextCategory::Tools,
            tokens: 800,
            count: 4,
            tag: Some("namespace".into()),
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "第 2 轮".into(),
            category: ContextCategory::Conversation,
            tokens: 700,
            count: 1,
            tag: None,
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "search_tools".into(),
            category: ContextCategory::Tools,
            tokens: 700,
            count: 3,
            tag: Some("namespace".into()),
            pieces: Vec::new(),
        },
        ContextBreakdownItem {
            name: "工具输出摘要".into(),
            category: ContextCategory::ToolResults,
            tokens: 499,
            count: 4,
            tag: Some("result".into()),
            pieces: vec![mk_piece(
                ContextPieceRole::ToolResult,
                "bash #1",
                "cargo test -p winc-app",
                499,
                "=== 调用标题 ===\ncargo test -p winc-app\n\n=== 返回输出 ===\ntest result: ok. 53 passed; 0 failed",
            )],
        },
        ContextBreakdownItem {
            name: "src/app/mod.rs".into(),
            category: ContextCategory::Files,
            tokens: 1,
            count: 1,
            tag: Some("read".into()),
            pieces: vec![mk_piece(
                ContextPieceRole::File,
                "src/app/mod.rs",
                "read_file src/app/mod.rs",
                1,
                "pub mod agent;\npub mod editor;\n",
            )],
        },
    ];
    ContextWindowSnapshot {
        backend_label: "Codex".into(),
        backend_id: "codex".into(),
        model_label: "workbuddy/hy4std".into(),
        session_title: "Greeting".into(),
        session_short_id: "1796417339271".into(),
        prompt_provenance: "内置内核快照 · openai-responses · direct · KV 已冻结".into(),
        counted: true,
        cache_known: true,
        used_tokens: 38_900,
        window_tokens: 960_000,
        cached_tokens: 38_700,
        fresh_tokens: 203,
        items,
        history_points: [
            8_200_u64, 11_500, 14_800, 19_400, 24_200, 28_600, 31_400, 33_900, 35_800, 37_200,
            38_100, 38_900,
        ]
        .into_iter()
        .map(|used_tokens| winc_agent::transcript::ContextHistoryPoint {
            window_tokens: 960_000,
            used_tokens,
        })
        .collect(),
        turn_count: 4,
        request_count: 24,
    }
}
