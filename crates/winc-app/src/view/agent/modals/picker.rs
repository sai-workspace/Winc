//! 统一可搜索高级选择器模态界面：`/model`、`/effort`、`/mode`、`/acp`、`/sessions`。

use cpui_render::{Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::agent::ui;
use crate::view::{draw_bar_field, draw_button, field_box, truncate_end, ui_text, ui_text_small};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Picker(picker) = &mut modal {
        let top_y = draw_modal_header(app, frame, card, &picker.title);
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        let hover = match app.pointer.hover {
            Hover::Agent(h) => Some(h),
            _ => None,
        };
        let body = Rect::new(
            card.x + 18.0,
            top_y,
            (card.w - 36.0).max(100.0),
            (card.bottom() - top_y - 14.0).max(80.0),
        );

        let filter_r = Rect::new(body.x, body.y, body.w, 28.0);
        let focused = app.focus == Focus::AgentModal;
        field_box(app, frame, filter_r, p.popup_bg, focused, false);
        icons::search(
            frame,
            (filter_r.x + 14.0, filter_r.y + 14.0),
            0.85,
            p.text_dim,
            filter_r,
        );
        let caret = draw_bar_field(
            app,
            frame,
            Rect::new(filter_r.x + 26.0, filter_r.y, (filter_r.w - 34.0).max(20.0), filter_r.h),
            &mut picker.filter,
            "输入关键词过滤，Enter 选中生效…",
            focused,
        );
        if focused {
            app.ime.cursor = caret;
        }

        let q = picker.filter.text().trim().to_ascii_lowercase();
        let filtered: Vec<usize> = picker
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                q.is_empty()
                    || item.label.to_ascii_lowercase().contains(&q)
                    || item.id.to_ascii_lowercase().contains(&q)
                    || item.detail.to_ascii_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();

        let list = Rect::new(
            body.x,
            filter_r.bottom() + 10.0,
            body.w,
            (body.bottom() - filter_r.bottom() - 10.0).max(40.0),
        );
        let row_h = 38.0;
        let visible_cap = (list.h / row_h).floor().max(1.0) as usize;
        let start = picker.selected.saturating_sub(visible_cap.saturating_sub(1));

        let mut y = list.y;
        for (pos, &orig_idx) in filtered.iter().enumerate().skip(start).take(visible_cap) {
            let item = &picker.items[orig_idx];
            let row = Rect::new(list.x, y, list.w, row_h - 4.0);
            let hit = AgentHit::PickerItem(pos);
            let is_sel = pos == picker.selected;
            if is_sel {
                ui::draw_bordered_card(frame, row, RADIUS_ROW, p.accent.alpha(0.45), p.selected, list);
            } else {
                draw_button(frame, p, row, list, hover == Some(hit), item.active);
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
                    p.selected_inactive,
                    Some(p.separator),
                    p.text_muted,
                    row,
                );
                right_edge = right_edge - bw - 8.0;
            }

            let text_w = (right_edge - row.x - 12.0).max(40.0);
            let lbl = truncate_end(frame, &item.label, app.fonts.ui, text_w);
            let lbl_y = if item.detail.is_empty() {
                row.y + (row.h - 20.0) / 2.0
            } else {
                row.y + 3.0
            };
            ui_text(
                frame,
                app,
                row.x + 12.0,
                Rect::new(row.x, lbl_y, row.w, 18.0),
                &lbl,
                p.text,
                row,
            );
            if !item.detail.is_empty() {
                let det = truncate_end(frame, &item.detail, app.fonts.ui_small, text_w);
                ui_text_small(
                    frame,
                    app,
                    row.x + 12.0,
                    Rect::new(row.x, row.y + 18.0, row.w, 14.0),
                    &det,
                    p.text_dim,
                    row,
                );
            }

            app.hits.agent.push(row, hit);
            y += row_h;
        }
    }
    app.agent.modal = Some(modal);
}
