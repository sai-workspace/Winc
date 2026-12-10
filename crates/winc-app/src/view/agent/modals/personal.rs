//! 【Winc Agent】【Personal Agent 控制中心渲染】支持在「设置 → AI」框架内嵌呈现以及作为独立弹窗呈现：
//! 1. 顶部三标签分段条：`Bots (N)` / `Needs You (N)` / `Up Next (N)`；
//! 2. `Bots` 页：快速新建输入框（默认 Ask 安全权限）+ Bot 卡片列表（启停、权限切换、记忆一键回滚）；
//! 3. `Needs You` 页：异步审批 / 出站域名 / 巡检建议统一队列（一键批准/采纳、拒绝、忽略）；
//! 4. `Up Next` 页：全机计划触发时刻与唤醒补跑状态清单；
//!
//! 严格遵循零 Emoji、紧凑克制尺寸与无左侧异色尖角描边规范。

use cpui_render::{Color, Frame, Rect};
use winc_agent::kernel::personal::{NeedsYouKind, short_inbox_id};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::personal_panel::{
    PersonalHit, PersonalHubModalState, PersonalHubTab, bot_mode_label_zh, bot_role_label_zh,
};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::theme::{Palette, RADIUS_CARD, RADIUS_ROW};
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text, ui_text_small,
};

/// 绘制 Personal Agent 三标签控制中心（兼容设置框架内嵌与独立弹窗）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 可用内容外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "Personal Bots 与 Needs You (/bots)");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(200.0),
        (card.bottom() - top_y - 12.0).max(160.0),
    );
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::PersonalHub(st) = &mut modal {
        let modal_focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);

        // 1. 顶部三标签分段条 + 右侧刷新按钮
        let tab_bar = Rect::new(body.x, body.y, body.w, 30.0);
        let refresh_w = ui::action_button_w(app, frame, "刷新", 54.0);
        let refresh_r = Rect::new(tab_bar.right() - refresh_w, tab_bar.y + 2.0, refresh_w, 26.0);
        let refresh_hit = AgentHit::Personal(PersonalHit::Refresh);
        draw_action_button(
            app,
            frame,
            refresh_r,
            "刷新",
            ButtonRole::Normal,
            true,
            hover == Some(refresh_hit),
        );
        app.hits.agent.push(refresh_r, refresh_hit);

        let tabs = [
            (PersonalHubTab::Bots, format!("Bots ({})", st.bots.len())),
            (
                PersonalHubTab::Inbox,
                format!("Needs You ({})", st.inbox.len()),
            ),
            (
                PersonalHubTab::Schedule,
                format!("Up Next ({})", st.up_next.len()),
            ),
        ];
        let mut tx = tab_bar.x;
        for (tab, label) in tabs {
            let active = st.active_tab == tab;
            let tw = ui::action_button_w(app, frame, &label, 86.0);
            let tr = Rect::new(tx, tab_bar.y + 2.0, tw, 26.0);
            let hit = AgentHit::Personal(PersonalHit::SelectTab(tab.slot()));
            let role = if active {
                ButtonRole::Primary
            } else {
                ButtonRole::Normal
            };
            draw_action_button(app, frame, tr, &label, role, true, hover == Some(hit));
            app.hits.agent.push(tr, hit);
            tx = tr.right() + 6.0;
        }

        // 2. Bots 页顶部紧凑快速新建行
        let mut list_top = tab_bar.bottom() + 10.0;
        if st.active_tab == PersonalHubTab::Bots {
            let create_row = Rect::new(body.x, list_top, body.w, 30.0);
            let submit_w = ui::action_button_w(app, frame, "新建 Bot", 84.0);
            let submit_r = Rect::new(
                create_row.right() - submit_w,
                create_row.y + 1.0,
                submit_w,
                28.0,
            );
            let field_r = Rect::new(
                create_row.x,
                create_row.y + 1.0,
                (submit_r.x - create_row.x - 8.0).max(80.0),
                28.0,
            );
            let focused = modal_focused && st.create_focused;
            let border = if focused { p.accent } else { ui::soft_divider(p) };
            ui::draw_bordered_card(frame, field_r, RADIUS_ROW, border, p.editor_bg, body);
            let caret = draw_bar_field(
                app,
                frame,
                field_r.inset(8.0, 2.0),
                &mut st.create_id,
                "输入新 Bot ID（默认 Ask 安全模式）…",
                focused,
            );
            if focused {
                app.ime.cursor = caret;
            }
            app.hits
                .agent
                .push(field_r, AgentHit::Personal(PersonalHit::CreateBotField));

            let sub_hit = AgentHit::Personal(PersonalHit::CreateBotSubmit);
            draw_action_button(
                app,
                frame,
                submit_r,
                "新建 Bot",
                ButtonRole::Primary,
                true,
                hover == Some(sub_hit),
            );
            app.hits.agent.push(submit_r, sub_hit);
            list_top = create_row.bottom() + 10.0;
        }

        // 3. 中部可滚动列表视口 + 底部状态反馈栏
        let footer_h = 30.0;
        let viewport = Rect::new(
            body.x,
            list_top,
            (body.w - 10.0).max(160.0),
            (body.bottom() - list_top - footer_h - 6.0).max(80.0),
        );
        let content_h = match st.active_tab {
            PersonalHubTab::Bots => draw_bots_list(app, frame, p, viewport, st, hover),
            PersonalHubTab::Inbox => draw_inbox_list(app, frame, p, viewport, st, hover),
            PersonalHubTab::Schedule => draw_schedule_list(app, frame, p, viewport, st),
        };
        let max_scroll = (content_h - viewport.h).max(0.0);
        st.scroll = st.scroll.clamp(0.0, max_scroll);
        draw_modal_scrollbar(
            app,
            frame,
            viewport,
            st.scroll,
            content_h,
            viewport.h,
            64.0,
            body,
        );

        // 4. 底部状态反馈与返回/关闭操作
        let foot = Rect::new(body.x, body.bottom() - footer_h, body.w, footer_h);
        let close_lbl = if app.is_agent_modal_embedded_in_settings() {
            "返回 AI 设置"
        } else {
            "关闭"
        };
        let close_w = ui::action_button_w(app, frame, close_lbl, 86.0);
        let close_r = Rect::new(foot.right() - close_w, foot.y + 2.0, close_w, 26.0);
        let close_hit = AgentHit::Personal(PersonalHit::Close);
        draw_action_button(
            app,
            frame,
            close_r,
            close_lbl,
            ButtonRole::Normal,
            true,
            hover == Some(close_hit),
        );
        app.hits.agent.push(close_r, close_hit);

        if let Some((msg, is_err)) = &st.status_note {
            let fg = if *is_err { p.warning } else { p.git_added };
            let msg_w = (close_r.x - foot.x - 10.0).max(40.0);
            let shown = truncate_end(frame, msg, app.fonts.ui_small, msg_w);
            ui_text_small(frame, app, foot.x, foot, &shown, fg, foot);
        }
    }

    app.agent.modal = Some(modal);
}

fn draw_bots_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    viewport: Rect,
    st: &PersonalHubModalState,
    hover: Option<AgentHit>,
) -> f32 {
    if st.bots.is_empty() {
        draw_empty_card(
            app,
            frame,
            p,
            viewport,
            "尚未配置任何 Personal Bot",
            "在上方输入 ID 创建，或在终端执行 `sai bot import <目录> --id <id>` 安全迁移 OpenClaw/Hermes。",
        );
        return 76.0;
    }

    let row_h = 74.0;
    let gap = 8.0;
    let mut y = viewport.y - st.scroll;
    for (idx, bot) in st.bots.iter().enumerate() {
        let card = Rect::new(viewport.x, y, viewport.w, row_h);
        if card.bottom() >= viewport.y && card.y <= viewport.bottom() {
            ui::draw_bordered_card(
                frame,
                card,
                RADIUS_CARD,
                ui::soft_divider(p),
                p.group_bg,
                viewport,
            );
            let inner = card.inset(12.0, 10.0);
            let title_r = Rect::new(inner.x, inner.y, inner.w, 20.0);
            let rt_info = st.runtime_by_bot.get(&bot.config.id);
            let online_txt = match rt_info {
                Some(r) if r.online => format!("在线 · Workers:{}", r.active_workers),
                _ if st.daemon_online => "离线".to_owned(),
                _ => if bot.config.enabled { "启用" } else { "停用" }.to_owned(),
            };
            let head_str = format!(
                "{} ({}) · {} · {} · 权限: {}",
                bot.config.name,
                bot.config.id,
                online_txt,
                bot_role_label_zh(bot.config.role_mode),
                bot_mode_label_zh(bot.config.permission_mode)
            );
            let shown = truncate_end(frame, &head_str, app.fonts.ui, inner.w);
            ui_text(frame, app, title_r.x, title_r, &shown, p.text, viewport);

            let meta_r = Rect::new(inner.x, title_r.bottom() + 2.0, inner.w, 16.0);
            let meta = format!(
                "自启: {} · IM自连: {} · Look around: {} ({}h) · 自动化: {} 项",
                if bot.config.auto_start { "开" } else { "关" },
                if bot.config.auto_connect_im { "开" } else { "关" },
                if bot.config.look_around.enabled { "开" } else { "关" },
                bot.config.look_around.interval_hours,
                bot.config.automations.len()
            );
            let shown_m = truncate_end(frame, &meta, app.fonts.ui_small, inner.w);
            ui_text_small(frame, app, meta_r.x, meta_r, &shown_m, p.text_muted, viewport);

            // 右下角紧凑操作按钮组（含主操作「开始对话」、守护进程「上线/下线」与角色切换）
            let btn_y = card.bottom() - 28.0;
            let mut rx = inner.right();
            let chat_lbl = "开始对话";
            let chat_w = ui::action_button_w(app, frame, chat_lbl, 68.0);
            let chat_r = Rect::new(rx - chat_w, btn_y, chat_w, 22.0);
            let chat_hit = AgentHit::Personal(PersonalHit::ChatWithBot(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    chat_r,
                    chat_lbl,
                    ButtonRole::Primary,
                    true,
                    hover == Some(chat_hit),
                );
                app.hits.agent.push(chat_r, chat_hit);
            }
            rx = chat_r.x - 6.0;

            let is_online = rt_info.is_some_and(|r| r.online);
            let on_lbl = if is_online { "下线" } else { "上线" };
            let on_w = ui::action_button_w(app, frame, on_lbl, 48.0);
            let on_r = Rect::new(rx - on_w, btn_y, on_w, 22.0);
            let on_hit = AgentHit::Personal(PersonalHit::ToggleBotOnline(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    on_r,
                    on_lbl,
                    ButtonRole::Normal,
                    true,
                    hover == Some(on_hit),
                );
                app.hits.agent.push(on_r, on_hit);
            }
            rx = on_r.x - 6.0;

            let role_lbl = bot_role_label_zh(bot.config.role_mode);
            let role_w = ui::action_button_w(app, frame, role_lbl, 56.0);
            let role_r = Rect::new(rx - role_w, btn_y, role_w, 22.0);
            let role_hit = AgentHit::Personal(PersonalHit::ToggleBotRoleMode(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    role_r,
                    role_lbl,
                    ButtonRole::Normal,
                    true,
                    hover == Some(role_hit),
                );
                app.hits.agent.push(role_r, role_hit);
            }
            rx = role_r.x - 6.0;

            let undo_lbl = "回滚记忆";
            let undo_w = ui::action_button_w(app, frame, undo_lbl, 68.0);
            let undo_r = Rect::new(rx - undo_w, btn_y, undo_w, 22.0);
            let undo_hit = AgentHit::Personal(PersonalHit::UndoBotMemory(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    undo_r,
                    undo_lbl,
                    ButtonRole::Normal,
                    true,
                    hover == Some(undo_hit),
                );
                app.hits.agent.push(undo_r, undo_hit);
            }
            rx = undo_r.x - 6.0;

            let mode_lbl = "切权限";
            let mode_w = ui::action_button_w(app, frame, mode_lbl, 58.0);
            let mode_r = Rect::new(rx - mode_w, btn_y, mode_w, 22.0);
            let mode_hit = AgentHit::Personal(PersonalHit::CycleBotMode(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    mode_r,
                    mode_lbl,
                    ButtonRole::Normal,
                    true,
                    hover == Some(mode_hit),
                );
                app.hits.agent.push(mode_r, mode_hit);
            }
            rx = mode_r.x - 6.0;

            let toggle_lbl = if bot.config.enabled { "停用" } else { "启用" };
            let tog_w = ui::action_button_w(app, frame, toggle_lbl, 48.0);
            let tog_r = Rect::new(rx - tog_w, btn_y, tog_w, 22.0);
            let tog_hit = AgentHit::Personal(PersonalHit::ToggleBotEnabled(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    tog_r,
                    toggle_lbl,
                    if bot.config.enabled {
                        ButtonRole::Normal
                    } else {
                        ButtonRole::Primary
                    },
                    true,
                    hover == Some(tog_hit),
                );
                app.hits.agent.push(tog_r, tog_hit);
            }
        }
        y += row_h + gap;
    }
    (st.bots.len() as f32) * (row_h + gap)
}

fn draw_inbox_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    viewport: Rect,
    st: &PersonalHubModalState,
    hover: Option<AgentHit>,
) -> f32 {
    if st.inbox.is_empty() {
        draw_empty_card(
            app,
            frame,
            p,
            viewport,
            "Needs You 收件箱已清空",
            "后台审批请求、未授权出站域名与只读巡检建议会汇总至此，供一键裁决。",
        );
        return 76.0;
    }

    let row_h = 78.0;
    let gap = 8.0;
    let mut y = viewport.y - st.scroll;
    for (idx, item) in st.inbox.iter().enumerate() {
        let card = Rect::new(viewport.x, y, viewport.w, row_h);
        if card.bottom() >= viewport.y && card.y <= viewport.bottom() {
            ui::draw_bordered_card(
                frame,
                card,
                RADIUS_CARD,
                ui::soft_divider(p),
                p.group_bg,
                viewport,
            );
            let inner = card.inset(12.0, 10.0);
            let kind_tag = match &item.payload {
                NeedsYouKind::Approval { .. } => "审批",
                NeedsYouKind::EgressApproval { .. } => "出站域名",
                NeedsYouKind::Question { .. } => "提问",
                NeedsYouKind::Suggestion { .. } => "巡检建议",
                NeedsYouKind::GoalBlocked { .. } => "目标阻塞",
            };
            let head = format!(
                "[{} #{}] {} · {}",
                kind_tag,
                short_inbox_id(&item.id),
                item.bot_name,
                item.title
            );
            let title_r = Rect::new(inner.x, inner.y, inner.w, 20.0);
            let shown = truncate_end(frame, &head, app.fonts.ui, inner.w);
            ui_text(frame, app, title_r.x, title_r, &shown, p.text, viewport);

            let detail_r = Rect::new(inner.x, title_r.bottom() + 2.0, inner.w, 16.0);
            let shown_d = truncate_end(frame, &item.detail, app.fonts.ui_small, inner.w);
            ui_text_small(
                frame,
                app,
                detail_r.x,
                detail_r,
                &shown_d,
                p.text_muted,
                viewport,
            );

            let btn_y = card.bottom() - 28.0;
            let mut rx = inner.right();
            let dis_w = ui::action_button_w(app, frame, "忽略", 48.0);
            let dis_r = Rect::new(rx - dis_w, btn_y, dis_w, 22.0);
            let dis_hit = AgentHit::Personal(PersonalHit::DismissInbox(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    dis_r,
                    "忽略",
                    ButtonRole::Normal,
                    true,
                    hover == Some(dis_hit),
                );
                app.hits.agent.push(dis_r, dis_hit);
            }
            rx = dis_r.x - 6.0;

            let deny_w = ui::action_button_w(app, frame, "拒绝", 48.0);
            let deny_r = Rect::new(rx - deny_w, btn_y, deny_w, 22.0);
            let deny_hit = AgentHit::Personal(PersonalHit::DenyInbox(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    deny_r,
                    "拒绝",
                    ButtonRole::Destructive,
                    true,
                    hover == Some(deny_hit),
                );
                app.hits.agent.push(deny_r, deny_hit);
            }
            rx = deny_r.x - 6.0;

            let ok_lbl = if matches!(item.payload, NeedsYouKind::Suggestion { .. }) {
                "采纳"
            } else {
                "批准"
            };
            let ok_w = ui::action_button_w(app, frame, ok_lbl, 52.0);
            let ok_r = Rect::new(rx - ok_w, btn_y, ok_w, 22.0);
            let ok_hit = AgentHit::Personal(PersonalHit::ApproveInbox(idx));
            if card.y >= viewport.y - 4.0 && card.bottom() <= viewport.bottom() + 4.0 {
                draw_action_button(
                    app,
                    frame,
                    ok_r,
                    ok_lbl,
                    ButtonRole::Primary,
                    true,
                    hover == Some(ok_hit),
                );
                app.hits.agent.push(ok_r, ok_hit);
            }
        }
        y += row_h + gap;
    }
    (st.inbox.len() as f32) * (row_h + gap)
}

fn draw_schedule_list(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    viewport: Rect,
    st: &PersonalHubModalState,
) -> f32 {
    if st.up_next.is_empty() {
        draw_empty_card(
            app,
            frame,
            p,
            viewport,
            "暂无即将执行的 Up Next 任务",
            "启用 Bot 的 Look around 只读巡检、夜间 Memory upkeep 或自定义定时任务后会展示在此处。",
        );
        return 76.0;
    }

    let row_h = 54.0;
    let gap = 8.0;
    let mut y = viewport.y - st.scroll;
    for item in &st.up_next {
        let card = Rect::new(viewport.x, y, viewport.w, row_h);
        if card.bottom() >= viewport.y && card.y <= viewport.bottom() {
            ui::draw_bordered_card(
                frame,
                card,
                RADIUS_CARD,
                ui::soft_divider(p),
                p.group_bg,
                viewport,
            );
            let inner = card.inset(12.0, 8.0);
            let title_r = Rect::new(inner.x, inner.y, inner.w, 18.0);
            let due_tag = if item.catch_up_due { " [待补跑]" } else { "" };
            let head = format!("[{}] {}{}", item.bot_name, item.title, due_tag);
            let shown = truncate_end(frame, &head, app.fonts.ui, inner.w);
            let fg: Color = if item.catch_up_due { p.warning } else { p.text };
            ui_text(frame, app, title_r.x, title_r, &shown, fg, viewport);

            let sub_r = Rect::new(inner.x, title_r.bottom() + 2.0, inner.w, 16.0);
            let sub = format!(
                "类型: {:?} · 下次触发: {}",
                item.kind,
                item.next_fire_at.format("%Y-%m-%d %H:%M UTC")
            );
            let shown_s = truncate_end(frame, &sub, app.fonts.ui_small, inner.w);
            ui_text_small(frame, app, sub_r.x, sub_r, &shown_s, p.text_muted, viewport);
        }
        y += row_h + gap;
    }
    (st.up_next.len() as f32) * (row_h + gap)
}

fn draw_empty_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    viewport: Rect,
    title: &str,
    desc: &str,
) {
    let card = Rect::new(viewport.x, viewport.y, viewport.w, 72.0);
    frame.rect_clipped(card, RADIUS_CARD, p.group_bg, viewport);
    let inner = card.inset(14.0, 12.0);
    let t_r = Rect::new(inner.x, inner.y, inner.w, 20.0);
    ui_text(frame, app, t_r.x, t_r, title, p.text, viewport);
    let d_r = Rect::new(inner.x, t_r.bottom() + 4.0, inner.w, 18.0);
    let shown = truncate_end(frame, desc, app.fonts.ui_small, inner.w);
    ui_text_small(frame, app, d_r.x, d_r, &shown, p.text_muted, viewport);
}
