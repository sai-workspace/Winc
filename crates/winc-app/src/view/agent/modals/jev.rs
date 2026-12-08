//! 【Winc Agent】【`/jev` System One 路由与权限审核 GUI 配置面板】
//! 提供接入凭据表单（Endpoint / API Key / Model）、语义路由开关与阈值参数、
//! 权限自动审核开关与置信度阈值参数、实时连接状态徽标以及保存热重载操作。

use cpui_render::{Color, Frame, Rect};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::jev_panel::{JevFormField, jev_defaults_hint};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::icons;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, truncate_end, ui_text_small,
};

/// 表单内单列输入框绘制辅助（标签 + 28px 原生输入盒 + 命中热区）。
#[allow(clippy::too_many_arguments)]
fn draw_jev_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    placeholder: &str,
    tf: &mut TextField,
    field: JevFormField,
    focused: JevFormField,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let lbl_r = Rect::new(rect.x, rect.y, rect.w, 16.0);
    let shown_lbl = truncate_end(frame, label, app.fonts.ui_small, rect.w);
    ui_text_small(frame, app, lbl_r.x, lbl_r, &shown_lbl, p.text_muted, clip);

    let box_r = Rect::new(rect.x, rect.y + 18.0, rect.w, 28.0);
    let is_focus = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && focused == field;
    if box_r.bottom() >= clip.y && box_r.y <= clip.bottom() {
        let input_bg = ui::composer_surface(&p);
        let border = if is_focus { p.accent } else { ui::hairline(&p) };
        ui::draw_bordered_card(frame, box_r, 6.0, border, input_bg, clip);
        let caret = draw_bar_field(app, frame, box_r.inset(8.0, 0.0), tf, placeholder, is_focus);
        if is_focus {
            app.ime.cursor = caret;
        }
        app.hits
            .agent
            .push(box_r.intersect(clip), AgentHit::JevField(field.slot()));
    }
}

/// 在卡片顶部绘制带复选框的开关标题行。
#[allow(clippy::too_many_arguments)]
fn draw_section_toggle(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    title: &str,
    enabled: bool,
    hit: AgentHit,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let hov = hover == Some(hit);
    if rect.bottom() >= clip.y && rect.y <= clip.bottom() {
        draw_button(frame, &p, rect, clip, hov, false);
        icons::checkbox(
            frame,
            (rect.x + 10.0, rect.y + rect.h / 2.0),
            enabled.then_some(true),
            p.accent,
            p.text_dim.alpha(0.65),
            p.text_on_accent,
            rect.intersect(clip),
        );
        let shown = truncate_end(frame, title, app.fonts.ui_small, (rect.w - 30.0).max(40.0));
        ui_text_small(
            frame,
            app,
            rect.x + 24.0,
            rect,
            &shown,
            p.text,
            rect.intersect(clip),
        );
        app.hits.agent.push(rect.intersect(clip), hit);
    }
}

/// 绘制 `/jev` System One 路由与权限审核交互配置浮层。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "Jev System One 路由与审核 (/jev)");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(160.0),
        (card.bottom() - top_y - 14.0).max(120.0),
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::Jev(st) = &mut modal {
        let (has_key, resolved_ep, resolved_model) = st.preview_connection_ready();
        let (def_ep, def_model) = jev_defaults_hint();

        // 1. 顶栏实时连接状态胶囊（已就绪 / 未配置密钥）+ 当前解析端点摘要
        let status_r = Rect::new(body.x, body.y, body.w, 22.0);
        let cy = status_r.y + status_r.h / 2.0;
        let (pill_lbl, pill_col) = if has_key {
            (
                "密钥已就绪",
                if p.dark {
                    Color::hex(0x4ADE80)
                } else {
                    Color::hex(0x16A34A)
                },
            )
        } else {
            ("未配置密钥", p.warning)
        };
        let pill_bg = ui::tinted_surface(p.popup_bg, pill_col, if p.dark { 0.18 } else { 0.11 });
        let pill_bd = ui::tinted_surface(p.popup_bg, pill_col, if p.dark { 0.36 } else { 0.28 });
        let after_pill =
            ui::draw_pill_badge(app, frame, status_r.x, cy, pill_lbl, pill_bg, Some(pill_bd), pill_col, body);
        let summary_w = (status_r.right() - after_pill - 10.0).max(40.0);
        let summary_raw = format!("{resolved_model} · {resolved_ep}");
        let shown_summary = truncate_end(frame, &summary_raw, app.fonts.ui_small, summary_w);
        ui_text_small(
            frame,
            app,
            after_pill + 8.0,
            status_r,
            &shown_summary,
            p.text_dim,
            body,
        );

        // 2. 固定底部按钮栏，中间视口支持顺滑滚轮与滚动条
        let footer_h = 34.0;
        let note_h = if st.status_note.is_some() { 22.0 } else { 0.0 };
        let footer_y = body.bottom() - footer_h;
        let view_top = status_r.bottom() + 8.0;
        let view_h = (footer_y - note_h - 8.0 - view_top).max(80.0);
        let view_r = Rect::new(body.x, view_top, body.w, view_h);
        let view_clip = view_r.intersect(body);

        // 三张分组配置卡精确总高度：接入卡(128) + 路由卡(158) + 审核卡(106) + 2*10 间距 = 412px
        let content_h = 416.0_f32;
        let max_scroll = (content_h - view_r.h).max(0.0);
        st.scroll = st.scroll.clamp(0.0, max_scroll);
        let has_sb = max_scroll > 0.5;
        let col_w = if has_sb {
            view_r.w - SCROLLBAR_THUMB - 8.0
        } else {
            view_r.w
        };
        let focused = st.focused;

        let mut y = view_r.y - st.scroll;

        // 2.1 分组卡 1：接入端点、密钥与模型
        let conn_card = Rect::new(view_r.x, y, col_w, 126.0);
        if conn_card.bottom() >= view_clip.y && conn_card.y <= view_clip.bottom() {
            ui::draw_bordered_card(
                frame,
                conn_card,
                8.0,
                ui::soft_divider(p),
                ui::soft_surface(p),
                view_clip,
            );
        }
        let ci = conn_card.inset(12.0, 10.0);
        draw_jev_field(
            app,
            frame,
            Rect::new(ci.x, ci.y, ci.w, 46.0),
            "System One Endpoint（留空使用官方地址）",
            def_ep,
            &mut st.endpoint,
            JevFormField::Endpoint,
            focused,
            view_clip,
        );
        let half_gap = 10.0;
        let key_w = ((ci.w - half_gap) * 0.62).round();
        let model_w = (ci.w - half_gap - key_w).max(60.0);
        draw_jev_field(
            app,
            frame,
            Rect::new(ci.x, ci.y + 54.0, key_w, 46.0),
            "API Key（留空读 $TYPESAFE_API_KEY）",
            "$TYPESAFE_API_KEY 或直接粘贴密钥",
            &mut st.api_key,
            JevFormField::ApiKey,
            focused,
            view_clip,
        );
        draw_jev_field(
            app,
            frame,
            Rect::new(ci.x + key_w + half_gap, ci.y + 54.0, model_w, 46.0),
            "Jev 模型 ID",
            def_model,
            &mut st.model,
            JevFormField::Model,
            focused,
            view_clip,
        );
        y = conn_card.bottom() + 10.0;

        // 2.2 分组卡 2：语义路由（Noul 工具/技能/记忆按需暴露）
        let route_card = Rect::new(view_r.x, y, col_w, 158.0);
        if route_card.bottom() >= view_clip.y && route_card.y <= view_clip.bottom() {
            ui::draw_bordered_card(
                frame,
                route_card,
                8.0,
                ui::soft_divider(p),
                ui::soft_surface(p),
                view_clip,
            );
        }
        let ri = route_card.inset(12.0, 10.0);
        draw_section_toggle(
            app,
            frame,
            Rect::new(ri.x, ri.y, ri.w, 28.0),
            "启用语义路由（按需暴露延迟工具、技能与记忆）",
            st.routing_enabled,
            AgentHit::JevToggleRouting,
            hover,
            view_clip,
        );
        let g3_w = ((ri.w - 16.0) / 3.0).floor().max(50.0);
        let row_a_y = ri.y + 36.0;
        draw_jev_field(
            app,
            frame,
            Rect::new(ri.x, row_a_y, g3_w, 46.0),
            "最低概率阈值 (0~1)",
            "0.50",
            &mut st.routing_threshold,
            JevFormField::RoutingThreshold,
            focused,
            view_clip,
        );
        draw_jev_field(
            app,
            frame,
            Rect::new(ri.x + g3_w + 8.0, row_a_y, g3_w, 46.0),
            "最多暴露工具数",
            "6",
            &mut st.routing_max_tools,
            JevFormField::RoutingMaxTools,
            focused,
            view_clip,
        );
        draw_jev_field(
            app,
            frame,
            Rect::new(ri.x + (g3_w + 8.0) * 2.0, row_a_y, ri.right() - (ri.x + (g3_w + 8.0) * 2.0), 46.0),
            "最多暴露技能数",
            "3",
            &mut st.routing_max_skills,
            JevFormField::RoutingMaxSkills,
            focused,
            view_clip,
        );
        let row_b_y = row_a_y + 52.0;
        let g2_w = ((ri.w - 10.0) / 2.0).floor().max(60.0);
        draw_jev_field(
            app,
            frame,
            Rect::new(ri.x, row_b_y, g2_w, 46.0),
            "最多暴露记忆条数",
            "3",
            &mut st.routing_max_memories,
            JevFormField::RoutingMaxMemories,
            focused,
            view_clip,
        );
        draw_jev_field(
            app,
            frame,
            Rect::new(ri.x + g2_w + 10.0, row_b_y, ri.right() - (ri.x + g2_w + 10.0), 46.0),
            "路由请求超时 (1~60 秒)",
            "15",
            &mut st.routing_timeout,
            JevFormField::RoutingTimeout,
            focused,
            view_clip,
        );
        y = route_card.bottom() + 10.0;

        // 2.3 分组卡 3：权限自动审核（Choice 高置信自动审批，不确定一律 fail-closed 转人工）
        let audit_card = Rect::new(view_r.x, y, col_w, 106.0);
        if audit_card.bottom() >= view_clip.y && audit_card.y <= view_clip.bottom() {
            ui::draw_bordered_card(
                frame,
                audit_card,
                8.0,
                ui::soft_divider(p),
                ui::soft_surface(p),
                view_clip,
            );
        }
        let ai = audit_card.inset(12.0, 10.0);
        draw_section_toggle(
            app,
            frame,
            Rect::new(ai.x, ai.y, ai.w, 28.0),
            "启用高置信自动权限审核（不确定一律转人工审批）",
            st.audit_enabled,
            AgentHit::JevToggleAudit,
            hover,
            view_clip,
        );
        let ag3_w = ((ai.w - 16.0) / 3.0).floor().max(50.0);
        let a_row_y = ai.y + 36.0;
        draw_jev_field(
            app,
            frame,
            Rect::new(ai.x, a_row_y, ag3_w, 46.0),
            "最低概率 (0.5~1)",
            "0.90",
            &mut st.audit_min_prob,
            JevFormField::AuditMinProb,
            focused,
            view_clip,
        );
        draw_jev_field(
            app,
            frame,
            Rect::new(ai.x + ag3_w + 8.0, a_row_y, ag3_w, 46.0),
            "最低置信度 (0.5~1)",
            "0.80",
            &mut st.audit_min_conf,
            JevFormField::AuditMinConf,
            focused,
            view_clip,
        );
        draw_jev_field(
            app,
            frame,
            Rect::new(
                ai.x + (ag3_w + 8.0) * 2.0,
                a_row_y,
                ai.right() - (ai.x + (ag3_w + 8.0) * 2.0),
                46.0,
            ),
            "审核超时 (1~30 秒)",
            "10",
            &mut st.audit_timeout,
            JevFormField::AuditTimeout,
            focused,
            view_clip,
        );

        if has_sb {
            let track = Rect::new(
                view_r.right() - SCROLLBAR_THUMB,
                view_r.y,
                SCROLLBAR_THUMB,
                view_r.h,
            );
            draw_modal_scrollbar(app, frame, track, st.scroll, content_h, view_r.h, 0.0, body);
        }

        // 3. 校验/保存状态反馈行
        if let Some((note, is_err)) = &st.status_note {
            let nr = Rect::new(body.x, footer_y - note_h - 2.0, body.w, 20.0);
            let shown = truncate_end(frame, note, app.fonts.ui_small, nr.w);
            let col = if *is_err { p.error } else { p.text_muted };
            ui_text_small(frame, app, nr.x, nr, &shown, col, body);
        }

        // 4. 固定底部操作栏（左：恢复默认；右：保存并热重载）
        frame.rect_clipped(
            Rect::new(body.x, footer_y - 4.0, body.w, 1.0),
            0.0,
            ui::soft_divider(p),
            body,
        );
        let foot_ws = ui::fit_inline_button_widths(
            &[
                ui::action_button_w(app, frame, "恢复默认", 88.0),
                ui::action_button_w(app, frame, "保存并热重载", 116.0),
            ],
            body.w,
            8.0,
            false,
        );
        let reset_r = Rect::new(body.x, footer_y + 2.0, foot_ws[0], 28.0);
        draw_action_button(
            app,
            frame,
            reset_r,
            "恢复默认",
            ButtonRole::Normal,
            true,
            hover == Some(AgentHit::JevResetDefaults),
        );
        app.hits.agent.push(reset_r, AgentHit::JevResetDefaults);

        let save_r = Rect::new(body.right() - foot_ws[1], footer_y + 2.0, foot_ws[1], 28.0);
        draw_action_button(
            app,
            frame,
            save_r,
            "保存并热重载",
            ButtonRole::Primary,
            true,
            hover == Some(AgentHit::JevSave),
        );
        app.hits.agent.push(save_r, AgentHit::JevSave);
    }

    app.agent.modal = Some(modal);
}
