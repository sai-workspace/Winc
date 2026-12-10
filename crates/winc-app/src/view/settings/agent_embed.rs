//! 【Winc Agent】【设置框架内嵌子页绘制】在设置卡片右侧区域无缝承载「设置 → AI」子页面：
//! - 顶部标题栏：带返回按钮与可点击面包屑 `设置 › AI › <子页名称>`；
//! - 正文区域：直接复用现有 Agent 配置视图（隐藏重复弹窗头与外浮卡），并为系统提示词审查
//!   提供内嵌的等待/空态引导卡片。

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use crate::app::agent::{AgentHit, SettingsAgentSubpage};
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::layout::{SettingsLayout, SettingsPage, SettingsPart};
use crate::theme::{RADIUS_CARD, RADIUS_ROW, SETTINGS_PAD};
use crate::view::agent::ui as agent_ui;
use crate::view::{
    ButtonRole, center, draw_action_button, draw_button, truncate_end, ui_text, ui_text_small,
};

/// 绘制设置内嵌 Agent 子页的顶部标题栏：`[←] 设置 › AI › <子页名称>` 与右上角关闭按钮。
///
/// 参数:
/// - `app`: 应用状态（记录返回按钮与 `AI` 面包屑的可点击矩形）
/// - `frame`: 当前渲染帧
/// - `layout`: 设置卡片布局几何
/// - `subpage`: 当前激活的内嵌子页类型
pub(super) fn draw_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    subpage: SettingsAgentSubpage,
) {
    app.hits.agent.settings_back_rects.clear();
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let header = layout.header;
    let cy = header.y + header.h / 2.0;
    let back_hovered = app.settings.hover == Some(SettingsPart::AgentBack);

    // 1. 左侧返回按钮（与关闭按钮同尺寸，圆角悬停反馈）
    let back_r = Rect::new(header.x + SETTINGS_PAD - 4.0, (cy - 13.0).round(), 26.0, 26.0);
    draw_button(frame, p, back_r, header, back_hovered, false);
    icons::chevron(
        frame,
        center(back_r),
        7.5,
        Direction::Left,
        if back_hovered { p.text } else { p.text_muted },
        back_r,
    );
    app.hits.agent.settings_back_rects.push(back_r);

    // 2. 面包屑前缀「设置 ›」
    let x = ui_text(
        frame,
        app,
        back_r.right() + 6.0,
        header,
        t!("settings-title"),
        p.text_muted,
        header,
    );
    icons::chevron(frame, (x + 10.0, cy), 6.5, Direction::Right, p.text_dim, header);

    // 3. 可点击上级页「AI」（悬停呈柔和底色，点击返回 AI 设置主列表）
    let ai_title = SettingsPage::Ai.title();
    let ai_w = frame.measure(Font::ui(app.fonts.ui), ai_title);
    let ai_pill = Rect::new(x + 16.0, (cy - 12.0).round(), ai_w + 10.0, 24.0);
    if back_hovered {
        frame.rect_clipped(ai_pill, RADIUS_ROW, p.hover, header);
    }
    let ai_fg = if back_hovered { p.text } else { p.text_muted };
    let ai_end = ui_text(frame, app, ai_pill.x + 5.0, header, ai_title, ai_fg, header);
    app.hits.agent.settings_back_rects.push(ai_pill);

    // 4. 当前子页标题（超长时在关闭按钮左侧优雅截断）
    icons::chevron(
        frame,
        (ai_end + 11.0, cy),
        6.5,
        Direction::Right,
        p.text_dim,
        header,
    );
    let title_x = ai_end + 21.0;
    let max_title_w = (layout.close.x - 12.0 - title_x).max(40.0);
    let shown_title = truncate_end(frame, subpage.title(), app.fonts.ui, max_title_w);
    ui_text(frame, app, title_x, header, &shown_title, p.text, header);

    // 5. 右上角设置关闭按钮
    let close = layout.close;
    let close_hovered = app.settings.hover == Some(SettingsPart::Close);
    draw_button(frame, p, close, layout.card, close_hovered, false);
    icons::close(frame, center(close), 7.0, p.text_muted, close);
}

/// 在设置卡片正文区 `body` 内绘制当前激活的 Agent 子页内容。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `body`: 设置卡片标题下方的正文矩形
/// - `subpage`: 当前激活的内嵌子页类型
///
/// 返回:
/// - 设置正文额外光标矩形（内嵌 Agent 输入框已直接写入 `app.ime.cursor`，故返回 `None`）
pub(super) fn draw_body(
    app: &mut App,
    frame: &mut Frame<'_>,
    body: Rect,
    subpage: SettingsAgentSubpage,
) -> Option<Rect> {
    // 1. 重置本帧内嵌区域命中与滚动条状态，保证拖动设置卡片时坐标实时同步
    app.hits.agent.regions.clear();
    app.hits.agent.modal_scrollbar_track = Rect::default();
    app.hits.agent.modal_scrollbar_thumb = Rect::default();
    app.hits.agent.modal_scroll_content = 0.0;
    app.hits.agent.modal_scroll_viewport = 0.0;
    app.hits.agent.modal_scroll_row_h = 0.0;
    app.hits.agent.modal_card = Some(body);

    // 2. 若对应 AgentModal 数据已就绪，直接复用现有子页内容绘制器
    if app.agent.modal.is_some() {
        crate::view::agent::modals::draw_embedded_modal(app, frame, body);
        return None;
    }

    // 3. 系统提示词审查在会话未就绪时展示设置风格内嵌引导/等待卡片
    if subpage == SettingsAgentSubpage::SystemPrompt {
        draw_inspector_placeholder(app, frame, body);
    }
    None
}

/// 绘制「设置 → AI › 系统提示词审查」在无活跃会话或等待建连时的内嵌状态卡片。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `body`: 设置正文区域
fn draw_inspector_placeholder(app: &mut App, frame: &mut Frame<'_>, body: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let waiting = app.agent.pending_system_prompt_inspect || app.agent.connecting;

    let card_w = (body.w - SETTINGS_PAD * 2.0).max(200.0);
    let card_h = 152.0;
    let card = Rect::new(body.x + SETTINGS_PAD, body.y + 8.0, card_w, card_h);
    frame.rect_clipped(card, RADIUS_CARD, p.group_bg, body);

    let inner = card.inset(18.0, 16.0);
    let title = if waiting {
        "正在等待 Agent 会话就绪"
    } else {
        "当前尚无活跃的 Agent 会话"
    };
    let title_r = Rect::new(inner.x, inner.y, inner.w, 22.0);
    icons::sparkle(frame, (inner.x + 7.0, title_r.y + 11.0), p.accent, body);
    ui_text(frame, app, inner.x + 22.0, title_r, title, p.text, body);

    let desc1 = if waiting {
        "内置内核初始化完成后，将自动载入当前会话的系统提示词与工具暴露 Schema。"
    } else {
        "系统提示词审查用于只读查看运行中会话的完整前缀与暴露工具定义。"
    };
    let desc2 = if waiting {
        "可先停留在此页等待，或返回上级继续调整其他 AI 配置。"
    } else {
        "可点击下方按钮直接启动会话并加载，无需离开设置界面。"
    };
    let d1_r = Rect::new(inner.x, title_r.bottom() + 8.0, inner.w, 18.0);
    let shown_d1 = truncate_end(frame, desc1, app.fonts.ui_small, d1_r.w);
    ui_text_small(frame, app, d1_r.x, d1_r, &shown_d1, p.text_muted, body);

    let d2_r = Rect::new(inner.x, d1_r.bottom() + 4.0, inner.w, 18.0);
    let shown_d2 = truncate_end(frame, desc2, app.fonts.ui_small, d2_r.w);
    ui_text_small(frame, app, d2_r.x, d2_r, &shown_d2, p.text_dim, body);

    let btn_y = inner.bottom() - 28.0;
    let mut bx = inner.x;
    if !waiting {
        let start_lbl = "启动会话并加载";
        let start_w = agent_ui::action_button_w(app, frame, start_lbl, 112.0);
        let start_r = Rect::new(bx, btn_y, start_w, 28.0);
        let start_hit = AgentHit::SettingsSubpageStartSession;
        draw_action_button(
            app,
            frame,
            start_r,
            start_lbl,
            ButtonRole::Primary,
            true,
            hover == Some(start_hit),
        );
        app.hits.agent.push(start_r, start_hit);
        bx = start_r.right() + 10.0;
    }

    let back_lbl = "返回 AI 设置";
    let back_w = agent_ui::action_button_w(app, frame, back_lbl, 96.0);
    let back_r = Rect::new(bx, btn_y, back_w, 28.0);
    let back_hit = AgentHit::ModalClose;
    draw_action_button(
        app,
        frame,
        back_r,
        back_lbl,
        ButtonRole::Normal,
        true,
        hover == Some(back_hit),
    );
    app.hits.agent.push(back_r, back_hit);
}
