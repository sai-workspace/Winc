//! 【Winc Agent】【/web 网络搜索多供应商配置 GUI 浮层】
//! 提供紧凑可滚动的分组配置视图（与 sai-tui 共享 agent.json -> web）：
//! 1. 顶部状态条：当前默认搜索/抓取供应商胶囊与热重载说明；
//! 2. 卡片 1（默认路由）：搜索/抓取供应商芯片、回退链、回退直连开关与全局超时；
//! 3. 卡片 2（DeepSeek）：API Key 与接口地址；
//! 4. 卡片 3（Keenable）：API Key、接口地址、搜索模式、内容过滤、摘要上限、应用名、缓存时限与禁用卡片；
//! 5. 固定底栏：恢复默认、取消与保存并热重载（Ctrl/Cmd+S）。

use cpui_render::{Color, Font, Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::web_panel::{WebFormField, WebHit, WebModalState};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::icons;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text_small,
};

/// 绘制 /web 网络搜索配置模态窗口。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "网络搜索配置 (/web)");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(220.0),
        (card.bottom() - top_y - 14.0).max(200.0),
    );
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::Web(st) = &mut modal {
        let modal_focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
        let footer_h = 34.0;
        let note_h = if st.status_note.is_some() { 22.0 } else { 0.0 };
        let footer_y = body.bottom() - footer_h;
        let viewport = Rect::new(
            body.x,
            body.y,
            body.w,
            (footer_y - note_h - 8.0 - body.y).max(120.0),
        );

        // 1. 顶部状态条：当前默认搜索供应商胶囊 + 共享配置说明
        let status_r = Rect::new(body.x, body.y, body.w, 22.0);
        let cy = status_r.y + status_r.h / 2.0;
        let pill_bg = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.18 } else { 0.11 });
        let pill_bd = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.36 } else { 0.28 });
        let after_pill = ui::draw_pill_badge(
            app,
            frame,
            status_r.x,
            cy,
            &st.search_provider,
            pill_bg,
            Some(pill_bd),
            p.accent,
            viewport,
        );
        let summary_w = (status_r.right() - after_pill - 10.0).max(40.0);
        let summary = truncate_end(
            frame,
            "与 sai-tui 共享 agent.json -> web · 保存立即热重载，无需重启会话",
            app.fonts.ui_small,
            summary_w,
        );
        ui_text_small(frame, app, after_pill + 8.0, status_r, &summary, p.text_dim, viewport);

        // 2. 滚动内容区：按卡片纵向排布，所有命中区域裁剪到视口内
        let mut y = viewport.y + 30.0 - st.scroll;
        let clip = viewport;
        let inner_x = viewport.x + 12.0;
        let inner_w = (viewport.w - 24.0).max(120.0);

        // 2.1 卡片 1：默认路由与回退链
        let route_top = y;
        let route_idx = st
            .search_options
            .iter()
            .position(|id| id == &st.search_provider)
            .unwrap_or(0);
        let fetch_idx = st
            .fetch_options
            .iter()
            .position(|id| id == &st.fetch_provider)
            .unwrap_or(0);
        let route_h = 238.0;
        ui::draw_bordered_card(
            frame,
            Rect::new(viewport.x, route_top, viewport.w, route_h),
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            clip,
        );
        y = route_top + 9.0;
        label(app, frame, inner_x, y, inner_w, "默认搜索供应商 (web.searchProvider)", p.text_muted, clip);
        y += 20.0;
        let search_labels: Vec<&str> = st.search_options.iter().map(String::as_str).collect();
        draw_chips(
            app,
            frame,
            inner_x,
            y,
            inner_w,
            &search_labels,
            route_idx,
            |i| AgentHit::Web(WebHit::SelectSearch(i)),
            hover,
            clip,
            p,
        );
        y += 32.0;
        label(app, frame, inner_x, y, inner_w, "默认抓取供应商 (web.fetchProvider)", p.text_muted, clip);
        y += 20.0;
        let fetch_labels: Vec<&str> = st.fetch_options.iter().map(String::as_str).collect();
        draw_chips(
            app,
            frame,
            inner_x,
            y,
            inner_w,
            &fetch_labels,
            fetch_idx,
            |i| AgentHit::Web(WebHit::SelectFetch(i)),
            hover,
            clip,
            p,
        );
        y += 32.0;
        let half_w = (inner_w - 10.0) / 2.0;
        y = draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x,
            y,
            half_w,
            "搜索回退链（逗号分隔）",
            WebFormField::FallbackSearch,
            hover,
            p,
        );
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x + half_w + 10.0,
            y,
            half_w,
            "抓取回退链（逗号分隔）",
            WebFormField::FallbackFetch,
            hover,
            p,
        );
        y += 58.0;
        // 回退直连开关 + 超时输入框并排
        let toggle_w = (inner_w * 0.56).max(140.0);
        let toggle_r = Rect::new(inner_x, y, toggle_w, 30.0);
        let toggle_hit = AgentHit::Web(WebHit::ToggleDirectFallback);
        let toggle_hov = hover == Some(toggle_hit);
        if toggle_r.bottom() > clip.y && toggle_r.y < clip.bottom() {
            ui::draw_bordered_card(
                frame,
                toggle_r,
                6.0,
                if toggle_hov { p.accent.alpha(0.75) } else { ui::soft_divider(p) },
                if toggle_hov { ui::hover_over(ui::elevated_surface(p), p) } else { ui::elevated_surface(p) },
                clip,
            );
            icons::checkbox(
                frame,
                (toggle_r.x + 10.0, toggle_r.y + 9.0),
                st.fallback_to_direct_fetch.then_some(true),
                p.accent_fill,
                p.text_dim.alpha(0.65),
                p.text_on_accent,
                clip,
            );
            let shown = truncate_end(frame, "抓取失败回退 direct_http", app.fonts.ui_small, (toggle_w - 36.0).max(40.0));
            ui_text_small(frame, app, toggle_r.x + 26.0, toggle_r, &shown, p.text, clip);
            app.hits.agent.push(toggle_r.intersect(clip), toggle_hit);
        }
        let timeout_x = inner_x + toggle_w + 10.0;
        let timeout_w = (inner_w - toggle_w - 10.0).max(80.0);
        let timeout_focused = modal_focused && st.focused == WebFormField::TimeoutSecs;
        if y < clip.bottom() && y + 52.0 > clip.y {
            label(app, frame, timeout_x, y, timeout_w, "全局超时 (秒 · 3..=120)", p.text_muted, clip);
            let box_r = Rect::new(timeout_x, y + 18.0, timeout_w, 28.0);
            draw_field_box(app, frame, st, WebFormField::TimeoutSecs, box_r, "30", timeout_focused, hover, clip, p);
        }
        y = route_top + route_h + 10.0;

        // 2.2 卡片 2：DeepSeek 连接配置
        let ds_top = y;
        ui::draw_bordered_card(
            frame,
            Rect::new(viewport.x, ds_top, viewport.w, 108.0),
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            clip,
        );
        y = ds_top + 9.0;
        label(app, frame, inner_x, y, inner_w, "DeepSeek Search & Fetch（留空复用环境变量 / 模型供应商密钥）", p.text_muted, clip);
        y += 20.0;
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x,
            y,
            half_w,
            "DeepSeek API Key",
            WebFormField::DeepseekApiKey,
            hover,
            p,
        );
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x + half_w + 10.0,
            y,
            half_w,
            "DeepSeek 接口地址（默认 api.deepseek.com）",
            WebFormField::DeepseekBaseUrl,
            hover,
            p,
        );
        y = ds_top + 108.0 + 10.0;

        // 2.3 卡片 3：Keenable 连接与扩展参数
        let kn_top = y;
        let kn_h = 318.0;
        ui::draw_bordered_card(
            frame,
            Rect::new(viewport.x, kn_top, viewport.w, kn_h),
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            clip,
        );
        y = kn_top + 9.0;
        label(app, frame, inner_x, y, inner_w, "Keenable 独立搜索索引（留空 API Key 自动使用免密 /public 端点）", p.text_muted, clip);
        y += 20.0;
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x,
            y,
            half_w,
            "Keenable API Key",
            WebFormField::KeenableApiKey,
            hover,
            p,
        );
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x + half_w + 10.0,
            y,
            half_w,
            "Keenable 接口地址（默认 api.keenable.ai）",
            WebFormField::KeenableBaseUrl,
            hover,
            p,
        );
        y += 58.0;
        // 搜索模式与内容过滤芯片
        let mode_w = (inner_w - 10.0) / 2.0;
        label(app, frame, inner_x, y, mode_w, "搜索模式 (extra.mode)", p.text_muted, clip);
        label(app, frame, inner_x + mode_w + 10.0, y, mode_w, "内容过滤 (extra.moderation)", p.text_muted, clip);
        y += 20.0;
        draw_chips(
            app,
            frame,
            inner_x,
            y,
            mode_w,
            &["pro (默认)", "realtime (低延迟)"],
            usize::from(st.keenable_mode),
            |i| AgentHit::Web(WebHit::SelectMode(i)),
            hover,
            clip,
            p,
        );
        draw_chips(
            app,
            frame,
            inner_x + mode_w + 10.0,
            y,
            mode_w,
            &["关闭", "moderate", "strict"],
            usize::from(st.keenable_moderation),
            |i| AgentHit::Web(WebHit::SelectModeration(i)),
            hover,
            clip,
            p,
        );
        y += 32.0;
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x,
            y,
            half_w,
            "摘要上限 (180..=10000，留空默认)",
            WebFormField::KeenableSnippetMaxLength,
            hover,
            p,
        );
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x + half_w + 10.0,
            y,
            half_w,
            "免密应用名 X-Keenable-Title（默认 sai）",
            WebFormField::KeenableAppTitle,
            hover,
            p,
        );
        y += 58.0;
        draw_field_row(
            app,
            frame,
            st,
            modal_focused,
            clip,
            inner_x,
            y,
            half_w,
            "抓取缓存时限 (小时，留空不限)",
            WebFormField::KeenableFetchMaxAgeHours,
            hover,
            p,
        );
        // 禁用卡片开关
        let cards_r = Rect::new(inner_x + half_w + 10.0, y + 18.0, half_w, 28.0);
        let cards_hit = AgentHit::Web(WebHit::ToggleDisableCards);
        let cards_hov = hover == Some(cards_hit);
        if cards_r.bottom() > clip.y && cards_r.y < clip.bottom() {
            ui::draw_bordered_card(
                frame,
                cards_r,
                6.0,
                if cards_hov { p.accent.alpha(0.75) } else { ui::soft_divider(p) },
                if cards_hov { ui::hover_over(ui::elevated_surface(p), p) } else { ui::elevated_surface(p) },
                clip,
            );
            icons::checkbox(
                frame,
                (cards_r.x + 10.0, cards_r.y + 8.0),
                st.keenable_disable_cards.then_some(true),
                p.accent_fill,
                p.text_dim.alpha(0.65),
                p.text_on_accent,
                clip,
            );
            let shown = truncate_end(frame, "禁用自生成卡片 (disableCards)", app.fonts.ui_small, (half_w - 36.0).max(40.0));
            ui_text_small(frame, app, cards_r.x + 26.0, cards_r, &shown, p.text, clip);
            app.hits.agent.push(cards_r.intersect(clip), cards_hit);
        }

        // 3. 裁剪滚动偏移并绘制滚动条
        let content_h = (kn_top + kn_h + 10.0) - (viewport.y + 30.0);
        let max_scroll = (content_h - (viewport.h - 30.0)).max(0.0);
        st.scroll = st.scroll.clamp(0.0, max_scroll);
        super::draw_modal_scrollbar(
            app,
            frame,
            Rect::new(viewport.right() - 6.0, viewport.y + 28.0, 6.0, viewport.h - 28.0),
            st.scroll,
            content_h,
            (viewport.h - 30.0).max(1.0),
            24.0,
            viewport,
        );

        // 4. 状态反馈与固定底栏按钮
        if let Some((note, is_err)) = &st.status_note {
            let nr = Rect::new(body.x, footer_y - note_h - 2.0, body.w, 20.0);
            let shown = truncate_end(frame, note, app.fonts.ui_small, nr.w);
            let col = if *is_err { p.error } else { p.text_muted };
            ui_text_small(frame, app, nr.x, nr, &shown, col, body);
        }
        frame.rect_clipped(
            Rect::new(body.x, footer_y - 4.0, body.w, 1.0),
            0.0,
            ui::soft_divider(p),
            body,
        );
        let foot_ws = ui::fit_inline_button_widths(
            &[
                ui::action_button_w(app, frame, "恢复默认", 88.0),
                ui::action_button_w(app, frame, "取消", 64.0),
                ui::action_button_w(app, frame, "保存并热重载", 120.0),
            ],
            body.w,
            8.0,
            false,
        );
        let reset_r = Rect::new(body.x, footer_y + 2.0, foot_ws[0], 28.0);
        let reset_hit = AgentHit::Web(WebHit::ResetDefaults);
        draw_action_button(app, frame, reset_r, "恢复默认", ButtonRole::Normal, true, hover == Some(reset_hit));
        app.hits.agent.push(reset_r, reset_hit);
        let save_w = foot_ws[2];
        let save_r = Rect::new(body.right() - save_w, footer_y + 2.0, save_w, 28.0);
        let save_hit = AgentHit::Web(WebHit::Save);
        draw_action_button(app, frame, save_r, "保存并热重载", ButtonRole::Primary, true, hover == Some(save_hit));
        app.hits.agent.push(save_r, save_hit);
        let cancel_w = foot_ws[1];
        let cancel_r = Rect::new(save_r.x - cancel_w - 8.0, footer_y + 2.0, cancel_w, 28.0);
        let cancel_hit = AgentHit::Web(WebHit::Cancel);
        draw_action_button(app, frame, cancel_r, "取消", ButtonRole::Normal, true, hover == Some(cancel_hit));
        app.hits.agent.push(cancel_r, cancel_hit);
    }

    app.agent.modal = Some(modal);
}

/// 绘制小号字段标签。
#[allow(clippy::too_many_arguments)]
fn label(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    w: f32,
    text: &str,
    col: Color,
    clip: Rect,
) {
    let r = Rect::new(x, y, w, 18.0);
    let shown = truncate_end(frame, text, app.fonts.ui_small, w);
    ui_text_small(frame, app, r.x, r, &shown, col, clip);
}

/// 绘制单个文本字段行（标签 + 28px 输入框），返回下一行 y 坐标。
#[allow(clippy::too_many_arguments)]
fn draw_field_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    st: &mut WebModalState,
    modal_focused: bool,
    clip: Rect,
    x: f32,
    y: f32,
    w: f32,
    title: &str,
    field: WebFormField,
    hover: Option<AgentHit>,
    p: &winc_theme::Palette,
) -> f32 {
    if y + 52.0 > clip.y && y < clip.bottom() {
        let focused = modal_focused && st.focused == field;
        label(
            app,
            frame,
            x,
            y,
            w,
            title,
            if focused { p.text } else { p.text_muted },
            clip,
        );
        let box_r = Rect::new(x, y + 18.0, w, 28.0);
        draw_field_box(app, frame, st, field, box_r, "", focused, hover, clip, p);
    }
    y
}

/// 绘制单个 28px 单行输入框并注册点击命中。
#[allow(clippy::too_many_arguments)]
fn draw_field_box(
    app: &mut App,
    frame: &mut Frame<'_>,
    st: &mut WebModalState,
    field: WebFormField,
    box_r: Rect,
    placeholder: &str,
    focused: bool,
    _hover: Option<AgentHit>,
    clip: Rect,
    p: &winc_theme::Palette,
) {
    ui::draw_bordered_card(
        frame,
        box_r,
        6.0,
        if focused { p.accent } else { ui::hairline(p) },
        ui::composer_surface(p),
        clip,
    );
    let tf: &mut TextField = match field {
        WebFormField::FallbackSearch => &mut st.fallback_search,
        WebFormField::FallbackFetch => &mut st.fallback_fetch,
        WebFormField::TimeoutSecs => &mut st.timeout,
        WebFormField::DeepseekApiKey => &mut st.deepseek_api_key,
        WebFormField::DeepseekBaseUrl => &mut st.deepseek_base_url,
        WebFormField::KeenableApiKey => &mut st.keenable_api_key,
        WebFormField::KeenableBaseUrl => &mut st.keenable_base_url,
        WebFormField::KeenableSnippetMaxLength => &mut st.keenable_snippet_len,
        WebFormField::KeenableAppTitle => &mut st.keenable_app_title,
        WebFormField::KeenableFetchMaxAgeHours => &mut st.keenable_fetch_max_age,
    };
    let caret = draw_bar_field(app, frame, box_r.inset(8.0, 0.0), tf, placeholder, focused);
    if focused {
        app.ime.cursor = caret;
    }
    let hit_r = box_r.intersect(clip);
    if hit_r.w > 0.5 && hit_r.h > 0.5 {
        app.hits
            .agent
            .push(hit_r, AgentHit::Web(WebHit::Field(field.slot())));
    }
}

/// 绘制一行可选芯片（供应商 / 模式 / 内容过滤）。
#[allow(clippy::too_many_arguments)]
fn draw_chips(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    w: f32,
    labels: &[&str],
    selected: usize,
    hit_of: impl Fn(u8) -> AgentHit,
    hover: Option<AgentHit>,
    clip: Rect,
    p: &winc_theme::Palette,
) {
    if y + 24.0 <= clip.y || y >= clip.bottom() {
        return;
    }
    let font = Font::ui(app.fonts.ui_small);
    let n = labels.len().min(4);
    let mut widths = [0.0_f32; 4];
    for (i, lbl) in labels.iter().take(n).enumerate() {
        let cw = (frame.measure(font, lbl) + 16.0).round().min((w / n as f32).max(48.0));
        widths[i] = cw;
    }
    let mut cx = x;
    for (i, lbl) in labels.iter().take(n).enumerate() {
        let cw = widths[i].min((x + w - cx).max(0.0));
        if cw < 24.0 {
            break;
        }
        let cr = Rect::new(cx, y, cw, 24.0);
        let hit = hit_of(i as u8);
        let hov = hover == Some(hit);
        let active = selected == i;
        ui::draw_bordered_card(
            frame,
            cr,
            5.0,
            if active {
                p.accent
            } else if hov {
                p.accent.alpha(0.70)
            } else {
                ui::soft_divider(p)
            },
            if active {
                ui::tinted_surface(ui::elevated_surface(p), p.accent, if p.dark { 0.16 } else { 0.10 })
            } else if hov {
                ui::hover_over(ui::elevated_surface(p), p)
            } else {
                ui::elevated_surface(p)
            },
            clip,
        );
        let clipped = truncate_end(frame, lbl, app.fonts.ui_small, (cw - 12.0).max(8.0));
        ui_text_small(
            frame,
            app,
            cr.x + 7.0,
            cr,
            &clipped,
            if active { p.accent } else if hov { p.text } else { p.text_muted },
            clip,
        );
        app.hits.agent.push(cr.intersect(clip), hit);
        cx += cw + 6.0;
    }
}
