//! 【Winc Agent】【锚定下拉选择浮层】参考 Synara 权限/会话/后端/工作区 Popover 设计：
//! - 无全屏暗色遮罩，紧贴对应触发控件弹出，宽度自动适配面板列宽不越过分隔线；
//! - 仅承担通用单列下拉选择渲染，独立 `/model` 复合浮层位于 `model_picker.rs`。

use cpui_render::{Frame, Rect};

use super::draw_modal_scrollbar;
use super::picker_chrome::{draw_session_header, draw_workspace_header};
use crate::app::agent::modals::{AgentPickerState, is_deletable_session_item};
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons;
use winc_theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::model_logo::draw_picker_item_logo;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, center, draw_action_button, draw_bar_field, draw_card, field_box, truncate_end,
    ui_text, ui_text_small,
};
use winc_i18n::t;

/// 绘制紧贴触发控件的 Synara 风格通用下拉选择浮层。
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

        let is_workspace = picker.kind == AgentPickerKind::Workspace;
        let session_picker = picker.kind == AgentPickerKind::Session;

        // 1. 按候选数计算自适应紧凑浮层高宽，并同步筛选词变化复位滚动
        let has_search = picker.shows_search();
        picker.sync_filter();
        let filtered = picker.filtered_indices();
        let has_detail = picker.items.iter().any(|it| !it.detail.trim().is_empty());
        let row_h: f32 = if has_detail { 38.0 } else { 30.0 };
        let max_rows = if has_search { 7 } else { 6 };
        let visible_rows = filtered.len().clamp(1, max_rows);

        let top_bar_h = if is_workspace || session_picker {
            32.0
        } else {
            28.0
        };
        let search_h = if has_search { 33.0 } else { 0.0 };
        let list_h = if filtered.is_empty() {
            34.0
        } else {
            visible_rows as f32 * row_h
        };

        let win = app.layout.window;
        let target_w = preferred_popover_width(picker);
        let card_w = target_w.min((win.w - 20.0).max(180.0));
        let card_h = (top_bar_h + search_h + list_h + 6.0).min((win.h - 24.0).max(120.0));

        // 2. 计算锚定坐标并绘制无全屏黑幕的浮起卡片
        let card = compute_popover_rect(app, picker.kind, card_w, card_h);
        draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
        app.hits.agent.modal_card = Some(card);

        // 3. 浮层标题行
        let mut cursor_y = if is_workspace {
            draw_workspace_header(app, frame, card, filtered.len(), visible_rows, hover)
        } else {
            let head = Rect::new(
                card.x + 12.0,
                card.y + if session_picker { 4.0 } else { 5.0 },
                (card.w - 24.0).max(40.0),
                if session_picker { 24.0 } else { 20.0 },
            );
            let short_title = compact_picker_title(picker.kind, &picker.title);
            let selected_count = picker.selected_session_ids.len();
            let head_lbl = if filtered.len() > visible_rows {
                format!("{short_title} · {} 项", filtered.len())
            } else {
                short_title.to_owned()
            };
            if session_picker && selected_count > 0 {
                let bulk_hit = AgentHit::PickerDeleteSelected;
                let bulk_rect = Rect::new(head.right() - 78.0, head.y, 70.0, head.h);
                let selected_lbl = t!("agent-session-selected-count", count = selected_count);
                let title_r = Rect::new(
                    head.x,
                    head.y,
                    (bulk_rect.x - head.x - 6.0).max(40.0),
                    head.h,
                );
                let selected_lbl =
                    truncate_end(frame, &selected_lbl, app.fonts.ui_small, title_r.w);
                ui_text_small(
                    frame,
                    app,
                    title_r.x,
                    title_r,
                    &selected_lbl,
                    p.text_dim,
                    title_r,
                );
                let bulk_hover = hover == Some(bulk_hit)
                    && bulk_rect.contains(app.mouse_position().0, app.mouse_position().1);
                draw_action_button(
                    app,
                    frame,
                    bulk_rect,
                    t!("agent-session-delete-selected"),
                    ButtonRole::Normal,
                    true,
                    bulk_hover,
                );
                app.hits.agent.push(bulk_rect, bulk_hit);
            } else if session_picker {
                draw_session_header(app, frame, head, &head_lbl, hover);
            } else {
                let title_r = Rect::new(head.x, head.y, (head.w - 34.0).max(40.0), head.h);
                ui_text_small(frame, app, title_r.x, title_r, &head_lbl, p.text_dim, card);
                ui::draw_keycap_pill(app, frame, head.right(), head.y + 10.0, "Enter", card);
            }
            card.y + top_bar_h
        };

        // 4. 内联搜索栏（会话 / 超 6 项列表显示）
        if has_search {
            let filter_r = Rect::new(card.x + 10.0, cursor_y, (card.w - 20.0).max(60.0), 27.0);
            let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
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
            app.hits.agent.push(filter_r, AgentHit::PickerSearchField);
            cursor_y = filter_r.bottom() + 6.0;
        }

        // 5. 候选项列表（连续内容滚动 + 视口裁剪 + 极细滚动条，滚动内容不切换选中项）
        let list_bottom = card.bottom() - 6.0;
        let list = Rect::new(
            card.x + 6.0,
            cursor_y,
            (card.w - 12.0).max(40.0),
            (list_bottom - cursor_y).max(26.0),
        );
        if filtered.is_empty() {
            picker.selected = 0;
            picker.scroll = 0.0;
            picker.max_scroll = 0.0;
            picker.reveal_selected = false;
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
            let total_h = filtered.len() as f32 * row_h;
            let max_scroll = (total_h - list.h).max(0.0);
            picker.max_scroll = max_scroll;
            if picker.reveal_selected {
                let sel_top = picker.selected as f32 * row_h;
                let sel_bottom = sel_top + row_h;
                if sel_top < picker.scroll {
                    picker.scroll = sel_top;
                } else if sel_bottom > picker.scroll + list.h {
                    picker.scroll = (sel_bottom - list.h).max(0.0);
                }
                picker.reveal_selected = false;
            }
            picker.scroll = picker.scroll.clamp(0.0, max_scroll);
            let has_bar = max_scroll > 0.5;
            let row_w = (list.w - if has_bar { 7.0 } else { 0.0 }).max(40.0);
            let radius = RADIUS_ROW + 4.0;

            let first_pos = (picker.scroll / row_h).floor().max(0.0) as usize;
            let end_pos = (((picker.scroll + list.h) / row_h).ceil().max(0.0) as usize)
                .min(filtered.len());
            for (pos, &orig_idx) in filtered
                .iter()
                .enumerate()
                .take(end_pos)
                .skip(first_pos)
            {
                let item = &picker.items[orig_idx];
                let row_y = list.y + pos as f32 * row_h - picker.scroll;
                let row = Rect::new(list.x, row_y, row_w, row_h - 2.0);
                let row_clip = row.intersect(list);
                if row_clip.w <= 0.5 || row_clip.h <= 0.5 {
                    continue;
                }
                let hit = AgentHit::PickerItem(pos);
                let close_hit = AgentHit::PickerItemClose(pos);
                let delete_hit = AgentHit::PickerItemDelete(pos);
                let select_hit = AgentHit::PickerItemSelect(pos);
                let is_sel = pos == picker.selected;
                let can_delete = is_deletable_session_item(picker.kind, item);
                let is_batch_selected = picker.selected_session_ids.contains(&item.id);
                let row_hov = hover == Some(hit)
                    || hover == Some(close_hit)
                    || hover == Some(delete_hit)
                    || hover == Some(select_hit);
                if is_sel {
                    frame.rect_clipped(
                        row,
                        radius,
                        ui::neutral_selected(p, p.popup_bg),
                        row_clip,
                    );
                } else if row_hov {
                    frame.rect_clipped(row, radius, p.hover, row_clip);
                }

                // 先压入裁剪后的整行命中区，再按需压入右侧关闭按钮，确保逆序命中测试优先命中关闭键
                app.hits.agent.push(row_clip, hit);

                // 1. 【Winc Agent】【会话批量删除】历史行显示独立勾选框，点击后不切换会话
                if can_delete {
                    let select_r = Rect::new(
                        row.x + 8.0,
                        row.y + (row.h - 16.0) / 2.0,
                        16.0,
                        16.0,
                    );
                    let select_clip = select_r.intersect(row_clip);
                    let fill = if is_batch_selected {
                        p.accent
                    } else {
                        ui::composer_surface(p)
                    };
                    let border = if is_batch_selected {
                        p.accent
                    } else {
                        ui::hairline(p)
                    };
                    ui::draw_bordered_card(frame, select_r, 4.0, border, fill, row_clip);
                    if is_batch_selected {
                        icons::done(frame, center(select_r), p.popup_bg, row_clip);
                    }
                    if select_clip.w > 0.5 && select_clip.h > 0.5 {
                        app.hits.agent.push(select_clip, select_hit);
                    }
                }

                let mut right_edge = row.right() - 10.0;
                // 历史会话行右侧常驻删除按钮，点击后经统一确认框删除本地会话
                if can_delete {
                    let delete_r = Rect::new(
                        right_edge - 16.0,
                        row.y + (row.h - 16.0) / 2.0,
                        16.0,
                        16.0,
                    );
                    let delete_clip = delete_r.intersect(row_clip);
                    let delete_hov = hover == Some(delete_hit);
                    if delete_hov {
                        frame.rect_clipped(delete_r, 4.0, p.hover, row_clip);
                    }
                    icons::trash(
                        frame,
                        center(delete_r),
                        if delete_hov { p.text } else { p.text_dim },
                        row_clip,
                    );
                    if delete_clip.w > 0.5 && delete_clip.h > 0.5 {
                        app.hits.agent.push(delete_clip, delete_hit);
                    }
                    right_edge = delete_r.x - 6.0;
                }
                let can_close = picker.kind == AgentPickerKind::Session
                    && item.id.starts_with("tab|")
                    && (row_hov || is_sel || item.active);
                if can_close {
                    let close_r = Rect::new(
                        right_edge - 16.0,
                        row.y + (row.h - 16.0) / 2.0,
                        16.0,
                        16.0,
                    );
                    let close_clip = close_r.intersect(row_clip);
                    let close_hov = hover == Some(close_hit);
                    if close_hov {
                        frame.rect_clipped(close_r, 4.0, p.hover, row_clip);
                    }
                    icons::close(
                        frame,
                        center(close_r),
                        5.2,
                        if close_hov { p.text } else { p.text_dim },
                        row_clip,
                    );
                    if close_clip.w > 0.5 && close_clip.h > 0.5 {
                        app.hits.agent.push(close_clip, close_hit);
                    }
                    right_edge = close_r.x - 6.0;
                }
                if item.active {
                    icons::done(
                        frame,
                        (right_edge - 6.0, row.y + row.h / 2.0),
                        p.accent,
                        row_clip,
                    );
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
                        row_clip,
                    );
                    right_edge = right_edge - bw - 8.0;
                }

                let has_logo = picker.kind == AgentPickerKind::Backend;
                let text_x = if has_logo {
                    let logo_col = if item.active || is_sel || row_hov {
                        p.text
                    } else {
                        p.text_muted
                    };
                    draw_picker_item_logo(
                        app,
                        frame,
                        picker.kind,
                        &item.id,
                        &item.label,
                        (row.x + 17.5, row.y + row.h / 2.0),
                        logo_col,
                        row_clip,
                    );
                    row.x + 30.0
                } else if picker.kind == AgentPickerKind::Session {
                    row.x + 31.0
                } else {
                    row.x + 10.0
                };

                let text_w = (right_edge - text_x).max(30.0);
                let lbl = truncate_end(frame, &item.label, app.fonts.ui_small, text_w);
                if item.detail.is_empty() {
                    ui_text_small(frame, app, text_x, row, &lbl, p.text, row_clip);
                } else {
                    let lbl_ui = truncate_end(frame, &item.label, app.fonts.ui, text_w);
                    ui_text(
                        frame,
                        app,
                        text_x,
                        Rect::new(text_x, row.y + 2.0, text_w, 18.0),
                        &lbl_ui,
                        p.text,
                        row_clip,
                    );
                    let det = truncate_end(frame, &item.detail, app.fonts.ui_small, text_w);
                    ui_text_small(
                        frame,
                        app,
                        text_x,
                        Rect::new(text_x, row.y + 19.0, text_w, 15.0),
                        &det,
                        p.text_dim,
                        row_clip,
                    );
                }
            }
            if has_bar && list.h > 26.0 {
                let track = Rect::new(
                    list.right() - SCROLLBAR_THUMB,
                    list.y + 2.0,
                    SCROLLBAR_THUMB,
                    (list.h - 4.0).max(0.0),
                );
                draw_modal_scrollbar(
                    app,
                    frame,
                    track,
                    picker.scroll,
                    total_h,
                    list.h,
                    0.0,
                    list,
                );
            }
        }
    }
    app.agent.modal = Some(modal);
}

/// 根据选择器类型返回贴合内容密度的建议浮层宽度。
fn preferred_popover_width(picker: &AgentPickerState) -> f32 {
    match picker.kind {
        AgentPickerKind::Effort => 216.0,
        AgentPickerKind::Width => 190.0,
        AgentPickerKind::Mode => 272.0,
        AgentPickerKind::Backend | AgentPickerKind::Prediction => 316.0,
        AgentPickerKind::Workspace => 316.0,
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
        AgentPickerKind::Width => "显示宽度",
        AgentPickerKind::Effort => "思考深度",
        AgentPickerKind::Prediction => "输入预测模型",
        AgentPickerKind::Mode => "权限模式",
        AgentPickerKind::Backend => "执行后端",
        AgentPickerKind::Session => t!("agent-session-switch"),
        AgentPickerKind::Workspace => "工作区 · 新建对话",
    }
}

/// 返回搜索框简短占位提示。
fn search_placeholder(kind: AgentPickerKind) -> &'static str {
    match kind {
        AgentPickerKind::Session => "搜索历史对话…",
        AgentPickerKind::Workspace => "搜索工作区…",
        AgentPickerKind::Prediction => "搜索模型或供应商…",
        _ => "过滤选项…",
    }
}

/// 根据对应触发按钮矩形计算锚定浮层坐标，并钳位在工作区与窗口安全范围内。
fn compute_popover_rect(app: &App, kind: AgentPickerKind, card_w: f32, card_h: f32) -> Rect {
    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    let composer = app.hits.agent.composer_card;
    let bounds = if main.w >= card_w + 16.0 { main } else { win };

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
        AgentPickerKind::Mode | AgentPickerKind::Width => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickMode) {
                (anchor.x, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.x + 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
            }
        }
        AgentPickerKind::Workspace => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickWorkspace) {
                (anchor.x, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.x + 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 110.0)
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
        AgentPickerKind::Backend | AgentPickerKind::Prediction => {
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
