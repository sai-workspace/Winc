//! Agent 浮层模态弹窗分发入口与居中卡片容器辅助：
//! - `/connect` 供应商向导
//! - `/model`、`/effort`、`/mode`、`/acp`、`/sessions` 高级选择器
//! - `/tree` 会话分支树检查器
//! - `/goal` 长程目标设置与状态管理弹窗
//! - `/system-prompt` 系统提示词与工具审查弹窗
//! - `Ctrl/Cmd+K` 编辑器内联快速编辑悬浮条

pub(super) mod acp_config;
pub(super) mod btw;
pub(super) mod codemode;
pub(super) mod connect;
pub(super) mod connect_editor;
pub(super) mod connect_editor_models;
pub(super) mod connect_providers;
pub(super) mod context_charts;
pub(super) mod context_detail;
pub(super) mod context_detail_cards;
pub(super) mod context_window;
pub(super) mod goal;
pub(super) mod image_viewer;
pub(super) mod inline_edit;
pub(super) mod inspector;
pub(super) mod jev;
pub(super) mod memory;
pub(super) mod memory_detail;
pub(super) mod picker;
pub(super) mod picker_chrome;
pub(super) mod picker_context;
pub(super) mod prompt_config;
pub(super) mod route_hub;
pub(super) mod skills;
pub(super) mod tree;
pub(super) mod worker_detail;

use cpui_render::{Frame, Rect};

use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{center, draw_button, draw_card, ui_text};

/// 在编辑区之上绘制 `Ctrl/Cmd+K` 内联快速编辑浮条。
pub(in crate::view) fn draw_inline_edit(app: &mut App, frame: &mut Frame<'_>) {
    inline_edit::draw(app, frame);
}

/// 绘制当前已打开的 Agent 浮层（全部采用无全屏暗幕的局部锚定浮起卡片，不遮挡主编辑区）：
/// - `Picker` 紧贴对应触发按钮弹出；
/// - `Tree` / `Goal` / `Inspector` / `Connect` 锚定在 Agent 主工作区 `main_area` 内或对应顶栏按钮正下方。
pub(in crate::view) fn draw_modal(app: &mut App, frame: &mut Frame<'_>) {
    let Some(modal_kind) = modal_tag(app) else {
        app.hits.agent.modal_card = None;
        return;
    };

    // 1. 下拉选择器走触发锚定浮层
    if matches!(modal_kind, ModalKind::Picker) {
        picker::draw_anchored(app, frame);
        return;
    }

    let p = &*app.palette;
    if matches!(modal_kind, ModalKind::ImageViewer) {
        let win = app.layout.window;
        let scrim = cpui_render::Color::hex(0x000000).alpha(if p.dark { 0.48 } else { 0.28 });
        frame.rect(win, scrim);
    }
    let card = compute_scoped_modal_rect(app, modal_kind);
    draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
    app.hits.agent.modal_card = Some(card);

    match modal_kind {
        ModalKind::Connect => connect::draw(app, frame, card),
        ModalKind::Tree => tree::draw(app, frame, card),
        ModalKind::Goal => goal::draw(app, frame, card),
        ModalKind::Inspector => inspector::draw(app, frame, card),
        ModalKind::Context => context_window::draw(app, frame, card),
        ModalKind::Skills => skills::draw(app, frame, card),
        ModalKind::Memory => memory::draw(app, frame, card),
        ModalKind::Jev => jev::draw(app, frame, card),
        ModalKind::AcpConfig => acp_config::draw(app, frame, card),
        ModalKind::PromptConfig => prompt_config::draw(app, frame, card),
        ModalKind::CodeMode => codemode::draw(app, frame, card),
        ModalKind::ImageViewer => image_viewer::draw(app, frame, card),
        ModalKind::WorkerDetail => worker_detail::draw(app, frame, card),
        ModalKind::Btw => btw::draw(app, frame, card),
        ModalKind::Picker => unreachable!(),
    }
}

/// 将 `/tree`、`/goal`、`/system-prompt`、`/connect` 锚定在 Agent 主工作区 `main_area` 内，避免全局浮窗遮挡。
fn compute_scoped_modal_rect(app: &App, kind: ModalKind) -> Rect {
    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    let scope = if main.w >= 320.0 && main.h >= 240.0 {
        main
    } else {
        win
    };
    if matches!(kind, ModalKind::Context) {
        return compute_context_anchored_rect(app, scope, win);
    }
    if matches!(kind, ModalKind::ImageViewer) {
        let safe_w = (win.w - 36.0).max((win.w - 16.0).min(240.0)).max(240.0);
        let safe_h = (win.h - 36.0).max((win.h - 16.0).min(200.0)).max(200.0);
        let card_w = (win.w * 0.92)
            .clamp(360.0_f32.min(safe_w), 1560.0)
            .min(safe_w);
        let card_h = (win.h * 0.90)
            .clamp(300.0_f32.min(safe_h), 1040.0)
            .min(safe_h);
        return Rect::new(
            (win.x + (win.w - card_w) / 2.0).round(),
            (win.y + (win.h - card_h) / 2.0).round(),
            card_w.round(),
            card_h.round(),
        );
    }

    let (target_w, target_h, anchor_hit): (f32, f32, Option<AgentHit>) = match kind {
        ModalKind::Connect => (640.0, 552.0, None),
        ModalKind::Tree => (540.0, 484.0, Some(AgentHit::HeaderTree)),
        ModalKind::Goal => (480.0, 384.0, Some(AgentHit::PinnedHudTab(3))),
        ModalKind::Inspector => (660.0, 500.0, None),
        ModalKind::Skills => (620.0, 540.0, None),
        ModalKind::Memory => (740.0, 560.0, None),
        ModalKind::Jev => (560.0, 546.0, None),
        ModalKind::AcpConfig => (640.0, 552.0, None),
        ModalKind::PromptConfig => (640.0, 560.0, None),
        ModalKind::CodeMode => (560.0, 476.0, None),
        ModalKind::WorkerDetail => (580.0, 486.0, Some(AgentHit::PinnedHudTab(2))),
        ModalKind::Btw => (620.0, 500.0, None),
        ModalKind::Context | ModalKind::Picker | ModalKind::ImageViewer => unreachable!(),
    };
    let card_w = target_w.min((scope.w - 24.0).max(260.0)).min((win.w - 24.0).max(260.0));
    let card_h = target_h
        .min((scope.h - 68.0).max(220.0))
        .min((win.h - 48.0).max(220.0));

    let (raw_x, raw_y) = if let Some(hit) = anchor_hit
        && let Some(anchor) = app.hits.agent.hit_rect(hit)
    {
        (anchor.right() - card_w, anchor.bottom() + 8.0)
    } else {
        (
            scope.x + (scope.w - card_w) / 2.0,
            scope.y + 46.0 + ((scope.h - 58.0 - card_h).max(0.0) * 0.25),
        )
    };

    let min_x = (scope.x + 12.0).max(win.x + 10.0);
    let max_x = (scope.right() - card_w - 12.0)
        .min(win.right() - card_w - 10.0)
        .max(min_x);
    let min_y = (scope.y + 42.0).max(win.y + 12.0);
    let max_y = (scope.bottom() - card_h - 12.0)
        .min(win.bottom() - card_h - 12.0)
        .max(min_y);
    Rect::new(
        raw_x.clamp(min_x, max_x).round(),
        raw_y.clamp(min_y, max_y).round(),
        card_w,
        card_h,
    )
}

/// 将上下文窗口紧贴锚定在输入台正上方（跟随输入框水平与垂直位置，不垂直居中且绝不遮挡输入区）。
fn compute_context_anchored_rect(app: &App, scope: Rect, win: Rect) -> Rect {
    let composer = app.hits.agent.composer_card;
    let meter = app.hits.agent.hit_rect(AgentHit::ComposerContextMeter);
    let anchor_bottom = composer
        .map(|c| c.y - 8.0)
        .or_else(|| meter.map(|m| m.y - 10.0))
        .unwrap_or(scope.bottom() - 96.0);

    let min_y = (scope.y + 42.0).max(win.y + 12.0);
    let avail_h = (anchor_bottom - min_y).max(260.0);
    let target_w = composer.map_or(780.0, |c| c.w.clamp(660.0, 800.0));
    let card_w = target_w
        .min((scope.w - 24.0).max(260.0))
        .min((win.w - 24.0).max(260.0));
    let card_h = 588.0_f32.min(avail_h).min((win.h - 48.0).max(240.0));

    let raw_x = if let Some(c) = composer {
        c.x + (c.w - card_w) / 2.0
    } else if let Some(m) = meter {
        m.right() - card_w
    } else {
        scope.x + (scope.w - card_w) / 2.0
    };
    let raw_y = anchor_bottom - card_h;

    let min_x = (scope.x + 12.0).max(win.x + 10.0);
    let max_x = (scope.right() - card_w - 12.0)
        .min(win.right() - card_w - 10.0)
        .max(min_x);
    let max_y = (anchor_bottom - card_h).max(min_y);

    Rect::new(
        raw_x.clamp(min_x, max_x).round(),
        raw_y.clamp(min_y, max_y).round(),
        card_w,
        card_h,
    )
}

/// 在局部浮层列表/视口右侧绘制可点击跳转与拖拽的原生圆角滚动条，并同步命中元数据。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_modal_scrollbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    track: Rect,
    scroll_px: f32,
    content_px: f32,
    viewport_px: f32,
    row_h: f32,
    clip: Rect,
) {
    if track.h <= 20.0 || content_px <= viewport_px + 0.5 {
        return;
    }
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let active = app.agent_modal_dragging()
        || app.pointer.hover == Hover::Scrollbar(crate::layout::Scrollbar::AgentModal);

    app.hits.agent.modal_scrollbar_track = track;
    app.hits.agent.modal_scroll_content = content_px;
    app.hits.agent.modal_scroll_viewport = viewport_px;
    app.hits.agent.modal_scroll_row_h = row_h;

    if let Some(thumb) = crate::layout::scrollbar_thumb(track, scroll_px, content_px) {
        if active {
            frame.rect_clipped(
                track,
                crate::theme::SCROLLBAR_THUMB / 2.0,
                ui::soft_divider(p),
                clip,
            );
        }
        let col = if active { p.scrollbar_active } else { p.scrollbar };
        frame.rect_clipped(thumb, crate::theme::SCROLLBAR_THUMB / 2.0, col, clip);
        app.hits.agent.modal_scrollbar_thumb = thumb;
    }
}

#[derive(Clone, Copy)]
enum ModalKind {
    Connect,
    Picker,
    Tree,
    Goal,
    Inspector,
    Context,
    Skills,
    Memory,
    Jev,
    AcpConfig,
    PromptConfig,
    CodeMode,
    ImageViewer,
    WorkerDetail,
    Btw,
}

fn modal_tag(app: &App) -> Option<ModalKind> {
    match app.agent.modal.as_ref()? {
        AgentModal::Connect(_) => Some(ModalKind::Connect),
        AgentModal::Picker(_) => Some(ModalKind::Picker),
        AgentModal::Tree(_) => Some(ModalKind::Tree),
        AgentModal::Goal(_) => Some(ModalKind::Goal),
        AgentModal::Inspector(_) => Some(ModalKind::Inspector),
        AgentModal::Context(_) => Some(ModalKind::Context),
        AgentModal::Skills(_) => Some(ModalKind::Skills),
        AgentModal::Memory(_) => Some(ModalKind::Memory),
        AgentModal::Jev(_) => Some(ModalKind::Jev),
        AgentModal::AcpConfig(_) => Some(ModalKind::AcpConfig),
        AgentModal::PromptConfig(_) => Some(ModalKind::PromptConfig),
        AgentModal::CodeMode(_) => Some(ModalKind::CodeMode),
        AgentModal::ImageViewer(_) => Some(ModalKind::ImageViewer),
        AgentModal::WorkerDetail(_) => Some(ModalKind::WorkerDetail),
        AgentModal::Btw(_) => Some(ModalKind::Btw),
    }
}

/// 绘制全部模态弹窗共用的头部标题、主图标与校准尺寸右上角关闭按钮，返回主体内容起点 `y`。
pub(super) fn draw_modal_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    title: &str,
) -> f32 {
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let head = Rect::new(card.x + 18.0, card.y + 12.0, card.w - 36.0, 28.0);
    let cy = head.y + head.h / 2.0;
    icons::sparkle(frame, (head.x + 8.0, cy), p.accent, head);
    ui_text(frame, app, head.x + 22.0, head, title, p.text, head);
    let close_r = Rect::new(head.right() - 26.0, head.y + 1.0, 26.0, 26.0);
    draw_button(
        frame,
        p,
        close_r,
        head,
        hover == Some(AgentHit::ModalClose),
        false,
    );
    icons::close(frame, center(close_r), 8.0, p.text_muted, head);
    app.hits.agent.push(close_r, AgentHit::ModalClose);

    let line = Rect::new(card.x, head.bottom() + 8.0, card.w, 1.0);
    frame.rect(line, ui::soft_divider(p));
    line.bottom() + 12.0
}
