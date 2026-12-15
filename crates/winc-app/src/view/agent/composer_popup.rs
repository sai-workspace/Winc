//! 【Winc Agent】【输入台补全浮窗】绘制 `/` 命令、`#` 技能与 `@` 文件三触发符候选浮窗，
//! 与模型/权限锚定浮层保持统一的 14px 圆角卡、10px 中性选中胶囊与右对齐命令提示。

use cpui_render::{Font, Frame, Rect};

use super::icons as agent_icons;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{draw_card, draw_file_icon, truncate_end, ui_text_small};

/// 在输入台正上方绘制 Synara 风格 `/` `#` `@` 补全候选浮窗。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel`: 主工作区矩形
/// - `composer_rect`: 底部输入台矩形
pub(super) fn draw_completion_popup(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel: Rect,
    composer_rect: Rect,
) {
    let Some(menu) = app.agent.completion_menu.as_ref() else {
        app.hits.agent.completion_card = None;
        return;
    };
    if menu.items.is_empty() {
        app.hits.agent.completion_card = None;
        return;
    }

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let (col_x, col_w) = ui::column_span(app, panel, 14.0);
    let visible = menu.items.len().min(8);
    let row_h = 30.0;
    let header_h = 26.0;
    let card_h = header_h + visible as f32 * row_h + 10.0;
    let min_top = panel.y + 42.0;
    let (card_x, card_y, card_w) = if app.agent.history_edit.is_some()
        && let Some(edit_card) = app.hits.agent.history_edit_card
    {
        let w = edit_card.w.clamp(180.0, 560.0);
        let y = if edit_card.y - min_top >= card_h + 4.0 {
            edit_card.y - card_h - 4.0
        } else {
            (edit_card.bottom() + 4.0).min((panel.bottom() - card_h - 8.0).max(min_top))
        };
        (edit_card.x, y, w)
    } else {
        let w = col_w.clamp(180.0, 560.0);
        let y = (composer_rect.y - card_h - 4.0).max(min_top);
        (col_x, y, w)
    };
    let card = Rect::new(card_x, card_y, card_w, card_h);

    draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
    app.hits.agent.completion_card = Some(card);

    let head = Rect::new(card.x + 14.0, card.y + 5.0, card.w - 28.0, 20.0);
    let is_external = crate::app::agent::external_completion::is_external_completion_menu(menu);
    let kind_lbl = match menu.kind {
        winc_agent::completion::CompletionKind::Command => "内置命令",
        winc_agent::completion::CompletionKind::Skill => "技能",
        winc_agent::completion::CompletionKind::File if is_external => "外部文件",
        winc_agent::completion::CompletionKind::File => "工作区文件",
    };
    let selected = app
        .agent
        .completion_selected
        .min(menu.items.len().saturating_sub(1));
    let head_lbl = if menu.items.len() > visible {
        format!("{kind_lbl} · {}/{}", selected + 1, menu.items.len())
    } else {
        kind_lbl.to_owned()
    };
    ui_text_small(frame, app, head.x, head, &head_lbl, p.text_dim, card);
    ui::draw_keycap_pill(app, frame, head.right(), head.y + 10.0, "Tab / Enter", card);

    let scroll = selected.saturating_sub(visible.saturating_sub(1));
    let items: Vec<(String, String, bool)> = menu
        .items
        .iter()
        .skip(scroll)
        .take(visible)
        .map(|it| {
            (
                it.label.clone(),
                it.description.clone(),
                crate::app::agent::external_completion::is_directory_completion_item(it),
            )
        })
        .collect();
    let kind = menu.kind;

    let mut y = card.y + header_h + 2.0;
    for (offset, (label, detail, is_dir)) in items.iter().enumerate() {
        let idx = scroll + offset;
        let row = Rect::new(card.x + 6.0, y, card.w - 12.0, row_h - 2.0);
        let hit = AgentHit::CompletionItem(idx);
        let is_sel = idx == selected;
        if is_sel {
            frame.rect_clipped(
                row,
                RADIUS_ROW + 4.0,
                ui::neutral_selected(p, p.popup_bg),
                card,
            );
        } else if hover == Some(hit) {
            frame.rect_clipped(row, RADIUS_ROW + 4.0, p.hover, card);
        }

        let rcy = row.y + row.h / 2.0;
        let icon_col = if is_sel { p.text } else { p.text_dim };
        let text_start = match kind {
            winc_agent::completion::CompletionKind::Command => {
                agent_icons::slash_mark(frame, (row.x + 13.0, rcy), icon_col, row);
                row.x + 24.0
            }
            winc_agent::completion::CompletionKind::Skill => {
                agent_icons::book_skill(frame, (row.x + 13.0, rcy), icon_col, row);
                row.x + 24.0
            }
            winc_agent::completion::CompletionKind::File if *is_dir => {
                icons::folder_small(frame, (row.x + 15.0, rcy), icon_col, row);
                row.x + 26.0
            }
            winc_agent::completion::CompletionKind::File => {
                draw_file_icon(frame, p, (row.x + 10.0, rcy), label, row) + 6.0
            }
        };

        let mut right_edge = row.right() - 10.0;
        if kind == winc_agent::completion::CompletionKind::Command && row.w >= 260.0 {
            let hint_w = frame.measure(Font::ui(app.fonts.ui_small), label);
            let hx = right_edge - hint_w;
            if hx > text_start + 90.0 {
                ui_text_small(frame, app, hx, row, label, p.text_dim, row);
                right_edge = hx - 12.0;
            }
        }

        let display_name = if kind == winc_agent::completion::CompletionKind::Command {
            label.trim_start_matches('/')
        } else {
            label.as_str()
        };
        let lw = frame.measure(Font::ui(app.fonts.ui_small), display_name);
        ui_text_small(frame, app, text_start, row, display_name, p.text, row);

        if !detail.is_empty() {
            let dx = text_start + lw + 10.0;
            let dw = (right_edge - dx).max(0.0);
            if dw > 24.0 {
                let det = truncate_end(frame, detail, app.fonts.ui_small, dw);
                ui_text_small(frame, app, dx, row, &det, p.text_dim, row);
            }
        }
        app.hits.agent.push(row, hit);
        y += row_h;
    }
}
