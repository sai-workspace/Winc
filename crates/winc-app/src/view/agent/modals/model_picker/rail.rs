//! 【Winc Agent】【模型选择器左侧分组边栏视图】对应 Magpie `.am-rail`：
//! - 首行「全部供应商 / 全部厂商」+ `已显示/总数` 计数 + 三态全选复选框；
//! - 各供应商或厂商分组行：图标、截断名称、`已显示/总数` 计数与独立三态复选框；
//! - 存在多个 ACP 运行时后端时，底部分割线下方提供带完整名称的后端切换区；
//! - 独立纵向滚轮滚动与右侧细滚动条。

use cpui_render::{Color, Font, Frame, Rect, Stroke};

use crate::app::agent::model_picker::{ModelGroupBy, ModelPickerHit, ModelPickerState};
use crate::app::agent::{AgentHit, AgentPickerKind};
use crate::app::App;
use crate::icons;
use crate::view::agent::{icons as agent_icons, model_logo, ui};
use crate::view::{center, truncate_end, ui_text_small};

const RAIL_ROW_H: f32 = 30.0;
const RAIL_ROW_GAP: f32 = 2.0;
const RAIL_STEP: f32 = RAIL_ROW_H + RAIL_ROW_GAP;
const ROUTE_HDR_H: f32 = 22.0;
const ROUTE_ROW_H: f32 = 28.0;
const CHECK_W: f32 = 22.0;
const RAIL_SB_W: f32 = 4.0;

/// 【模型选择器】【绘制左侧分组导航栏】渲染全部分组导航、三态复选框及可选 ACP 后端区。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 分配给左侧栏的矩形区域
/// - `picker`: 模型选择器状态
/// - `hover`: 当前鼠标悬停控件
pub(super) fn draw_rail(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    picker.rail_area = area;

    // 1. 右侧 1px 柔和分栏线
    frame.rect_clipped(
        Rect::new(area.right() - 1.0, area.y + 2.0, 1.0, (area.h - 4.0).max(0.0)),
        0.0,
        ui::soft_divider(&p),
        area,
    );

    let group_count = picker.groups().len();
    let has_routes = picker.route_tabs.len() > 1;
    let total_h = (1 + group_count) as f32 * RAIL_STEP
        + if has_routes {
            8.0 + ROUTE_HDR_H + picker.route_tabs.len() as f32 * (ROUTE_ROW_H + 2.0)
        } else {
            0.0
        }
        + 6.0;
    picker.rail_max = (total_h - area.h).max(0.0);
    picker.rail_scroll = picker.rail_scroll.clamp(0.0, picker.rail_max);

    let has_sb = picker.rail_max > 0.5;
    let content_w = (area.w - 8.0 - if has_sb { RAIL_SB_W + 3.0 } else { 0.0 }).max(80.0);
    let mut y = area.y + 3.0 - picker.rail_scroll;

    // 2. 首行：「全部供应商 / 全部厂商」+ 总计数 + 全局三态复选框
    let all_label = match picker.group_by {
        ModelGroupBy::Provider => "全部供应商",
        ModelGroupBy::Maker => "全部厂商",
    };
    let (all_shown, all_total, _, all_has_free) = picker.total_counts();
    let all_selected = picker.picked_group.is_none();
    draw_rail_group_row(
        app,
        frame,
        Rect::new(area.x + 2.0, y, content_w, RAIL_ROW_H),
        area,
        RailRowSpec {
            label: all_label,
            shown: all_shown,
            total: all_total,
            selected: all_selected,
            has_free: all_has_free,
            row_hit: AgentHit::ModelPicker(ModelPickerHit::RailAll),
            check_hit: AgentHit::ModelPicker(ModelPickerHit::RailAllCheck),
            icon: RailIcon::AllList,
        },
        hover,
    );
    y += RAIL_STEP;

    // 3. 逐分组渲染图标、名称、计数与独立三态复选框
    let groups_len = picker.groups().len();
    for idx in 0..groups_len {
        let row_rect = Rect::new(area.x + 2.0, y, content_w, RAIL_ROW_H);
        y += RAIL_STEP;
        if row_rect.bottom() < area.y || row_rect.y > area.bottom() {
            continue;
        }
        let g = picker.groups()[idx].clone();
        let (shown, total, _, has_free) = picker.group_counts(idx);
        let selected = picker.picked_group.as_deref() == Some(g.key.as_str());
        let base_url = if g.is_maker {
            String::new()
        } else {
            picker.provider_base_url(&g.icon_hint).to_owned()
        };
        let icon = if g.is_maker {
            RailIcon::Maker {
                key: g.icon_hint,
                label: g.label.clone(),
            }
        } else {
            RailIcon::Provider {
                id: g.icon_hint,
                label: g.label.clone(),
                base_url,
            }
        };
        draw_rail_group_row(
            app,
            frame,
            row_rect,
            area,
            RailRowSpec {
                label: &g.label,
                shown,
                total,
                selected,
                has_free,
                row_hit: AgentHit::ModelPicker(ModelPickerHit::RailGroup(idx)),
                check_hit: AgentHit::ModelPicker(ModelPickerHit::RailGroupCheck(idx)),
                icon,
            },
            hover,
        );
    }

    // 4. 若存在外部 ACP 后端，在底部独立区域展示带完整名称的后端切换行
    if has_routes {
        let div_y = y + 4.0;
        let div_r = Rect::new(area.x + 8.0, div_y, (content_w - 12.0).max(20.0), 1.0);
        if div_r.intersect(area).h >= 1.0 {
            frame.rect_clipped(div_r, 0.0, ui::soft_divider(&p), area);
        }
        y += 8.0;

        let hdr_r = Rect::new(area.x + 10.0, y, content_w - 12.0, ROUTE_HDR_H);
        if hdr_r.bottom() >= area.y && hdr_r.y <= area.bottom() {
            ui_text_small(frame, app, hdr_r.x, hdr_r, "切换后端", p.text_dim, area);
        }
        y += ROUTE_HDR_H;

        let routes = picker.route_tabs.clone();
        for (idx, tab) in routes.iter().enumerate() {
            let rr = Rect::new(area.x + 2.0, y, content_w, ROUTE_ROW_H);
            y += ROUTE_ROW_H + 2.0;
            let clip = rr.intersect(area);
            if clip.h < 1.0 {
                continue;
            }
            let hit = AgentHit::PickerBackendTab(idx);
            let hov = hover == Some(hit);
            if tab.active {
                frame.rect_clipped(
                    rr,
                    7.0,
                    ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.18 } else { 0.10 }),
                    clip,
                );
            } else if hov {
                frame.rect_clipped(rr, 7.0, p.hover, clip);
            }
            let icon_box = Rect::new(rr.x + 7.0, rr.y + (rr.h - 16.0) / 2.0, 16.0, 16.0);
            let ink = if !tab.available {
                p.text_dim
            } else if tab.active {
                p.accent
            } else {
                p.text_muted
            };
            if tab.spec_id == "builtin" {
                model_logo::draw_picker_item_logo(
                    app,
                    frame,
                    AgentPickerKind::Backend,
                    &tab.spec_id,
                    &tab.label,
                    center(icon_box),
                    ink,
                    clip,
                );
            } else if !model_logo::draw_provider_logo_if_ready(
                app,
                frame,
                &tab.spec_id,
                &tab.label,
                "",
                icon_box,
                14.0,
                ink,
                clip,
            ) {
                draw_provider_cube_glyph(frame, center(icon_box), ink, clip);
            }
            let dot_space = if tab.active { 14.0 } else { 6.0 };
            let lbl_x = icon_box.right() + 7.0;
            let lbl_w = (rr.right() - lbl_x - dot_space).max(20.0);
            let shown = truncate_end(frame, &tab.label, app.fonts.ui_small, lbl_w);
            let txt_col = if !tab.available {
                p.text_dim
            } else if tab.active {
                p.text
            } else {
                p.text_muted
            };
            ui_text_small(frame, app, lbl_x, rr, &shown, txt_col, clip);
            if tab.active {
                agent_icons::status_dot(
                    frame,
                    (rr.right() - 8.0, center(rr).1),
                    2.6,
                    p.accent,
                    clip,
                );
            }
            app.hits.agent.push(clip, hit);
        }
    }

    // 5. 左侧栏溢出时绘制极简独立滚动条滑块
    if has_sb && area.h > 24.0 {
        let track = Rect::new(
            area.right() - RAIL_SB_W - 3.0,
            area.y + 4.0,
            RAIL_SB_W,
            (area.h - 8.0).max(0.0),
        );
        if let Some(thumb) = crate::layout::scrollbar_thumb(track, picker.rail_scroll, total_h) {
            frame.rect_clipped(thumb, RAIL_SB_W / 2.0, p.scrollbar, area);
        }
    }
}

enum RailIcon {
    AllList,
    Provider {
        id: String,
        label: String,
        base_url: String,
    },
    Maker {
        key: String,
        label: String,
    },
}

struct RailRowSpec<'a> {
    label: &'a str,
    shown: usize,
    total: usize,
    selected: bool,
    has_free: bool,
    row_hit: AgentHit,
    check_hit: AgentHit,
    icon: RailIcon,
}

/// 绘制单条左侧分组行（左侧名称+计数选择区 + 右侧三态复选框）。
fn draw_rail_group_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip_area: Rect,
    spec: RailRowSpec<'_>,
    hover: Option<AgentHit>,
) {
    let clip = row.intersect(clip_area);
    if clip.h < 1.0 {
        return;
    }
    let p = std::sync::Arc::clone(&app.palette);
    let font = Font::ui(app.fonts.ui_small);

    let check_r = Rect::new(
        row.right() - CHECK_W,
        row.y + (row.h - CHECK_W) / 2.0,
        CHECK_W,
        CHECK_W,
    );
    let btn_r = Rect::new(row.x, row.y, (check_r.x - row.x - 2.0).max(40.0), row.h);

    // 1. 左侧分组选择胶囊
    let btn_hov = hover == Some(spec.row_hit);
    if spec.selected {
        frame.rect_clipped(
            btn_r,
            8.0,
            ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.22 } else { 0.12 }),
            clip,
        );
    } else if btn_hov {
        frame.rect_clipped(btn_r, 8.0, p.hover, clip);
    }

    let icon_box = Rect::new(btn_r.x + 7.0, btn_r.y + (btn_r.h - 15.0) / 2.0, 15.0, 15.0);
    let icon_col = if spec.selected { p.accent } else { p.text_muted };
    match &spec.icon {
        RailIcon::AllList => draw_all_list_glyph(frame, center(icon_box), icon_col, clip),
        RailIcon::Provider {
            id,
            label,
            base_url,
        } => {
            if !model_logo::draw_provider_logo_if_ready(
                app, frame, id, label, base_url, icon_box, 14.0, icon_col, clip,
            ) {
                draw_provider_cube_glyph(frame, center(icon_box), icon_col, clip);
            }
        }
        RailIcon::Maker { key, label } => {
            if !model_logo::draw_model_maker_logo(
                app,
                frame,
                key,
                key,
                label,
                center(icon_box),
                14.0,
                icon_col,
                clip,
            ) {
                draw_other_maker_glyph(frame, center(icon_box), icon_col, clip);
            }
        }
    }

    // 右侧 `shown/total` 计数与中间自动截断名称
    let count_str = format!("{}/{}", spec.shown, spec.total);
    let count_w = frame.measure(font, &count_str).ceil();
    let count_x = btn_r.right() - 7.0 - count_w;
    ui_text_small(frame, app, count_x, btn_r, &count_str, p.text_dim, clip);

    let lbl_x = icon_box.right() + 7.0;
    let lbl_w = (count_x - lbl_x - 5.0).max(16.0);
    let shown_lbl = truncate_end(frame, spec.label, app.fonts.ui_small, lbl_w);
    let lbl_col = if spec.selected { p.text } else { p.text_muted };
    ui_text_small(frame, app, lbl_x, btn_r, &shown_lbl, lbl_col, clip);

    app.hits.agent.push(btn_r.intersect(clip_area), spec.row_hit);

    // 2. 右侧三态复选框（全显=勾，部分显示=横杠，全隐=空框）
    let cb_state = if spec.total > 0 && spec.shown == spec.total {
        Some(true)
    } else if spec.shown > 0 {
        Some(false)
    } else {
        None
    };
    let check_hov = spec.has_free && hover == Some(spec.check_hit);
    if check_hov {
        frame.rect_clipped(check_r, 6.0, p.hover, clip);
    }
    let alpha = if spec.has_free { 1.0 } else { 0.45 };
    let border = if check_hov {
        p.accent
    } else {
        p.text_dim.alpha(0.65 * alpha)
    };
    icons::checkbox(
        frame,
        center(check_r),
        cb_state,
        p.accent.alpha(alpha),
        border,
        p.text_on_accent.alpha(alpha),
        clip,
    );
    if spec.has_free {
        app.hits
            .agent
            .push(check_r.intersect(clip_area), spec.check_hit);
    }
}

/// 绘制左侧「全部供应商 / 全部厂商」的三横线列表图标（对齐 Magpie `M3 4.5h10M3 8h10M3 11.5h10`）。
fn draw_all_list_glyph(frame: &mut Frame<'_>, (cx, cy): (f32, f32), color: Color, clip: Rect) {
    let strokes = [
        Stroke::Line(cx - 5.0, cy - 3.5, cx + 5.0, cy - 3.5),
        Stroke::Line(cx - 5.0, cy, cx + 5.0, cy),
        Stroke::Line(cx - 5.0, cy + 3.5, cx + 5.0, cy + 3.5),
    ];
    frame.stroke(&strokes, 1.35, color, clip);
}

/// 绘制 Magpie 同款通用供应商六边形线框立方体图标（替代冗余字母缩写）。
pub(super) fn draw_provider_cube_glyph(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    color: Color,
    clip: Rect,
) {
    let rx = 5.2_f32;
    let ry = 2.7_f32;
    let h = 5.5_f32;
    let top = (cx, cy - h);
    let tr = (cx + rx, cy - ry);
    let br = (cx + rx, cy + ry);
    let bot = (cx, cy + h);
    let bl = (cx - rx, cy + ry);
    let tl = (cx - rx, cy - ry);
    let mid = (cx, cy + 0.2);
    let strokes = [
        Stroke::Line(top.0, top.1, tr.0, tr.1),
        Stroke::Line(tr.0, tr.1, br.0, br.1),
        Stroke::Line(br.0, br.1, bot.0, bot.1),
        Stroke::Line(bot.0, bot.1, bl.0, bl.1),
        Stroke::Line(bl.0, bl.1, tl.0, tl.1),
        Stroke::Line(tl.0, tl.1, top.0, top.1),
        Stroke::Line(tl.0, tl.1, mid.0, mid.1),
        Stroke::Line(tr.0, tr.1, mid.0, mid.1),
        Stroke::Line(mid.0, mid.1, bot.0, bot.1),
    ];
    frame.stroke(&strokes, 1.15, color, clip);
}

/// 绘制「其他」原厂分组的简约圆角方框图标。
pub(super) fn draw_other_maker_glyph(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    color: Color,
    clip: Rect,
) {
    let r = Rect::new(cx - 5.0, cy - 5.0, 10.0, 10.0);
    let strokes = [
        Stroke::Line(r.x + 1.5, r.y, r.right() - 1.5, r.y),
        Stroke::Line(r.right(), r.y + 1.5, r.right(), r.bottom() - 1.5),
        Stroke::Line(r.right() - 1.5, r.bottom(), r.x + 1.5, r.bottom()),
        Stroke::Line(r.x, r.bottom() - 1.5, r.x, r.y + 1.5),
    ];
    frame.stroke(&strokes, 1.2, color, clip);
}
