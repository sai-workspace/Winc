//! 【Winc Agent】【GUI 弹窗分层定位引擎】统一规划全部 Agent 模态框与上下文浮层的屏幕位置与遮罩策略：
//! - 对话框类面板（接入路由、提示词、Code Mode、技能、记忆、Jev、审查、分支树、目标、Worker、旁路追问）：
//!   当 Agent 主工作区足够宽敞时在 `main_area` 内光学居中并轻度压暗工作区；在窄停靠栏下不再被挤压变形，
//!   自动提升至主窗口光学居中并配合柔和遮罩，与原生设置/表单对话框体验一致；
//! - 上下文窗口（Treemap）：始终垂直紧贴输入台正上方且绝不遮挡输入区，宽屏在工作区内对齐输入台，
//!   窄停靠栏下按停靠侧边向编辑区方向舒展，保持完整可读宽度；
//! - 图片查看器：全窗口居中灯箱展示。

use cpui_render::Rect;

use super::ModalKind;
use crate::app::agent::AgentHit;
use crate::app::App;

/// 单个模态浮层的最终屏幕几何与可选遮罩描述。
pub(super) struct ModalPlacement {
    /// 模态浮卡外框矩形（已对齐整数逻辑像素）。
    pub(super) card: Rect,
    /// 可选暗幕覆盖矩形与透明度（`None` 表示无暗幕的局部锚定浮层）。
    pub(super) scrim: Option<(Rect, f32)>,
}

/// 根据弹窗语义类别与当前窗口/停靠栏尺寸计算合理的位置与遮罩。
///
/// 参数:
/// - `app`: 应用状态
/// - `kind`: 当前激活的模态弹窗类型
///
/// 返回:
/// - 包含浮卡矩形与可选暗幕信息的 [`ModalPlacement`]
pub(super) fn compute_modal_placement(app: &App, kind: ModalKind) -> ModalPlacement {
    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    let dark = app.palette.dark;

    // 1. 上下文窗口：贴近输入台正上方锚定，窄停靠栏下沿停靠侧舒展不挤压
    if matches!(kind, ModalKind::Context) {
        return ModalPlacement {
            card: compute_context_anchored_rect(app, main, win),
            scrim: None,
        };
    }

    // 2. 图片查看器：全窗口大画幅居中灯箱
    if matches!(kind, ModalKind::ImageViewer) {
        let safe_w = (win.w - 36.0).max((win.w - 16.0).min(240.0)).max(240.0);
        let safe_h = (win.h - 36.0).max((win.h - 16.0).min(200.0)).max(200.0);
        let card_w = (win.w * 0.92)
            .clamp(360.0_f32.min(safe_w), 1560.0)
            .min(safe_w);
        let card_h = (win.h * 0.90)
            .clamp(300.0_f32.min(safe_h), 1040.0)
            .min(safe_h);
        let card = Rect::new(
            (win.x + (win.w - card_w) / 2.0).round(),
            (win.y + (win.h - card_h) / 2.0).round(),
            card_w.round(),
            card_h.round(),
        );
        return ModalPlacement {
            card,
            scrim: Some((win, if dark { 0.48 } else { 0.28 })),
        };
    }

    // 3. 工作区与配置对话框：宽屏落于 main_area 光学居中；窄停靠栏自动提升至窗口居中避免被挤压
    let (target_w, target_h) = match &app.agent.modal {
        Some(crate::app::agent::AgentModal::Goal(g)) if g.confirming => (452.0, 296.0),
        Some(crate::app::agent::AgentModal::Goal(g)) if g.replace => (472.0, 350.0),
        _ => dialog_target_size(kind),
    };
    let fits_main = main.w >= target_w + 48.0 && main.h >= target_h + 72.0;

    if fits_main {
        let card_w = target_w
            .min((main.w - 32.0).max(300.0))
            .min((win.w - 28.0).max(300.0));
        let card_h = target_h
            .min((main.h - 68.0).max(240.0))
            .min((win.h - 48.0).max(240.0));

        let min_x = (main.x + 16.0).max(win.x + 12.0);
        let max_x = (main.right() - card_w - 16.0)
            .min(win.right() - card_w - 12.0)
            .max(min_x);
        let min_y = (main.y + 42.0).max(win.y + 12.0);
        let max_y = (main.bottom() - card_h - 14.0)
            .min(win.bottom() - card_h - 14.0)
            .max(min_y);

        let raw_x = main.x + (main.w - card_w) / 2.0;
        let raw_y = min_y + ((max_y - min_y).max(0.0) * 0.45);
        let card = Rect::new(
            raw_x.clamp(min_x, max_x).round(),
            raw_y.clamp(min_y, max_y).round(),
            card_w.round(),
            card_h.round(),
        );
        ModalPlacement {
            card,
            scrim: Some((main, if dark { 0.24 } else { 0.08 })),
        }
    } else {
        let card_w = target_w.min((win.w - 36.0).max(300.0));
        let card_h = target_h.min((win.h - 64.0).max(240.0));

        let min_x = win.x + 14.0;
        let max_x = (win.right() - card_w - 14.0).max(min_x);
        let min_y = win.y + 36.0;
        let max_y = (win.bottom() - card_h - 16.0).max(min_y);

        let raw_x = win.x + (win.w - card_w) / 2.0;
        let raw_y = win.y + ((win.h - card_h) * 0.46);
        let card = Rect::new(
            raw_x.clamp(min_x, max_x).round(),
            raw_y.clamp(min_y, max_y).round(),
            card_w.round(),
            card_h.round(),
        );
        ModalPlacement {
            card,
            scrim: Some((win, if dark { 0.34 } else { 0.14 })),
        }
    }
}

/// 返回各类对话框弹窗的设计目标尺寸 `(宽, 高)`（逻辑像素）。
///
/// 参数:
/// - `kind`: 模态弹窗类型
///
/// 返回:
/// - `(target_w, target_h)` 逻辑像素尺寸
fn dialog_target_size(kind: ModalKind) -> (f32, f32) {
    match kind {
        ModalKind::Connect | ModalKind::AcpConfig => (680.0, 584.0),
        ModalKind::PromptConfig => (640.0, 560.0),
        ModalKind::CodeMode => (560.0, 476.0),
        ModalKind::Web => (640.0, 580.0),
        ModalKind::Jev => (560.0, 546.0),
        ModalKind::Skills => (620.0, 540.0),
        ModalKind::Memory => (740.0, 560.0),
        ModalKind::Inspector => (660.0, 500.0),
        ModalKind::Tree => (540.0, 484.0),
        ModalKind::Goal => (472.0, 410.0),
        ModalKind::WorkerDetail => (580.0, 486.0),
        ModalKind::Btw => (620.0, 500.0),
        ModalKind::PersonalHub => (660.0, 520.0),
        ModalKind::Context | ModalKind::ModelPicker | ModalKind::Picker | ModalKind::ImageViewer => {
            unreachable!()
        }
    }
}

/// 将上下文窗口紧贴锚定在输入台正上方；窄停靠栏下自动沿停靠外沿向窗口内侧舒展，避免 Treemap 被挤压变形。
///
/// 参数:
/// - `app`: 应用状态
/// - `main`: Agent 主工作区矩形
/// - `win`: 应用主窗口矩形
///
/// 返回:
/// - 上下文窗口卡片矩形
fn compute_context_anchored_rect(app: &App, main: Rect, win: Rect) -> Rect {
    let composer = app.hits.agent.composer_card;
    let meter = app.hits.agent.hit_rect(AgentHit::ComposerContextMeter);
    let has_main = main.w >= 240.0 && main.h >= 240.0;

    let anchor_bottom = composer
        .map(|c| c.y - 8.0)
        .or_else(|| meter.map(|m| m.y - 10.0))
        .unwrap_or_else(|| {
            if has_main {
                main.bottom() - 96.0
            } else {
                win.bottom() - 96.0
            }
        });

    let min_y = if has_main {
        (main.y + 42.0).max(win.y + 12.0)
    } else {
        win.y + 36.0
    };
    let avail_h = (anchor_bottom - min_y).max(260.0);
    let target_w = composer.map_or(760.0, |c| c.w.clamp(660.0, 800.0));
    let card_w = target_w.min((win.w - 24.0).max(300.0));
    let card_h = 588.0_f32.min(avail_h).min((win.h - 48.0).max(240.0));

    let fits_main_w = has_main && main.w >= card_w + 24.0;
    let (raw_x, min_x, max_x) = if fits_main_w {
        let rx = if let Some(c) = composer {
            c.x + (c.w - card_w) / 2.0
        } else if let Some(m) = meter {
            m.right() - card_w
        } else {
            main.x + (main.w - card_w) / 2.0
        };
        let lo = (main.x + 12.0).max(win.x + 12.0);
        let hi = (main.right() - card_w - 12.0)
            .min(win.right() - card_w - 12.0)
            .max(lo);
        (rx, lo, hi)
    } else {
        // 窄停靠栏下贴住停靠侧外沿向主编辑区舒展，保持视觉与输入台连通
        let rx = if has_main {
            if app.agent.dock_left {
                main.x + 12.0
            } else {
                main.right() - card_w - 12.0
            }
        } else {
            win.x + (win.w - card_w) / 2.0
        };
        let lo = win.x + 12.0;
        let hi = (win.right() - card_w - 12.0).max(lo);
        (rx, lo, hi)
    };

    let raw_y = anchor_bottom - card_h;
    let max_y = (anchor_bottom - card_h).max(min_y);

    Rect::new(
        raw_x.clamp(min_x, max_x).round(),
        raw_y.clamp(min_y, max_y).round(),
        card_w.round(),
        card_h.round(),
    )
}
