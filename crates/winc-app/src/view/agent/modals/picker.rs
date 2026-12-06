//! 【Winc Agent】【锚定下拉选择浮层】参考 Synara 输入台与顶栏轻量 Popover 设计：
//! - 模型、思考深度、权限模式、后端与会话切换全部就地锚定在对应触发按钮上方/下方弹出；
//! - 无全屏暗色遮罩，与 `/` 补全浮窗保持统一 14px 圆角卡、柔和投影、10px 中性选中胶囊；
//! - 高度随候选条目自适应贴合，仅在模型/会话或长列表时展示内联搜索框，短列表极简呈现。

use cpui_render::{Frame, Rect};

use crate::app::agent::modals::AgentPickerState;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::layout::scrollbar_thumb;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::ui;
use crate::view::{draw_bar_field, draw_card, field_box, truncate_end, ui_text, ui_text_small};

/// 绘制紧贴触发控件的 Synara 风格下拉选择浮层（自动定位、自适配高度与防越界钳位）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
pub(super) fn draw_anchored(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Picker(picker) = &mut modal {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        let hover = match app.pointer.hover {
            Hover::Agent(h) => Some(h),
            _ => None,
        };

        // 1. 依据内容与筛选结果计算紧凑浮层尺寸
        let filtered = picker.filtered_indices();
        let has_search = picker.shows_search();
        let has_detail = picker.items.iter().any(|it| !it.detail.trim().is_empty());
        let row_h: f32 = if has_detail { 40.0 } else { 30.0 };
        let max_rows = if has_search { 7 } else { 6 };
        let visible_rows = filtered.len().clamp(1, max_rows);

        let header_h = 26.0;
        let search_h = if has_search { 34.0 } else { 0.0 };
        let list_h = if filtered.is_empty() {
            34.0
        } else {
            visible_rows as f32 * row_h
        };
        let win = app.layout.window;
        let main = app.hits.agent.main_area;
        let target_w = preferred_popover_width(picker);
        let panel_cap = if main.w >= 220.0 {
            main.w - 16.0
        } else {
            win.w - 20.0
        };
        let card_w = target_w.min(panel_cap.min(win.w - 20.0).max(180.0));
        let card_h = (header_h + search_h + list_h + 12.0).min((win.h - 24.0).max(120.0));

        // 2. 按对应触发控件锚点计算弹出坐标并钳位至工作区/窗口可视边界
        let card = compute_popover_rect(app, picker.kind, card_w, card_h);
        draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
        app.hits.agent.modal_card = Some(card);

        // 3. 顶部静谧标题行（与 `/` 补全浮窗同款视觉语言：左侧标题/进度，右侧键帽提示）
        let head = Rect::new(card.x + 12.0, card.y + 5.0, (card.w - 24.0).max(40.0), 20.0);
        let short_title = compact_picker_title(picker.kind, &picker.title);
        let sel_idx = if filtered.is_empty() {
            0
        } else {
            picker.selected.min(filtered.len() - 1)
        };
        let head_lbl = if filtered.len() > visible_rows {
            format!("{short_title} · {}/{}", sel_idx + 1, filtered.len())
        } else {
            short_title.to_owned()
        };
        ui_text_small(frame, app, head.x, head, &head_lbl, p.text_dim, card);
        ui::draw_keycap_pill(app, frame, head.right(), head.y + 10.0, "Enter", card);

        // 4. 长列表/模型/会话浮层内联搜索输入框
        let mut cursor_y = card.y + header_h + 2.0;
        if has_search {
            let filter_r = Rect::new(card.x + 10.0, cursor_y, (card.w - 20.0).max(60.0), 27.0);
            let focused = app.focus == Focus::AgentModal;
            field_box(app, frame, filter_r, p.popup_bg, focused, false);
            icons::search(
                frame,
                (filter_r.x + 13.0, filter_r.y + 13.5),
                0.82,
                p.text_dim,
                filter_r,
            );
            let ph = search_placeholder(picker.kind);
            let caret = draw_bar_field(
                app,
                frame,
                Rect::new(
                    filter_r.x + 25.0,
                    filter_r.y,
                    (filter_r.w - 33.0).max(20.0),
                    filter_r.h,
                ),
                &mut picker.filter,
                ph,
                focused,
            );
            if focused {
                app.ime.cursor = caret;
            }
            cursor_y = filter_r.bottom() + 6.0;
        }

        // 5. 候选项列表（中性 10px 选中胶囊 + 当前项勾标 + 极细滚动条）
        let list = Rect::new(
            card.x + 6.0,
            cursor_y,
            (card.w - 12.0).max(40.0),
            (card.bottom() - cursor_y - 6.0).max(26.0),
        );
        if filtered.is_empty() {
            picker.selected = 0;
            ui_text_small(
                frame,
                app,
                list.x + 8.0,
                Rect::new(list.x, list.y + 4.0, list.w, 22.0),
                "未找到匹配项",
                p.text_dim,
                list,
            );
        } else {
            picker.selected = picker.selected.min(filtered.len() - 1);
            let visible_cap = (list.h / row_h).floor().max(1.0) as usize;
            let start = picker.selected.saturating_sub(visible_cap.saturating_sub(1));
            let has_bar = filtered.len() > visible_cap;
            let row_w = (list.w - if has_bar { 7.0 } else { 0.0 }).max(40.0);

            let mut y = list.y;
            for (pos, &orig_idx) in filtered.iter().enumerate().skip(start).take(visible_cap) {
                let item = &picker.items[orig_idx];
                let row = Rect::new(list.x, y, row_w, row_h - 2.0);
                let hit = AgentHit::PickerItem(pos);
                let is_sel = pos == picker.selected;
                if is_sel {
                    frame.rect_clipped(
                        row,
                        RADIUS_ROW + 4.0,
                        ui::neutral_selected(p, p.popup_bg),
                        list,
                    );
                } else if hover == Some(hit) {
                    frame.rect_clipped(row, RADIUS_ROW + 4.0, p.hover, list);
                }

                let mut right_edge = row.right() - 10.0;
                if item.active {
                    icons::done(frame, (right_edge - 6.0, row.y + row.h / 2.0), p.accent, row);
                    right_edge -= 20.0;
                }
                if !item.badge.is_empty() {
                    let bw = ui::measure_pill_w(app, frame, &item.badge);
                    ui::draw_pill_badge(
                        app,
                        frame,
                        right_edge - bw,
                        row.y + row.h / 2.0,
                        &item.badge,
                        ui::soft_surface(p),
                        Some(ui::soft_divider(p)),
                        p.text_muted,
                        row,
                    );
                    right_edge = right_edge - bw - 8.0;
                }

                let text_w = (right_edge - row.x - 10.0).max(30.0);
                let lbl = truncate_end(frame, &item.label, app.fonts.ui_small, text_w);
                if item.detail.is_empty() {
                    ui_text_small(frame, app, row.x + 10.0, row, &lbl, p.text, row);
                } else {
                    let lbl_ui = truncate_end(frame, &item.label, app.fonts.ui, text_w);
                    ui_text(
                        frame,
                        app,
                        row.x + 10.0,
                        Rect::new(row.x, row.y + 3.0, row.w, 18.0),
                        &lbl_ui,
                        p.text,
                        row,
                    );
                    let det = truncate_end(frame, &item.detail, app.fonts.ui_small, text_w);
                    ui_text_small(
                        frame,
                        app,
                        row.x + 10.0,
                        Rect::new(row.x, row.y + 20.0, row.w, 15.0),
                        &det,
                        p.text_dim,
                        row,
                    );
                }

                app.hits.agent.push(row, hit);
                y += row_h;
            }
            if has_bar && list.h > 26.0 {
                let track = Rect::new(
                    list.right() - SCROLLBAR_THUMB,
                    list.y + 2.0,
                    SCROLLBAR_THUMB,
                    (list.h - 4.0).max(0.0),
                );
                if let Some(thumb) =
                    scrollbar_thumb(track, start as f32 * row_h, filtered.len() as f32 * row_h)
                {
                    frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, p.scrollbar, list);
                }
            }
        }
    }
    app.agent.modal = Some(modal);
}

/// 根据选择器类型返回贴合内容密度的建议浮层宽度。
fn preferred_popover_width(picker: &AgentPickerState) -> f32 {
    match picker.kind {
        AgentPickerKind::Effort => 216.0,
        AgentPickerKind::Mode => 272.0,
        AgentPickerKind::Backend => 286.0,
        AgentPickerKind::Model => 332.0,
        AgentPickerKind::Session => 340.0,
    }
}

/// 返回锚定下拉浮层顶部紧凑标题（优先精简传入标题并剔除冗余斜杠括号后缀）。
fn compact_picker_title(kind: AgentPickerKind, raw_title: &str) -> &str {
    let trimmed = raw_title
        .split(" (")
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(t) = trimmed {
        return t;
    }
    match kind {
        AgentPickerKind::Model => "模型",
        AgentPickerKind::Effort => "思考深度",
        AgentPickerKind::Mode => "权限模式",
        AgentPickerKind::Backend => "执行后端",
        AgentPickerKind::Session => "切换对话",
    }
}

/// 返回搜索框简短占位提示。
fn search_placeholder(kind: AgentPickerKind) -> &'static str {
    match kind {
        AgentPickerKind::Model => "搜索模型…",
        AgentPickerKind::Session => "搜索历史对话…",
        _ => "过滤选项…",
    }
}

/// 根据对应触发按钮矩形计算锚定浮层坐标，并钳位在工作区与窗口安全范围内。
fn compute_popover_rect(app: &App, kind: AgentPickerKind, card_w: f32, card_h: f32) -> Rect {
    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    let composer = app.hits.agent.composer_card;
    let bounds = if main.w >= card_w + 12.0 { main } else { win };

    let (raw_x, raw_y) = match kind {
        AgentPickerKind::Session => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::HeaderThreadSwitcher) {
                (anchor.x, anchor.bottom() + 6.0)
            } else if main.w > 40.0 {
                (main.x + 12.0, main.y + 42.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.y + 56.0)
            }
        }
        AgentPickerKind::Mode => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickMode) {
                (anchor.x, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.x + 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
            }
        }
        AgentPickerKind::Effort => {
            if let Some(anchor) = app
                .hits
                .agent
                .hit_rect(AgentHit::ComposerPickEffort)
                .or_else(|| app.hits.agent.hit_rect(AgentHit::ComposerPickModel))
            {
                (anchor.right() - card_w, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.right() - card_w - 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
            }
        }
        AgentPickerKind::Model | AgentPickerKind::Backend => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickModel) {
                (anchor.right() - card_w, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.right() - card_w - 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
            }
        }
    };

    let min_x = (bounds.x + 8.0).max(win.x + 8.0);
    let max_x = (bounds.right() - card_w - 8.0)
        .min(win.right() - card_w - 8.0)
        .max(min_x);
    let min_y = win.y + 10.0;
    let max_y = (win.bottom() - card_h - 10.0).max(min_y);
    Rect::new(
        raw_x.clamp(min_x, max_x).round(),
        raw_y.clamp(min_y, max_y).round(),
        card_w,
        card_h,
    )
}
