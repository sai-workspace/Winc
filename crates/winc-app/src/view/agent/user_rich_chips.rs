//! 【Winc Agent】【用户气泡语义胶囊绘制器】
//! 专职负责渲染 `@file` / 选区胶囊、`#skill` 胶囊、`[LSP 诊断]` 胶囊及折叠态 `+N 项` 溢出胶囊，
//! 与 `user_rich.rs` 排版引擎解耦，确保单文件职责单一且控制在合理行数内。

use cpui_render::{Color, Font, Frame, Rect};

use super::ui;
use crate::app::App;
use crate::app::agent::AgentHit;
use crate::theme::Palette;
use crate::view::{draw_file_icon, truncate_end, ui_text_small};
use crate::icons;

/// 返回 `#skill` 胶囊在浅/深色主题下统一的克制紫罗兰主色。
pub(super) fn skill_tint_color(p: &Palette) -> Color {
    if p.dark {
        Color::hex(0xA78BFA)
    } else {
        Color::hex(0x7C3AED)
    }
}

/// 绘制单个可点击的 `@file` / 选区胶囊（含原生文件类型 SVG 图标、可选行号着色与点击跳转热区）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_file_chip(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    surface: Color,
    label: &str,
    line_suffix: Option<&str>,
    path: &str,
    line_no: Option<usize>,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let file_idx = app.hits.agent.file_targets.len();
    app.hits.agent.file_targets.push((path.to_owned(), line_no));
    let hit = AgentHit::ToolOpenFile(file_idx);
    let hov = hover == Some(hit);

    let bg = ui::tinted_surface(
        surface,
        p.accent,
        if hov {
            if p.dark { 0.24 } else { 0.15 }
        } else if p.dark {
            0.15
        } else {
            0.09
        },
    );
    let bd = if hov {
        p.accent
    } else {
        ui::tinted_surface(surface, p.accent, if p.dark { 0.34 } else { 0.24 })
    };
    ui::draw_bordered_card(frame, rect, 6.0, bd, bg, clip);

    let inner_clip = rect.intersect(clip);
    let cy = rect.y + rect.h / 2.0;
    let tx = draw_file_icon(frame, p, (rect.x + 6.0, cy), path, inner_clip) + 4.0;
    let font = Font::ui(app.fonts.ui_small);
    let suf_w = line_suffix.map_or(0.0, |s| frame.measure(font, s));
    let name_room = (rect.right() - 6.0 - tx - suf_w).max(12.0);
    let shown_name = truncate_end(frame, label, app.fonts.ui_small, name_room);
    let after_name = ui_text_small(
        frame,
        app,
        tx,
        rect,
        &shown_name,
        if hov { p.accent } else { p.text },
        inner_clip,
    );
    if let Some(suf) = line_suffix
        && after_name + 4.0 < rect.right()
    {
        ui_text_small(frame, app, after_name, rect, suf, p.accent, inner_clip);
    }
    app.hits.agent.push(inner_clip, hit);
}

/// 绘制单个 `#skill` 语义胶囊（紫罗兰柔色底 + `icons::sparkle` 图标）。
pub(super) fn draw_skill_chip(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    surface: Color,
    name: &str,
    clip: Rect,
) {
    let p = &*app.palette;
    let tint = skill_tint_color(p);
    let bg = ui::tinted_surface(surface, tint, if p.dark { 0.18 } else { 0.10 });
    let bd = ui::tinted_surface(surface, tint, if p.dark { 0.38 } else { 0.26 });
    ui::draw_bordered_card(frame, rect, 6.0, bd, bg, clip);

    let inner_clip = rect.intersect(clip);
    let cy = rect.y + rect.h / 2.0;
    icons::sparkle(frame, (rect.x + 11.0, cy), tint, inner_clip);
    let tx = rect.x + 20.0;
    let shown = truncate_end(frame, name, app.fonts.ui_small, (rect.right() - 6.0 - tx).max(12.0));
    ui_text_small(frame, app, tx, rect, &shown, tint, inner_clip);
}

/// 绘制单个 `[LSP 诊断]` 语义胶囊（警示色柔底 + `icons::warning` 图标）。
pub(super) fn draw_diagnostics_chip(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    surface: Color,
    label: &str,
    clip: Rect,
) {
    let p = &*app.palette;
    let bg = ui::tinted_surface(surface, p.warning, if p.dark { 0.17 } else { 0.10 });
    let bd = ui::tinted_surface(surface, p.warning, if p.dark { 0.36 } else { 0.26 });
    ui::draw_bordered_card(frame, rect, 6.0, bd, bg, clip);

    let inner_clip = rect.intersect(clip);
    let cy = rect.y + rect.h / 2.0;
    icons::warning(frame, (rect.x + 11.0, cy), p.warning, inner_clip);
    let tx = rect.x + 20.0;
    let shown = truncate_end(frame, label, app.fonts.ui_small, (rect.right() - 6.0 - tx).max(12.0));
    ui_text_small(frame, app, tx, rect, &shown, p.warning, inner_clip);
}

/// 绘制折叠态顶部附件胶囊末尾的 `+N 项` 可点击提示胶囊（点击展开整个气泡）。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_more_attach_chip(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    count: usize,
    entry_id: u64,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hit = AgentHit::UserBubbleToggle(entry_id);
    let hov = hover == Some(hit);
    let chip_fill = if hov {
        ui::tinted_surface(ui::elevated_surface(p), p.accent, if p.dark { 0.18 } else { 0.10 })
    } else {
        ui::elevated_surface(p)
    };
    ui::draw_bordered_card(
        frame,
        rect,
        6.0,
        if hov { p.accent } else { ui::hairline(p) },
        chip_fill,
        clip,
    );
    let lbl = format!("+{count} 项");
    ui_text_small(
        frame,
        app,
        rect.x + 7.0,
        rect,
        &lbl,
        if hov { p.accent } else { p.text_muted },
        rect.intersect(clip),
    );
    app.hits.agent.push(rect.intersect(clip), hit);
}
