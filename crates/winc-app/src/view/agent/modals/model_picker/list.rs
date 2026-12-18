//! 【Winc Agent】【模型选择器右侧分组列表视图】对应 Magpie `.am-list`（分组浏览态）：
//! 渲染可折叠分组标题（箭头 + 图标 + 粗体名 + `shown / total` + 悬停全显/全隐）
//! 与纵列对齐的模型行（图标槽 + 模型名 + 「当前」胶囊 + 可选供应商标签 + 大写容量短标 + 右侧独立勾选区）；
//! 排序视图分发至独立的 `order_list` 子模块。

use cpui_render::{Font, Frame, Rect};

use super::order_list::{ORDER_ROW_H, draw_order_list};
use super::rail::{draw_other_maker_glyph, draw_provider_cube_glyph};
use crate::app::agent::model_picker::{
    DisplayRow, ModelGroupBy, ModelPickerHit, ModelPickerState, ModelPickerTab,
};
use crate::app::agent::AgentHit;
use crate::app::App;
use crate::icons::{self, Direction};
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::modals::draw_modal_scrollbar;
use crate::view::agent::{model_logo, ui};
use crate::view::{center, truncate_end, ui_text, ui_text_small};

const GROUP_HDR_H: f32 = 30.0;
const MODEL_ROW_H: f32 = 32.0;
const GROUP_TOP_GAP: f32 = 6.0;
const CHECK_BTN_W: f32 = 26.0;

/// 估算右侧列表自然内容高度（用于让短列表紧凑贴合，长列表平滑铺满至上限）。
///
/// 参数:
/// - `picker`: 模型选择器状态
/// - `railed`: 是否开启了左侧栏
///
/// 返回:
/// - 推荐列表视口逻辑高度
pub(super) fn measure_natural_list_height(picker: &ModelPickerState, railed: bool) -> f32 {
    if picker.is_ordering() {
        let count = picker.ordered_shown_indices().len();
        return (count as f32 * ORDER_ROW_H + 10.0).clamp(160.0, 340.0);
    }
    let rows = picker.display_rows();
    let mut h = 6.0_f32;
    let mut seen_group = false;
    for row in &rows {
        match row {
            DisplayRow::GroupHeader { .. } => {
                if seen_group {
                    h += GROUP_TOP_GAP;
                }
                seen_group = true;
                h += GROUP_HDR_H;
            }
            DisplayRow::Model { .. } => h += MODEL_ROW_H,
        }
    }
    let rail_h = if railed {
        (1 + picker.groups().len()) as f32 * 32.0
            + if picker.route_tabs.len() > 1 {
                32.0 + picker.route_tabs.len() as f32 * 30.0
            } else {
                0.0
            }
            + 8.0
    } else {
        0.0
    };
    h.max(rail_h).clamp(180.0, 350.0)
}

/// 【模型选择器】【绘制右侧主体列表】按当前标签分发至分组列表或拖拽排序列表。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 右侧列表视口矩形
/// - `picker`: 模型选择器状态
/// - `hover`: 当前鼠标悬停控件
pub(super) fn draw_body_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) {
    picker.list_area = area;
    if picker.is_ordering() {
        draw_order_list(app, frame, area, picker, hover);
    } else {
        draw_grouped_list(app, frame, area, picker, hover);
    }
}

/// 绘制「全部 / 已显示」分组可折叠模型列表与原生滚动条。
fn draw_grouped_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let rows = picker.display_rows();
    if rows.is_empty() {
        picker.selected = 0;
        picker.scroll = 0.0;
        picker.max_scroll = 0.0;
        picker.reveal_selected = false;
        let msg = if picker.items.is_empty() {
            "暂无可用模型"
        } else if !picker.filter.text().trim().is_empty() {
            "未找到匹配模型"
        } else if picker.tab == ModelPickerTab::Shown {
            "当前没有已显示的模型，可切至「全部」勾选"
        } else {
            "暂无匹配项"
        };
        let msg_w = frame.measure(Font::ui(app.fonts.ui_small), msg);
        let msg_r = Rect::new(area.x + 8.0, area.y + 24.0, (area.w - 16.0).max(40.0), 24.0);
        let tx = (msg_r.x + (msg_r.w - msg_w) / 2.0).max(msg_r.x);
        ui_text_small(frame, app, tx, msg_r, msg, p.text_dim, area);
        return;
    }

    // 1. 预计算每行纵向布局区间与总高度，精准定位键盘高亮模型行
    let mut layout: Vec<(f32, f32, DisplayRow)> = Vec::with_capacity(rows.len());
    let mut cursor_y = 2.0_f32;
    let mut model_count = 0usize;
    let mut first_group = true;
    for row in rows {
        match row {
            DisplayRow::GroupHeader { .. } => {
                if !first_group {
                    cursor_y += GROUP_TOP_GAP;
                }
                first_group = false;
                layout.push((cursor_y, GROUP_HDR_H, row));
                cursor_y += GROUP_HDR_H;
            }
            DisplayRow::Model { .. } => {
                layout.push((cursor_y, MODEL_ROW_H, row));
                cursor_y += MODEL_ROW_H;
                model_count += 1;
            }
        }
    }
    let total_h = cursor_y + 4.0;
    if model_count > 0 {
        picker.selected = picker.selected.min(model_count - 1);
    } else {
        picker.selected = 0;
    }
    let max_scroll = (total_h - area.h).max(0.0);
    picker.max_scroll = max_scroll;

    if picker.reveal_selected && model_count > 0 {
        if let Some(&(top, h, _)) = layout.iter().find(|(_, _, r)| {
            matches!(r, DisplayRow::Model { row_pos, .. } if *row_pos == picker.selected)
        }) {
            if top < picker.scroll {
                picker.scroll = top;
            } else if top + h > picker.scroll + area.h {
                picker.scroll = (top + h - area.h).max(0.0);
            }
        }
        picker.reveal_selected = false;
    }
    picker.scroll = picker.scroll.clamp(0.0, max_scroll);

    let has_bar = max_scroll > 0.5;
    let row_w = (area.w - if has_bar { SCROLLBAR_THUMB + 5.0 } else { 2.0 }).max(80.0);
    let by_maker = picker.group_by == ModelGroupBy::Maker;

    // 2. 仅绘制落入当前视口的可见分组标题与模型行
    for &(y_off, h, row) in &layout {
        let y = area.y + y_off - picker.scroll;
        let rect = Rect::new(area.x, y, row_w, h);
        let clip = rect.intersect(area);
        if clip.w <= 0.5 || clip.h <= 0.5 {
            continue;
        }
        match row {
            DisplayRow::GroupHeader {
                group_idx,
                folded,
                shown_count,
                total_count,
                all_free_shown,
                has_free,
            } => {
                draw_group_header_row(
                    app,
                    frame,
                    rect,
                    clip,
                    picker,
                    group_idx,
                    folded,
                    shown_count,
                    total_count,
                    all_free_shown,
                    has_free,
                    hover,
                );
            }
            DisplayRow::Model {
                item_idx, row_pos, ..
            } => {
                draw_model_entry_row(
                    app, frame, rect, clip, picker, item_idx, row_pos, by_maker, hover,
                );
            }
        }
    }

    // 3. 原生圆角滚动条
    if has_bar && area.h > 26.0 {
        let track = Rect::new(
            area.right() - SCROLLBAR_THUMB,
            area.y + 2.0,
            SCROLLBAR_THUMB,
            (area.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            picker.scroll,
            total_h,
            area.h,
            0.0,
            area,
        );
    }
}

/// 绘制可折叠分组标题行（对齐 Magpie `.am-gh`：箭头 + 图标 + 分组名 + `shown / total` + 悬停全部显隐）。
#[allow(clippy::too_many_arguments)]
fn draw_group_header_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    picker: &ModelPickerState,
    group_idx: usize,
    folded: bool,
    shown_count: usize,
    total_count: usize,
    all_free_shown: bool,
    has_free: bool,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let g = picker.groups()[group_idx].clone();
    let fold_hit = AgentHit::ModelPicker(ModelPickerHit::GroupFold(group_idx));
    let toggle_hit = AgentHit::ModelPicker(ModelPickerHit::GroupToggleAll(group_idx));
    let header_hot = hover == Some(fold_hit) || hover == Some(toggle_hit);
    let cy = center(rect).1;
    let font_small = Font::ui(app.fonts.ui_small);

    // 1. 右侧悬停显示的「全部隐藏 / 全部显示」快捷按钮
    let mut fold_right = rect.right() - 4.0;
    if has_free && header_hot {
        let lbl = if all_free_shown {
            "全部隐藏"
        } else {
            "全部显示"
        };
        let bw = (frame.measure(font_small, lbl) + 12.0).ceil();
        let br = Rect::new(rect.right() - bw - 4.0, rect.y + 3.0, bw, 24.0);
        if hover == Some(toggle_hit) {
            frame.rect_clipped(
                br,
                6.0,
                ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.22 } else { 0.12 }),
                clip,
            );
        }
        ui_text_small(frame, app, br.x + 6.0, br, lbl, p.accent, clip);
        app.hits.agent.push(br.intersect(clip), toggle_hit);
        fold_right = br.x - 4.0;
    }

    let fold_r = Rect::new(rect.x + 2.0, rect.y, (fold_right - rect.x - 2.0).max(40.0), rect.h);
    if hover == Some(fold_hit) {
        frame.rect_clipped(fold_r, 7.0, p.hover, clip);
    }

    // 2. 折叠小箭头（x + 11）+ 分组图标（中心 x + 31.5，与下方模型行图标严格同轴且留足间距）
    icons::chevron(
        frame,
        (rect.x + 11.0, cy),
        6.2,
        if folded {
            Direction::Right
        } else {
            Direction::Down
        },
        p.text_dim,
        clip,
    );
    let icon_box = Rect::new(rect.x + 24.0, cy - 7.5, 15.0, 15.0);
    if g.is_maker {
        if !model_logo::draw_model_maker_logo(
            app,
            frame,
            &g.icon_hint,
            &g.icon_hint,
            &g.label,
            center(icon_box),
            14.0,
            p.text_muted,
            clip,
        ) {
            draw_other_maker_glyph(frame, center(icon_box), p.text_muted, clip);
        }
    } else {
        let base_url = picker.provider_base_url(&g.icon_hint).to_owned();
        if !model_logo::draw_provider_logo_if_ready(
            app,
            frame,
            &g.icon_hint,
            &g.label,
            &base_url,
            icon_box,
            14.0,
            p.text_muted,
            clip,
        ) {
            draw_provider_cube_glyph(frame, center(icon_box), p.text_muted, clip);
        }
    }

    // 3. 分组标题与 `shown / total` 计数
    let count_str = format!("{shown_count} / {total_count}");
    let count_w = frame.measure(font_small, &count_str).ceil();
    let text_x = rect.x + 47.0;
    let max_name_w = (fold_r.right() - text_x - count_w - 14.0).max(24.0);
    let shown_name = truncate_end(frame, &g.label, app.fonts.ui, max_name_w);
    let name_w = frame.measure(Font::ui(app.fonts.ui), &shown_name);
    ui_text(frame, app, text_x, fold_r, &shown_name, p.text, clip);
    ui_text_small(
        frame,
        app,
        text_x + name_w + 8.0,
        fold_r,
        &count_str,
        p.text_dim,
        clip,
    );

    app.hits.agent.push(fold_r.intersect(clip), fold_hit);
}

/// 绘制单条对齐模型行（图标槽与分组图标同列、名称+当前胶囊、可选供应商名、容量短标、右侧独立勾选区）。
#[allow(clippy::too_many_arguments)]
fn draw_model_entry_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    picker: &ModelPickerState,
    item_idx: usize,
    row_pos: usize,
    by_maker: bool,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let item = picker.items[item_idx].clone();
    let hidden = picker.is_hidden(&item);
    let row_hit = AgentHit::PickerItem(row_pos);
    let check_hit = AgentHit::ModelPicker(ModelPickerHit::ModelCheck(row_pos));
    let is_sel = row_pos == picker.selected;
    let row_hov = hover == Some(row_hit);
    let check_hov = hover == Some(check_hit);
    let cy = center(row).1;

    let card_r = Rect::new(row.x + 2.0, row.y, (row.w - 4.0).max(40.0), row.h);
    let check_r = Rect::new(
        card_r.right() - CHECK_BTN_W - 2.0,
        card_r.y + (card_r.h - CHECK_BTN_W) / 2.0,
        CHECK_BTN_W,
        CHECK_BTN_W,
    );
    let body_r = Rect::new(
        card_r.x,
        card_r.y,
        (check_r.x - card_r.x - 2.0).max(40.0),
        card_r.h,
    );

    // 1. 行背景：选中态使用中性柔底，悬停行主体叠加淡强调色
    if row_hov {
        let base = if is_sel {
            ui::neutral_selected(&p, p.popup_bg)
        } else {
            p.popup_bg
        };
        let fill = ui::tinted_surface(base, p.accent, if p.dark { 0.18 } else { 0.10 });
        frame.rect_clipped(card_r, 8.0, fill, clip);
    } else if is_sel {
        frame.rect_clipped(card_r, 8.0, ui::neutral_selected(&p, p.popup_bg), clip);
    } else if check_hov {
        frame.rect_clipped(card_r, 8.0, p.hover, clip);
    }

    // 2. 左侧对齐图标槽（与上方分组图标中心 x + 31.5 严格对齐；未知原厂留白）
    let icon_box = Rect::new(row.x + 23.5, cy - 8.0, 16.0, 16.0);
    let logo_alpha = if hidden { 0.42 } else { 1.0 };
    let logo_col = p.text.alpha(logo_alpha);
    if by_maker {
        let prov = item.provider_str();
        if !prov.is_empty() {
            let base_url = picker.provider_base_url(prov).to_owned();
            if !model_logo::draw_provider_logo_if_ready(
                app, frame, prov, prov, &base_url, icon_box, 14.0, logo_col, clip,
            ) {
                draw_provider_cube_glyph(frame, center(icon_box), logo_col, clip);
            }
        }
    } else {
        let _ = model_logo::draw_model_maker_logo(
            app,
            frame,
            &item.maker_key,
            &item.id,
            item.display_label(),
            center(icon_box),
            15.0,
            logo_col,
            clip,
        );
    }

    // 3. 右侧独立勾选区（点击仅显隐，不关闭浮层；活跃模型锁定半透明）
    if check_hov && !item.active {
        frame.rect_clipped(
            check_r.inset(2.0, 2.0),
            6.0,
            ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.22 } else { 0.12 }),
            clip,
        );
    }
    if !hidden {
        let ck_col = if item.active {
            p.accent.alpha(0.45)
        } else {
            p.accent
        };
        icons::check(frame, center(check_r), 10.5, ck_col, clip);
    } else if check_hov || row_hov {
        icons::check(frame, center(check_r), 10.0, p.text_dim.alpha(0.45), clip);
    }

    // 4. 右侧上下文容量短标（如 `1M`、`960K`）与「按厂商」时的来源供应商名
    let font_small = Font::ui(app.fonts.ui_small);
    let mut right_edge = check_r.x - 6.0;
    if !item.context_short.is_empty() && row.w > 180.0 {
        let cw = frame.measure(font_small, &item.context_short).ceil();
        ui_text_small(
            frame,
            app,
            right_edge - cw,
            row,
            &item.context_short,
            p.text_dim,
            clip,
        );
        right_edge = right_edge - cw - 10.0;
    }
    if by_maker && !item.provider_str().is_empty() && row.w > 220.0 {
        let max_pw = (row.w * 0.28).min(110.0);
        let prov_shown = truncate_end(frame, item.provider_str(), app.fonts.ui_small, max_pw);
        let pw = frame.measure(font_small, &prov_shown).ceil();
        ui_text_small(
            frame,
            app,
            right_edge - pw,
            row,
            &prov_shown,
            p.text_dim,
            clip,
        );
        right_edge = right_edge - pw - 10.0;
    }

    // 5. 模型名称（x + 47，与分组标题文字严格左对齐）+ 活跃模型「当前」胶囊
    let name_x = row.x + 47.0;
    let tag_reserve = if item.active { 42.0 } else { 0.0 };
    let max_name_w = (right_edge - name_x - tag_reserve).max(24.0);
    let name_shown = truncate_end(frame, item.display_label(), app.fonts.ui, max_name_w);
    let name_col = if hidden { p.text_dim } else { p.text };
    ui_text(frame, app, name_x, row, &name_shown, name_col, clip);

    if item.active {
        let nw = frame.measure(Font::ui(app.fonts.ui), &name_shown);
        let pill_x = name_x + nw + 6.0;
        if pill_x + 32.0 <= right_edge + 4.0 {
            ui::draw_pill_badge(
                app,
                frame,
                pill_x,
                cy,
                "当前",
                ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.22 } else { 0.12 }),
                None,
                p.accent,
                clip,
            );
        }
    }

    // 6. 注册非重叠命中热区：行主体用于切换模型，右侧勾选按钮用于控制显隐
    app.hits.agent.push(body_r.intersect(clip), row_hit);
    app.hits.agent.push(check_r.intersect(clip), check_hit);
}
