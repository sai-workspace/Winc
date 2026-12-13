//! 【Winc Agent】【Bot 管理】展示在线状态、工作区和常用配置。
use super::*;

/// 【Winc Agent】【Bot 管理】将 st 内的常驻助手及可用操作绘制到 pane，无返回值。
pub(super) fn draw(pane: &mut Pane<'_, '_>, st: &mut State) {
    let online = st.runtime_by_bot.values().filter(|r| r.online).count();
    let count = st.bots.len();
    pane.caption(&if st.runtime_pending() {
        "正在更新运行状态…".into()
    } else if st.daemon_online {
        format!("{online} 个在线   ·   共 {count} 个 Bot")
    } else {
        "未连接守护进程   ·   可管理本地配置".into()
    });
    pane.y += 6.0;
    let r = pane.row(32.0);
    pane.input(
        Rect::new(r.x, r.y, (r.w - 95.0).max(1.0), 32.0),
        &mut st.create_id,
        "新 Bot ID，例如 review",
        Hit::CreateBotField,
        st.create_focused,
    );
    pane.button(
        Rect::new(r.right() - 86.0, r.y, 86.0, r.h),
        "新建 Bot",
        Hit::CreateBotSubmit,
        true,
    );
    pane.y += 14.0;
    if count == 0 {
        pane.title("创建第一个 Bot");
        pane.caption("创建后可以开始聊天、设置权限或添加定时任务。");
        pane.caption("新 Bot 默认在执行操作前询问。");
    }
    let pending_runtime = st.runtime_pending();
    for (i, bot) in st.bots.iter().enumerate() {
        let c = &bot.config;
        let rt = st.runtime_by_bot.get(&c.id);
        let online = rt.is_some_and(|r| r.online);
        let status = if online {
            "在线"
        } else if !c.enabled {
            "已停用"
        } else if st.daemon_online {
            "离线"
        } else {
            "本地"
        };
        let expanded = st.expanded == Some(i);
        let head = pane.row(47.0);
        let wide = head.w >= 510.0;
        let controls = if wide { 222.0 } else { 81.0 };
        let avatar = Rect::new(head.x, head.y + 6.0, 35.0, 35.0);
        crate::view::agent::bot_overview::avatar(pane.app, pane.frame, avatar, &c.id, &c.name);
        let line = Rect::new(head.x + 45.0, head.y + 2.0, head.w - 45.0 - controls, 22.0);
        pane.label(line, &c.name, pane.p.text, false);
        let sub = Rect::new(line.x, line.bottom(), line.w, 20.0);
        pane.label(
            sub,
            &format!(
                "{status}   ·   {}   ·   {}",
                c.id,
                c.model.as_deref().unwrap_or(&c.backend)
            ),
            if online {
                pane.p.git_added
            } else {
                pane.p.text_muted
            },
            true,
        );
        pane.button(
            Rect::new(head.right() - 76.0, head.y + 9.0, 76.0, 28.0),
            "主聊天",
            Hit::ChatWithBot(i),
            false,
        );
        let pending = st.inbox.iter().filter(|x| x.bot_id == c.id).count();
        let tasks = st.up_next.iter().filter(|x| x.bot_id == c.id).count();
        pane.caption(&format!(
            "{}   ·   {}   ·   {pending} 待处理   ·   {tasks} 项计划",
            bot_role_label_zh(c.role_mode),
            bot_mode_label_zh(c.permission_mode)
        ));
        let start = if online { "停止运行" } else { "启动" };
        let manage = if expanded { "收起" } else { "管理" };
        let expand = Hit::Action(A::Expand(i));
        if wide {
            pane.button(
                Rect::new(head.right() - 142.0, head.y + 9.0, 59.0, 28.0),
                manage,
                expand,
                false,
            );
            if !pending_runtime && (online || c.enabled) {
                pane.button(
                    Rect::new(head.right() - 220.0, head.y + 9.0, 71.0, 28.0),
                    start,
                    Hit::ToggleBotOnline(i),
                    false,
                );
            }
        } else if pending_runtime || (!online && !c.enabled) {
            pane.actions(&[(manage, expand, false)]);
        } else {
            pane.actions(&[
                (start, Hit::ToggleBotOnline(i), false),
                (manage, expand, false),
            ]);
        }
        if expanded {
            let dirs = c
                .workspaces
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("、");
            pane.caption(&format!(
                "工作区   {}",
                if dirs.is_empty() {
                    "未单独指定"
                } else {
                    &dirs
                }
            ));
            pane.caption(&format!(
                "并行子任务上限 {}   ·   运行中 {}   ·   记忆 {} 字",
                c.max_concurrent_workers,
                rt.map_or(0, |r| r.active_workers),
                bot.memory.chars().count()
            ));
            pane.y += 8.0;
            for (name, on, hit) in [
                ("启用 Bot", c.enabled, Hit::ToggleBotEnabled(i)),
                ("随守护进程启动", c.auto_start, Hit::Action(A::Startup(i))),
                (
                    "自动连接消息渠道",
                    c.auto_connect_im,
                    Hit::Action(A::Connect(i)),
                ),
            ] {
                let r = pane.row(34.0);
                pane.toggle(r, name, "", on, hit);
            }
            if st.draft.owner == c.id && st.field == Some(Field::Name) {
                let r = pane.row(30.0);
                pane.input(
                    r,
                    &mut st.draft.title,
                    "显示名称",
                    Hit::Action(A::Field(Field::Name)),
                    true,
                );
                pane.actions(&[
                    ("保存名称", Hit::Action(A::SaveName), true),
                    ("取消", Hit::Action(A::Cancel), false),
                ]);
            }
            use winc_agent::kernel::personal::{BotPermissionMode as Mode, BotRoleMode};
            pane.y += 5.0;
            pane.caption("执行权限");
            let modes = [
                (Mode::ReadOnly, "只读"),
                (Mode::Ask, "询问"),
                (Mode::AcceptEdits, "允许编辑"),
                (Mode::FullAccess, "Full"),
            ];
            let row = pane.row(30.0);
            let w = (row.w / 4.0).min(100.0);
            for (n, (mode, name)) in modes.into_iter().enumerate() {
                let r = Rect::new(row.x + n as f32 * w, row.y, w, row.h);
                if mode == c.permission_mode {
                    pane.frame.rect_clipped(r, 6.0, pane.p.hover, pane.clip);
                }
                pane.tab(r, name, Hit::SetBotMode(i, mode), mode == c.permission_mode);
            }
            pane.y += 6.0;
            let full = Hit::SetBotMode(i, Mode::FullAccess);
            if st.confirm == Some(full) {
                pane.caption("放行常规工作区工具。高风险操作和外部访问仍受策略限制。");
                pane.actions(&[
                    ("确认放行", full, true),
                    ("取消", Hit::Action(A::Cancel), false),
                ]);
            } else {
                pane.caption(match c.permission_mode {
                    Mode::ReadOnly => "仅读取和检索，禁止写入和执行命令。",
                    Mode::Ask => "写入、主机命令和外部操作需要审批。",
                    Mode::AcceptEdits => "允许工作区编辑和所有者的常规 Bash 命令。",
                    Mode::FullAccess => "常规工作区工具已放行，高风险操作仍受策略限制。",
                });
            }
            let role = if c.role_mode == BotRoleMode::Direct {
                "切换为协调器"
            } else {
                "切换为直连"
            };
            pane.actions(&[
                ("修改名称", Hit::Action(A::Rename(i)), false),
                (role, Hit::ToggleBotRoleMode(i), false),
                ("恢复记忆", Hit::Action(A::ConfirmMemory(i)), false),
            ]);
            if st.confirm == Some(Hit::UndoBotMemory(i)) {
                pane.caption("将使用上一份备份替换当前记忆。");
                pane.actions(&[
                    ("确认恢复", Hit::UndoBotMemory(i), true),
                    ("取消", Hit::Action(A::Cancel), false),
                ]);
            }
        }
        pane.end();
    }
}
