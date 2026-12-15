//! 【Winc Agent】【供应商表格】按可用宽度排列配置状态、模型数和路由操作。

use crate::app::App;
use crate::app::agent::connect::ConnectModalState;
use crate::app::agent::connect::presets::{
    KeyPillStatus, classify_provider_record, key_pill_status,
};
use crate::app::agent::{AgentHit, ConnectHit};
use crate::view::agent::{icons, model_logo::draw_provider_logo_in_box, ui};
use crate::view::{truncate_end, ui_text, ui_text_small};
use cpui_render::{Font, Frame, Rect};

/// 根据行矩形返回名称、状态、数量和操作列，窄窗口将次要信息并入副标题。
fn columns(row: Rect) -> (Rect, Option<Rect>, Option<Rect>, Rect) {
    let end = row.right() - 6.0;
    let action = Rect::new(end - 74.0, row.y, 74.0, row.h);
    let count = (row.w >= 390.0).then(|| Rect::new(action.x - 70.0, row.y, 66.0, row.h));
    let status =
        (row.w >= 310.0).then(|| Rect::new(count.unwrap_or(action).x - 100.0, row.y, 96.0, row.h));
    let name = Rect::new(
        row.x + 8.0,
        row.y,
        (status.unwrap_or(action).x - row.x - 16.0).max(1.0),
        row.h,
    );
    (name, status, count, action)
}

/// 在表格首行绘制固定标题，使用与数据行一致的列宽。
pub(super) fn draw_header(app: &App, frame: &mut Frame<'_>, row: Rect) {
    let p = &*app.palette;
    let (name, status, count, _) = columns(row);
    for (col, label) in [
        (Some(name), "供应商"),
        (status, "密钥状态"),
        (count, "模型数"),
    ] {
        if let Some(rect) = col {
            ui_text_small(frame, app, rect.x, rect, label, p.text_dim, rect);
        }
    }
    frame.rect(
        Rect::new(row.x, row.bottom(), row.w, 1.0),
        ui::soft_divider(p),
    );
}

/// 按供应商原始下标绘制表格行，独立注册启用按钮，行内其他位置进入详情。
pub(super) fn draw_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    st: &ConnectModalState,
    index: usize,
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let rec = &st.snapshot.providers[index];
    let (_, name, tag) = classify_provider_record(rec);
    let (name_col, status, count, action) = columns(row);
    let cy = row.y + row.h / 2.0;
    let icon = Rect::new(name_col.x, cy - 12.0, 24.0, 24.0);
    draw_provider_logo_in_box(
        app,
        frame,
        &rec.id,
        &name,
        &rec.base_url,
        &tag,
        icon,
        17.0,
        p.text,
        icon.intersect(clip),
    );
    // 1. 密钥状态仅反映已保存的配置，不推断网络可用性
    let (label, color) = match key_pill_status(rec) {
        KeyPillStatus::Missing => ("待配置", p.warning),
        KeyPillStatus::NoKey => ("免密钥", p.text_dim),
        KeyPillStatus::Set(_) => ("已配置", p.git_added),
    };
    if let Some(rect) = status {
        icons::status_dot(frame, (rect.x + 3.0, cy), 3.0, color, clip);
        ui_text_small(frame, app, rect.x + 12.0, rect, label, p.text_muted, clip);
    }
    if let Some(rect) = count {
        ui_text_small(
            frame,
            app,
            rect.x,
            rect,
            &rec.models.len().to_string(),
            p.text_muted,
            clip,
        );
    }
    let subtitle = if status.is_none() {
        format!("{label} · {} 个模型", rec.models.len())
    } else if count.is_none() {
        format!("{} 个模型 · {}", rec.models.len(), rec.host)
    } else {
        rec.host.clone()
    };
    let x = icon.right() + 8.0;
    let width = (name_col.right() - x).max(1.0);
    let title = truncate_end(frame, &name, app.fonts.ui, width);
    let sub = truncate_end(frame, &subtitle, app.fonts.ui_small, width);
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
    // 2. 路由按钮优先于整行命中
    let active = rec.is_default_provider && app.active_agent_backend_id() == "builtin";
    let text = if active { "默认路由" } else { "启用" };
    let hit = AgentHit::Connect(ConnectHit::ActivateProvider(index));
    let width = frame.measure(Font::ui(app.fonts.ui_small), text) + 18.0;
    let button = Rect::new(action.right() - width, cy - 11.0, width, 22.0);
    let fill = if hover == Some(hit) {
        p.hover
    } else {
        p.popup_bg
    };
    ui::draw_bordered_card(frame, button, 6.0, ui::hairline(p), fill, clip);
    ui_text_small(
        frame,
        app,
        button.x + 9.0,
        button,
        text,
        p.accent,
        button.intersect(clip),
    );
    app.hits.agent.push(button.intersect(clip), hit);
}
