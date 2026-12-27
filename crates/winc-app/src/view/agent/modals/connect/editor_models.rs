//! 【Winc Agent】【Magpie 风格原厂分组模型芯片卡片】承载供应商编辑器内的模型探测、筛选与勾选：
//! - 顶栏：模型统计 +「全部 / 已选」分段过滤 + 全选 / 全不选 / 探测模型按钮组；
//! - 搜索栏（有模型时显示）：支持键盘 `↑↓` 与 `Enter` 快速定位勾选；
//! - 芯片区（对应 Magpie `.mchips` + `modelOrder`）：按模型原厂分组、新版优先的圆角胶囊芯片，
//!   为勾选标记预留固定左侧槽位（点击勾选不触发同行芯片位移抖动），超过 80 项时提供「展开其余」胶囊；
//! - 底行（`.mfoot`）：逗号分隔手动添加模型 ID 输入框 +「+ 添加」按钮。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::connect::{EditorModelFilter, EditorModelListing, ProviderEditorState};
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Focus};
use crate::icons;
use crate::view::agent::model_logo::draw_model_maker_logo;
use crate::view::agent::ui;
use crate::view::workspace::panel::over;
use crate::view::{
    ButtonRole, controls, draw_action_button, draw_bar_field, truncate_end, ui_text_small,
};

const CHIP_H: f32 = 24.0;
const CHIP_DETAIL_H: f32 = 36.0;
const CHIP_CONTEXT_W: f32 = 40.0;
const CHIP_CONTEXT_GAP: f32 = 14.0;
const CHIP_GAP_X: f32 = 6.0;
const CHIP_GAP_Y: f32 = 5.0;
const MAKER_HEAD_H: f32 = 17.0;
const MAKER_GAP: f32 = 6.0;

/// 芯片区内的单个已定位芯片条目。
pub(super) struct PlacedChip {
    pub(super) group_idx: usize,
    pub(super) chip_idx: usize,
    pub(super) visible_pos: usize,
    /// 相对模型卡片顶部 (`mbox.y`) 的局部矩形。
    pub(super) rect: Rect,
}

/// 芯片区内的单个原厂分组标题位置。
pub(super) struct PlacedMakerHeader {
    pub(super) group_idx: usize,
    pub(super) y: f32,
}

/// 模型卡片整体测量与流式芯片几何结果（供高度测量、键盘滚入与绘制共用，确保零偏差）。
pub(super) struct ModelsPanelLayout {
    pub(super) total_h: f32,
    pub(super) search_row_y: Option<f32>,
    pub(super) chips_top_y: f32,
    pub(super) manual_row_y: f32,
    pub(super) maker_headers: Vec<PlacedMakerHeader>,
    pub(super) chips: Vec<PlacedChip>,
    pub(super) expand_pill: Option<Rect>,
}

impl ModelsPanelLayout {
    /// 返回指定 `visible_pos` 芯片相对模型卡片顶部的 `(y, height)`，供键盘导航精确滚动。
    pub(super) fn chip_band(&self, visible_pos: usize) -> Option<(f32, f32)> {
        self.chips
            .iter()
            .find(|c| c.visible_pos == visible_pos)
            .map(|c| (c.rect.y, c.rect.h))
    }
}

/// 【模型芯片】【计算流式布局与总高度】预排原厂标题、自动换行胶囊芯片与「展开其余」按钮。
///
/// 参数:
/// - `frame`: 文本测量帧
/// - `font_small`: 小字号尺寸
/// - `ed`: 编辑器状态
/// - `listing`: 原厂分组模型展示数据
/// - `card_w`: 模型卡片总宽度
///
/// 返回:
/// - 像素级精确的 [`ModelsPanelLayout`]
pub(super) fn compute_models_panel_layout(
    frame: &mut Frame<'_>,
    font_small: f32,
    ed: &ProviderEditorState,
    listing: &EditorModelListing,
    card_w: f32,
) -> ModelsPanelLayout {
    let inner_w = (card_w - 20.0).max(120.0);
    let font = Font::ui(font_small);
    let mut y = 8.0_f32;

    // 1. 头部操作栏高度
    y += 26.0;

    // 2. 有模型时预留内联搜索框
    let search_row_y = if !ed.models.is_empty() {
        let sy = y;
        y += 30.0;
        Some(sy)
    } else {
        None
    };

    // 3. 原厂分组与流式换行芯片布局
    let chips_top_y = y;
    let mut maker_headers = Vec::new();
    let mut chips = Vec::new();
    let mut expand_pill = None;

    if listing.groups.is_empty() {
        y += 24.0;
    } else {
        for (gi, group) in listing.groups.iter().enumerate() {
            if gi > 0 {
                y += MAKER_GAP;
            }
            if listing.show_group_headers {
                maker_headers.push(PlacedMakerHeader { group_idx: gi, y });
                y += MAKER_HEAD_H + 3.0;
            }
            let mut cx = 0.0_f32;
            let mut row_started = false;
            let mut row_height = CHIP_H;
            for (ci, chip) in group.chips.iter().enumerate() {
                let chip_w = measure_chip_width(
                    frame,
                    font,
                    &chip.label,
                    &chip.model_id,
                    &chip.context_short,
                    inner_w,
                );
                let chip_h = if chip.model_id != chip.label {
                    CHIP_DETAIL_H
                } else {
                    CHIP_H
                };
                if row_started && cx + chip_w > inner_w + 0.5 {
                    cx = 0.0;
                    y += row_height + CHIP_GAP_Y;
                    row_height = chip_h;
                } else {
                    row_height = row_height.max(chip_h);
                }
                chips.push(PlacedChip {
                    group_idx: gi,
                    chip_idx: ci,
                    visible_pos: chip.visible_pos,
                    rect: Rect::new(10.0 + cx, y, chip_w, chip_h),
                });
                cx += chip_w + CHIP_GAP_X;
                row_started = true;
            }
            if row_started {
                y += row_height;
            }
        }

        // 超过默认上限时在芯片末尾追加「展开其余 N 个模型」胶囊
        if listing.hidden_rest_count > 0 {
            let rest_lbl = format!("展开其余 {} 个模型", listing.hidden_rest_count);
            let rest_w = (frame.measure(font, &rest_lbl) + 20.0).min(inner_w);
            y += CHIP_GAP_Y + 2.0;
            expand_pill = Some(Rect::new(10.0, y, rest_w, CHIP_H));
            y += CHIP_H;
        }
    }

    // 4. 底部手动添加模型行（`.mfoot`）
    y += 8.0;
    let manual_row_y = y;
    y += 26.0 + 8.0;

    ModelsPanelLayout {
        total_h: y,
        search_row_y,
        chips_top_y,
        manual_row_y,
        maker_headers,
        chips,
        expand_pill,
    }
}

/// 【模型芯片】【绘制模型清单卡片】渲染头部操作栏、筛选框、原厂分组芯片区与底部手填追加行。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_models_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    mbox: Rect,
    ed: &mut ProviderEditorState,
    listing: &EditorModelListing,
    layout: &ModelsPanelLayout,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let inner_x = mbox.x + 10.0;
    let inner_w = (mbox.w - 20.0).max(100.0);
    let head_y = mbox.y + 8.0;

    // 1. 头部：左侧统计 + 右侧「全部/已选」分段、全选、全不选与探测模型
    let head_r = Rect::new(inner_x, head_y, inner_w, 24.0);
    if head_r.bottom() >= clip.y && head_r.y <= clip.bottom() {
        let mut right_edge = inner_x + inner_w;
        let fetch_lbl = if ed.fetching {
            "探测中…"
        } else {
            "探测模型"
        };
        let fetch_w = ui::action_button_w(app, frame, fetch_lbl, 74.0);
        let fetch_r = Rect::new(right_edge - fetch_w, head_y, fetch_w, 24.0);
        let fetch_hit = AgentHit::Connect(ConnectHit::FetchModels);
        draw_action_button(
            app,
            frame,
            fetch_r,
            fetch_lbl,
            ButtonRole::Normal,
            !ed.fetching,
            !ed.fetching && hover == Some(fetch_hit) && fetch_r.contains(mouse.0, mouse.1),
        );
        if !ed.fetching {
            app.hits.agent.push(fetch_r.intersect(clip), fetch_hit);
        }
        right_edge = fetch_r.x;

        if !ed.models.is_empty() {
            let matched_selected = listing
                .matched_indices
                .iter()
                .filter(|&&idx| ed.models.get(idx).is_some_and(|m| m.selected))
                .count();
            let gap = 5.0;

            let clear_w = ui::action_button_w(app, frame, "全不选", 52.0);
            let clear_r = Rect::new(right_edge - gap - clear_w, head_y, clear_w, 24.0);
            let clear_hit = AgentHit::Connect(ConnectHit::DeselectAllModels);
            let can_clear = matched_selected > 0;
            draw_action_button(
                app,
                frame,
                clear_r,
                "全不选",
                ButtonRole::Normal,
                can_clear,
                can_clear && hover == Some(clear_hit) && clear_r.contains(mouse.0, mouse.1),
            );
            if can_clear {
                app.hits.agent.push(clear_r.intersect(clip), clear_hit);
            }

            let all_w = ui::action_button_w(app, frame, "全选", 44.0);
            let all_r = Rect::new(clear_r.x - gap - all_w, head_y, all_w, 24.0);
            let all_hit = AgentHit::Connect(ConnectHit::SelectAllModels);
            let can_all = !listing.matched_indices.is_empty()
                && matched_selected < listing.matched_indices.len();
            draw_action_button(
                app,
                frame,
                all_r,
                "全选",
                ButtonRole::Normal,
                can_all,
                can_all && hover == Some(all_hit) && all_r.contains(mouse.0, mouse.1),
            );
            if can_all {
                app.hits.agent.push(all_r.intersect(clip), all_hit);
            }
            right_edge = all_r.x;

            // 宽屏在全选左侧显示「全部 | 已选」小型分段过滤
            let seg_w = 88.0;
            if right_edge - gap - seg_w > inner_x + 120.0 {
                let seg_r = Rect::new(right_edge - gap - seg_w, head_y, seg_w, 24.0);
                draw_filter_mode_segments(
                    app,
                    frame,
                    seg_r,
                    ed.model_filter_mode,
                    hover,
                    mouse,
                    clip,
                );
                right_edge = seg_r.x;
            }
        }

        let sel_n = ed.selected_model_count();
        let hdr = if !ed.model_filter.text().trim().is_empty() {
            format!(
                "模型 · 已选 {sel_n} · 匹配 {}/{}",
                listing.matched_indices.len(),
                ed.models.len()
            )
        } else {
            format!("模型 · 已选 {sel_n} / 共 {}", ed.models.len())
        };
        let hdr_r = Rect::new(
            inner_x,
            head_y,
            (right_edge - inner_x - 8.0).max(40.0),
            24.0,
        );
        let shown = truncate_end(frame, &hdr, app.fonts.ui_small, hdr_r.w);
        ui_text_small(frame, app, hdr_r.x, hdr_r, &shown, p.text, clip);
    }

    // 2. 模型筛选输入框（有模型时展示）
    if let Some(sy) = layout.search_row_y {
        let fr = Rect::new(inner_x, mbox.y + sy, inner_w, 26.0);
        if fr.bottom() >= clip.y && fr.y <= clip.bottom() {
            let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
                && ed.focused == ConnectFormField::ModelFilter;
            let bd = if focused {
                p.accent.alpha(0.75)
            } else {
                ui::hairline(p)
            };
            ui::draw_bordered_card(frame, fr, 7.0, bd, ui::composer_surface(p), clip);
            icons::search(
                frame,
                (fr.x + 11.0, fr.y + fr.h / 2.0),
                0.76,
                p.text_dim,
                fr.intersect(clip),
            );
            let caret = draw_bar_field(
                app,
                frame,
                Rect::new(fr.x + 23.0, fr.y, (fr.w - 29.0).max(20.0), fr.h),
                &mut ed.model_filter,
                "筛选模型，↑↓ 选择，Enter 勾选或取消…",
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
    }

    // 3. 原厂分组标题与流式模型芯片
    if listing.groups.is_empty() {
        let empty_r = Rect::new(
            inner_x + 2.0,
            mbox.y + layout.chips_top_y,
            inner_w - 4.0,
            22.0,
        );
        if empty_r.bottom() >= clip.y && empty_r.y <= clip.bottom() {
            let msg = if ed.fetching {
                "正在请求 /models 并匹配公开模型目录…"
            } else if ed.model_filter_mode == EditorModelFilter::Selected && !ed.models.is_empty() {
                "当前尚未勾选任何模型，可切回「全部」点选或点击「全选」"
            } else if !ed.models.is_empty() {
                "没有匹配当前筛选关键词的模型"
            } else {
                "暂无模型 · 点击右上「探测模型」自动获取，或在下方手动输入模型 ID"
            };
            let shown = truncate_end(frame, msg, app.fonts.ui_small, empty_r.w);
            ui_text_small(frame, app, empty_r.x, empty_r, &shown, p.text_dim, clip);
        }
    } else {
        draw_maker_headers_and_chips(app, frame, mbox, ed, listing, layout, hover, mouse, clip);
    }

    // 4. 底部手动追加模型行（`.mfoot`）
    let my = mbox.y + layout.manual_row_y;
    let add_w = ui::action_button_w(app, frame, "+ 添加", 62.0);
    let man_r = Rect::new(inner_x, my, (inner_w - add_w - 6.0).max(80.0), 26.0);
    let add_r = Rect::new(man_r.right() + 6.0, my, add_w, 26.0);
    if man_r.bottom() >= clip.y && man_r.y <= clip.bottom() {
        let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
            && ed.focused == ConnectFormField::ManualModelId;
        let bd = if focused {
            p.accent.alpha(0.75)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(frame, man_r, 7.0, bd, ui::composer_surface(p), clip);
        let caret = draw_bar_field(
            app,
            frame,
            man_r.inset(8.0, 0.0),
            &mut ed.manual_model,
            "手动添加模型 ID（逗号分隔，如 qwen2.5-coder:32b）",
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
            hover == Some(add_hit) && add_r.contains(mouse.0, mouse.1),
        );
        app.hits.agent.push(add_r.intersect(clip), add_hit);
    }
}

/// 绘制原厂小标题、胶囊模型芯片及可选「展开其余」按钮。
#[allow(clippy::too_many_arguments)]
fn draw_maker_headers_and_chips(
    app: &mut App,
    frame: &mut Frame<'_>,
    mbox: Rect,
    ed: &ProviderEditorState,
    listing: &EditorModelListing,
    layout: &ModelsPanelLayout,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let font_sm = Font::ui(app.fonts.ui_small);

    // 1. 绘制原厂分组标题（`.mmaker`）
    for mh in &layout.maker_headers {
        let group = &listing.groups[mh.group_idx];
        let hr = Rect::new(
            mbox.x + 12.0,
            mbox.y + mh.y,
            (mbox.w - 24.0).max(40.0),
            MAKER_HEAD_H,
        );
        if hr.bottom() < clip.y || hr.y > clip.bottom() {
            continue;
        }
        let hclip = hr.intersect(clip);
        let mut lx = hr.x;
        if !group.maker_key.is_empty()
            && draw_model_maker_logo(
                app,
                frame,
                &group.maker_key,
                "",
                &group.maker_label,
                (lx + 6.5, hr.y + hr.h / 2.0),
                12.5,
                p.text_dim,
                hclip,
            )
        {
            lx += 17.0;
        }
        let head_str = if group.selected_count > 0 {
            format!(
                "{}  {}/{}",
                group.maker_label,
                group.selected_count,
                group.chips.len()
            )
        } else {
            format!("{}  {}", group.maker_label, group.chips.len())
        };
        ui_text_small(frame, app, lx, hr, &head_str, p.text_dim, hclip);
    }

    // 2. 绘制流式胶囊芯片（固定左侧勾选槽位，采用不透明预混柔色表面防止描边透底）
    let card_bg = ui::tinted_surface(p.popup_bg, p.text_dim, if p.dark { 0.055 } else { 0.025 });
    for placed in &layout.chips {
        let rect = Rect::new(
            mbox.x + placed.rect.x,
            mbox.y + placed.rect.y,
            placed.rect.w,
            placed.rect.h,
        );
        if rect.bottom() < clip.y || rect.y > clip.bottom() {
            continue;
        }
        let cclip = rect.intersect(clip);
        let chip = &listing.groups[placed.group_idx].chips[placed.chip_idx];
        let hit = AgentHit::Connect(ConnectHit::ToggleModel(placed.visible_pos));
        let hovered = hover == Some(hit) && rect.contains(mouse.0, mouse.1);
        let cursor_on =
            ed.focused == ConnectFormField::ModelFilter && ed.cursor.index == placed.visible_pos;

        let (bg, bd, fg) = if chip.selected {
            let bg = over(
                card_bg,
                p.accent.alpha(if hovered {
                    if p.dark { 0.24 } else { 0.14 }
                } else if p.dark {
                    0.18
                } else {
                    0.095
                }),
            );
            let bd = if cursor_on {
                p.accent
            } else {
                over(card_bg, p.accent.alpha(if hovered { 0.65 } else { 0.34 }))
            };
            (bg, bd, p.accent)
        } else {
            let base = ui::composer_surface(p);
            let bg = if hovered { over(base, p.hover) } else { base };
            let bd = if cursor_on {
                p.accent
            } else if hovered {
                over(card_bg, p.text_muted.alpha(0.50))
            } else {
                ui::hairline(p)
            };
            (
                bg,
                bd,
                if hovered || cursor_on {
                    p.text
                } else {
                    p.text_muted
                },
            )
        };
        let has_model_id = chip.model_id != chip.label;
        ui::draw_bordered_card(
            frame,
            rect,
            if has_model_id { 8.0 } else { CHIP_H / 2.0 },
            bd,
            bg,
            cclip,
        );
        let model_id_row = if has_model_id {
            Rect::new(rect.x + 19.0, rect.y + 19.0, rect.w - 27.0, 15.0)
        } else {
            Rect::new(rect.x + 19.0, rect.y + 1.0, rect.w - 27.0, 20.0)
        };
        let context_width = frame.measure(font_sm, &chip.context_short);
        let context_visible = has_model_id
            && !chip.context_short.is_empty()
            && model_id_row.w >= context_width + CHIP_CONTEXT_GAP + CHIP_CONTEXT_W;
        let mut model_id_width = model_id_row.w;
        let mut context_slot = None;
        if context_visible {
            let context_x = rect.right() - context_width - 8.0;
            let separator_x = context_x - 5.0;
            if separator_x - model_id_row.x >= 46.0 {
                model_id_width = separator_x - model_id_row.x - 7.0;
                context_slot = Some((context_x, separator_x));
            }
        }
        if let Some((context_x, separator_x)) = context_slot {
            frame.rect_clipped(
                Rect::new(separator_x, model_id_row.y + 3.0, 1.0, 9.0),
                0.5,
                ui::hairline(p),
                cclip,
            );
            ui_text_small(
                frame,
                app,
                context_x,
                model_id_row,
                &chip.context_short,
                p.text_dim,
                cclip,
            );
        }

        // 左侧固定 14px 勾选槽位：已选绘勾，未选绘极轻灰点，保持芯片宽度恒定防抖动
        let cy = rect.y + CHIP_H / 2.0;
        let check_cx = rect.x + 11.0;
        if chip.selected {
            icons::check(frame, (check_cx, cy), 8.5, p.accent, cclip);
        } else {
            frame.rect_clipped(
                Rect::new(check_cx - 1.5, cy - 1.5, 3.0, 3.0),
                1.5,
                p.text_dim.alpha(0.32),
                cclip,
            );
        }

        let mut right = rect.right() - 8.0;
        if !has_model_id && !chip.context_short.is_empty() {
            let ctx_w = frame.measure(font_sm, &chip.context_short);
            if right - ctx_w > rect.x + 36.0 {
                ui_text_small(
                    frame,
                    app,
                    right - ctx_w,
                    rect,
                    &chip.context_short,
                    p.text_dim.alpha(if chip.selected { 0.85 } else { 0.75 }),
                    cclip,
                );
                right -= ctx_w + 6.0;
            }
        }

        let lx = rect.x + 19.0;
        let lw = if has_model_id {
            (rect.right() - lx - 8.0).max(16.0)
        } else {
            (right - lx).max(16.0)
        };
        let shown_lbl = truncate_end(frame, &chip.label, app.fonts.ui_small, lw);
        let name_row = if has_model_id {
            Rect::new(rect.x, rect.y + 1.0, rect.w, 19.0)
        } else {
            rect
        };
        ui_text_small(frame, app, lx, name_row, &shown_lbl, fg, cclip);
        if has_model_id {
            let shown_id =
                truncate_model_id(frame, &chip.model_id, model_id_width, app.fonts.ui_small);
            ui_text_small(
                frame,
                app,
                model_id_row.x,
                model_id_row,
                &shown_id,
                p.text_dim,
                cclip,
            );
        }
        app.hits.agent.push(cclip, hit);
    }

    // 3. 可选「展开其余 N 个模型」胶囊按钮
    if let Some(rel) = layout.expand_pill
        && listing.hidden_rest_count > 0
    {
        let rect = Rect::new(mbox.x + rel.x, mbox.y + rel.y, rel.w, rel.h);
        if rect.bottom() >= clip.y && rect.y <= clip.bottom() {
            let hit = AgentHit::Connect(ConnectHit::ExpandAllModels);
            let hov = hover == Some(hit) && rect.contains(mouse.0, mouse.1);
            let lbl = format!("展开其余 {} 个模型", listing.hidden_rest_count);
            let bg = if hov {
                over(card_bg, p.accent.alpha(if p.dark { 0.20 } else { 0.12 }))
            } else {
                ui::soft_surface(p)
            };
            let bd = over(card_bg, p.accent.alpha(if hov { 0.55 } else { 0.28 }));
            ui::draw_bordered_card(frame, rect, CHIP_H / 2.0, bd, bg, rect.intersect(clip));
            let tw = frame.measure(font_sm, &lbl);
            ui_text_small(
                frame,
                app,
                rect.x + (rect.w - tw) / 2.0,
                rect,
                &lbl,
                p.accent,
                rect.intersect(clip),
            );
            app.hits.agent.push(rect.intersect(clip), hit);
        }
    }
}

/// 绘制模型卡片顶栏的「全部 | 已选」小型分段过滤控件。
fn draw_filter_mode_segments(
    app: &mut App,
    frame: &mut Frame<'_>,
    track: Rect,
    current: EditorModelFilter,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let half = (track.w - 4.0) / 2.0;
    let modes = [
        (
            EditorModelFilter::All,
            "全部",
            Rect::new(track.x + 2.0, track.y + 2.0, half, track.h - 4.0),
        ),
        (
            EditorModelFilter::Selected,
            "已选",
            Rect::new(track.x + 2.0 + half, track.y + 2.0, half, track.h - 4.0),
        ),
    ];
    let active_slot = modes
        .iter()
        .find(|(m, _, _)| *m == current)
        .map(|(_, _, r)| *r);
    controls::segment_track(frame, &p, track, p.popup_bg, active_slot, clip);

    let font_sm = Font::ui(app.fonts.ui_small);
    for (mode, label, sr) in modes {
        let active = mode == current;
        let hit = AgentHit::Connect(ConnectHit::SetModelFilterMode(mode));
        let hov = hover == Some(hit) && sr.contains(mouse.0, mouse.1);
        if !active && hov {
            frame.rect_clipped(sr, 4.0, p.hover, clip);
        }
        let tw = frame.measure(font_sm, label);
        ui_text_small(
            frame,
            app,
            sr.x + (sr.w - tw) / 2.0,
            sr,
            label,
            if active || hov { p.text } else { p.text_dim },
            sr.intersect(clip),
        );
        app.hits.agent.push(sr.intersect(clip), hit);
    }
}

/// 测量单颗胶囊芯片所需逻辑宽度（预留固定左侧 19px 勾选槽位与可选右侧容量短标）。
fn measure_chip_width(
    frame: &mut Frame<'_>,
    font: Font,
    label: &str,
    model_id: &str,
    ctx_short: &str,
    max_w: f32,
) -> f32 {
    let label_w = frame.measure(font, label);
    if model_id != label {
        let id_width = frame
            .measure(font, model_id)
            .min((max_w - CHIP_CONTEXT_W - 28.0).max(32.0));
        let context_width = if ctx_short.is_empty() {
            0.0
        } else {
            frame.measure(font, ctx_short) + CHIP_CONTEXT_GAP
        };
        return (19.0 + label_w.max(id_width + context_width) + 9.0).clamp(78.0, max_w);
    }
    let ctx_w = if ctx_short.is_empty() {
        0.0
    } else {
        frame.measure(font, ctx_short) + 6.0
    };
    (19.0 + label_w + ctx_w + 9.0).clamp(58.0, max_w)
}

/// 【Winc Agent】【模型芯片 ID】空间不足时保留模型 ID 的前缀和末尾版本标识。
///
/// 参数:
/// - `frame`: 当前绘制帧。
/// - `model_id`: 供应商接口使用的完整模型 ID。
/// - `max_width`: 可显示的最大宽度。
///
/// 返回:
/// - 完整 ID 或带省略号的紧凑 ID。
fn truncate_model_id(
    frame: &mut Frame<'_>,
    model_id: &str,
    max_width: f32,
    font_size: f32,
) -> String {
    let font = Font::ui(font_size);
    if frame.measure(font, model_id) <= max_width {
        return model_id.to_owned();
    }
    let chars: Vec<char> = model_id.chars().collect();
    if chars.len() <= 16 {
        return truncate_end(frame, model_id, font_size, max_width).into_owned();
    }
    let suffix_start = chars.len().saturating_sub(12);
    for prefix_len in (1..suffix_start).rev() {
        let prefix: String = chars[..prefix_len].iter().collect();
        let suffix: String = chars[suffix_start..].iter().collect();
        let candidate = format!("{prefix}…{suffix}");
        if frame.measure(font, &candidate) <= max_width {
            return candidate;
        }
    }
    truncate_end(frame, model_id, font_size, max_width).into_owned()
}
