//! 【Winc Agent】【Synara 细节打磨回归快照测试】覆盖：
//! - 顶栏与输入台原生悬停提示、上下文环点击反馈、助手回复一键复制；
//! - 展开只读探索组树形连线、8 文件改动汇总卡、长输出折叠提示与 Toast 避让回底键；
//! - 双栏宽屏搜索框聚焦、线程侧栏滚轮滚动与筛选归零；
//! - 窄停靠忙碌流式态、超长 HTTP 400 报错卡片一键复制与暗色选择器滚动条/过滤钳位。

use serde_json::json;
use winc_agent::acp::{ConfigChoice, ConfigOption, ToolDiff};
use winc_agent::transcript::{QuestionAnswer, QuestionRecord, QuestionRecordItem};

use super::*;
use crate::app::Focus;
use crate::app::agent::model_picker::{ModelEntry, ModelPickerState};
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};

/// 辅助函数：打开并稳定展开 Agent 面板（不启动后台真实内核进程）。
fn open_agent_static(app: &mut App) {
    app.agent.open = true;
    app.agent.connecting = false;
    app.agent.grow = None;
    app.relayout();
}

/// 辅助函数：仅当设置了 `WINC_SNAPSHOT_DIR` 环境变量时输出 Retina PNG 截图，否则执行离屏绘制验证。
fn shoot_polish(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        draw(app);
    }
}

#[test]
fn synara_polish_tooltips_reply_copy_read_branches_multi_diff_and_rail_scroll() {
    let dir = sample_folder("agent-synara-polish");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    open_agent_static(&mut app);
    app.agent.maximized = true;

    // 1. 构造 28 条历史会话以验证折叠树展开后左侧线程栏滚轮滚动、滚动条绘制与双栏搜索聚焦
    for i in 0..28 {
        app.agent
            .recent_sessions
            .push(winc_agent::acp::SessionSummary {
                session_id: format!("hist-{i}"),
                cwd: dir.to_string_lossy().into_owned(),
                title: format!("历史重构任务 #{i}：检查多模态图片与线程布局"),
                updated_at: "2026-12-06T05:30:00Z".into(),
                backend: "builtin".into(),
                parent_session_id: None,
            });
    }

    // 2. 配置模型、思考深度、高权限模式与 47% 上下文环
    app.agent.config_options = vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "workbuddy/deepseek-v4.1-flash".into(),
            options: vec![ConfigChoice {
                value: "workbuddy/deepseek-v4.1-flash".into(),
                name: "DeepSeek-V4.1-Flash".into(),
                description: String::new(),
            }],
        },
        ConfigOption {
            id: "thought_level".into(),
            name: "Thought".into(),
            category: "thought_level".into(),
            current_value: "max".into(),
            options: vec![ConfigChoice {
                value: "max".into(),
                name: "Max".into(),
                description: String::new(),
            }],
        },
    ];
    app.agent.current_mode = "yolo".into();
    app.agent.transcript.title = Some("打磨 Synara 桌面工作区体验".into());
    app.agent.transcript.context_used = 47_400;
    app.agent.transcript.context_window = 100_000;

    // 3. 构造完整对话流：用户气泡、展开 ReadGroup 树形连线、8 文件改动卡片、超 14 行输出与助手回复尾栏
    app.agent.transcript.push_user(
        "请检查全部视图并补齐悬停提示、线程滚动与图片安全降采样".into(),
        Vec::new(),
    );
    app.agent
        .transcript
        .append_thought("已核对 ui.rs、sidebar.rs、composer.rs 与 read.rs。");
    let g1 = app.agent.transcript.upsert_tool(
        "rg1".into(),
        Some("read_file".into()),
        Some("读取 crates/winc-app/src/view/agent/composer.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        None,
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "rg2".into(),
        Some("grep".into()),
        Some("检索 Hover::Agent 悬停提示映射".into()),
        Some("search".into()),
        Some("completed".into()),
        None,
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "rg3".into(),
        Some("read_file".into()),
        Some("读取 crates/winc-agent/src/kernel/tools/read.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        None,
        None,
        Vec::new(),
    );
    app.agent.expanded_read_groups.insert(g1);

    let diffs: Vec<ToolDiff> = (0..8)
        .map(|i| ToolDiff {
            path: dir
                .join(format!("src/module_{i}.rs"))
                .to_string_lossy()
                .into_owned(),
            old_text: "fn old() {}\n".into(),
            new_text: "fn new_one() {}\nfn new_two() {}\n".into(),
        })
        .collect();
    let long_output = (1..=18)
        .map(|n| format!("line {n}: test passed ok"))
        .collect::<Vec<_>>()
        .join("\n");
    let edit_id = app.agent.transcript.upsert_tool(
        "ed1".into(),
        Some("edit_file".into()),
        Some("已编辑 8 个文件".into()),
        Some("edit".into()),
        Some("completed".into()),
        None,
        Some(long_output),
        diffs,
    );
    app.agent.expanded_tools.insert(edit_id);

    let reply_md = "已完成全部细节打磨：\n\n- 补齐顶栏、输入台与上下文环原生悬停提示\n- 支持线程侧栏滚轮滚动与助手回复一键复制";
    app.agent.transcript.append_assistant(reply_md);
    if let Some(last) = app.agent.transcript.entries.last_mut()
        && let winc_agent::transcript::EntryKind::Assistant { done_line } = &mut last.kind
    {
        *done_line = Some("15:25 · DeepSeek-V4.1-Flash · 47.4k".into());
    }

    app.relayout();
    shoot_polish(&mut app, "agent-synara-light-full");

    // 4. 验证助手正文支持全选/拖选复制、上下文环悬停提示与点击 Toast
    assert!(app.select_all_agent_assistant_entry());
    assert!(app.copy_agent_text_selection());
    assert!(
        app.clipboard
            .copied
            .as_deref()
            .is_some_and(|s| s.contains("已完成全部细节打磨")),
        "copying selected assistant reply should copy rendered prose: {:?}",
        app.clipboard.copied
    );
    app.clear_agent_text_selection();

    app.pointer.hover = crate::app::Hover::Agent(AgentHit::ComposerContextMeter);
    app.overlays.tooltip.since =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    paint(&mut app);
    {
        let last = app.overlays.tooltip.last.borrow();
        let (_, tip_text, _, _) = last.as_ref().expect("rendered context meter tooltip");
        assert!(tip_text.contains("47.4k"), "got tooltip: {tip_text}");
        assert!(tip_text.contains("47%"), "got tooltip: {tip_text}");
    }
    app.pointer.hover = crate::app::Hover::Agent(AgentHit::HeaderClose);
    paint(&mut app);
    {
        let last = app.overlays.tooltip.last.borrow();
        let (_, tip_text, _, _) = last.as_ref().expect("rendered close tooltip");
        assert!(tip_text.contains("收起 Agent"), "got tooltip: {tip_text}");
    }
    app.pointer.hover = crate::app::Hover::None;
    app.overlays.tooltip.since = None;

    app.handle_agent_hit_click(AgentHit::ComposerContextMeter, 0.0, 0.0);
    match app.agent.modal.as_ref() {
        Some(AgentModal::Context(ctx)) => {
            assert_eq!((ctx.snapshot.used_ratio() * 100.0).round() as u32, 47);
        }
        _ => panic!("点击上下文容量指示器应打开上下文窗口可视化浮层"),
    }
    assert!(app.close_agent_modal());

    // 5. 验证双栏模式下点击搜索框可聚焦，且滚轮滚动与清空筛选复位滚动位置
    let filter_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::SidebarFilterInput)
        .expect("sidebar filter input rect");
    let target = app
        .agent_pointer_target_at(filter_rect.x + 12.0, filter_rect.y + 12.0)
        .expect("pointer target for sidebar filter");
    app.press_agent_target(target, filter_rect.x + 12.0, filter_rect.y + 12.0);
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::SidebarFilter));

    app.handle_agent_hit_click(AgentHit::SidebarShowMore, 0.0, 0.0);
    paint(&mut app);
    assert!(app.agent.thread_list_max_scroll > 0.0);
    let rail = app.hits.agent.thread_list_rect;
    assert!(app.agent_wheel((rail.x + 20.0, rail.y + 20.0), 0.0, -96.0, true));
    assert!(app.agent.thread_list_scroll > 0.0);
    app.step_agent_scroll_glides();

    // 6. 展开本轮 `worked` 折叠条并上翻至顶部，验证展开 ReadGroup 树形连线、顶部滚动分隔线与圆形「↓」回底按钮
    let final_asst_id = app.agent.transcript.entries.last().unwrap().id;
    app.handle_agent_hit_click(AgentHit::TurnWorkToggle(final_asst_id), 0.0, 0.0);
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 0.0;
    shoot_polish(&mut app, "agent-synara-top-branches");
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::HeaderAutoFollow)
    );

    // 7. 切换深色主题核验完整场景（回底视图）
    app.agent.auto_follow = true;
    app.agent.toast = None;
    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_polish(&mut app, "agent-synara-dark-full");

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn synara_narrow_dock_busy_error_copy_and_dark_picker_bounds() {
    let dir = sample_folder("agent-synara-narrow-edge");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    open_agent_static(&mut app);
    app.agent.maximized = false;
    app.agent.width = 340.0;

    // 1. 构造高负载窄停靠场景：长模型名 + Max 深度 + 完全放行 + 96% 警戒环 + 忙碌流式插话 + HTTP 400 报错卡
    app.agent.config_options = vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "workbuddy/deepseek-v4.1-flash".into(),
            options: vec![ConfigChoice {
                value: "workbuddy/deepseek-v4.1-flash".into(),
                name: "DeepSeek-V4.1-Flash".into(),
                description: String::new(),
            }],
        },
        ConfigOption {
            id: "thought_level".into(),
            name: "Thought".into(),
            category: "thought_level".into(),
            current_value: "max".into(),
            options: vec![ConfigChoice {
                value: "max".into(),
                name: "Max".into(),
                description: String::new(),
            }],
        },
    ];
    app.agent.current_mode = "yolo".into();
    app.agent.transcript.title = Some("窄停靠忙碌与报错验证".into());
    app.agent.transcript.context_used = 96_000;
    app.agent.transcript.context_window = 100_000;
    app.agent.busy = true;
    app.agent.composer.set_text("优先修复单元测试失败");

    app.agent
        .transcript
        .push_user("请截取移动端页面并检查布局".into(), Vec::new());
    let err_msg = "HTTP 400: WorkBuddy: Invalid request parameters: the request parameters were rejected by the model provider (HTTP 400, 11133)";
    app.agent.transcript.push_notice(err_msg, true);

    app.relayout();
    shoot_polish(&mut app, "agent-synara-narrow-busy-error");

    // 2. 验证报错卡片自带一键复制与专属悬停提示，且窄停靠下模型选择器保持充足可读宽度
    let notice_copy = app
        .hits
        .agent
        .regions
        .iter()
        .find_map(|(_, h)| matches!(h, AgentHit::NoticeCopy(_)).then_some(*h))
        .expect("error notice copy button");
    app.pointer.hover = crate::app::Hover::Agent(notice_copy);
    app.overlays.tooltip.since =
        Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    paint(&mut app);
    {
        let last = app.overlays.tooltip.last.borrow();
        let (_, tip_text, _, _) = last.as_ref().expect("error copy tooltip");
        assert!(tip_text.contains("复制错误信息"), "got tooltip: {tip_text}");
    }
    app.pointer.hover = crate::app::Hover::None;
    app.overlays.tooltip.since = None;

    app.handle_agent_hit_click(notice_copy, 0.0, 0.0);
    assert_eq!(app.clipboard.copied.as_deref(), Some(err_msg));

    let model_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerPickModel)
        .expect("model picker visible in narrow dock");
    assert!(
        model_rect.w >= 64.0,
        "narrow dock model button too cramped: {}",
        model_rect.w
    );

    // 3. 切换暗色主题验证窄停靠报错卡片、忙碌尾行与 96% 红色警戒环
    app.agent.toast = None;
    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_polish(&mut app, "agent-synara-dark-narrow-error");

    // 4. 验证暗色模型选择器滚动条、过界选中钳位与空匹配提示
    let items: Vec<ModelEntry> = (0..14)
        .map(|i| {
            let label = if i == 3 {
                "Claude-3.7-Sonnet".to_owned()
            } else {
                format!("Provider Model #{i}")
            };
            let id = format!("model-{i}");
            let (maker_key, maker_label) =
                crate::app::agent::model_picker::infer_maker(&id, &label);
            ModelEntry {
                id: id.clone(),
                provider: None,
                model_name: id,
                label,
                detail: format!("provider/model-{i} · 200k context"),
                active: i == 0,
                maker_key,
                maker_label,
                context_short: "200K".into(),
            }
        })
        .collect();
    let mut model_picker = ModelPickerState::new(items, Vec::new());
    model_picker.selected = 2;
    app.agent.modal = Some(AgentModal::ModelPicker(model_picker));
    app.focus = Focus::Agent(crate::app::AgentFocus::Modal);
    shoot_polish(&mut app, "agent-synara-dark-picker");

    if let Some(AgentModal::ModelPicker(p)) = app.agent.modal.as_mut() {
        p.selected = 12;
        p.filter.set_text("claude");
    }
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::PickerItem(0)),
        "clamped filtered picker item must remain visible"
    );

    if let Some(AgentModal::ModelPicker(p)) = app.agent.modal.as_mut() {
        p.filter.set_text("no-match-zzz");
    }
    paint(&mut app);
    assert!(
        !app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| matches!(h, AgentHit::PickerItem(_)))
    );

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn synara_adapted_tool_cards_and_anchored_popovers() {
    let dir = sample_folder("agent-synara-tools-popovers");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    open_agent_static(&mut app);
    app.agent.maximized = true;

    app.agent.config_options = vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "workbuddy/deepseek-v4.1-flash".into(),
            options: (0..10)
                .map(|i| ConfigChoice {
                    value: if i == 0 {
                        "workbuddy/deepseek-v4.1-flash".into()
                    } else {
                        format!("provider/model-{i}")
                    },
                    name: if i == 0 {
                        "DeepSeek-V4.1-Flash".into()
                    } else {
                        format!("Model Option #{i}")
                    },
                    description: format!("200k context · tier {i}"),
                })
                .collect(),
        },
        ConfigOption {
            id: "thought_level".into(),
            name: "Thought".into(),
            category: "thought_level".into(),
            current_value: "max".into(),
            options: vec![
                ConfigChoice {
                    value: "low".into(),
                    name: "Low".into(),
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
    app.agent.modes = vec![
        winc_agent::acp::ModeInfo {
            id: "default".into(),
            name: "默认审批".into(),
            description: "修改与命令需经确认".into(),
        },
        winc_agent::acp::ModeInfo {
            id: "accept-edits".into(),
            name: "自动接受修改".into(),
            description: "自动放行文件编辑".into(),
        },
        winc_agent::acp::ModeInfo {
            id: "plan".into(),
            name: "规划模式".into(),
            description: "仅只读分析并产出方案".into(),
        },
        winc_agent::acp::ModeInfo {
            id: "yolo".into(),
            name: "完全放行".into(),
            description: "直接执行全部工具调用".into(),
        },
    ];
    app.agent.current_mode = "yolo".into();
    app.agent.transcript.title = Some("各工具卡片适配与锚定下拉浮层".into());
    app.agent.transcript.context_used = 36_200;
    app.agent.transcript.context_window = 100_000;

    // 1. 构造全类型工具卡对话流：终端命令、代理提问、子代理、MCP、网页抓取、删除/移动、技能、模式切换与 Jev 路由
    app.agent
        .transcript
        .push_user("请验证全部工具卡片的视觉适配与锚定下拉菜单".into(), Vec::new());

    let cmd_id = app.agent.transcript.upsert_tool(
        "cmd-1".into(),
        Some("run_command".into()),
        Some("运行 winc-agent 单元测试".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(json!({ "command": "cargo test -p winc-agent --lib" })),
        Some("running 132 tests\ntest result: ok. 132 passed; 0 failed".into()),
        Vec::new(),
    );
    app.agent.expanded_tools.insert(cmd_id);

    app.agent.transcript.upsert_tool(
        "cmd-fail".into(),
        Some("bash".into()),
        Some("cargo clippy --all-targets".into()),
        Some("execute".into()),
        Some("failed".into()),
        Some(json!({ "command": "cargo clippy --all-targets" })),
        None,
        Vec::new(),
    );

    let q_id = app.agent.transcript.record_question_answer(QuestionRecord {
        message: "交互确认".into(),
        url: None,
        pending: false,
        cancelled: false,
        items: vec![
            QuestionRecordItem {
                question: "模型与权限选择器采用哪种弹出形态？".into(),
                description: String::new(),
                options: vec!["紧贴按钮锚定浮层".into(), "全局居中模态窗".into()],
                answer: QuestionAnswer::Selected(vec!["紧贴按钮锚定浮层".into()]),
            },
            QuestionRecordItem {
                question: "是否同步适配全部工具卡？".into(),
                description: String::new(),
                options: Vec::new(),
                answer: QuestionAnswer::Boolean(true),
            },
        ],
        raw_output: None,
    });
    assert!(q_id > 0);

    app.agent.transcript.upsert_tool(
        "sub-1".into(),
        Some("invoke_subagent".into()),
        Some("并行核查 view/agent 渲染管线".into()),
        Some("subagent".into()),
        Some("running".into()),
        Some(json!({ "Role": "UI Auditor" })),
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "mcp-1".into(),
        Some("call_mcp_tool".into()),
        Some("search_graph(ToolCardKind)".into()),
        Some("mcp".into()),
        Some("completed".into()),
        Some(json!({ "ServerName": "codebase-memory", "ToolName": "search_graph" })),
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "web-1".into(),
        Some("web_fetch".into()),
        Some("读取 Synara 界面设计规范".into()),
        Some("fetch".into()),
        Some("completed".into()),
        Some(json!({ "url": "https://github.com/Emanuele-web04/synara" })),
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "del-1".into(),
        Some("delete_file".into()),
        Some(format!("{}/src/legacy.rs", dir.to_string_lossy())),
        Some("delete".into()),
        Some("completed".into()),
        None,
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "mv-1".into(),
        Some("move_file".into()),
        Some("tool_card.rs -> tool_cards/diff_card.rs".into()),
        Some("move".into()),
        Some("completed".into()),
        None,
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "skill-1".into(),
        Some("skill".into()),
        Some("加载 design-taste-frontend".into()),
        Some("skill".into()),
        Some("completed".into()),
        None,
        None,
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "jev-1".into(),
        Some("jev_route".into()),
        Some("评估 34 项，无新增命中 (694ms)".into()),
        Some("jev_route".into()),
        Some("completed".into()),
        None,
        None,
        Vec::new(),
    );

    app.relayout();
    shoot_polish(&mut app, "agent-synara-tool-cards-light");

    // 2. 验证锚定下拉浮层（Model 靠输入台模型键上方弹出，宽度紧凑非居中大弹窗）
    app.open_agent_model_picker();
    shoot_polish(&mut app, "agent-synara-popover-model-light");
    let model_card = app.hits.agent.modal_card.expect("anchored model popover");
    let composer_card = app.hits.agent.composer_card.expect("composer card rect");
    assert!(model_card.w <= 580.0 && model_card.w < app.hits.agent.main_area.w);
    assert!(model_card.x >= app.hits.agent.main_area.x && model_card.right() <= app.hits.agent.main_area.right());
    assert!(
        model_card.bottom() <= composer_card.y,
        "model popover should float cleanly above composer card"
    );

    // 3. 验证紧凑权限模式浮层（4 项无搜索框，紧贴左下模式按钮上方弹出）
    app.open_agent_picker(AgentPickerKind::Mode);
    shoot_polish(&mut app, "agent-synara-popover-mode-light");
    let mode_card = app.hits.agent.modal_card.expect("anchored mode popover");
    assert!(mode_card.w <= 280.0, "mode popover too wide: {}", mode_card.w);
    assert!(mode_card.h <= 220.0, "mode popover should auto-size compactly: {}", mode_card.h);

    // 4. 切换暗色主题验证工具卡片矩阵与顶栏下方锚定的会话切换浮层
    let _ = app.close_agent_modal();
    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_polish(&mut app, "agent-synara-tool-cards-dark");

    app.open_agent_picker(AgentPickerKind::Session);
    shoot_polish(&mut app, "agent-synara-popover-session-dark");
    let sess_card = app.hits.agent.modal_card.expect("anchored session popover");
    assert!(sess_card.y < 80.0, "session popover should drop down below header: {}", sess_card.y);

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn welcome_agent_entry_left_dock_and_hide_welcome_panel() {
    let dir = sample_folder("agent-welcome-left-dock");
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);

    // 1. 有打开文件时与 Agent 并排停靠；关闭最后一个编辑器标签后，单独的 Agent 自动铺满工作列（最大）
    open_agent_static(&mut app);
    app.agent.maximized = false;
    app.relayout();
    paint(&mut app);
    assert!(app.layout.editor.w > 200.0);
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::HeaderDockSide),
        "agent header should expose left/right dock side toggle while side-by-side"
    );

    app.close_tab(0);
    assert!(app.editor.active.is_none());
    assert!(
        app.agent_hiding_welcome(),
        "closing the last editor tab should make solo Agent fill the full column automatically"
    );
    assert_eq!(app.layout.editor.w, 0.0);
    assert!((app.layout.agent.w - app.layout.column.w).abs() < 1.0);
    shoot_polish(&mut app, "agent-v4-welcome-hidden");
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::HeaderShowWelcome),
        "agent header should expose restore welcome button while solo full-width"
    );
    assert!(
        !app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::HeaderDockSide),
        "solo full-width Agent should hide dock side toggle"
    );

    // 2. 点击恢复欢迎页后展示欢迎面板 + 左侧停靠切换，验证左停靠与拖拽增宽方向
    app.handle_agent_hit_click(AgentHit::HeaderShowWelcome, 0.0, 0.0);
    assert!(!app.agent_hiding_welcome());
    shoot_polish(&mut app, "agent-v4-welcome-right-dock");
    assert!(
        app.hits
            .start
            .iter()
            .any(|(_, a)| *a == crate::app::StartAction::Command(winc_keymap::Action::ToggleAgent)),
        "welcome menu should expose 打开 Agent entry at top"
    );
    assert!(
        app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| *h == AgentHit::HideWelcomeEditor),
        "empty welcome tab bar should expose 隐藏欢迎页 button when agent is open"
    );
    app.handle_agent_hit_click(AgentHit::HeaderDockSide, 0.0, 0.0);
    assert!(app.agent.dock_left);
    assert!(
        app.layout.agent.x < app.layout.editor.x,
        "agent should be docked on the left of editor: agent={:?}, editor={:?}",
        app.layout.agent,
        app.layout.editor
    );
    let w_before = app.agent.width;
    app.drag_agent_divider(520.0, 480.0, w_before);
    assert!(app.agent.width > w_before, "dragging left-dock divider right should widen agent");
    shoot_polish(&mut app, "agent-v4-left-dock");

    // 3. 再次点击「隐藏欢迎页」回到单独铺满，随后打开文件自动恢复与左侧 Agent 并排显示
    app.handle_agent_hit_click(AgentHit::HideWelcomeEditor, 0.0, 0.0);
    assert!(app.agent_hiding_welcome());
    assert_eq!(app.layout.editor.w, 0.0);

    app.open_path(&file_path);
    app.relayout();
    assert!(!app.agent_hiding_welcome());
    assert!(app.layout.editor.w > 200.0);
    assert!(app.layout.agent.x < app.layout.editor.x);
    shoot_polish(&mut app, "agent-v4-left-dock-with-file");

    std::fs::remove_dir_all(dir).unwrap();
}
