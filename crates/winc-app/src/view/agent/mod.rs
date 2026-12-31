//! 【Winc Agent】【桌面视图入口】同时承载右侧停靠分栏与宽屏双栏（左线程栏 + 右主对话区）两种桌面布局模式。

mod workspace;
mod navigation;
mod bot_overview;
pub(crate) mod activity;
pub(crate) mod area_scrollbar;
pub(crate) mod child_view_banner;
mod compaction;
pub(crate) mod composer;
pub(crate) mod composer_popup;
pub(crate) mod composer_rich;
mod composer_toolbar;
pub(crate) mod composer_tray;
pub(crate) mod drawers;
mod question_card;
pub(crate) mod entry_rows;
mod goal_status;
pub(crate) mod goal_turn_row;
pub(crate) mod header;
pub(crate) mod history_edit_card;
pub(crate) mod icons;
pub(crate) mod markdown;
pub(crate) mod modals;
pub(crate) mod model_logo;
pub(crate) mod overview_model;
pub(crate) mod overview_rail;
pub(crate) mod pinned;
pub(crate) mod pinned_popovers;
pub(crate) mod rows;
pub(crate) mod sidebar;
mod sidebar_bots;
mod sidebar_selection;
mod sticky_bar;
pub(crate) mod sticky_fold;
pub(crate) mod sticky_fold_meta;
pub(crate) mod sticky_prompt;
pub(crate) mod timeline;
pub(crate) mod tool_card;
pub(crate) mod tool_cards;
pub(crate) mod tooltip;
pub(crate) mod turn_work;
pub(crate) mod ui;
mod usage_stats;
mod user_actions;
pub(crate) mod user_rich;
pub(crate) mod user_rich_cache;
pub(crate) mod user_rich_chips;
pub(crate) mod user_rich_parse;
pub(crate) mod wrap_cache;

use cpui_render::{Color, Font, Frame, Rect};

use crate::app::App;
use crate::view::{truncate_end, ui_text_small};

/// 【时间线】【画布底色】按 app 的工作区模式和主题返回会话背景，供面板和吸顶遮罩共用。
fn panel_background(app: &App) -> Color {
    let p = &app.palette;
    if app.agent_workspace_mode() && !p.dark {
        p.popup_bg
    } else {
        p.editor_bg
    }
}

/// 绘制右侧 Agent 停靠分栏（含可拖动分隔条与双栏/单栏自适应内容区）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
pub(in crate::view) fn draw_dock(app: &mut App, frame: &mut Frame<'_>) {
    if app.agent_workspace_mode() {
        workspace::draw_sides(app, frame);
    }
    let panel = app.layout.agent;
    if panel.w <= 1.0 || panel.h <= 1.0 {
        return;
    }

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    // 1. 停靠面板与编辑器之间的可拖动岛式间隙：静止态保持原生 `frame_bg` 留白与完整卡片圆角，
    //    仅在悬停或拖拽分隔区时居中绘制 3px 柔和强调色把手
    let divider = app.layout.agent_divider;
    if divider.w > 0.0 && divider.h > 0.0 && app.agent_divider_active() {
        let cx = divider.x + divider.w / 2.0;
        let grip_h = 36.0f32.min(divider.h * 0.25);
        let grip = Rect::new(
            (cx - 1.5).round(),
            divider.y + (divider.h - grip_h) / 2.0,
            3.0,
            grip_h,
        );
        frame.rounded(grip, 1.5, p.accent);
    }

    frame.surface(panel, panel_background(app));

    frame.within(panel, |frame| {
        if app.hub_page().is_some() {
            app.hits.agent.main_area = panel;
            app.hits.agent.modal_card = Some(panel);
            app.hits.agent.composer_card = None;
            modals::personal::draw(app, frame, panel);
            return;
        }
        if let Some(mut page) = app.agent.workspace_ui.usage.take() {
            app.hits.agent.main_area = panel;
            app.hits.agent.toast_anchor_y = panel.bottom();
            usage_stats::draw(app, frame, panel, &mut page);
            app.agent.workspace_ui.usage = Some(page);
            return;
        }
        // 2. 【Winc Agent】【工作区】先分配导航及当前 Bot 概览，再按剩余宽度排版对话
        let Some(main_area) = workspace::draw_columns(app, frame, panel) else {
            return;
        };

        app.hits.agent.main_area = main_area;

        // 3. 右侧主工作区垂直排布：顶栏（含多标签）-> 子视图模式或主对话时间线
        app.agent.fold_state.show_work = app.is_bot_thread();
        let header_bottom = header::draw_header(app, frame, main_area);
        if app.agent.child_view.is_some() {
            app.sync_active_child_view();
        }
        if app.agent.child_view.is_some() {
            let banner_h = child_view_banner::measure_banner_height(app);
            let composer = app
                .interactive_child_worker()
                .is_some()
                .then(|| composer::measure_composer_layout(app, frame, main_area.w, main_area.h));
            let foot_h = composer.as_ref().map_or_else(
                || child_view_banner::measure_footer_height(app),
                |layout| layout.height,
            );
            let avail_h = (main_area.bottom() - header_bottom).max(0.0);
            let b_h = banner_h.min(avail_h);
            let f_h = foot_h.min((avail_h - b_h).max(0.0));
            let mut banner_rect = Rect::new(main_area.x, header_bottom, main_area.w, b_h);
            let foot_rect = Rect::new(
                main_area.x,
                (main_area.bottom() - f_h).max(banner_rect.bottom()),
                main_area.w,
                f_h,
            );
            // 1. 【子代理】【审批问答】同一派发会话的子视图沿用底部问答抽屉
            let review_h = if app.agent.elicitation.as_ref().is_some_and(|el| el.is_review()) {
                drawers::measure_drawer_height(app, frame, main_area.w)
                    .min((foot_rect.y - banner_rect.bottom()).max(0.0))
            } else {
                0.0
            };
            let child_timeline_rect = Rect::new(
                main_area.x,
                banner_rect.bottom(),
                main_area.w,
                (foot_rect.y - banner_rect.bottom() - review_h).max(0.0),
            );
            app.hits.agent.composer_card = None;
            app.with_child_view_timeline(|app| {
                // 【子代理】【顶栏布局】使用子会话正文的列宽和导航留白
                let (x, width) = timeline::column_span_for_timeline(app, child_timeline_rect);
                banner_rect = Rect::new(x, header_bottom, width, b_h);
                timeline::draw_timeline(app, frame, child_timeline_rect, false);
            });
            child_view_banner::draw_banner(app, frame, banner_rect);
            if review_h > 0.0 {
                let drawer = Rect::new(main_area.x, foot_rect.y - review_h, main_area.w, review_h);
                drawers::draw_drawer(app, frame, drawer);
            }
            if let Some(layout) = composer {
                composer::draw_composer(app, frame, foot_rect, layout);
            } else {
                child_view_banner::draw_footer(app, frame, foot_rect);
            }
            app.hits.agent.toast_anchor_y = child_timeline_rect.bottom();
            return;
        }

        let comp_layout = composer::measure_composer_layout(app, frame, main_area.w, main_area.h);
        let composer_h = comp_layout.height;
        let queue_h = timeline::measure_queue_height(app);
        let drawer_h = drawers::measure_drawer_height(app, frame, main_area.w);
        let min_timeline = 48.0;
        let avail_below = (main_area.bottom() - header_bottom - min_timeline).max(0.0);
        let comp_h = composer_h.min((main_area.bottom() - header_bottom).max(0.0));
        let q_h = queue_h.min((avail_below - comp_h).max(0.0));
        let draw_h = drawer_h.min((avail_below - comp_h - q_h).max(0.0));

        let composer_rect = Rect::new(
            main_area.x,
            (main_area.bottom() - comp_h).max(header_bottom),
            main_area.w,
            comp_h,
        );
        let queue_rect = Rect::new(
            main_area.x,
            (composer_rect.y - q_h).max(header_bottom),
            main_area.w,
            q_h,
        );
        let drawer_rect = Rect::new(
            main_area.x,
            (queue_rect.y - draw_h).max(header_bottom),
            main_area.w,
            draw_h,
        );

        let timeline_bottom = if drawer_rect.h > 1.0 {
            drawer_rect.y
        } else if queue_rect.h > 1.0 {
            queue_rect.y
        } else {
            composer_rect.y
        };
        let timeline_rect = Rect::new(
            main_area.x,
            header_bottom,
            main_area.w,
            (timeline_bottom - header_bottom).max(0.0),
        );

        timeline::draw_timeline(app, frame, timeline_rect, app.can_edit_agent_history());
        pinned::draw_floating_hud(app, frame, timeline_rect);
        drawers::draw_drawer(app, frame, drawer_rect);
        timeline::draw_queue_strip(app, frame, queue_rect);
        composer::draw_composer(app, frame, composer_rect, comp_layout);
        composer_popup::draw_completion_popup(app, frame, main_area, composer_rect);

        // 4. 记录 Toast 锚点供顶层 `draw_overlay_toast` 在所有模态弹窗之上绘制，避免被弹窗底边遮挡
        let has_jump_btn = !app.agent.auto_follow && app.agent.timeline_max_scroll > 12.0;
        app.hits.agent.toast_anchor_y = timeline_rect.bottom() - if has_jump_btn { 36.0 } else { 0.0 };
    });
}

/// 在 Agent 模态弹窗之上绘制顶层微提示 Toast（若当前弹窗底栏已呈现相同状态提示则抑制重复绘制）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
pub(in crate::view) fn draw_overlay_toast(app: &App, frame: &mut Frame<'_>) {
    let area = app.hits.agent.main_area;
    if !app.agent.open || area.w <= 1.0 || area.h <= 1.0 {
        return;
    }
    let Some((msg, is_error, at)) = app.agent.toast.as_ref() else {
        return;
    };
    if at.elapsed().as_secs_f32() >= 4.0 {
        return;
    }
    // 1. 若当前打开的弹窗已在自身底部状态条展示同一条提示，避免画面出现两条重复反馈
    if modal_already_shows_note(app, msg) {
        return;
    }
    // 2. 弹窗打开时优先锚定在当前浮卡正上方（避免压盖弹窗正文）；无弹窗时沿用时间线锚点
    let (toast_area, anchor_y) = if let Some(card) = app.hits.agent.modal_card
        && app.agent.modal.is_some()
    {
        let top_room = card.y - app.layout.window.y;
        let y = if top_room >= 48.0 {
            card.y - 12.0
        } else {
            (card.bottom() - 20.0).max(card.y + 40.0)
        };
        (card, y)
    } else if app.hits.agent.toast_anchor_y > 0.0 {
        (area, app.hits.agent.toast_anchor_y)
    } else {
        (area, (area.bottom() - 96.0).max(area.y + 72.0))
    };
    draw_panel_toast(app, frame, toast_area, anchor_y, msg, *is_error);
}

/// 当设置浮层打开时，将最近产生的 Agent 操作轻提示绘制在设置卡片底部居中位置。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
pub(in crate::view) fn draw_settings_toast(app: &App, frame: &mut Frame<'_>) {
    if !app.settings.open {
        return;
    }
    let Some((msg, is_error, at)) = app.agent.toast.as_ref() else {
        return;
    };
    if at.elapsed().as_secs_f32() >= 4.0 || modal_already_shows_note(app, msg) {
        return;
    }
    let card = winc_layout::settings_card(app.layout.window, app.settings.offset);
    if card.w <= 120.0 || card.h <= 80.0 {
        return;
    }
    let anchor_y = (card.bottom() - 18.0).max(card.y + 44.0);
    draw_panel_toast(app, frame, card, anchor_y, msg, *is_error);
}

/// 判断当前激活的 Agent 模态弹窗是否已在自身状态栏展示与 `toast_msg` 相同的提示。
fn modal_already_shows_note(app: &App, toast_msg: &str) -> bool {
    use crate::app::agent::AgentModal;
    let note = match app.agent.modal.as_ref() {
        Some(AgentModal::Connect(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::AcpConfig(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::Skills(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::Memory(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::Jev(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::PromptConfig(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::CodeMode(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::Web(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::PersonalHub(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        Some(AgentModal::Btw(st)) => st.status_note.as_ref().map(|(s, _)| s.as_str()),
        _ => None,
    };
    note.is_some_and(|n| n.trim() == toast_msg.trim())
}

/// 在输入台正上方绘制柔和胶囊 Toast 反馈。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 主工作区矩形
/// - `above_y`: 悬浮定位基准纵坐标
/// - `msg`: 提示文案
/// - `is_error`: 是否为错误状态
fn draw_panel_toast(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    above_y: f32,
    msg: &str,
    is_error: bool,
) {
    let p = &*app.palette;
    let max_w = (area.w - 40.0).clamp(120.0, 420.0);
    let label = truncate_end(frame, msg, app.fonts.ui_small, max_w - 30.0);
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &label) + 30.0;
    let w = tw.min(max_w);
    let h = 28.0;
    let r = Rect::new(
        (area.x + (area.w - w) / 2.0).round(),
        (above_y - 38.0).max(area.y + 44.0).round(),
        w,
        h,
    );
    let (border, bg, ink) = if is_error {
        (
            p.error.alpha(0.40),
            ui::tinted_surface(p.popup_bg, p.error, 0.08),
            p.error,
        )
    } else {
        (ui::hairline(p), ui::elevated_surface(p), p.text)
    };
    ui::draw_elevated_card(frame, r, h / 2.0, border, bg, p.shadow, area);
    let dot_col = if is_error { p.error } else { p.git_added };
    icons::status_dot(frame, (r.x + 12.0, r.y + r.h / 2.0), 2.8, dot_col, r);
    ui_text_small(frame, app, r.x + 21.0, r, &label, ink, r);
}
