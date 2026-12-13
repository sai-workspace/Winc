//! 【Winc Agent】【Bot 设置】显示独立档案和按功能分组的设置入口。

use super::controls::Row;
use super::*;
use crate::icons::{self, Direction, Icon as I};
use crate::view::center;
use winc_agent::kernel::personal::{BotConfig, BotRoleMode};

/// 【Winc Agent】【设置导航】按 st 当前路径在 pane 中绘制返回与刷新入口，无返回值。
pub(super) fn header(pane: &mut Pane<'_, '_>, st: &State) {
    let r = pane.row(37.0);
    let i = st.profile_index().unwrap();
    let name = &st.bots[i].config.name;
    let section = st.profile.section;
    let title = match section {
        S::Home => "设置",
        S::Identity => "名称与职责",
        S::Model => "模型",
        S::Permission => "权限",
        S::Computer => "电脑与任务并发",
        S::Projects => "绑定项目",
        S::Upkeep => "维护计划",
        S::Inactivity => "长期无活动",
        S::Soul => "灵魂",
        S::Memory => "记忆",
        S::Connectors => "连接器",
        S::Ask => "谁可以提问",
        S::Tools => "工具",
        S::Skills => "技能",
        S::Skill => "编辑技能",
        S::Share => "分享",
        S::Archive => "归档 Bot",
    };
    let back = Rect::new(r.x, r.y, 30.0, r.h);
    if pane.hit(back, Hit::Profile(Pref::Back)) {
        pane.frame
            .rect_clipped(back.inset(1.0, 4.0), 6.0, pane.p.hover, r);
    }
    icons::chevron(
        pane.frame,
        center(back),
        8.0,
        Direction::Left,
        pane.p.text,
        r,
    );
    let end = if section == S::Home {
        r.right() - 96.0
    } else {
        r.right() - 35.0
    };
    let label = truncate_end(
        pane.frame,
        name,
        pane.app.fonts.ui_small,
        ((end - back.right()) * 0.40).max(0.0),
    );
    let w = pane
        .frame
        .measure(Font::ui(pane.app.fonts.ui_small), &label);
    ui_text_small(
        pane.frame,
        pane.app,
        back.right() + 5.0,
        r,
        &label,
        pane.p.text_muted,
        r,
    );
    let x = back.right() + w + 15.0;
    icons::chevron(
        pane.frame,
        (x, center(r).1),
        6.0,
        Direction::Right,
        pane.p.text_dim,
        r,
    );
    pane.label(
        Rect::new(x + 10.0, r.y, end - x - 10.0, r.h),
        title,
        pane.p.text,
        false,
    );
    if section == S::Home {
        pane.button(
            Rect::new(end + 1.0, r.y + 5.0, 54.0, 27.0),
            "刷新",
            Hit::Refresh,
            false,
        );
    }
    let close = Rect::new(r.right() - 28.0, r.y + 5.0, 28.0, 27.0);
    if pane.hit(close, Hit::Close) {
        pane.frame.rect_clipped(close, 5.0, pane.p.hover, r);
    }
    icons::close(pane.frame, center(close), 7.0, pane.p.text_muted, r);
    pane.divider();
    pane.y += 5.0;
}

/// 【Winc Agent】【设置正文】将 st 唯一标识对应的档案绘制到 pane，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &mut State) {
    let Some(i) = st.profile_index() else { return };
    if st.profile.section != S::Home {
        return super::editor::draw(pane, st, i);
    }
    let cfg = &st.bots[i].config;
    let online = st.runtime_by_bot.get(&cfg.id).is_some_and(|b| b.online);
    let prefs = &cfg.preferences;
    let notify = &prefs.notifications;
    pane.y += 8.0;
    let r = pane.row(58.0);
    pane.frame.rect_clipped(r, 10.0, pane.p.group_bg, pane.clip);
    let avatar = Rect::new(r.x + 12.0, r.y + 11.0, 36.0, 36.0);
    crate::view::agent::bot_overview::avatar(pane.app, pane.frame, avatar, &cfg.id, &cfg.name);
    let label = Rect::new(r.x + 59.0, r.y + 6.0, r.w - 166.0, 24.0);
    pane.label(label, &cfg.name, pane.p.text, false);
    let status = if st.runtime_pending() {
        "正在查询"
    } else if online {
        "在线"
    } else if cfg.enabled {
        "离线"
    } else {
        "已停用"
    };
    pane.label(
        Rect::new(label.x, label.bottom(), label.w, 20.0),
        &format!("{}   ·   {status}", cfg.id),
        pane.p.text_muted,
        true,
    );
    pane.hit(
        Rect::new(r.x, r.y, r.w - 110.0, r.h),
        Hit::Profile(Pref::Open(S::Identity)),
    );
    if !st.runtime_pending() && (online || cfg.enabled) {
        pane.button(
            Rect::new(r.right() - 106.0, r.y + 15.0, 62.0, 28.0),
            if online { "停止" } else { "启动" },
            Hit::ToggleBotOnline(i),
            false,
        );
    }
    let share = Rect::new(r.right() - 38.0, r.y + 14.0, 30.0, 30.0);
    if pane.hit(share, Hit::Profile(Pref::Open(S::Share))) {
        pane.frame.rect_clipped(share, 6.0, pane.p.hover, pane.clip);
    }
    icons::stroke(
        pane.frame,
        I::Share,
        center(share),
        pane.p.text_muted,
        pane.clip,
    );
    let role = if cfg.role_mode == BotRoleMode::Coordinator {
        "协调器"
    } else {
        "直连"
    };
    pane.group(
        "智能体",
        &[
            Row::link(I::User, "名称与职责", &cfg.name, S::Identity),
            Row::link(
                I::Cpu,
                "智能体",
                format!("{} · {role}", cfg.model.as_deref().unwrap_or("默认模型")),
                S::Model,
            ),
            Row::link(
                I::Shield,
                "权限",
                bot_mode_label_zh(cfg.permission_mode),
                S::Permission,
            ),
            Row::link(
                I::Monitor,
                "电脑",
                format!("本机 · {}", std::env::consts::OS),
                S::Computer,
            ),
            Row::toggle(
                Some(I::Power),
                "已启用",
                cfg.enabled,
                Hit::ToggleBotEnabled(i),
            ),
        ],
    );
    let project = cfg
        .workspaces
        .first()
        .map(|path| {
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy();
            if cfg.workspaces.len() > 1 {
                format!("{name} 等 {} 项", cfg.workspaces.len())
            } else {
                name.into_owned()
            }
        })
        .unwrap_or_else(|| "无（独立）".into());
    pane.group(
        "项目",
        &[Row::link(I::Folder, "绑定项目", project, S::Projects)
            .hint("首个目录作为启动目录，其余目录用于授权。")],
    );
    pane.group(
        "计划",
        &[
            Row::toggle(
                Some(I::Moon),
                "记忆维护",
                cfg.memory_upkeep.enabled,
                Hit::Plan(Plan::Upkeep(i)),
            )
            .value(format!("每天 {:02}:00 UTC", cfg.memory_upkeep.hour_utc)),
            Row::link(
                I::Calendar,
                "维护计划",
                if cfg.look_around.enabled {
                    "巡检已开启"
                } else {
                    "巡检已关闭"
                },
                S::Upkeep,
            ),
        ],
    );
    let days = prefs.inactive_days;
    pane.group(
        "事项",
        &[Row::link(
            I::Hourglass,
            "多久算长期无活动",
            if days == 0 {
                "关闭".into()
            } else {
                format!("{days} 天")
            },
            S::Inactivity,
        )],
    );
    pane.group(
        "灵魂与记忆",
        &[
            Row::link(
                I::FileText,
                "灵魂",
                format!("{} 字", st.bots[i].soul.chars().count()),
                S::Soul,
            ),
            Row::link(
                I::Database,
                "记忆",
                format!(
                    "{} 字 · {} 份备份",
                    st.bots[i].memory.chars().count(),
                    st.profile.backups
                ),
                S::Memory,
            ),
        ],
    );
    let shared = !prefs.sharing_paused && !cfg.who_can_ask.is_empty();
    pane.group(
        "访问权限",
        &[
            Row::link(
                I::Link,
                "连接器",
                if prefs.wechat_enabled {
                    "微信 · 允许接入"
                } else {
                    "微信 · 关闭"
                },
                S::Connectors,
            ),
            Row::link(
                I::Users,
                "谁可以提问",
                if shared {
                    format!("你和 {} 位访客", cfg.who_can_ask.len())
                } else {
                    "仅你".into()
                },
                S::Ask,
            ),
            Row::link(I::Wrench, "工具", tool_summary(cfg), S::Tools),
            Row::link(
                I::Layers,
                "技能",
                format!("{} 项", st.profile.skills.len()),
                S::Skills,
            ),
        ],
    );
    pane.group(
        "",
        &[Row::link(
            I::Share,
            "分享",
            if shared { "已开启" } else { "关闭" },
            S::Share,
        )],
    );
    let toggle = |name, on, key| Row::toggle(None, name, on, Hit::Profile(Pref::Toggle(key)));
    pane.group(
        "通知 · 已配对设备",
        &[
            toggle("静音通知", notify.muted, Switch::Muted)
                .hint("暂停推送，聊天和待处理请求仍会保留。"),
            toggle("需要权限或回复", notify.decisions, Switch::Decisions),
            toggle("任务完成", notify.completed, Switch::Completed),
            toggle("无法完成", notify.errors, Switch::Errors),
        ],
    );
    pane.y += 9.0;
    let remove = pane.row(36.0);
    if pane.hit(remove, Hit::Profile(Pref::Open(S::Archive))) {
        pane.frame
            .rect_clipped(remove, 7.0, pane.p.hover, pane.clip);
    }
    icons::trash(
        pane.frame,
        (remove.x + 18.0, center(remove).1),
        pane.p.error,
        pane.clip,
    );
    ui_text(
        pane.frame,
        pane.app,
        remove.x + 35.0,
        remove,
        "归档 Bot…",
        pane.p.error,
        pane.clip,
    );
}

/// 【Winc Agent】【工具摘要】按 cfg 返回当前生效的协调器限制数量。
fn tool_summary(cfg: &BotConfig) -> String {
    if cfg.role_mode == BotRoleMode::Direct {
        return "直连模式".into();
    }
    let count = winc_agent::kernel::personal::effective_coordinator_self_deny(cfg).len();
    format!("限制 {count} 项")
}
