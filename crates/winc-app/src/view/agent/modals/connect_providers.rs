//! 【Winc Agent】【Magpie 风格本地供应商列表与分类预设网格】实现：
//! 1. 已配置供应商总览列表：搜索框 + `+ 添加供应商` + `+ 自定义` 工具条、带分类徽标与
//!    Magpie 风格 Key 状态圆点胶囊（绿色脱敏 Key / 灰色免密钥 / 琥珀色需配置）的紧凑列表行、
//!    右侧一键「启用」直切内置内核路由；
//! 2. 分类预设添加网格：按「本机服务 / 模型厂商 / 聚合中转」三类两列紧凑瓷砖排布，已添加项展示绿色指示点。

use cpui_render::{Color, Font, Frame, Rect};

use super::draw_modal_scrollbar;
use crate::app::agent::connect::presets::{
    KeyPillStatus, PROVIDER_PRESETS, ProviderKind, classify_provider_record, key_pill_status,
};
use crate::app::agent::connect::ConnectModalState;
use crate::app::agent::{AgentHit, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::model_logo::draw_provider_logo_in_box;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, field_box, truncate_end, ui_text,
    ui_text_small,
};

/// 绘制 Magpie 风格已配置本地供应商总览列表（空态自动下方铺展快速添加预设）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 可绘制主体矩形
/// - `st`: 本地供应商面板状态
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

    // 1. 顶部工具栏：内联搜索框 +「+ 添加供应商」+「+ 自定义」
    let bar_h = 28.0;
    let add_w = ui::action_button_w(app, frame, "+ 添加供应商", 104.0);
    let custom_w = ui::action_button_w(app, frame, "+ 自定义", 78.0);
    let gap = 6.0;
    let custom_r = Rect::new(area.right() - custom_w, area.y, custom_w, bar_h);
    let add_r = Rect::new(custom_r.x - gap - add_w, area.y, add_w, bar_h);
    let search_w = (add_r.x - gap - area.x).max(80.0);
    let search_r = Rect::new(area.x, area.y, search_w, bar_h);

    let search_focus = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
    field_box(app, frame, search_r, p.popup_bg, search_focus, false);
    icons::search(
        frame,
        (search_r.x + 12.0, search_r.y + search_r.h / 2.0),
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
            (search_r.w - 32.0).max(20.0),
            search_r.h,
        ),
        &mut st.search,
        "查找已配置供应商、地址或模型…",
        search_focus,
    );
    if search_focus {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(search_r, AgentHit::Connect(ConnectHit::SearchField));

    let add_hit = AgentHit::Connect(ConnectHit::OpenAddPreset);
    draw_action_button(
        app,
        frame,
        add_r,
        "+ 添加供应商",
        ButtonRole::Primary,
        true,
        hover == Some(add_hit),
    );
    app.hits.agent.push(add_r, add_hit);

    let custom_hit = AgentHit::Connect(ConnectHit::OpenCustomEditor);
    draw_action_button(
        app,
        frame,
        custom_r,
        "+ 自定义",
        ButtonRole::Normal,
        true,
        hover == Some(custom_hit),
    );
    app.hits.agent.push(custom_r, custom_hit);

    // 2. 滚动内容视口
    let view_r = Rect::new(
        area.x,
        search_r.bottom() + 10.0,
        area.w,
        (area.bottom() - search_r.bottom() - 10.0).max(60.0),
    );
    let sb_w = 8.0;
    // 无任何已配置供应商时，参照 Magpie 首次打开自动呈现快速预设网格
    if st.snapshot.providers.is_empty() {
        draw_empty_quickstart(app, frame, view_r, (view_r.w - sb_w - 4.0).max(160.0), st, hover);
        return;
    }

    let indices = st.filtered_provider_indices();
    if indices.is_empty() {
        ui_text_small(
            frame,
            app,
            view_r.x + 4.0,
            Rect::new(view_r.x, view_r.y + 8.0, view_r.w, 22.0),
            "未找到匹配的本地供应商，可点击「+ 添加供应商」或「+ 自定义」新增",
            p.text_dim,
            view_r,
        );
        return;
    }

    let row_h = 54.0;
    let total_h = indices.len() as f32 * row_h + 12.0;
    let max_scroll = (total_h - view_r.h).max(0.0);
    st.scroll = st.scroll.clamp(0.0, max_scroll);
    let content_w = if max_scroll > 0.5 {
        (view_r.w - sb_w - 4.0).max(160.0)
    } else {
        view_r.w
    };

    // 3. Magpie 风格紧凑列表容器（柔和边框 + 行间细线分隔）
    let list_y = view_r.y - st.scroll;
    let list_box = Rect::new(view_r.x, list_y, content_w, indices.len() as f32 * row_h);
    if list_box.bottom() >= view_r.y && list_box.y <= view_r.bottom() {
        ui::draw_bordered_card(
            frame,
            list_box,
            10.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            view_r,
        );
    }

    let on_local = app.active_agent_backend_id() == "builtin";
    for (pos, &rec_idx) in indices.iter().enumerate() {
        let row = Rect::new(view_r.x, list_y + pos as f32 * row_h, content_w, row_h);
        if row.bottom() < view_r.y || row.y > view_r.bottom() {
            continue;
        }
        if pos > 0 {
            frame.rect_clipped(
                Rect::new(row.x + 12.0, row.y, (row.w - 24.0).max(0.0), 1.0),
                0.0,
                ui::soft_divider(p),
                view_r,
            );
        }
        let rec = &st.snapshot.providers[rec_idx];
        let (kind, display_name, short_tag) = classify_provider_record(rec);
        let key_status = key_pill_status(rec);
        let edit_hit = AgentHit::Connect(ConnectHit::EditProvider(rec_idx));
        let act_hit = AgentHit::Connect(ConnectHit::ActivateProvider(rec_idx));
        let row_hov = hover == Some(edit_hit) || hover == Some(act_hit);

        if row_hov {
            frame.rect_clipped(row.inset(2.0, 2.0), RADIUS_ROW + 2.0, p.hover, view_r);
        }
        // 先压入整行编辑热区，再压入右侧「启用」快捷路由按钮确保逆序优先命中
        app.hits.agent.push(row.intersect(view_r), edit_hit);

        // 3.1 左侧供应商矢量图标方块（优先展示 models.dev 厂商 SVG，未收录或加载中回退双字母徽标）
        let icon_r = Rect::new(row.x + 10.0, row.y + (row.h - 28.0) / 2.0, 28.0, 28.0);
        let icon_bg = if kind == ProviderKind::Local {
            ui::tinted_surface(p.popup_bg, p.git_added, if p.dark { 0.18 } else { 0.12 })
        } else {
            ui::elevated_surface(p)
        };
        let icon_fg = if kind == ProviderKind::Local {
            p.git_added
        } else {
            p.text
        };
        ui::draw_bordered_card(frame, icon_r, 7.0, ui::soft_divider(p), icon_bg, view_r);
        draw_provider_logo_in_box(
            app,
            frame,
            &rec.id,
            &display_name,
            &rec.base_url,
            &short_tag,
            icon_r,
            17.5,
            icon_fg,
            icon_r.intersect(view_r),
        );

        // 3.2 右侧控件：右箭头 + 快捷启用路由胶囊 + Magpie Key 状态胶囊
        let cy = row.y + row.h / 2.0;
        icons::chevron(
            frame,
            (row.right() - 12.0, cy),
            5.5,
            Direction::Right,
            p.text_dim,
            view_r,
        );
        let mut right_edge = row.right() - 24.0;

        let act_label = if rec.is_default_provider && on_local {
            "默认路由"
        } else {
            "启用"
        };
        let act_w = (frame.measure(Font::ui(app.fonts.ui_small), act_label) + 16.0).max(46.0);
        let act_r = Rect::new(right_edge - act_w, cy - 11.0, act_w, 22.0);
        let act_hov = hover == Some(act_hit);
        let (act_bg, act_bd, act_fg) = if rec.is_default_provider && on_local {
            let bg_a = if act_hov {
                if p.dark { 0.28 } else { 0.18 }
            } else if p.dark {
                0.20
            } else {
                0.12
            };
            let bd_a = if act_hov {
                if p.dark { 0.54 } else { 0.42 }
            } else if p.dark {
                0.42
            } else {
                0.30
            };
            (
                ui::tinted_surface(p.popup_bg, p.accent, bg_a),
                ui::tinted_surface(p.popup_bg, p.accent, bd_a),
                p.accent,
            )
        } else if act_hov {
            (ui::hover_over(p.popup_bg, p), ui::hairline(p), p.text)
        } else {
            (p.popup_bg, ui::soft_divider(p), p.text_muted)
        };
        ui::draw_bordered_card(frame, act_r, 6.0, act_bd, act_bg, view_r);
        let aw = frame.measure(Font::ui(app.fonts.ui_small), act_label);
        ui_text_small(
            frame,
            app,
            act_r.x + (act_r.w - aw) / 2.0,
            act_r,
            act_label,
            act_fg,
            act_r.intersect(view_r),
        );
        app.hits.agent.push(act_r.intersect(view_r), act_hit);
        right_edge = act_r.x - 8.0;

        right_edge = draw_key_status_pill(app, frame, right_edge, cy, &key_status, view_r) - 8.0;

        // 3.3 中部名称 + 分类微标签 + 副标题（host · 模型数 · 协议）
        let text_x = icon_r.right() + 10.0;
        let max_w = (right_edge - text_x).max(40.0);
        let mut head_x = text_x;
        let name_shown = truncate_end(frame, &display_name, app.fonts.ui, (max_w - 52.0).max(36.0));
        let name_w = frame.measure(Font::ui(app.fonts.ui), &name_shown);
        ui_text(
            frame,
            app,
            head_x,
            Rect::new(head_x, row.y + 7.0, name_w + 4.0, 20.0),
            &name_shown,
            p.text,
            view_r,
        );
        head_x += name_w + 6.0;

        let kind_lbl = kind.badge();
        let kb_w = ui::measure_pill_w(app, frame, kind_lbl);
        if head_x + kb_w <= right_edge {
            head_x = ui::draw_pill_badge(
                app,
                frame,
                head_x,
                row.y + 17.0,
                kind_lbl,
                ui::elevated_surface(p),
                Some(ui::soft_divider(p)),
                p.text_dim,
                view_r,
            ) + 5.0;
        }
        if rec.is_default_provider {
            let def_w = ui::measure_pill_w(app, frame, "默认");
            if head_x + def_w <= right_edge {
                let _ = ui::draw_pill_badge(
                    app,
                    frame,
                    head_x,
                    row.y + 17.0,
                    "默认",
                    ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.18 } else { 0.10 }),
                    None,
                    p.accent,
                    view_r,
                );
            }
        }

        let host_txt = if rec.host.is_empty() {
            rec.base_url.as_str()
        } else {
            rec.host.as_str()
        };
        let model_txt = if rec.models.is_empty() {
            "未选择模型".to_owned()
        } else {
            format!("{} 个模型", rec.models.len())
        };
        let sub_raw = if let Some(api) = rec.api {
            format!("{host_txt} · {model_txt} · {}", api.as_str())
        } else {
            format!("{host_txt} · {model_txt}")
        };
        let sub_shown = truncate_end(frame, &sub_raw, app.fonts.ui_small, max_w);
        ui_text_small(
            frame,
            app,
            text_x,
            Rect::new(text_x, row.y + 29.0, max_w, 16.0),
            &sub_shown,
            p.text_dim,
            view_r,
        );
    }

    if max_scroll > 0.5 {
        let track = Rect::new(
            view_r.right() - SCROLLBAR_THUMB,
            view_r.y + 2.0,
            SCROLLBAR_THUMB,
            (view_r.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(app, frame, track, st.scroll, total_h, view_r.h, row_h, view_r);
    }
}

/// 绘制 Magpie 风格分类预设添加网格（本机服务 / 模型厂商 / 聚合中转）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 可绘制主体矩形
/// - `st`: 本地供应商面板状态
pub(super) fn draw_add_preset(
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

    // 1. 顶部栏：返回列表 + 预设搜索框 + 自定义供应商
    let bar_h = 28.0;
    let back_w = ui::action_button_w(app, frame, "← 返回", 72.0);
    let custom_w = ui::action_button_w(app, frame, "+ 自定义服务", 96.0);
    let gap = 6.0;
    let back_r = Rect::new(area.x, area.y, back_w, bar_h);
    let back_hit = AgentHit::Connect(ConnectHit::BackToList);
    draw_action_button(
        app,
        frame,
        back_r,
        "← 返回",
        ButtonRole::Normal,
        true,
        hover == Some(back_hit),
    );
    app.hits.agent.push(back_r, back_hit);

    let custom_r = Rect::new(area.right() - custom_w, area.y, custom_w, bar_h);
    let custom_hit = AgentHit::Connect(ConnectHit::OpenCustomEditor);
    draw_action_button(
        app,
        frame,
        custom_r,
        "+ 自定义服务",
        ButtonRole::Normal,
        true,
        hover == Some(custom_hit),
    );
    app.hits.agent.push(custom_r, custom_hit);

    let search_x = back_r.right() + gap;
    let search_w = (custom_r.x - gap - search_x).max(80.0);
    let search_r = Rect::new(search_x, area.y, search_w, bar_h);
    let search_focus = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
    field_box(app, frame, search_r, p.popup_bg, search_focus, false);
    icons::search(
        frame,
        (search_r.x + 12.0, search_r.y + search_r.h / 2.0),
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
            (search_r.w - 32.0).max(20.0),
            search_r.h,
        ),
        &mut st.search,
        "查找本机服务、模型厂商或聚合中转…",
        search_focus,
    );
    if search_focus {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(search_r, AgentHit::Connect(ConnectHit::SearchField));

    // 2. 可滚动三分类两列瓷砖网格
    let view_r = Rect::new(
        area.x,
        search_r.bottom() + 10.0,
        area.w,
        (area.bottom() - search_r.bottom() - 10.0).max(60.0),
    );
    let sb_w = 8.0;
    let content_w = (view_r.w - sb_w - 4.0).max(160.0);
    draw_preset_sections(app, frame, view_r, content_w, st, hover, 0.0);
}

/// 当尚未配置任何本地供应商时，参照 Magpie 首次引导展示紧凑提示并直接铺展分类预设网格。
fn draw_empty_quickstart(
    app: &mut App,
    frame: &mut Frame<'_>,
    view_r: Rect,
    content_w: f32,
    st: &mut ConnectModalState,
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let banner_h = 34.0;
    let banner_y = view_r.y - st.scroll;
    let banner = Rect::new(view_r.x, banner_y, content_w, banner_h);
    if banner.bottom() >= view_r.y && banner.y <= view_r.bottom() {
        ui::draw_bordered_card(
            frame,
            banner,
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            view_r,
        );
        let msg = truncate_end(
            frame,
            "尚未配置本地供应商，点选下方本机服务或官方厂商预设即可一步接入（或切往上方「ACP 后端」路由）",
            app.fonts.ui_small,
            (banner.w - 20.0).max(40.0),
        );
        ui_text_small(frame, app, banner.x + 10.0, banner, &msg, p.text_muted, view_r);
    }
    draw_preset_sections(app, frame, view_r, content_w, st, hover, banner_h + 10.0);
}

/// 按 Magpie 分组顺序（本机服务 -> 模型厂商 -> 聚合中转）渲染两列紧凑预设瓷砖网格。
fn draw_preset_sections(
    app: &mut App,
    frame: &mut Frame<'_>,
    view_r: Rect,
    content_w: f32,
    st: &mut ConnectModalState,
    hover: Option<AgentHit>,
    leading_offset: f32,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let groups = [ProviderKind::Local, ProviderKind::Vendor, ProviderKind::Relay];
    let cols = if content_w >= 360.0 { 2 } else { 1 };
    let col_gap = 8.0;
    let tile_w = (content_w - col_gap * (cols as f32 - 1.0)) / cols as f32;
    let tile_h = 42.0;
    let row_gap = 6.0;
    let head_h = 22.0;

    let mut sections: Vec<(ProviderKind, Vec<usize>)> = Vec::new();
    let mut total_h = leading_offset;
    for kind in groups {
        let items = st.filtered_preset_indices(kind);
        if items.is_empty() {
            continue;
        }
        let rows = items.len().div_ceil(cols);
        total_h += head_h + 4.0 + rows as f32 * (tile_h + row_gap) + 8.0;
        sections.push((kind, items));
    }

    if sections.is_empty() {
        let msg_y = view_r.y + leading_offset + 8.0;
        ui_text_small(
            frame,
            app,
            view_r.x + 4.0,
            Rect::new(view_r.x, msg_y, content_w, 20.0),
            "未匹配到预设，可点击右上角「+ 自定义」手动填写兼容地址",
            p.text_dim,
            view_r,
        );
        return;
    }

    let max_scroll = (total_h - view_r.h).max(0.0);
    st.scroll = st.scroll.clamp(0.0, max_scroll);
    let mut y = view_r.y + leading_offset - st.scroll;

    for (kind, items) in sections {
        let (title, hint) = kind.section_meta();
        let hr = Rect::new(view_r.x, y, content_w, head_h);
        if hr.bottom() >= view_r.y && hr.y <= view_r.bottom() {
            let tw = frame.measure(Font::ui(app.fonts.ui), title);
            ui_text(frame, app, hr.x + 2.0, hr, title, p.text, view_r);
            let hint_x = hr.x + tw + 10.0;
            let hint_w = (hr.right() - hint_x).max(0.0);
            if hint_w >= 32.0 {
                let shown_hint = truncate_end(frame, hint, app.fonts.ui_small, hint_w);
                ui_text_small(frame, app, hint_x, hr, &shown_hint, p.text_dim, view_r);
            }
        }
        y += head_h + 4.0;

        for (i, &preset_idx) in items.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let tx = view_r.x + col as f32 * (tile_w + col_gap);
            let ty = y + row as f32 * (tile_h + row_gap);
            let tile = Rect::new(tx, ty, tile_w, tile_h);
            if tile.bottom() < view_r.y || tile.y > view_r.bottom() {
                continue;
            }
            let spec = &PROVIDER_PRESETS[preset_idx];
            let added = st.is_preset_added(spec.id);
            let hit = AgentHit::Connect(ConnectHit::PickPreset(preset_idx));
            let hov = hover == Some(hit);
            let bg = if hov {
                ui::hover_over(ui::soft_surface(p), p)
            } else {
                ui::soft_surface(p)
            };
            let bd = if hov { ui::hairline(p) } else { ui::soft_divider(p) };
            ui::draw_bordered_card(frame, tile, 8.0, bd, bg, view_r);

            // 瓷砖左徽标（优先展示 models.dev 厂商矢量图，无收录时回退双字母徽标）
            let badge_r = Rect::new(tile.x + 8.0, tile.y + (tile.h - 24.0) / 2.0, 24.0, 24.0);
            let (b_bg, b_fg) = if spec.kind == ProviderKind::Local {
                (
                    ui::tinted_surface(p.popup_bg, p.git_added, if p.dark { 0.18 } else { 0.12 }),
                    p.git_added,
                )
            } else {
                (ui::elevated_surface(p), p.text)
            };
            frame.rect_clipped(badge_r, 6.0, b_bg, tile.intersect(view_r));
            draw_provider_logo_in_box(
                app,
                frame,
                spec.id,
                spec.name,
                spec.base_url,
                spec.short_tag,
                badge_r,
                15.0,
                b_fg,
                badge_r.intersect(view_r),
            );

            // 瓷砖名称 + 已添加绿点 + 副说明
            let lx = badge_r.right() + 8.0;
            let max_lw = (tile.right() - lx - 10.0).max(24.0);
            let name_cap = if added { (max_lw - 14.0).max(20.0) } else { max_lw };
            let name_shown = truncate_end(frame, spec.name, app.fonts.ui_small, name_cap);
            let name_w = frame.measure(Font::ui(app.fonts.ui_small), &name_shown);
            ui_text_small(
                frame,
                app,
                lx,
                Rect::new(lx, tile.y + 4.0, name_cap, 16.0),
                &name_shown,
                p.text,
                tile.intersect(view_r),
            );
            if added {
                agent_icons::status_dot(
                    frame,
                    (lx + name_w + 6.0, tile.y + 12.0),
                    2.6,
                    p.git_added,
                    tile.intersect(view_r),
                );
            }
            let sub_shown = truncate_end(frame, spec.note, app.fonts.ui_small, max_lw);
            ui_text_small(
                frame,
                app,
                lx,
                Rect::new(lx, tile.y + 21.0, max_lw, 15.0),
                &sub_shown,
                p.text_dim,
                tile.intersect(view_r),
            );
            app.hits.agent.push(tile.intersect(view_r), hit);
        }

        let rows = items.len().div_ceil(cols);
        y += rows as f32 * (tile_h + row_gap) + 8.0;
    }

    if max_scroll > 0.5 {
        let track = Rect::new(
            view_r.right() - SCROLLBAR_THUMB,
            view_r.y + 2.0,
            SCROLLBAR_THUMB,
            (view_r.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(
            app,
            frame,
            track,
            st.scroll,
            total_h,
            view_r.h,
            tile_h + row_gap,
            view_r,
        );
    }
}

/// 在列表行右侧绘制 Magpie 风格 Key 状态胶囊（左侧 6px 状态圆点 + 脱敏文本），返回胶囊左边界 X。
fn draw_key_status_pill(
    app: &App,
    frame: &mut Frame<'_>,
    right_edge: f32,
    cy: f32,
    status: &KeyPillStatus,
    clip: Rect,
) -> f32 {
    let p = &*app.palette;
    let (label, dot_col, fg, bg): (String, Color, Color, Color) = match status {
        KeyPillStatus::Set(masked) => (
            masked.clone(),
            p.git_added,
            p.text_muted,
            ui::elevated_surface(p),
        ),
        KeyPillStatus::NoKey => (
            "免密钥".into(),
            p.text_dim,
            p.text_dim,
            ui::elevated_surface(p),
        ),
        KeyPillStatus::Missing => (
            "需配置 Key".into(),
            p.warning,
            p.warning,
            ui::tinted_surface(p.popup_bg, p.warning, if p.dark { 0.16 } else { 0.10 }),
        ),
    };
    let font = Font::ui(app.fonts.ui_small);
    let shown = truncate_end(frame, &label, app.fonts.ui_small, 96.0);
    let tw = frame.measure(font, &shown);
    let pill_w = (tw + 22.0).clamp(54.0, 120.0);
    let pill_r = Rect::new(right_edge - pill_w, cy - 11.0, pill_w, 22.0);
    frame.rect_clipped(pill_r, 6.0, bg, clip);
    agent_icons::status_dot(frame, (pill_r.x + 8.0, cy), 2.8, dot_col, pill_r.intersect(clip));
    ui_text_small(
        frame,
        app,
        pill_r.x + 15.0,
        pill_r,
        &shown,
        fg,
        pill_r.intersect(clip),
    );
    pill_r.x
}
