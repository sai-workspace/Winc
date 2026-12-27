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
pub(super) mod context_charts;
pub(super) mod context_detail;
pub(super) mod context_detail_cards;
pub(super) mod context_history;
mod context_window;
pub(super) mod goal;
pub(super) mod image_viewer;
pub(super) mod inline_edit;
pub(super) mod inspector;
pub(super) mod jev;
pub(super) mod memory;
pub(super) mod memory_detail;
mod model_picker;
pub(super) mod personal;
pub(super) mod picker;
pub(super) mod picker_chrome;
pub(super) mod picker_context;
mod placement;
pub(super) mod prompt_config;
pub(super) mod route_hub;
pub(super) mod skills;
pub(super) mod tree;
mod usage_stats;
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

/// 绘制当前已打开的 Agent 浮层：
/// - `Picker` 紧贴对应触发按钮弹出；
/// - `Context` 紧贴输入台正上方并按停靠宽度舒展；
/// - 对话框类面板在宽工作区居中、窄停靠栏自动提升至窗口光学居中并附柔和遮罩。
pub(in crate::view) fn draw_modal(app: &mut App, frame: &mut Frame<'_>) {
    let Some(modal_kind) = modal_tag(app) else {
        app.hits.agent.modal_card = None;
        return;
    };

    if app.hub_page().is_some() {
        return;
    }
    // 1. 下拉选择器走触发锚定浮层
    if matches!(modal_kind, ModalKind::ModelPicker) {
        model_picker::draw_anchored(app, frame);
        return;
    }
    if matches!(modal_kind, ModalKind::Picker) {
        picker::draw_anchored(app, frame);
        return;
    }

    // 2. 通过统一分层定位引擎计算浮卡几何与可选暗幕
    let placed = placement::compute_modal_placement(app, modal_kind);
    let p = &*app.palette;
    if let Some((scrim_rect, alpha)) = placed.scrim {
        frame.rect(scrim_rect, cpui_render::Color::hex(0x000000).alpha(alpha));
    }
    let card = placed.card;
    draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
    app.hits.agent.modal_card = Some(card);

    draw_modal_body(app, frame, modal_kind, card);
}

/// 在设置卡片正文区内直接绘制已嵌入的 Agent 配置子页（无外层浮卡阴影与遮罩）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `body`: 设置卡片标题栏下方的正文区域
pub(in crate::view) fn draw_embedded_modal(app: &mut App, frame: &mut Frame<'_>, body: Rect) {
    let Some(modal_kind) = modal_tag(app) else {
        return;
    };
    if matches!(modal_kind, ModalKind::ModelPicker | ModalKind::Picker) {
        return;
    }
    draw_modal_body(app, frame, modal_kind, body);
}

/// 按模态类别分发绘制具体主体内容。
fn draw_modal_body(app: &mut App, frame: &mut Frame<'_>, modal_kind: ModalKind, card: Rect) {
    match modal_kind {
        ModalKind::Connect => connect::draw(app, frame, card),
        ModalKind::Tree => tree::draw(app, frame, card),
        ModalKind::Goal => goal::draw(app, frame, card),
        ModalKind::Inspector => inspector::draw(app, frame, card),
        ModalKind::Context => context_window::draw(app, frame, card),
        ModalKind::Usage => usage_stats::draw(app, frame, card),
        ModalKind::Skills => skills::draw(app, frame, card),
        ModalKind::Memory => memory::draw(app, frame, card),
        ModalKind::Jev => jev::draw(app, frame, card),
        ModalKind::AcpConfig => acp_config::draw(app, frame, card),
        ModalKind::PromptConfig => prompt_config::draw(app, frame, card),
        ModalKind::CodeMode => codemode::draw(app, frame, card),
        ModalKind::ImageViewer => image_viewer::draw(app, frame, card),
        ModalKind::WorkerDetail => worker_detail::draw(app, frame, card),
        ModalKind::Btw => btw::draw(app, frame, card),
        ModalKind::PersonalHub => personal::draw(app, frame, card),
        ModalKind::ModelPicker | ModalKind::Picker => unreachable!(),
    }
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
        || app.pointer.hover == Hover::Scrollbar(winc_layout::Scrollbar::AgentModal);

    app.hits.agent.modal_scrollbar_track = track;
    app.hits.agent.modal_scroll_content = content_px;
    app.hits.agent.modal_scroll_viewport = viewport_px;
    app.hits.agent.modal_scroll_row_h = row_h;

    if let Some(thumb) = winc_layout::scrollbar_thumb(track, scroll_px, content_px) {
        if active {
            frame.rect_clipped(
                track,
                winc_theme::SCROLLBAR_THUMB / 2.0,
                ui::soft_divider(p),
                clip,
            );
        }
        let col = if active { p.scrollbar_active } else { p.scrollbar };
        frame.rect_clipped(thumb, winc_theme::SCROLLBAR_THUMB / 2.0, col, clip);
        app.hits.agent.modal_scrollbar_thumb = thumb;
    }
}

#[derive(Clone, Copy)]
pub(super) enum ModalKind {
    Connect,
    ModelPicker,
    Picker,
    Tree,
    Goal,
    Inspector,
    Context,
    Usage,
    Skills,
    Memory,
    Jev,
    AcpConfig,
    PromptConfig,
    CodeMode,
    ImageViewer,
    WorkerDetail,
    Btw,
    PersonalHub,
}

fn modal_tag(app: &App) -> Option<ModalKind> {
    match app.agent.modal.as_ref()? {
        AgentModal::Connect(_) => Some(ModalKind::Connect),
        AgentModal::ModelPicker(_) => Some(ModalKind::ModelPicker),
        AgentModal::Picker(_) => Some(ModalKind::Picker),
        AgentModal::Tree(_) => Some(ModalKind::Tree),
        AgentModal::Goal(_) => Some(ModalKind::Goal),
        AgentModal::Inspector(_) => Some(ModalKind::Inspector),
        AgentModal::Context(_) => Some(ModalKind::Context),
        AgentModal::Usage(_) => Some(ModalKind::Usage),
        AgentModal::Skills(_) => Some(ModalKind::Skills),
        AgentModal::Memory(_) => Some(ModalKind::Memory),
        AgentModal::Jev(_) => Some(ModalKind::Jev),
        AgentModal::AcpConfig(_) => Some(ModalKind::AcpConfig),
        AgentModal::PromptConfig(_) => Some(ModalKind::PromptConfig),
        AgentModal::CodeMode(_) => Some(ModalKind::CodeMode),
        AgentModal::ImageViewer(_) => Some(ModalKind::ImageViewer),
        AgentModal::WorkerDetail(_) => Some(ModalKind::WorkerDetail),
        AgentModal::Btw(_) => Some(ModalKind::Btw),
        AgentModal::PersonalHub(_) => Some(ModalKind::PersonalHub),
    }
}

/// 绘制全部模态弹窗共用的头部标题、主图标与校准尺寸右上角关闭按钮，返回主体内容起点 `y`。
/// 当视图正嵌入设置卡片框架内时，标题已由设置面包屑统一承载，此处仅返回简洁顶部留白。
pub(super) fn draw_modal_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    title: &str,
) -> f32 {
    if app.is_agent_modal_embedded_in_settings() {
        return card.y + 4.0;
    }
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let head = Rect::new(card.x + 18.0, card.y + 12.0, card.w - 36.0, 28.0);
    ui_text(frame, app, head.x, head, title, p.text, head);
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
