//! 【Winc Agent】【常驻 Daemon Bot 标签接入与侧栏 Bots 缓存】
//! 1. 将 Winc GUI 中的 Bot 对话入口（`/bots`「开始对话」、`/bot <id>` 与左侧栏 Bots 分区）
//!    统一接入本机常驻 `sai daemon` 的持久化 `bot_<id>` 会话，实现与 `sai` TUI、微信实时互通；
//! 2. 维护零渲染期磁盘 I/O 的左侧栏 `sidebar_bots` 快照，支持单击直达对应常驻 Bot 标签页。

use std::collections::HashMap;
use std::path::Path;

use winc_agent::acp::AcpCommand;
use winc_agent::kernel::personal::{BotProfile, BotStore};
use winc_agent::{DaemonBotRuntimeDto, probe_daemon_bots};

use super::{App, Focus};
use crate::app::agent::personal_panel::bot_mode_label_zh;

/// 左侧 Agent 侧栏「Bots」独立分区单条轻量展示快照（零每帧读盘）。
#[derive(Debug, Clone)]
pub(crate) struct SidebarBotEntry {
    pub(crate) bot_id: String,
    pub(crate) name: String,
    pub(crate) online: bool,
    pub(crate) active_workers: usize,
}

impl App {
    /// 按磁盘 `BotStore` 轻量刷新左侧栏 Bots 缓存（零网络探测，供首次打开面板时无阻塞调用）。
    pub(crate) fn refresh_agent_sidebar_bots_disk_only(&mut self) {
        let Ok(list) = BotStore::default_store().list_bots() else {
            return;
        };
        let prev_online: HashMap<String, (bool, usize)> = self
            .agent
            .sidebar_bots
            .iter()
            .map(|b| (b.bot_id.clone(), (b.online, b.active_workers)))
            .collect();
        self.agent.sidebar_bots = list
            .into_iter()
            .map(|p| {
                let (online, active_workers) = prev_online
                    .get(&p.config.id)
                    .copied()
                    .unwrap_or((false, 0));
                SidebarBotEntry {
                    bot_id: p.config.id,
                    name: p.config.name,
                    online,
                    active_workers,
                }
            })
            .collect();
    }

    /// 结合 `PersonalHub` 已探测到的守护进程运行态同步刷新左侧栏 Bots 缓存。
    ///
    /// 参数:
    /// - `bots`: 已加载的 `BotProfile` 切片
    /// - `runtime_by_bot`: 守护进程返回的在线态映射
    pub(crate) fn sync_agent_sidebar_bots_from_hub(
        &mut self,
        bots: &[BotProfile],
        runtime_by_bot: &HashMap<String, DaemonBotRuntimeDto>,
    ) {
        self.agent.sidebar_bots = bots
            .iter()
            .map(|p| {
                let rt = runtime_by_bot.get(&p.config.id);
                SidebarBotEntry {
                    bot_id: p.config.id.clone(),
                    name: p.config.name.clone(),
                    online: rt.is_some_and(|r| r.online),
                    active_workers: rt.map_or(0, |r| r.active_workers),
                }
            })
            .collect();
    }

    /// 刷新左侧栏 Bots 缓存并执行一次快速 350ms 守护进程在线探测（仅由交互动作触发，不在绘制帧调用）。
    #[allow(dead_code)]
    pub(crate) fn refresh_agent_sidebar_bots_with_daemon(&mut self) {
        let Ok(bots) = BotStore::default_store().list_bots() else {
            return;
        };
        let runtime_by_bot: HashMap<String, DaemonBotRuntimeDto> = probe_daemon_bots()
            .unwrap_or_default()
            .into_iter()
            .map(|r| (r.bot_id.clone(), r))
            .collect();
        self.sync_agent_sidebar_bots_from_hub(&bots, &runtime_by_bot);
    }

    /// 响应左侧栏「Bots」分区点击事件，直接打开或切入对应常驻 Bot 会话标签页。
    ///
    /// 参数:
    /// - `idx`: `self.agent.sidebar_bots` 下标
    pub(crate) fn click_agent_sidebar_bot(&mut self, idx: usize) {
        let Some(bot_id) = self
            .agent
            .sidebar_bots
            .get(idx)
            .map(|b| b.bot_id.clone())
        else {
            return;
        };
        self.bind_agent_active_bot(Some(&bot_id));
    }

    /// 【Winc <-> sai 互通】【在独立标签页中接入常驻 `sai daemon` Bot 会话】
    /// 自动拉起或复用 `sai daemon`（无 `sai` 环境自动回退 Winc 内嵌回环网关），
    /// 并以 `"daemon"` 后端附着 `bot_<id>`，完整恢复持久化历史且与 `sai` TUI / 微信多端同屏同步。
    ///
    /// 参数:
    /// - `profile`: 目标 Personal Bot 配置与画像
    pub(crate) fn open_daemon_bot_tab(&mut self, profile: &BotProfile) {
        let bot_id = profile.config.id.clone();
        // 【Agent】【打开对话】独立设置窗口关闭即销毁，由主编辑窗口创建或复用常驻标签
        if self.is_settings_window() {
            self.link.shared.request(crate::winc::Request::OpenBotChat(bot_id));
            self.close_settings();
            return;
        }
        let bot_name = profile.config.name.clone();
        let session_id = format!("bot_{bot_id}");

        // 1. 若正处于设置内嵌子页或独立弹窗，收起它们并展开 Agent 对话工作区
        if self.settings.open {
            self.agent.settings_subpage = None;
            self.close_settings();
        }
        self.agent.modal = None;
        self.open_agent();

        // 2. 若前台或后台已有该常驻 Bot 的 daemon 标签，O(1) 直接切入无需重连
        if self.active_agent_backend_id() == "daemon"
            && (self.agent.transcript.session_id.as_deref() == Some(session_id.as_str())
                || self.agent.pending_resume.as_deref() == Some(session_id.as_str()))
        {
            self.exit_child_agent_view();
            self.agent.active_bot = Some((bot_id, bot_name));
            self.sync_agent_worker_scope();
            self.focus = Focus::Agent(super::AgentFocus::Composer);
            self.request_redraw();
            return;
        }
        if let Some(existing_key) = self.find_parked_tab_key_by_session("daemon", &session_id) {
            self.activate_agent_tab_by_key(&existing_key);
            self.agent.active_bot = Some((bot_id, bot_name));
            self.sync_agent_worker_scope();
            self.request_redraw();
            return;
        }

        // 3. 解析该 Bot 绑定工作区，并在后端池中异步就绪共享 `"daemon"` 后端（主线程零阻塞）
        #[allow(
            clippy::disallowed_methods,
            reason = "Bot 工作区路径在本机运行，需校验目录是否存在"
        )]
        let cwd = profile
            .config
            .workspaces
            .first()
            .map(|p| p.to_string_lossy().into_owned())
            .filter(|s| !s.trim().is_empty() && Path::new(s).is_dir())
            .unwrap_or_else(|| self.default_agent_cwd());

        self.ensure_agent_host_only();
        let launch = self.agent_launch_config();
        let Some(host) = self.agent.host.as_mut() else {
            return;
        };
        let (started_spec, newly_started) = match host.ensure_daemon_backend(cwd.clone(), launch) {
            Ok((_, spec, newly)) => (spec, newly),
            Err(err) => {
                self.agent
                    .push_toast(format!("接入常驻 Bot「{bot_name}」失败：{err}"), true);
                self.request_redraw();
                return;
            }
        };
        if newly_started {
            self.agent.initialized_backends.remove("daemon");
        }

        // 4. 驻留原普通对话标签并开启专属 Bot 标签页，标记在线状态并派发 LoadSession("bot_<id>")
        self.open_new_backend_tab_state(
            &started_spec,
            Some(session_id.clone()),
            Some(cwd.clone()),
            &cwd,
        );
        self.agent.active_bot = Some((bot_id.clone(), bot_name.clone()));
        self.agent.transcript.title = Some(format!("Bot: {bot_name}"));
        self.sync_agent_worker_scope();
        if let Some(entry) = self
            .agent
            .sidebar_bots
            .iter_mut()
            .find(|b| b.bot_id == bot_id)
        {
            entry.online = true;
        }

        if !newly_started
            && self.agent.initialized_backends.contains("daemon")
            && let Some(host) = &self.agent.host
        {
            let _ = host.send_to(
                "daemon",
                AcpCommand::LoadSession {
                    session_id,
                    cwd,
                },
            );
        }

        self.focus = Focus::Agent(super::AgentFocus::Composer);
        self.agent.push_toast(
            format!(
                "已接入常驻 Bot「{bot_name}」({bot_id}) · 权限 {} · 与 sai / 微信实时互通",
                bot_mode_label_zh(profile.config.permission_mode)
            ),
            false,
        );
        self.request_redraw();
    }
}
