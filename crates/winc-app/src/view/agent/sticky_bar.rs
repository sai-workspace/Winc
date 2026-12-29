//! 【时间线】【吸顶栏】为提问和展开块共用一层底色，按可见行分别登记点击区域。

use cpui_render::{ColorStop, Font, Frame, GradientShape, Rect};
use winc_i18n::t;
use winc_theme::{Palette, RADIUS_BAR};

use super::rows::RenderUnit;
use super::sticky_fold::{StickyFoldSpan, draw_sticky_fold_header, resolve_sticky_fold};
use super::sticky_fold_meta::resolve_sticky_fold_meta;
use super::sticky_prompt::{StickyPromptData, draw_sticky_prompt_bar};
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Icon};
use crate::view::{draw_button, icon_center_y, ui_text_small};

const TOP_GAP: f32 = 6.0;
const PROMPT_H: f32 = 32.0;
/// 下一轮提问进入这个区域时移除原提问，避免遮住新气泡。
pub(super) const PROMPT_BAND: f32 = TOP_GAP + PROMPT_H + 4.0;
const INSET: f32 = 16.0;

/// 【时间线】【吸顶布局】在 frame 的 viewport 内按正文列 column 排列提问 prompt 和展开块 spans。
/// 从 app 读取滚动位置，从 units 提取当前标题，返回浮层底部到视口顶部的距离。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    viewport: Rect,
    column: (f32, f32),
    prompt: Option<StickyPromptData>,
    units: &[RenderUnit<'_>],
    spans: &[StickyFoldSpan],
) -> f32 {
    // 1. 【时间线】【吸顶布局】用提问行的底边同时确定折叠行停靠位置与点击后的回位锚点
    let (x, width) = column;
    let scroll = app.agent.timeline_scroll;
    let top = (viewport.y + TOP_GAP).round();
    let prompt_row = Rect::new(x, top, width, PROMPT_H);
    let base = if prompt.is_some() {
        prompt_row.bottom()
    } else {
        top
    };
    let offset = base - viewport.y;
    let min_height = if prompt.is_some() { 200.0 } else { 160.0 };
    let fold = if viewport.h >= min_height {
        resolve_sticky_fold(spans, scroll, offset).and_then(|resolved| {
            let span = resolved.span;
            let meta =
                resolve_sticky_fold_meta(app, frame, units, span.unit_idx, span.action, width)?;
            Some((resolved, meta))
        })
    } else {
        None
    };

    // 2. 【时间线】【滚动推离】根据剩余高度同步收缩外框、标题和点击区域
    if prompt.is_none() && fold.is_none() {
        return 0.0;
    }
    let fold_height = fold.as_ref().map_or(0.0, |(resolved, _)| resolved.height);
    let surface = Rect::new(x, top, width, base - top + fold_height);
    draw_backdrop(app, frame, surface, viewport);
    draw_surface(frame, &app.palette, surface, viewport);
    if let Some(prompt) = prompt {
        draw_sticky_prompt_bar(app, frame, prompt_row, prompt);
        if fold.is_some() {
            let rule = Rect::new(x + 12.0, base - 1.0, width - 24.0, 1.0);
            frame.rect_clipped(rule, 0.0, ui::hairline(&app.palette), viewport);
        }
    }
    if let Some((resolved, meta)) = fold {
        let row = Rect::new(x, base, width, fold_height);
        draw_sticky_fold_header(app, frame, row, resolved, meta, offset);
    }
    surface.bottom() - viewport.y
}

/// 【时间线】【正文遮罩】在 frame 中用 app 的画布底色遮住 bar 周围的滚动文字，限制在 viewport 内，无返回值。
fn draw_backdrop(app: &App, frame: &mut Frame<'_>, bar: Rect, viewport: Rect) {
    let canvas = super::panel_background(app);
    let mask = Rect::new(
        bar.x - 2.0,
        viewport.y,
        bar.w + 4.0,
        bar.bottom() - viewport.y,
    );
    frame.rect_clipped(mask, 0.0, canvas, viewport);
    let fade = Rect::new(mask.x, mask.bottom(), mask.w, 9.0);
    frame.fill_gradient(
        fade,
        0.0,
        GradientShape::Linear(180.0),
        &[
            ColorStop::new(canvas, 0.0),
            ColorStop::new(canvas.alpha(0.0), 1.0),
        ],
        viewport,
    );
}

/// 【时间线】【悬浮底板】在 frame 的 clip 内按主题 p 绘制提问、折叠和状态栏共用的 bar 外框，无返回值。
pub(super) fn draw_surface(frame: &mut Frame<'_>, p: &Palette, bar: Rect, clip: Rect) {
    let fill = ui::elevated_surface(p);
    let edge = ui::tinted_surface(fill, p.text, if p.dark { 0.12 } else { 0.10 });
    ui::draw_elevated_card(
        frame,
        bar,
        RADIUS_BAR,
        edge,
        fill,
        p.shadow.alpha(p.shadow.a * 0.32),
        clip,
    );
}

pub(super) enum Action {
    Jump,
    Collapse,
}

/// 行内容的可用位置，扣除两端图标与操作文案。
pub(super) struct Row {
    pub(super) icon: (f32, f32),
    pub(super) text: Rect,
    pub(super) hovered: bool,
}

/// 【时间线】【吸顶操作】在 frame 的 row 绘制 action 的悬停反馈和操作，在 app 登记整行，返回图标与文字位置。
pub(super) fn draw_row(app: &mut App, frame: &mut Frame<'_>, row: Rect, action: Action) -> Row {
    let jump = t!("agent-sticky-jump");
    let collapse = t!("agent-sticky-collapse");
    let font = Font::ui(app.fonts.ui_small);
    let jump_w = frame.measure(font, jump);
    let collapse_w = frame.measure(font, collapse);
    let (hit, label, label_w, glyph) = match action {
        Action::Jump => (AgentHit::StickyUserPrompt, jump, jump_w, Icon::ArrowUp),
        Action::Collapse => (
            AgentHit::StickyFoldCollapse,
            collapse,
            collapse_w,
            Icon::ChevronUp,
        ),
    };
    let hovered = app.pointer.hover == Hover::Agent(hit);
    app.hits.agent.push(row, hit);
    let p = &app.palette;
    draw_button(frame, p, row.inset(4.0, 2.0), row, hovered, false);
    let ink = if hovered { p.accent } else { p.text_muted };
    let cy = icon_center_y(app, row, app.fonts.ui_small);
    let end = row.right() - INSET;
    icons::stroke(frame, glyph, (end, cy), ink, row);

    // 1. 【时间线】【窄栏排版】用较长的操作文案判断空间，两行同步切换为图标
    let x = row.x + 2.0 * INSET;
    let mut right = end - INSET;
    if right - x - jump_w.max(collapse_w) >= font.size * 14.0 {
        let label_x = end - 12.0 - label_w;
        ui_text_small(frame, app, label_x, row, label, ink, row);
        right = label_x - 16.0;
    }
    Row {
        icon: (row.x + INSET, cy),
        text: Rect::new(x, row.y, right - x, row.h),
        hovered,
    }
}
