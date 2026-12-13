//! 【Winc Agent】【守护进程回归】使用临时档案和本机回环服务验证桌面端发现与在线状态。

use super::*;
use sai_core::kernel::personal::{BotConfig, BotStore};
use std::time::{SystemTime, UNIX_EPOCH};

/// 【Winc Agent】【启停测试】无参数，验证实际锁文件、健康检查和运行列表，返回测试结果。
#[test]
fn discover_and_control_local_bot() -> Result<()> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let root = std::env::temp_dir().join(format!("winc-daemon-{}-{stamp}", std::process::id()));
    std::fs::create_dir(&root)?;
    let result = runtime()?.block_on(async {
        // 1. 【Winc Agent】【隔离档案】指定模型和数据目录，避免加载用户自己的 Bot
        let lock = root.join("server.lock");
        let personal = root.join("personal");
        let store = BotStore::new(personal.join("bots"));
        let mut profile = BotConfig::new_safe("studio", "Studio", "")?;
        profile.auto_start = false;
        profile.auto_connect_im = false;
        store.create_bot(profile, "", "")?;
        let server = SaiServerHandle::start(SaiServerConfig {
            bind_addr: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: 0,
            enable_lan_relocate: false,
            write_lock_file: true,
            lock_path: Some(lock.clone()),
            device_store_path: Some(root.join("devices.json")),
            personal_root: Some(personal.clone()),
            default_cwd: root.clone(),
            launch: BuiltinLaunchConfig {
                models_path: Some(root.join("models.json")),
                personal_root: Some(personal),
                ..Default::default()
            },
            ..SaiServerConfig::default()
        })
        .await?;
        // 2. 【Winc Agent】【启停校验】通过服务自身的发现协议确认运行状态和会话归属
        let client = AttachClient::discover(Some(&lock)).await?;
        let session = client.start_bot("studio").await?;
        let bots = bot_runtimes(Some(&lock)).await?;
        let online = bots
            .iter()
            .find(|bot| bot.bot_id == "studio")
            .expect("未发现测试 Bot");
        assert!(online.online);
        assert_eq!(online.session_id, session);
        assert_eq!(online.role_mode, "coordinator");
        assert!(client.stop_bot("studio").await?);
        assert!(!bot_runtimes(Some(&lock)).await?.iter().any(|b| b.online));
        server.shutdown().await;
        assert!(bot_runtimes(Some(&lock)).await.is_err());
        Ok(())
    });
    let _ = std::fs::remove_dir_all(root);
    result
}
