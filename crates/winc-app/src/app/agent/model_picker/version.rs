//! 【Winc Agent】【模型版本排序与容量短标解析】参考 Magpie `modelorder.js` 实现：
//! - 模型名版本号、日期快照、预览标签解析（跳过参数规模如 `70b` / `32k`）；
//! - 智能新旧比较（高版本优先、正式版优先于预览版、别名优先于日期快照）；
//! - 未知原厂「其他」分组的忽略大小写自然数值排序（`model-9` 先于 `model-10`）；
//! - 上下文容量短标提取（如 `1M`、`960K`、`200K`）。

use std::cmp::Ordering;
use std::collections::HashMap;

use super::ModelEntry;

/// 从模型名解析出的版本结构（对应 Magpie `versionOf`）。
#[derive(Debug, Clone, Default)]
struct ParsedVersion {
    nums: Vec<u32>,
    snapshot: String,
    preview: bool,
}

/// 【模型分类】【提取上下文容量短标】从模型说明中提取并格式化大写紧凑容量（如 `1M`、`960K`、`200K`）。
///
/// 参数:
/// - `detail`: 模型附加说明文本（如 `"workbuddy [openai-chat] · 1m ctx · 思考"` 或 `"128k"`）
///
/// 返回:
/// - 格式化后的大写紧凑容量文本；未包含容量信息时返回空串
pub(crate) fn extract_context_short(detail: &str) -> String {
    let trimmed = detail.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // 1. 优先识别显式携带 `ctx` / `context` 的片段（兼容 `300k/1m ctx` 取前段生效上限）
    for part in trimmed.split(['·', '|', ',', ';']) {
        let seg = part.trim();
        let low = seg.to_ascii_lowercase();
        if low.contains("ctx") || low.contains("context") {
            for word in seg.split_whitespace() {
                let candidate = word.split('/').next().unwrap_or(word);
                if let Some(fmt) = format_size_token(candidate) {
                    return fmt;
                }
            }
        }
    }

    // 2. 兜底匹配纯容量短串（如 `"128k"`、`"1m"`、`"960K"`）
    for word in trimmed.split_whitespace() {
        let clean = word.trim_matches(['(', ')', '[', ']', ',', '·']);
        let candidate = clean.split('/').next().unwrap_or(clean);
        if let Some(fmt) = format_size_token(candidate) {
            return fmt;
        }
    }

    String::new()
}

/// 【模型排序】【通用下标智能排序】供模型选择器与供应商编辑器共用的组内版本排序逻辑：
/// 已知原厂组按版本新旧降序；「其他」组按忽略大小写自然数值升序。
///
/// 参数:
/// - `indices`: 待就地排序的下标切片
/// - `is_other`: 是否为未知原厂「其他」分组
/// - `label_and_id`: 为下标返回 `(展示名, 原始模型 ID)` 的闭包
pub(crate) fn sort_indices_by_version<'a, F>(
    indices: &mut [usize],
    is_other: bool,
    label_and_id: F,
) where
    F: Fn(usize) -> (&'a str, &'a str),
{
    if is_other {
        indices.sort_by(|&a, &b| {
            cmp_natural_ci(label_and_id(a).0, label_and_id(b).0).then_with(|| a.cmp(&b))
        });
        return;
    }
    let versions: HashMap<usize, ParsedVersion> = indices
        .iter()
        .map(|&i| {
            let (label, raw) = label_and_id(i);
            let label_v = parse_version(label);
            let v = if !label_v.nums.is_empty() {
                label_v
            } else {
                parse_version(raw)
            };
            (i, v)
        })
        .collect();
    indices.sort_by(|&a, &b| cmp_newer(&versions[&a], &versions[&b]).then_with(|| a.cmp(&b)));
}

/// 【模型排序】【组内智能排序】已知原厂/供应商组按版本新旧降序；「其他」组按自然数值升序。
///
/// 参数:
/// - `indices`: 待就地排序的 `items` 下标切片
/// - `items`: 全量模型列表
/// - `is_other`: 是否为未知原厂「其他」分组
pub(super) fn sort_group_by_version(indices: &mut [usize], items: &[ModelEntry], is_other: bool) {
    sort_indices_by_version(indices, is_other, |i| {
        (items[i].display_label(), items[i].model_name.as_str())
    });
}

/// 从模型名提取版本数字序列、日期快照与预览标记（对齐 Magpie `versionOf`）。
fn parse_version(name: &str) -> ParsedVersion {
    let lower = name.trim().to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(['-', '_', '/', ':', '@', '[', ']', ' ', '\t'])
        .filter(|s| !s.is_empty())
        .collect();

    let mut is_snap = vec![false; tokens.len()];
    for (i, &tok) in tokens.iter().enumerate() {
        if tok.chars().all(|c| c.is_ascii_digit())
            && (tok.len() >= 4 || (tok.len() >= 2 && tok.starts_with('0')))
        {
            is_snap[i] = true;
        }
    }
    // 识别形如 `05-20` 或 `12-2024` 的月/日配对快照
    for (i, &tok) in tokens.iter().enumerate() {
        if !is_snap[i]
            && tok.len() == 2
            && tok.chars().all(|c| c.is_ascii_digit())
            && ((i > 0 && is_snap[i - 1])
                || tokens.get(i + 1).is_some_and(|next| is_four_digit_year(next)))
        {
            is_snap[i] = true;
        }
    }

    let mut parsed = ParsedVersion::default();
    for (i, &tok) in tokens.iter().enumerate() {
        if tok == "latest" {
            continue;
        }
        if is_snap[i] {
            if !parsed.snapshot.is_empty() {
                parsed.snapshot.push('-');
            }
            parsed.snapshot.push_str(tok);
            continue;
        }
        if matches!(tok, "preview" | "exp" | "experimental" | "beta" | "alpha") {
            parsed.preview = true;
            continue;
        }
        if is_size_token(tok) {
            continue;
        }
        if is_dotted_number(tok) {
            push_dotted_nums(&mut parsed.nums, tok);
        } else if let Some(num_part) = extract_trailing_version(tok) {
            push_dotted_nums(&mut parsed.nums, num_part);
        } else if let Some(num_part) = extract_leading_version(tok) {
            push_dotted_nums(&mut parsed.nums, num_part);
        }
    }
    parsed
}

/// 比较两个已解析版本：高版本号优先、正式版优先于预览版、别名优先于日期快照、新快照优先。
fn cmp_newer(a: &ParsedVersion, b: &ParsedVersion) -> Ordering {
    for (na, nb) in a.nums.iter().zip(b.nums.iter()) {
        if na != nb {
            return nb.cmp(na);
        }
    }
    if a.nums.len() != b.nums.len() {
        return b.nums.len().cmp(&a.nums.len());
    }
    if a.preview != b.preview {
        return if a.preview {
            Ordering::Greater
        } else {
            Ordering::Less
        };
    }
    let a_has_snap = !a.snapshot.is_empty();
    let b_has_snap = !b.snapshot.is_empty();
    if a_has_snap != b_has_snap {
        return if a_has_snap {
            Ordering::Greater
        } else {
            Ordering::Less
        };
    }
    b.snapshot.cmp(&a.snapshot)
}

/// 忽略大小写的自然数值排序（确保 `model-9` 排在 `model-10` 之前）。
fn cmp_natural_ci(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ac), Some(&bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let an = take_u64(&mut ai);
                let bn = take_u64(&mut bi);
                if an != bn {
                    return an.cmp(&bn);
                }
            }
            (Some(&ac), Some(&bc)) => {
                let ord = ac.to_ascii_lowercase().cmp(&bc.to_ascii_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

fn take_u64(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u64 {
    let mut val = 0u64;
    while let Some(&c) = chars.peek() {
        if let Some(d) = c.to_digit(10) {
            val = val.saturating_mul(10).saturating_add(u64::from(d));
            chars.next();
        } else {
            break;
        }
    }
    val
}

fn is_four_digit_year(tok: &str) -> bool {
    tok.len() == 4
        && (tok.starts_with("19") || tok.starts_with("20"))
        && tok.chars().all(|c| c.is_ascii_digit())
}

fn is_dotted_number(tok: &str) -> bool {
    !tok.is_empty()
        && tok
            .split('.')
            .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()))
}

fn push_dotted_nums(out: &mut Vec<u32>, tok: &str) {
    for seg in tok.split('.') {
        if let Ok(n) = seg.parse::<u32>() {
            out.push(n);
        }
    }
}

/// 识别模型参数规模或上下文令牌（如 `70b`、`a22b`、`32k`、`8x7b`），不视为版本号。
fn is_size_token(tok: &str) -> bool {
    let Some(last) = tok.chars().last() else {
        return false;
    };
    if !matches!(last, 'b' | 'm' | 'k' | 't' | 'e') {
        return false;
    }
    let body = &tok[..tok.len() - 1];
    if body.is_empty() {
        return false;
    }
    let body = body
        .strip_prefix(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(body);
    if body.is_empty() {
        return false;
    }
    if let Some((left, right)) = body.split_once('x') {
        !left.is_empty()
            && !right.is_empty()
            && left.chars().all(|c| c.is_ascii_digit())
            && is_decimal(right)
    } else {
        is_decimal(body)
    }
}

fn is_decimal(s: &str) -> bool {
    let mut parts = s.split('.');
    let first = parts.next().unwrap_or("");
    let second = parts.next();
    if parts.next().is_some() || first.is_empty() || !first.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    second.is_none_or(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// 提取 `v4.1` / `gpt5` / `r1` 尾部版本号。
fn extract_trailing_version(tok: &str) -> Option<&str> {
    let first_digit = tok.find(|c: char| c.is_ascii_digit())?;
    if first_digit == 0 {
        return None;
    }
    let prefix = &tok[..first_digit];
    let suffix = &tok[first_digit..];
    if prefix.chars().all(|c| c.is_ascii_alphabetic() || c == '.') && is_dotted_number(suffix) {
        Some(suffix)
    } else {
        None
    }
}

/// 提取 `4o` / `3.5turbo` 首部版本号。
fn extract_leading_version(tok: &str) -> Option<&str> {
    let first_alpha = tok.find(|c: char| c.is_ascii_alphabetic())?;
    if first_alpha == 0 {
        return None;
    }
    let prefix = &tok[..first_alpha];
    let suffix = &tok[first_alpha..];
    if is_dotted_number(prefix) && suffix.chars().all(|c| c.is_ascii_alphabetic()) {
        Some(prefix)
    } else {
        None
    }
}

/// 将诸如 `1m`、`960k`、`128K`、`1.5m` 格式化为大写短标（`1M`、`960K`、`128K`、`1.5M`）。
fn format_size_token(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() < 2 {
        return None;
    }
    let last = s.chars().last()?;
    let unit = match last {
        'k' | 'K' => 'K',
        'm' | 'M' => 'M',
        _ => return None,
    };
    let num = &s[..s.len() - 1];
    if !is_decimal(num) {
        return None;
    }
    let val: f64 = num.parse().ok()?;
    if val <= 0.0 || (unit == 'K' && val < 4.0) || (unit == 'M' && val > 100.0) {
        return None;
    }
    Some(format!("{num}{unit}"))
}
