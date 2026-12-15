//! 【Winc Agent】【粘性交互抽屉】位于居中时间线与悬浮输入台之间，宽度与输入台严格对齐：
//! 1. 权限审批抽屉：14px 浮起卡片 + 细描边 + 警示标识与清晰语义动作按钮；
//! 2. `ask_user` 表单交由问答卡处理选项、自填和多题核对。

use cpui_render::{Frame, Rect};

use super::markdown::wrap_text_lines;
use super::ui;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::RADIUS_ROW;
use crate::view::{
    ButtonRole, draw_action_button, draw_button,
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
    let (_, col_w) = ui::column_span(app, Rect::new(0.0, 0.0, panel_w, 100.0), 14.0);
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
    super::question_card::measure(app, frame, col_w)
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
        super::question_card::draw(app, frame, rect);
    }
}

fn draw_permission_drawer(app: &mut App, frame: &mut Frame<'_>, rect: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (col_x, col_w) = ui::column_span(app, rect, 14.0);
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
