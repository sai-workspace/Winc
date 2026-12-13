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
        let manage = "设置";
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
        pane.end();
    }
}
