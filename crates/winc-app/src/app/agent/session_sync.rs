//! 【Winc Agent】【异步多后端会话发现与纯内存合并调度】
//! 彻底将本地磁盘会话扫描移出 GUI 主线程：
//! 1. `request_async_session_discovery` 带 5 秒去抖与宿主在途防重入，点击打开 Agent 或切入侧栏零阻塞；
//! 2. `rebuild_recent_sessions_from_cache` 仅基于内存中的宿主上报桶与磁盘扫描缓存合并去重，零磁盘 I/O；
//! 3. `refresh_agent_sessions` 仅向外部 ACP 后端请求 `ListSessions`，避免触发内置内核全量读盘阻塞命令循环。

use std::time::{Duration, Instant};

use winc_agent::acp::{AcpCommand, SessionSummary};

use super::App;

/// 非强制触发的后台磁盘会话发现最小冷却间隔，避免首次建连阶段连续重复扫描。
const DISK_SESSION_SCAN_COOLDOWN: Duration = Duration::from_secs(5);

impl App {
    /// 纯内存合并各在线后端上报的会话与最近一次后台扫描得到的本机磁盘会话（零磁盘 I/O）。
    pub(crate) fn rebuild_recent_sessions_from_cache(&mut self) {
        let active_backend = self.active_agent_backend_id();
        let mut merged = self.agent.discovered_disk_sessions.clone();

        // 1. 按确定顺序叠加每个在线后端实时上报的会话列表（保留各自真实后端标识）
        let mut backends: Vec<String> = self
            .agent
            .host_sessions_by_backend
            .keys()
            .cloned()
            .collect();
        backends.sort();
        for backend_id in backends {
            if let Some(list) = self.agent.host_sessions_by_backend.get(&backend_id) {
                merged = winc_agent::merge_backend_sessions(list, &backend_id, merged);
            }
        }

        // 2. 无在线后端上报时仍执行规范化去重与时间倒序排序
        if self.agent.host_sessions_by_backend.is_empty() {
            let empty: [SessionSummary; 0] = [];
            merged = winc_agent::merge_backend_sessions(&empty, &active_backend, merged);
        }
        self.agent.recent_sessions = merged;
    }

    /// 接收后台异步扫描完成的多后端本地会话列表并刷新内存视图。
    ///
    /// 参数:
    /// - `list`: `AgentHost::discover_sessions_async` 扫描得到的本机多后端会话摘要
    pub(crate) fn handle_discovered_disk_sessions(&mut self, list: Vec<SessionSummary>) {
        self.agent.discovered_disk_sessions = list;
        self.agent.last_disk_session_scan = Some(Instant::now());
        self.rebuild_recent_sessions_from_cache();
    }

    /// 非阻塞派发后台多后端磁盘会话扫描（自动合并在途任务；非强制模式下带 5 秒冷却去抖）。
    ///
    /// 参数:
    /// - `force`: 为 `true` 时忽略冷却窗口立即派发刷新（如回合完成、手动刷新、切换工作区）
    pub(crate) fn request_async_session_discovery(&mut self, force: bool) {
        // 1. 测试态尚未启动真实宿主时跳过本机磁盘扫描，避免污染隔离用例
        if cfg!(test) && self.agent.host.is_none() {
            return;
        }
        if !force
            && self
                .agent
                .last_disk_session_scan
                .is_some_and(|t| t.elapsed() < DISK_SESSION_SCAN_COOLDOWN)
        {
            return;
        }
        if self
            .agent
            .host
            .as_ref()
            .is_some_and(|h| h.is_session_discovery_in_flight())
        {
            return;
        }

        // 2. 派发至 AgentHost 后台阻塞线程池，完成后通过 UserEvent::Agent 唤醒重绘
        self.ensure_agent_host_only();
        let storage = super::connect::store_path::resolve_winc_launch_storage_paths();
        if let Some(host) = &self.agent.host {
            let _ = host.discover_sessions_async(
                storage.sessions_dir,
                winc_agent::DEFAULT_MAX_SESSIONS_PER_BACKEND,
            );
        }
    }

    /// 异步刷新全部多后端历史会话列表，并仅向已握手的外部 ACP 后端请求实时 `ListSessions`。
    pub(crate) fn refresh_agent_sessions(&mut self) {
        self.request_async_session_discovery(true);
        if let Some(host) = &self.agent.host {
            for backend in &self.agent.initialized_backends {
                // 内置内核由高速头尾扫描器异步读取同一目录，跳过重型 ListSessions 防止卡死内核命令循环
                if backend == "builtin" {
                    continue;
                }
                let _ = host.send_to(backend, AcpCommand::ListSessions { cwd: None });
            }
        }
    }
}
