//! 【Winc Agent】【Magpie 口径上下文采样与等比校准引擎】
//! 专职负责将当前活跃 Agent 会话的系统提示词、工具暴露、技能块、记忆提醒、读取文件、
//! 内联图片、工具输出与各轮对话内容拆分为 Magpie 七大语义分类，并通过 `calibrate_items_to_counted`
//! 等比缩放至真实上报的 `context_used`，严格保证 `sum(items) == used_tokens`。

use std::collections::HashMap;

use winc_agent::acp::SystemPromptSnapshot;
use winc_agent::transcript::{EntryKind, short_id};

use super::App;
use super::context_window::{ContextBreakdownItem, ContextCategory, ContextWindowSnapshot};

/// 单张内联图片的默认估算 Token（对齐 Magpie `imageTokens = 1600`）。
const IMAGE_TOKENS: u64 = 1_600;

/// 对齐 Magpie `tokensOf(s)`：ASCII 按每 4 字符 1 token（向上取整），非 ASCII（CJK）按每字 1 token。
///
/// 参数:
/// - `text`: 待估算的文本内容
///
/// 返回:
/// - 估算 Token 数
pub(crate) fn estimate_magpie_tokens(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    let mut ascii = 0u64;
    let mut other = 0u64;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            other += 1;
        }
    }
    ascii.div_ceil(4).saturating_add(other)
}

/// 按 Magpie `Prompt::scale(counted)` 将所有估算明细等比校准到真实 `counted`，
/// 并将舍入尾差归入最大条目，严格保证 `sum(items) == counted`。
///
/// 参数:
/// - `items`: 待校准的明细列表（原地更新）
/// - `counted`: 真实模型/内核返回的已用上下文 Token 总数
pub(crate) fn calibrate_items_to_counted(items: &mut Vec<ContextBreakdownItem>, counted: u64) {
    if counted == 0 {
        return;
    }
    let est: u64 = items.iter().map(|i| i.tokens).sum();
    if est == 0 {
        items.push(ContextBreakdownItem {
            name: "agent 提示词".into(),
            category: ContextCategory::SystemPrompt,
            tokens: counted,
            count: 1,
            tag: None,
        });
        return;
    }
    let scale = counted as f64 / est as f64;
    let item_count = items.len() as u64;
    let mut sum = 0u64;
    for item in items.iter_mut() {
        let scaled = ((item.tokens as f64) * scale + 0.5).floor() as u64;
        item.tokens = if item.tokens > 0 && counted >= item_count {
            scaled.max(1)
        } else {
            scaled
        };
        sum = sum.saturating_add(item.tokens);
    }
    if sum != counted
        && let Some(biggest) = items.iter_mut().max_by_key(|i| i.tokens)
    {
        if counted > sum {
            biggest.tokens = biggest.tokens.saturating_add(counted - sum);
        } else {
            biggest.tokens = biggest.tokens.saturating_sub(sum - counted);
        }
    }
    items.retain(|i| i.tokens > 0);
}

/// 聚合当前活跃 Agent 标签页的完整上下文窗口快照（按 Magpie 七分类精确拆分并等比校准）。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - 校准后的 `ContextWindowSnapshot`
pub(crate) fn collect_context_window_snapshot(app: &mut App) -> ContextWindowSnapshot {
    let backend_id = app.active_agent_backend_id();
    let backend_label = winc_agent::backend_display_badge(&backend_id);
    let model_label = app
        .agent
        .last_system_prompt
        .as_ref()
        .filter(|s| !s.model_label.trim().is_empty())
        .map(|s| s.model_label.clone())
        .unwrap_or_else(|| app.current_agent_model_label());
    let session_title = app
        .agent
        .transcript
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("新对话")
        .to_owned();
    let session_short_id = app
        .agent
        .transcript
        .session_id
        .as_deref()
        .map(short_id)
        .unwrap_or_else(|| "pending".into());

    let mut items = Vec::new();

    // 1. 系统提示词、技能块、记忆/提醒与工具定义（零重复计算）
    if let Some(sys) = app.agent.last_system_prompt.as_ref() {
        append_system_prompt_items(sys, &mut items);
    } else {
        let cwd = app.agent_cwd();
        let skill_count = app.agent.completion.skills_for(&cwd).len();
        if skill_count > 0 {
            items.push(ContextBreakdownItem {
                name: "技能".into(),
                category: ContextCategory::Skills,
                tokens: (skill_count as u64 * 75).max(120),
                count: 1,
                tag: Some("skills".into()),
            });
        }
    }

    // 2. 附加文件与内联图片统计
    let mut files_by_path: HashMap<String, u64> = HashMap::new();
    let mut image_count = 0usize;
    for ctx in &app.agent.attached_contexts {
        let tok = estimate_magpie_tokens(&ctx.body);
        if tok > 0 {
            *files_by_path.entry(ctx.label.clone()).or_default() += tok;
        }
    }
    image_count += app.agent.attached_images.len();

    // 3. 遍历当前对话流，逐轮聚合「会话内容」，逐路径提取「文件」，按工具聚合「工具结果」
    let mut turn_idx = 0usize;
    let mut cur_turn_tokens = 0u64;
    let mut tool_results_by_name: HashMap<String, (u64, usize)> = HashMap::new();
    let mut seen_tools: HashMap<String, usize> = HashMap::new();

    for entry in &app.agent.transcript.entries {
        match &entry.kind {
            EntryKind::User { images } => {
                if cur_turn_tokens > 0 && turn_idx > 0 {
                    items.push(ContextBreakdownItem {
                        name: format!("第 {turn_idx} 轮"),
                        category: ContextCategory::Conversation,
                        tokens: cur_turn_tokens,
                        count: 1,
                        tag: None,
                    });
                }
                turn_idx += 1;
                cur_turn_tokens = estimate_magpie_tokens(&entry.text);
                image_count += images.len();
            }
            EntryKind::Assistant { .. } | EntryKind::Thought { .. } => {
                if turn_idx == 0 {
                    turn_idx = 1;
                }
                cur_turn_tokens =
                    cur_turn_tokens.saturating_add(estimate_magpie_tokens(&entry.text));
            }
            EntryKind::Tool {
                name,
                title,
                raw_input,
                output,
                diffs,
                images,
                kind,
                ..
            } => {
                *seen_tools.entry(name.clone()).or_default() += 1;
                if let Some(inp) = raw_input {
                    cur_turn_tokens =
                        cur_turn_tokens.saturating_add(estimate_magpie_tokens(&inp.to_string()));
                }
                image_count += images.len();
                let out_tok = estimate_magpie_tokens(output)
                    + diffs
                        .iter()
                        .map(|d| {
                            estimate_magpie_tokens(&d.old_text)
                                + estimate_magpie_tokens(&d.new_text)
                        })
                        .sum::<u64>();
                if out_tok > 0 {
                    if matches!(kind.as_str(), "read") {
                        let fpath = extract_read_path(raw_input.as_ref(), title)
                            .unwrap_or_else(|| name.clone());
                        *files_by_path.entry(fpath).or_default() += out_tok;
                    } else {
                        let e = tool_results_by_name.entry(name.clone()).or_default();
                        e.0 = e.0.saturating_add(out_tok);
                        e.1 += 1;
                    }
                }
            }
            EntryKind::Plan { .. } | EntryKind::Notice { .. } => {}
        }
    }
    if cur_turn_tokens > 0 && turn_idx > 0 {
        items.push(ContextBreakdownItem {
            name: format!("第 {turn_idx} 轮"),
            category: ContextCategory::Conversation,
            tokens: cur_turn_tokens,
            count: 1,
            tag: None,
        });
    }
    for (path, tok) in files_by_path {
        items.push(ContextBreakdownItem {
            name: path,
            category: ContextCategory::Files,
            tokens: tok,
            count: 1,
            tag: Some("read".into()),
        });
    }
    if image_count > 0 {
        items.push(ContextBreakdownItem {
            name: "图片".into(),
            category: ContextCategory::Files,
            tokens: image_count as u64 * IMAGE_TOKENS,
            count: image_count,
            tag: Some("image".into()),
        });
    }
    for (name, (tok, cnt)) in tool_results_by_name {
        items.push(ContextBreakdownItem {
            name,
            category: ContextCategory::ToolResults,
            tokens: tok,
            count: cnt,
            tag: Some("result".into()),
        });
    }
    if app.agent.last_system_prompt.is_none() && !seen_tools.is_empty() {
        let total_tools = seen_tools.len();
        items.push(ContextBreakdownItem {
            name: "已调用工具".into(),
            category: ContextCategory::Tools,
            tokens: (total_tools as u64 * 160).max(200),
            count: total_tools,
            tag: Some("namespace".into()),
        });
    }

    // 4. 按 Magpie `calibrate()` 等比缩放全部细项至真实上报 `context_used`（保证合计严丝合缝）
    let reported_used = app.agent.transcript.context_used;
    let window_tokens = if app.agent.transcript.context_window > 0 {
        app.agent.transcript.context_window
    } else {
        200_000
    };
    let (used_tokens, counted) = if reported_used > 0 {
        calibrate_items_to_counted(&mut items, reported_used);
        (reported_used, true)
    } else {
        let est: u64 = items.iter().map(|i| i.tokens).sum();
        (est, false)
    };
    items.sort_by_key(|i| std::cmp::Reverse(i.tokens));

    // 5. 提取提示词缓存命中率（若 TurnUsage 为多步累计值则保持真实命中率并归一化到当前上下文容量）
    let (cached_tokens, fresh_tokens, cache_known) =
        if let Some(u) = app.agent.last_turn_usage.as_ref()
            && (u.cached_read_tokens > 0 || u.input_tokens > 0)
        {
            let (c, f) =
                normalize_cache_for_window(u.cached_read_tokens, u.input_tokens, used_tokens);
            (c, f, true)
        } else if app.agent.transcript.total_cached_read > 0 {
            let (c, f) = normalize_cache_for_window(
                app.agent.transcript.total_cached_read,
                app.agent.transcript.total_input,
                used_tokens,
            );
            (c, f, true)
        } else {
            (0, used_tokens, false)
        };

    let mut history_points = app.agent.context_history.clone();
    if history_points.is_empty() && used_tokens > 0 {
        history_points.push(used_tokens);
    }
    let request_count = (app.agent.context_requests as usize).max(history_points.len());

    ContextWindowSnapshot {
        backend_label,
        backend_id,
        model_label,
        session_title,
        session_short_id,
        counted,
        cache_known,
        used_tokens,
        window_tokens,
        cached_tokens,
        fresh_tokens,
        items,
        history_points,
        turn_count: turn_idx,
        request_count,
    }
}

/// 当单回合多工具调用累计的 `cached + fresh` 远超当前窗口单次请求占用时，
/// 保持精确缓存命中率并将展示数值按当前 `used_tokens` 归一化，避免缓存数大于上下文总量。
fn normalize_cache_for_window(raw_cached: u64, raw_fresh: u64, used_tokens: u64) -> (u64, u64) {
    let raw_total = raw_cached.saturating_add(raw_fresh);
    if raw_total == 0 {
        return (0, 0);
    }
    if used_tokens > 0 && raw_total > used_tokens.saturating_mul(115) / 100 {
        let rate = (raw_cached as f64 / raw_total as f64).clamp(0.0, 1.0);
        let c = ((used_tokens as f64) * rate).round() as u64;
        let c = c.min(used_tokens);
        (c, used_tokens.saturating_sub(c))
    } else {
        (raw_cached, raw_fresh)
    }
}

/// 从只读工具的入参或标题中提取被读取文件的路径（供「文件」分类逐文件精确列出）。
fn extract_read_path(raw_input: Option<&serde_json::Value>, title: &str) -> Option<String> {
    if let Some(v) = raw_input {
        for key in ["path", "Path", "file_path", "filePath", "AbsolutePath", "target"] {
            if let Some(s) = v.get(key).and_then(|x| x.as_str()).map(str::trim)
                && !s.is_empty()
            {
                return Some(s.to_owned());
            }
        }
    }
    title
        .split_whitespace()
        .skip(1)
        .find(|s| s.contains('/') || s.contains('.'))
        .map(ToOwned::to_owned)
}

/// 将内置内核上报的 `SystemPromptSnapshot` 按 Magpie 口径拆分为系统提示词、工具、技能与记忆，零重复计数。
fn append_system_prompt_items(
    sys: &SystemPromptSnapshot,
    items: &mut Vec<ContextBreakdownItem>,
) {
    // 1. 从 `system_prompt` 正文中切分 `<available_skills>` 至「技能」，其余归入「系统提示词」
    let mut rest = sys.system_prompt.as_str();
    let mut skills_tok = 0u64;
    if let Some(start) = rest.find("<available_skills>")
        && let Some(end_rel) = rest[start..].find("</available_skills>")
    {
        let end = start + end_rel + "</available_skills>".len();
        skills_tok = estimate_magpie_tokens(&rest[start..end]);
        let before = estimate_magpie_tokens(&rest[..start]);
        let after = estimate_magpie_tokens(&rest[end..]);
        let sys_rem = before.saturating_add(after);
        if sys_rem > 0 {
            items.push(ContextBreakdownItem {
                name: "agent 提示词".into(),
                category: ContextCategory::SystemPrompt,
                tokens: sys_rem,
                count: 1,
                tag: None,
            });
        }
        rest = "";
    }
    if !rest.is_empty() {
        let tok = estimate_magpie_tokens(rest).max(sys.system_prompt_tokens);
        if tok > 0 {
            items.push(ContextBreakdownItem {
                name: "agent 提示词".into(),
                category: ContextCategory::SystemPrompt,
                tokens: tok,
                count: 1,
                tag: None,
            });
        }
    } else if items.is_empty() && sys.system_prompt_tokens > 0 {
        items.push(ContextBreakdownItem {
            name: "agent 提示词".into(),
            category: ContextCategory::SystemPrompt,
            tokens: sys.system_prompt_tokens,
            count: 1,
            tag: None,
        });
    }
    if skills_tok > 0 {
        items.push(ContextBreakdownItem {
            name: "技能".into(),
            category: ContextCategory::Skills,
            tokens: skills_tok,
            count: 1,
            tag: Some("skills".into()),
        });
    }

    // 2. 运行期上下文增量（`<runtime-context>` / `<goal-context>`）归入「记忆」提醒
    let runtime_tok: u64 = sys
        .runtime_contexts
        .iter()
        .map(|s| estimate_magpie_tokens(s))
        .sum();
    if runtime_tok > 0 {
        items.push(ContextBreakdownItem {
            name: "系统提醒".into(),
            category: ContextCategory::Memory,
            tokens: runtime_tok,
            count: sys.runtime_contexts.len(),
            tag: Some("reminder".into()),
        });
    }

    // 3. 顶层直连工具与已解锁延迟工具按 MCP 服务名 / namespace 分组聚合
    let mut tool_groups: HashMap<(String, &'static str), (u64, usize)> = HashMap::new();
    for tool in sys
        .direct_tools
        .iter()
        .chain(sys.deferred_tools.iter().filter(|t| t.unlocked))
    {
        let (group_name, tag) = if let Some(rest) = tool.name.strip_prefix("mcp__")
            && let Some((server, _)) = rest.split_once("__")
        {
            (server.to_owned(), "MCP")
        } else if !tool.namespace.trim().is_empty() {
            let tag = if tool.namespace.contains("mcp") {
                "MCP"
            } else {
                "namespace"
            };
            (tool.namespace.clone(), tag)
        } else {
            (tool.name.clone(), "namespace")
        };
        let entry = tool_groups.entry((group_name, tag)).or_default();
        entry.0 = entry.0.saturating_add(tool.estimated_tokens.max(1));
        entry.1 += 1;
    }
    for ((name, tag), (tok, cnt)) in tool_groups {
        items.push(ContextBreakdownItem {
            name,
            category: ContextCategory::Tools,
            tokens: tok,
            count: cnt,
            tag: Some(tag.to_owned()),
        });
    }
}
