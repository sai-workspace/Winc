//! 【Winc Agent】【时间线条目与聚合渲染】参考 Synara 对话流视觉语言：
//! - 右对齐且贴合内容宽度的柔和圆角用户气泡（不再整行铺满）；
//! - 静谧尾部箭头思考折叠行（`已思考 1.2s ›`）；
//! - 连续只读探索组聚合、分组文件改动卡片与等比缩放的内联图像解码缓存。

use std::sync::Arc;

use cpui_render::{Frame, Rect};
use winc_agent::transcript::{Entry, EntryKind};
use winc_preview::image::{decode_bytes, load_full};

use super::entry_rows::{
    draw_notice_entry, draw_thought_entry, draw_user_entry, measure_thought_entry,
    measure_user_entry, user_image_cache_key,
};
use super::markdown::{draw_assistant_entry, wrap_text_lines};
use super::tool_cards::{
    ToolViewArgs, draw_read_group, draw_tool, is_explore_or_read_tool, measure_read_group_height,
    measure_tool_height, turn_changes,
};
use super::turn_work::{TURN_WORK_ROW_H, draw_turn_work_toggle, inspect_turn_work};
use crate::app::App;
use crate::app::agent::AgentDecodedImage;

/// 时间线可渲染单元：单条记录、增量计划更新、连续只读探索组或回合末改动文件汇总卡。
pub(super) enum RenderUnit<'a> {
    Single(&'a Entry),
    PlanUpdate {
        entry: &'a Entry,
        prev_items: Option<&'a [winc_agent::acp::PlanItem]>,
    },
    ReadGroup {
        group_id: u64,
        entries: Vec<&'a Entry>,
    },
    TurnChangedFiles {
        turn_id: u64,
        diffs: Vec<winc_agent::acp::ToolDiff>,
    },
    TurnWorkToggle {
        turn_id: u64,
        label: String,
        expanded: bool,
        /// 展开后紧随其后隶属于本段工作过程的渲染单元数量（用于吸顶覆盖整段工作区间）
        child_units: usize,
    },
}

/// 将原始对话流按回合整理：
/// 1. 连续只读探索/读取工具合并为单行可展开探索组（不被空占位思考/空白回答打断）；
/// 2. 串联相邻计划快照以提炼单条更新项；
/// 3. 已完成最终答复的回合将最后一次正文前的所有工作过程折叠进 `worked Xs` 交互条，支持点击展开；
/// 4. 收集每轮工具改动并在该轮最后一条回答正文末尾挂载「改动文件列表」。
pub(super) fn group_entries<'a>(
    entries: &'a [Entry],
    transcript: &winc_agent::Transcript,
    fold_state: &crate::app::agent::fold_state::TimelineFoldState,
) -> Vec<RenderUnit<'a>> {
    let mut units = Vec::new();
    let mut prev_plan: Option<&[winc_agent::acp::PlanItem]> = None;

    let mut turn_start = 0usize;
    while turn_start < entries.len() {
        let mut turn_end = turn_start + 1;
        while turn_end < entries.len() && !entries[turn_end].kind.is_turn_start() {
            turn_end += 1;
        }
        let slice = &entries[turn_start..turn_end];
        let has_next_turn = turn_end < entries.len();
        let next_is_steer = turn_end < entries.len()
            && matches!(
                entries[turn_end].kind,
                EntryKind::User { steer: true, .. }
            );
        let (turn_diffs, anchor_rel_idx) =
            collect_turn_changed_files(slice, has_next_turn, transcript);

        if let Some(plan) = inspect_turn_work(slice, has_next_turn, next_is_steer, transcript) {
            let mut cursor = 0usize;
            for fold in [plan.leading, plan.trailing].into_iter().flatten() {
                if fold.start_idx > cursor {
                    let sub_anchor = anchor_rel_idx.and_then(|a| {
                        (a >= cursor && a < fold.start_idx).then_some(a - cursor)
                    });
                    emit_slice_units(
                        &mut units,
                        &slice[cursor..fold.start_idx],
                        &mut prev_plan,
                        sub_anchor,
                        &turn_diffs,
                    );
                }
                let expanded = fold_state.is_turn_work_expanded(fold.turn_id);
                let toggle_idx = units.len();
                units.push(RenderUnit::TurnWorkToggle {
                    turn_id: fold.turn_id,
                    label: fold.label,
                    expanded,
                    child_units: 0,
                });
                let folded_slice = &slice[fold.start_idx..fold.end_idx];
                if expanded {
                    let before = units.len();
                    emit_slice_units(&mut units, folded_slice, &mut prev_plan, None, &[]);
                    let emitted = units.len().saturating_sub(before);
                    if let RenderUnit::TurnWorkToggle { child_units, .. } = &mut units[toggle_idx] {
                        *child_units = emitted;
                    }
                } else if let Some(last_plan) = folded_slice.iter().rev().find_map(|e| match &e.kind {
                    EntryKind::Plan { items, .. } => Some(items.as_slice()),
                    _ => None,
                }) {
                    prev_plan = Some(last_plan);
                }
                cursor = fold.end_idx;
            }
            if cursor < slice.len() {
                let sub_anchor = anchor_rel_idx.and_then(|a| (a >= cursor).then_some(a - cursor));
                emit_slice_units(
                    &mut units,
                    &slice[cursor..],
                    &mut prev_plan,
                    sub_anchor,
                    &turn_diffs,
                );
            }
        } else {
            emit_slice_units(&mut units, slice, &mut prev_plan, anchor_rel_idx, &turn_diffs);
        }
        turn_start = turn_end;
    }
    units
}

/// 将一段条目切片按只读探索聚合与增量计划规则转换为渲染单元并追加到 `units`。
fn emit_slice_units<'a>(
    units: &mut Vec<RenderUnit<'a>>,
    slice: &'a [Entry],
    prev_plan: &mut Option<&'a [winc_agent::acp::PlanItem]>,
    anchor_rel_idx: Option<usize>,
    turn_diffs: &[winc_agent::acp::ToolDiff],
) {
    let mut i = 0usize;
    while i < slice.len() {
        if is_read_group_candidate(&slice[i]) {
            let mut grouped = vec![&slice[i]];
            let mut j = i + 1;
            while j < slice.len() {
                if is_read_group_candidate(&slice[j]) {
                    grouped.push(&slice[j]);
                    j += 1;
                } else if is_ignorable_read_gap(&slice[j]) {
                    let mut k = j + 1;
                    while k < slice.len() && is_ignorable_read_gap(&slice[k]) {
                        k += 1;
                    }
                    if k < slice.len() && is_read_group_candidate(&slice[k]) {
                        j = k;
                    } else {
                        break;
                    }
                } else {
                    break;
                }
            }
            if grouped.len() >= 2 {
                units.push(RenderUnit::ReadGroup {
                    group_id: grouped[0].id,
                    entries: grouped,
                });
            } else {
                units.push(RenderUnit::Single(&slice[i]));
            }
            i = j;
            continue;
        }

        if let EntryKind::Plan { items, .. } = &slice[i].kind {
            units.push(RenderUnit::PlanUpdate {
                entry: &slice[i],
                prev_items: *prev_plan,
            });
            *prev_plan = Some(items.as_slice());
        } else {
            units.push(RenderUnit::Single(&slice[i]));
        }

        if anchor_rel_idx == Some(i) && !turn_diffs.is_empty() {
            units.push(RenderUnit::TurnChangedFiles {
                turn_id: slice[i].id,
                diffs: turn_diffs.to_vec(),
            });
        }
        i += 1;
    }
}

/// 收集单个已完成回合内全部编辑工具产出的去重差异，仅在回合最终答复完成后
/// 挂载至最后一条最终助手正文末尾，绝不在中途叙述或进行中回合里提前出现。
fn collect_turn_changed_files(
    turn_entries: &[Entry],
    has_next_turn: bool,
    transcript: &winc_agent::Transcript,
) -> (Vec<winc_agent::acp::ToolDiff>, Option<usize>) {
    let mut diffs: Vec<winc_agent::acp::ToolDiff> = Vec::new();
    let mut path_index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut last_tool_idx: Option<usize> = None;
    let mut last_asst_idx: Option<usize> = None;
    let mut has_done_line = false;

    for (idx, entry) in turn_entries.iter().enumerate() {
        match &entry.kind {
            EntryKind::Tool {
                diffs: tool_diffs, ..
            } => {
                last_tool_idx = Some(idx);
                for d in tool_diffs {
                    if let Some(&pos) = path_index.get(&d.path) {
                        diffs[pos].new_text = d.new_text.clone();
                    } else {
                        let pos = diffs.len();
                        path_index.insert(d.path.clone(), pos);
                        diffs.push(d.clone());
                    }
                }
            }
            EntryKind::Assistant { done_line } => {
                if done_line.is_some() {
                    has_done_line = true;
                }
                if !entry.text.trim().is_empty() || done_line.is_some() {
                    last_asst_idx = Some(idx);
                }
            }
            _ => {}
        }
    }
    if diffs.is_empty() {
        return (diffs, None);
    }
    let Some(final_idx) = last_asst_idx else {
        return (diffs, None);
    };
    let final_id = turn_entries[final_idx].id;
    let turn_finished =
        has_done_line || has_next_turn || transcript.completed_turns.contains(&final_id);
    // 仅当回合已完成且最终助手正文位于所有工具调用之后时，才在最终正文末尾挂靠改动汇总卡
    let anchor = if turn_finished && last_tool_idx.is_none_or(|ti| final_idx > ti) {
        Some(final_idx)
    } else {
        None
    };
    (diffs, anchor)
}

/// 判断条目是否为夹在连续读取工具之间的空白占位（空思考或未闭合的纯空白助手片段）。
fn is_ignorable_read_gap(entry: &Entry) -> bool {
    match &entry.kind {
        EntryKind::Thought { elapsed: None, .. } => entry.text.trim().is_empty(),
        EntryKind::Assistant { done_line: None } => entry.text.trim().is_empty(),
        _ => false,
    }
}

fn is_read_group_candidate(entry: &Entry) -> bool {
    let EntryKind::Tool {
        name,
        kind,
        diffs,
        images,
        ..
    } = &entry.kind
    else {
        return false;
    };
    if !diffs.is_empty() || !images.is_empty() {
        return false;
    }
    is_explore_or_read_tool(name, kind)
}

/// 回退解析相对路径时最多额外纳入的已登记工作区根目录数（1 个编辑器根目录 + 最多 3 个侧栏工作区）。
const MAX_EXTRA_WORKSPACE_ROOTS: usize = 4;

/// 零堆分配计算当前活跃工作区与最多 4 个额外工作区的组合指纹（每帧仅需调用一次）。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - 供 `AgentMarkdownCache::is_fresh` 快速比对的 64 位根目录指纹
pub(super) fn agent_markdown_roots_hash(app: &App) -> u64 {
    let cwd = app.agent_cwd_cow();
    let cwd_ref = cwd.as_ref();
    let mut extras = [std::path::Path::new(""); MAX_EXTRA_WORKSPACE_ROOTS];
    let mut count = 0usize;
    if let Some(root) = app.editor.root()
        && root != cwd_ref
    {
        extras[count] = root;
        count += 1;
    }
    for ws in &app.agent.workspaces {
        if count >= MAX_EXTRA_WORKSPACE_ROOTS {
            break;
        }
        let p = ws.as_path();
        if p != cwd_ref && !extras[..count].contains(&p) {
            extras[count] = p;
            count += 1;
        }
    }
    crate::app::agent::typeset_cache::hash_path_roots(cwd_ref, extras[..count].iter().copied())
}

/// 预先确保助手正文 Markdown 排版与等比缩放后的内联工具图片像素缓存就绪。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `unit`: 待预热的渲染单元
/// - `content_w`: 居中阅读列宽度
/// - `roots_hash`: 本帧预计算的当前工作区与额外工作区组合指纹
pub(super) fn prepare_unit_assets(
    app: &mut App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    content_w: f32,
    roots_hash: u64,
) {
    let scale = frame.scale().max(1.0);
    match unit {
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::Assistant { .. } => {
                // 1. 缓存命中快路径：零文本克隆、零路径向量分配、零磁盘探测
                if entry.text.trim().is_empty()
                    || app.agent.markdown_cache.is_fresh(
                        entry.id,
                        entry.text.len(),
                        content_w,
                        app.fonts.ui,
                        app.palette.dark,
                        roots_hash,
                    )
                {
                    return;
                }
                // 2. 仅在缓存未命中时准备文本与有序去重的额外工作区回退根列表（与指纹计算顺序严格一致）
                let p = Arc::clone(&app.palette);
                let text = entry.text.clone();
                let cwd = app.agent_cwd_cow().into_owned();
                let mut extra_roots: Vec<std::path::PathBuf> =
                    Vec::with_capacity(MAX_EXTRA_WORKSPACE_ROOTS);
                if let Some(root) = app.editor.root()
                    && root != cwd.as_path()
                {
                    extra_roots.push(root.to_path_buf());
                }
                for ws in &app.agent.workspaces {
                    if extra_roots.len() >= MAX_EXTRA_WORKSPACE_ROOTS {
                        break;
                    }
                    if ws.as_path() != cwd.as_path() && !extra_roots.iter().any(|r| r == ws) {
                        extra_roots.push(ws.clone());
                    }
                }
                let cache = &mut app.agent.markdown_cache;
                let base = app.fonts.ui;
                cache.get_or_layout(
                    entry.id,
                    &text,
                    &cwd,
                    &extra_roots,
                    content_w,
                    base,
                    frame,
                    p.text,
                    p.text_muted,
                    p.accent,
                    p.editor_bg,
                    p.dark,
                    &|kind| p.token(kind),
                );
            }
            EntryKind::User { images, .. } => {
                let single = images.len() == 1;
                let (box_w, box_h) = if single {
                    (188.0_f32.min((content_w * 0.72).max(80.0)), 132.0_f32)
                } else {
                    (70.0_f32, 70.0_f32)
                };
                for (i, img) in images.iter().enumerate() {
                    let key = user_image_cache_key(entry.id, i, img);
                    if app.agent.image_cache.contains_key(&key)
                        || app.agent.image_decode_failed.contains(&key)
                    {
                        continue;
                    }
                    let decoded = img
                        .base64_data
                        .as_deref()
                        .and_then(winc_agent::decode_base64)
                        .and_then(|raw| decode_bytes(&raw).ok())
                        .or_else(|| {
                            img.path
                                .as_deref()
                                .map(std::path::Path::new)
                                .and_then(|p| load_full(p).ok())
                        });
                    if let Some(px) = decoded {
                        let max_w = box_w * scale;
                        let max_h = box_h * scale;
                        let factor = (max_w / px.width.max(1) as f32)
                            .min(max_h / px.height.max(1) as f32)
                            .min(1.0);
                        let target_w = ((px.width as f32 * factor).round().max(1.0)) as u32;
                        let target_h = ((px.height as f32 * factor).round().max(1.0)) as u32;
                        let scaled = if target_w != px.width || target_h != px.height {
                            px.bilinear_region((target_w, target_h), [0, 0, target_w, target_h])
                        } else {
                            px
                        };
                        let w_l = (scaled.width as f32 / scale).round().max(1.0) as u32;
                        let h_l = (scaled.height as f32 / scale).round().max(1.0) as u32;
                        if app.agent.image_cache.len() >= 64 {
                            app.agent.image_cache.clear();
                        }
                        app.agent.image_cache.insert(
                            key,
                            AgentDecodedImage {
                                width: w_l,
                                height: h_l,
                                pixels: scaled,
                            },
                        );
                    } else {
                        if app.agent.image_decode_failed.len() >= 256 {
                            app.agent.image_decode_failed.clear();
                        }
                        app.agent.image_decode_failed.insert(key);
                    }
                }
            }
            EntryKind::Tool { images, .. } => {
                for (i, img) in images.iter().enumerate() {
                    let key = img
                        .path
                        .clone()
                        .unwrap_or_else(|| format!("entry:{}:img:{i}", entry.id));
                    if app.agent.image_cache.contains_key(&key)
                        || app.agent.image_decode_failed.contains(&key)
                    {
                        continue;
                    }
                    let decoded = img
                        .base64_data
                        .as_deref()
                        .and_then(winc_agent::decode_base64)
                        .and_then(|raw| decode_bytes(&raw).ok())
                        .or_else(|| {
                            img.path
                                .as_deref()
                                .map(std::path::Path::new)
                                .and_then(|p| load_full(p).ok())
                        });
                    if let Some(px) = decoded {
                        // 1. 按最大宽高盒统一等比缩放，避免超长移动端竖图被纵向压扁变形
                        let max_w = (content_w - 28.0).clamp(120.0, 420.0) * scale;
                        let max_h = 240.0 * scale;
                        let factor = (max_w / px.width.max(1) as f32)
                            .min(max_h / px.height.max(1) as f32)
                            .min(1.0);
                        let target_w = ((px.width as f32 * factor).round().max(1.0)) as u32;
                        let target_h = ((px.height as f32 * factor).round().max(1.0)) as u32;
                        let scaled = if target_w != px.width || target_h != px.height {
                            px.bilinear_region((target_w, target_h), [0, 0, target_w, target_h])
                        } else {
                            px
                        };
                        let w_l = (scaled.width as f32 / scale).round().max(1.0) as u32;
                        let h_l = (scaled.height as f32 / scale).round().max(1.0) as u32;
                        if app.agent.image_cache.len() >= 64 {
                            app.agent.image_cache.clear();
                        }
                        app.agent.image_cache.insert(
                            key,
                            AgentDecodedImage {
                                width: w_l,
                                height: h_l,
                                pixels: scaled,
                            },
                        );
                    } else {
                        if app.agent.image_decode_failed.len() >= 256 {
                            app.agent.image_decode_failed.clear();
                        }
                        app.agent.image_decode_failed.insert(key);
                    }
                }
            }
            _ => {}
        },
        RenderUnit::ReadGroup { .. }
        | RenderUnit::PlanUpdate { .. }
        | RenderUnit::TurnChangedFiles { .. }
        | RenderUnit::TurnWorkToggle { .. } => {}
    }
}

/// 估算渲染单元占用的总高度（逻辑像素，需与绘制层严格一致）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `unit`: 渲染单元
/// - `content_w`: 居中阅读列宽度
///
/// 返回:
/// - 单元逻辑高度
pub(super) fn measure_unit_height(
    app: &mut App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    content_w: f32,
) -> f32 {
    match unit {
        RenderUnit::PlanUpdate { entry, .. } => {
            if let EntryKind::Plan { items, .. } = &entry.kind {
                super::pinned::measure_inline_plan_height(app, entry.id, items)
            } else {
                28.0
            }
        }
        RenderUnit::ReadGroup { group_id, entries } => {
            measure_read_group_height(app, frame, *group_id, entries, content_w)
        }
        RenderUnit::TurnChangedFiles { turn_id, diffs } => {
            turn_changes::measure_height(app, *turn_id, diffs)
        }
        RenderUnit::TurnWorkToggle { .. } => TURN_WORK_ROW_H,
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::User { images, .. } => {
                measure_user_entry(app, frame, entry, images, content_w)
            }
            EntryKind::Thought {
                elapsed, display, ..
            } => measure_thought_entry(app, frame, entry, *elapsed, *display, content_w),
            EntryKind::Tool {
                name,
                title,
                kind,
                status,
                raw_input,
                output,
                diffs,
                images,
                expanded,
                image_collapsed,
                ..
            } => {
                let args = ToolViewArgs {
                    entry_id: entry.id,
                    name,
                    title,
                    kind,
                    status,
                    raw_input: raw_input.as_ref(),
                    output,
                    diffs,
                    images,
                    expanded: *expanded,
                    image_collapsed: *image_collapsed,
                };
                measure_tool_height(app, frame, &args, content_w)
            }
            EntryKind::Assistant { done_line } => {
                if entry.text.trim().is_empty() {
                    return if done_line.is_some() { 24.0 } else { 0.0 };
                }
                let md_h = app
                    .agent
                    .markdown_cache
                    .entries
                    .get(&entry.id)
                    .map(|e| e.total_height)
                    .unwrap_or_else(|| {
                        let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui, content_w);
                        lines.len().max(1) as f32 * 21.0
                    });
                let done_h = if done_line.is_some() { 24.0 } else { 0.0 };
                md_h + done_h + 4.0
            }
            EntryKind::Plan { items, .. } => {
                super::pinned::measure_inline_plan_height(app, entry.id, items)
            }
            EntryKind::Notice { is_error } => {
                let right_pad = if *is_error { 68.0 } else { 42.0 };
                let inner_w = (content_w - right_pad).max(60.0);
                let lines = wrap_text_lines(frame, &entry.text, app.fonts.ui_small, inner_w);
                16.0 + lines.len().max(1) as f32 * 18.0
            }
            EntryKind::GoalTurn { .. } => super::goal_turn_row::GOAL_TURN_ROW_H,
        },
    }
}

/// 在时间线裁剪区 `clip` 内绘制指定渲染单元，并将内部可点击热点写入 `app.hits.agent`。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `unit`: 渲染单元
/// - `box_rect`: 单元边界矩形
/// - `clip`: 裁剪区域
/// - `can_edit`: 是否允许编辑当前会话的历史用户消息
pub(super) fn draw_unit(
    app: &mut App,
    frame: &mut Frame<'_>,
    unit: &RenderUnit<'_>,
    box_rect: Rect,
    clip: Rect,
    can_edit: bool,
) {
    match unit {
        RenderUnit::PlanUpdate { entry, prev_items } => {
            if let EntryKind::Plan { items, .. } = &entry.kind {
                super::pinned::draw_inline_plan(
                    app,
                    frame,
                    entry.id,
                    items,
                    *prev_items,
                    box_rect,
                    clip,
                );
            }
        }
        RenderUnit::ReadGroup { group_id, entries } => {
            draw_read_group(app, frame, *group_id, entries, box_rect, clip);
        }
        RenderUnit::TurnChangedFiles { turn_id, diffs } => {
            turn_changes::draw(app, frame, *turn_id, diffs, box_rect, clip);
        }
        RenderUnit::TurnWorkToggle {
            turn_id,
            label,
            expanded,
            ..
        } => {
            draw_turn_work_toggle(app, frame, *turn_id, label, *expanded, box_rect, clip);
        }
        RenderUnit::Single(entry) => match &entry.kind {
            EntryKind::User { images, .. } => {
                draw_user_entry(app, frame, entry, images, box_rect, clip, can_edit);
            }
            EntryKind::Thought {
                elapsed, display, ..
            } => {
                draw_thought_entry(app, frame, entry, *elapsed, *display, box_rect, clip);
            }
            EntryKind::Tool {
                name,
                title,
                kind,
                status,
                raw_input,
                output,
                diffs,
                images,
                expanded,
                image_collapsed,
                ..
            } => {
                let args = ToolViewArgs {
                    entry_id: entry.id,
                    name,
                    title,
                    kind,
                    status,
                    raw_input: raw_input.as_ref(),
                    output,
                    diffs,
                    images,
                    expanded: *expanded,
                    image_collapsed: *image_collapsed,
                };
                app.hits
                    .agent
                    .tool_rects
                    .push((box_rect.intersect(clip), entry.id));
                draw_tool(app, frame, &args, box_rect, clip);
            }
            EntryKind::Assistant { done_line } => {
                draw_assistant_entry(app, frame, entry, done_line.as_deref(), box_rect, clip);
            }
            EntryKind::Plan { items, .. } => {
                super::pinned::draw_inline_plan(app, frame, entry.id, items, None, box_rect, clip);
            }
            EntryKind::Notice { is_error } => {
                draw_notice_entry(app, frame, entry.id, &entry.text, *is_error, box_rect, clip);
            }
            EntryKind::GoalTurn {
                round,
                tokens_used,
                token_budget,
                time_used_seconds,
            } => {
                super::goal_turn_row::draw_goal_turn_entry(
                    app,
                    frame,
                    entry.id,
                    *round,
                    &entry.text,
                    *tokens_used,
                    *token_budget,
                    *time_used_seconds,
                    box_rect,
                    clip,
                );
            }
        },
    }
}
