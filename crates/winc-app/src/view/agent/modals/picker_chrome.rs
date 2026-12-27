//! 【Winc Agent】【选择器工具栏】会话菜单、工作区入口与模型底栏。

use crate::app::App;
use crate::app::agent::AgentHit;
use crate::app::agent::model_context::ModelContextLimitView;
use crate::app::agent::model_picker::ModelPickerState;
use crate::icons;
use crate::view::agent::{icons as agent_icons, ui};
use crate::view::{center, draw_button, truncate_end, ui_text_small};
use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

/// 【Winc Agent】【会话菜单】根据 app 当前后端在 frame 的 head 内排列标题 title 和工具，hover 指示悬停目标，无返回值。
pub(super) fn draw_session_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    head: Rect,
    title: &str,
    hover: Option<AgentHit>,
) {
    let p = app.palette.clone();
    let font = Font::ui(app.fonts.ui_small);
    let tree = app.active_agent_is_builtin();
    let usage_label = t!("agent-session-usage");
    let tree_label = t!("agent-session-tree");
    // 1. 【Winc Agent】【布局】为标题保留空间，窄窗口下两个按钮同时切换为图标
    let usage_w = frame.measure(font, usage_label).ceil() + 30.0;
    let tree_w = if tree {
        frame.measure(font, tree_label).ceil() + 30.0
    } else {
        0.0
    };
    let title_w = frame.measure(font, title).ceil();
    let compact = head.w < title_w + usage_w + tree_w + 10.0;
    let mut right = head.right();
    // 2. 【Winc Agent】【会话工具】统计面向本机历史，会话树只作用于当前内置会话
    for (hit, label, width) in [
        (AgentHit::PickerUsage, usage_label, usage_w),
        (AgentHit::PickerSessionTree, tree_label, tree_w),
    ] {
        if width == 0.0 {
            continue;
        }
        let w = if compact { 26.0 } else { width };
        let button = Rect::new(right - w, head.y, w, head.h);
        let hot = hover == Some(hit);
        let ink = if hot { p.text } else { p.text_muted };
        draw_button(frame, &p, button, head, hot, false);
        let pos = (button.x + 13.0, center(button).1);
        if hit == AgentHit::PickerUsage {
            agent_icons::usage_chart(frame, pos, ink, button);
        } else {
            agent_icons::branch_tree(frame, pos, ink, button);
        }
        if !compact {
            ui_text_small(frame, app, button.x + 24.0, button, label, ink, button);
        }
        app.hits.agent.push(button, hit);
        right = button.x - 3.0;
    }
    // 3. 【Winc Agent】【切换对话】标题和回车提示只能使用按钮左侧的剩余空间
    let area = Rect::new(head.x, head.y, (right - head.x - 4.0).max(0.0), head.h);
    let shown = truncate_end(frame, title, app.fonts.ui_small, area.w);
    ui_text_small(frame, app, area.x, area, &shown, p.text_muted, area);
    let key_right = area.x + title_w + 6.0 + frame.measure(font, "Enter") + 10.0;
    if key_right <= area.right() {
        ui::draw_keycap_pill(app, frame, key_right, center(area).1, "Enter", area);
    }
}

/// 【Winc Agent】【工作区选择】按候选总数 `total_count` 和可见数 `visible_rows` 在 card 顶部绘制标题与按钮，返回列表起点。
pub(super) fn draw_workspace_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    total_count: usize,
    visible_rows: usize,
    hover: Option<AgentHit>,
) -> f32 {
    let p = app.palette.clone();
    let head = Rect::new(card.x + 12.0, card.y + 5.0, card.w - 24.0, 22.0);
    let label = "加入工作区";
    let width =
        (frame.measure(Font::ui(app.fonts.ui_small), label) + 25.0).min((head.w * 0.54).max(64.0));
    let button = Rect::new(head.right() - width, head.y, width, head.h);
    let hot = hover == Some(AgentHit::PickerAddWorkspace);
    let (bg, border) = match (hot, p.dark) {
        (true, true) => (0.24, 0.56),
        (true, false) => (0.16, 0.44),
        (false, true) => (0.14, 0.34),
        (false, false) => (0.08, 0.24),
    };
    ui::draw_bordered_card(
        frame,
        button,
        6.0,
        ui::tinted_surface(p.popup_bg, p.accent, border),
        ui::tinted_surface(p.popup_bg, p.accent, bg),
        card,
    );
    icons::plus(
        frame,
        (button.x + 10.5, button.y + 11.0),
        7.5,
        p.accent,
        button,
    );
    let label = truncate_end(frame, label, app.fonts.ui_small, width - 22.0);
    ui_text_small(
        frame,
        app,
        button.x + 18.0,
        button,
        &label,
        p.accent,
        button,
    );
    app.hits.agent.push(button, AgentHit::PickerAddWorkspace);
    let title = if total_count > visible_rows {
        format!("工作区 · {total_count} 项")
    } else {
        "工作区 · 新建对话".into()
    };
    let shown = truncate_end(
        frame,
        &title,
        app.fonts.ui_small,
        (button.x - head.x - 8.0).max(24.0),
    );
    ui_text_small(frame, app, head.x, head, &shown, p.text_dim, card);
    card.y + 32.0
}

/// 【Winc Agent】【模型底栏】在 foot 内排列思考档位 choices、容量 context 与目录开关，hover 对应当前指针。
pub(super) fn model_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    foot: Rect,
    picker: &ModelPickerState,
    choices: &[(String, String, bool)],
    context: Option<&ModelContextLimitView>,
    hover: Option<AgentHit>,
) {
    let p = app.palette.clone();
    let cy = foot.y + foot.h * 0.5;
    frame.rect_clipped(
        Rect::new(foot.x + 1.0, foot.y, foot.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(&p),
        foot,
    );
    let mut right = foot.right() - 10.0;
    // 1. 右侧操作按可用空间缩短标签，收起时始终展示生效容量
    let narrow = foot.w < 310.0;
    if let Some(context) = context {
        let label =
            winc_agent::kernel::context_budget::format_context_tokens(context.effective_tokens);
        let hit = AgentHit::PickerContextToggle;
        let w = frame.measure(Font::ui(app.fonts.ui_small), &label).ceil()
            + if narrow { 8.0 } else { 16.0 };
        let r = Rect::new(right - w, cy - 11.0, w, 22.0);
        let fill = if hover == Some(hit) || picker.context.open {
            ui::neutral_selected(&p, p.popup_bg)
        } else {
            p.popup_bg
        };
        ui::draw_bordered_card(frame, r, 6.0, ui::hairline(&p), fill, foot);
        ui_text_small(
            frame,
            app,
            r.x + if narrow { 4.0 } else { 8.0 },
            r,
            &label,
            p.text_muted,
            r,
        );
        app.hits.agent.push(r, hit);
        right = r.x - 6.0;
    }
    // 2. 滑块中心与各档点击区中心重合，颜色随主题反转
    if choices.len() < 2 {
        return;
    }
    let active = choices.iter().position(|item| item.2).unwrap_or(0);
    let label = match choices[active].0.to_ascii_lowercase().as_str() {
        "off" | "none" => "关闭",
        "low" => "低",
        "medium" => "中",
        "high" => "高",
        "xhigh" => "极高",
        "max" => "最高",
        _ => &choices[active].1,
    };
    let label = truncate_end(
        frame,
        label,
        app.fonts.ui_small,
        if narrow { 28.0 } else { 62.0 },
    );
    let x = foot.x + 11.0;
    let start = x + frame.measure(Font::ui(app.fonts.ui_small), &label).ceil() + 9.0;
    ui_text_small(frame, app, x, foot, &label, p.text, foot);
    let track = Rect::new(
        start,
        cy - 7.0,
        (right - start - 6.0).clamp(10.0, 208.0),
        14.0,
    );
    let seg = track.w / choices.len() as f32;
    let knob = track.x + seg * (active as f32 + 0.5);
    frame.rect_clipped(
        track,
        7.0,
        ui::tinted_surface(p.popup_bg, p.text, 0.18),
        foot,
    );
    frame.rect_clipped(
        Rect::new(
            track.x,
            track.y,
            (knob - track.x + 7.0).min(track.w),
            track.h,
        ),
        7.0,
        p.text,
        track,
    );
    for i in 0..choices.len() {
        let hit = AgentHit::PickerEffortOption(i);
        let r = Rect::new(track.x + seg * i as f32, cy - 13.0, seg, 26.0);
        app.hits.agent.push(r, hit);
        if i != active {
            let color = if i < active { p.popup_bg } else { p.text };
            let radius = if hover == Some(hit) { 2.5 } else { 1.6 };
            frame.rect_clipped(
                Rect::new(
                    r.x + seg / 2.0 - radius,
                    cy - radius,
                    radius * 2.0,
                    radius * 2.0,
                ),
                radius,
                color.alpha(0.6),
                track,
            );
        }
    }
    let radius = 10.0f32.min(seg * 0.5);
    ui::draw_bordered_card(
        frame,
        Rect::new(knob - radius, cy - radius, 2.0 * radius, 2.0 * radius),
        radius,
        p.text_muted,
        p.popup_bg,
        foot,
    );
}
