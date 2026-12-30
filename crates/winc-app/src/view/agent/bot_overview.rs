//! 【Winc Agent】【Bot 事项】绘制当前 Bot 的身份、运行状态和分页事项，不访问文件或网络。

use super::ui;
use crate::app::agent::bot_overview::BotSection;
use crate::app::agent::{
    AgentHit, bot_overview::BotOverview, workspace_mode::WorkspaceAction as Action,
};
use crate::app::{App, Hover};
use crate::icons;
use crate::view::{center, truncate_end, ui_text, ui_text_small};
use cpui_render::{Font, Frame, Rect};
use winc_agent::kernel::personal::items::Status;
use winc_theme::RADIUS_ROW;

/// 【Winc Agent】【Bot 头像】按 bot 标识 id 选择主题颜色，在 frame 的 r 中显示 name 首字，无返回值。
pub(super) fn avatar(app: &App, frame: &mut Frame<'_>, r: Rect, id: &str, name: &str) {
    let p = &*app.palette;
    let colors = [p.accent, p.git_added, p.warning, p.text_muted];
    let ink = colors[id
        .bytes()
        .fold(0usize, |n, b| n.wrapping_add(usize::from(b)))
        % colors.len()];
    frame.rect_clipped(
        r,
        RADIUS_ROW,
        ui::tinted_surface(p.editor_bg, ink, if p.dark { 0.26 } else { 0.13 }),
        r,
    );
    let letter = name
        .trim()
        .chars()
        .next()
        .unwrap_or('B')
        .to_uppercase()
        .to_string();
    let w = frame.measure(Font::ui(app.fonts.ui), &letter);
    ui_text(
        frame,
        app,
        (r.x + (r.w - w) / 2.0).round(),
        r,
        &letter,
        ink,
        r,
    );
}

/// 【Winc Agent】【Bot 按钮】在 frame 的 r 绘制 action 的图标并登记到 app，无返回值。
fn button(app: &mut App, frame: &mut Frame<'_>, r: Rect, action: Action) {
    let p = &*app.palette;
    let hit = AgentHit::Workspace(action);
    if app.pointer.hover == Hover::Agent(hit) {
        frame.rect_clipped(r, RADIUS_ROW, p.hover, r);
    }
    let ink = p.text_muted;
    match action {
        Action::Refresh => icons::refresh(frame, center(r), ink, r),
        Action::BotSettings(None) => icons::gear(frame, center(r), ink, r),
        Action::Page(next) => icons::chevron(
            frame,
            center(r),
            6.0,
            if next {
                icons::Direction::Right
            } else {
                icons::Direction::Left
            },
            ink,
            r,
        ),
        _ => icons::close(frame, center(r), 7.0, ink, r),
    }
    app.hits.agent.push(r, hit);
}

/// 【Winc Agent】【Bot 侧栏】在 frame 的 area 内展示 app 当前 Bot，single 标记窄屏独占，返回值为空。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, area: Rect, single: bool) {
    let Some((id, name)) = app.agent.active_bot.clone() else {
        return;
    };
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let left = area.x + 12.0;
    frame.within(area, |frame| {
        let head = Rect::new(left, area.y, area.w - 24.0, 36.0);
        let start = if single {
            left.max(app.layout.sidebar_button.right() + 6.0)
        } else {
            left
        };
        let limit = if app.layout.controls.w > 0.0 && app.layout.controls.x > start {
            (app.layout.controls.x - 4.0).min(head.right())
        } else {
            head.right()
        };
        let tab_y = if limit - start < 172.0 {
            head.bottom()
        } else {
            head.y
        };
        let mut x = if tab_y > head.y { left } else { start };
        for (section, label, w) in [
            (BotSection::Items, "概览", 48.0),
            (BotSection::Inbox, "待处理", 60.0),
            (BotSection::Schedule, "自动化", 60.0),
        ] {
            let tab = Rect::new(x, tab_y + 5.0, w, 26.0);
            let hit = AgentHit::Workspace(Action::Section(section));
            let selected = app.agent.workspace_ui.overview.section == section;
            if selected || app.pointer.hover == Hover::Agent(hit) {
                frame.rect_clipped(tab, RADIUS_ROW, ui::neutral_selected(p, p.editor_bg), area);
            }
            ui_text_small(
                frame,
                app,
                x + 10.0,
                tab,
                label,
                if selected { p.text } else { p.text_muted },
                tab,
            );
            app.hits.agent.push(tab, hit);
            x += w + 2.0;
        }
        frame.rect(Rect::new(area.x, tab_y + head.h, area.w, 1.0), p.separator);
        let who = Rect::new(left, tab_y + head.h + 12.0, head.w, 36.0);
        avatar(app, frame, Rect::new(left, who.y, 36.0, 36.0), &id, &name);
        let title = truncate_end(frame, &name, app.fonts.ui, (who.w - 132.0).max(8.0));
        ui_text(
            frame,
            app,
            left + 45.0,
            Rect::new(left, who.y, who.w, 18.0),
            &title,
            p.text,
            who,
        );
        let runtime = app.agent.sidebar_bots.iter().find(|b| b.bot_id == id);
        let status = if app.agent.busy {
            "工作中".to_owned()
        } else if let Some(b) = runtime.filter(|b| b.active_workers > 0) {
            format!("{} 个子任务", b.active_workers)
        } else if runtime.is_some_and(|b| b.online) {
            "在线".to_owned()
        } else {
            "常驻 Bot".to_owned()
        };
        ui_text_small(
            frame,
            app,
            left + 45.0,
            Rect::new(left, who.y + 18.0, who.w, 18.0),
            &status,
            p.text_muted,
            who,
        );
        for (i, action) in [
            Action::ToggleOverview,
            Action::BotSettings(None),
            Action::Refresh,
        ]
        .into_iter()
        .enumerate()
        {
            button(
                app,
                frame,
                Rect::new(who.right() - 26.0 * (i + 1) as f32, who.y + 5.0, 26.0, 26.0),
                action,
            );
        }
        let list = Rect::new(
            left,
            who.bottom() + 16.0,
            head.w,
            (area.bottom() - who.bottom() - 24.0).max(0.0),
        );
        match app.agent.workspace_ui.overview.section {
            BotSection::Items => draw_items(app, frame, list, &id),
            section => draw_activity(app, frame, list, &id, section),
        }
    });
}

/// 【Winc Agent】【事项列表】按 id 校验 app 快照归属，在 frame 的 list 中按组绘制当前页及展开详情，无返回值。
fn draw_items(app: &mut App, frame: &mut Frame<'_>, list: Rect, id: &str) {
    let panel = &app.agent.workspace_ui.overview;
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let matches = panel.owner.as_deref() == Some(id);
    let row = |y, h| Rect::new(list.x, y, list.w, h);
    let note = if !matches || panel.loading() && panel.items.is_empty() {
        Some("正在读取事项…")
    } else if let Some(error) = panel.error.as_deref() {
        Some(error)
    } else if panel.items.is_empty() {
        Some("暂无事项，可在聊天中交给 Bot 处理")
    } else {
        None
    };
    if let Some(text) = note {
        ui_text_small(
            frame,
            app,
            list.x,
            row(list.y, 24.0),
            text,
            p.text_dim,
            list,
        );
        return;
    }

    // 1. 【Winc Agent】【事项分页】保留分组标题、详情与翻页空间，刷新后修正当前页
    let per_page = (((list.h - 106.0) / 30.0).floor().max(1.0) as usize)
        .saturating_sub(4)
        .max(1);
    let pages = panel.items.len().div_ceil(per_page);
    let page = panel.page.min(pages - 1);
    app.agent.workspace_ui.overview.page = page;
    let panel = &app.agent.workspace_ui.overview;
    let mut y = list.y;
    let mut last = None;
    for item in panel.items.iter().skip(page * per_page).take(per_page) {
        let (group, label) = BotOverview::group(item.status);
        if last != Some(group) {
            ui_text_small(
                frame,
                app,
                list.x + 3.0,
                row(y, 25.0),
                label,
                p.text_dim,
                list,
            );
            y += 25.0;
            last = Some(group);
        }
        let r = row(y, 29.0);
        let hit = AgentHit::Workspace(Action::Item(item.id));
        let selected = panel.selected == Some(item.id);
        if selected || app.pointer.hover == Hover::Agent(hit) {
            frame.rect_clipped(r, RADIUS_ROW, ui::neutral_selected(p, p.editor_bg), list);
        }
        let ink = match item.status {
            Status::NeedsYou => p.warning,
            Status::InProgress => p.accent,
            Status::Done => p.git_added,
            _ => p.text_dim,
        };
        let pos = (r.x + 10.0, center(r).1);
        if item.status == Status::Done {
            icons::check(frame, pos, 8.0, ink, r);
        } else {
            super::icons::status_dot(frame, pos, 3.0, ink, r);
        }
        let idle = if panel.details.preferences.inactive(item) {
            "长期无活动 · "
        } else {
            ""
        };
        let label = format!("{idle}#{}  {}", item.id, item.title);
        let title = truncate_end(frame, &label, app.fonts.ui_small, r.w - 24.0);
        ui_text_small(frame, app, r.x + 21.0, r, &title, p.text, list);
        app.hits.agent.push(r.intersect(list), hit);
        y += 30.0;
        if selected {
            let mut lines = 0;
            for text in [&item.description, &item.note, &item.done_means]
                .into_iter()
                .filter(|s| !s.trim().is_empty())
            {
                let plain = text.replace('\n', " ");
                let detail = truncate_end(frame, &plain, app.fonts.ui_small, list.w - 24.0);
                ui_text_small(
                    frame,
                    app,
                    list.x + 20.0,
                    row(y, 20.0),
                    &detail,
                    p.text_muted,
                    list,
                );
                y += 20.0;
                lines += 1;
            }
            if lines == 0 {
                ui_text_small(
                    frame,
                    app,
                    list.x + 20.0,
                    row(y, 20.0),
                    "暂无补充说明",
                    p.text_dim,
                    list,
                );
                y += 20.0;
            }
        }
    }

    // 2. 【Winc Agent】【事项分页】只为有效方向创建可点击按钮
    if pages > 1 {
        let footer = row(list.bottom() - 28.0, 28.0);
        ui_text_small(
            frame,
            app,
            list.x + 4.0,
            footer,
            &format!("{} / {pages}", page + 1),
            p.text_dim,
            footer,
        );
        if page > 0 {
            button(
                app,
                frame,
                Rect::new(footer.right() - 56.0, footer.y, 26.0, 26.0),
                Action::Page(false),
            );
        }
        if page + 1 < pages {
            button(
                app,
                frame,
                Rect::new(footer.right() - 26.0, footer.y, 26.0, 26.0),
                Action::Page(true),
            );
        }
    }
}

/// 【Winc Agent】【空白对话】在 frame 的 area 中展示 app 当前 Bot 的名字，返回是否已绘制。
pub(super) fn welcome(app: &App, frame: &mut Frame<'_>, area: Rect) -> bool {
    let Some((id, name)) = &app.agent.active_bot else {
        return false;
    };
    let (cx, cy) = center(area);
    avatar(
        app,
        frame,
        Rect::new(cx - 19.0, cy - 40.0, 38.0, 38.0),
        id,
        name,
    );
    let label = truncate_end(frame, name, app.fonts.ui, (area.w - 32.0).max(24.0));
    let width = frame.measure(Font::ui(app.fonts.ui), &label);
    ui_text(
        frame,
        app,
        cx - width / 2.0,
        Rect::new(area.x, cy + 4.0, area.w, 26.0),
        &label,
        app.palette.text,
        area,
    );
    true
}

/// 【Winc Agent】【Bot 计划】按 id 和 section 在 frame 的 list 中绘制 app 当前 Bot 的请求或计划摘要，无返回值。
fn draw_activity(app: &mut App, frame: &mut Frame<'_>, list: Rect, id: &str, section: BotSection) {
    let p = &*app.palette;
    let panel = &mut app.agent.workspace_ui.overview;
    let inbox = section == BotSection::Inbox;
    let rows = if inbox {
        &panel.details.inbox
    } else {
        &panel.details.schedule
    };
    let pending = panel.owner.as_deref() != Some(id) || panel.loading() && rows.is_empty();
    if pending || rows.is_empty() {
        let text = if pending {
            "正在读取…"
        } else if inbox {
            "暂无待处理请求"
        } else {
            "暂无自动化计划"
        };
        ui_text_small(
            frame,
            app,
            list.x,
            Rect::new(list.x, list.y, list.w, 24.0),
            text,
            p.text_dim,
            list,
        );
        if !pending {
            let r = Rect::new(list.x, list.y + 28.0, list.w.min(112.0), 26.0);
            let (label, action) = if inbox {
                ("查看全部待处理", Action::Inbox)
            } else {
                ("管理自动化", Action::Schedule)
            };
            ui_text_small(frame, app, r.x + 3.0, r, label, p.accent, r);
            app.hits
                .agent
                .push(r.intersect(list), AgentHit::Workspace(action));
        }
        return;
    }
    let count = (((list.h - 36.0) / 51.0).floor() as usize).max(1);
    let pages = rows.len().div_ceil(count);
    panel.page = panel.page.min(pages - 1);
    let page = panel.page;
    let panel = &app.agent.workspace_ui.overview;
    let rows = if inbox {
        &panel.details.inbox
    } else {
        &panel.details.schedule
    };
    for (i, (title, detail)) in rows.iter().skip(page * count).take(count).enumerate() {
        for (line, text) in [title, detail].into_iter().enumerate() {
            let r = Rect::new(
                list.x,
                list.y + 51.0 * i as f32 + line as f32 * 20.0,
                list.w,
                20.0,
            );
            let plain = text.replace('\n', " ");
            let shown = truncate_end(frame, &plain, app.fonts.ui_small, list.w - 10.0);
            ui_text_small(
                frame,
                app,
                list.x + 3.0,
                r,
                &shown,
                if line == 0 { p.text } else { p.text_muted },
                list,
            );
        }
    }
    let r = Rect::new(list.x, list.bottom() - 28.0, 112.0, 26.0);
    let action = if inbox {
        Action::Inbox
    } else {
        Action::Schedule
    };
    let label = if inbox {
        "查看全部待处理"
    } else {
        "查看全部自动化"
    };
    ui_text_small(frame, app, r.x + 3.0, r, label, p.accent, r);
    app.hits.agent.push(r, AgentHit::Workspace(action));
    if page > 0 {
        button(
            app,
            frame,
            Rect::new(list.right() - 56.0, r.y, 26.0, 26.0),
            Action::Page(false),
        );
    }
    if page + 1 < pages {
        button(
            app,
            frame,
            Rect::new(list.right() - 26.0, r.y, 26.0, 26.0),
            Action::Page(true),
        );
    }
}
