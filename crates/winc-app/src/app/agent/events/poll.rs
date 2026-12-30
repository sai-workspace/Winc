//! 【Winc Agent】【事件轮询】排空宿主事件并合并本轮界面重绘请求。

use super::App;
use winc_agent::AgentHostEvent;

impl App {
    /// 非阻塞排空来自 `AgentHost` 多后端池的异步事件并按所属后端分发更新 UI 状态。
    pub(in crate::app) fn poll_agent(&mut self) {
        self.receive_bot_overview();
        self.receive_agent_usage();
        self.receive_hub_runtime();
        self.receive_schedule_events();
        let Some(host) = &self.agent.host else {
            return;
        };
        let events = host.drain();
        if events.is_empty() {
            return;
        }
        let mut any_changed = false;
        for ev in events {
            any_changed = true;
            match ev {
                AgentHostEvent::Acp { backend, event, .. } => {
                    self.handle_agent_acp_event(&backend, event);
                }
                AgentHostEvent::Connect(cev) => self.handle_agent_connect_event(cev),
                // 【Winc Agent】【同步子会话】旧 Bot 的在途通知只能触发刷新，不能覆盖当前 Bot 的快照
                AgentHostEvent::Worker(winc_agent::WorkerRuntimeEvent::SnapshotsChanged(_)) => {
                    if let Some(host) = &self.agent.host {
                        let current = host.worker_snapshots();
                        self.handle_agent_worker_event(
                            winc_agent::WorkerRuntimeEvent::SnapshotsChanged(current),
                        );
                    }
                }
                AgentHostEvent::Worker(wev) => self.handle_agent_worker_event(wev),
                AgentHostEvent::WorkerActionResult {
                    send_id: Some(id),
                    ok,
                    message,
                    ..
                } => {
                    self.finish_child_send(id, ok, message);
                }
                AgentHostEvent::WorkerActionResult {
                    send_id: None,
                    worker_id,
                    ok,
                    message,
                } => self.handle_agent_worker_action_result(worker_id, ok, message),
                AgentHostEvent::ModelLogoFetched { query_key, result } => {
                    self.agent.model_logos.on_fetched(query_key, result);
                }
                AgentHostEvent::DiscoveredSessions(list) => {
                    self.handle_discovered_disk_sessions(list);
                }
                AgentHostEvent::CompletionFiles {
                    cwd,
                    generation,
                    files,
                    complete,
                } => {
                    self.handle_agent_completion_files(cwd, generation, files, complete);
                }
                AgentHostEvent::ExternalDirEntries(res) => {
                    self.handle_agent_external_dir_entries(res);
                }
                AgentHostEvent::DaemonHostCommand(cmd) => {
                    self.handle_daemon_host_command(cmd);
                }
            }
        }
        let sidebar_agent = self.panels.sidebar.visible
            && self.panels.sidebar.view == winc_layout::SidebarView::Agent;
        let visible = self.agent.open
            || sidebar_agent
            || self.agent.modal.is_some()
            || self.agent.inline_edit.is_some();
        if any_changed && visible {
            self.request_redraw();
        }
    }
}
