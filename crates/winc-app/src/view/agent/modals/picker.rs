//! 【Winc Agent】【锚定下拉选择浮层】参考 Synara 模型/权限/会话 Popover 设计：
//! - 无全屏暗色遮罩，紧贴对应触发控件弹出，宽度自动适配面板列宽不越过分隔线；
//! - `Model` 浮层顶部集成内核与外部 ACP 后端一键切换标签条（内置 / AGY / Codex / Claude）及 `+` 接入入口，
//!   底部集成推理思考强度分段滑块（与 Synara 参考图一致，一站式切换后端、模型与思考深度）。

use cpui_render::{Font, Frame, Rect};

use super::draw_modal_scrollbar;
use super::picker_context::{draw_context_limit_section, measure_context_section_height};
use crate::app::agent::modals::AgentPickerState;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::model_logo::draw_picker_item_logo;
use crate::view::agent::ui;
use crate::view::{center, draw_bar_field, draw_card, field_box, truncate_end, ui_text, ui_text_small};

/// 绘制紧贴触发控件的 Synara 风格下拉选择浮层（模型浮层集成 ACP 切换栏与思考深度滑块）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
pub(super) fn draw_anchored(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Picker(picker) = &mut modal {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        let hover = match app.pointer.hover {
            Hover::Agent(h) => Some(h),
            _ => None,
        };

        let is_model_hub = picker.kind == AgentPickerKind::Model;
        let route_tabs = if is_model_hub {
            app.agent_route_tabs()
        } else {
            Vec::new()
        };
        let effort_choices: Vec<(String, String, bool)> = if is_model_hub {
            app.agent
                .config_options
                .iter()
                .find(|c| c.id == "thought_level" || c.category == "thought_level")
                .map(|opt| {
                    opt.options
                        .iter()
                        .map(|o| (o.value.clone(), o.name.clone(), o.value == opt.current_value))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let has_effort_bar = effort_choices.len() >= 2;
        let context_view = if is_model_hub {
            app.agent_model_context_limit_view()
        } else {
            None
        };
        let context_h = measure_context_section_height(context_view.as_ref(), picker);

        // 1. 按候选数与扩展区计算自适应紧凑浮层高宽
        let filtered = picker.filtered_indices();
        let has_search = picker.shows_search();
        let has_detail = picker.items.iter().any(|it| !it.detail.trim().is_empty());
        let row_h: f32 = if has_detail { 38.0 } else { 30.0 };
        let max_rows = if is_model_hub {
            if context_h > 0.0 && has_effort_bar { 5 } else { 6 }
        } else if has_search {
            7
        } else {
            6
        };
        let visible_rows = filtered.len().clamp(1, max_rows);

        let top_bar_h = if is_model_hub { 34.0 } else { 26.0 };
        let search_h = if has_search { 34.0 } else { 0.0 };
        let list_h = if filtered.is_empty() {
            34.0
        } else {
            visible_rows as f32 * row_h
        };
        let effort_h = if has_effort_bar { 56.0 } else { 0.0 };
        let footer_h = context_h + effort_h;

        let win = app.layout.window;
        let main = app.hits.agent.main_area;
        let target_w = preferred_popover_width(picker);
        let panel_cap = if main.w >= 220.0 {
            main.w - 16.0
        } else {
            win.w - 20.0
        };
        let card_w = target_w.min(panel_cap.min(win.w - 20.0).max(180.0));
        let card_h =
            (top_bar_h + search_h + list_h + footer_h + 12.0).min((win.h - 24.0).max(120.0));

        // 2. 计算锚定坐标并绘制无全屏黑幕的浮起卡片
        let card = compute_popover_rect(app, picker.kind, card_w, card_h);
        draw_card(frame, p, card, ui::RADIUS_PANEL, p.popup_bg);
        app.hits.agent.modal_card = Some(card);

        // 3. 顶部栏：模型浮层渲染「本地供应商 | 动态 ACP 后端」路由标签条 + 路由管理入口；其余渲染紧凑标题条
        let mut cursor_y = if is_model_hub {
            draw_route_tab_bar(app, frame, card, &route_tabs, hover)
        } else {
            let head = Rect::new(card.x + 12.0, card.y + 5.0, (card.w - 24.0).max(40.0), 20.0);
            let short_title = compact_picker_title(picker.kind, &picker.title);
            let sel_idx = if filtered.is_empty() {
                0
            } else {
                picker.selected.min(filtered.len() - 1)
            };
            let head_lbl = if filtered.len() > visible_rows {
                format!("{short_title} · {}/{}", sel_idx + 1, filtered.len())
            } else {
                short_title.to_owned()
            };
            ui_text_small(frame, app, head.x, head, &head_lbl, p.text_dim, card);
            ui::draw_keycap_pill(app, frame, head.right(), head.y + 10.0, "Enter", card);
            card.y + top_bar_h + 2.0
        };

        // 4. 内联搜索栏（模型 / 会话 / 超 6 项列表显示）
        if has_search {
            let filter_r = Rect::new(card.x + 10.0, cursor_y, (card.w - 20.0).max(60.0), 27.0);
            let focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && !picker.context_focus;
            field_box(app, frame, filter_r, p.popup_bg, focused, false);
            icons::search(
                frame,
                (filter_r.x + 13.0, filter_r.y + 13.5),
                0.82,
                p.text_dim,
                filter_r,
            );
            let ph = search_placeholder(picker.kind);
            let caret = draw_bar_field(
                app,
                frame,
                Rect::new(
                    filter_r.x + 25.0,
                    filter_r.y,
                    (filter_r.w - 33.0).max(20.0),
                    filter_r.h,
                ),
                &mut picker.filter,
                ph,
                focused,
            );
            if focused {
                app.ime.cursor = caret;
            }
            app.hits.agent.push(filter_r, AgentHit::PickerSearchField);
            cursor_y = filter_r.bottom() + 6.0;
        }

        // 5. 候选项列表（中性 10px 选中胶囊 + 当前勾标 + 极细滚动条）
        let list_bottom = card.bottom() - footer_h - 6.0;
        let list = Rect::new(
            card.x + 6.0,
            cursor_y,
            (card.w - 12.0).max(40.0),
            (list_bottom - cursor_y).max(26.0),
        );
        if filtered.is_empty() {
            picker.selected = 0;
            ui_text_small(
                frame,
                app,
                list.x + 8.0,
                Rect::new(list.x, list.y + 4.0, list.w, 22.0),
                "未找到匹配项",
                p.text_dim,
                list,
            );
        } else {
            picker.selected = picker.selected.min(filtered.len() - 1);
            let visible_cap = (list.h / row_h).floor().max(1.0) as usize;
            let start = picker.selected.saturating_sub(visible_cap.saturating_sub(1));
            let has_bar = filtered.len() > visible_cap;
            let row_w = (list.w - if has_bar { 7.0 } else { 0.0 }).max(40.0);

            let mut y = list.y;
            for (pos, &orig_idx) in filtered.iter().enumerate().skip(start).take(visible_cap) {
                let item = &picker.items[orig_idx];
                let row = Rect::new(list.x, y, row_w, row_h - 2.0);
                let hit = AgentHit::PickerItem(pos);
                let close_hit = AgentHit::PickerItemClose(pos);
                let is_sel = pos == picker.selected;
                let row_hov = hover == Some(hit) || hover == Some(close_hit);
                if is_sel {
                    frame.rect_clipped(
                        row,
                        RADIUS_ROW + 4.0,
                        ui::neutral_selected(p, p.popup_bg),
                        list,
                    );
                } else if row_hov {
                    frame.rect_clipped(row, RADIUS_ROW + 4.0, p.hover, list);
                }

                // 先压入整行命中区，再按需压入右侧关闭按钮，确保逆序命中测试优先命中关闭键
                app.hits.agent.push(row, hit);

                let mut right_edge = row.right() - 10.0;
                let can_close = picker.kind == AgentPickerKind::Session
                    && item.id.starts_with("tab|")
                    && (row_hov || is_sel || item.active);
                if can_close {
                    let close_r = Rect::new(
                        right_edge - 16.0,
                        row.y + (row.h - 16.0) / 2.0,
                        16.0,
                        16.0,
                    );
                    let close_hov = hover == Some(close_hit);
                    if close_hov {
                        frame.rect_clipped(close_r, 4.0, p.hover, row);
                    }
                    icons::close(
                        frame,
                        center(close_r),
                        5.2,
                        if close_hov { p.text } else { p.text_dim },
                        row,
                    );
                    app.hits.agent.push(close_r, close_hit);
                    right_edge = close_r.x - 6.0;
                }
                if item.active {
                    icons::done(frame, (right_edge - 6.0, row.y + row.h / 2.0), p.accent, row);
                    right_edge -= 20.0;
                }
                if !item.badge.is_empty() {
                    let bw = ui::measure_pill_w(app, frame, &item.badge);
                    ui::draw_pill_badge(
                        app,
                        frame,
                        right_edge - bw,
                        row.y + row.h / 2.0,
                        &item.badge,
                        ui::soft_surface(p),
                        Some(ui::soft_divider(p)),
                        p.text_muted,
                        row,
                    );
                    right_edge = right_edge - bw - 8.0;
                }

                let has_logo = matches!(
                    picker.kind,
                    AgentPickerKind::Model | AgentPickerKind::Backend
                );
                let text_x = if has_logo {
                    let logo_col = if item.active || is_sel || row_hov {
                        p.text
                    } else {
                        p.text_muted
                    };
                    draw_picker_item_logo(
                        app,
                        frame,
                        picker.kind,
                        &item.id,
                        &item.label,
                        (row.x + 17.5, row.y + row.h / 2.0),
                        logo_col,
                        row,
                    );
                    row.x + 30.0
                } else {
                    row.x + 10.0
                };

                let text_w = (right_edge - text_x).max(30.0);
                let lbl = truncate_end(frame, &item.label, app.fonts.ui_small, text_w);
                if item.detail.is_empty() {
                    ui_text_small(frame, app, text_x, row, &lbl, p.text, row);
                } else {
                    let lbl_ui = truncate_end(frame, &item.label, app.fonts.ui, text_w);
                    ui_text(
                        frame,
                        app,
                        text_x,
                        Rect::new(text_x, row.y + 2.0, text_w, 18.0),
                        &lbl_ui,
                        p.text,
                        row,
                    );
                    let det = truncate_end(frame, &item.detail, app.fonts.ui_small, text_w);
                    ui_text_small(
                        frame,
                        app,
                        text_x,
                        Rect::new(text_x, row.y + 19.0, text_w, 15.0),
                        &det,
                        p.text_dim,
                        row,
                    );
                }

                y += row_h;
            }
            if has_bar && list.h > 26.0 {
                let track = Rect::new(
                    list.right() - SCROLLBAR_THUMB,
                    list.y + 2.0,
                    SCROLLBAR_THUMB,
                    (list.h - 4.0).max(0.0),
                );
                draw_modal_scrollbar(
                    app,
                    frame,
                    track,
                    start as f32 * row_h,
                    filtered.len() as f32 * row_h,
                    list.h,
                    row_h,
                    list,
                );
            }
        }

        // 6. 模型浮层底部集成内置内核上下文上限快捷调节区（位于思考强度上方）
        if let Some(ctx_view) = context_view.as_ref() {
            let ctx_rect = Rect::new(
                card.x,
                card.bottom() - effort_h - context_h,
                card.w,
                context_h,
            );
            draw_context_limit_section(app, frame, ctx_rect, ctx_view, picker, hover);
        }

        // 7. 模型浮层底部集成推理思考深度滑块（参考 Synara 图 6 底部滑条）
        if has_effort_bar {
            let foot = Rect::new(card.x, card.bottom() - effort_h, card.w, effort_h);
            draw_effort_slider_footer(app, frame, foot, &effort_choices, hover);
        }
    }
    app.agent.modal = Some(modal);
}

/// 在模型浮层顶部绘制「本地供应商 | 动态 ACP 后端」运行时路由标签栏与接入中心入口。
fn draw_route_tab_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    tabs: &[crate::app::agent::sessions::AgentRouteTab],
    hover: Option<AgentHit>,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let bar = Rect::new(card.x + 8.0, card.y + 4.0, (card.w - 16.0).max(80.0), 28.0);
    let font = Font::ui(app.fonts.ui_small);

    // 1. 右端 `+` 按钮打开统一「本地供应商 / ACP 路由」面板
    let add_r = Rect::new(bar.right() - 24.0, bar.y + 2.0, 24.0, 24.0);
    let add_hov = hover == Some(AgentHit::PickerAddProvider);
    if add_hov {
        frame.rect_clipped(add_r, 6.0, p.hover, bar);
    }
    icons::plus(
        frame,
        center(add_r),
        8.5,
        if add_hov { p.text } else { p.text_muted },
        add_r,
    );
    app.hits.agent.push(add_r, AgentHit::PickerAddProvider);

    // 2. 依次绘制首项「本地供应商」与动态 ACP 后端标签，在两者之间渲染极细竖线分隔
    let max_right = add_r.x - 6.0;
    let mut cx = bar.x;
    for (idx, tab) in tabs.iter().enumerate() {
        if idx == 1 && !tab.is_local_provider {
            let sep_x = cx + 2.0;
            if sep_x + 28.0 <= max_right {
                frame.rect_clipped(
                    Rect::new(sep_x, bar.y + 7.0, 1.0, 14.0),
                    0.0,
                    ui::soft_divider(p),
                    bar,
                );
                cx += 7.0;
            }
        }
        let tw = frame.measure(font, &tab.label) + 14.0;
        if cx + tw > max_right {
            break;
        }
        let tr = Rect::new(cx, bar.y + 2.0, tw, 24.0);
        let hit = AgentHit::PickerBackendTab(idx);
        let hov = hover == Some(hit);
        if hov && !tab.active {
            frame.rect_clipped(tr, 6.0, p.hover, bar);
        }
        let col = if tab.active {
            p.text
        } else if hov {
            p.text_muted
        } else if tab.available {
            p.text_dim
        } else {
            p.text_dim.alpha(0.65)
        };
        ui_text_small(frame, app, tr.x + 7.0, tr, &tab.label, col, tr);
        if tab.active {
            let ul_col = if tab.is_local_provider {
                p.git_added
            } else {
                p.accent
            };
            let ul = Rect::new(tr.x + 6.0, bar.bottom() - 1.0, (tr.w - 12.0).max(8.0), 2.0);
            frame.rect_clipped(ul, 1.0, ul_col, card);
        }
        app.hits.agent.push(tr, hit);
        cx += tw + 2.0;
    }

    frame.rect_clipped(
        Rect::new(card.x + 1.0, bar.bottom() + 1.0, card.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(p),
        card,
    );
    bar.bottom() + 7.0
}

/// 在模型浮层底部绘制 Synara 风格推理强度进度滑块（点击任意档位立即切换）。
fn draw_effort_slider_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    foot: Rect,
    choices: &[(String, String, bool)],
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    frame.rect_clipped(
        Rect::new(foot.x + 1.0, foot.y, foot.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(p),
        foot,
    );

    let active_idx = choices.iter().position(|c| c.2).unwrap_or(0);
    let active_lbl = choices
        .get(active_idx)
        .map(|c| c.1.as_str())
        .unwrap_or("Default");
    let header_txt = format!("思考强度 · {active_lbl}");
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &header_txt);
    let lbl_row = Rect::new(foot.x + 12.0, foot.y + 5.0, foot.w - 24.0, 18.0);
    ui_text_small(
        frame,
        app,
        (foot.x + (foot.w - tw) / 2.0).max(lbl_row.x),
        lbl_row,
        &header_txt,
        p.accent,
        foot,
    );

    let track = Rect::new(foot.x + 14.0, foot.y + 26.0, (foot.w - 28.0).max(60.0), 20.0);
    frame.rect_clipped(track, track.h / 2.0, ui::soft_surface(p), foot);

    let count = choices.len().max(1);
    let seg_w = track.w / count as f32;
    let fill_w = ((active_idx + 1) as f32 * seg_w).clamp(track.h.min(track.w), track.w);
    frame.rect_clipped(
        Rect::new(track.x, track.y, fill_w, track.h),
        track.h / 2.0,
        p.accent.alpha(if p.dark { 0.85 } else { 0.90 }),
        foot,
    );

    // 各档位点击热点与微弱刻度点
    for idx in 0..count {
        let seg = Rect::new(track.x + idx as f32 * seg_w, track.y, seg_w, track.h);
        let hit = AgentHit::PickerEffortOption(idx);
        if hover == Some(hit) && idx != active_idx {
            frame.rect_clipped(seg, track.h / 2.0, p.hover, track);
        }
        if idx != active_idx {
            let dot_col = if idx < active_idx {
                p.text_on_accent.alpha(0.55)
            } else {
                p.text_dim.alpha(0.45)
            };
            let dot = Rect::new(seg.x + seg.w / 2.0 - 1.5, track.y + track.h / 2.0 - 1.5, 3.0, 3.0);
            frame.rect_clipped(dot, 1.5, dot_col, track);
        }
        app.hits.agent.push(seg, hit);
    }

    // 圆形滑块旋钮
    let knob_d = track.h - 4.0;
    let knob_min = track.x + 2.0;
    let knob_max = (track.right() - knob_d - 2.0).max(knob_min);
    let knob_x = (track.x + fill_w - knob_d - 2.0).clamp(knob_min, knob_max);
    let knob = Rect::new(knob_x, track.y + 2.0, knob_d, knob_d);
    frame.rect_clipped(knob, knob_d / 2.0, ui::elevated_surface(p), foot);
}

/// 根据选择器类型返回贴合内容密度的建议浮层宽度。
fn preferred_popover_width(picker: &AgentPickerState) -> f32 {
    match picker.kind {
        AgentPickerKind::Effort => 216.0,
        AgentPickerKind::Mode => 272.0,
        AgentPickerKind::Backend => 316.0,
        AgentPickerKind::Workspace => 316.0,
        AgentPickerKind::Model => 340.0,
        AgentPickerKind::Session => 340.0,
    }
}

/// 返回锚定下拉浮层顶部紧凑标题（优先精简传入标题并剔除冗余斜杠括号后缀）。
fn compact_picker_title(kind: AgentPickerKind, raw_title: &str) -> &str {
    let trimmed = raw_title
        .split(" (")
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(t) = trimmed {
        return t;
    }
    match kind {
        AgentPickerKind::Model => "模型",
        AgentPickerKind::Effort => "思考深度",
        AgentPickerKind::Mode => "权限模式",
        AgentPickerKind::Backend => "执行后端",
        AgentPickerKind::Session => "切换对话",
        AgentPickerKind::Workspace => "切换工作区",
    }
}

/// 返回搜索框简短占位提示。
fn search_placeholder(kind: AgentPickerKind) -> &'static str {
    match kind {
        AgentPickerKind::Model => "搜索模型…",
        AgentPickerKind::Session => "搜索历史对话…",
        AgentPickerKind::Workspace => "搜索工作区…",
        _ => "过滤选项…",
    }
}

/// 根据对应触发按钮矩形计算锚定浮层坐标，并钳位在工作区与窗口安全范围内。
fn compute_popover_rect(app: &App, kind: AgentPickerKind, card_w: f32, card_h: f32) -> Rect {
    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    let composer = app.hits.agent.composer_card;
    let bounds = if main.w >= card_w + 12.0 { main } else { win };

    let (raw_x, raw_y) = match kind {
        AgentPickerKind::Session => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::HeaderThreadSwitcher) {
                (anchor.x, anchor.bottom() + 6.0)
            } else if main.w > 40.0 {
                (main.x + 12.0, main.y + 42.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.y + 56.0)
            }
        }
        AgentPickerKind::Mode => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickMode) {
                (anchor.x, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.x + 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
            }
        }
        AgentPickerKind::Workspace => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickWorkspace) {
                (anchor.x, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.x + 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 110.0)
            }
        }
        AgentPickerKind::Effort => {
            if let Some(anchor) = app
                .hits
                .agent
                .hit_rect(AgentHit::ComposerPickEffort)
                .or_else(|| app.hits.agent.hit_rect(AgentHit::ComposerPickModel))
            {
                (anchor.right() - card_w, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.right() - card_w - 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
            }
        }
        AgentPickerKind::Model | AgentPickerKind::Backend => {
            if let Some(anchor) = app.hits.agent.hit_rect(AgentHit::ComposerPickModel) {
                (anchor.right() - card_w, anchor.y - card_h - 8.0)
            } else if let Some(c) = composer {
                (c.right() - card_w - 8.0, c.y - card_h - 6.0)
            } else {
                (win.x + (win.w - card_w) / 2.0, win.bottom() - card_h - 84.0)
            }
        }
    };

    let min_x = (bounds.x + 8.0).max(win.x + 8.0);
    let max_x = (bounds.right() - card_w - 8.0)
        .min(win.right() - card_w - 8.0)
        .max(min_x);
    let min_y = win.y + 10.0;
    let max_y = (win.bottom() - card_h - 10.0).max(min_y);
    Rect::new(
        raw_x.clamp(min_x, max_x).round(),
        raw_y.clamp(min_y, max_y).round(),
        card_w,
        card_h,
    )
}
