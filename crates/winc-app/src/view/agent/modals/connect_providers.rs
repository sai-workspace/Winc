//! 【Winc Agent】【供应商目录】已配置供应商和可用预设共用搜索、游标和滚动视口。

use cpui_render::{Frame, Rect};

use super::draw_modal_scrollbar;
use crate::app::agent::connect::presets::PROVIDER_PRESETS;
use crate::app::agent::connect::{ConnectModalState, ProvidersView};
use crate::app::agent::{AgentHit, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::model_logo::draw_provider_logo_in_box;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, field_box, truncate_end, ui_text, ui_text_small,
};

const ROW_H: f32 = 43.0;
mod table;

/// 在主体区域绘制当前目录和搜索结果，按行裁剪点击区域。
pub(super) fn draw_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    st: &mut ConnectModalState,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    // 1. 搜索框始终可见，预设页和总览共用工具栏
    let presets = st.view == ProvidersView::AddPreset;
    let (label, action) = if presets {
        ("返回", ConnectHit::BackToList)
    } else {
        ("添加供应商", ConnectHit::OpenAddPreset)
    };
    let table = st.shows_table();
    let mut right = area.right();
    let mut actions = Vec::new();
    if !table {
        actions.push(("自定义", ConnectHit::OpenCustomEditor, ButtonRole::Normal));
    }
    if table || presets {
        actions.push((
            label,
            action,
            if presets {
                ButtonRole::Normal
            } else {
                ButtonRole::Primary
            },
        ));
    }
    for (text, hit, role) in actions {
        let w = ui::action_button_w(app, frame, text, 60.0).min(area.w * 0.28);
        let rect = Rect::new(right - w, area.y, w, 28.0);
        draw_action_button(
            app,
            frame,
            rect,
            text,
            role,
            true,
            hover == Some(AgentHit::Connect(hit)),
        );
        app.hits.agent.push(rect, AgentHit::Connect(hit));
        right = rect.x - 6.0;
    }
    let search = Rect::new(area.x, area.y, (right - area.x).max(40.0), 28.0);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
    field_box(app, frame, search, p.popup_bg, focused, false);
    icons::search(
        frame,
        (search.x + 12.0, search.y + 14.0),
        0.82,
        p.text_dim,
        search,
    );
    let caret = draw_bar_field(
        app,
        frame,
        Rect::new(search.x + 24.0, search.y, search.w - 30.0, search.h),
        &mut st.search,
        if !table {
            "搜索供应商预设…"
        } else {
            "搜索供应商、模型或地址…"
        },
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    app.hits
        .agent
        .push(search, AgentHit::Connect(ConnectHit::SearchField));

    // 2. 只在查询或键盘选择变化时调整视口，滚轮不改变选中项
    let rows = st.rows();
    st.cursor.sync(st.search.text(), rows.len());
    let mut top = search.bottom() + 8.0;
    if table {
        let header = Rect::new(area.x, top, area.w - 10.0, 26.0);
        table::draw_header(app, frame, header);
        top = header.bottom() + 3.0;
    }
    let viewport = Rect::new(area.x, top, area.w, (area.bottom() - top).max(1.0));
    let total = rows.len() as f32 * ROW_H;
    let top = st.cursor.index as f32 * ROW_H;
    st.cursor.reveal_row(&mut st.scroll, top, ROW_H, viewport.h);
    st.scroll = st.scroll.clamp(0.0, (total - viewport.h).max(0.0));
    if rows.is_empty() {
        let note = Rect::new(viewport.x, viewport.y, viewport.w, 32.0);
        ui_text_small(
            frame,
            app,
            note.x + 6.0,
            note,
            "没有匹配的供应商，按 Esc 清空搜索",
            p.text_dim,
            viewport,
        );
        return;
    }
    let width = viewport.w
        - if table || total > viewport.h {
            10.0
        } else {
            0.0
        };
    let start = (st.scroll / ROW_H) as usize;
    let end = ((st.scroll + viewport.h) / ROW_H).ceil() as usize;
    for (i, &hit) in rows.iter().enumerate().take(end).skip(start) {
        let row = Rect::new(
            viewport.x,
            viewport.y + i as f32 * ROW_H - st.scroll,
            width,
            ROW_H - 2.0,
        );
        let clip = row.intersect(viewport);
        let selected = i == st.cursor.index;
        if selected || hover == Some(AgentHit::Connect(hit)) {
            let bg = if selected {
                ui::neutral_selected(p, p.popup_bg)
            } else {
                p.hover
            };
            frame.rect_clipped(row, 6.0, bg, clip);
        }
        app.hits.agent.push(clip, AgentHit::Connect(hit));
        if let ConnectHit::EditProvider(index) = hit {
            table::draw_row(app, frame, row, clip, st, index, hover);
        } else {
            draw_entry(app, frame, row, clip, hit);
        }
    }
    if total > viewport.h {
        let track = Rect::new(
            viewport.right() - SCROLLBAR_THUMB,
            viewport.y + 2.0,
            SCROLLBAR_THUMB,
            viewport.h - 4.0,
        );
        draw_modal_scrollbar(
            app, frame, track, st.scroll, total, viewport.h, ROW_H, viewport,
        );
    }
}

/// 根据预设动作绘制名称、来源和添加提示，所有内容限制在行内。
fn draw_entry(app: &mut App, frame: &mut Frame<'_>, row: Rect, clip: Rect, hit: ConnectHit) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let cy = row.y + row.h * 0.5;
    let icon = Rect::new(row.x + 8.0, cy - 12.0, 24.0, 24.0);
    let mut right = row.right() - 8.0;
    // 1. 通过原始下标读取配置，避免将筛选后的位置误作供应商 ID
    let (name, detail, status, color) = match hit {
        ConnectHit::PickPreset(index) => {
            let preset = &PROVIDER_PRESETS[index];
            draw_provider_logo_in_box(
                app,
                frame,
                preset.id,
                preset.name,
                preset.base_url,
                preset.short_tag,
                icon,
                17.0,
                p.text,
                icon.intersect(clip),
            );
            let (status, color) = if preset.no_key {
                ("免密钥接入", p.text_muted)
            } else {
                ("添加", p.accent)
            };
            let detail = format!("{} · {}", preset.kind.badge(), preset.note);
            (preset.name.to_owned(), detail, status, color)
        }
        ConnectHit::OpenCustomEditor => {
            icons::plus(frame, (icon.x + 12.0, cy), 10.0, p.accent, clip);
            (
                "自定义供应商".into(),
                "手动填写接口地址和协议".into(),
                "添加",
                p.accent,
            )
        }
        _ => return,
    };
    // 2. 状态靠右，窄窗口优先保留名称和操作
    let x = icon.right() + 8.0;
    let status_w = frame.measure(cpui_render::Font::ui(app.fonts.ui_small), status);
    if right - x > status_w + 80.0 {
        ui_text_small(frame, app, right - status_w, row, status, color, clip);
        right -= status_w + 10.0;
    }
    let width = (right - x).max(1.0);
    let title = truncate_end(frame, &name, app.fonts.ui, width);
    let sub = truncate_end(frame, &detail, app.fonts.ui_small, width);
    ui_text(
        frame,
        app,
        x,
        Rect::new(x, row.y + 3.0, width, 18.0),
        &title,
        p.text,
        clip,
    );
    ui_text_small(
        frame,
        app,
        x,
        Rect::new(x, row.y + 22.0, width, 15.0),
        &sub,
        p.text_dim,
        clip,
    );
}
