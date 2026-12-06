//! Agent 浮层模态弹窗分发入口与居中卡片容器辅助：
//! - `/connect` 供应商向导
//! - `/model`、`/effort`、`/mode`、`/acp`、`/sessions` 高级选择器
//! - `/tree` 会话分支树检查器
//! - `/goal` 长程目标设置与状态管理弹窗
//! - `/system-prompt` 系统提示词与工具审查弹窗
//! - `Ctrl/Cmd+K` 编辑器内联快速编辑悬浮条

pub(super) mod connect;
pub(super) mod goal;
pub(super) mod inline_edit;
pub(super) mod inspector;
pub(super) mod picker;
pub(super) mod tree;

use cpui_render::{Frame, Rect};

use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::RADIUS_POPUP;
use crate::view::{center, draw_button, draw_card, ui_text};

/// 在编辑区之上绘制 `Ctrl/Cmd+K` 内联快速编辑浮条。
pub(in crate::view) fn draw_inline_edit(app: &mut App, frame: &mut Frame<'_>) {
    inline_edit::draw(app, frame);
}

/// 绘制当前已打开的 Agent 居中高阶浮层（若有），打开期间负责半透明遮罩与主卡片定位。
pub(in crate::view) fn draw_modal(app: &mut App, frame: &mut Frame<'_>) {
    let Some(modal_kind) = modal_tag(app) else {
        app.hits.agent.modal_card = None;
        return;
    };

    let p = &*app.palette;
    let win = app.layout.window;
    frame.rect(win, p.scrim);

    let (target_w, target_h): (f32, f32) = match modal_kind {
        ModalKind::Connect => (540.0, 440.0),
        ModalKind::Picker => (520.0, 420.0),
        ModalKind::Tree => (560.0, 440.0),
        ModalKind::Goal => (520.0, 360.0),
        ModalKind::Inspector => (640.0, 480.0),
    };
    let card_w = target_w.min((win.w - 40.0).max(280.0));
    let card_h = target_h.min((win.h - 48.0).max(240.0));
    let card = Rect::new(
        (win.x + (win.w - card_w) / 2.0).round(),
        (win.y + (win.h - card_h) / 2.0).round(),
        card_w,
        card_h,
    );

    draw_card(frame, p, card, RADIUS_POPUP, p.popup_bg);
    app.hits.agent.modal_card = Some(card);

    match modal_kind {
        ModalKind::Connect => connect::draw(app, frame, card),
        ModalKind::Picker => picker::draw(app, frame, card),
        ModalKind::Tree => tree::draw(app, frame, card),
        ModalKind::Goal => goal::draw(app, frame, card),
        ModalKind::Inspector => inspector::draw(app, frame, card),
    }
}

#[derive(Clone, Copy)]
enum ModalKind {
    Connect,
    Picker,
    Tree,
    Goal,
    Inspector,
}

fn modal_tag(app: &App) -> Option<ModalKind> {
    match app.agent.modal.as_ref()? {
        AgentModal::Connect(_) => Some(ModalKind::Connect),
        AgentModal::Picker(_) => Some(ModalKind::Picker),
        AgentModal::Tree(_) => Some(ModalKind::Tree),
        AgentModal::Goal(_) => Some(ModalKind::Goal),
        AgentModal::Inspector(_) => Some(ModalKind::Inspector),
    }
}

/// 绘制全部模态弹窗共用的头部标题与右上角关闭按钮，返回主体内容起点 `y`。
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
    let head = Rect::new(card.x + 16.0, card.y + 10.0, card.w - 32.0, 28.0);
    ui_text(frame, app, head.x, head, title, p.text, head);
    let close_r = Rect::new(head.right() - 24.0, head.y + 2.0, 24.0, 24.0);
    draw_button(
        frame,
        p,
        close_r,
        head,
        hover == Some(AgentHit::ModalClose),
        false,
    );
    icons::close(frame, center(close_r), 0.95, p.text_muted, head);
    app.hits.agent.push(close_r, AgentHit::ModalClose);

    let line = Rect::new(card.x, head.bottom() + 6.0, card.w, 1.0);
    frame.rect(line, p.border);
    line.bottom() + 10.0
}
