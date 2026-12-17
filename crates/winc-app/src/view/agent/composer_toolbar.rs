//! 【Winc Agent】【输入工具栏】左侧为附件与权限，右侧为模型、思考等级与发送操作。

use cpui_render::{Font, Frame, Rect};

use super::area_scrollbar::draw_composer_line_badge;
use super::icons as agent_icons;
use super::model_logo::draw_composer_model_logo;
use super::ui;
use crate::app::App;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{center, truncate_end, ui_text_small};
use winc_agent::transcript::TokenSpeedState;

const ACTION: f32 = 32.0;
const TOOL: f32 = 28.0;
const INSET: f32 = 7.0;
pub(super) const SEND_CENTER_INSET: f32 = INSET + ACTION / 2.0;

/// 【Winc Agent】【输入工具栏】按 app 和 hover 为 frame 中的按钮 r 绘制悬停或展开背景，登记 hit，不返回值。
fn tool(app: &mut App, frame: &mut Frame<'_>, r: Rect, hit: AgentHit, hover: Option<AgentHit>) {
    let picker = match &app.agent.modal {
        Some(AgentModal::Picker(pk)) => Some(pk.kind),
        _ => None,
    };
    let opened = matches!(
        (picker, hit),
        (Some(AgentPickerKind::Mode), AgentHit::ComposerPickMode)
            | (Some(AgentPickerKind::Effort), AgentHit::ComposerPickEffort)
            | (
                Some(AgentPickerKind::Model | AgentPickerKind::Backend),
                AgentHit::ComposerPickModel
            )
    );
    let p = &*app.palette;
    if opened || hover == Some(hit) {
        let bg = if opened {
            ui::neutral_selected(p, ui::composer_surface(p))
        } else {
            p.hover
        };
        frame.rect_clipped(r, RADIUS_ROW, bg, r);
    }
    app.hits.agent.push(r, hit);
}

/// 【Winc Agent】【发送操作】按 app 的输入和运行状态在 frame 的 bar 右侧绘制按钮，hover 为悬停项，返回剩余区域右边界。
fn draw_actions(app: &mut App, frame: &mut Frame<'_>, bar: Rect, hover: Option<AgentHit>) -> f32 {
    let p = &*app.palette;
    let fill = ui::composer_surface(p);
    let ready = !app.agent.composer.text().trim().is_empty()
        || !app.agent.attached_images.is_empty()
        || !app.agent.attached_contexts.is_empty();
    let mut right = bar.right();
    if !app.agent.busy || (ready && bar.w >= ACTION * 2.0 + 6.0) {
        let r = Rect::new(right - ACTION, bar.y, ACTION, ACTION);
        let hot = hover == Some(AgentHit::ComposerSubmit);
        let (bg, ink) = if ready {
            (if hot { p.text.alpha(0.82) } else { p.text }, fill)
        } else {
            (
                ui::tinted_surface(fill, p.text, if p.dark { 0.19 } else { 0.14 }),
                p.text_muted,
            )
        };
        frame.rect_clipped(r, ACTION / 2.0, bg, r);
        agent_icons::send_arrow(frame, center(r), ink, r);
        app.hits.agent.push(r, AgentHit::ComposerSubmit);
        right = r.x - 6.0;
    }
    if app.agent.busy {
        let r = Rect::new(right - ACTION, bar.y, ACTION, ACTION);
        let hot = hover == Some(AgentHit::ComposerStop);
        let bg = ui::tinted_surface(fill, p.error, if hot { 0.22 } else { 0.12 });
        frame.rect_clipped(r, ACTION / 2.0, bg, r);
        agent_icons::stop_square(frame, center(r), p.error, r);
        app.hits.agent.push(r, AgentHit::ComposerStop);
        right = r.x - 6.0;
    }
    if app.can_background_agent_tools() {
        let label = "转后台";
        let width = frame.measure(Font::ui(app.fonts.ui_small), label).ceil() + 16.0;
        if right - bar.x >= width + TOOL + 4.0 {
            let hit = AgentHit::ComposerBackground;
            let r = Rect::new(right - width, bar.y + 3.0, width, ACTION - 6.0);
            let bg = if hover == Some(hit) { p.hover } else { ui::soft_surface(p) };
            frame.rect_clipped(r, RADIUS_ROW, bg, r);
            ui_text_small(frame, app, r.x + 8.0, r, label, p.text_muted, r);
            app.hits.agent.push(r, hit);
            right = r.x - 6.0;
        }
    }
    right
}

/// 【Winc Agent】【输入工具栏】在 frame 的 card 底部按 clip 和 hover 绘制 app 操作入口，`total_lines` 超过 `default_cap` 时提示行数，无返回值。
pub(super) fn draw_toolbar(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    clip: Rect,
    total_lines: usize,
    default_cap: usize,
    hover: Option<AgentHit>,
) {
    let bar = Rect::new(
        card.x + 9.0,
        card.bottom() - ACTION - INSET,
        card.w - 9.0 - INSET,
        ACTION,
    );
    if bar.w < ACTION || bar.y < card.y {
        return;
    }
    if app.agent.child_view.is_some() {
        super::child_view_banner::draw_worker_send(app, frame, bar, clip);
        return;
    }

    // 1. 【Winc Agent】【输入工具栏】先留出发送及停止区域，再从两侧分配点击区域
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let mut right = draw_actions(app, frame, bar, hover);
    let mut left = bar.x;
    let cy = bar.y + ACTION / 2.0;
    let slot = |x, w| Rect::new(x, cy - TOOL / 2.0, w, TOOL);
    if right - left >= TOOL {
        let add = slot(left, TOOL);
        tool(app, frame, add, AgentHit::ComposerAttachContext, hover);
        icons::plus(frame, center(add), 10.5, p.text_muted, add);
        left += TOOL + 4.0;
    }
    if right - left >= TOOL {
        let group = crate::app::agent::commands::canonical_mode_group(&app.agent.current_mode);
        let font = Font::ui(app.fonts.ui_small);
        let label = app.agent_mode_label();
        let reserve = if app.agent.transcript.context_window > 0 { 132.0 } else { 72.0 };
        let room = (right - left - reserve - TOOL).clamp(0.0, 108.0);
        let label = if frame.measure(font, label) <= room {
            label
        } else {
            match group {
                Some("yolo") => "放行",
                Some("plan") => "规划",
                Some("accept-edits") => "编辑",
                _ => "审批",
            }
        };
        let text = if frame.measure(font, label) <= room { label.to_owned() } else { String::new() };
        let mode = slot(left, TOOL + frame.measure(font, &text).ceil());
        tool(app, frame, mode, AgentHit::ComposerPickMode, hover);
        let elevated = group == Some("yolo");
        let ink = match group {
            Some("yolo") => p.warning,
            Some("plan") => p.accent,
            _ => p.text_muted,
        };
        agent_icons::shield_mode(frame, (mode.x + 13.0, cy), elevated, ink, mode);
        ui_text_small(frame, app, mode.x + 23.0, mode, &text, ink, mode);
        left = mode.right() + 4.0;
    }

    // 2. 【Winc Agent】【模型选择】优先显示所选模型，窄屏保留思考等级按钮和上下文进度环
    let font = Font::ui(app.fonts.ui_small);
    let gap = 4.0;
    let reserve_meter = if app.agent.transcript.context_window > 0 && right - left >= 132.0 {
        TOOL + gap
    } else {
        0.0
    };
    if right - left >= TOOL * 2.0 + gap
        && let Some(effort) = app.current_agent_effort_label().filter(|s| !s.is_empty())
    {
        let label = truncate_end(frame, &effort, font.size, 76.0);
        let full = frame.measure(font, &label).ceil() + TOOL;
        let show = right - left - reserve_meter >= full + 172.0;
        let width = if show { full } else { TOOL };
        let r = slot(right - width, width);
        tool(app, frame, r, AgentHit::ComposerPickEffort, hover);
        if show {
            ui_text_small(frame, app, r.x + 5.0, r, &label, p.text_muted, r);
        }
        agent_icons::effort_bars(
            frame,
            (r.right() - 12.0, cy),
            effort_signal_level(&effort),
            p.text_muted,
            ui::hairline(p),
            r,
        );
        right = r.x - gap;
    }
    let available = right - left - reserve_meter;
    if available >= TOOL {
        let name = app.current_agent_composer_model_label();
        let name = if available < 194.0 && !app.active_agent_is_builtin() {
            name.rsplit_once(" · ")
                .map_or(name.as_str(), |(_, model)| model)
        } else {
            &name
        };
        let show = available >= 64.0;
        let arrow = available >= 118.0;
        let padding = if arrow { 40.0 } else { 27.0 };
        let text_width = (available - padding).clamp(0.0, 286.0);
        // 3. 【Winc Agent】【模型选择】长路由放不下时优先保留模型名，避免只剩供应商前缀
        let name = if frame.measure(font, name) > text_width {
            name.rsplit('/')
                .find(|part| !part.is_empty())
                .unwrap_or(name)
        } else {
            name
        };
        let text = truncate_end(frame, name, font.size, text_width);
        let width = if show {
            (frame.measure(font, &text).ceil() + padding).clamp(64.0, available)
        } else {
            TOOL
        };
        let model = slot(right - width, width);
        tool(app, frame, model, AgentHit::ComposerPickModel, hover);
        draw_composer_model_logo(
            app,
            frame,
            (model.x + if show { 11.0 } else { TOOL / 2.0 }, cy),
            p.text_muted,
            model,
        );
        if show {
            ui_text_small(frame, app, model.x + 22.0, model, &text, p.text, model);
        }
        if arrow {
            icons::chevron(
                frame,
                (model.right() - 9.0, cy),
                5.0,
                Direction::Down,
                p.text_muted,
                model,
            );
        }
        right = model.x - gap;
    }

    // 3. 【Winc Agent】【速度状态】将当前或最近有效速度放在上下文用量与模型选择之间
    if let Some((label, color)) = app.agent.transcript.token_speed_state().map(|state| match state {
        TokenSpeedState::Current(speed) => (format!("≈{speed}"), p.accent),
        TokenSpeedState::Last(speed) => (speed, p.text_dim),
    }) {
        let speed_w = (frame.measure(font, &label) + 18.0).ceil();
        if right - left >= speed_w + gap {
            let speed_r = slot(right - speed_w, speed_w);
            frame.rect_clipped(speed_r, RADIUS_ROW, ui::soft_surface(p), speed_r);
            ui_text_small(frame, app, speed_r.x + 9.0, speed_r, &label, color, speed_r);
            right = speed_r.x - gap;
        }
    }

    // 4. 【Winc Agent】【上下文用量】在剩余空间内按需展示百分比，避免挤压操作按钮
    if app.agent.transcript.context_window > 0 && right - left >= TOOL {
        let fraction = (app.agent.transcript.context_used as f32
            / app.agent.transcript.context_window as f32)
            .clamp(0.0, 1.0);
        let pct = (fraction * 100.0).round() as u32;
        let ink = match pct {
            95.. => p.error,
            85.. => p.warning,
            _ => p.text_muted,
        };
        let label = format!("{pct}%");
        let full = (frame.measure(font, &label) + 26.0).ceil();
        let width = if right - left >= full { full } else { TOOL };
        let meter = slot(right - width, width);
        tool(app, frame, meter, AgentHit::ComposerContextMeter, hover);
        let ring_x = if width == TOOL {
            center(meter).0
        } else {
            meter.x + 11.0
        };
        icons::progress_ring(
            frame,
            (ring_x, cy),
            fraction.max(0.04),
            ink,
            p.text_dim.alpha(0.32),
            meter,
        );
        if width == full {
            ui_text_small(
                frame,
                app,
                meter.x + 20.0,
                meter,
                &label,
                p.text_muted,
                meter,
            );
        }
        right = meter.x - 4.0;
    }
    draw_composer_line_badge(
        app,
        frame,
        left,
        right,
        slot(left, right - left),
        total_lines,
        default_cap,
        card,
    );
}

/// 将思考深度名称映射至 0..=3 级信号柱数。
fn effort_signal_level(label: &str) -> u8 {
    let low = label.trim().to_ascii_lowercase();
    if matches!(low.as_str(), "off" | "none" | "关闭") {
        0
    } else if matches!(low.as_str(), "minimal" | "low" | "低") {
        1
    } else if matches!(low.as_str(), "medium" | "中") {
        2
    } else {
        3
    }
}
