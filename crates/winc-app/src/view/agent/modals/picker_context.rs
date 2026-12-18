//! 【Winc Agent】【模型配置浮层·上下文上限快捷调节视图】在 `/model` 浮层底部为内置内核渲染：
//! - 标题行（左侧「上下文上限」、右侧实时生效容量摘要与「自定义」内联切换胶囊）；
//! - 一行等宽圆角预设分段控件（`200k / 300k / 400k / 500k / 最大`），点击即刻生效并写回 `models.json`；
//! - 按需展开的紧凑自定义输入框（支持 `128k`、`256k`、`1m`、`max`）及校验提示。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::model_context::ModelContextLimitView;
use crate::app::agent::model_picker::{ModelPickerFocus, ModelPickerState};
use crate::app::agent::AgentHit;
use crate::app::{App, Focus};
use crate::view::agent::ui;
use crate::view::{draw_bar_field, truncate_end, ui_text_small};

/// 计算内置内核上下文上限调节区所需的逻辑高度；非内置后端无该选项时返回 `0.0`。
///
/// 参数:
/// - `view`: 当前解析出的上下文上限视图快照
/// - `picker`: 模型选择器状态（用于判断是否展开自定义输入框及错误行）
///
/// 返回:
/// - 所需逻辑像素高度
pub(super) fn measure_context_section_height(
    view: Option<&ModelContextLimitView>,
    picker: &ModelPickerState,
) -> f32 {
    if view.is_none() {
        return 0.0;
    }
    let mut h = 58.0;
    if picker.context.custom_open {
        h += 32.0;
        if picker.context.error.is_some() {
            h += 18.0;
        }
    }
    h
}

/// 在模型配置浮层底部绘制内置内核上下文窗口快捷调节区。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 分配给本区域的矩形范围
/// - `view`: 上下文上限预设与生效状态快照
/// - `picker`: 模型选择器状态（承接自定义输入框文本与焦点）
/// - `hover`: 当前鼠标悬停控件
pub(super) fn draw_context_limit_section(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    view: &ModelContextLimitView,
    picker: &mut ModelPickerState,
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let font = Font::ui(app.fonts.ui_small);

    // 1. 顶部 1px 柔和分割线
    frame.rect_clipped(
        Rect::new(area.x + 1.0, area.y, (area.w - 2.0).max(0.0), 1.0),
        0.0,
        ui::soft_divider(p),
        area,
    );

    // 2. 标题行：左「上下文上限」+ 右「生效摘要」与「自定义」切换胶囊
    let head = Rect::new(area.x + 12.0, area.y + 5.0, (area.w - 24.0).max(60.0), 18.0);
    ui_text_small(frame, app, head.x, head, "上下文上限", p.text_muted, area);

    let custom_lbl = match &view.active_custom_label {
        Some(custom) => format!("自定义 {custom}"),
        None => "自定义".to_owned(),
    };
    let custom_w = (frame.measure(font, &custom_lbl) + 12.0).min((head.w * 0.42).max(48.0));
    let custom_r = Rect::new(head.right() - custom_w, head.y, custom_w, head.h);
    let custom_hov = hover == Some(AgentHit::PickerContextCustomToggle);
    let custom_active = picker.context.custom_open || view.active_custom_label.is_some();
    if custom_active {
        let alpha = if custom_hov {
            if p.dark { 0.26 } else { 0.17 }
        } else if p.dark {
            0.16
        } else {
            0.10
        };
        frame.rect_clipped(
            custom_r,
            5.0,
            ui::tinted_surface(p.popup_bg, p.accent, alpha),
            area,
        );
    } else if custom_hov {
        frame.rect_clipped(custom_r, 5.0, p.hover, area);
    }
    let custom_shown = truncate_end(frame, &custom_lbl, app.fonts.ui_small, custom_r.w - 8.0);
    let custom_tw = frame.measure(font, &custom_shown);
    let custom_col = if custom_active {
        p.accent
    } else if custom_hov {
        p.text
    } else {
        p.text_dim
    };
    ui_text_small(
        frame,
        app,
        custom_r.x + (custom_r.w - custom_tw) / 2.0,
        custom_r,
        &custom_shown,
        custom_col,
        custom_r,
    );
    app.hits
        .agent
        .push(custom_r.intersect(area), AgentHit::PickerContextCustomToggle);

    let left_used = frame.measure(font, "上下文上限") + 10.0;
    let sum_avail = (custom_r.x - (head.x + left_used) - 8.0).max(0.0);
    if sum_avail >= 36.0 {
        let sum_shown = truncate_end(frame, &view.summary_label, app.fonts.ui_small, sum_avail);
        let sum_tw = frame.measure(font, &sum_shown);
        let sum_col = if view.is_overridden {
            p.accent
        } else {
            p.text_dim
        };
        ui_text_small(
            frame,
            app,
            (custom_r.x - sum_tw - 8.0).max(head.x + left_used),
            head,
            &sum_shown,
            sum_col,
            head,
        );
    }

    // 3. 预设档位分段胶囊行（200k / 300k / 400k / 500k / 最大）
    let track = Rect::new(area.x + 12.0, area.y + 27.0, (area.w - 24.0).max(60.0), 24.0);
    ui::draw_bordered_card(
        frame,
        track,
        8.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        area,
    );

    let inner = track.inset(2.0, 2.0);
    let count = view.presets.len().max(1);
    let cell_w = inner.w / count as f32;
    for (idx, preset) in view.presets.iter().enumerate() {
        let cell = Rect::new(inner.x + idx as f32 * cell_w, inner.y, cell_w, inner.h);
        let hit = AgentHit::PickerContextOption(preset.option_idx);
        let hov = hover == Some(hit);
        if preset.active {
            frame.rect_clipped(
                cell,
                6.0,
                p.accent.alpha(if p.dark { 0.88 } else { 0.92 }),
                inner,
            );
        } else if hov {
            frame.rect_clipped(cell, 6.0, p.hover, inner);
        }
        let lbl = truncate_end(frame, &preset.short_label, app.fonts.ui_small, (cell.w - 4.0).max(16.0));
        let tw = frame.measure(font, &lbl);
        let col = if preset.active {
            p.text_on_accent
        } else if hov {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(
            frame,
            app,
            cell.x + (cell.w - tw) / 2.0,
            cell,
            &lbl,
            col,
            cell,
        );
        app.hits.agent.push(cell.intersect(area), hit);
    }

    // 4. 按需展开的内联自定义上下文输入行与校验错误提示
    if picker.context.custom_open {
        let row_y = track.bottom() + 6.0;
        let apply_w = 48.0;
        let input_w = (track.w - apply_w - 6.0).max(60.0);
        let input_r = Rect::new(track.x, row_y, input_w, 26.0);
        let apply_r = Rect::new(input_r.right() + 6.0, row_y, apply_w, 26.0);
        let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
            && picker.focus == ModelPickerFocus::ContextInput;

        let border = if picker.context.error.is_some() {
            p.error.alpha(0.75)
        } else if focused {
            p.accent.alpha(0.75)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(frame, input_r, 6.0, border, ui::composer_surface(p), area);
        let caret = draw_bar_field(
            app,
            frame,
            Rect::new(input_r.x + 8.0, input_r.y, (input_r.w - 16.0).max(20.0), input_r.h),
            &mut picker.context.input,
            "如 128k、256k、1m 或 max",
            focused,
        );
        if focused {
            app.ime.cursor = caret;
        }
        app.hits
            .agent
            .push(input_r.intersect(area), AgentHit::PickerContextInput);

        let apply_hov = hover == Some(AgentHit::PickerContextApply);
        let apply_bg = if apply_hov {
            p.accent
        } else {
            p.accent.alpha(if p.dark { 0.86 } else { 0.90 })
        };
        frame.rect_clipped(apply_r, 6.0, apply_bg, area);
        let apply_tw = frame.measure(font, "应用");
        ui_text_small(
            frame,
            app,
            apply_r.x + (apply_r.w - apply_tw) / 2.0,
            apply_r,
            "应用",
            p.text_on_accent,
            apply_r,
        );
        app.hits
            .agent
            .push(apply_r.intersect(area), AgentHit::PickerContextApply);

        if let Some(err) = picker.context.error.as_deref() {
            let err_r = Rect::new(track.x, input_r.bottom() + 2.0, track.w, 16.0);
            let shown_err = truncate_end(frame, err, app.fonts.ui_small, err_r.w);
            ui_text_small(frame, app, err_r.x, err_r, &shown_err, p.error, area);
        }
    }
}
