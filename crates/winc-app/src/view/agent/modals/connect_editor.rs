//! 【Winc Agent】【Magpie 风格单页供应商编辑器绘制】在一张紧凑可滚动表单中完成全部配置：
//! - 供应商 ID 与 Magpie 风格协议分段按钮（自动 / Chat / Responses / Anthropic / Gemini）；
//! - 本机服务地址 / 接口 Base URL 与带显隐切换的 API Key 输入框；
//! - 内联模型清单卡片（一键异步探测、筛选框、逗号分隔手填追加、勾选复选框与元信息徽标）；
//! - 固定底栏：删除（已有项）、取消、仅保存与「保存并切换」。

use cpui_render::{Font, Frame, Rect};
use winc_agent::kernel::discovery::ProtocolChoice;

use super::draw_modal_scrollbar;
use crate::app::agent::connect::presets::protocol_short_label;
use crate::app::agent::connect::{ConnectModalState, ProviderEditorState};
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::icons;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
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

    // 1. 顶部子标题行：返回按钮 + 供应商标题 + 说明 + 状态胶囊
    let head_h = 28.0;
    let back_r = Rect::new(area.x, area.y, 70.0, 26.0);
    let back_hit = AgentHit::Connect(ConnectHit::BackToList);
    draw_action_button(
        app,
        frame,
        back_r,
        "← 列表",
        ButtonRole::Normal,
        true,
        hover == Some(back_hit),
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

    // 2. 底部操作栏与中间可滚动表单视口
    let footer_h = 34.0;
    let footer_y = area.bottom() - footer_h;
    let view_top = area.y + head_h + 8.0;
    let view_r = Rect::new(
        area.x,
        view_top,
        area.w,
        (footer_y - 8.0 - view_top).max(80.0),
    );
    let sb_w = 8.0;
    let filtered_models = ed.filtered_model_indices();
    let show_model_filter = ed.models.len() > 6;
    let model_row_h = 29.0;
    let shown_model_rows = filtered_models.len().min(48);
    let models_box_h = 34.0
        + if show_model_filter { 34.0 } else { 0.0 }
        + 36.0
        + if shown_model_rows == 0 {
            28.0
        } else {
            shown_model_rows as f32 * model_row_h + 6.0
        };
    let err_h = if ed.error.is_some() { 26.0 } else { 0.0 };
    let total_h = 54.0 + 56.0 + 56.0 + models_box_h + 32.0 + err_h + 8.0;
    let max_scroll = (total_h - view_r.h).max(0.0);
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
    let eye_w = 54.0;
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
        let cb = Rect::new(def_r.x, def_r.y + 4.0, 15.0, 15.0);
        let cb_bg = if ed.set_default {
            p.accent
        } else {
            ui::composer_surface(p)
        };
        let cb_bd = if ed.set_default {
            p.accent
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
            p.text_muted,
            view_r,
        );
        app.hits.agent.push(def_r.intersect(view_r), def_hit);
    }
    y += 28.0;

    // 8. 校验或探测错误提示
    if let Some(err) = ed.error.as_deref() {
        let er = Rect::new(view_r.x, y, content_w, 22.0);
        if er.bottom() >= view_r.y && er.y <= view_r.bottom() {
            let shown = truncate_end(frame, err, app.fonts.ui_small, er.w);
            ui_text_small(frame, app, er.x, er, &shown, p.error, view_r);
        }
    }

    if max_scroll > 0.5 {
        let track = Rect::new(
            view_r.right() - SCROLLBAR_THUMB,
            view_r.y + 2.0,
            SCROLLBAR_THUMB,
            (view_r.h - 4.0).max(0.0),
        );
        draw_modal_scrollbar(app, frame, track, st.scroll, total_h, view_r.h, 36.0, view_r);
    }

    // 9. 固定底栏：左侧删除，右侧取消 / 仅保存 / 保存并切换
    frame.rect(
        Rect::new(area.x, footer_y - 4.0, area.w, 1.0),
        ui::soft_divider(p),
    );
    let btn_y = footer_y + 2.0;
    let btn_h = 28.0;
    if ed.original_id.is_some() {
        let del_r = Rect::new(area.x, btn_y, 72.0, btn_h);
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
    }

    let act_w = 104.0;
    let save_w = 78.0;
    let cancel_w = 66.0;
    let gap = 8.0;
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
        hover == Some(cancel_hit),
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

/// 绘制内联模型探测、手动追加与多选列表卡片。
#[allow(clippy::too_many_arguments)]
fn draw_models_panel(
    app: &mut App,
    frame: &mut Frame<'_>,
    mbox: Rect,
    ed: &mut ProviderEditorState,
    filtered: &[usize],
    show_filter: bool,
    row_h: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let inner_x = mbox.x + 10.0;
    let inner_w = (mbox.w - 20.0).max(100.0);
    let mut y = mbox.y + 6.0;

    // 1. 头部：已选模型计数 + 异步探测按钮
    let fetch_w = 88.0;
    let fetch_r = Rect::new(inner_x + inner_w - fetch_w, y, fetch_w, 24.0);
    if fetch_r.bottom() >= clip.y && fetch_r.y <= clip.bottom() {
        let sel_n = ed.selected_model_count();
        let hdr = format!("模型清单 · 已选 {sel_n} / 共 {}", ed.models.len());
        let hdr_r = Rect::new(inner_x, y, (fetch_r.x - inner_x - 8.0).max(40.0), 24.0);
        let shown = truncate_end(frame, &hdr, app.fonts.ui_small, hdr_r.w);
        ui_text_small(frame, app, hdr_r.x, hdr_r, &shown, p.text, clip);

        let fetch_hit = AgentHit::Connect(ConnectHit::FetchModels);
        draw_action_button(
            app,
            frame,
            fetch_r,
            if ed.fetching { "探测中…" } else { "探测模型" },
            ButtonRole::Normal,
            !ed.fetching,
            hover == Some(fetch_hit),
        );
        app.hits.agent.push(fetch_r.intersect(clip), fetch_hit);
    }
    y += 30.0;

    // 2. 可选模型筛选框（模型超过 6 个时展示）
    if show_filter {
        let fr = Rect::new(inner_x, y, inner_w, 26.0);
        if fr.bottom() >= clip.y && fr.y <= clip.bottom() {
            let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
                && ed.focused == ConnectFormField::ModelFilter;
            let bd = if focused { p.accent } else { ui::hairline(&p) };
            ui::draw_bordered_card(frame, fr, 6.0, bd, ui::composer_surface(&p), clip);
            let caret = draw_bar_field(
                app,
                frame,
                fr.inset(8.0, 0.0),
                &mut ed.model_filter,
                "筛选已探测模型…",
                focused,
            );
            if focused {
                app.ime.cursor = caret;
            }
            app.hits.agent.push(
                fr.intersect(clip),
                AgentHit::Connect(ConnectHit::EditorField(ConnectFormField::ModelFilter)),
            );
        }
        y += 32.0;
    }

    // 3. 手动添加模型 ID 输入行 +「+ 添加」按钮
    let add_w = 64.0;
    let man_r = Rect::new(inner_x, y, (inner_w - add_w - 6.0).max(80.0), 26.0);
    let add_r = Rect::new(man_r.right() + 6.0, y, add_w, 26.0);
    if man_r.bottom() >= clip.y && man_r.y <= clip.bottom() {
        let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
            && ed.focused == ConnectFormField::ManualModelId;
        let bd = if focused { p.accent } else { ui::hairline(&p) };
        ui::draw_bordered_card(frame, man_r, 6.0, bd, ui::composer_surface(&p), clip);
        let caret = draw_bar_field(
            app,
            frame,
            man_r.inset(8.0, 0.0),
            &mut ed.manual_model,
            "手动输入模型 ID（逗号分隔，如 qwen2.5-coder:32b）",
            focused,
        );
        if focused {
            app.ime.cursor = caret;
        }
        app.hits.agent.push(
            man_r.intersect(clip),
            AgentHit::Connect(ConnectHit::EditorField(ConnectFormField::ManualModelId)),
        );

        let add_hit = AgentHit::Connect(ConnectHit::AddManualModel);
        draw_action_button(
            app,
            frame,
            add_r,
            "+ 添加",
            ButtonRole::Normal,
            true,
            hover == Some(add_hit),
        );
        app.hits.agent.push(add_r.intersect(clip), add_hit);
    }
    y += 34.0;

    // 4. 模型多选行
    if filtered.is_empty() {
        let empty_r = Rect::new(inner_x, y, inner_w, 22.0);
        if empty_r.bottom() >= clip.y && empty_r.y <= clip.bottom() {
            let msg = if ed.fetching {
                "正在请求 /models 并匹配公开模型目录…"
            } else {
                "暂无模型，点击右上「探测模型」自动获取或直接在上方输入模型 ID"
            };
            ui_text_small(frame, app, empty_r.x, empty_r, msg, p.text_dim, clip);
        }
        return;
    }

    for (pos, &orig_idx) in filtered.iter().take(48).enumerate() {
        let rr = Rect::new(inner_x, y, inner_w, row_h - 2.0);
        y += row_h;
        if rr.bottom() < clip.y || rr.y > clip.bottom() {
            continue;
        }
        let m = &ed.models[orig_idx];
        let hit = AgentHit::Connect(ConnectHit::ToggleModel(pos));
        if hover == Some(hit) {
            frame.rect_clipped(rr, RADIUS_ROW, p.hover, clip);
        }
        let cb = Rect::new(rr.x + 4.0, rr.y + (rr.h - 14.0) / 2.0, 14.0, 14.0);
        ui::draw_bordered_card(
            frame,
            cb,
            3.5,
            if m.selected { p.accent } else { ui::hairline(&p) },
            if m.selected { p.accent } else { ui::composer_surface(&p) },
            clip,
        );
        if m.selected {
            icons::check(
                frame,
                (cb.x + cb.w / 2.0, cb.y + cb.h / 2.0),
                9.0,
                p.text_on_accent,
                cb.intersect(clip),
            );
        }

        let mut right_edge = rr.right() - 4.0;
        let meta = m.metadata_badge();
        if !meta.is_empty() {
            let mw = frame.measure(Font::ui(app.fonts.ui_small), &meta).min(160.0);
            let shown_meta = truncate_end(frame, &meta, app.fonts.ui_small, mw);
            ui_text_small(
                frame,
                app,
                right_edge - mw,
                rr,
                &shown_meta,
                p.text_dim,
                rr.intersect(clip),
            );
            right_edge = right_edge - mw - 8.0;
        }

        let lx = cb.right() + 8.0;
        let lw = (right_edge - lx).max(30.0);
        let id_shown = truncate_end(frame, &m.id, app.fonts.ui_small, lw);
        ui_text_small(
            frame,
            app,
            lx,
            rr,
            &id_shown,
            if m.selected { p.text } else { p.text_muted },
            rr.intersect(clip),
        );
        app.hits.agent.push(rr.intersect(clip), hit);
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
