//! 【Winc Agent】【Synara 双层嵌套输入台】参考 Synara 输入区双层结构与美学：
//! - 外层柔和浅底托盘顶部呈现紧凑环境胶囊（本机 / 工作区目录 / Git 分支）与右侧「当前文件」自动附带开关；
//! - 内层 16px 浮起纯白/亮炭圆角卡片内支持粘贴图片真实缩略图预览（`frame.pixels` + 悬停删除角标）与附加文件胶囊；
//! - 底部工具栏左置圆形 `+` 与权限模式触发器，右置上下文进度环、模型/思考强度阶梯条与 28px 高对比发送/停止圆键。

use cpui_render::{Font, Frame, Rect};

use super::area_scrollbar::{
    COMPOSER_RAIL_W, composer_line_limits, draw_composer_line_badge, draw_composer_overflow_rail,
};
use super::composer_rich::{
    build_composer_field_highlights, cached_scaled_thumb, draw_attached_context_chips,
    draw_pasted_block_chips,
};
use super::composer_tray::{ENV_TRAY_TOP_H, draw_env_tray_bar};
use super::icons as agent_icons;
use super::model_logo::draw_composer_model_logo;
use super::ui;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons::{self, Direction};
use crate::theme::RADIUS_ROW;
use crate::view::{
    AREA_LINE, AreaWrap, center, draw_area_field_highlighted, truncate_end, ui_text_small,
    wrap_area_field,
};

/// 粘贴图片缩略图卡片边长（逻辑像素）。
pub(super) const THUMB_CARD_SIZE: f32 = 52.0;
/// 输入台外层卡片上下外边距总和（顶 4px + 底 10px）。
const CARD_OUTER_V: f32 = 14.0;
/// 输入台底部工具栏高度与文本区底部呼吸间距（逻辑像素）。
const COMPOSER_TOOLBAR_H: f32 = 36.0;
const COMPOSER_AREA_BOTTOM_GAP: f32 = 4.0;
/// 粘贴图片缩略图条垂直步进高度（与 [`draw_image_thumbs_strip`] 返回增量严格一致）。
const THUMB_STRIP_STEP_H: f32 = THUMB_CARD_SIZE + 8.0;
/// 手动附加上下文胶囊条与大段粘贴折叠条的垂直步进高度。
const CHIP_STRIP_STEP_H: f32 = 27.0;

/// 计算输入台卡片顶部在进入附件/文本区之前的内部偏移（测量与绘制共用，避免高度漂移）。
///
/// 参数:
/// - `show_tray`: 是否展示顶部环境栏
///
/// 返回:
/// - 卡片顶沿至内容起点的逻辑像素高度
fn composer_top_inner_pad(show_tray: bool) -> f32 {
    if show_tray {
        ENV_TRAY_TOP_H + 9.0
    } else {
        10.0
    }
}

/// 输入台测量结果（由 `measure_composer_layout` 计算并直接交给 `draw_composer` 复用，避免同帧二次折行）。
pub(super) struct ComposerMeasure {
    pub(super) height: f32,
    area_w: f32,
    default_cap: usize,
    wrap: AreaWrap,
}

/// 依据输入行数、粘贴图片缩略图与附加文件胶囊计算双层悬浮输入台整体高度，并缓存当帧折行供绘制直接复用。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel_w`: 主工作区宽度
/// - `panel_h`: 主工作区高度
///
/// 返回:
/// - 含高度与已折行 `AreaWrap` 的 [`ComposerMeasure`]
pub(super) fn measure_composer_layout(
    app: &mut App,
    frame: &mut Frame<'_>,
    panel_w: f32,
    panel_h: f32,
) -> ComposerMeasure {
    let (_, col_w) = ui::column_span(Rect::new(0.0, 0.0, panel_w, 100.0), 14.0);
    let (default_cap, active_cap) = composer_line_limits(panel_h, app.agent.composer_expanded);
    let base_w = (col_w - 24.0).max(40.0);
    let mut composer = std::mem::take(&mut app.agent.composer);
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Composer);
    let mut area_w = if app.agent.composer_expanded {
        (base_w - COMPOSER_RAIL_W).max(40.0)
    } else {
        base_w
    };
    let mut wrap = wrap_area_field(app, frame, area_w, &mut composer, focused);
    if !app.agent.composer_expanded && wrap.lines() > default_cap {
        area_w = (base_w - COMPOSER_RAIL_W).max(40.0);
        wrap = wrap_area_field(app, frame, area_w, &mut composer, focused);
    }
    let lines = wrap.lines().clamp(1, active_cap);
    app.agent.composer = composer;

    let show_tray = app.agent.child_view.is_none() && col_w >= 260.0;
    let top_inner = composer_top_inner_pad(show_tray);
    let img_h = if app.agent.attached_images.is_empty() {
        0.0
    } else {
        THUMB_STRIP_STEP_H
    };
    let ctx_h = if app.agent.attached_contexts.is_empty() {
        0.0
    } else {
        CHIP_STRIP_STEP_H
    };
    let paste_h = if app.agent.pasted_blocks.is_empty() {
        0.0
    } else {
        CHIP_STRIP_STEP_H
    };
    let height = CARD_OUTER_V
        + top_inner
        + img_h
        + ctx_h
        + paste_h
        + lines as f32 * AREA_LINE
        + COMPOSER_AREA_BOTTOM_GAP
        + COMPOSER_TOOLBAR_H;
    ComposerMeasure {
        height,
        area_w,
        default_cap,
        wrap,
    }
}

/// 在面板底部 `rect` 绘制与 Winc 设计系统统一的单层圆角输入台。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 输入台可用矩形
/// - `measured`: 本帧 [`measure_composer_layout`] 产出的折行与宽度结果
pub(super) fn draw_composer(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    measured: ComposerMeasure,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    // 1. 一体化 12px 单层圆角卡片 + 无缝内嵌顶部环境微区分区（消除双层嵌套与脏灰浮影）
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let show_tray = app.agent.child_view.is_none() && col_w >= 260.0;
    let card = Rect::new(col_x, rect.y + 4.0, col_w, (rect.h - CARD_OUTER_V).max(60.0));
    let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Composer);
    let fill = ui::composer_surface(p);

    ui::draw_composer_card(frame, card, p, rect);
    if show_tray {
        draw_env_tray_bar(app, frame, card, hover);
    }
    // 记录完整输入台外框供上方浮层锚定避让
    app.hits.agent.composer_card = Some(card);

    let open_picker = match app.agent.modal.as_ref() {
        Some(AgentModal::Picker(pk)) => Some(pk.kind),
        _ => None,
    };

    let mut y = card.y + composer_top_inner_pad(show_tray);

    // 2. 粘贴图片真实缩略图预览行（展示 `frame.pixels` 圆角图块 + 右上角删除 `×`）
    if !app.agent.attached_images.is_empty() {
        y = draw_attached_image_thumbs(app, frame, card, rect, y, hover);
    }

    // 3. 手动附加的编辑器上下文胶囊与大段粘贴折叠胶囊条
    if !app.agent.attached_contexts.is_empty() {
        y = draw_attached_context_chips(app, frame, card, rect, y);
    }
    if !app.agent.pasted_blocks.is_empty() {
        y = draw_pasted_block_chips(app, frame, card, rect, y);
    }

    // 4. 严格对齐 `12px` 光学网格的多行对话输入区（直接复用测量阶段折行结果，避免同帧二次折行）
    let toolbar_h = COMPOSER_TOOLBAR_H;
    let area_h = (card.bottom() - toolbar_h - COMPOSER_AREA_BOTTOM_GAP - y).max(AREA_LINE);
    let default_cap = measured.default_cap;
    let area_w = measured.area_w;
    let wrap = measured.wrap;
    let image_labels: Vec<String> = app
        .agent
        .attached_images
        .iter()
        .map(|img| img.label.clone())
        .collect();
    let pasted_labels: Vec<String> = app
        .agent
        .pasted_blocks
        .iter()
        .map(|blk| blk.label.clone())
        .collect();
    let highlights = build_composer_field_highlights(
        p,
        fill,
        app.agent.composer.text(),
        &image_labels,
        &pasted_labels,
        &app.agent.composer_committed_atoms,
    );
    let mut composer = std::mem::take(&mut app.agent.composer);
    let total_lines = wrap.lines();
    let area = Rect::new(card.x + 12.0, y, area_w, area_h);
    let ph_raw = if app.agent.child_view.is_some() {
        "输入发给当前 Worker 的消息…"
    } else if app.agent.busy {
        "输入内容插话引导，或排队执行…"
    } else if area.w < 320.0 {
        "输入需求、/ 命令、@ 文件或 # 技能…"
    } else {
        "向 Agent 提问，输入 / 命令、@ 引用文件、# 调用技能或粘贴图片…"
    };
    let ph = truncate_end(frame, ph_raw, app.fonts.ui, (area.w - 4.0).max(20.0));
    let caret = draw_area_field_highlighted(
        app,
        frame,
        area,
        &mut composer,
        wrap,
        &ph,
        focused,
        &highlights,
    );
    app.agent.composer = composer;
    if focused {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(area.intersect(rect), AgentHit::ComposerInput);
    draw_composer_overflow_rail(app, frame, card, rect, area, total_lines, default_cap, fill);

    // 5. 底部工具栏：统一 `12px` 左右对齐，主操作 `+` 与 `↑`/`■` 采用圆形按钮，辅助控件采用 `RADIUS_ROW (6px)`
    let tb = Rect::new(
        card.x + 12.0,
        card.bottom() - toolbar_h + 2.0,
        (card.w - 24.0).max(40.0),
        26.0,
    );
    if app.agent.child_view.is_some() {
        super::child_view_banner::draw_worker_send(app, frame, tb, rect);
        return;
    }
    let tb_cy = tb.y + tb.h / 2.0;
    let send_size = 26.0;
    let send_radius = send_size / 2.0;
    let send_r = Rect::new((tb.right() - send_size).round(), tb.y, send_size, send_size);
    let mut right_cursor = send_r.x - 8.0;

    // 5.1 最右侧主发送 / 停止圆形按钮（品牌强调色 `accent_fill`）
    if app.agent.busy {
        let can_steer = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty()
            || !app.agent.attached_contexts.is_empty();
        if can_steer {
            let send_hov = hover == Some(AgentHit::ComposerSubmit);
            let send_bg = if send_hov {
                p.accent_fill.alpha(0.85)
            } else {
                p.accent_fill
            };
            frame.rect_clipped(send_r, send_radius, send_bg, card);
            agent_icons::send_arrow(frame, center(send_r), p.text_on_accent, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);

            let stop_r = Rect::new((send_r.x - send_size - 6.0).round(), send_r.y, send_size, send_size);
            let stop_hov = hover == Some(AgentHit::ComposerStop);
            let stop_bg = ui::tinted_surface(fill, p.error, if stop_hov { 0.22 } else { 0.13 });
            ui::draw_bordered_card(frame, stop_r, send_radius, p.error.alpha(0.32), stop_bg, card);
            agent_icons::stop_square(frame, center(stop_r), p.error, card);
            app.hits.agent.push(stop_r.intersect(rect), AgentHit::ComposerStop);
            right_cursor = stop_r.x - 8.0;
        } else {
            let stop_hov = hover == Some(AgentHit::ComposerStop);
            let stop_bg = ui::tinted_surface(fill, p.error, if stop_hov { 0.22 } else { 0.13 });
            ui::draw_bordered_card(frame, send_r, send_radius, p.error.alpha(0.32), stop_bg, card);
            agent_icons::stop_square(frame, center(send_r), p.error, card);
            app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerStop);
        }
    } else {
        let ready = !app.agent.composer.text().trim().is_empty()
            || !app.agent.attached_images.is_empty()
            || !app.agent.attached_contexts.is_empty();
        let send_hov = hover == Some(AgentHit::ComposerSubmit);
        if ready {
            let bg = if send_hov {
                p.accent_fill.alpha(0.85)
            } else {
                p.accent_fill
            };
            frame.rect_clipped(send_r, send_radius, bg, card);
            agent_icons::send_arrow(frame, center(send_r), p.text_on_accent, card);
        } else {
            let bg = if send_hov {
                ui::hover_over(ui::soft_surface(p), p)
            } else {
                ui::soft_surface(p)
            };
            ui::draw_bordered_card(frame, send_r, send_radius, ui::hairline(p), bg, card);
            agent_icons::send_arrow(
                frame,
                center(send_r),
                if send_hov { p.text_muted } else { p.text_dim },
                card,
            );
        }
        app.hits.agent.push(send_r.intersect(rect), AgentHit::ComposerSubmit);
    }

    // 5.2 左侧附件 `+` 圆形按钮（24×24）+ 竖分割线 + 权限模式芯片
    let mut left_cursor = tb.x;
    let add_size = 24.0;
    let add_r = Rect::new(left_cursor.round(), tb.y + 1.0, add_size, add_size);
    let add_hov = hover == Some(AgentHit::ComposerAttachContext);
    let add_bg = if add_hov {
        ui::hover_over(ui::soft_surface(p), p)
    } else {
        ui::soft_surface(p)
    };
    ui::draw_bordered_card(frame, add_r, add_size / 2.0, ui::hairline(p), add_bg, card);
    icons::plus(
        frame,
        center(add_r),
        8.5,
        if add_hov { p.text } else { p.text_muted },
        add_r,
    );
    app.hits
        .agent
        .push(add_r.intersect(rect), AgentHit::ComposerAttachContext);
    left_cursor = add_r.right() + 6.0;

    let mode_raw = if app.agent.current_mode.is_empty() {
        "default".to_string()
    } else {
        app.agent.current_mode.clone()
    };
    let mode_elevated = mode_raw.eq_ignore_ascii_case("yolo")
        || mode_raw.eq_ignore_ascii_case("full")
        || mode_raw.eq_ignore_ascii_case("bypass")
        || mode_raw.eq_ignore_ascii_case("bypasspermissions")
        || mode_raw.eq_ignore_ascii_case("full-auto");
    let mode_label = match mode_raw.as_str() {
        "default" => "默认审批",
        "yolo" | "bypassPermissions" | "full-auto" => "完全放行",
        "plan" => "规划模式",
        "accept-edits" | "acceptEdits" => "自动接受修改",
        other => other,
    };
    let mode_col = if mode_elevated {
        p.warning
    } else if mode_raw == "plan" {
        p.accent
    } else {
        p.text_muted
    };
    let mode_max = (right_cursor - left_cursor - 96.0).clamp(0.0, 140.0);
    if mode_max >= 52.0 {
        frame.rect_clipped(
            Rect::new(left_cursor.round(), (tb_cy - 6.0).round(), 1.0, 12.0),
            0.0,
            ui::soft_divider(p),
            card,
        );
        left_cursor += 7.0;
        let mode_hov =
            hover == Some(AgentHit::ComposerPickMode) || open_picker == Some(AgentPickerKind::Mode);
        let txt = truncate_end(frame, mode_label, app.fonts.ui_small, mode_max - 34.0);
        let mw = (frame.measure(Font::ui(app.fonts.ui_small), &txt) + 34.0).min(mode_max);
        let mr = Rect::new(left_cursor.round(), tb.y + 1.0, mw, 24.0);
        // 常态不绘制胶囊底色与边框，仅按模式着色文字与图标；悬停或打开下拉时呈现克制中性底色
        if mode_hov {
            let bg = if open_picker == Some(AgentPickerKind::Mode) {
                ui::neutral_selected(p, fill)
            } else {
                p.hover
            };
            frame.rect_clipped(mr, RADIUS_ROW, bg, card);
        }
        agent_icons::shield_mode(frame, (mr.x + 11.0, tb_cy), mode_elevated, mode_col, mr);
        ui_text_small(frame, app, mr.x + 21.0, mr, &txt, mode_col, mr);
        icons::chevron(
            frame,
            (mr.right() - 7.5, tb_cy + 0.5),
            4.5,
            Direction::Down,
            mode_col.alpha(0.75),
            mr,
        );
        app.hits
            .agent
            .push(mr.intersect(rect), AgentHit::ComposerPickMode);
        left_cursor = mr.right() + 6.0;
    }

    // 5.3 右侧思考深度（阶梯条）+ 模型选择器（紧凑配对，共享 `RADIUS_ROW = 6px`）
    let mut drew_effort = false;
    if let Some(eff) = app.current_agent_effort_label() {
        let avail = right_cursor - left_cursor;
        if avail >= 122.0 {
            let eff_hov = hover == Some(AgentHit::ComposerPickEffort)
                || open_picker == Some(AgentPickerKind::Effort);
            let txt = truncate_end(frame, &eff, app.fonts.ui_small, 52.0);
            let ew = frame.measure(Font::ui(app.fonts.ui_small), &txt) + 26.0;
            let er = Rect::new((right_cursor - ew).round(), tb.y + 1.0, ew, 24.0);
            if eff_hov {
                let bg = if open_picker == Some(AgentPickerKind::Effort) {
                    ui::neutral_selected(p, fill)
                } else {
                    p.hover
                };
                frame.rect_clipped(er, RADIUS_ROW, bg, card);
            }
            let ink = if eff_hov { p.text } else { p.text_dim };
            ui_text_small(frame, app, er.x + 6.0, er, &txt, ink, er);
            let lvl = effort_signal_level(&eff);
            agent_icons::effort_bars(
                frame,
                (er.right() - 10.0, tb_cy),
                lvl,
                if eff_hov { p.text } else { p.text_muted },
                ui::hairline(p),
                er,
            );
            app.hits
                .agent
                .push(er.intersect(rect), AgentHit::ComposerPickEffort);
            right_cursor = er.x - 2.0;
            drew_effort = true;
        }
    }

    let mut drew_model = false;
    let model_lbl = app.current_agent_composer_model_label();
    let model_avail = right_cursor - left_cursor;
    if model_avail >= 48.0 {
        let model_hov = hover == Some(AgentHit::ComposerPickModel)
            || open_picker == Some(AgentPickerKind::Model)
            || open_picker == Some(AgentPickerKind::Backend);
        let show_chevron = !drew_effort;
        let extra = if show_chevron { 34.0 } else { 24.0 };
        let max_text = (model_avail - extra).clamp(24.0, 184.0);
        let txt = truncate_end(frame, &model_lbl, app.fonts.ui_small, max_text);
        let mw = (frame.measure(Font::ui(app.fonts.ui_small), &txt) + extra).min(model_avail);
        let mr = Rect::new((right_cursor - mw).round(), tb.y + 1.0, mw, 24.0);
        if model_hov {
            let bg = if matches!(
                open_picker,
                Some(AgentPickerKind::Model | AgentPickerKind::Backend)
            ) {
                ui::neutral_selected(p, fill)
            } else {
                p.hover
            };
            frame.rect_clipped(mr, RADIUS_ROW, bg, card);
        }
        let ink = if model_hov { p.text } else { p.text_muted };
        draw_composer_model_logo(app, frame, (mr.x + 11.0, tb_cy), ink, mr);
        ui_text_small(frame, app, mr.x + 21.0, mr, &txt, ink, mr);
        if show_chevron {
            icons::chevron(
                frame,
                (mr.right() - 7.5, tb_cy + 0.5),
                4.5,
                Direction::Down,
                p.text_dim,
                mr,
            );
        }
        app.hits
            .agent
            .push(mr.intersect(rect), AgentHit::ComposerPickModel);
        right_cursor = mr.x - 6.0;
        drew_model = true;
    }

    // 5.4 环形上下文容量进度环（与模型组之间以 1px 竖分割线形成清晰功能分组）
    if app.agent.transcript.context_window > 0 {
        let frac = (app.agent.transcript.context_used as f32
            / app.agent.transcript.context_window as f32)
            .clamp(0.0, 1.0);
        let pct = (frac * 100.0).round() as u32;
        let ring_col = if pct >= 95 {
            p.error
        } else if pct >= 85 {
            p.warning
        } else {
            p.text_muted
        };
        let track_col = p.text_dim.alpha(if p.dark { 0.34 } else { 0.28 });
        let pct_txt = format!("{pct}%");
        let pct_w = frame.measure(Font::ui(app.fonts.ui_small), &pct_txt);
        let sep_w = if drew_model { 9.0 } else { 0.0 };
        let avail = right_cursor - left_cursor - sep_w;
        let meter_hov = hover == Some(AgentHit::ComposerContextMeter);
        if avail >= pct_w + 26.0 {
            if drew_model {
                frame.rect_clipped(
                    Rect::new((right_cursor - 2.0).round(), (tb_cy - 6.0).round(), 1.0, 12.0),
                    0.0,
                    ui::soft_divider(p),
                    card,
                );
                right_cursor -= sep_w;
            }
            let meter_w = pct_w + 25.0;
            let meter_r = Rect::new((right_cursor - meter_w).round(), tb.y + 1.0, meter_w, 24.0);
            if meter_hov {
                frame.rect_clipped(meter_r, RADIUS_ROW, p.hover, card);
            }
            icons::progress_ring(
                frame,
                (meter_r.x + 10.5, tb_cy),
                frac.max(0.04),
                ring_col,
                track_col,
                card,
            );
            ui_text_small(
                frame,
                app,
                meter_r.x + 20.0,
                meter_r,
                &pct_txt,
                if meter_hov { p.text } else { p.text_dim },
                card,
            );
            app.hits
                .agent
                .push(meter_r.intersect(rect), AgentHit::ComposerContextMeter);
            right_cursor = meter_r.x - 6.0;
        } else if avail >= 24.0 {
            if drew_model {
                frame.rect_clipped(
                    Rect::new((right_cursor - 2.0).round(), (tb_cy - 6.0).round(), 1.0, 12.0),
                    0.0,
                    ui::soft_divider(p),
                    card,
                );
                right_cursor -= sep_w;
            }
            let meter_r = Rect::new((right_cursor - 22.0).round(), tb.y + 1.0, 22.0, 24.0);
            if meter_hov {
                frame.rect_clipped(meter_r, RADIUS_ROW, p.hover, card);
            }
            icons::progress_ring(
                frame,
                center(meter_r),
                frac.max(0.04),
                ring_col,
                track_col,
                card,
            );
            app.hits
                .agent
                .push(meter_r.intersect(rect), AgentHit::ComposerContextMeter);
            right_cursor = meter_r.x - 6.0;
        }
    }
    draw_composer_line_badge(app, frame, left_cursor, right_cursor, tb, total_lines, default_cap, card);
}

/// 在输入台顶部绘制粘贴图片的真实圆角缩略图卡片（支持点击右上角 `×` 移除）。
fn draw_attached_image_thumbs(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    outer_clip: Rect,
    y: f32,
    hover: Option<AgentHit>,
) -> f32 {
    let images = std::mem::take(&mut app.agent.attached_images);
    let next_y = draw_image_thumbs_strip(
        app,
        frame,
        &images,
        card,
        outer_clip,
        y,
        hover,
        AgentHit::ComposerPreviewImage,
        AgentHit::ComposerRemoveImage,
    );
    app.agent.attached_images = images;
    next_y
}

/// 可复用的圆角图片缩略图条渲染器（供底部输入台与历史消息就地编辑卡片共享）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `images`: 待渲染的图片附件列表
/// - `card`: 所属编辑卡片矩形
/// - `outer_clip`: 外层可视区裁剪框
/// - `y`: 缩略图行顶边纵坐标
/// - `hover`: 当前悬停控件
/// - `preview_hit`: 点击缩略图查看原图对应的命中构造器
/// - `remove_hit`: 点击右上角 `×` 移除图片对应的命中构造器
///
/// 返回:
/// - 缩略图行下方的下一块内容起始纵坐标
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_image_thumbs_strip(
    app: &mut App,
    frame: &mut Frame<'_>,
    images: &[crate::app::agent::AttachedImage],
    card: Rect,
    outer_clip: Rect,
    y: f32,
    hover: Option<AgentHit>,
    preview_hit: impl Fn(usize) -> AgentHit,
    remove_hit: impl Fn(usize) -> AgentHit,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let scale = frame.scale().max(1.0);
    let mut cx = card.x + 12.0;
    let max_x = card.right() - 12.0;

    for (idx, img) in images.iter().enumerate() {
        if cx + THUMB_CARD_SIZE > max_x {
            break;
        }
        let tile = Rect::new(cx, y, THUMB_CARD_SIZE, THUMB_CARD_SIZE);
        let p_hit = preview_hit(idx);
        let r_hit = remove_hit(idx);
        let preview_hov = hover == Some(p_hit);
        let remove_hov = hover == Some(r_hit);
        let border_col = if remove_hov {
            p.error.alpha(0.55)
        } else if preview_hov {
            p.accent.alpha(0.65)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(
            frame,
            tile,
            10.0,
            border_col,
            ui::soft_surface(p),
            card.intersect(outer_clip),
        );
        if let Some(px) = &img.thumb {
            let inner = tile.inset(3.0, 3.0);
            let target_side = (inner.w * scale).round().max(1.0) as u32;
            let factor = (target_side as f32 / px.width.max(1) as f32)
                .min(target_side as f32 / px.height.max(1) as f32)
                .min(1.0);
            let tw = ((px.width as f32 * factor).round().max(1.0)) as u32;
            let th = ((px.height as f32 * factor).round().max(1.0)) as u32;
            // 1. 原始尺寸直接零拷贝绘制；需要缩放时走有界 LRU 缩略图缓存避免每帧双线性重采样
            if tw == px.width && th == px.height {
                let draw_w = px.width as f32 / scale;
                let draw_h = px.height as f32 / scale;
                let ox = inner.x + (inner.w - draw_w) / 2.0;
                let oy = inner.y + (inner.h - draw_h) / 2.0;
                frame.pixels(
                    (ox, oy),
                    px.width,
                    px.height,
                    &px.rgba,
                    inner.intersect(outer_clip),
                );
            } else {
                let scaled = cached_scaled_thumb(px, tw, th);
                let draw_w = scaled.width as f32 / scale;
                let draw_h = scaled.height as f32 / scale;
                let ox = inner.x + (inner.w - draw_w) / 2.0;
                let oy = inner.y + (inner.h - draw_h) / 2.0;
                frame.pixels(
                    (ox, oy),
                    scaled.width,
                    scaled.height,
                    &scaled.rgba,
                    inner.intersect(outer_clip),
                );
            }
        } else {
            let lbl = truncate_end(frame, &img.label, app.fonts.ui_small, tile.w - 8.0);
            ui_text_small(
                frame,
                app,
                tile.x + 4.0,
                tile,
                &lbl,
                p.text_dim,
                tile.intersect(outer_clip),
            );
        }

        // 先登记缩略图本体热区（点击查看原图），再登记右上角关闭钮热区（后入栈优先命中）
        app.hits.agent.push(tile.intersect(outer_clip), p_hit);

        let close_r = Rect::new(tile.right() - 16.0, tile.y + 2.0, 14.0, 14.0);
        frame.rect_clipped(
            close_r,
            7.0,
            if remove_hov { p.error } else { p.popup_bg.alpha(0.92) },
            card.intersect(outer_clip),
        );
        icons::close(
            frame,
            center(close_r),
            4.6,
            if remove_hov { p.text_on_accent } else { p.text_muted },
            card.intersect(outer_clip),
        );
        let close_hit_r = Rect::new(tile.right() - 18.0, tile.y, 18.0, 18.0);
        app.hits
            .agent
            .push(close_hit_r.intersect(outer_clip), r_hit);
        cx += THUMB_CARD_SIZE + 8.0;
    }

    y + THUMB_CARD_SIZE + 8.0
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
