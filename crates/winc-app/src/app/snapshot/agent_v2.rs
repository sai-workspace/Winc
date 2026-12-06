//! 【Winc Agent】【十二项体验升级离屏快照与交互回归测试】覆盖：
//! - 系统提示词审查工作台双标签与多行自动换行元信息胶囊；
//! - 单行可展开思考过程、流光动效与右上角悬浮状态胶囊/详情浮窗；
//! - Shell 语法着色与结构化输出解析、编辑工具内联小 Diff；
//! - Synara 双层嵌套输入台与粘贴图片真实缩略图预览；
//! - 模型浮层顶部 ACP 后端切换栏 + 底部思考强度滑块；
//! - Agent 多标签页条与左侧可折叠项目对话树侧栏。

use serde_json::json;
use winc_agent::acp::{
    ConfigChoice, ConfigOption, PlanItem, SessionSummary, SystemPromptSnapshot, ToolDiff,
    ToolDefinitionSnapshot,
};
use winc_preview::image::Pixels;

use super::*;
use crate::app::agent::ide_bridge::AttachedImage;
use crate::app::agent::modals::InspectorModalState;
use crate::app::agent::sessions::ThreadSlot;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};

/// 打开静态稳定态 Agent 面板（不启动外部后台进程）。
fn open_agent_v2(app: &mut App) {
    app.agent.open = true;
    app.agent.connecting = false;
    app.agent.grow = None;
    app.relayout();
}

/// 仅当设置了 `WINC_SNAPSHOT_DIR` 时输出 Retina PNG 快照，否则执行离屏绘制校验。
fn shoot_v2(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        draw(app);
    }
}

/// 生成一张 48×48 渐变色测试缩略图像素缓冲，用于验证输入框图片真实预览渲染。
fn make_gradient_thumb() -> Pixels {
    let (w, h) = (48u32, 48u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let r = (40 + x * 4).min(255) as u8;
            let g = (110 + y * 3).min(255) as u8;
            let b = 220u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Pixels {
        width: w,
        height: h,
        rgba,
    }
}

#[test]
fn v2_full_workspace_tabs_hud_shell_diff_composer_acp_picker_and_inspector() {
    let dir = sample_folder("agent-v2-full");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    open_agent_v2(&mut app);
    app.agent.maximized = true;
    app.agent.transcript.session_id = Some("tab-active".into());
    app.agent.transcript.title = Some("打磨 Agent 体验".into());

    // 1. 构造 2 个后台并行会话以激活顶栏 Agent 多标签页条
    for (sid, title, busy) in [
        ("tab-bg-1", "重构渲染管线", true),
        ("tab-bg-2", "排查 ACP 模式兼容", false),
    ] {
        let mut tr = winc_agent::Transcript::new();
        tr.session_id = Some(sid.into());
        tr.title = Some(title.into());
        app.agent.parallel_sessions.insert(
            sid.into(),
            ThreadSlot {
                transcript: tr,
                busy,
                background: Default::default(),
                subagents: Default::default(),
                todo_call_ids: Default::default(),
                config_options: Vec::new(),
                modes: Vec::new(),
                current_mode: "default".into(),
                fallback_model_name: String::new(),
                tier: None,
                permission: None,
                elicitation: None,
                prompt_queue: Default::default(),
                pending_prompts: Default::default(),
                current_goal: None,
                changed_files: Vec::new(),
                last_activity: std::time::Instant::now(),
            },
        );
    }

    // 2. 构造当前项目 8 条历史 + 其他项目 2 条历史，验证「项目 -> 文件夹 -> 前 5 条 + 展开更多 + 其他对话 ›」
    let cwd_str = dir.to_string_lossy().into_owned();
    for i in 0..8 {
        app.agent.recent_sessions.push(SessionSummary {
            session_id: format!("ws-hist-{i}"),
            cwd: cwd_str.clone(),
            title: format!("工作区历史任务 #{i}：检查多模态与滚动丝滑度"),
            updated_at: "2026-12-06T07:00:00Z".into(),
            backend: "builtin".into(),
        });
    }
    for i in 0..2 {
        app.agent.recent_sessions.push(SessionSummary {
            session_id: format!("other-hist-{i}"),
            cwd: "/tmp/other-project".into(),
            title: format!("跨仓库会话 #{i}"),
            updated_at: "2026-12-05T10:00:00Z".into(),
            backend: "codex".into(),
        });
    }

    // 3. 配置模型、思考强度档位、上下文环与右上角悬浮状态数据（计划 4/6 + 改动文件）
    app.agent.config_options = vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "workbuddy/deepseek-v4.1-flash".into(),
            options: vec![
                ConfigChoice {
                    value: "workbuddy/deepseek-v4.1-flash".into(),
                    name: "DeepSeek-V4.1-Flash".into(),
                    description: "WorkBuddy · 128k context".into(),
                },
                ConfigChoice {
                    value: "anthropic/claude-opus-4".into(),
                    name: "Claude Opus 4".into(),
                    description: "Anthropic · 200k context".into(),
                },
                ConfigChoice {
                    value: "openai/gpt-5.4".into(),
                    name: "GPT-5.4".into(),
                    description: "OpenAI · 256k context".into(),
                },
            ],
        },
        ConfigOption {
            id: "thought_level".into(),
            name: "Thought".into(),
            category: "thought_level".into(),
            current_value: "high".into(),
            options: vec![
                ConfigChoice {
                    value: "off".into(),
                    name: "Off".into(),
                    description: String::new(),
                },
                ConfigChoice {
                    value: "low".into(),
                    name: "Low".into(),
                    description: String::new(),
                },
                ConfigChoice {
                    value: "medium".into(),
                    name: "Medium".into(),
                    description: String::new(),
                },
                ConfigChoice {
                    value: "high".into(),
                    name: "High".into(),
                    description: String::new(),
                },
                ConfigChoice {
                    value: "max".into(),
                    name: "Max".into(),
                    description: String::new(),
                },
            ],
        },
    ];
    app.agent.current_mode = "yolo".into();
    app.agent.transcript.context_used = 42_000;
    app.agent.transcript.context_window = 100_000;
    app.agent.transcript.latest_plan = vec![
        PlanItem {
            content: "修复跨 ACP 切换 yolo 模式报错".into(),
            status: "completed".into(),
        },
        PlanItem {
            content: "重构鼠标平滑滚动与流光特效".into(),
            status: "completed".into(),
        },
        PlanItem {
            content: "补齐 Shell 着色与编辑卡内联小 Diff".into(),
            status: "in_progress".into(),
        },
        PlanItem {
            content: "完成视觉快照回归审核".into(),
            status: "pending".into(),
        },
    ];
    let sample_diff = ToolDiff {
        path: file_path.to_string_lossy().into_owned(),
        old_text: "fn main() {\n    println!(\"hello\");\n}\n".into(),
        new_text: "fn main() {\n    let mode = \"synara\";\n    println!(\"hello {mode}\");\n}\n".into(),
    };
    app.agent.changed_files = vec![sample_diff.clone()];

    // 4. 构造对话流：单行思考（即使处于 Preview 态也收敛为单行）、Shell 着色命令卡、单文件内联小 Diff 卡
    app.agent
        .transcript
        .push_user("帮我校验命令输出着色、小 Diff 与输入框图片缩略图".into(), Vec::new());
    app.agent
        .transcript
        .append_thought("先检查命令执行结果包装格式，再补齐内联小 Diff 与缩略图。");
    app.agent.transcript.finish_open_thoughts();

    let cmd_id = app.agent.transcript.upsert_tool(
        "shell-color".into(),
        Some("run_command".into()),
        Some("rm -f /tmp/tool_test.txt && test ! -e /tmp/tool_test.txt".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(json!({ "command": "rm -f /tmp/tool_test.txt && test ! -e /tmp/tool_test.txt" })),
        Some(
            "Created At: 2026-12-06T16:27:00+09:00\nCompleted At: 2026-12-06T16:27:01+09:00\nCommand exited with code 0.\n\nCommand output:\ndeleted\n"
                .into(),
        ),
        Vec::new(),
    );
    app.agent.expanded_tools.insert(cmd_id);

    app.agent.transcript.upsert_tool(
        "mini-diff".into(),
        Some("edit_file".into()),
        Some("编辑 short.rs".into()),
        Some("edit".into()),
        Some("completed".into()),
        None,
        None,
        vec![sample_diff],
    );

    // 5. 在输入台附加一张真实渐变缩略图验证 Synara 双层输入台与缩略图预览
    app.agent.attached_images.push(AttachedImage {
        label: "粘贴图片 #1".into(),
        mime_type: "image/png".into(),
        base64_data: String::new(),
        thumb: Some(make_gradient_thumb()),
    });

    app.relayout();
    shoot_v2(&mut app, "agent-v2-workspace-light");

    // 验证多标签、折叠项目树、单行思考和右上角悬浮胶囊全部命中正常
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::AgentTab(1)),
        "multi-tab bar should render background tab"
    );
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::SidebarShowMore),
        "project sidebar should show Show more toggle"
    );
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::TogglePlan),
        "top-right floating HUD should render Plan chip"
    );

    // 6. 展开右上角悬浮状态面板（改动文件视图）
    app.handle_agent_hit_click(AgentHit::ToggleFilesStrip, 0.0, 0.0);
    shoot_v2(&mut app, "agent-v2-hud-popover-light");
    assert!(app.hits.agent.pinned_hud_card.is_some());
    app.agent.pinned_hud_tab = None;
    app.agent.files_strip_expanded = false;

    // 7. 打开集成 ACP 后端切换与思考强度滑块的模型锚定浮层
    app.open_agent_picker(AgentPickerKind::Model);
    shoot_v2(&mut app, "agent-v2-model-acp-hub-light");
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::PickerBackendTab(1)),
        "model picker should include ACP backend tabs"
    );
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::PickerEffortOption(4)),
        "model picker should include integrated effort slider"
    );

    // 8. 切换暗色主题验证完整工作区与模型浮层
    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
    app.relayout();
    shoot_v2(&mut app, "agent-v2-model-acp-hub-dark");
    let _ = app.close_agent_modal();
    shoot_v2(&mut app, "agent-v2-workspace-dark");

    // 9. 验证重构后的 `/system-prompt` 双标签审查工作台（浅色，6 枚长胶囊完整换行不丢「固定前缀 toks」）
    app.palette = std::sync::Arc::new(crate::theme::LIGHT.clone());
    app.agent.modal = Some(AgentModal::Inspector(InspectorModalState {
        snapshot: SystemPromptSnapshot {
            session_id: "tab-active".into(),
            model_label: "magpie/workbuddy/deepseek-v4.1-flash".into(),
            api_protocol: "openai-completions".into(),
            execution_mode: "yolo".into(),
            tool_mode: "direct".into(),
            cwd: cwd_str.clone(),
            frozen: false,
            instruction_file: None,
            system_prompt: "You are an expert coding assistant operating inside sai (built-in kernel).\nAvailable tools: read, write, edit, apply_patch, bash.\nGuidelines:\n- Inspect files before editing.\n- Keep changes surgical and verified.".into(),
            system_prompt_tokens: 1840,
            runtime_contexts: Vec::new(),
            direct_tools: vec![ToolDefinitionSnapshot {
                name: "edit_file".into(),
                namespace: "fs".into(),
                description: "Apply targeted edit to an existing file".into(),
                parameters_json: "{}".into(),
                estimated_tokens: 240,
                direct: true,
                unlocked: true,
            }],
            direct_tools_tokens: 2392,
            deferred_tools: vec![ToolDefinitionSnapshot {
                name: "search_graph".into(),
                namespace: "mcp".into(),
                description: "Query codebase knowledge graph".into(),
                parameters_json: "{}".into(),
                estimated_tokens: 180,
                direct: false,
                unlocked: false,
            }],
            skills_summary: "共 40 (索引 16 · 仅名 22 · 内置 2)".into(),
        },
        show_tools: false,
        scroll: 0.0,
    }));
    app.relayout();
    shoot_v2(&mut app, "agent-v2-inspector-light");
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::InspectorCopy)
    );

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn narrow_dock_and_slide_in_with_multi_tabs_and_non_ascii_shell_never_panics() {
    let dir = sample_folder("agent-v2-narrow-crash-guard");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    app.agent.open = true;
    app.agent.maximized = false;
    app.agent.connecting = false;
    app.agent.grow = None;

    // 1. 构造 3 个并行打开的 Agent 标签（复现窄停靠 / 滑入动画帧中 header 多标签 clamp 越界）
    app.agent.transcript.session_id = Some("tab-main".into());
    app.agent.transcript.title = Some("主会话标签页标题".into());
    for (sid, title) in [("tab-b", "后台并行任务 B"), ("tab-c", "后台并行任务 C")] {
        let mut tr = winc_agent::Transcript::new();
        tr.session_id = Some(sid.into());
        tr.title = Some(title.into());
        app.agent.parallel_sessions.insert(
            sid.into(),
            crate::app::agent::sessions::ThreadSlot {
                transcript: tr,
                busy: sid == "tab-c",
                background: Default::default(),
                subagents: Default::default(),
                todo_call_ids: Default::default(),
                config_options: Vec::new(),
                modes: Vec::new(),
                current_mode: "default".into(),
                fallback_model_name: String::new(),
                tier: None,
                permission: None,
                elicitation: None,
                prompt_queue: Default::default(),
                pending_prompts: Default::default(),
                current_goal: None,
                changed_files: Vec::new(),
                last_activity: std::time::Instant::now(),
            },
        );
    }

    // 2. 注入含中文路径与非 ASCII 字符的 Shell 工具卡片及用户气泡
    app.agent
        .transcript
        .push_user("测试窄停靠与中文命令着色".into(), Vec::new());
    let cid = app.agent.transcript.upsert_tool(
        "sh-utf8".into(),
        Some("bash".into()),
        Some("ls -la /tmp/中文目录 && echo \"测试完成\"".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(json!({"command": "ls -la /tmp/中文目录 && echo \"测试完成\""})),
        Some("Command exited with code 0.\n\nCommand output:\n测试完成".into()),
        Vec::new(),
    );
    app.agent.transcript.set_entry_expanded(cid, true);

    // 3. 扫描极窄滑入宽度、滑入平移偏移与常规停靠宽度（含系统窗口按钮），确认零 panic
    let win = app.layout.window;
    let controls = cpui_render::Rect::new(win.right() - 108.0, 0.0, 108.0, 38.0);
    for dock_w in [40.0_f32, 120.0, 260.0, 340.0, 380.0, 420.0, 480.0] {
        app.agent.width = dock_w;
        app.relayout();
        app.layout.controls = controls;
        paint(&mut app);
    }
    for dx in [390.0_f32, 320.0, 240.0, 160.0, 80.0, 0.0] {
        app.agent.width = 440.0;
        app.relayout();
        app.layout.controls = controls;
        app.layout.agent.x += dx;
        paint(&mut app);
    }

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn v3_output_expand_minimal_diff_plan_delta_thought_preview_workspaces_and_scoped_tree() {
    let dir = sample_folder("agent-v3-polish");
    let extra_ws = dir.join("second-repo");
    std::fs::create_dir_all(&extra_ws).unwrap();
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    app.agent.open = true;
    app.agent.maximized = true;
    app.agent.connecting = false;
    app.agent.grow = None;

    // 1. 注册第二个工作区验证侧栏「项目」多工作区折叠树与 `+` 添加按钮
    app.register_agent_workspace(extra_ws.clone(), false);
    app.agent.transcript.session_id = Some("v3-main".into());
    app.agent.transcript.title = Some("打磨交互细节".into());

    // 2. 注入带正文的思考条目（校验单行内联预览）、相邻增量 Plan 更新、30 行 Shell 输出（含 -flag）与单文件精简 Diff
    app.agent
        .transcript
        .push_user("测试长输出展开、极简 Diff、增量计划与工作区切换".into(), Vec::new());
    app.agent.transcript.append_thought(
        "先检查 tsconfig.json 与 smart-search 帮助输出，再验证树形分支折叠逻辑。\n第二行详细推导内容。",
    );
    app.agent.transcript.update_plan(vec![
        PlanItem {
            content: "测试文件类内置工具".into(),
            status: "pending".into(),
        },
        PlanItem {
            content: "测试 shell 与后台任务".into(),
            status: "pending".into(),
        },
        PlanItem {
            content: "测试交互工具 ask_user".into(),
            status: "pending".into(),
        },
    ]);
    app.agent.transcript.update_plan(vec![
        PlanItem {
            content: "测试文件类内置工具".into(),
            status: "completed".into(),
        },
        PlanItem {
            content: "测试 shell 与后台任务".into(),
            status: "in_progress".into(),
        },
        PlanItem {
            content: "测试交互工具 ask_user".into(),
            status: "pending".into(),
        },
    ]);

    let long_out = (1..=30)
        .map(|i| {
            if i == 6 {
                "-semantic,sciverse-read,sv-read,context7-docs".to_owned()
            } else {
                format!("line {i:02}: smart-search output payload item")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let sh_id = app.agent.transcript.upsert_tool(
        "sh-long".into(),
        Some("bash".into()),
        Some("echo \"help\"\nsmart-search --help".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(json!({"command": "echo \"help\"\nsmart-search --help"})),
        Some(format!("Command exited with code 0.\n\nCommand output:\n{long_out}")),
        Vec::new(),
    );
    app.agent.transcript.set_entry_expanded(sh_id, true);

    let edit_diff = ToolDiff {
        path: file_path.to_string_lossy().into_owned(),
        old_text: "fn main() {\n    println!(\"old\");\n}\n".into(),
        new_text: "fn main() {\n    let mode = \"clean\";\n    println!(\"{mode}\");\n}\n".into(),
    };
    app.agent.transcript.upsert_tool(
        "ed-single".into(),
        Some("edit_file".into()),
        Some(file_path.to_string_lossy().into_owned()),
        Some("edit".into()),
        Some("completed".into()),
        None,
        None,
        vec![edit_diff],
    );

    app.relayout();
    shoot_v2(&mut app, "agent-v3-workspace-light");

    // 3. 验证长输出可点击展开按钮、侧栏添加工作区按钮与输入台工作区切换按钮均已命中注册
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::ToolOutputExpand(sh_id)),
        "long shell output should expose clickable expand row"
    );
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::SidebarAddWorkspace),
        "sidebar should expose add workspace button"
    );
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::ComposerPickWorkspace),
        "composer tray should expose clickable workspace picker"
    );

    // 4. 点击展开全部 30 行输出并验证状态生效
    app.handle_agent_hit_click(AgentHit::ToolOutputExpand(sh_id), 0.0, 0.0);
    assert!(app.agent.expanded_full_outputs.contains(&sh_id));
    paint(&mut app);

    // 5. 点击输入台工作区胶囊弹出锚定切换器
    app.handle_agent_hit_click(AgentHit::ComposerPickWorkspace, 0.0, 0.0);
    shoot_v2(&mut app, "agent-v3-workspace-picker-light");
    let _ = app.close_agent_modal();

    // 6. 打开局部锚定 `/tree`（28 节点含大量工具节点），验证默认隐藏工具、点击分组展开与滚动条可点击拖拽
    let mut tree_nodes = vec![winc_agent::acp::SessionTreeNode {
        id: "root".into(),
        short_id: "root".into(),
        parent_id: None,
        depth: 0,
        kind: winc_agent::acp::SessionTreeNodeKind::Root,
        timestamp: String::new(),
        summary: "对话起点".into(),
        detail_markdown: String::new(),
        is_active_leaf: false,
        on_active_path: true,
        child_count: 1,
    }];
    let mut prev_id = "root".to_owned();
    for turn in 0..8 {
        let uid = format!("u-{turn}");
        tree_nodes.push(winc_agent::acp::SessionTreeNode {
            id: uid.clone(),
            short_id: uid.clone(),
            parent_id: Some(prev_id.clone()),
            depth: turn * 4 + 1,
            kind: winc_agent::acp::SessionTreeNodeKind::User,
            timestamp: String::new(),
            summary: format!("用户提问 #{turn}：排查模块细节"),
            detail_markdown: String::new(),
            is_active_leaf: false,
            on_active_path: true,
            child_count: 1,
        });
        let call_id = format!("ac-{turn}");
        tree_nodes.push(winc_agent::acp::SessionTreeNode {
            id: call_id.clone(),
            short_id: call_id.clone(),
            parent_id: Some(uid.clone()),
            depth: turn * 4 + 2,
            kind: winc_agent::acp::SessionTreeNodeKind::Assistant,
            timestamp: String::new(),
            summary: "调用工具: grep, read_file".into(),
            detail_markdown: String::new(),
            is_active_leaf: false,
            on_active_path: true,
            child_count: 1,
        });
        let tool_id = format!("tr-{turn}");
        tree_nodes.push(winc_agent::acp::SessionTreeNode {
            id: tool_id.clone(),
            short_id: tool_id.clone(),
            parent_id: Some(call_id.clone()),
            depth: turn * 4 + 3,
            kind: winc_agent::acp::SessionTreeNodeKind::ToolResult,
            timestamp: String::new(),
            summary: "grep (成功): 命中 4 处".into(),
            detail_markdown: String::new(),
            is_active_leaf: false,
            on_active_path: true,
            child_count: 1,
        });
        let aid = format!("a-{turn}");
        tree_nodes.push(winc_agent::acp::SessionTreeNode {
            id: aid.clone(),
            short_id: aid.clone(),
            parent_id: Some(tool_id.clone()),
            depth: turn * 4 + 4,
            kind: winc_agent::acp::SessionTreeNodeKind::Assistant,
            timestamp: String::new(),
            summary: format!("已完成第 {turn} 轮分析与修复"),
            detail_markdown: String::new(),
            is_active_leaf: turn == 7,
            on_active_path: true,
            child_count: usize::from(turn < 7),
        });
        prev_id = aid;
    }
    let snap = winc_agent::acp::SessionTreeSnapshot {
        session_id: "v3-main".into(),
        session_title: "打磨交互细节".into(),
        cwd: dir.to_string_lossy().into_owned(),
        active_leaf_id: Some("a-7".into()),
        total_entries: tree_nodes.len(),
        branch_count: 1,
        nodes: tree_nodes,
    };
    app.open_agent_tree_modal(snap);
    shoot_v2(&mut app, "agent-v3-tree-scoped-light");

    let (collapsed_len, first_group_idx) = match app.agent.modal.as_ref() {
        Some(AgentModal::Tree(t)) => {
            let rows = t.display_rows();
            let gi = rows
                .iter()
                .position(|r| matches!(r, crate::app::agent::modals::TreeDisplayRow::ToolGroup { .. }))
                .expect("tree should fold tool nodes into a ToolGroup row by default");
            (rows.len(), gi)
        }
        _ => panic!("expected tree modal"),
    };
    assert!(
        collapsed_len < 33,
        "tool nodes should be collapsed by default (got {collapsed_len})"
    );

    // 验证树卡片严格位于 main_area 内（非全屏全局浮窗）且滚动条可点击拖拽
    let card = app.hits.agent.modal_card.expect("tree modal card rect");
    assert!(
        card.x >= app.hits.agent.main_area.x,
        "tree popover should be scoped inside main_area"
    );
    let track = app.hits.agent.modal_scrollbar_track;
    assert!(track.h > 20.0, "tree modal should register clickable scrollbar track");
    let sb = app
        .agent_modal_scrollbar_at(track.x + 1.0, track.y + 4.0, 12.0)
        .expect("clicking tree scrollbar track should hit AgentModal scrollbar");
    assert_eq!(sb.0, crate::layout::Scrollbar::AgentModal);
    app.drag_agent_modal_scrollbar(track.y + 4.0, sb.1);
    if let Some(AgentModal::Tree(t)) = app.agent.modal.as_ref() {
        assert_eq!(t.scroll, 0, "dragging scrollbar to top should jump scroll to 0");
    }

    // 点击折叠工具分组行，验证展开查看组内工具节点
    app.handle_agent_hit_click(AgentHit::TreeItem(first_group_idx), 0.0, 0.0);
    if let Some(AgentModal::Tree(t)) = app.agent.modal.as_ref() {
        assert!(
            t.display_rows().len() > collapsed_len,
            "clicking ToolGroup should expand hidden tool nodes inline"
        );
    }
    shoot_v2(&mut app, "agent-v3-tree-expanded-group-light");

    std::fs::remove_dir_all(dir).unwrap();
}
