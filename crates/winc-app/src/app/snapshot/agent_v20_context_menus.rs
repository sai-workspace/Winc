//! 【Winc Agent】【全区域右键上下文菜单回归与视觉测试】覆盖：
//! 1. 顶栏多标签页右键（新建/复制标题与会话 ID/关闭/关闭其他/关闭右侧/关闭全部）与侧栏工作区/对话行右键；
//! 2. 时间线全元素右键（助手回复+代码块复制/引用/插入、用户气泡复制/填入/分叉编辑、工具卡片命令/输出/文件/差异、思考块、错误卡排查、时间线空白区全局展开折叠与 Markdown 导出）；
//! 3. 全部文本输入框（主输入台/侧栏筛选）、托盘工作区胶囊、排队待发条、悬浮 HUD（Goal/Plan）与图片缩略图/内置图片查看器右键菜单及亮暗双主题快照。

use std::path::PathBuf;

use serde_json::json;
use winc_agent::acp::{PlanItem, ThreadGoal, ThreadGoalStatus, ToolDiff};
use winc_agent::transcript::{Entry, EntryKind, ThoughtDisplay};

use super::*;
use crate::app::agent::context_menu::{AgentImageMenuSource, AgentMenuCommand, AgentMenuTarget};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::input::context_menu::{MenuCommand, MenuTarget};

/// 若设置了 `WINC_SNAPSHOT_DIR` 则落盘截图，否则执行离屏绘制核验。
fn shoot_v20(app: &mut App, name: &str) {
    shoot_if_asked(app, name);
}

/// 构造用于右键菜单测试的标准最大化 Agent 应用实例。
fn build_v20_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v20-main".into());
    app.agent.transcript.title = Some("右键菜单验证会话".into());
    (app, dir)
}

#[test]
fn agent_tabs_sidebar_workspaces_and_threads_offer_full_context_menus() {
    use AgentMenuCommand as Cmd;
    use MenuCommand as Global;

    let (mut app, dir) = build_v20_app("agent-v20-tabs-sidebar", false);
    let extra_ws = sample_folder("agent-v20-extra-ws");

    // 1. 构造 3 枚并行标签并登记第 2 个手动工作区
    app.switch_agent_backend_tab_offline("codex", None, None);
    app.agent.transcript.session_id = Some("sess-v20-codex".into());
    app.agent.transcript.title = Some("第二标签".into());
    app.switch_agent_backend_tab_offline("claude", None, None);
    app.agent.transcript.session_id = Some("sess-v20-claude".into());
    app.agent.transcript.title = Some("第三标签".into());
    app.activate_agent_tab_at(0);
    app.register_agent_workspace(extra_ws.clone(), false);
    paint(&mut app);

    // 2. 顶栏第 0 枚标签右键：校验新建、复制标题/ID、终端/路径与批量关闭
    let tab0 = app
        .hits
        .agent
        .hit_rect(AgentHit::AgentTab(0))
        .expect("应渲染第 0 枚 Agent 标签");
    right_click(&mut app, (tab0.x + 20.0, tab0.y + tab0.h / 2.0));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::Agent(AgentMenuTarget::Tab { tab_idx: 0, .. }))
    ));
    let tab_cmds = menu_commands(&app);
    for expected in [
        (Global::Agent(Cmd::NewThread), true),
        (Global::Agent(Cmd::CopyTitle), true),
        (Global::Agent(Cmd::CopySessionId), true),
        (Global::OpenInTerminal, true),
        (Global::Reveal, true),
        (Global::CopyPath, true),
        (Global::Close, true),
        (Global::CloseOthers, true),
        (Global::CloseRight, true),
        (Global::CloseAll, true),
    ] {
        assert!(
            tab_cmds.contains(&expected),
            "标签右键应包含 {expected:?}，实际={tab_cmds:?}"
        );
    }
    shoot_v20(&mut app, "agent-v20-tab-menu-light");

    app.run_menu_command(Global::Agent(Cmd::CopySessionId));
    assert_eq!(app.clipboard.copied.as_deref(), Some("sess-v20-main"));

    // 执行「关闭右侧标签页」后应仅保留第 0 枚标签
    right_click(&mut app, (tab0.x + 20.0, tab0.y + tab0.h / 2.0));
    app.run_menu_command(Global::CloseRight);
    assert_eq!(app.agent_open_tabs().len(), 1, "关闭右侧标签后应只剩 1 枚标签");

    // 3. 侧栏第 2 个手动工作区右键：支持新建/切换/终端/复制路径/移除
    paint(&mut app);
    let ws1 = app
        .hits
        .agent
        .hit_rect(AgentHit::SidebarWorkspaceToggle(1))
        .expect("侧栏应渲染手动添加的第 2 个工作区");
    right_click(&mut app, (ws1.x + 30.0, ws1.y + ws1.h / 2.0));
    let ws_cmds = menu_commands(&app);
    assert!(ws_cmds.contains(&(Global::Agent(Cmd::NewThreadInWorkspace), true)));
    assert!(ws_cmds.contains(&(Global::Agent(Cmd::SwitchWorkspace), true)));
    assert!(ws_cmds.contains(&(Global::Agent(Cmd::RemoveWorkspace), true)));
    app.run_menu_command(Global::Agent(Cmd::RemoveWorkspace));
    assert_eq!(
        app.agent_workspace_items().len(),
        1,
        "移除手动工作区后项目列表应恢复为 1 项"
    );

    // 4. 侧栏对话行右键：支持打开、复制标题/ID、复制路径与关闭
    paint(&mut app);
    let row0 = app
        .hits
        .agent
        .hit_rect(AgentHit::ThreadSelect(0))
        .expect("侧栏应渲染当前打开对话行");
    right_click(&mut app, (row0.x + 24.0, row0.y + row0.h / 2.0));
    let row_cmds = menu_commands(&app);
    assert!(row_cmds.contains(&(Global::Agent(Cmd::OpenThread), true)));
    assert!(row_cmds.contains(&(Global::Agent(Cmd::CopyTitle), true)));
    assert!(row_cmds.contains(&(Global::Close, true)));
    app.run_menu_command(Global::Agent(Cmd::CopyTitle));
    assert_eq!(app.clipboard.copied.as_deref(), Some("右键菜单验证会话"));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&extra_ws);
}

#[test]
fn agent_timeline_elements_and_blank_area_offer_rich_context_menus() {
    use AgentMenuCommand as Cmd;
    use MenuCommand as Global;

    let (mut app, dir) = build_v20_app("agent-v20-timeline", true);
    let t = &mut app.agent.transcript;

    // 1. 注入用户消息、思考、带命令与 Diff 的工具卡片、错误卡片与含代码块的助手回复
    t.push_user("请检查 main.rs 并输出修复代码".into(), Vec::new());
    let user_id = t.entries.last().unwrap().id;

    let thought_id = 2001;
    t.entries.push(Entry {
        id: thought_id,
        text: "先读取 Cargo.toml 与 src/main.rs 核对实现细节。".into(),
        kind: EntryKind::Thought {
            started: std::time::Instant::now(),
            elapsed: Some(std::time::Duration::from_millis(600)),
            display: ThoughtDisplay::Collapsed,
        },
    });

    let tool_id = 2002;
    t.entries.push(Entry {
        id: tool_id,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "call-v20".into(),
            name: "shell".into(),
            title: "cargo test --lib".into(),
            kind: "execute".into(),
            status: "completed".into(),
            raw_input: Some(json!({ "command": "cargo test --lib", "file_path": "src/main.rs" })),
            output: "test result: ok. 12 passed".into(),
            diffs: vec![ToolDiff {
                path: "src/main.rs".into(),
                old_text: "fn main() {}\n".into(),
                new_text: "fn main() { println!(\"ok\"); }\n".into(),
            }],
            images: Vec::new(),
            expanded: true,
            image_collapsed: false,
        },
    });

    let asst_id = 2004;
    let reply_md = "已完成核验，参考如下实现：\n\n```rust\nfn answer() -> i32 { 42 }\n```\n\n可直接复用。";
    t.entries.push(Entry {
        id: asst_id,
        text: reply_md.into(),
        kind: EntryKind::Assistant {
            done_line: None,
        },
    });

    let error_id = 2003;
    t.entries.push(Entry {
        id: error_id,
        text: "HTTP 502 Bad Gateway: upstream timed out".into(),
        kind: EntryKind::Notice { is_error: true },
    });

    app.agent.auto_follow = true;
    app.relayout();
    paint(&mut app);

    // 2. 右键代码块本体：校验复制代码块、插入编辑器、复制完整回复与引用到输入框
    let (code_rect, _) = app
        .hits
        .agent
        .code_block_rects
        .first()
        .copied()
        .expect("应记录助手回复内代码块外框");
    right_click(&mut app, (code_rect.x + 28.0, code_rect.y + code_rect.h - 10.0));
    let code_cmds = menu_commands(&app);
    assert!(code_cmds.contains(&(Global::Agent(Cmd::CopyCodeBlock), true)));
    assert!(code_cmds.contains(&(Global::Agent(Cmd::CopyFullReply), true)));
    assert!(code_cmds.contains(&(Global::Agent(Cmd::QuoteToComposer), true)));
    assert!(code_cmds.contains(&(Global::Agent(Cmd::CopyTranscript), true)));
    shoot_v20(&mut app, "agent-v20-code-menu-dark");

    app.run_menu_command(Global::Agent(Cmd::CopyCodeBlock));
    assert!(
        app.clipboard
            .copied
            .as_deref()
            .is_some_and(|s| s.contains("fn answer() -> i32 { 42 }")),
        "应精确复制代码块源码，实际={:?}",
        app.clipboard.copied
    );

    right_click(&mut app, (code_rect.x + 28.0, code_rect.y + code_rect.h - 10.0));
    app.run_menu_command(Global::Agent(Cmd::QuoteToComposer));
    assert!(
        app.agent.composer.text().starts_with("> "),
        "引用到输入框应生成 Markdown 引用块"
    );

    // 3. 右键报错卡片：支持复制与「发送报错给 Agent 排查」
    let (err_rect, _, _) = app
        .hits
        .agent
        .notice_rects
        .iter()
        .copied()
        .find(|(_, id, _)| *id == error_id)
        .expect("应记录错误卡片外框");
    right_click(&mut app, (err_rect.x + 36.0, err_rect.y + err_rect.h / 2.0));
    let err_cmds = menu_commands(&app);
    assert!(err_cmds.contains(&(Global::Agent(Cmd::CopyNotice), true)));
    assert!(err_cmds.contains(&(Global::Agent(Cmd::AskAgentFixError), true)));
    app.run_menu_command(Global::Agent(Cmd::AskAgentFixError));
    assert!(
        app.agent.composer.text().contains("HTTP 502 Bad Gateway"),
        "点击发送报错排查应将错误文本填入输入框"
    );

    // 4. 右键工具卡片：支持复制命令、复制工具输出与查看差异
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 0.0;
    paint(&mut app);
    let (tool_rect, _) = app
        .hits
        .agent
        .tool_rects
        .iter()
        .copied()
        .find(|(_, id)| *id == tool_id)
        .expect("应记录工具卡片外框");
    right_click(&mut app, (tool_rect.x + 24.0, tool_rect.y + 12.0));
    let tool_cmds = menu_commands(&app);
    assert!(tool_cmds.contains(&(Global::Agent(Cmd::CopyToolInput), true)));
    assert!(tool_cmds.contains(&(Global::Agent(Cmd::CopyToolOutput), true)));
    assert!(tool_cmds.contains(&(Global::Agent(Cmd::OpenToolDiff), true)));
    assert!(tool_cmds.contains(&(Global::Agent(Cmd::AttachFileToComposer), true)));
    app.run_menu_command(Global::Agent(Cmd::CopyToolInput));
    assert_eq!(app.clipboard.copied.as_deref(), Some("cargo test --lib"));

    right_click(&mut app, (tool_rect.x + 24.0, tool_rect.y + 12.0));
    app.run_menu_command(Global::Agent(Cmd::CopyToolOutput));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("test result: ok. 12 passed")
    );

    // 5. 右键用户气泡与思考条
    let user_r = app
        .hits
        .agent
        .hit_rect(AgentHit::UserBubble(user_id))
        .expect("应记录用户气泡热区");
    right_click(&mut app, (user_r.x + 24.0, user_r.y + user_r.h / 2.0));
    let user_cmds = menu_commands(&app);
    assert!(user_cmds.contains(&(Global::Agent(Cmd::CopyUserMessage), true)));
    assert!(user_cmds.contains(&(Global::Agent(Cmd::ReuseToComposer), true)));
    app.run_menu_command(Global::Agent(Cmd::CopyUserMessage));
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("请检查 main.rs 并输出修复代码")
    );

    let thought_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ThoughtToggle(thought_id))
        .expect("应记录思考行热区");
    right_click(&mut app, (thought_r.x + 20.0, thought_r.y + thought_r.h / 2.0));
    app.run_menu_command(Global::Agent(Cmd::CopyThought));
    assert!(
        app.clipboard
            .copied
            .as_deref()
            .is_some_and(|s| s.contains("Cargo.toml"))
    );

    // 6. 右键时间线空白区：校验导出完整 Markdown、展开/折叠全部卡片与自动跟随勾选态
    let tl = app.hits.agent.timeline_rect;
    right_click(&mut app, (tl.x + 12.0, tl.bottom() - 12.0));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::Agent(AgentMenuTarget::TimelineBlank))
    ));
    let blank_cmds = menu_commands(&app);
    assert!(blank_cmds.contains(&(Global::Agent(Cmd::CopyTranscript), true)));
    assert!(blank_cmds.contains(&(Global::Agent(Cmd::ExpandAllCards), true)));
    assert!(blank_cmds.contains(&(Global::Agent(Cmd::CollapseAllCards), true)));
    assert!(blank_cmds.contains(&(Global::Agent(Cmd::ToggleAutoFollow), true)));
    assert_eq!(app.menu_check(Global::Agent(Cmd::ToggleAutoFollow)), Some(false));
    app.run_menu_command(Global::Agent(Cmd::ExpandAllCards));
    assert!(app.agent.expanded_thoughts.contains(&thought_id));

    right_click(&mut app, (tl.x + 12.0, tl.bottom() - 12.0));
    app.run_menu_command(Global::Agent(Cmd::CopyTranscript));
    let exported = app.clipboard.copied.as_deref().unwrap_or("");
    assert!(
        exported.contains("## User") && exported.contains("## Assistant"),
        "导出完整对话应包含标准 Markdown 角色分节：{exported:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn agent_inputs_queue_hud_and_image_viewer_offer_full_context_menus() {
    use AgentMenuCommand as Cmd;
    use MenuCommand as Global;

    let (mut app, dir) = build_v20_app("agent-v20-inputs-hud", false);

    // 1. 先构造排队消息、长程目标、计划与 1x1 PNG 附图，再在主输入框选中部分文本校验右键菜单
    app.agent.busy = true;
    app.send_or_queue_agent_prompt("待发排队任务测试".into(), "待发排队任务测试".into(), Vec::new());
    app.agent.busy = false;
    app.agent.current_goal = Some(ThreadGoal {
        goal_id: "g-v20".into(),
        continuation: Default::default(),
        objective: "验证右键目标 HUD 操作".into(),
        status: ThreadGoalStatus::Active,
        token_budget: None,
        tokens_used: 0,
        time_used_seconds: 5,
        created_at: 0,
        updated_at: 0,
        wake_at: None,
        wake_reason: None,
    });
    app.agent.transcript.update_plan(vec![
        PlanItem {
            content: "完成全部右键菜单".into(),
            status: "completed".into(),
        },
        PlanItem {
            content: "执行全量回归".into(),
            status: "in_progress".into(),
        },
    ]);
    app.agent.composer.set_text("hello context menu");
    app.agent.composer.set_caret(0, false);
    app.agent.composer.set_caret(5, true);
    paint(&mut app);

    let comp_area = app.agent.composer.view.area;
    right_click(&mut app, (comp_area.x + 20.0, comp_area.y + 8.0));
    let comp_cmds = menu_commands(&app);
    for expected in [
        (Global::Agent(Cmd::Undo), true),
        (Global::Agent(Cmd::Redo), true),
        (Global::Cut, true),
        (Global::Copy, true),
        (Global::Paste, true),
        (Global::PastePlain, true),
        (Global::SelectAll, true),
        (Global::Agent(Cmd::ClearInput), true),
        (Global::Agent(Cmd::AttachFile), true),
        (Global::Agent(Cmd::ToggleComposerExpand), true),
    ] {
        assert!(
            comp_cmds.contains(&expected),
            "主输入框右键应包含 {expected:?}，实际={comp_cmds:?}"
        );
    }
    shoot_v20(&mut app, "agent-v20-composer-menu-light");

    // 执行复制不应丢失选区文本，再执行清空验证清空结果
    app.run_menu_command(Global::Copy);
    assert_eq!(app.clipboard.copied.as_deref(), Some("hello"));
    right_click(&mut app, (comp_area.x + 20.0, comp_area.y + 8.0));
    app.run_menu_command(Global::Agent(Cmd::ClearInput));
    assert!(app.agent.composer.text().is_empty(), "清空输入后正文应为空");

    // 2. 输入台顶部工作区胶囊右键
    paint(&mut app);
    let ws_pill = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerPickWorkspace)
        .expect("输入台顶部应渲染工作区胶囊");
    right_click(&mut app, (ws_pill.x + 14.0, ws_pill.y + ws_pill.h / 2.0));
    let ws_cmds = menu_commands(&app);
    assert!(ws_cmds.contains(&(Global::Agent(Cmd::ChooseWorkspace), true)));
    assert!(ws_cmds.contains(&(Global::OpenInTerminal, true)));
    assert!(ws_cmds.contains(&(Global::CopyPath, true)));
    app.overlays.context_menu = None;

    // 3. 排队消息整行右键：撤回到输入框编辑
    let (q_rect, _) = app
        .hits
        .agent
        .queued_rects
        .first()
        .copied()
        .expect("应记录待发排队消息行外框");
    right_click(&mut app, (q_rect.x + 60.0, q_rect.y + q_rect.h / 2.0));
    let q_cmds = menu_commands(&app);
    assert!(q_cmds.contains(&(Global::Agent(Cmd::SteerQueued), true)));
    assert!(q_cmds.contains(&(Global::Agent(Cmd::PopQueuedToComposer), true)));
    assert!(q_cmds.contains(&(Global::Agent(Cmd::CopyQueued), true)));
    app.run_menu_command(Global::Agent(Cmd::PopQueuedToComposer));
    assert!(app.agent.prompt_queue.is_empty());
    assert!(app.agent.composer.text().contains("待发排队任务测试"));

    // 4. 悬浮 HUD（Goal 与 Plan）右键
    let goal_chip = app
        .hits
        .agent
        .hit_rect(AgentHit::PinnedHudTab(3))
        .expect("应渲染目标 HUD 胶囊");
    right_click(&mut app, (goal_chip.x + 12.0, goal_chip.y + goal_chip.h / 2.0));
    let goal_cmds = menu_commands(&app);
    assert!(goal_cmds.contains(&(Global::Agent(Cmd::GoalConfig), true)));
    assert!(goal_cmds.contains(&(Global::Agent(Cmd::GoalPause), true)));
    assert!(goal_cmds.contains(&(Global::Agent(Cmd::CopyGoal), true)));
    app.run_menu_command(Global::Agent(Cmd::CopyGoal));
    assert_eq!(app.clipboard.copied.as_deref(), Some("验证右键目标 HUD 操作"));

    let plan_chip = app
        .hits
        .agent
        .hit_rect(AgentHit::TogglePlan)
        .expect("应渲染计划 HUD 胶囊");
    right_click(&mut app, (plan_chip.x + 12.0, plan_chip.y + plan_chip.h / 2.0));
    app.run_menu_command(Global::Agent(Cmd::CopyPlan));
    let plan_md = app.clipboard.copied.as_deref().unwrap_or("");
    assert!(
        plan_md.contains("- [x] 完成全部右键菜单") && plan_md.contains("- [-] 执行全量回归"),
        "计划清单应导出标准 Markdown 复选格式：{plan_md:?}"
    );

    // 5. 输入台图片缩略图右键 -> 查看原图 -> 内置图片查看器画布右键旋转 90°
    let png_path = dir.join("tiny.png");
    let snap = cpui_render::Snapshot {
        pixels: vec![0x003B_82F6; 64 * 64],
        width: 64,
        height: 64,
    };
    write_png(&png_path, &snap).unwrap();
    app.attach_agent_file_or_image(&png_path);
    paint(&mut app);
    let thumb = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerPreviewImage(0))
        .expect("输入台应渲染粘贴图片缩略图");
    right_click(&mut app, (thumb.x + 10.0, thumb.y + 10.0));
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::Agent(AgentMenuTarget::Image(
            AgentImageMenuSource::Composer(0)
        )))
    ));
    let img_cmds = menu_commands(&app);
    assert!(img_cmds.contains(&(Global::Agent(Cmd::ViewImage), true)));
    assert!(img_cmds.contains(&(Global::CopyImage, true)));
    assert!(img_cmds.contains(&(Global::Agent(Cmd::RemoveImage), true)));
    app.run_menu_command(Global::Agent(Cmd::ViewImage));
    paint(&mut app);

    let stage = match &app.agent.modal {
        Some(AgentModal::ImageViewer(st)) => st.stage_rect,
        _ => panic!("点击查看原图应打开内置图片查看器"),
    };
    right_click(&mut app, (stage.x + stage.w / 2.0, stage.y + stage.h / 2.0));
    let viewer_cmds = menu_commands(&app);
    assert!(viewer_cmds.contains(&(Global::Agent(Cmd::ImageRotateRight), true)));
    assert!(viewer_cmds.contains(&(Global::CopyImage, true)));
    app.run_menu_command(Global::Agent(Cmd::ImageRotateRight));
    if let Some(AgentModal::ImageViewer(st)) = &app.agent.modal {
        assert_eq!(st.rotation_quarters, 1, "右键顺时针旋转 90° 后步数应为 1");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
