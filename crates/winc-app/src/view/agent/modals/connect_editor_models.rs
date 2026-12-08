//! 【Winc Agent】【本地供应商模型清单卡片绘制】承载单页编辑器内的模型探测与勾选子视图：
//! - 头部：已选/总数统计、`全选`、`全不选` 与异步 `探测模型` 紧凑按钮组；
//! - 筛选与手填：模型超过 6 项时自动展开筛选框，并提供逗号分隔手填模型 ID 追加行；
//! - 多选行：复选框、模型 ID 与上下文/输出/思考/多模态元信息徽标。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::connect::ProviderEditorState;
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Focus};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text_small};

/// 列表卡片单次最多展开的模型行数（超出后引导通过上方筛选框精确过滤）。
pub(super) const MAX_VISIBLE_MODEL_ROWS: usize = 48;

/// 计算模型清单卡片的总高度（逻辑像素）。
///
/// 参数:
/// - `filtered_count`: 筛选后的模型数量
/// - `show_filter`: 是否展示内联模型筛选框
/// - `row_h`: 单条模型行高
///
/// 返回:
/// - 模型清单卡片所需高度
pub(super) fn measure_models_panel_height(
    filtered_count: usize,
    show_filter: bool,
    row_h: f32,
) -> f32 {
    let shown_rows = filtered_count.min(MAX_VISIBLE_MODEL_ROWS);
    let overflow_h = if filtered_count > MAX_VISIBLE_MODEL_ROWS {
        20.0
    } else {
        0.0
    };
    34.0 + if show_filter { 34.0 } else { 0.0 }
        + 36.0
        + if shown_rows == 0 {
            28.0
        } else {
            shown_rows as f32 * row_h + 6.0 + overflow_h
        }
}

/// 【本地供应商】【绘制模型清单卡片】渲染头部批量选择与探测按钮、筛选/手填输入框与多选行。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `mbox`: 模型卡片外框矩形
/// - `ed`: 单页供应商编辑器状态
/// - `filtered`: 筛选后模型在 `ed.models` 中的下标切片
/// - `show_filter`: 是否显示筛选输入框
/// - `row_h`: 单行模型高度
/// - `hover`: 当前悬停命中的 Agent 控件
/// - `clip`: 滚动视口裁剪矩形
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_models_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    mbox: Rect,
    ed: &mut ProviderEditorState,
    filtered: &[usize],
    show_filter: bool,
    row_h: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let inner_x = mbox.x + 10.0;
    let inner_w = (mbox.w - 20.0).max(100.0);
    let mut y = mbox.y + 6.0;

    // 1. 头部：已选模型计数 + 全选 / 全不选 / 探测模型按钮组
    let fetch_lbl = if ed.fetching { "探测中…" } else { "探测模型" };
    let fetch_w = ui::action_button_w(app, frame, fetch_lbl, 78.0);
    let fetch_r = Rect::new(inner_x + inner_w - fetch_w, y, fetch_w, 24.0);
    if fetch_r.bottom() >= clip.y && fetch_r.y <= clip.bottom() {
        let mut right_edge = fetch_r.x;
        let fetch_hit = AgentHit::Connect(ConnectHit::FetchModels);
        draw_action_button(
            app,
            frame,
            fetch_r,
            fetch_lbl,
            ButtonRole::Normal,
            !ed.fetching,
            !ed.fetching && hover == Some(fetch_hit),
        );
        if !ed.fetching {
            app.hits.agent.push(fetch_r.intersect(clip), fetch_hit);
        }

        if !ed.models.is_empty() {
            let vis_selected = filtered
                .iter()
                .filter(|&&idx| ed.models.get(idx).is_some_and(|m| m.selected))
                .count();
            let gap = 4.0;
            let clear_w = ui::action_button_w(app, frame, "全不选", 54.0);
            let all_w = ui::action_button_w(app, frame, "全选", 44.0);

            let clear_r = Rect::new(right_edge - gap - clear_w, y, clear_w, 24.0);
            let clear_hit = AgentHit::Connect(ConnectHit::DeselectAllModels);
            let can_clear = vis_selected > 0;
            draw_action_button(
                app,
                frame,
                clear_r,
                "全不选",
                ButtonRole::Normal,
                can_clear,
                can_clear && hover == Some(clear_hit),
            );
            if can_clear {
                app.hits.agent.push(clear_r.intersect(clip), clear_hit);
            }

            let all_r = Rect::new(clear_r.x - gap - all_w, y, all_w, 24.0);
            let all_hit = AgentHit::Connect(ConnectHit::SelectAllModels);
            let can_all = !filtered.is_empty() && vis_selected < filtered.len();
            draw_action_button(
                app,
                frame,
                all_r,
                "全选",
                ButtonRole::Normal,
                can_all,
                can_all && hover == Some(all_hit),
            );
            if can_all {
                app.hits.agent.push(all_r.intersect(clip), all_hit);
            }
            right_edge = all_r.x;
        }

        let sel_n = ed.selected_model_count();
        let hdr = if !ed.model_filter.text().trim().is_empty() {
            format!(
                "模型清单 · 已选 {sel_n} / 匹配 {}/{}",
                filtered.len(),
                ed.models.len()
            )
        } else {
            format!("模型清单 · 已选 {sel_n} / 共 {}", ed.models.len())
        };
        let hdr_r = Rect::new(inner_x, y, (right_edge - inner_x - 8.0).max(40.0), 24.0);
        let shown = truncate_end(frame, &hdr, app.fonts.ui_small, hdr_r.w);
        ui_text_small(frame, app, hdr_r.x, hdr_r, &shown, p.text, clip);
    }
    y += 30.0;

    // 2. 可选模型筛选框（模型超过 6 个时展示）
    if show_filter {
        let fr = Rect::new(inner_x, y, inner_w, 26.0);
        if fr.bottom() >= clip.y && fr.y <= clip.bottom() {
            let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
                && ed.focused == ConnectFormField::ModelFilter;
            let bd = if focused { p.accent } else { ui::hairline(&p) };
            ui::draw_bordered_card(frame, fr, 6.0, bd, ui::composer_surface(&p), clip);
            let caret = draw_bar_field(
                app,
                frame,
                fr.inset(8.0, 0.0),
                &mut ed.model_filter,
                "筛选已探测模型…",
                focused,
            );
            if focused {
                app.ime.cursor = caret;
            }
            app.hits.agent.push(
                fr.intersect(clip),
                AgentHit::Connect(ConnectHit::EditorField(ConnectFormField::ModelFilter)),
            );
        }
        y += 32.0;
    }

    // 3. 手动添加模型 ID 输入行 +「+ 添加」按钮
    let add_w = ui::action_button_w(app, frame, "+ 添加", 64.0);
    let man_r = Rect::new(inner_x, y, (inner_w - add_w - 6.0).max(80.0), 26.0);
    let add_r = Rect::new(man_r.right() + 6.0, y, add_w, 26.0);
    if man_r.bottom() >= clip.y && man_r.y <= clip.bottom() {
        let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
            && ed.focused == ConnectFormField::ManualModelId;
        let bd = if focused { p.accent } else { ui::hairline(&p) };
        ui::draw_bordered_card(frame, man_r, 6.0, bd, ui::composer_surface(&p), clip);
        let caret = draw_bar_field(
            app,
            frame,
            man_r.inset(8.0, 0.0),
            &mut ed.manual_model,
            "手动输入模型 ID（逗号分隔，如 qwen2.5-coder:32b）",
            focused,
        );
        if focused {
            app.ime.cursor = caret;
        }
        app.hits.agent.push(
            man_r.intersect(clip),
            AgentHit::Connect(ConnectHit::EditorField(ConnectFormField::ManualModelId)),
        );

        let add_hit = AgentHit::Connect(ConnectHit::AddManualModel);
        draw_action_button(
            app,
            frame,
            add_r,
            "+ 添加",
            ButtonRole::Normal,
            true,
            hover == Some(add_hit),
        );
        app.hits.agent.push(add_r.intersect(clip), add_hit);
    }
    y += 34.0;

    // 4. 模型多选行
    if filtered.is_empty() {
        let empty_r = Rect::new(inner_x, y, inner_w, 22.0);
        if empty_r.bottom() >= clip.y && empty_r.y <= clip.bottom() {
            let msg = if ed.fetching {
                "正在请求 /models 并匹配公开模型目录…"
            } else if !ed.models.is_empty() {
                "没有匹配当前筛选关键词的模型"
            } else {
                "暂无模型，点击右上「探测模型」自动获取或直接在上方输入模型 ID"
            };
            ui_text_small(frame, app, empty_r.x, empty_r, msg, p.text_dim, clip);
        }
        return;
    }

    for (pos, &orig_idx) in filtered.iter().take(MAX_VISIBLE_MODEL_ROWS).enumerate() {
        let rr = Rect::new(inner_x, y, inner_w, row_h - 2.0);
        y += row_h;
        if rr.bottom() < clip.y || rr.y > clip.bottom() {
            continue;
        }
        let m = &ed.models[orig_idx];
        let hit = AgentHit::Connect(ConnectHit::ToggleModel(pos));
        if hover == Some(hit) {
            frame.rect_clipped(rr, RADIUS_ROW, p.hover, clip);
        }
        let cb = Rect::new(rr.x + 4.0, rr.y + (rr.h - 14.0) / 2.0, 14.0, 14.0);
        ui::draw_bordered_card(
            frame,
            cb,
            3.5,
            if m.selected { p.accent } else { ui::hairline(&p) },
            if m.selected { p.accent } else { ui::composer_surface(&p) },
            clip,
        );
        if m.selected {
            icons::check(
                frame,
                (cb.x + cb.w / 2.0, cb.y + cb.h / 2.0),
                9.0,
                p.text_on_accent,
                cb.intersect(clip),
            );
        }

        let mut right_edge = rr.right() - 4.0;
        let meta = m.metadata_badge();
        if !meta.is_empty() {
            let mw = frame.measure(Font::ui(app.fonts.ui_small), &meta).min(160.0);
            let shown_meta = truncate_end(frame, &meta, app.fonts.ui_small, mw);
            ui_text_small(
                frame,
                app,
                right_edge - mw,
                rr,
                &shown_meta,
                p.text_dim,
                rr.intersect(clip),
            );
            right_edge = right_edge - mw - 8.0;
        }

        let lx = cb.right() + 8.0;
        let lw = (right_edge - lx).max(30.0);
        let id_shown = truncate_end(frame, &m.id, app.fonts.ui_small, lw);
        ui_text_small(
            frame,
            app,
            lx,
            rr,
            &id_shown,
            if m.selected { p.text } else { p.text_muted },
            rr.intersect(clip),
        );
        app.hits.agent.push(rr.intersect(clip), hit);
    }

    if filtered.len() > MAX_VISIBLE_MODEL_ROWS {
        let more_r = Rect::new(inner_x, y, inner_w, 18.0);
        if more_r.bottom() >= clip.y && more_r.y <= clip.bottom() {
            let tip = format!(
                "当前仅展示前 {MAX_VISIBLE_MODEL_ROWS} 项（共 {} 项），请在上方筛选框输入关键词定位或点击「全选」",
                filtered.len()
            );
            let shown = truncate_end(frame, &tip, app.fonts.ui_small, more_r.w);
            ui_text_small(frame, app, more_r.x, more_r, &shown, p.text_dim, clip);
        }
    }
}
