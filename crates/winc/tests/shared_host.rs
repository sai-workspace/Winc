//! 【共享服务】【桌面宿主】用实际 Winc 入口启动服务，验证多个窗口接管同一会话，不依赖已安装的 sai。
#![cfg(target_os = "linux")]

use sai_client::Client;
use std::{
    env, fs,
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};
use winc_agent::{
    AgentHost, AgentHostEvent, BuiltinLaunchConfig,
    acp::{AcpCommand as C, AcpEvent as E, SessionUpdate},
};

const BIN: &str = env!("CARGO_BIN_EXE_winc");
const MARKER: &str = "WINC_TEST_SHARED_HOST";

/// 【桌面宿主】【接收事件】从 host 等待满足 select 的事件，返回筛选结果，不涉及真实模型调用。
fn wait<T>(host: &AgentHost, select: impl Fn(E) -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(18);
    loop {
        for message in host.drain() {
            if let AgentHostEvent::Acp { event, .. } = message {
                match event {
                    E::Error(reason) | E::Disconnected(reason) => panic!("{reason}"),
                    event => {
                        if let Some(value) = select(event) {
                            return value;
                        }
                    }
                }
            }
        }
        assert!(Instant::now() < until, "等待桌面事件超时");
        thread::sleep(Duration::from_millis(10));
    }
}

/// 【桌面宿主】【打开窗口】传入目标编号或新建空白会话，返回宿主、会话编号与实际执行模式。
fn open(id: Option<&str>) -> (AgentHost, String, Option<String>) {
    let cwd = env::current_dir().unwrap().to_str().unwrap().to_owned();
    let mut host = AgentHost::new(Arc::new(|| {}));
    host.ensure_backend(cwd.clone(), Some("builtin"), BuiltinLaunchConfig::default())
        .unwrap();
    assert!(host.is_shared_backend("builtin"));
    wait(&host, |ev| {
        matches!(ev, E::Initialized { .. }).then_some(())
    });
    host.send(match id {
        Some(id) => C::LoadSession {
            session_id: id.into(),
            cwd,
        },
        None => C::NewSession { cwd },
    });
    let (sid, mode) = wait(&host, |ev| match ev {
        E::SessionReady {
            session_id,
            current_mode,
            is_load,
            ..
        } => {
            assert_eq!(is_load, id.is_some());
            Some((session_id, current_mode))
        }
        _ => None,
    });
    assert!(host.is_shared_session(&sid));
    (host, sid, mode)
}

struct Service(tokio::runtime::Runtime);
impl Drop for Service {
    /// 【桌面宿主】【回收进程】仅在子进程隔离档案中停止测试服务，异常退出也执行。
    fn drop(&mut self) {
        let _ = self.0.block_on(Client::stop());
    }
}

/// 【桌面宿主】【跨窗口接管】验证共享服务来自 Winc，关闭所有窗口后模式与会话编号不变。
#[test]
fn windows_share_process_and_session() {
    if env::var_os(MARKER).is_none() {
        // 1. 使用进程独享的配置目录，不修改并行测试的环境变量
        let root = env::temp_dir().join(format!("winc-shared-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let output = Command::new(env::current_exe().unwrap())
            .env_clear()
            .env("HOME", &root)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .env("PATH", "/usr/bin:/bin")
            .env("SAI_BIN", BIN)
            .env(MARKER, &root)
            .args([
                "--exact",
                "windows_share_process_and_session",
                "--nocapture",
            ])
            .current_dir(&root)
            .output()
            .unwrap();
        fs::remove_dir_all(root).unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    assert_eq!(env::var_os("HOME"), env::var_os(MARKER));
    assert_eq!(
        env::current_dir().unwrap().as_os_str(),
        env::var_os(MARKER).unwrap()
    );
    let guard = Service(
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap(),
    );
    assert!(!sai_client::running().unwrap());
    let (mut first, id, _) = open(None);
    let client = guard.0.block_on(Client::discover()).unwrap();
    let status = || guard.0.block_on(client.status()).unwrap();
    let pid = status().pid;
    assert_eq!(
        fs::read_link(format!("/proc/{pid}/exe")).unwrap(),
        winc_config::files::canonicalize(BIN).unwrap()
    );
    // 2. 模式修改由真实后端确认，第二个窗口不能用自己的启动偏好覆盖
    first.send(C::SetMode {
        session_id: id.clone(),
        mode_id: "plan".into(),
    });
    wait(&first, |ev| {
        matches!(ev,E::Update{update:SessionUpdate::CurrentMode(mode),..} if mode=="plan")
            .then_some(())
    });
    let (mut second, sid, mode) = open(Some(&id));
    assert_eq!(sid, id);
    assert_eq!(mode.as_deref(), Some("plan"));
    assert_eq!(status().sessions[0].clients, 2);
    assert!(winc_agent::probe_daemon_bots().is_some());
    first.shutdown();
    second.shutdown();
    // 3. 等待两个订阅释放，再通过另一窗口重新连接相同进程
    let deadline = Instant::now() + Duration::from_secs(5);
    while status().sessions[0].clients != 0 {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(15));
    }
    let (_third, sid, mode) = open(Some(&id));
    assert_eq!(sid, id);
    assert_eq!(mode.as_deref(), Some("plan"));
    assert_eq!(status().pid, pid);
    assert_eq!(status().sessions.len(), 1);
}
