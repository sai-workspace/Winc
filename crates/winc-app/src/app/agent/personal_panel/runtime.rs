//! 【Winc Agent】【运行状态】将守护进程通信移出窗口线程。

use super::*;
use crate::app::UserEvent;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) struct Pending {
    rx: Receiver<Reply>,
}

struct Reply {
    bots: Option<Vec<DaemonBotRuntimeDto>>,
    note: Option<(String, bool)>,
}

impl PersonalHubModalState {
    /// 【Winc Agent】【状态指示】无参数，返回是否仍在与守护进程通信。
    pub(crate) fn runtime_pending(&self) -> bool {
        self.pending.is_some()
    }
}

impl App {
    /// 【Winc Agent】【守护进程】index 为空时查询，指定 Bot 索引时按当前状态启停，无返回值。
    pub(in crate::app::agent) fn request_hub_runtime(&mut self, index: Option<usize>) {
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        if !st.probe_daemon
            || matches!(
                st.active_tab,
                PersonalHubTab::Settings | PersonalHubTab::Sessions
            )
        {
            return;
        }
        if st.runtime_pending() {
            if index.is_some() {
                st.status_note = Some(("运行状态正在更新，请稍后重试".into(), false));
            }
            return;
        }
        let Some(proxy) = self.link.proxy.clone() else {
            return;
        };
        // 1. 【Winc Agent】【启停】固定目标标识，避免刷新列表改变索引
        let target = if let Some(i) = index {
            let Some(bot) = st.bots.get(i) else { return };
            let id = bot.config.id.clone();
            let online = st.runtime_by_bot.get(&id).is_some_and(|r| r.online);
            st.status_note = Some((
                format!("正在{} {id}…", if online { "停止" } else { "启动" }),
                false,
            ));
            Some((id, online))
        } else {
            None
        };
        // 2. 【Winc Agent】【状态回传】接收端随页面释放，过期结果不会更新新页面
        let (tx, rx) = mpsc::channel();
        let outcome = std::thread::Builder::new()
            .name("bot-runtime".into())
            .spawn(move || {
                let note = target.map(|(id, online)| {
                    let result = if online {
                        daemon_stop_bot(&id).map(|stopped| {
                            if stopped {
                                format!("{id} 已停止")
                            } else {
                                format!("{id} 未在运行")
                            }
                        })
                    } else {
                        daemon_start_bot(&id).map(|_| format!("{id} 已启动"))
                    };
                    match result {
                        Ok(msg) => (msg, false),
                        Err(err) => (format!("{id} 操作失败：{err}"), true),
                    }
                });
                if tx
                    .send(Reply {
                        bots: probe_daemon_bots(),
                        note,
                    })
                    .is_ok()
                {
                    let _ = proxy.send_event(UserEvent::Agent);
                }
            });
        match outcome {
            Ok(_) => st.pending = Some(Pending { rx }),
            Err(e) => st.status_note = Some((format!("无法更新运行状态：{e}"), true)),
        }
    }

    /// 【Winc Agent】【运行状态】无参数，接收当前页面结果并同步左栏，无返回值。
    pub(in crate::app::agent) fn receive_hub_runtime(&mut self) {
        let Some(AgentModal::PersonalHub(st)) = &mut self.agent.modal else {
            return;
        };
        let Some(pending) = &st.pending else { return };
        let reply = match pending.rx.try_recv() {
            Ok(data) => data,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                st.pending = None;
                st.status_note = Some(("无法获取运行状态".into(), true));
                self.request_redraw();
                return;
            }
        };
        st.pending = None;
        st.daemon_online = reply.bots.is_some();
        st.runtime_by_bot = reply
            .bots
            .unwrap_or_default()
            .into_iter()
            .map(|r| (r.bot_id.clone(), r))
            .collect();
        if let Some(note) = reply.note {
            st.status_note = Some(note);
        }
        let bots = st.bots.clone();
        let runtime = st.runtime_by_bot.clone();
        self.sync_agent_sidebar_bots_from_hub(&bots, &runtime);
        self.request_redraw();
    }
}
