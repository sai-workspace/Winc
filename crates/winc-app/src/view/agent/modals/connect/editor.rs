//! 【Winc Agent】【Magpie 风格单页供应商编辑器】在一张舒展有序的表单中完成供应商接入与编辑：
//! - 顶部标题栏（`.ehead`）：返回胶囊 + 供应商图标 + 名称与说明 + 状态轻徽标；
//! - 主体表单：宽屏左标签右控件对齐（窄屏自动堆叠），原生 `segment_track` 协议分段、显隐切换密钥框与 curl 智能粘贴提示；
//! - 内联原厂分组模型芯片卡片（`editor_models`）+ 原生胶囊开关设置默认路由；
//! - 固定反馈胶囊条与底部操作栏（删除 / 测试连接 / 取消 / 仅保存 / 保存并切换）。

use cpui_render::{Font, Frame, Rect};

use super::super::draw_modal_scrollbar;
use super::editor_fields::{
    draw_editor_back_button, draw_editor_footer, draw_protocol_segments, draw_row_label,
    draw_stacked_field, draw_text_box, infer_editor_provider_kind,
};
use super::editor_models::{compute_models_panel_layout, draw_models_panel};
use crate::app::agent::connect::{ConnectModalState, ProvidersView};
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Hover};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::model_logo::draw_provider_icon;
use crate::view::agent::ui;
use crate::view::{ButtonRole, controls, draw_action_button, truncate_end, ui_text, ui_text_small};
use winc_theme::SCROLLBAR_THUMB;

const LABEL_COL_W: f32 = 66.0;
const LABEL_GAP: f32 = 10.0;

/// 【供应商编辑器】【绘制单页编辑器】渲染头部、可滚动表单与固定底部操作栏。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 可绘制主体区域
/// - `st`: 本地供应商状态机
pub(super) fn draw_editor(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    st: &mut ConnectModalState,
) {
    let origin = st.editor_origin();
    let has_added = !st.snapshot.providers.is_empty();
    let Some(ed) = st.editor.as_mut() else {
        return;
    };
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (mx, my) = app.mouse_position();

    // 1. 顶部编辑器标题栏（Magpie `.ehead`）：返回按钮 + 供应商图标 + 名称说明 + 状态胶囊
    let head_h = 30.0;
    let back_lbl = if origin == ProvidersView::List && has_added {
        "已添加"
    } else {
        "预设"
    };
    let back_r =
        draw_editor_back_button(app, frame, area.x, area.y, back_lbl, hover, (mx, my), area);

    let state_lbl = if ed.original_id.is_some() {
        "已配置"
    } else if ed.is_local_server {
        "本机免密钥"
    } else {
        "新建配置"
    };
    let badge_w = ui::measure_pill_w(app, frame, state_lbl);
    let badge_x = area.right() - badge_w;
    let _ = ui::draw_pill_badge(
        app,
        frame,
        badge_x,
        area.y + 14.0,
        state_lbl,
        ui::soft_surface(p),
        Some(ui::soft_divider(p)),
        if ed.is_local_server {
            p.git_added
        } else {
            p.text_muted
        },
        area,
    );

    let icon_r = Rect::new(back_r.right() + 10.0, area.y + 3.0, 22.0, 22.0);
    let pid_now = ed.provider_id.text().to_owned();
    let url_now = ed.base_url.text().to_owned();
    let kind = infer_editor_provider_kind(&pid_now, ed.is_local_server);
    draw_provider_icon(
        app,
        frame,
        &pid_now,
        &ed.title,
        &url_now,
        kind,
        icon_r,
        17.0,
        p.text,
        icon_r.intersect(area),
    );

    let title_x = icon_r.right() + 7.0;
    let title_avail = (badge_x - title_x - 8.0).max(40.0);
    let title_shown = truncate_end(frame, &ed.title, app.fonts.ui, title_avail);
    let title_w = frame.measure(Font::ui(app.fonts.ui), &title_shown);
    ui_text(
        frame,
        app,
        title_x,
        Rect::new(title_x, area.y + 2.0, title_avail, 22.0),
        &title_shown,
        p.text,
        area,
    );
    if !ed.note.is_empty() && title_avail > title_w + 40.0 {
        let note_x = title_x + title_w + 8.0;
        let note_avail = (title_avail - title_w - 8.0).max(0.0);
        let note_text = format!("· {}", ed.note);
        let shown_note = truncate_end(frame, &note_text, app.fonts.ui_small, note_avail);
        ui_text_small(
            frame,
            app,
            note_x,
            Rect::new(note_x, area.y + 3.0, note_avail, 20.0),
            &shown_note,
            p.text_dim,
            area,
        );
    }

    let head_div_y = area.y + head_h + 2.0;
    frame.rect(
        Rect::new(area.x, head_div_y, area.w, 1.0),
        ui::soft_divider(p),
    );

    // 2. 计算中间滚动视口、固定反馈条与底部操作栏几何
    let footer_h = if area.w < 430.0 { 64.0 } else { 34.0 };
    let footer_y = area.bottom() - footer_h;
    let has_feedback = ed.error.is_some() || ed.test_feedback.is_some();
    let feedback_h = if has_feedback { 28.0 } else { 0.0 };
    let view_top = head_div_y + 8.0;
    let view_r = Rect::new(
        area.x,
        view_top,
        area.w,
        (footer_y - feedback_h - 6.0 - view_top).max(1.0),
    );

    let listing = ed.model_listing();
    let wide_form = view_r.w >= 520.0;
    let base_h = if wide_form {
        // 宽屏 3 行紧凑对齐：ID+协议(34) + 地址(34) + Key含提示(46)
        34.0 + 34.0 + 46.0
    } else {
        // 窄屏堆叠 4 行：ID(48) + 协议(48) + 地址(48) + Key含提示(62)
        48.0 + 48.0 + 48.0 + 62.0
    };

    let request_h = super::request::height(ed.request.expanded);
    let form_top_h = base_h + request_h;
    // 先估算是否需要滚动条以确定准确内容宽，确保芯片换行与滚动高度完全一致
    let est_models = compute_models_panel_layout(frame, app.fonts.ui_small, ed, &listing, view_r.w);
    let est_total_h = form_top_h + est_models.total_h + 8.0 + 26.0 + 2.0;
    let content_w = if est_total_h > view_r.h {
        (view_r.w - SCROLLBAR_THUMB - 6.0).max(180.0)
    } else {
        view_r.w
    };
    let models_layout =
        compute_models_panel_layout(frame, app.fonts.ui_small, ed, &listing, content_w);
    let total_h = form_top_h + models_layout.total_h + 8.0 + 26.0 + 2.0;
    let max_scroll = (total_h - view_r.h).max(0.0);

    // 3. 同步键盘游标并将焦点字段或高亮模型芯片滚入视口
    ed.cursor
        .sync(ed.model_filter.text(), listing.visible_indices.len());
    let (target_y, target_h) = match ed.focused {
        ConnectFormField::ProviderId => (0.0, 34.0),
        ConnectFormField::BaseUrl => (if wide_form { 34.0 } else { 96.0 }, 34.0),
        ConnectFormField::ApiKey => (if wide_form { 68.0 } else { 144.0 }, 46.0),
        ConnectFormField::Request(id) => {
            let (top, h) = super::request::focus_row(id);
            (base_h + top, h)
        }
        ConnectFormField::ManualModelId => (form_top_h + models_layout.manual_row_y, 28.0),
        ConnectFormField::ModelFilter => {
            if let Some((cy, ch)) = models_layout.chip_band(ed.cursor.index) {
                (form_top_h + cy, ch)
            } else {
                (form_top_h, 64.0)
            }
        }
        _ => (0.0, 0.0),
    };
    ed.cursor
        .reveal_row(&mut st.scroll, target_y, target_h, view_r.h);
    st.scroll = st.scroll.clamp(0.0, max_scroll);

    let mut y = view_r.y - st.scroll;

    // 4. 绘制基础配置表单行（宽屏左右对齐 / 窄屏垂直堆叠）
    if wide_form {
        let ctrl_x = view_r.x + LABEL_COL_W + LABEL_GAP;
        let ctrl_w = (content_w - LABEL_COL_W - LABEL_GAP).max(200.0);
        let id_w = (ctrl_w * 0.29).clamp(112.0, 154.0);
        let proto_lbl_w = 54.0;
        let proto_track_x = ctrl_x + id_w + 12.0 + proto_lbl_w + 6.0;
        let proto_track_w = (view_r.x + content_w - proto_track_x).max(160.0);

        draw_row_label(app, frame, view_r.x, y, LABEL_COL_W, "供应商 ID", view_r);
        draw_text_box(
            app,
            frame,
            Rect::new(ctrl_x, y, id_w, 28.0),
            "如 ollama / deepseek",
            &mut ed.provider_id,
            ConnectFormField::ProviderId,
            ed.focused,
            view_r,
        );
        draw_row_label(
            app,
            frame,
            ctrl_x + id_w + 12.0,
            y,
            proto_lbl_w,
            "接口协议",
            view_r,
        );
        draw_protocol_segments(
            app,
            frame,
            Rect::new(proto_track_x, y, proto_track_w, 28.0),
            ed.protocol,
            hover,
            (mx, my),
            view_r,
        );
        y += 34.0;

        let url_lbl = if ed.is_local_server {
            "服务地址"
        } else {
            "接口地址"
        };
        let url_ph = if ed.is_local_server {
            "例如 http://localhost:11434/v1（可改端口或局域网 IP）"
        } else {
            "例如 https://api.openai.com/v1"
        };
        draw_row_label(app, frame, view_r.x, y, LABEL_COL_W, url_lbl, view_r);
        draw_text_box(
            app,
            frame,
            Rect::new(ctrl_x, y, ctrl_w, 28.0),
            url_ph,
            &mut ed.base_url,
            ConnectFormField::BaseUrl,
            ed.focused,
            view_r,
        );
        y += 34.0;

        draw_row_label(app, frame, view_r.x, y, LABEL_COL_W, "API Key", view_r);
        let eye_lbl = if ed.key_visible { "隐藏" } else { "显示" };
        let eye_w = ui::action_button_w(app, frame, eye_lbl, 52.0);
        let key_ph = if ed.is_local_server {
            "可选 · 本机服务默认免密钥"
        } else {
            "粘贴 API Key 或填写 $OPENAI_API_KEY"
        };
        draw_text_box(
            app,
            frame,
            Rect::new(ctrl_x, y, (ctrl_w - eye_w - 6.0).max(100.0), 28.0),
            key_ph,
            &mut ed.api_key,
            ConnectFormField::ApiKey,
            ed.focused,
            view_r,
        );
        let eye_r = Rect::new(ctrl_x + ctrl_w - eye_w, y, eye_w, 28.0);
        if eye_r.bottom() >= view_r.y && eye_r.y <= view_r.bottom() {
            let eye_hit = AgentHit::Connect(ConnectHit::ToggleKeyVisibility);
            draw_action_button(
                app,
                frame,
                eye_r,
                eye_lbl,
                ButtonRole::Normal,
                true,
                hover == Some(eye_hit) && eye_r.contains(mx, my),
            );
            app.hits.agent.push(eye_r.intersect(view_r), eye_hit);
        }
        let hint_r = Rect::new(ctrl_x + 2.0, y + 29.0, ctrl_w - 2.0, 15.0);
        if hint_r.bottom() >= view_r.y && hint_r.y <= view_r.bottom() {
            let hint = if ed.is_local_server {
                "本机服务默认免密钥可留空 · 也支持直接粘贴 curl 命令自动填充"
            } else {
                "支持明文密钥或 $ENV_VAR 环境变量 · 也支持直接粘贴 curl 命令自动填充"
            };
            let shown_h = truncate_end(frame, hint, app.fonts.ui_small, hint_r.w);
            ui_text_small(frame, app, hint_r.x, hint_r, &shown_h, p.text_dim, view_r);
        }
        y += 46.0;
    } else {
        draw_stacked_field(
            app,
            frame,
            Rect::new(view_r.x, y, content_w, 46.0),
            "供应商 ID",
            "如 ollama / deepseek",
            &mut ed.provider_id,
            ConnectFormField::ProviderId,
            ed.focused,
            view_r,
        );
        y += 48.0;
        let pl_r = Rect::new(view_r.x, y, content_w, 16.0);
        if pl_r.bottom() >= view_r.y && pl_r.y <= view_r.bottom() {
            ui_text_small(frame, app, pl_r.x, pl_r, "接口协议", p.text_muted, view_r);
        }
        draw_protocol_segments(
            app,
            frame,
            Rect::new(view_r.x, y + 18.0, content_w, 28.0),
            ed.protocol,
            hover,
            (mx, my),
            view_r,
        );
        y += 48.0;
        draw_stacked_field(
            app,
            frame,
            Rect::new(view_r.x, y, content_w, 46.0),
            if ed.is_local_server {
                "服务地址"
            } else {
                "接口地址"
            },
            "https://api.openai.com/v1",
            &mut ed.base_url,
            ConnectFormField::BaseUrl,
            ed.focused,
            view_r,
        );
        y += 48.0;
        let eye_lbl = if ed.key_visible { "隐藏" } else { "显示" };
        let eye_w = ui::action_button_w(app, frame, eye_lbl, 50.0);
        draw_stacked_field(
            app,
            frame,
            Rect::new(view_r.x, y, (content_w - eye_w - 6.0).max(80.0), 46.0),
            "API Key",
            "支持密钥、$ENV_VAR 或粘贴 curl",
            &mut ed.api_key,
            ConnectFormField::ApiKey,
            ed.focused,
            view_r,
        );
        let eye_r = Rect::new(view_r.x + content_w - eye_w, y + 18.0, eye_w, 28.0);
        if eye_r.bottom() >= view_r.y && eye_r.y <= view_r.bottom() {
            let eye_hit = AgentHit::Connect(ConnectHit::ToggleKeyVisibility);
            draw_action_button(
                app,
                frame,
                eye_r,
                eye_lbl,
                ButtonRole::Normal,
                true,
                hover == Some(eye_hit) && eye_r.contains(mx, my),
            );
            app.hits.agent.push(eye_r.intersect(view_r), eye_hit);
        }
        y += 62.0;
    }

    super::request::draw(
        app,
        frame,
        Rect::new(view_r.x, y, content_w, request_h),
        view_r,
        &mut ed.request,
        ed.focused,
        false,
    );
    y += request_h;

    // 5. 内联原厂分组模型芯片卡片
    let mbox = Rect::new(view_r.x, y, content_w, models_layout.total_h);
    if mbox.bottom() >= view_r.y && mbox.y <= view_r.bottom() {
        let card_bg =
            ui::tinted_surface(p.popup_bg, p.text_dim, if p.dark { 0.055 } else { 0.025 });
        ui::draw_bordered_card(frame, mbox, 10.0, ui::soft_divider(p), card_bg, view_r);
    }
    draw_models_panel(
        app,
        frame,
        mbox,
        ed,
        &listing,
        &models_layout,
        hover,
        (mx, my),
        view_r,
    );
    y += models_layout.total_h + 8.0;

    // 6. 默认路由胶囊开关行（使用原生 controls::switch）
    let def_r = Rect::new(view_r.x, y, content_w, 26.0);
    if def_r.bottom() >= view_r.y && def_r.y <= view_r.bottom() {
        let def_hit = AgentHit::Connect(ConnectHit::ToggleSetDefault);
        let def_hov = hover == Some(def_hit) && def_r.contains(mx, my);
        if def_hov {
            frame.rect_clipped(def_r, 7.0, p.hover, view_r);
        }
        let sw_r = Rect::new(def_r.x + 4.0, def_r.y + 6.0, 28.0, 16.0);
        controls::switch(
            frame,
            p,
            sw_r,
            if ed.set_default { 1.0 } else { 0.0 },
            view_r,
        );
        let lbl = "保存后设为默认模型，并将默认启动路由切回本地供应商";
        let shown_lbl = truncate_end(frame, lbl, app.fonts.ui_small, (def_r.w - 42.0).max(40.0));
        ui_text_small(
            frame,
            app,
            sw_r.right() + 9.0,
            def_r,
            &shown_lbl,
            if def_hov || ed.set_default {
                p.text
            } else {
                p.text_muted
            },
            view_r,
        );
        app.hits.agent.push(def_r.intersect(view_r), def_hit);
    }

    // 7. 滚动条与固定反馈条（柔色圆角胶囊，禁用尖角描边）
    if max_scroll > 0.5 {
        let track = Rect::new(
            view_r.right() - SCROLLBAR_THUMB,
            view_r.y + 2.0,
            SCROLLBAR_THUMB,
            (view_r.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(
            app, frame, track, st.scroll, total_h, view_r.h, 36.0, view_r,
        );
    }

    if has_feedback {
        let fb_r = Rect::new(area.x, footer_y - feedback_h - 4.0, area.w, 24.0);
        let (msg, fg, bg) = if let Some(err) = ed.error.as_deref() {
            (
                err,
                p.error,
                p.error.alpha(if p.dark { 0.16 } else { 0.09 }),
            )
        } else if let Some((msg, is_err)) = ed.test_feedback.as_ref() {
            if *is_err {
                (
                    msg.as_str(),
                    p.error,
                    p.error.alpha(if p.dark { 0.16 } else { 0.09 }),
                )
            } else if ed.testing {
                (msg.as_str(), p.text_muted, ui::soft_surface(p))
            } else {
                (
                    msg.as_str(),
                    p.git_added,
                    p.git_added.alpha(if p.dark { 0.16 } else { 0.10 }),
                )
            }
        } else {
            ("", p.text_muted, ui::soft_surface(p))
        };
        frame.rect_clipped(fb_r, 6.0, bg, area);
        agent_icons::status_dot(frame, (fb_r.x + 10.0, fb_r.y + fb_r.h / 2.0), 3.0, fg, fb_r);
        let shown = truncate_end(frame, msg, app.fonts.ui_small, (fb_r.w - 26.0).max(20.0));
        ui_text_small(frame, app, fb_r.x + 18.0, fb_r, &shown, fg, fb_r);
    }

    // 8. 固定底栏：左侧「删除 / 测试连接」，右侧「取消 / 仅保存 / 保存并切换」
    draw_editor_footer(app, frame, area, footer_y, ed, hover, (mx, my));
}
