//! Agent 桌面工作区全功能离屏集成与交互快照测试：
//! 覆盖 Cursor 右侧停靠栏、Codex 双栏最大化、侧栏线程切换、`/` `#` `@` 补全、
//! 富文本 Markdown 代码块复制/插入、原生 `DiffView`、`ToolImage` 解码预览、抽屉及 `Ctrl/Cmd+K` 内联编辑。

mod prediction;
mod session_actions;
mod session_sidebar;
mod usage_stats;

use serde_json::json;
use winc_agent::acp::{
    AcpEvent, ConfigChoice, ConfigOption, ElicitationField, ElicitationFieldKind,
    ElicitationOption, ElicitationRequest, ModeInfo, PermissionOption, PermissionRequest,
    PlanItem, ToolDiff, ToolImage, TurnUsage,
};
use winc_agent::completion::CompletionKind;

use super::*;
use crate::app::agent::connect::{ConnectModalState, ProvidersView};
use crate::app::agent::ConnectHit;
use crate::app::agent::modals::{
    ElicitationModalState, GoalModalState, InspectorModalState, PermissionModalState,
    TreeViewerState,
};
use crate::app::agent::{
    AgentHit, AgentModal, AgentPickerKind, DEFAULT_AGENT_WIDTH, QueuedPrompt,
};
use crate::app::Focus;
use crate::field::TextField;
use winc_layout::SidebarView;

fn sample_png_base64() -> String {
    let (w, h) = (16u32, 16u32);
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for _ in 0..h {
        let mut row = Vec::with_capacity(1 + w as usize * 4);
        row.push(0);
        for _ in 0..w {
            row.extend_from_slice(&[0x33, 0x88, 0xEE, 0xFF]);
        }
        raw.extend_from_slice(&row);
    }
    let mut zlib = vec![0x78, 0x01, 0x01];
    let len = raw.len() as u16;
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in &raw {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend_from_slice(&w.to_be_bytes());
    header.extend_from_slice(&h.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &header), (b"IDAT", &zlib), (b"IEND", &Vec::new())] {
        png.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        png.extend_from_slice(&super::crc32(&png[start..]).to_be_bytes());
    }
    winc_agent::encode_base64(&png)
}

fn open_agent_for_test(app: &mut App) {
    app.config.agent_enabled = Some(true);
    app.agent.activated = true;
    app.agent.open = true;
    app.agent.width = DEFAULT_AGENT_WIDTH;
    app.agent.motion = None;
    app.agent.grow = None;
    app.focus = Focus::Agent(crate::app::AgentFocus::Composer);
    app.relayout();
}

#[test]
fn cursor_right_dock_and_codex_maximized_layout_render_cleanly() {
    let dir = sample_folder("agent-layout-dock-max");
    let mut app = app_with(&dir.join("short.rs"), false);
    open_agent_for_test(&mut app);
    shoot_if_asked(&mut app, "agent-dock-hero");

    assert!(app.layout.agent.w >= DEFAULT_AGENT_WIDTH - 1.0);
    assert!(app.layout.agent_divider.w > 0.0);
    assert!(app.layout.editor.w > 0.0);
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::ComposerSubmit)
    );
    let pill_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::HeaderThreadSwitcher)
        .expect("single-session switcher pill rect");
    let close_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::HeaderClose)
        .expect("embedded close button inside single-session pill");
    let new_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::HeaderNewThread)
        .expect("new thread + button rect");
    assert!(
        close_rect.x >= pill_rect.x
            && close_rect.right() <= pill_rect.right()
            && close_rect.right() < new_rect.x,
        "close button should live inside left session pill before +: pill={pill_rect:?}, close={close_rect:?}, new={new_rect:?}"
    );

    // 切换 Codex 双栏宽屏最大化模式并完成排版渲染
    app.agent.maximized = true;
    app.agent.grow = None;
    app.relayout();
    shoot_if_asked(&mut app, "agent-codex-max");

    assert_eq!(app.layout.agent, app.layout.column);
    assert_eq!(app.layout.editor.w, 0.0);
    assert!(app.hits.agent.thread_list_rect.w > 180.0);

    // 拖拽调节停靠宽度后双击分隔条重置默认宽度
    app.agent.maximized = false;
    app.agent.grow = None;
    app.agent.width = 520.0;
    app.relayout();
    paint(&mut app);
    assert!((app.layout.agent.w - 520.0).abs() < 2.0);
    app.agent.width = DEFAULT_AGENT_WIDTH;
    app.relayout();
    assert!((app.layout.agent.w - DEFAULT_AGENT_WIDTH).abs() < 2.0);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn sidebar_agent_view_and_parallel_thread_parking() {
    let dir = sample_folder("agent-sidebar-threads");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.agent_enabled = Some(true);
    app.agent.activated = true;
    app.agent.open = true;
    app.panels.sidebar.visible = true;
    app.set_sidebar_view(SidebarView::Agent);
    app.agent.transcript.session_id = Some("sess-alpha".into());
    app.agent.transcript.title = Some("重构登录鉴权".into());
    app.agent
        .transcript
        .push_user("请优化 Token 校验".into(), Vec::new());
    app.agent.busy = true;
    app.agent.changed_files.push(ToolDiff {
        path: "src/auth.rs".into(),
        old_text: "old".into(),
        new_text: "new".into(),
    });

    // 停驻前台线程并切换到全新会话
    app.park_foreground_thread();
    app.agent.transcript.session_id = Some("sess-beta".into());
    app.agent.transcript.title = Some("排查 CI 失败".into());

    let rows = app.agent_thread_rows();
    assert!(rows.iter().any(|r| r.session_id == "sess-alpha" && r.changed_count == 1));
    assert!(rows.iter().any(|r| r.session_id == "sess-beta" && r.is_active));

    app.relayout();
    shoot_if_asked(&mut app, "agent-sidebar");

    app.agent.sidebar_filter.set_text("alpha");
    let filtered = app.agent_thread_rows();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].session_id, "sess-alpha");

    app.relayout();
    paint(&mut app);
    assert!(app.agent.sidebar_filter.view.area.w > 20.0);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tri_trigger_completion_menu_and_acceptance() {
    let dir = sample_folder("agent-completion-menu");
    let mut app = app_with(&dir.join("short.rs"), false);
    open_agent_for_test(&mut app);

    // 1. `/` 斜杠命令补全
    app.agent.composer.set_text("/");
    app.agent.composer.set_caret(1, false);
    app.on_agent_composer_changed();
    let menu = app.agent.completion_menu.as_ref().expect("command menu");
    assert_eq!(menu.kind, CompletionKind::Command);
    assert!(menu.items.iter().any(|i| i.label == "/connect"));
    shoot_if_asked(&mut app, "agent-completion");
    assert!(app.hits.agent.completion_card.is_some());

    // 2. `@` 工作区文件补全与 Enter/Tab 采纳
    app.agent.composer.set_text("请分析 @short");
    let len = app.agent.composer.text().len();
    app.agent.composer.set_caret(len, false);
    app.on_agent_composer_changed();
    let file_menu = app.agent.completion_menu.as_ref().expect("file menu");
    assert_eq!(file_menu.kind, CompletionKind::File);
    assert!(file_menu.items.iter().any(|i| i.label.contains("short.rs")));
    app.accept_agent_completion();
    assert!(app.agent.composer.text().contains("short.rs"));

    // 3. `#` Skill 触发不崩溃
    app.agent.composer.set_text("#");
    app.agent.composer.set_caret(1, false);
    app.on_agent_composer_changed();
    if let Some(m) = &app.agent.completion_menu {
        assert_eq!(m.kind, CompletionKind::Skill);
    }

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rich_transcript_read_group_diff_view_code_copy_insert_and_png_preview() {
    let dir = sample_folder("agent-rich-transcript");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    open_agent_for_test(&mut app);

    app.agent
        .transcript
        .push_user("请修改 short.rs 并给出说明".into(), Vec::new());
    app.agent.transcript.append_thought("正在阅读相关代码与检查接口。");
    app.agent.transcript.upsert_tool(
        "c1".into(),
        Some("read_file".into()),
        Some("读取 short.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        None,
        Some("fn main() {}".into()),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "c2".into(),
        Some("grep".into()),
        Some("搜索调用点".into()),
        Some("search".into()),
        Some("completed".into()),
        None,
        Some("1 match".into()),
        Vec::new(),
    );
    let diff = ToolDiff {
        path: file_path.to_string_lossy().into_owned(),
        old_text: "old_line\n".into(),
        new_text: "new_line\n".into(),
    };
    app.agent.changed_files.push(diff.clone());
    let edit_entry_id = app.agent.transcript.upsert_tool(
        "c3".into(),
        Some("edit_file".into()),
        Some("编辑 short.rs".into()),
        Some("edit".into()),
        Some("completed".into()),
        Some(json!({"path": "short.rs"})),
        Some("已更新 1 处".into()),
        vec![diff],
    );
    app.agent.transcript.attach_tool_images(
        edit_entry_id,
        vec![ToolImage {
            path: None,
            mime_type: Some("image/png".into()),
            base64_data: Some(sample_png_base64()),
        }],
    );
    app.agent.transcript.latest_plan = vec![
        PlanItem {
            content: "检查文件".into(),
            status: "completed".into(),
        },
        PlanItem {
            content: "验证构建".into(),
            status: "in_progress".into(),
        },
    ];
    app.agent.transcript.append_assistant(
        "已完成改动，示例代码：\n\n```rust\nlet answer = 42;\n```\n",
    );
    app.agent.prompt_queue.push_back(QueuedPrompt {
        text: "继续补充测试".into(),
        display_text: "继续补充测试".into(),
        images: Vec::new(),
        image_chips: Vec::new(),
        pushed_to_transcript: false,
    });

    shoot_if_asked(&mut app, "agent-rich-transcript");

    assert!(app.hits.agent.timeline_rect.h > 40.0);
    assert!(!app.hits.agent.code_blocks.is_empty());
    assert!(!app.hits.agent.tool_diffs.is_empty());
    assert_eq!(app.hits.agent.image_keys.len(), 1);
    assert!(!app.agent.image_cache.is_empty());

    // 测试折叠切换、复制代码、插入编辑器及 DiffView 跳转
    let cid = app.hits.agent.code_blocks[0].0;
    app.handle_agent_hit_click(AgentHit::TogglePlan, 0.0, 0.0);
    assert!(app.agent.plan_expanded);
    app.handle_agent_hit_click(AgentHit::ToggleFilesStrip, 0.0, 0.0);
    assert!(app.agent.files_strip_expanded);
    shoot_if_asked(&mut app, "agent-rich-expanded");

    app.handle_agent_hit_click(AgentHit::CodeCopy(cid), 0.0, 0.0);
    assert_eq!(app.clipboard.copied.as_deref(), Some("let answer = 42;"));

    let before_docs = app.editor.documents.len();
    app.handle_agent_hit_click(AgentHit::CodeInsert(cid), 0.0, 0.0);
    assert!(
        app.editor
            .active()
            .unwrap()
            .text()
            .rope()
            .unwrap()
            .to_string()
            .contains("let answer = 42;")
    );

    app.handle_agent_hit_click(AgentHit::ToolDiffOpen(0), 0.0, 0.0);
    assert_eq!(app.editor.documents.len(), before_docs + 1);
    assert!(app.editor.active().unwrap().diff.is_some());

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn connect_wizard_drawers_modals_and_inline_quick_edit() {
    let dir = sample_folder("agent-modals-inline");
    let mut app = app_with(&dir.join("short.rs"), false);
    open_agent_for_test(&mut app);

    // 1. Permission 与 Elicitation 抽屉渲染与交互
    app.agent.permission = Some(PermissionModalState::new(PermissionRequest {
        rpc_id: json!(1),
        session_id: "s1".into(),
        tool_call_id: "t1".into(),
        title: "运行 cargo test".into(),
        kind: "execute".into(),
        raw_input: None,
        options: vec![
            PermissionOption {
                option_id: "allow".into(),
                name: "允许本次".into(),
                kind: "allow_once".into(),
            },
            PermissionOption {
                option_id: "deny".into(),
                name: "拒绝".into(),
                kind: "reject_once".into(),
            },
        ],
        audit_escalation: None,
    }));
    shoot_if_asked(&mut app, "agent-permission");
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| matches!(h, AgentHit::PermissionOption(0)))
    );
    app.agent.permission = None;

    app.agent.elicitation = Some(ElicitationModalState::new(ElicitationRequest {
        rpc_id: json!(2),
        session_id: "s1".into(),
        elicitation_id: "el1".into(),
        mode: "form".into(),
        message: "选择配置".into(),
        url: None,
        fields: vec![ElicitationField {
            key: "mode".into(),
            title: "选择运行模式".into(),
            description: String::new(),
            required: true,
            kind: ElicitationFieldKind::SingleSelect(vec![ElicitationOption {
                value: "fast".into(),
                label: "快速模式".into(),
                description: String::new(),
            }]),
            other_key: None,
            other_title: String::new(),
        }],
    }));
    paint(&mut app);
    app.elicitation_toggle_option(0);
    assert!(app.agent.elicitation.as_ref().unwrap().selections[0].contains(&0));
    app.agent.elicitation = None;

    // 2. /connect 本地供应商与双路由中心、Picker / Tree / Goal / Inspector 浮层
    let connect_models_path = std::env::temp_dir().join("winc-snapshot-connect-models.json");
    let _ = std::fs::remove_file(&connect_models_path);
    app.agent.modal = Some(AgentModal::Connect(ConnectModalState::from_path(
        connect_models_path,
    )));
    shoot_if_asked(&mut app, "agent-connect");
    assert!(app.hits.agent.modal_card.is_some());
    app.handle_agent_connect_hit(ConnectHit::PickPreset(0), 0.0, 0.0);
    assert!(matches!(
        app.agent.modal,
        Some(AgentModal::Connect(ConnectModalState {
            view: ProvidersView::Editor,
            editor: Some(_),
            ..
        }))
    ));
    app.handle_agent_connect_hit(
        ConnectHit::SelectProtocol(winc_agent::kernel::discovery::ProtocolChoice::OpenAiResponses),
        0.0,
        0.0,
    );
    let _ = AgentHit::Connect(ConnectHit::SaveAndActivate);
    let _ = app.close_agent_modal();

    app.agent.modes = vec![ModeInfo {
        id: "default".into(),
        name: "默认审批".into(),
        description: String::new(),
    }];
    app.open_agent_picker(AgentPickerKind::Mode);
    shoot_if_asked(&mut app, "agent-picker");
    assert!(app.hits.agent.modal_card.is_some());
    let _ = app.close_agent_modal();

    let mut snap_tree = winc_agent::acp::SessionTreeSnapshot {
        session_id: "s1".into(),
        session_title: "t".into(),
        cwd: ".".into(),
        active_leaf_id: None,
        total_entries: 1,
        branch_count: 1,
        nodes: Vec::new(),
    };
    snap_tree.nodes.push(winc_agent::acp::SessionTreeNode {
        id: "root".into(),
        short_id: "root".into(),
        parent_id: None,
        depth: 0,
        kind: winc_agent::acp::SessionTreeNodeKind::Root,
        has_tool_calls: false,
        timestamp: String::new(),
        summary: "对话起点".into(),
        detail_markdown: String::new(),
        user_text: None,
        is_active_leaf: true,
        on_active_path: true,
        child_count: 0,
    });
    app.agent.modal = Some(AgentModal::Tree(TreeViewerState::new(snap_tree)));
    shoot_if_asked(&mut app, "agent-tree");
    let _ = app.close_agent_modal();

    app.agent.modal = Some(AgentModal::Goal(GoalModalState {
        objective: TextField::default(),
        token_budget: TextField::default(),
        max_turns: TextField::default(),
        auto_continue: true,
        focused_field: 0,
    }));
    shoot_if_asked(&mut app, "agent-goal");
    let _ = app.close_agent_modal();

    app.agent.modal = Some(AgentModal::Inspector(InspectorModalState {
        snapshot: winc_agent::acp::SystemPromptSnapshot {
            session_id: "s1".into(),
            model_label: "gpt-4o".into(),
            api_protocol: "openai".into(),
            execution_mode: "default".into(),
            tool_mode: "direct".into(),
            cwd: ".".into(),
            frozen: false,
            instruction_file: None,
            system_prompt: "You are helpful.".into(),
            system_prompt_tokens: 12,
            direct_tools_tokens: 0,
            runtime_contexts: Vec::new(),
            direct_tools: Vec::new(),
            deferred_tools: Vec::new(),
            skills_summary: "0".into(),
        },
        scroll: 0.0,
        show_tools: false,
    }));
    shoot_if_asked(&mut app, "agent-inspector");
    let _ = app.close_agent_modal();

    // 3. Ctrl/Cmd+K 内联编辑浮条
    app.agent.maximized = false;
    app.relayout();
    app.open_agent_inline_edit();
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::InlineEdit));
    shoot_if_asked(&mut app, "agent-inline-edit");
    assert!(app.hits.agent.inline_edit_card.is_some());
    app.close_agent_inline_edit();
    assert_eq!(app.focus, Focus::Editor);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn acp_events_drive_config_usage_and_turn_completion() {
    let dir = sample_folder("agent-acp-events");
    let mut app = app_with(&dir.join("short.rs"), false);
    open_agent_for_test(&mut app);

    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Initialized {
            agent_name: "sai".into(),
            agent_version: "0.2.0".into(),
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionReady {
            session_id: "s-live".into(),
            config_options: vec![ConfigOption {
                id: "model".into(),
                name: "Model".into(),
                category: "model".into(),
                current_value: "openai/gpt-4o".into(),
                options: vec![ConfigChoice {
                    value: "openai/gpt-4o".into(),
                    name: "GPT-4o".into(),
                    description: String::new(),
                }],
            }],
            modes: Vec::new(),
            current_mode: Some("default".into()),
            current_model_name: Some("GPT-4o".into()),
            tier: None,
            is_load: false,
        },
    );
    assert_eq!(app.current_agent_model_label(), "GPT-4o");

    app.agent.busy = true;
    app.agent.in_flight_prompts.push_back(7);
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "s-live".into(),
            update: winc_agent::acp::SessionUpdate::Usage {
                used: 4000,
                size: 100_000,
            },
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 7,
            stop_reason: "end_turn".into(),
            usage: Some(TurnUsage {
                input_tokens: 1000,
                output_tokens: 250,
                cached_read_tokens: 0,
                thought_tokens: 0,
                total_tokens: 1250,
            }),
        },
    );
    assert!(!app.agent.busy);
    assert_eq!(app.agent.transcript.context_used, 4000);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dark_theme_rich_transcript_and_codex_rail_render_cleanly() {
    let dir = sample_folder("agent-dark-theme");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, true);
    open_agent_for_test(&mut app);

    app.agent.transcript.session_id = Some("sess-dark-1".into());
    app.agent.transcript.title = Some("重构渲染管线".into());
    app.agent
        .transcript
        .push_user("请优化代码块渲染并补充长行防遮挡方案".into(), Vec::new());
    app.agent.transcript.append_thought("正在检查 Markdown 缓存与顶栏偏移。");
    app.agent.transcript.upsert_tool(
        "d1".into(),
        Some("read_file".into()),
        Some("读取 markdown.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        None,
        Some("ok".into()),
        Vec::new(),
    );
    let diff = ToolDiff {
        path: file_path.to_string_lossy().into_owned(),
        old_text: "old\n".into(),
        new_text: "new\n".into(),
    };
    app.agent.changed_files.push(diff.clone());
    app.agent.transcript.upsert_tool(
        "d2".into(),
        Some("edit_file".into()),
        Some("更新代码块顶栏样式".into()),
        Some("edit".into()),
        Some("completed".into()),
        None,
        Some("已更新 2 处".into()),
        vec![diff],
    );
    app.agent.transcript.append_assistant(
        "已为代码块增加独立顶栏：\n\n```rust\nlet very_long_identifier_line = compute_header_height(rect.width(), CODE_BLOCK_HEADER_H);\n```\n",
    );
    app.agent.transcript.context_used = 42_000;
    app.agent.transcript.context_window = 128_000;

    shoot_if_asked(&mut app, "agent-dark-dock");
    assert!(!app.hits.agent.code_blocks.is_empty());

    app.agent.maximized = true;
    app.agent.grow = None;
    app.relayout();
    shoot_if_asked(&mut app, "agent-dark-codex");
    assert!(app.hits.agent.thread_list_rect.w > 180.0);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn opening_agent_slide_in_with_window_controls_never_panics() {
    let dir = sample_folder("agent-slide-in-controls");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.agent_enabled = Some(true);
    app.agent.activated = true;
    app.agent.open = true;
    app.agent.width = DEFAULT_AGENT_WIDTH;
    app.relayout();

    // 模拟 Windows/Linux 右上角窗口控制按钮，并在滑入动画各中间宽度帧下直接触发视图绘制
    let win = app.layout.window;
    let controls = cpui_render::Rect::new(win.right() - 128.0, 0.0, 128.0, 36.0);
    for dx in [390.0_f32, 340.0, 260.0, 160.0, 60.0, 0.0] {
        app.relayout();
        app.layout.controls = controls;
        app.layout.agent.x += dx;
        draw(&mut app);
    }

    // 同时验证窄停靠宽度（含右上角窗口按钮）下不发生 clamp 越界
    app.agent.width = 300.0;
    app.relayout();
    app.layout.controls = controls;
    draw(&mut app);

    std::fs::remove_dir_all(dir).unwrap();
}
