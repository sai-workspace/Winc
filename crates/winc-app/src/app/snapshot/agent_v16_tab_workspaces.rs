//! 【Winc Agent】【多标签页工作区隔离回归测试】验证：
//! 1. 切换当前标签页工作区仅影响该标签自身，后台驻留标签与后续切回均保持各自原工作区；
//! 2. 恢复跨工作区历史会话与新开其他后端标签不会继承前一个标签的工作区覆写；
//! 3. 侧栏指定工作区新建线程先驻留原标签再绑定新工作区，不覆盖原标签工作区；
//! 4. 编辑器切换不同目录下的活动文件时，已驻留标签切回后仍保持自身原工作区；
//! 5. Windows 长路径前缀、正反斜杠与盘符大小写差异在工作区路径匹配中保持一致。

use std::path::Path;

use super::*;
use crate::app::agent::workspaces::workspace_paths_match;

/// 辅助函数：创建临时工作区目录并返回规范化后的路径。
///
/// 参数:
/// - `name`: 临时目录名
///
/// 返回:
/// - 新建目录路径
fn make_ws_dir(name: &str) -> PathBuf {
    let dir = search_folder(name);
    winc_config::files::canonicalize(&dir).unwrap_or(dir)
}

#[test]
fn switching_workspace_only_updates_active_tab_and_preserves_other_tabs() {
    let ws_a = make_ws_dir("agent-v16-ws-a");
    let ws_b = make_ws_dir("agent-v16-ws-b");
    let ws_c = make_ws_dir("agent-v16-ws-c");

    // 1. Tab 1 在工作区 A 启动并拥有会话状态
    let mut app = app_with(&ws_a, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.transcript.session_id = Some("sess-a".into());
    app.agent.transcript.title = Some("标签 A".into());
    let tab1_key = app.agent.active_tab_key.clone();
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()));

    // 2. 在工作区 B 上开启 Tab 2（AGY 后端），并验证两标签各自拥有独立目录
    app.switch_agent_backend_tab_offline(
        "agy",
        Some("sess-b".into()),
        Some(ws_b.to_string_lossy().into_owned()),
    );
    app.agent.transcript.session_id = Some("sess-b".into());
    app.agent.transcript.title = Some("标签 B".into());
    let tab2_key = app.agent.active_tab_key.clone();
    assert_ne!(tab1_key, tab2_key);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_b.to_string_lossy()),
        "Tab 2 应绑定自身工作区 B，实际={}",
        app.agent_cwd()
    );

    // 3. 在 Tab 2 上将工作区切换至 C：仅 Tab 2 变为 C，Tab 1 必须保持 A
    app.switch_agent_workspace(ws_c.clone());
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_c.to_string_lossy()));
    assert_eq!(
        app.agent_active_workspace_name().as_deref(),
        ws_c.file_name().and_then(|n| n.to_str())
    );

    let tabs_on_2 = app.agent_open_tabs();
    let row1 = tabs_on_2
        .iter()
        .find(|t| t.tab_key.as_deref() == Some(tab1_key.as_str()))
        .expect("应保留 Tab 1");
    let row2 = tabs_on_2
        .iter()
        .find(|t| t.tab_key.as_deref() == Some(tab2_key.as_str()))
        .expect("应保留 Tab 2");
    assert!(
        workspace_paths_match(&row1.cwd, &ws_a.to_string_lossy()),
        "Tab 2 切换工作区后，后台 Tab 1 摘要目录仍应为 A，实际={}",
        row1.cwd
    );
    assert!(workspace_paths_match(&row2.cwd, &ws_c.to_string_lossy()));

    // 4. 工作区条目列表应同时包含 A 与 C，且仅当前激活标签的 C 标记为 active
    let ws_items = app.agent_workspace_items();
    assert!(
        ws_items
            .iter()
            .any(|w| workspace_paths_match(&w.path.to_string_lossy(), &ws_a.to_string_lossy()) && !w.active)
    );
    assert!(
        ws_items
            .iter()
            .any(|w| workspace_paths_match(&w.path.to_string_lossy(), &ws_c.to_string_lossy()) && w.active)
    );

    // 5. 切回 Tab 1 与再次切回 Tab 2，各自工作区互不污染
    app.activate_agent_tab_by_key(&tab1_key);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()),
        "切回 Tab 1 后应恢复工作区 A，实际={}",
        app.agent_cwd()
    );
    app.activate_agent_tab_by_key(&tab2_key);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_c.to_string_lossy()),
        "切回 Tab 2 后应保留工作区 C，实际={}",
        app.agent_cwd()
    );

    let _ = std::fs::remove_dir_all(&ws_a);
    let _ = std::fs::remove_dir_all(&ws_b);
    let _ = std::fs::remove_dir_all(&ws_c);
}

#[test]
fn resuming_session_and_opening_new_backend_tab_never_leak_previous_workspace() {
    let ws_default = make_ws_dir("agent-v16-default");
    let ws_custom = make_ws_dir("agent-v16-custom");
    let ws_hist = make_ws_dir("agent-v16-hist");

    let mut app = app_with(&ws_default, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.transcript.session_id = Some("s-builtin".into());
    let tab1_key = app.agent.active_tab_key.clone();

    // 1. 将 Tab 1 切换至自定义工作区 custom
    app.switch_agent_workspace(ws_custom.clone());
    assert!(workspace_paths_match(
        &app.agent_cwd(),
        &ws_custom.to_string_lossy()
    ));

    // 2. 恢复位于 hist 工作区的历史会话：新标签必须绑定 hist，而非沿用 Tab 1 的 custom
    app.switch_agent_backend_tab_offline(
        "codex",
        Some("cx-hist-1".into()),
        Some(ws_hist.to_string_lossy().into_owned()),
    );
    app.agent.transcript.session_id = Some("cx-hist-1".into());
    let tab2_key = app.agent.active_tab_key.clone();
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_hist.to_string_lossy()),
        "恢复历史会话标签应绑定其自身工作区 hist，实际={}",
        app.agent_cwd()
    );

    // 3. 新开一个无指定目录的 claude 后端标签：应落回编辑器默认工作区，而非串用 hist 或 custom
    app.switch_agent_backend_tab_offline("claude", None, None);
    app.agent.transcript.session_id = Some("cl-fresh-1".into());
    let tab3_key = app.agent.active_tab_key.clone();
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_default.to_string_lossy()),
        "新开后端标签应使用编辑器默认工作区，实际={}",
        app.agent_cwd()
    );

    // 4. 逐一验证三个标签各自保持独立工作区
    app.activate_agent_tab_by_key(&tab1_key);
    assert!(workspace_paths_match(
        &app.agent_cwd(),
        &ws_custom.to_string_lossy()
    ));
    app.activate_agent_tab_by_key(&tab2_key);
    assert!(workspace_paths_match(
        &app.agent_cwd(),
        &ws_hist.to_string_lossy()
    ));
    app.activate_agent_tab_by_key(&tab3_key);
    assert!(workspace_paths_match(
        &app.agent_cwd(),
        &ws_default.to_string_lossy()
    ));

    let _ = std::fs::remove_dir_all(&ws_default);
    let _ = std::fs::remove_dir_all(&ws_custom);
    let _ = std::fs::remove_dir_all(&ws_hist);
}

#[test]
fn new_thread_in_workspace_and_editor_file_switch_keep_each_tab_workspace_intact() {
    let ws_a = make_ws_dir("agent-v16-file-a");
    let ws_b = make_ws_dir("agent-v16-file-b");
    let file_a = ws_a.join("a.rs");
    let file_b = ws_b.join("b.rs");
    std::fs::write(&file_a, "fn a() {}\n").unwrap();
    std::fs::write(&file_b, "fn b() {}\n").unwrap();

    // 1. 以单文件（无文件夹根目录）启动应用，Tab 1 初始工作区来自 file_a 所在目录 ws_a
    let mut app = app_with(&file_a, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.transcript.session_id = Some("tab-a".into());
    let tab_a = app.agent.active_tab_key.clone();
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()));

    // 2. 通过侧栏「在指定工作区新建线程」在 ws_b 打开 Tab 2：原 Tab 1 必须仍为 ws_a
    app.new_agent_thread_in_workspace(ws_b.clone());
    let tab_b = app.agent.active_tab_key.clone();
    assert_ne!(tab_a, tab_b);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_b.to_string_lossy()),
        "新建线程应绑定目标工作区 B，实际={}",
        app.agent_cwd()
    );

    // 3. 在编辑器打开位于 ws_b 的文件后切回 Tab 1：Tab 1 不得跟随编辑器文件变成 ws_b
    app.open_path(Path::new(&file_b));
    app.activate_agent_tab_by_key(&tab_a);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()),
        "编辑器切换活动文件后，切回 Tab 1 仍应保持其原工作区 A，实际={}",
        app.agent_cwd()
    );

    // 4. 在 Tab 2 上点击顶部「新建对话」应回归默认工作区，且不破坏 Tab 2 自身工作区
    app.activate_agent_tab_by_key(&tab_b);
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_b.to_string_lossy()));
    app.new_agent_thread();
    app.activate_agent_tab_by_key(&tab_b);
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_b.to_string_lossy()));

    app.agent.host = None;
    let _ = std::fs::remove_dir_all(&ws_a);
    let _ = std::fs::remove_dir_all(&ws_b);
}

#[test]
fn windows_workspace_path_normalization_matches_prefix_slash_and_case_variants() {
    assert!(workspace_paths_match(
        r"\\?\D:\work\12月\12.5-DEPLOYC-19701\",
        r"D:\work\12月\12.5-DEPLOYC-19701",
    ));
    assert!(workspace_paths_match(
        r"d:/work/12月/12.5-deployc-19701/",
        r"D:\work\12月\12.5-DEPLOYC-19701",
    ));
    assert!(!workspace_paths_match(
        r"D:\work\12月\12.4-DEPLOYC-19579",
        r"D:\work\12月\12.5-DEPLOYC-19701",
    ));
}
