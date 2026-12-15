//! 【Winc Agent】【粘性交互抽屉】位于居中时间线与悬浮输入台之间，宽度与输入台严格对齐：
//! 1. 权限审批抽屉：14px 浮起卡片 + 细描边 + 警示标识与清晰语义动作按钮；
//! 2. `ask_user` 多题 Elicitation 交互表单：中性圆角选中态、题号步进器与补充输入框。

use cpui_render::{Frame, Rect};
use winc_agent::acp::ElicitationFieldKind;

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, field_box, truncate_end,
    ui_text, ui_text_small,
};

/// 权限按钮组单行内联时的水平间距（逻辑像素）。
const PERMISSION_BTN_GAP: f32 = 8.0;
const PERMISSION_PAGE_LINES: usize = 3;

/// 按各选项真实文本宽度判断是否适合单行排布权限按钮；若能完整容纳则返回按内容加权分配后的宽度列表，
/// 否则返回 `None` 以切换为全宽纵向堆叠，避免长文案被左右硬裁切。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `options`: 权限选项切片
/// - `inner_w`: 抽屉内部可用宽度
///
/// 返回:
/// - 全部选项无需裁切即可排入单行时返回 `Some(各按钮宽度)`；否则返回 `None`
fn permission_inline_widths(
    app: &App,
    frame: &mut Frame<'_>,
    options: &[winc_agent::acp::PermissionOption],
    inner_w: f32,
) -> Option<Vec<f32>> {
    let opt_count = options.len().min(4);
    if opt_count == 0 || opt_count > 3 {
        return None;
    }
    let natural: Vec<f32> = options
        .iter()
        .take(opt_count)
        .map(|opt| ui::action_button_w(app, frame, &opt.name, 60.0))
        .collect();
    let total_needed: f32 =
        natural.iter().sum::<f32>() + PERMISSION_BTN_GAP * (opt_count.saturating_sub(1) as f32);
    if total_needed <= inner_w {
        Some(ui::fit_inline_button_widths(
            &natural,
            inner_w,
            PERMISSION_BTN_GAP,
            true,
        ))
    } else {
        None
    }
}

/// 估算当前激活抽屉需要占据的高度（无抽屉时返回 `0.0`）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `panel_w`: 主工作区宽度
///
/// 返回:
/// - 抽屉区域逻辑高度
pub(super) fn measure_drawer_height(app: &App, frame: &mut Frame<'_>, panel_w: f32) -> f32 {
    let (_, col_w) = ui::column_span(Rect::new(0.0, 0.0, panel_w, 100.0), 14.0);
    let inner_w = (col_w - 28.0).max(60.0);
    if let Some(perm) = app.agent.permission.as_ref().filter(|p| !p.is_bot_review()) {
        let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w)
            .len()
            .min(PERMISSION_PAGE_LINES);
        let btn_rows = if permission_inline_widths(app, frame, &perm.req.options, inner_w).is_some()
        {
            1
        } else {
            perm.req.options.len().clamp(1, 4)
        };
        return (68.0 + title_lines as f32 * 18.0 + btn_rows as f32 * 30.0).min(244.0);
    }
    if let Some(el) = &app.agent.elicitation {
        let title_lines = el
            .current_field()
            .map(|f| {
                wrap_text_lines(frame, &f.title, app.fonts.ui, inner_w)
                    .len()
                    .clamp(1, if el.is_review() { 6 } else { 2 })
            })
            .unwrap_or(1);
        let opt_count = el.current_field().map_or(0, |f| match &f.kind {
            ElicitationFieldKind::SingleSelect(opts)
            | ElicitationFieldKind::MultiSelect { options: opts, .. } => opts.len().min(6),
            ElicitationFieldKind::Boolean { .. } => 2,
            _ => 0,
        });
        let height = 94.0 + title_lines as f32 * 19.0 + opt_count as f32 * 28.0;
        return if el.is_review() { height } else { height.min(344.0) };
    }
    0.0
}

/// 在给定矩形 `rect` 中绘制当前激活的粘性抽屉。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `rect`: 抽屉可用区域
pub(super) fn draw_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    if rect.h <= 4.0 {
        return;
    }
    if app.agent.permission.as_ref().is_some_and(|p| !p.is_bot_review()) {
        draw_permission_drawer(app, frame, rect);
    } else if app.agent.elicitation.is_some() {
        draw_elicitation_drawer(app, frame, rect);
    }
}

fn draw_permission_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let card = Rect::new(col_x, rect.y + 4.0, col_w, rect.h - 8.0);
    ui::draw_elevated_card(
        frame,
        card,
        ui::RADIUS_PANEL,
        ui::hairline(p),
        ui::elevated_surface(p),
        p.shadow,
        rect,
    );

    let Some(perm) = app.agent.permission.as_mut() else {
        return;
    };
    // 1. 【Winc Agent】【审批分页】窗口改变宽度后按实际折行数修正当前页
    let inner_w = (card.w - 28.0).max(60.0);
    let title_lines = wrap_text_lines(frame, &perm.req.title, app.fonts.ui_small, inner_w);
    let pages = title_lines.len().div_ceil(PERMISSION_PAGE_LINES).max(1);
    let page = perm.detail_page.min(pages - 1);
    perm.detail_page = page;
    let mut y = card.y + 11.0;
    let mut head = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(20.0), 20.0);
    if pages > 1 {
        let pager = Rect::new(head.right() - 144.0, y, 144.0, head.h);
        head.w = (head.w - pager.w - 4.0).max(0.0);
        draw_permission_pager(app, frame, pager, page, pages, rect);
    }
    let Some(perm) = app.agent.permission.as_ref() else { return };
    let hcy = head.y + head.h / 2.0;
    icons::warning(frame, (head.x + 6.0, hcy), p.warning, card);
    let badge = perm
        .req
        .audit_escalation
        .as_ref()
        .map(|e| e.kind.drawer_badge())
        .unwrap_or("需要授权确认");
    let hx = ui_text(frame, app, head.x + 18.0, head, badge, p.text, head);
    if !perm.req.kind.is_empty() && hx + 64.0 <= head.right() {
        ui::draw_pill_badge(
            app,
            frame,
            hx + 8.0,
            hcy,
            &perm.req.kind,
            ui::soft_surface(p),
            Some(ui::soft_divider(p)),
            p.text_muted,
            head,
        );
    }
    y += 24.0;

    // 2. 【Winc Agent】【固定操作区】末页不足三行时保留空位，避免审批按钮在翻页时移动
    let first = page * PERMISSION_PAGE_LINES;
    for (row, line) in title_lines.iter().skip(first).take(PERMISSION_PAGE_LINES).enumerate() {
        ui_text_small(
            frame,
            app,
            card.x + 14.0,
            Rect::new(card.x + 14.0, y + row as f32 * 18.0, inner_w, 18.0),
            line,
            p.text_muted,
            card,
        );
    }
    y += title_lines.len().min(PERMISSION_PAGE_LINES) as f32 * 18.0 + 8.0;

    let opt_count = perm.req.options.len().min(4);
    if let Some(widths) = permission_inline_widths(app, frame, &perm.req.options, inner_w) {
        let mut bx = card.x + 14.0;
        for (idx, (opt, btn_w)) in perm
            .req
            .options
            .iter()
            .take(opt_count)
            .zip(widths)
            .enumerate()
        {
            let btn = Rect::new(bx, y, btn_w, 27.0);
            let hit = AgentHit::PermissionOption(idx);
            let selected = perm.selected_idx == idx;
            let kind_low = opt.kind.to_ascii_lowercase();
            let role = if kind_low.contains("allow") || idx == 0 {
                ButtonRole::Primary
            } else if kind_low.contains("reject") || kind_low.contains("deny") {
                ButtonRole::Destructive
            } else {
                ButtonRole::Normal
            };
            let is_hov = hover == Some(hit);
            draw_action_button(app, frame, btn, &opt.name, role, true, is_hov);
            if selected && !is_hov && role != ButtonRole::Primary {
                frame.rect_clipped(btn, RADIUS_ROW, p.hover, card);
            }
            app.hits.agent.push(btn.intersect(rect), hit);
            bx += btn_w + PERMISSION_BTN_GAP;
        }
    } else {
        for (idx, opt) in perm.req.options.iter().take(4).enumerate() {
            if y + 26.0 > card.bottom() - 4.0 {
                break;
            }
            let btn = Rect::new(card.x + 14.0, y, inner_w, 26.0);
            let hit = AgentHit::PermissionOption(idx);
            let selected = perm.selected_idx == idx;
            let kind_low = opt.kind.to_ascii_lowercase();
            let role = if kind_low.contains("allow") || idx == 0 {
                ButtonRole::Primary
            } else if kind_low.contains("reject") || kind_low.contains("deny") {
                ButtonRole::Destructive
            } else {
                ButtonRole::Normal
            };
            let is_hov = hover == Some(hit);
            draw_action_button(app, frame, btn, &opt.name, role, true, is_hov);
            if selected && !is_hov && role != ButtonRole::Primary {
                frame.rect_clipped(btn, RADIUS_ROW, p.hover, card);
            }
            app.hits.agent.push(btn.intersect(rect), hit);
            y += 30.0;
        }
    }
}

/// 【Winc Agent】【审批导航】在 frame 的 area 内绘制第 page 页和总页数 pages，按 clip 限制 app 的点击范围。
fn draw_permission_pager(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    page: usize,
    pages: usize,
    clip: Rect,
) {
    let p = &*app.palette;
    let font = cpui_render::Font::ui(app.fonts.ui_small);
    let count = format!("{}/{}", page + 1, pages);
    let mid = Rect::new(area.x + 44.0, area.y, area.w - 88.0, area.h);
    let x = mid.x + (mid.w - frame.measure(font, &count)) * 0.5;
    ui_text_small(frame, app, x, mid, &count, p.text_muted, mid.intersect(clip));
    for (label, x, target) in [
        ("上页", area.x, page.checked_sub(1)),
        ("下页", area.right() - 44.0, (page + 1 < pages).then_some(page + 1)),
    ] {
        let btn = Rect::new(x, area.y, 44.0, area.h);
        let hovered = target.is_some_and(|index| app.pointer.hover == Hover::Agent(AgentHit::PermissionPage(index)));
        draw_button(frame, p, btn, clip, hovered, false);
        let left = x + (btn.w - frame.measure(font, label)) * 0.5;
        let color = if target.is_some() { p.text } else { p.text_muted };
        ui_text_small(frame, app, left, btn, label, color, btn.intersect(clip));
        if let Some(index) = target {
            app.hits.agent.push(btn.intersect(clip), AgentHit::PermissionPage(index));
        }
    }
}

fn draw_elicitation_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (col_x, col_w) = ui::column_span(rect, 14.0);
    let card = Rect::new(col_x, rect.y + 4.0, col_w, rect.h - 8.0);
    let fill = ui::elevated_surface(p);
    ui::draw_elevated_card(
        frame,
        card,
        ui::RADIUS_PANEL,
        ui::hairline(p),
        fill,
        p.shadow,
        rect,
    );

    let (
        field_idx,
        total_fields,
        title_txt,
        options_list,
        is_multi,
        placeholder,
        kind_badge,
        selections,
        cursor_idx,
        editing_custom,
    ) = {
        let Some(el) = app.agent.elicitation.as_ref() else {
            return;
        };
        let total = el.req.fields.len().max(1);
        let Some(field) = el.current_field() else {
            return;
        };
        let (opts, multi, ph, badge): (Vec<String>, bool, &'static str, &'static str) =
            match &field.kind {
                ElicitationFieldKind::SingleSelect(list) => (
                    list.iter().take(6).map(|o| o.label.clone()).collect(),
                    false,
                    if list.is_empty() {
                        "请输入回答…"
                    } else {
                        "其他补充说明…"
                    },
                    "单选",
                ),
                ElicitationFieldKind::MultiSelect { options: list, .. } => (
                    list.iter().take(6).map(|o| o.label.clone()).collect(),
                    true,
                    if list.is_empty() {
                        "请输入回答…"
                    } else {
                        "其他补充说明…"
                    },
                    "多选",
                ),
                ElicitationFieldKind::Boolean { .. } => (
                    vec!["是 (True)".into(), "否 (False)".into()],
                    false,
                    "可选补充说明…",
                    "确认",
                ),
                ElicitationFieldKind::Number { .. } => {
                    (Vec::new(), false, "请输入数字…", "数字")
                }
                ElicitationFieldKind::Text { .. } => {
                    (Vec::new(), false, "请输入回答…", "输入")
                }
            };
        let selected = el
            .selections
            .get(el.field_index)
            .cloned()
            .unwrap_or_default();
        let cursor = el.cursors.get(el.field_index).copied().unwrap_or(0);
        (
            el.field_index,
            total,
            field.title.clone(),
            opts,
            multi,
            ph,
            badge,
            selected,
            cursor,
            el.editing_custom,
        )
    };

    let review = app.agent.elicitation.as_ref().is_some_and(|el| el.is_review());
    let mut y = card.y + 11.0;
    let top_row = Rect::new(card.x + 14.0, y, (card.w - 28.0).max(30.0), 20.0);
    let step_badge = if review {
        "操作授权".to_owned()
    } else if total_fields > 1 {
        format!("第 {} / {} 题", field_idx + 1, total_fields)
    } else {
        "代理提问".to_owned()
    };
    let step_w = ui::measure_pill_w(app, frame, &step_badge);
    ui::draw_pill_badge(
        app,
        frame,
        top_row.x,
        top_row.y + 10.0,
        &step_badge,
        ui::soft_surface(p),
        Some(ui::soft_divider(p)),
        p.text_muted,
        card,
    );
    ui::draw_pill_badge(
        app,
        frame,
        top_row.x + step_w + 6.0,
        top_row.y + 10.0,
        kind_badge,
        ui::tinted_surface(fill, p.accent, 0.12),
        None,
        p.accent,
        card,
    );
    if total_fields > 1 {
        let small_font = cpui_render::Font::ui(app.fonts.ui_small);
        let prev_lbl = "上题";
        let next_lbl = "下题";
        let prev_tw = frame.measure(small_font, prev_lbl);
        let next_tw = frame.measure(small_font, next_lbl);
        let prev_w = (prev_tw + 14.0).ceil().max(38.0);
        let next_w = (next_tw + 14.0).ceil().max(38.0);
        let next = Rect::new(top_row.right() - next_w, top_row.y, next_w, 20.0);
        let prev = Rect::new(next.x - 4.0 - prev_w, top_row.y, prev_w, 20.0);
        draw_button(
            frame,
            p,
            prev,
            card,
            hover == Some(AgentHit::ElicitationPrev),
            false,
        );
        ui_text_small(
            frame,
            app,
            prev.x + (prev.w - prev_tw) / 2.0,
            prev,
            prev_lbl,
            p.text_muted,
            prev.intersect(card),
        );
        app.hits
            .agent
            .push(prev.intersect(rect), AgentHit::ElicitationPrev);

        draw_button(
            frame,
            p,
            next,
            card,
            hover == Some(AgentHit::ElicitationNext),
            false,
        );
        ui_text_small(
            frame,
            app,
            next.x + (next.w - next_tw) / 2.0,
            next,
            next_lbl,
            p.text_muted,
            next.intersect(card),
        );
        app.hits
            .agent
            .push(next.intersect(rect), AgentHit::ElicitationNext);
    }
    y += 24.0;

    let inner_w = (card.w - 28.0).max(30.0);
    let footer_y = (card.bottom() - 35.0).max(card.y + 44.0);
    let q_lines = wrap_text_lines(frame, &title_txt, app.fonts.ui, inner_w);
    let available_lines = ((footer_y - y - 9.0 - options_list.len() as f32 * 28.0) / 19.0).floor().max(1.0) as usize;
    let max_lines = if review { available_lines.min(6) } else { 2 };
    for (idx, line) in q_lines.iter().take(max_lines).enumerate() {
        if y + 18.0 > footer_y - 4.0 {
            break;
        }
        let q_row = Rect::new(card.x + 14.0, y, inner_w, 19.0);
        if review && idx + 1 == max_lines && q_lines.len() > max_lines {
            ui_text(frame, app, q_row.x, q_row, "… 悬停选项查看完整操作", p.text_muted, card);
        } else {
            ui_text(frame, app, q_row.x, q_row, line, p.text, card);
        }
        y += 19.0;
    }
    y += 5.0;

    let drawer_key_focused =
        app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && !editing_custom;
    for (idx, opt_label) in options_list.iter().enumerate() {
        if y + 25.0 > footer_y - 4.0 {
            break;
        }
        let row = Rect::new(card.x + 14.0, y, inner_w, 25.0);
        let hit = AgentHit::ElicitationOption(idx);
        let chosen = selections.contains(&idx);
        let row_hov = hover == Some(hit) || (drawer_key_focused && cursor_idx == idx);
        if chosen {
            frame.rect_clipped(row, RADIUS_ROW + 2.0, ui::neutral_selected(p, fill), card);
            if row_hov {
                frame.rect_clipped(row, RADIUS_ROW + 2.0, p.hover, card);
            }
        } else {
            draw_button(frame, p, row, card, row_hov, false);
        }
        let icon_center = (row.x + 12.0, row.y + row.h / 2.0);
        if is_multi {
            icons::checkbox(
                frame,
                icon_center,
                chosen.then_some(true),
                p.accent,
                p.text_dim.alpha(0.65),
                p.text_on_accent,
                card,
            );
        } else {
            // 单选/布尔使用圆形单选指示点，与多选复选框清晰区分
            let outer = Rect::new(icon_center.0 - 5.5, icon_center.1 - 5.5, 11.0, 11.0);
            ui::draw_bordered_card(
                frame,
                outer,
                5.5,
                if chosen {
                    p.accent
                } else {
                    p.text_dim.alpha(0.65)
                },
                fill,
                card,
            );
            if chosen {
                let dot = Rect::new(icon_center.0 - 2.8, icon_center.1 - 2.8, 5.6, 5.6);
                frame.rect_clipped(dot, 2.8, p.accent, card);
            }
        }
        let line = truncate_end(frame, opt_label, app.fonts.ui_small, row.w - 30.0);
        ui_text_small(frame, app, row.x + 24.0, row, &line, p.text, card);
        app.hits.agent.push(row.intersect(rect), hit);
        y += 28.0;
    }

    let submit_w = ui::action_button_w(app, frame, "提交", 56.0);
    let cancel_w = ui::action_button_w(app, frame, "取消", 52.0);
    let input_w = (card.w - 28.0 - submit_w - cancel_w - 14.0).max(60.0);
    let input_box = Rect::new(card.x + 14.0, footer_y, input_w, 26.0);
    let focused_input = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && editing_custom;
    if !review {
        field_box(app, frame, input_box, fill, focused_input, false);
        if let Some(mut el) = app.agent.elicitation.take() {
            if let Some(tf) = el.custom_inputs.get_mut(el.field_index) {
                let caret = draw_bar_field(
                    app,
                    frame,
                    input_box.inset(8.0, 0.0),
                    tf,
                    placeholder,
                    focused_input,
                );
                if focused_input {
                    app.ime.cursor = caret;
                }
            }
            app.agent.elicitation = Some(el);
        }
        app.hits
            .agent
            .push(input_box.intersect(rect), AgentHit::ElicitationCustomInput);
    }

    let submit_r = Rect::new(input_box.right() + 7.0, footer_y, submit_w, 26.0);
    let cancel_r = Rect::new(submit_r.right() + 7.0, footer_y, cancel_w, 26.0);
    draw_action_button(
        app,
        frame,
        submit_r,
        "提交",
        ButtonRole::Primary,
        true,
        hover == Some(AgentHit::ElicitationSubmit),
    );
    app.hits
        .agent
        .push(submit_r.intersect(rect), AgentHit::ElicitationSubmit);
    draw_action_button(
        app,
        frame,
        cancel_r,
        "取消",
        ButtonRole::Normal,
        true,
        hover == Some(AgentHit::ElicitationCancel),
    );
    app.hits
        .agent
        .push(cancel_r.intersect(rect), AgentHit::ElicitationCancel);
}
