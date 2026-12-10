//! 【Winc Agent】【多标签页工作区隔离回归测试】验证：
//! 1. 在已有对话标签上点击或切换工作区时，完整保留原会话工作区与消息，并在目标工作区新建独立对话标签；
//! 2. 在空白未发消息的草稿标签上切换工作区时，复用该空白槽位直接绑定目标工作区，不残留幽灵空标签；
//! 3. 恢复跨工作区历史会话与新开其他后端标签不会继承前一个标签的工作区覆写；
//! 4. 侧栏指定工作区新建线程先驻留原标签再绑定新工作区，不覆盖原标签工作区；
//! 5. 编辑器切换不同目录下的活动文件时，已驻留标签切回后仍保持自身原工作区；
//! 6. Windows 长路径前缀、正反斜杠与盘符大小写差异在工作区路径匹配中保持一致。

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
fn switching_workspace_on_active_conversation_opens_new_tab_and_preserves_existing_tabs() {
    let ws_a = make_ws_dir("agent-v16-ws-a");
    let ws_b = make_ws_dir("agent-v16-ws-b");
    let ws_c = make_ws_dir("agent-v16-ws-c");

    // 1. Tab 1 在工作区 A 启动并拥有真实对话消息
    let mut app = app_with(&ws_a, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.transcript.session_id = Some("sess-a".into());
    app.agent.transcript.title = Some("标签 A".into());
    app.agent
        .transcript
        .push_user("在工作区 A 排查问题".into(), Vec::new());
    let tab1_key = app.agent.active_tab_key.clone();
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()));

    // 2. 在工作区 B 上开启 Tab 2（AGY 后端）并写入对话消息，验证两标签各自拥有独立目录
    app.switch_agent_backend_tab_offline(
        "agy",
        Some("sess-b".into()),
        Some(ws_b.to_string_lossy().into_owned()),
    );
    app.agent.transcript.session_id = Some("sess-b".into());
    app.agent.transcript.title = Some("标签 B".into());
    app.agent
        .transcript
        .push_user("在工作区 B 修改代码".into(), Vec::new());
    let tab2_key = app.agent.active_tab_key.clone();
    assert_ne!(tab1_key, tab2_key);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_b.to_string_lossy()),
        "Tab 2 应绑定自身工作区 B，实际={}",
        app.agent_cwd()
    );

    // 3. 在已有会话的 Tab 2 上切换至工作区 C：不得篡改 Tab 2 的工作区，而应在 C 新建 Tab 3
    app.switch_agent_workspace(ws_c.clone());
    let tab3_key = app.agent.active_tab_key.clone();
    assert_ne!(tab3_key, tab2_key, "已有会话上切换工作区必须新建独立标签");
    assert_ne!(tab3_key, tab1_key);
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_c.to_string_lossy()));
    assert!(
        app.agent.transcript.entries.is_empty(),
        "新建的 Tab 3 对话流应为空白"
    );
    assert_eq!(
        app.agent_active_workspace_name().as_deref(),
        ws_c.file_name().and_then(|n| n.to_str())
    );

    let open_tabs = app.agent_open_tabs();
    let row1 = open_tabs
        .iter()
        .find(|t| t.tab_key.as_deref() == Some(tab1_key.as_str()))
        .expect("应保留 Tab 1");
    let row2 = open_tabs
        .iter()
        .find(|t| t.tab_key.as_deref() == Some(tab2_key.as_str()))
        .expect("应保留 Tab 2");
    let row3 = open_tabs
        .iter()
        .find(|t| t.tab_key.as_deref() == Some(tab3_key.as_str()))
        .expect("应存在新建的 Tab 3");
    assert!(
        workspace_paths_match(&row1.cwd, &ws_a.to_string_lossy()),
        "后台 Tab 1 工作区仍应为 A，实际={}",
        row1.cwd
    );
    assert!(
        workspace_paths_match(&row2.cwd, &ws_b.to_string_lossy()),
        "原活跃 Tab 2 工作区仍应保持 B，不得被替换为 C，实际={}",
        row2.cwd
    );
    assert_eq!(row2.backend, "agy", "原活跃 Tab 2 所属后端仍应保持 agy");
    assert!(workspace_paths_match(&row3.cwd, &ws_c.to_string_lossy()));

    // 4. 工作区条目列表应同时包含 A、B、C，且仅当前激活 Tab 3 的 C 标记为 active
    let ws_items = app.agent_workspace_items();
    assert!(
        ws_items
            .iter()
            .any(|w| workspace_paths_match(&w.path.to_string_lossy(), &ws_a.to_string_lossy()) && !w.active)
    );
    assert!(
        ws_items
            .iter()
            .any(|w| workspace_paths_match(&w.path.to_string_lossy(), &ws_b.to_string_lossy()) && !w.active)
    );
    assert!(
        ws_items
            .iter()
            .any(|w| workspace_paths_match(&w.path.to_string_lossy(), &ws_c.to_string_lossy()) && w.active)
    );

    // 5. 逐一切回 Tab 1、Tab 2 与 Tab 3，各自工作区与对话内容互不污染
    app.activate_agent_tab_by_key(&tab1_key);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()),
        "切回 Tab 1 后应恢复工作区 A，实际={}",
        app.agent_cwd()
    );
    assert_eq!(app.agent.transcript.entries.len(), 1);
    app.activate_agent_tab_by_key(&tab2_key);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_b.to_string_lossy()),
        "切回 Tab 2 后应保留原工作区 B，实际={}",
        app.agent_cwd()
    );
    assert_eq!(app.agent.transcript.entries.len(), 1);
    app.activate_agent_tab_by_key(&tab3_key);
    assert!(
        workspace_paths_match(&app.agent_cwd(), &ws_c.to_string_lossy()),
        "切回 Tab 3 后应保留工作区 C，实际={}",
        app.agent_cwd()
    );
    assert!(app.agent.transcript.entries.is_empty());

    app.agent.host = None;
    let _ = std::fs::remove_dir_all(&ws_a);
    let _ = std::fs::remove_dir_all(&ws_b);
    let _ = std::fs::remove_dir_all(&ws_c);
}

#[test]
fn composer_workspace_picker_creates_new_session_without_replacing_current_workspace() {
    use crate::app::agent::{AgentHit, AgentModal};

    let ws_a = make_ws_dir("agent-v16-pick-a");
    let ws_b = make_ws_dir("agent-v16-pick-b");
    let ws_c = make_ws_dir("agent-v16-pick-c");
    let ws_d = make_ws_dir("agent-v16-pick-d");

    // 1. Tab 1 在工作区 A 已产生真实对话，并将 ws_b 登记为可选工作区
    let mut app = app_with(&ws_a, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.workspaces.push(ws_b.clone());
    app.agent.transcript.session_id = Some("sess-pick-a".into());
    app.agent.transcript.title = Some("工作区 A 会话".into());
    app.agent
        .transcript
        .push_user("请先检查 A 项目".into(), Vec::new());
    app.agent
        .transcript
        .append_assistant("已完成 A 项目检查");
    let tab1_key = app.agent.active_tab_key.clone();

    // 2. 点击输入框上方工作区胶囊打开浮层，选择工作区 B 确认提交
    app.handle_agent_hit_click(AgentHit::ComposerPickWorkspace, 0.0, 0.0);
    let idx_b = match app.agent.modal.as_ref() {
        Some(AgentModal::Picker(pk)) => pk
            .items
            .iter()
            .position(|it| workspace_paths_match(&it.id, &ws_b.to_string_lossy()))
            .expect("工作区选择器中应包含工作区 B"),
        _ => panic!("点击输入台工作区按钮应打开工作区选择器"),
    };
    app.commit_agent_picker_selection(Some(idx_b));

    // 3. 验证：已在 B 新建 Tab 2（空白对话），同时原 Tab 1 完整保留在 A 且消息不丢失
    let tab2_key = app.agent.active_tab_key.clone();
    assert_ne!(tab2_key, tab1_key, "选择其他工作区应新建会话标签");
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_b.to_string_lossy()));
    assert!(app.agent.transcript.entries.is_empty());
    assert_eq!(app.agent_open_tabs().len(), 2);

    let parked_a = app
        .agent
        .parallel_sessions
        .get(&tab1_key)
        .expect("原会话 Tab 1 应驻留在后台槽位");
    assert!(workspace_paths_match(&parked_a.cwd, &ws_a.to_string_lossy()));
    assert_eq!(parked_a.transcript.entries.len(), 2);

    // 4. 在空白未发消息的 Tab 2 上再次改选工作区 C：应复用空白 Tab 2 而非留下空幽灵标签
    app.switch_agent_workspace(ws_c.clone());
    assert_eq!(
        app.agent.active_tab_key, tab2_key,
        "空白未发送草稿页改切工作区不应产生额外幽灵标签"
    );
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_c.to_string_lossy()));
    assert_eq!(app.agent_open_tabs().len(), 2);

    // 5. 切回 Tab 1（工作区 A），再通过「+ 加入工作区」加入 D 并激活：应保持 Tab 1 为 A，并在 D 新建 Tab 3
    app.activate_agent_tab_by_key(&tab1_key);
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()));
    assert_eq!(app.agent.transcript.entries.len(), 2);

    app.register_agent_workspace(ws_d.clone(), true);
    let tab3_key = app.agent.active_tab_key.clone();
    assert_ne!(tab3_key, tab1_key);
    assert_ne!(tab3_key, tab2_key);
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_d.to_string_lossy()));
    assert!(app.agent.transcript.entries.is_empty());

    // 6. 切回 Tab 1 并点击当前已激活的同名工作区 A：应维持原会话不变，不新建多余空白标签
    app.activate_agent_tab_by_key(&tab1_key);
    let tab_count_before_same = app.agent_open_tabs().len();
    app.handle_agent_hit_click(AgentHit::ComposerPickWorkspace, 0.0, 0.0);
    app.commit_agent_picker_selection(Some(0));
    assert_eq!(app.agent.active_tab_key, tab1_key);
    assert!(workspace_paths_match(&app.agent_cwd(), &ws_a.to_string_lossy()));
    assert_eq!(app.agent.transcript.entries.len(), 2);
    assert_eq!(app.agent_open_tabs().len(), tab_count_before_same);

    app.agent.host = None;
    let _ = std::fs::remove_dir_all(&ws_a);
    let _ = std::fs::remove_dir_all(&ws_b);
    let _ = std::fs::remove_dir_all(&ws_c);
    let _ = std::fs::remove_dir_all(&ws_d);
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

#[test]
fn workspace_picker_scrolls_content_without_switching_selection_and_pins_add_button_at_top() {
    use crate::app::agent::{AgentHit, AgentModal};
    use winc_agent::acp::SessionSummary;

    let ws_root = make_ws_dir("agent-v16-picker-root");
    let mut app = app_with(&ws_root, false);
    app.agent.open = true;
    app.agent.activated = true;

    // 1. 构造 12 个工作区（当前根目录 + 11 个历史会话目录），触发搜索框与可滚动列表
    app.agent.recent_sessions = (1..=11)
        .map(|i| SessionSummary {
            session_id: format!("ws-hist-{i}"),
            cwd: ws_root.join(format!("repo-{i:02}")).to_string_lossy().into_owned(),
            title: format!("历史项目 {i}"),
            updated_at: format!("2026-12-09T05:{i:02}:00Z"),
            backend: "builtin".into(),
            parent_session_id: None,
        })
        .collect();

    app.open_agent_workspace_picker();
    paint(&mut app);

    // 2. 验证「加入工作区」固定位于顶栏（位于搜索框与首个列表项上方），且列表不含底部假条目
    if let Some(AgentModal::Picker(pk)) = app.agent.modal.as_ref() {
        assert_eq!(pk.items.len(), 12, "工作区列表应仅包含真实工作区条目");
        assert_eq!(pk.selected, 0, "默认选中当前激活工作区");
        assert!(
            pk.max_scroll > 50.0,
            "12 个工作区应产生可滚动高度，实际 max_scroll={}",
            pk.max_scroll
        );
    } else {
        panic!("应已打开工作区选择器浮层");
    }

    let add_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerAddWorkspace)
        .expect("工作区浮层顶栏应固定渲染「+ 加入工作区」按钮");
    let search_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerSearchField)
        .expect("超过 6 个工作区时应渲染搜索输入框");
    let first_item_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerItem(0))
        .expect("首项工作区应在初始视口内可见");
    assert!(
        add_rect.bottom() <= search_rect.y + 1.0 && add_rect.bottom() <= first_item_rect.y,
        "「+ 加入工作区」应常驻顶栏而非藏在列表底部: add={add_rect:?}, search={search_rect:?}"
    );
    assert!(AgentHit::PickerAddWorkspace.is_modal_hit());
    assert!(AgentHit::PickerAddWorkspace.is_pointer());
    assert!(AgentHit::PickerAddWorkspace.has_tooltip());
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerItem(11)).is_none(),
        "未滚动时第 12 项应位于视口之外"
    );

    // 3. 在浮层内向下滚动滚轮：应平滑推进内容偏移 scroll 并露出靠后条目，同时保持 selected 不变
    let card = app.hits.agent.modal_card.expect("应记录浮层卡片矩形");
    let wheel_pos = (card.x + card.w / 2.0, first_item_rect.y + 20.0);
    assert!(app.agent_wheel(wheel_pos, 0.0, -140.0, true));
    paint(&mut app);

    let scroll_after_wheel = match app.agent.modal.as_ref() {
        Some(AgentModal::Picker(pk)) => {
            assert_eq!(
                pk.selected, 0,
                "鼠标滚轮应滚动列表内容而非切换选中条目"
            );
            assert!(
                pk.scroll > 100.0,
                "滚轮向下后列表 scroll 应显著递增，实际={}",
                pk.scroll
            );
            pk.scroll
        }
        _ => panic!("滚轮操作不应关闭工作区选择器"),
    };
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerItem(0)).is_none(),
        "向下滚过首行后第 0 项不应再注册在视口热区内"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerItem(9)).is_some(),
        "向下滚动后靠后的工作区条目应进入可见视口"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerAddWorkspace).is_some(),
        "列表滚动后顶栏「+ 加入工作区」按钮仍应保持常驻可见"
    );

    // 4. 拖动右侧滚动条到底部：继续仅更新 scroll 不改动 selected
    let track = app.hits.agent.modal_scrollbar_track;
    assert!(track.h > 20.0, "长列表应绘制可拖拽滚动条");
    let (_, grab) = app
        .agent_modal_scrollbar_at(track.x + 1.0, track.bottom() - 2.0, 12.0)
        .expect("应命中浮层滚动条轨道");
    app.drag_agent_modal_scrollbar(track.bottom() - 2.0, grab);
    paint(&mut app);
    if let Some(AgentModal::Picker(pk)) = app.agent.modal.as_ref() {
        assert_eq!(pk.selected, 0, "拖拽滚动条不应篡改选中条目");
        assert!(
            pk.scroll >= scroll_after_wheel,
            "拖至轨道底部后滚动位置应不小于此前位置"
        );
    }
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerItem(11)).is_some(),
        "拖至滚动条底部后末尾工作区应完整可见"
    );

    // 5. 键盘向下切换选中项时应同步推进 selected 并自动将新选中项滚回视口
    assert!(app.step_agent_modal_cursor(1));
    paint(&mut app);
    if let Some(AgentModal::Picker(pk)) = app.agent.modal.as_ref() {
        assert_eq!(pk.selected, 1, "键盘 ArrowDown 应将选中项从 0 切换至 1");
        assert!(
            pk.scroll <= 38.5,
            "键盘导航后应将第 1 项滚回可见视口顶部附近，实际 scroll={}",
            pk.scroll
        );
    }
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerItem(1)).is_some(),
        "键盘切换至第 1 项后该行应在视口内可见"
    );

    // 6. 搜索无匹配项时顶栏「+ 加入工作区」依然常驻可见，便于直接浏览本地目录
    if let Some(AgentModal::Picker(pk)) = app.agent.modal.as_mut() {
        pk.filter.set_text("no-such-workspace-xyz");
    }
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::PickerAddWorkspace).is_some(),
        "空匹配状态下顶栏「+ 加入工作区」按钮仍应保持可见"
    );

    let _ = std::fs::remove_dir_all(&ws_root);
}
