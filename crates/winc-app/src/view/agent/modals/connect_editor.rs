//! 【Winc Agent】【Magpie 风格单页供应商编辑器绘制】在一张紧凑可滚动表单中完成全部配置：
//! - 供应商 ID 与 Magpie 风格协议分段按钮（自动 / Chat / Responses / Anthropic / Gemini）；
//! - 本机服务地址 / 接口 Base URL 与带显隐切换的 API Key 输入框；
//! - 内联模型清单卡片（一键异步探测、筛选框、逗号分隔手填追加、勾选复选框与元信息徽标）；
//! - 固定底栏：删除（已有项）、取消、仅保存与「保存并切换」。

use cpui_render::{Font, Frame, Rect};
use winc_agent::kernel::discovery::ProtocolChoice;

use super::connect_editor_models::{draw_models_panel, measure_models_panel_height};
use super::draw_modal_scrollbar;
use crate::app::agent::connect::presets::protocol_short_label;
use crate::app::agent::connect::ConnectModalState;
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::icons;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text, ui_text_small,
};

/// 绘制 Magpie 风格单页本地供应商编辑器。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 可绘制主体矩形
/// - `st`: 本地供应商面板状态
pub(super) fn draw_editor(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    st: &mut ConnectModalState,
) {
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

    // 1. 顶部子标题行：返回按钮 + 供应商标题 + 说明 + 状态胶囊
    let head_h = 28.0;
    let back_w = ui::action_button_w(app, frame, "← 列表", 70.0);
    let back_r = Rect::new(area.x, area.y, back_w, 26.0);
    let back_hit = AgentHit::Connect(ConnectHit::BackToList);
    draw_action_button(
        app,
        frame,
        back_r,
        "← 列表",
        ButtonRole::Normal,
        true,
        hover == Some(back_hit) && back_r.contains(mx, my),
    );
    app.hits.agent.push(back_r, back_hit);

    let state_lbl = if ed.original_id.is_some() {
        "编辑中"
    } else if ed.is_local_server {
        "本机免密钥"
    } else {
        "新建供应商"
    };
    let badge_w = ui::measure_pill_w(app, frame, state_lbl);
    let badge_x = area.right() - badge_w;
    let _ = ui::draw_pill_badge(
        app,
        frame,
        badge_x,
        area.y + 13.0,
        state_lbl,
        ui::soft_surface(p),
        Some(ui::soft_divider(p)),
        if ed.is_local_server { p.git_added } else { p.text_muted },
        area,
    );

    let title_x = back_r.right() + 10.0;
    let title_avail = (badge_x - title_x - 8.0).max(40.0);
    let head_text = if ed.note.is_empty() {
        ed.title.clone()
    } else {
        format!("{} · {}", ed.title, ed.note)
    };
    let shown_head = truncate_end(frame, &head_text, app.fonts.ui, title_avail);
    ui_text(
        frame,
        app,
        title_x,
        Rect::new(title_x, area.y + 2.0, title_avail, 22.0),
        &shown_head,
        p.text,
        area,
    );

    // 2. 底部操作栏、固定反馈条（始终可见，不随模型列表滚出视口）与中间可滚动表单视口
    let footer_h = 34.0;
    let footer_y = area.bottom() - footer_h;
    let has_feedback = ed.error.is_some() || ed.test_feedback.is_some();
    let feedback_h = if has_feedback { 24.0 } else { 0.0 };
    let view_top = area.y + head_h + 8.0;
    let view_r = Rect::new(
        area.x,
        view_top,
        area.w,
        (footer_y - feedback_h - 8.0 - view_top).max(80.0),
    );
    let sb_w = 8.0;
    let filtered_models = ed.filtered_model_indices();
    let show_model_filter = !ed.models.is_empty();
    let model_row_h = 29.0;
    let models_box_h =
        measure_models_panel_height(filtered_models.len(), show_model_filter, model_row_h);
    let total_h = 54.0 + 56.0 + 56.0 + models_box_h + 32.0 + 8.0;
    let max_scroll = (total_h - view_r.h).max(0.0);
    ed.cursor.sync(ed.model_filter.text(), filtered_models.len());
    // 3. 长清单重新筛选时一并显示搜索框和首项，移动到后续行时只跟随游标
    let (target_y, target_h) = match ed.focused {
        ConnectFormField::ProviderId => (0.0, 48.0),
        ConnectFormField::BaseUrl => (54.0, 48.0),
        ConnectFormField::ApiKey => (110.0, 48.0),
        ConnectFormField::ManualModelId => (if show_model_filter { 234.0 } else { 202.0 }, 26.0),
        ConnectFormField::ModelFilter if ed.cursor.index == 0 => (202.0, 66.0 + model_row_h),
        ConnectFormField::ModelFilter => (268.0 + ed.cursor.index as f32 * model_row_h, model_row_h),
    };
    ed.cursor.reveal_row(&mut st.scroll, target_y, target_h, view_r.h);
    st.scroll = st.scroll.clamp(0.0, max_scroll);
    let content_w = if max_scroll > 0.5 {
        (view_r.w - sb_w - 6.0).max(180.0)
    } else {
        view_r.w
    };

    let mut y = view_r.y - st.scroll;

    // 3. 第 1 行：供应商 ID（左）+ Magpie 协议分段按钮（右）
    let id_w = (content_w * 0.36).clamp(112.0, 196.0);
    let proto_x = view_r.x + id_w + 10.0;
    let proto_w = (content_w - id_w - 10.0).max(120.0);

    draw_editor_field(
        app,
        frame,
        Rect::new(view_r.x, y, id_w, 48.0),
        "供应商 ID",
        "如 ollama / deepseek",
        &mut ed.provider_id,
        ConnectFormField::ProviderId,
        ed.focused,
        view_r,
    );
    draw_protocol_segments(app, frame, Rect::new(proto_x, y, proto_w, 48.0), ed.protocol, hover, view_r);
    y += 54.0;

    // 4. 第 2 行：服务地址 / Base URL
    let url_label = if ed.is_local_server {
        "服务地址（可改本机端口或局域网 IP）"
    } else {
        "接口地址 (Base URL)"
    };
    let url_ph = if ed.is_local_server {
        "例如 http://localhost:11434/v1"
    } else {
        "例如 https://api.openai.com/v1"
    };
    draw_editor_field(
        app,
        frame,
        Rect::new(view_r.x, y, content_w, 48.0),
        url_label,
        url_ph,
        &mut ed.base_url,
        ConnectFormField::BaseUrl,
        ed.focused,
        view_r,
    );
    y += 56.0;

    // 5. 第 3 行：API Key + 显隐切换按钮
    let key_label = if ed.is_local_server {
        "API Key（本机服务默认免密钥，可留空）"
    } else {
        "API Key（支持明文或 $ENV_VAR 环境变量）"
    };
    let key_ph = if ed.is_local_server {
        "可选 · 本机服务无需密钥"
    } else {
        "粘贴 API Key 或填写 $OPENAI_API_KEY"
    };
    let eye_lbl = if ed.key_visible { "隐藏" } else { "显示" };
    let eye_w = ui::action_button_w(app, frame, eye_lbl, 54.0);
    draw_editor_field(
        app,
        frame,
        Rect::new(view_r.x, y, (content_w - eye_w - 6.0).max(100.0), 48.0),
        key_label,
        key_ph,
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
            if ed.key_visible { "隐藏" } else { "显示" },
            ButtonRole::Normal,
            true,
            hover == Some(eye_hit),
        );
        app.hits.agent.push(eye_r.intersect(view_r), eye_hit);
    }
    y += 56.0;

    // 6. 第 4 行：内联模型列表卡片（探测按钮 + 手填追加 + 勾选清单）
    let mbox = Rect::new(view_r.x, y, content_w, models_box_h);
    if mbox.bottom() >= view_r.y && mbox.y <= view_r.bottom() {
        let card_bg = ui::tinted_surface(p.popup_bg, p.text_dim, if p.dark { 0.06 } else { 0.03 });
        ui::draw_bordered_card(frame, mbox, 8.0, ui::soft_divider(p), card_bg, view_r);
    }
    draw_models_panel(
        app,
        frame,
        mbox,
        ed,
        &filtered_models,
        show_model_filter,
        model_row_h,
        hover,
        view_r,
    );
    y += models_box_h + 8.0;

    // 7. 第 5 行：设为默认模型与本地路由复选框
    let def_r = Rect::new(view_r.x, y, content_w, 24.0);
    if def_r.bottom() >= view_r.y && def_r.y <= view_r.bottom() {
        let def_hit = AgentHit::Connect(ConnectHit::ToggleSetDefault);
        let def_hov = hover == Some(def_hit);
        if def_hov {
            frame.rect_clipped(def_r, 6.0, p.hover, view_r);
        }
        let cb = Rect::new(def_r.x + 2.0, def_r.y + 4.0, 15.0, 15.0);
        let cb_bg = if ed.set_default {
            p.accent
        } else {
            ui::composer_surface(p)
        };
        let cb_bd = if ed.set_default {
            p.accent
        } else if def_hov {
            p.accent.alpha(0.75)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(frame, cb, 4.0, cb_bd, cb_bg, view_r);
        if ed.set_default {
            icons::check(
                frame,
                (cb.x + cb.w / 2.0, cb.y + cb.h / 2.0),
                9.5,
                p.text_on_accent,
                cb.intersect(view_r),
            );
        }
        ui_text_small(
            frame,
            app,
            cb.right() + 8.0,
            def_r,
            "保存后设为默认模型并将默认启动路由设为本地供应商",
            if def_hov { p.text } else { p.text_muted },
            view_r,
        );
        app.hits.agent.push(def_r.intersect(view_r), def_hit);
    }

    // 8. 滚动条与固定在底栏上方的校验/连接测试反馈条（长列表下始终可见）
    if max_scroll > 0.5 {
        let track = Rect::new(
            view_r.right() - SCROLLBAR_THUMB,
            view_r.y + 2.0,
            SCROLLBAR_THUMB,
            (view_r.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(app, frame, track, st.scroll, total_h, view_r.h, 36.0, view_r);
    }

    if has_feedback {
        let fb_r = Rect::new(area.x, footer_y - feedback_h - 4.0, area.w, 20.0);
        let (msg, col) = if let Some(err) = ed.error.as_deref() {
            (err, p.error)
        } else if let Some((msg, is_err)) = ed.test_feedback.as_ref() {
            let c = if *is_err {
                p.error
            } else if ed.testing {
                p.text_muted
            } else {
                p.git_added
            };
            (msg.as_str(), c)
        } else {
            ("", p.text_muted)
        };
        let shown = truncate_end(frame, msg, app.fonts.ui_small, fb_r.w);
        ui_text_small(frame, app, fb_r.x, fb_r, &shown, col, area);
    }

    // 9. 固定底栏：左侧「删除（已有项）」+「测试连接」，右侧「取消 / 仅保存 / 保存并切换」
    frame.rect(
        Rect::new(area.x, footer_y - 4.0, area.w, 1.0),
        ui::soft_divider(p),
    );
    let btn_y = footer_y + 2.0;
    let btn_h = 28.0;
    let gap = 8.0;
    let has_del = ed.original_id.is_some();
    let test_lbl = if ed.testing { "测试中…" } else { "测试连接" };
    let mut foot_nat = Vec::with_capacity(5);
    if has_del {
        foot_nat.push(ui::action_button_w(app, frame, "删除", 56.0));
    }
    foot_nat.push(ui::action_button_w(app, frame, test_lbl, 82.0));
    foot_nat.push(ui::action_button_w(app, frame, "取消", 56.0));
    foot_nat.push(ui::action_button_w(app, frame, "仅保存", 68.0));
    foot_nat.push(ui::action_button_w(app, frame, "保存并切换", 96.0));
    let foot_ws = ui::fit_inline_button_widths(&foot_nat, area.w, gap, false);
    let mut fi = 0usize;

    let mut left_x = area.x;
    if has_del {
        let del_w = foot_ws[fi];
        fi += 1;
        let del_r = Rect::new(left_x, btn_y, del_w, btn_h);
        let del_hit = AgentHit::Connect(ConnectHit::DeleteProvider);
        draw_action_button(
            app,
            frame,
            del_r,
            "删除",
            ButtonRole::Destructive,
            true,
            hover == Some(del_hit),
        );
        app.hits.agent.push(del_r, del_hit);
        left_x = del_r.right() + gap;
    }

    let test_w = foot_ws[fi];
    fi += 1;
    let test_r = Rect::new(left_x, btn_y, test_w, btn_h);
    let test_hit = AgentHit::Connect(ConnectHit::TestConnection);
    draw_action_button(
        app,
        frame,
        test_r,
        test_lbl,
        ButtonRole::Normal,
        !ed.testing,
        !ed.testing && hover == Some(test_hit),
    );
    if !ed.testing {
        app.hits.agent.push(test_r, test_hit);
    }

    let cancel_w = foot_ws[fi];
    let save_w = foot_ws[fi + 1];
    let act_w = foot_ws[fi + 2];
    let act_r = Rect::new(area.right() - act_w, btn_y, act_w, btn_h);
    let save_r = Rect::new(act_r.x - gap - save_w, btn_y, save_w, btn_h);
    let cancel_r = Rect::new(save_r.x - gap - cancel_w, btn_y, cancel_w, btn_h);

    let cancel_hit = AgentHit::Connect(ConnectHit::BackToList);
    draw_action_button(
        app,
        frame,
        cancel_r,
        "取消",
        ButtonRole::Normal,
        true,
        hover == Some(cancel_hit) && cancel_r.contains(mx, my),
    );
    app.hits.agent.push(cancel_r, cancel_hit);

    let save_hit = AgentHit::Connect(ConnectHit::SaveOnly);
    draw_action_button(
        app,
        frame,
        save_r,
        "仅保存",
        ButtonRole::Normal,
        true,
        hover == Some(save_hit),
    );
    app.hits.agent.push(save_r, save_hit);

    let act_hit = AgentHit::Connect(ConnectHit::SaveAndActivate);
    draw_action_button(
        app,
        frame,
        act_r,
        "保存并切换",
        ButtonRole::Primary,
        true,
        hover == Some(act_hit),
    );
    app.hits.agent.push(act_r, act_hit);
}

/// 绘制 Magpie 风格线协议分段选择器（`segs`）。
fn draw_protocol_segments(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    current: ProtocolChoice,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let lbl_r = Rect::new(rect.x, rect.y, rect.w, 16.0);
    if lbl_r.bottom() >= clip.y && lbl_r.y <= clip.bottom() {
        ui_text_small(frame, app, lbl_r.x, lbl_r, "接口协议 (Wire API)", p.text_muted, clip);
    }
    let track = Rect::new(rect.x, rect.y + 18.0, rect.w, 28.0);
    if track.bottom() < clip.y || track.y > clip.bottom() {
        return;
    }
    ui::draw_bordered_card(frame, track, 6.0, ui::soft_divider(&p), ui::soft_surface(&p), clip);

    let all = ProtocolChoice::all();
    let seg_w = (track.w - 4.0) / all.len() as f32;
    for (idx, &proto) in all.iter().enumerate() {
        let sr = Rect::new(track.x + 2.0 + idx as f32 * seg_w, track.y + 2.0, seg_w, track.h - 4.0);
        let active = proto == current;
        let hit = AgentHit::Connect(ConnectHit::SelectProtocol(proto));
        let hov = hover == Some(hit);
        if active {
            ui::draw_bordered_card(frame, sr, 5.0, ui::hairline(&p), ui::elevated_surface(&p), clip);
        } else if hov {
            frame.rect_clipped(sr, 5.0, p.hover, clip);
        }
        let lbl = protocol_short_label(proto);
        let shown = truncate_end(frame, lbl, app.fonts.ui_small, (sr.w - 4.0).max(16.0));
        let tw = frame.measure(Font::ui(app.fonts.ui_small), &shown);
        ui_text_small(
            frame,
            app,
            sr.x + (sr.w - tw) / 2.0,
            sr,
            &shown,
            if active { p.text } else { p.text_dim },
            sr.intersect(clip),
        );
        app.hits.agent.push(sr.intersect(clip), hit);
    }
}

/// 绘制编辑器内的标准带标签单行输入框。
#[allow(clippy::too_many_arguments)]
fn draw_editor_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    placeholder: &str,
    tf: &mut TextField,
    field: ConnectFormField,
    focused: ConnectFormField,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let lbl_r = Rect::new(rect.x, rect.y, rect.w, 16.0);
    if lbl_r.bottom() >= clip.y && lbl_r.y <= clip.bottom() {
        let shown = truncate_end(frame, label, app.fonts.ui_small, rect.w);
        ui_text_small(frame, app, lbl_r.x, lbl_r, &shown, p.text_muted, clip);
    }
    let box_r = Rect::new(rect.x, rect.y + 18.0, rect.w, 28.0);
    if box_r.bottom() < clip.y || box_r.y > clip.bottom() {
        return;
    }
    let is_focus =
        app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && focused == field;
    let bd = if is_focus { p.accent } else { ui::hairline(&p) };
    ui::draw_bordered_card(frame, box_r, 6.0, bd, ui::composer_surface(&p), clip);
    let caret = draw_bar_field(app, frame, box_r.inset(8.0, 0.0), tf, placeholder, is_focus);
    if is_focus {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(
        box_r.intersect(clip),
        AgentHit::Connect(ConnectHit::EditorField(field)),
    );
}
