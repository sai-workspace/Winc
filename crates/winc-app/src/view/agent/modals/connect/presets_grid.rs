//! 【Winc Agent】【Magpie 风格分类预设选择页】对应 Magpie `#addSheet`：
//! - 顶部工具栏：左侧「‹ 已添加 (N)」返回胶囊（已有配置时显示）+ 搜索框 + 右侧「+ 自定义」；
//! - 主体：按「模型厂商 / 聚合中转 / 本机服务」三类组织的响应式多列瓷砖网格；
//! - 已接入预设在名称右侧显示绿色状态点（`.have`），点击可直接打开编辑；无匹配时提供一键新建自定义入口。

use cpui_render::{Font, Frame, Rect};

use super::super::draw_modal_scrollbar;
use crate::app::agent::connect::presets::PROVIDER_PRESETS;
use crate::app::agent::connect::{ConnectModalState, PresetSection};
use crate::app::agent::{AgentHit, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::icons as agent_icons;
use crate::view::agent::model_logo::draw_provider_icon;
use crate::view::agent::ui;
use crate::view::workspace::panel::over;
use crate::view::{draw_bar_field, truncate_end, ui_text_small};

const TILE_H: f32 = 33.0;
const TILE_COL_GAP: f32 = 8.0;
const TILE_ROW_GAP: f32 = 3.0;
const SECTION_HEAD_H: f32 = 20.0;
const SECTION_GAP: f32 = 9.0;

/// 单个预设瓷砖在滚动内容坐标系内的布局条目。
struct PlacedTile {
    /// 对应键盘线性列表 `st.rows()` 中的位置。
    row_pos: usize,
    /// 对应 `PROVIDER_PRESETS` 数组下标。
    preset_idx: usize,
    /// 相对滚动内容原点的矩形。
    rect: Rect,
}

/// 单个分类区块在滚动内容坐标系内的布局信息。
struct PlacedSection {
    title: &'static str,
    subtitle: &'static str,
    count: usize,
    header_y: f32,
    tiles: Vec<PlacedTile>,
}

/// 【供应商目录】【绘制分类预设网格页】渲染顶部工具栏与三分类响应式瓷砖网格。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 可绘制主体区域
/// - `st`: 本地供应商状态机
pub(super) fn draw_presets_sheet(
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
    let (mx, my) = app.mouse_position();

    // 1. 顶部工具栏：左侧「‹ 已添加 (N)」返回胶囊 + 搜索框 + 右侧「+ 自定义」按钮
    let mut left_x = area.x;
    let added_count = st.snapshot.providers.len();
    if added_count > 0 {
        let back_r = draw_back_with_count_pill(
            app,
            frame,
            area.x,
            area.y,
            added_count,
            hover,
            (mx, my),
            area,
        );
        left_x = back_r.right() + 8.0;
    }

    let custom_r = draw_custom_provider_button(app, frame, area.right(), area.y, hover, (mx, my), area);
    let search_r = Rect::new(
        left_x,
        area.y,
        (custom_r.x - 8.0 - left_x).max(60.0),
        28.0,
    );
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
    let bd = if focused {
        p.accent.alpha(0.65)
    } else {
        ui::hairline(p)
    };
    ui::draw_bordered_card(frame, search_r, 7.0, bd, ui::composer_surface(p), area);
    icons::search(
        frame,
        (search_r.x + 12.0, search_r.y + 14.0),
        0.82,
        p.text_dim,
        search_r,
    );
    let caret = draw_bar_field(
        app,
        frame,
        Rect::new(
            search_r.x + 24.0,
            search_r.y,
            (search_r.w - 30.0).max(20.0),
            search_r.h,
        ),
        &mut st.search,
        "搜索模型厂商、聚合中转或本机服务…",
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    app.hits
        .agent
        .push(search_r, AgentHit::Connect(ConnectHit::SearchField));

    // 2. 计算响应式三分类多列网格布局与键盘游标滚动位置
    let viewport = Rect::new(
        area.x,
        search_r.bottom() + 10.0,
        area.w,
        (area.bottom() - search_r.bottom() - 10.0).max(1.0),
    );
    let sections = st.preset_sections();
    let rows = st.rows();
    st.cursor.sync(st.search.text(), rows.len());

    if sections.is_empty() {
        draw_empty_preset_search(app, frame, viewport, st, hover, (mx, my));
        return;
    }

    // 先按全宽估算是否需要滚动条，再按实际内容宽排布多列瓷砖
    let (_, est_h) = layout_preset_sections(&sections, viewport.w);
    let content_w = if est_h > viewport.h {
        (viewport.w - SCROLLBAR_THUMB - 6.0).max(160.0)
    } else {
        viewport.w
    };
    let (placed, total_h) = layout_preset_sections(&sections, content_w);

    // 若键盘游标位于某个预设瓷砖上，则将其自动滚入视口
    if let Some(tile) = placed
        .iter()
        .flat_map(|s| s.tiles.iter())
        .find(|t| t.row_pos == st.cursor.index)
    {
        st.cursor
            .reveal_row(&mut st.scroll, tile.rect.y, tile.rect.h, viewport.h);
    }
    let max_scroll = (total_h - viewport.h).max(0.0);
    st.scroll = st.scroll.clamp(0.0, max_scroll);

    // 3. 按分类绘制标题行与多列瓷砖（对齐 Magpie `.tile`：静息态无框留白，悬停与选中柔和浮显）
    let font_sm = Font::ui(app.fonts.ui_small);
    let tile_rest_bg = ui::tinted_surface(p.popup_bg, p.text_dim, if p.dark { 0.045 } else { 0.022 });

    for sec in &placed {
        let head_r = Rect::new(
            viewport.x,
            viewport.y + sec.header_y - st.scroll,
            content_w,
            SECTION_HEAD_H,
        );
        if head_r.bottom() >= viewport.y && head_r.y <= viewport.bottom() {
            let clip = head_r.intersect(viewport);
            let title_w = frame.measure(font_sm, sec.title);
            ui_text_small(frame, app, head_r.x + 2.0, head_r, sec.title, p.text, clip);

            let cnt_str = sec.count.to_string();
            let cnt_w = frame.measure(font_sm, &cnt_str);
            ui_text_small(
                frame,
                app,
                head_r.right() - cnt_w - 2.0,
                head_r,
                &cnt_str,
                p.text_dim.alpha(0.75),
                clip,
            );

            let sub_x = head_r.x + 2.0 + title_w + 8.0;
            let sub_avail = (head_r.right() - cnt_w - 10.0 - sub_x).max(0.0);
            if sub_avail >= 48.0 {
                let shown_sub = truncate_end(frame, sec.subtitle, app.fonts.ui_small, sub_avail);
                ui_text_small(frame, app, sub_x, head_r, &shown_sub, p.text_dim, clip);
            }
        }

        for tile in &sec.tiles {
            let rect = Rect::new(
                viewport.x + tile.rect.x,
                viewport.y + tile.rect.y - st.scroll,
                tile.rect.w,
                tile.rect.h,
            );
            if rect.bottom() < viewport.y || rect.y > viewport.bottom() {
                continue;
            }
            let clip = rect.intersect(viewport);
            let preset = &PROVIDER_PRESETS[tile.preset_idx];
            let hit = AgentHit::Connect(ConnectHit::PickPreset(tile.preset_idx));
            let selected = tile.row_pos == st.cursor.index;
            let hovered = hover == Some(hit) && rect.contains(mx, my);
            let added = st.is_preset_added(preset.id);

            if selected {
                let fill = ui::neutral_selected(p, p.popup_bg);
                let bd = over(p.popup_bg, p.accent.alpha(0.45));
                ui::draw_bordered_card(frame, rect, 8.0, bd, fill, clip);
            } else if hovered {
                frame.rect_clipped(rect, 8.0, over(p.popup_bg, p.hover), clip);
            } else {
                frame.rect_clipped(rect, 8.0, tile_rest_bg, clip);
            }

            let cy = rect.y + rect.h / 2.0;
            let icon_r = Rect::new(rect.x + 8.0, cy - 10.0, 20.0, 20.0);
            draw_provider_icon(
                app,
                frame,
                preset.id,
                preset.name,
                preset.base_url,
                preset.kind,
                icon_r,
                16.0,
                p.text,
                icon_r.intersect(clip),
            );

            // 名称 + 已添加绿点（对齐 Magpie `.tile .have`）
            let tx = icon_r.right() + 7.0;
            let dot_reserve = if added { 14.0 } else { 0.0 };
            let name_avail = (rect.right() - 8.0 - dot_reserve - tx).max(20.0);
            let shown_name = truncate_end(frame, preset.name, app.fonts.ui_small, name_avail);
            let name_w = frame.measure(font_sm, &shown_name);
            ui_text_small(frame, app, tx, rect, &shown_name, p.text, clip);

            if added {
                let dot_x = (tx + name_w + 7.0).min(rect.right() - 10.0);
                agent_icons::status_dot(frame, (dot_x, cy), 3.0, p.git_added, clip);
            }

            app.hits.agent.push(clip, hit);
        }
    }

    if max_scroll > 0.5 {
        let track = Rect::new(
            viewport.right() - SCROLLBAR_THUMB,
            viewport.y + 2.0,
            SCROLLBAR_THUMB,
            (viewport.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            st.scroll,
            total_h,
            viewport.h,
            TILE_H + TILE_ROW_GAP,
            viewport,
        );
    }
}

/// 根据可用宽度计算三分类多列网格的区块与瓷砖几何，返回 `(区块布局, 总高度)`。
fn layout_preset_sections(sections: &[PresetSection], width: f32) -> (Vec<PlacedSection>, f32) {
    let cols = if width >= 500.0 {
        3
    } else if width >= 320.0 {
        2
    } else {
        1
    };
    let tile_w = ((width - TILE_COL_GAP * (cols - 1) as f32) / cols as f32).max(80.0);
    let mut y = 0.0_f32;
    let mut row_pos = 0usize;
    let mut placed = Vec::with_capacity(sections.len());

    for (sec_i, sec) in sections.iter().enumerate() {
        if sec_i > 0 {
            y += SECTION_GAP;
        }
        let header_y = y;
        y += SECTION_HEAD_H + 4.0;

        let mut tiles = Vec::with_capacity(sec.indices.len());
        let rows_in_sec = sec.indices.len().div_ceil(cols);
        for (i, &preset_idx) in sec.indices.iter().enumerate() {
            let col = i % cols;
            let r = i / cols;
            let tx = col as f32 * (tile_w + TILE_COL_GAP);
            let ty = y + r as f32 * (TILE_H + TILE_ROW_GAP);
            tiles.push(PlacedTile {
                row_pos,
                preset_idx,
                rect: Rect::new(tx, ty, tile_w, TILE_H),
            });
            row_pos += 1;
        }
        y += rows_in_sec as f32 * (TILE_H + TILE_ROW_GAP) - TILE_ROW_GAP;

        placed.push(PlacedSection {
            title: sec.title,
            subtitle: sec.subtitle,
            count: sec.indices.len(),
            header_y,
            tiles,
        });
    }

    (placed, y.max(0.0))
}

/// 绘制左侧 Magpie `.pv-back` 返回胶囊（`‹ 已添加 [N]`）。
#[allow(clippy::too_many_arguments)]
fn draw_back_with_count_pill(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    count: usize,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
    clip: Rect,
) -> Rect {
    let p = std::sync::Arc::clone(&app.palette);
    let font_sm = Font::ui(app.fonts.ui_small);
    let label = "已添加";
    let cnt_text = count.to_string();
    let lbl_w = frame.measure(font_sm, label);
    let cnt_pill_w = (frame.measure(font_sm, &cnt_text) + 10.0).max(18.0);
    let total_w = 18.0 + lbl_w + 6.0 + cnt_pill_w + 8.0;
    let rect = Rect::new(x, y, total_w, 28.0);
    let hit = AgentHit::Connect(ConnectHit::BackToList);
    let hov = hover == Some(hit) && rect.contains(mouse.0, mouse.1);

    let bg = if hov { p.hover } else { ui::composer_surface(&p) };
    let bd = if hov { p.text_muted.alpha(0.55) } else { ui::hairline(&p) };
    ui::draw_bordered_card(frame, rect, 7.0, bd, bg, clip);

    let cy = rect.y + rect.h / 2.0;
    icons::chevron(
        frame,
        (rect.x + 10.0, cy),
        6.5,
        icons::Direction::Left,
        if hov { p.text } else { p.text_muted },
        rect,
    );
    ui_text_small(
        frame,
        app,
        rect.x + 18.0,
        rect,
        label,
        if hov { p.text } else { p.text_muted },
        rect,
    );
    let cnt_r = Rect::new(rect.right() - cnt_pill_w - 6.0, cy - 8.5, cnt_pill_w, 17.0);
    frame.rect_clipped(cnt_r, 8.5, ui::soft_surface(&p), rect);
    let cw = frame.measure(font_sm, &cnt_text);
    ui_text_small(
        frame,
        app,
        cnt_r.x + (cnt_r.w - cw) / 2.0,
        cnt_r,
        &cnt_text,
        p.text_dim,
        cnt_r,
    );

    app.hits.agent.push(rect, hit);
    rect
}

/// 绘制右上角 Magpie `.custom` 强调色自定义供应商按钮。
fn draw_custom_provider_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    right_edge: f32,
    y: f32,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
    clip: Rect,
) -> Rect {
    let p = std::sync::Arc::clone(&app.palette);
    let font_sm = Font::ui(app.fonts.ui_small);
    let label = "自定义";
    let w = (frame.measure(font_sm, label) + 30.0).max(74.0);
    let rect = Rect::new(right_edge - w, y, w, 28.0);
    let hit = AgentHit::Connect(ConnectHit::OpenCustomEditor);
    let hov = hover == Some(hit) && rect.contains(mouse.0, mouse.1);

    let bg = over(
        p.popup_bg,
        p.accent.alpha(if hov {
            if p.dark { 0.20 } else { 0.13 }
        } else if p.dark {
            0.12
        } else {
            0.075
        }),
    );
    let bd = over(p.popup_bg, p.accent.alpha(if hov { 0.45 } else { 0.24 }));
    ui::draw_bordered_card(frame, rect, 7.0, bd, bg, clip);
    icons::plus(frame, (rect.x + 12.0, rect.y + rect.h / 2.0), 8.5, p.accent, rect);
    ui_text_small(frame, app, rect.x + 21.0, rect, label, p.accent, rect);
    app.hits.agent.push(rect, hit);
    rect
}

/// 搜索无预设命中时绘制空态说明与一键「将搜索词添加为自定义供应商」入口。
fn draw_empty_preset_search(
    app: &mut App,
    frame: &mut Frame<'_>,
    viewport: Rect,
    st: &ConnectModalState,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
) {
    let p = std::sync::Arc::clone(&app.palette);
    let q = st.search.text().trim();
    let msg = format!("没有匹配「{q}」的内置预设供应商");
    let note_r = Rect::new(viewport.x + 2.0, viewport.y + 4.0, viewport.w - 4.0, 20.0);
    let shown = truncate_end(frame, &msg, app.fonts.ui_small, note_r.w);
    ui_text_small(frame, app, note_r.x, note_r, &shown, p.text_dim, viewport);

    let cta_lbl = format!("将「{q}」添加为自定义供应商");
    let font_sm = Font::ui(app.fonts.ui_small);
    let cta_w = (frame.measure(font_sm, &cta_lbl) + 38.0).min(viewport.w);
    let cta_r = Rect::new(viewport.x, note_r.bottom() + 10.0, cta_w, 34.0);
    let hit = AgentHit::Connect(ConnectHit::OpenCustomWithQuery);
    let selected = st.cursor.index == 0;
    let hov = hover == Some(hit) && cta_r.contains(mouse.0, mouse.1);

    let bg = if hov || selected {
        over(p.popup_bg, p.accent.alpha(if p.dark { 0.18 } else { 0.10 }))
    } else {
        ui::composer_surface(&p)
    };
    let bd = if hov || selected {
        over(p.popup_bg, p.accent.alpha(0.45))
    } else {
        ui::hairline(&p)
    };
    ui::draw_bordered_card(frame, cta_r, 8.0, bd, bg, viewport);
    icons::plus(
        frame,
        (cta_r.x + 14.0, cta_r.y + cta_r.h / 2.0),
        9.0,
        p.accent,
        cta_r,
    );
    let cta_shown = truncate_end(frame, &cta_lbl, app.fonts.ui_small, (cta_r.w - 34.0).max(20.0));
    ui_text_small(frame, app, cta_r.x + 25.0, cta_r, &cta_shown, p.accent, cta_r);
    app.hits.agent.push(cta_r.intersect(viewport), hit);
}
