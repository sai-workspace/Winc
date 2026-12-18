//! 【Winc Agent】【Magpie 风格已配置供应商列表页】使用安静的圆角列表卡片展示已接入供应商：
//! - 顶部工具栏：搜索框（支持供应商名、地址与模型名反查）+「+ 添加供应商」主按钮；
//! - 列表卡片行：厂商/几何图标 + 名称与默认/协议轻徽标 + `host · N 个模型` 副标题；
//! - 右侧信息组：Magpie `.key` 脱敏密钥/免密钥/待填状态胶囊 +「启用 / 默认路由」动作 + 右箭头。

use cpui_render::{Font, Frame, Rect};
use winc_agent::kernel::discovery::ProtocolChoice;

use super::super::draw_modal_scrollbar;
use crate::app::agent::connect::ConnectModalState;
use crate::app::agent::connect::presets::{
    KeyPillStatus, classify_provider_record, key_pill_status, protocol_short_label,
};
use crate::app::agent::{AgentHit, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::icons as agent_icons;
use crate::view::agent::model_logo::draw_provider_icon;
use crate::view::agent::ui;
use crate::view::workspace::panel::over;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text, ui_text_small,
};

const ROW_BASE_H: f32 = 54.0;
const ROW_HITS_H: f32 = 68.0;

/// 【供应商列表】【绘制已配置供应商卡片列表】渲染搜索栏、圆角卡片容器与滚动条。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 可绘制主体区域
/// - `st`: 本地供应商状态机
pub(super) fn draw_providers_list(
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

    // 1. 顶部工具栏：搜索框（左）+「+ 添加供应商」主按钮（右）
    let add_lbl = "+ 添加供应商";
    let add_w = ui::action_button_w(app, frame, add_lbl, 96.0).min(area.w * 0.34);
    let add_r = Rect::new(area.right() - add_w, area.y, add_w, 28.0);
    let add_hit = AgentHit::Connect(ConnectHit::OpenAddPreset);
    draw_action_button(
        app,
        frame,
        add_r,
        add_lbl,
        ButtonRole::Primary,
        true,
        hover == Some(add_hit) && add_r.contains(mx, my),
    );
    app.hits.agent.push(add_r, add_hit);

    let search = Rect::new(area.x, area.y, (add_r.x - 8.0 - area.x).max(60.0), 28.0);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
    let bd = if focused {
        p.accent.alpha(0.65)
    } else {
        ui::hairline(p)
    };
    ui::draw_bordered_card(frame, search, 7.0, bd, ui::composer_surface(p), area);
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
        Rect::new(search.x + 24.0, search.y, (search.w - 30.0).max(20.0), search.h),
        &mut st.search,
        "搜索供应商、模型或接口地址…",
        focused,
    );
    if focused {
        app.ime.cursor = caret;
    }
    app.hits
        .agent
        .push(search, AgentHit::Connect(ConnectHit::SearchField));

    // 2. 校准列表游标并预计算每行高度（反查命中模型时加高以容纳匹配模型摘要）
    let rows = st.rows();
    st.cursor.sync(st.search.text(), rows.len());
    let viewport = Rect::new(
        area.x,
        search.bottom() + 10.0,
        area.w,
        (area.bottom() - search.bottom() - 10.0).max(1.0),
    );

    if rows.is_empty() {
        let note = Rect::new(viewport.x + 4.0, viewport.y + 4.0, viewport.w - 8.0, 26.0);
        let msg = format!(
            "没有匹配「{}」的已配置供应商，按 Esc 清空搜索或点击右上角添加",
            st.search.text().trim()
        );
        let shown = truncate_end(frame, &msg, app.fonts.ui_small, note.w);
        ui_text_small(frame, app, note.x, note, &shown, p.text_dim, viewport);
        return;
    }

    let mut row_specs: Vec<(usize, f32, f32, Vec<String>)> = Vec::with_capacity(rows.len());
    let mut total_h = 0.0_f32;
    for &hit in &rows {
        let ConnectHit::EditProvider(idx) = hit else {
            continue;
        };
        let hits = st.matched_models_for_provider(idx);
        let h = if hits.is_empty() { ROW_BASE_H } else { ROW_HITS_H };
        row_specs.push((idx, total_h, h, hits));
        total_h += h;
    }

    if let Some(&(_, cy, ch, _)) = row_specs.get(st.cursor.index) {
        st.cursor.reveal_row(&mut st.scroll, cy, ch, viewport.h);
    }
    let max_scroll = (total_h - viewport.h).max(0.0);
    st.scroll = st.scroll.clamp(0.0, max_scroll);

    let list_w = if max_scroll > 0.5 {
        (viewport.w - SCROLLBAR_THUMB - 6.0).max(160.0)
    } else {
        viewport.w
    };

    // 3. 绘制 Magpie `.list` 圆角卡片外框（高度紧贴实际行数，不拉伸空白框）
    let card_h = total_h.min(viewport.h);
    let list_card = Rect::new(viewport.x, viewport.y, list_w, card_h);
    let card_bg = ui::composer_surface(p);
    ui::draw_bordered_card(frame, list_card, 10.0, ui::soft_divider(p), card_bg, viewport);
    let inner_clip = list_card.inset(1.0, 1.0);

    for (pos, (prov_idx, top_y, h, matched_models)) in row_specs.into_iter().enumerate() {
        let row = Rect::new(list_card.x + 1.0, list_card.y + top_y - st.scroll, list_w - 2.0, h);
        if row.bottom() < inner_clip.y || row.y > inner_clip.bottom() {
            continue;
        }
        let clip = row.intersect(inner_clip);
        if pos > 0 && row.y >= inner_clip.y {
            frame.rect(
                Rect::new(row.x + 12.0, row.y, (row.w - 24.0).max(0.0), 1.0),
                ui::soft_divider(p),
            );
        }

        let edit_hit = AgentHit::Connect(ConnectHit::EditProvider(prov_idx));
        let act_hit = AgentHit::Connect(ConnectHit::ActivateProvider(prov_idx));
        let selected = pos == st.cursor.index;
        let row_hovered =
            (hover == Some(edit_hit) || hover == Some(act_hit)) && row.contains(mx, my);
        if selected || row_hovered {
            let bg = if selected {
                ui::neutral_selected(p, card_bg)
            } else {
                p.hover
            };
            frame.rect_clipped(row.inset(3.0, 2.0), 7.0, bg, clip);
        }

        // 先注册整行编辑命中，再在 draw_provider_row 中覆盖注册右侧「启用」按钮
        app.hits.agent.push(clip, edit_hit);
        draw_provider_row(
            app,
            frame,
            row,
            clip,
            st,
            prov_idx,
            &matched_models,
            hover,
            (mx, my),
        );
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
            ROW_BASE_H,
            viewport,
        );
    }
}

/// 绘制单条 Magpie 风格已配置供应商行。
#[allow(clippy::too_many_arguments)]
fn draw_provider_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    st: &ConnectModalState,
    index: usize,
    matched_models: &[String],
    hover: Option<AgentHit>,
    mouse: (f32, f32),
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let rec = &st.snapshot.providers[index];
    let (kind, display_name, _) = classify_provider_record(rec);
    let cy = row.y + row.h / 2.0;

    // 1. 左侧柔和图标圆角底槽 + 品牌矢量图标/分类几何线框图标
    let icon_box = Rect::new(row.x + 12.0, cy - 15.0, 30.0, 30.0);
    frame.rect_clipped(icon_box, 7.0, ui::soft_surface(p), clip);
    draw_provider_icon(
        app,
        frame,
        &rec.id,
        &display_name,
        &rec.base_url,
        kind,
        icon_box,
        18.0,
        p.text,
        icon_box.intersect(clip),
    );

    // 2. 右侧控件组（由右向左排布）：右箭头 › -> 启用/默认按钮 -> Magpie 脱敏密钥胶囊
    let mut right = row.right() - 10.0;
    let chev_cx = right - 4.0;
    icons::chevron(
        frame,
        (chev_cx, cy),
        7.0,
        icons::Direction::Right,
        p.text_dim,
        clip,
    );
    right -= 16.0;

    let active_default = rec.is_default_provider && app.active_agent_backend_id() == "builtin";
    let btn_label = if active_default { "默认路由" } else { "启用" };
    let font_sm = Font::ui(app.fonts.ui_small);
    let btn_w = (frame.measure(font_sm, btn_label) + 18.0).clamp(48.0, 84.0);
    let btn_r = Rect::new(right - btn_w, cy - 11.0, btn_w, 22.0);
    let act_hit = AgentHit::Connect(ConnectHit::ActivateProvider(index));
    let btn_hov = hover == Some(act_hit) && btn_r.contains(mouse.0, mouse.1);
    let row_bg = ui::composer_surface(p);
    if active_default {
        let fill = over(
            row_bg,
            p.git_added.alpha(if btn_hov {
                if p.dark { 0.22 } else { 0.14 }
            } else if p.dark {
                0.15
            } else {
                0.09
            }),
        );
        let bd = over(row_bg, p.git_added.alpha(if p.dark { 0.36 } else { 0.28 }));
        ui::draw_bordered_card(frame, btn_r, 6.0, bd, fill, clip);
        ui_text_small(
            frame,
            app,
            btn_r.x + 9.0,
            btn_r,
            btn_label,
            p.git_added,
            btn_r.intersect(clip),
        );
    } else {
        let fill = if btn_hov {
            over(row_bg, p.hover)
        } else {
            row_bg
        };
        let bd = if btn_hov {
            over(row_bg, p.accent.alpha(0.55))
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(frame, btn_r, 6.0, bd, fill, clip);
        ui_text_small(
            frame,
            app,
            btn_r.x + 9.0,
            btn_r,
            btn_label,
            p.accent,
            btn_r.intersect(clip),
        );
    }
    app.hits.agent.push(btn_r.intersect(clip), act_hit);
    right = btn_r.x - 8.0;

    // 宽屏显示 Magpie `.key` 脱敏密钥 / 免密钥 / 待填密钥胶囊
    let key_status = key_pill_status(rec);
    if row.w >= 390.0 {
        let (k_text, dot_col, text_col, bg_col) = match &key_status {
            KeyPillStatus::Set(masked) => (
                masked.as_str(),
                p.git_added,
                p.text_muted,
                ui::soft_surface(p),
            ),
            KeyPillStatus::NoKey => (
                "免密钥",
                p.text_dim.alpha(0.65),
                p.text_dim,
                ui::soft_surface(p),
            ),
            KeyPillStatus::Missing => (
                "待填密钥",
                p.warning,
                p.warning,
                p.warning.alpha(if p.dark { 0.18 } else { 0.13 }),
            ),
        };
        let max_pill_w = 116.0_f32;
        let text_max = (max_pill_w - 22.0).max(36.0);
        let shown_key = truncate_end(frame, k_text, app.fonts.ui_small, text_max);
        let pill_w = (frame.measure(font_sm, &shown_key) + 22.0).min(max_pill_w);
        if right - pill_w > icon_box.right() + 120.0 {
            let pill_r = Rect::new(right - pill_w, cy - 11.0, pill_w, 22.0);
            frame.rect_clipped(pill_r, 6.0, bg_col, clip);
            agent_icons::status_dot(frame, (pill_r.x + 9.0, cy), 2.8, dot_col, clip);
            ui_text_small(
                frame,
                app,
                pill_r.x + 16.0,
                pill_r,
                &shown_key,
                text_col,
                pill_r.intersect(clip),
            );
            right = pill_r.x - 8.0;
        }
    }

    // 3. 中部主体（`.who`）：名称 + 轻徽标 + `host · N 个模型` 副标题 + 可选反查命中行
    let x = icon_box.right() + 10.0;
    let avail = (right - x).max(40.0);
    let name_top = if matched_models.is_empty() {
        row.y + 8.0
    } else {
        row.y + 7.0
    };

    // 预留协议短徽标（当非默认 OpenAI Chat 协议且空间充裕时展示）
    let proto_badge = rec.api.and_then(|api| {
        let choice = ProtocolChoice::from_wire_api(api);
        if matches!(choice, ProtocolChoice::OpenAiCompletions | ProtocolChoice::Auto) {
            None
        } else {
            Some(protocol_short_label(choice))
        }
    });
    let mut name_limit = avail;
    let proto_w = proto_badge.map_or(0.0, |lbl| ui::measure_pill_w(app, frame, lbl) + 6.0);
    if proto_w > 0.0 && name_limit > proto_w + 76.0 {
        name_limit -= proto_w;
    }

    let shown_name = truncate_end(frame, &display_name, app.fonts.ui, name_limit);
    let name_w = frame.measure(Font::ui(app.fonts.ui), &shown_name);
    let name_r = Rect::new(x, name_top, name_limit, 18.0);
    ui_text(frame, app, x, name_r, &shown_name, p.text, clip);

    if let Some(proto_lbl) = proto_badge
        && avail > name_w + proto_w + 4.0
    {
        let _ = ui::draw_pill_badge(
            app,
            frame,
            x + name_w + 6.0,
            name_top + 9.0,
            proto_lbl,
            ui::soft_surface(p),
            None,
            p.text_dim,
            clip,
        );
    }

    let sub_text = if row.w < 390.0 {
        let k_short = match &key_status {
            KeyPillStatus::Set(_) => "已配密钥",
            KeyPillStatus::NoKey => "免密钥",
            KeyPillStatus::Missing => "待填密钥",
        };
        format!("{} · {} 个模型 · {k_short}", rec.host, rec.models.len())
    } else {
        format!("{} · {} 个模型", rec.host, rec.models.len())
    };
    let shown_sub = truncate_end(frame, &sub_text, app.fonts.ui_small, avail);
    ui_text_small(
        frame,
        app,
        x,
        Rect::new(x, name_top + 20.0, avail, 15.0),
        &shown_sub,
        p.text_dim,
        clip,
    );

    if !matched_models.is_empty() {
        let hits_line = format!("包含模型：{}", matched_models.join(", "));
        let shown_hits = truncate_end(frame, &hits_line, app.fonts.ui_small, avail);
        ui_text_small(
            frame,
            app,
            x,
            Rect::new(x, name_top + 37.0, avail, 15.0),
            &shown_hits,
            p.accent,
            clip,
        );
    }
}
