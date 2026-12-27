//! 【Winc Agent】【多 ACP 内核并发标签回归测试】覆盖：
//! 1. 在 `builtin` / `codex` / `claude` / `agy` 间切换内核时原有标签全部保活不丢失且顺序稳定；
//! 2. 跨内核标签点击切换精准恢复各自对话流、模型、执行模式与改动文件；
//! 3. 后台非活跃 ACP 内核异步事件（含建连 `SessionReady`、流式更新、回合完成与单内核断连）严格隔离；
//! 4. 关闭当前标签无缝切至相邻其他内核标签，以及亮/暗/窄停靠多内核标签栏视觉回归截图。

use std::path::PathBuf;
use std::sync::Arc;

use winc_agent::acp::{AcpEvent, ConfigChoice, ConfigOption, ModeInfo, SessionUpdate, TurnUsage};

use super::*;
use crate::app::agent::AgentHit;
use crate::app::agent::workspace_mode::WorkspaceAction;

/// 构造单选模型配置项（用于验证跨内核切换时模型名称完整保留）。
fn model_option(value: &str, name: &str) -> ConfigOption {
    ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        category: "model".into(),
        current_value: value.into(),
        options: vec![ConfigChoice {
            value: value.into(),
            name: name.into(),
            description: String::new(),
        }],
    }
}

/// 构造模式列表项。
fn mode_info(id: &str, name: &str) -> ModeInfo {
    ModeInfo {
        id: id.into(),
        name: name.into(),
        description: String::new(),
    }
}

/// 构造离屏多内核标签测试应用实例。
fn build_v4_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.relayout();
    (app, dir)
}

/// 【Winc Agent】【顶栏标签滚动】验证多标签溢出时可横向滚动，且切换标签会自动滚入可见区域。
#[test]
fn header_tabs_scroll_horizontally_when_overflowing() {
    let (mut app, _dir) = build_v4_app("agent-v4-tab-scroll", false);
    app.agent.transcript.session_id = Some("tab-active".into());
    app.agent.transcript.title = Some("当前会话标题".into());
    for i in 0..8 {
        let key = format!("tab-bg-{i}");
        let mut transcript = winc_agent::Transcript::new();
        transcript.session_id = Some(format!("sid-bg-{i}"));
        transcript.title = Some(format!("并行会话标签 #{i} 很长很长的标题"));
        app.agent.parallel_sessions.insert(
            key.clone(),
            crate::app::agent::sessions::ThreadSlot::for_test("builtin", transcript, false),
        );
        app.agent.tab_order.push(key);
    }
    app.agent.maximized = false;
    app.agent.width = 320.0;
    app.relayout();
    paint(&mut app);

    let strip = app.hits.agent.agent_tab_strip;
    assert!(strip.w > 0.0, "header should expose scrollable tab strip");
    assert!(
        app.agent.agent_tabs_max_scroll > 0.0,
        "nine tabs should overflow the narrow strip"
    );
    assert_eq!(app.agent.agent_tabs_scroll, 0.0);

    let (x, y) = (strip.x + strip.w / 2.0, strip.y + strip.h / 2.0);
    app.on_mouse_move(x, y);
    app.on_wheel_event(
        winit::event::MouseScrollDelta::LineDelta(0.0, -1.0),
        winit::event::TouchPhase::Moved,
    );
    paint(&mut app);
    assert!(
        app.agent.agent_tabs_scroll > 0.0,
        "wheel over the tab strip should scroll tabs horizontally"
    );

    let last_key = app
        .ordered_open_tab_keys()
        .last()
        .cloned()
        .expect("open tab keys");
    app.activate_agent_tab_by_key(&last_key);
    paint(&mut app);
    let active_idx = app
        .agent_open_tabs()
        .iter()
        .position(|tab| tab.is_active)
        .expect("active tab");
    assert!(
        app.hits.agent.hit_rect(AgentHit::AgentTab(active_idx)).is_some(),
        "switching to a far tab should scroll it into view"
    );
}

/// 保存多内核标签视觉回归截图（未设 `WINC_SNAPSHOT_DIR` 时仅离屏绘制校验无崩溃）。
fn shoot_v4(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn multi_acp_tabs_survive_backend_switch_and_isolate_background_events() {
    let (mut app, dir) = build_v4_app("agent-v4-multi-acp-tabs", false);

    // 1. 初始化内置内核首个标签（含模型、模式与对话内容）
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Initialized {
            agent_name: "sai-kernel".into(),
            agent_version: "1.0".into(),
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionReady {
            session_id: "b-1".into(),
            config_options: vec![model_option("deepseek-v4.1", "DeepSeek-V4.1")],
            modes: vec![mode_info("default", "询问"), mode_info("yolo", "完全放行")],
            current_mode: Some("yolo".into()),
            current_model_name: Some("DeepSeek-V4.1".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("架构重构方案".into());
    app.agent
        .transcript
        .push_user("梳理内置内核的调度模块".into(), Vec::new());
    app.agent
        .transcript
        .append_assistant("内置内核已完成核心模块梳理。");

    // 2. 切换至 Codex / Claude / AGY，验证所有既有标签完整保留、绝不清空
    app.switch_agent_backend_tab_offline("codex", None, None);
    app.handle_agent_acp_event(
        "codex",
        AcpEvent::SessionReady {
            session_id: "cx-1".into(),
            config_options: vec![model_option("gpt-5.3-codex", "GPT-5.3 Codex")],
            modes: vec![mode_info("full-auto", "自动执行")],
            current_mode: Some("full-auto".into()),
            current_model_name: Some("GPT-5.3 Codex".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("接口联调与单测".into());
    app.agent
        .transcript
        .push_user("帮我补充并发池测试".into(), Vec::new());
    app.agent.busy = true;
    app.agent.in_flight_prompts.push_back(42);
    app.agent.transcript.begin_turn();

    app.switch_agent_backend_tab_offline("claude", None, None);
    app.handle_agent_acp_event(
        "claude",
        AcpEvent::SessionReady {
            session_id: "cl-1".into(),
            config_options: vec![model_option("claude-opus-4", "Claude Opus 4")],
            modes: vec![mode_info("bypassPermissions", "跳过审批")],
            current_mode: Some("bypassPermissions".into()),
            current_model_name: Some("Claude Opus 4".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("安全边界审查".into());

    app.switch_agent_backend_tab_offline("agy", None, None);
    app.handle_agent_acp_event(
        "agy",
        AcpEvent::SessionReady {
            session_id: "ag-1".into(),
            config_options: vec![model_option("gemini-4-neon", "Gemini 4 Neon")],
            modes: vec![mode_info("default", "默认")],
            current_mode: Some("default".into()),
            current_model_name: Some("Gemini 4 Neon".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("桌面 UI 精修".into());

    let tabs = app.agent_open_tabs();
    let backends: Vec<&str> = tabs.iter().map(|t| t.backend.as_str()).collect();
    assert_eq!(
        backends,
        vec!["builtin", "codex", "claude", "agy"],
        "switching ACP backends must preserve all previously open tabs in stable order"
    );
    assert!(tabs[3].is_active);
    assert_eq!(app.active_agent_backend_id(), "agy");

    // 3. 点击顶栏第一个标签切回 builtin，顺序保持不变且完整恢复内置内核会话与模型
    app.handle_agent_hit_click(AgentHit::AgentTab(0), 0.0, 0.0);
    assert_eq!(app.active_agent_backend_id(), "builtin");
    assert_eq!(app.current_agent_model_label(), "DeepSeek-V4.1");
    assert_eq!(app.agent.current_mode, "yolo");
    assert_eq!(
        app.agent.transcript.title.as_deref(),
        Some("架构重构方案")
    );
    let order_after: Vec<String> = app.agent_open_tabs().into_iter().map(|t| t.backend).collect();
    assert_eq!(order_after, vec!["builtin", "codex", "claude", "agy"]);

    // 4. 在 builtin 处于前台时，向后台 codex 投递流式更新与回合结束，验证事件隔离且底栏使用 Codex 模型名
    app.handle_agent_acp_event(
        "codex",
        AcpEvent::Update {
            session_id: "cx-1".into(),
            update: SessionUpdate::AgentMessageChunk("Codex 已在后台完成并发池单元测试。".into()),
        },
    );
    app.handle_agent_acp_event(
        "codex",
        AcpEvent::PromptFinished {
            prompt_id: 42,
            stop_reason: "end_turn".into(),
            usage: Some(TurnUsage {
                input_tokens: 1_200,
                output_tokens: 340,
                cached_read_tokens: 0,
                thought_tokens: 0,
                total_tokens: 1_540,
            }),
        },
    );
    // 前台 builtin 未被污染
    assert_eq!(app.active_agent_backend_id(), "builtin");
    assert_eq!(app.agent.transcript.entries.len(), 2);

    // 再次切换至 codex：复用已有 codex 标签（不新增重复第 5 个标签）且收到完整后台消息与专属模型落款
    app.switch_agent_backend_tab_offline("codex", None, None);
    assert_eq!(app.agent_open_tabs().len(), 4);
    assert_eq!(app.active_agent_backend_id(), "codex");
    assert_eq!(app.current_agent_model_label(), "GPT-5.3 Codex");
    assert!(!app.agent.busy);
    let last_codex = app.agent.transcript.entries.last().expect("codex reply");
    assert!(last_codex.text.contains("Codex 已在后台完成并发池单元测试"));
    match &last_codex.kind {
        winc_agent::transcript::EntryKind::Assistant { done_line } => {
            let line = done_line.as_deref().unwrap_or("");
            assert!(
                line.contains("GPT-5.3 Codex"),
                "background turn footer must use codex's own model label, got: {line}"
            );
        }
        other => panic!("expected assistant entry, got {other:?}"),
    }

    // 5. 亮色与暗色宽屏视觉快照 + 窄停靠 320px 渲染安全验证
    app.handle_agent_hit_click(AgentHit::AgentTab(0), 0.0, 0.0);
    shoot_v4(&mut app, "agent-v4-multi-acp-tabs-light");
    for idx in 0..4 {
        assert!(
            app.hits.agent.hit_rect(AgentHit::AgentTab(idx)).is_some(),
            "header should render clickable tab #{idx}"
        );
    }
    let switcher_r = app
        .hits
        .agent
        .hit_rect(AgentHit::HeaderThreadSwitcher)
        .expect("header should render thread switcher chevron");
    let new_btn_r = app
        .hits
        .agent
        .hit_rect(AgentHit::HeaderNewThread)
        .expect("header should render '+' new thread button on the left");
    // 【Winc Agent】【标签宽度】模式切换不再占用顶栏，新增按钮紧靠右侧留白
    assert!(new_btn_r.x >= switcher_r.right());
    assert!((app.hits.agent.main_area.right() - new_btn_r.right() - 12.0).abs() < 0.5);
    assert!(app.hits.agent.regions.iter().all(|(r, hit)| {
        *hit != AgentHit::Workspace(WorkspaceAction::SwitchMode)
            || r.intersect(app.hits.agent.main_area).w == 0.0
    }));

    app.palette = Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_v4(&mut app, "agent-v4-multi-acp-tabs-dark");

    app.agent.maximized = false;
    app.agent.width = 320.0;
    app.relayout();
    shoot_v4(&mut app, "agent-v4-multi-acp-tabs-narrow");

    // 6. 单后端断连仅影响对应后端标签，其余内核标签保持正常；关闭当前标签无缝切至相邻跨内核标签
    app.handle_agent_acp_event("claude", AcpEvent::Disconnected("claude exited".into()));
    assert_eq!(app.active_agent_backend_id(), "builtin");
    assert_eq!(app.agent_open_tabs().len(), 4);

    app.handle_agent_hit_click(AgentHit::AgentTabClose(0), 0.0, 0.0);
    assert_eq!(app.agent_open_tabs().len(), 3);
    assert_eq!(
        app.active_agent_backend_id(),
        "codex",
        "closing active builtin tab should seamlessly switch to neighbor codex tab"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn connecting_backend_tab_survives_switching_away_before_session_ready() {
    let (mut app, dir) = build_v4_app("agent-v4-connecting-park", false);

    // 1. 先建好 builtin 活跃标签
    app.agent.transcript.session_id = Some("b-ready".into());
    app.agent.transcript.title = Some("主会话".into());

    // 2. 开启正在建连的 claude 标签（尚无 session_id），立刻切回 builtin
    app.switch_agent_backend_tab_offline("claude", Some("cl-hist-99".into()), None);
    assert_eq!(app.active_agent_backend_id(), "claude");
    assert!(app.agent.connecting);
    assert!(app.agent.transcript.session_id.is_none());

    app.handle_agent_hit_click(AgentHit::AgentTab(0), 0.0, 0.0);
    assert_eq!(app.active_agent_backend_id(), "builtin");
    assert_eq!(app.agent_open_tabs().len(), 2);

    // 3. claude 建连完成并在后台回传历史消息与 SessionReady，不得覆盖前台 builtin
    app.handle_agent_acp_event(
        "claude",
        AcpEvent::Update {
            session_id: "cl-hist-99".into(),
            update: SessionUpdate::AgentMessageChunk("已从历史记录恢复的 Claude 上下文".into()),
        },
    );
    app.handle_agent_acp_event(
        "claude",
        AcpEvent::SessionReady {
            session_id: "cl-hist-99".into(),
            config_options: vec![model_option("claude-sonnet-4", "Claude Sonnet 4")],
            modes: vec![mode_info("default", "默认")],
            current_mode: Some("default".into()),
            current_model_name: Some("Claude Sonnet 4".into()),
            tier: None,
            is_load: true,
        },
    );
    assert_eq!(app.active_agent_backend_id(), "builtin");
    assert_eq!(app.agent.transcript.session_id.as_deref(), Some("b-ready"));

    // 4. 切回 claude 标签，确认已就绪且恢复了历史消息与模型
    app.handle_agent_hit_click(AgentHit::AgentTab(1), 0.0, 0.0);
    assert_eq!(app.active_agent_backend_id(), "claude");
    assert!(!app.agent.connecting);
    assert_eq!(
        app.agent.transcript.session_id.as_deref(),
        Some("cl-hist-99")
    );
    assert_eq!(app.current_agent_model_label(), "Claude Sonnet 4");
    assert!(app.agent.transcript.entries.iter().any(|e| {
        e.text.contains("已从历史记录恢复的 Claude 上下文")
    }));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn assistant_reply_removes_copy_icon_and_supports_drag_select_copy() {
    let (mut app, dir) = build_v4_app("agent-v4-reply-select", false);
    app.agent.transcript.session_id = Some("sel-1".into());
    app.agent.transcript.title = Some("拖选复制验证".into());
    app.agent
        .transcript
        .push_user("请给出改造说明与验证步骤".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant(
        "第一段：已移除回复底栏左侧的复制图标，仅保留静谧指标尾栏。\n\n第二段：现在可以在 AI 回复正文、列表与代码块中自由拖动选择文字，并使用 Ctrl/Cmd+C 或右键复制。",
    );
    app.agent.transcript.finish_turn(
        "DeepSeek-V4.1-Flash (Max)",
        "end_turn",
        Some(&TurnUsage {
            input_tokens: 1_200,
            output_tokens: 340,
            cached_read_tokens: 30_200,
            thought_tokens: 0,
            total_tokens: 31_740,
        }),
    );

    paint(&mut app);

    // 1. 确认底栏区域内不再存在任何按钮热区（已移除复制按钮图标）
    let text_box = *app
        .hits
        .agent
        .assistant_boxes
        .first()
        .expect("assistant reply should register selectable text box");
    assert!(
        app.hits
            .agent
            .hit_at(text_box.rect.x + 8.0, text_box.rect.bottom() + 12.0)
            .is_none(),
        "assistant reply footer must not register any copy button hit"
    );

    // 2. 悬停在 AI 回复正文上自动切换为文本 I 形光标
    let start_pt = (text_box.rect.x + 12.0, text_box.rect.y + 10.0);
    let end_pt = (text_box.rect.x + 260.0, text_box.rect.bottom() - 8.0);
    app.on_mouse_move(start_pt.0, start_pt.1);
    assert_eq!(
        app.pointer.cursor_icon,
        winit::window::CursorIcon::Text,
        "hovering selectable AI reply text should display I-beam text cursor"
    );

    // 3. 模拟真实鼠标左键跨段拖选并校验选区文本与快捷键复制
    app.on_mouse_down(winit::event::MouseButton::Left);
    assert_eq!(app.pointer.drag, crate::app::Drag::AgentText);
    app.on_mouse_move(end_pt.0, end_pt.1);
    app.on_mouse_up(winit::event::MouseButton::Left);
    assert_eq!(app.pointer.drag, crate::app::Drag::None);
    assert!(
        app.has_agent_text_selection(),
        "dragging across assistant reply should create non-empty text selection"
    );

    let selected = app
        .agent_selected_text()
        .expect("selected assistant text should be non-empty");
    assert!(
        selected.contains("已移除回复底栏") && selected.contains("第二段"),
        "multi-paragraph drag selection should capture text across both paragraphs, got: {selected:?}"
    );

    // 4. 亮色与暗色选区高亮视觉回归截图
    shoot_v4(&mut app, "agent-v4-reply-selection-light");
    app.palette = Arc::new(winc_theme::DARK.clone());
    app.relayout();
    shoot_v4(&mut app, "agent-v4-reply-selection-dark");

    // 5. 执行 Action::Copy 复制选中内容并校验右键菜单可用
    assert!(app.run_action(winc_keymap::Action::Copy));
    assert_eq!(app.clipboard.copied.as_deref(), Some(selected.as_str()));

    right_click(&mut app, (text_box.rect.x + 40.0, text_box.rect.y + 10.0));
    let cmds = menu_commands(&app);
    assert!(
        cmds.contains(&(crate::app::MenuCommand::Copy, true)),
        "right-clicking selected AI reply should offer enabled Copy command: {cmds:?}"
    );
    app.overlays.context_menu = None;

    // 6. Action::SelectAll 全选整条回复；点击面板空白处清空选区
    assert!(app.run_action(winc_keymap::Action::SelectAll));
    let full = app.agent_selected_text().expect("full reply selected");
    assert!(full.contains("第一段") && full.contains("右键复制"));

    let blank_pt = (app.layout.agent.right() - 12.0, text_box.rect.bottom() + 40.0);
    click(&mut app, blank_pt);
    assert!(
        !app.has_agent_text_selection(),
        "clicking empty area outside assistant text should clear selection"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn multi_kernel_tabs_close_via_real_header_sidebar_picker_and_middle_click() {
    let (mut app, dir) = build_v4_app("agent-v4-multi-kernel-close", false);

    // 1. 构造 4 枚不同内核标签（builtin / codex / claude 已就绪，agy 仍处于建连中无 session_id）
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionReady {
            session_id: "b-close-1".into(),
            config_options: vec![model_option("deepseek-v4", "DeepSeek")],
            modes: vec![mode_info("default", "默认")],
            current_mode: Some("default".into()),
            current_model_name: Some("DeepSeek".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("内置会话".into());

    app.switch_agent_backend_tab_offline("codex", None, None);
    app.handle_agent_acp_event(
        "codex",
        AcpEvent::SessionReady {
            session_id: "cx-close-1".into(),
            config_options: vec![model_option("gpt-5", "GPT-5")],
            modes: vec![mode_info("default", "默认")],
            current_mode: Some("default".into()),
            current_model_name: Some("GPT-5".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("Codex 会话".into());

    app.switch_agent_backend_tab_offline("claude", None, None);
    app.handle_agent_acp_event(
        "claude",
        AcpEvent::SessionReady {
            session_id: "cl-close-1".into(),
            config_options: vec![model_option("claude-sonnet-4", "Claude")],
            modes: vec![mode_info("default", "默认")],
            current_mode: Some("default".into()),
            current_model_name: Some("Claude".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("Claude 会话".into());

    // 第 4 枚标签保持建连中（无 session_id）
    app.switch_agent_backend_tab_offline("agy", None, None);
    assert_eq!(app.agent_open_tabs().len(), 4);
    assert_eq!(app.active_agent_backend_id(), "agy");

    // 2. 默认 440px 停靠宽度下渲染，校验激活的 agy 标签始终可见且 `×` 不被标签主体遮挡
    app.agent.maximized = false;
    app.agent.width = 440.0;
    app.relayout();
    paint(&mut app);
    let agy_close = app
        .hits
        .agent
        .hit_rect(AgentHit::AgentTabClose(3))
        .expect("active agy tab must expose close button even in 440px docked panel");
    let agy_pt = (
        agy_close.x + agy_close.w / 2.0,
        agy_close.y + agy_close.h / 2.0,
    );
    assert_eq!(
        app.hits.agent.hit_at(agy_pt.0, agy_pt.1),
        Some(AgentHit::AgentTabClose(3)),
        "hit_at on header close icon must resolve AgentTabClose rather than parent AgentTab"
    );
    click(&mut app, agy_pt);
    assert_eq!(app.agent_open_tabs().len(), 3);
    assert_eq!(app.active_agent_backend_id(), "claude");

    // 关闭建连中标签后迟到的 SessionReady 不得复活幽灵标签（包括同内核场景）
    app.handle_agent_acp_event(
        "agy",
        AcpEvent::SessionReady {
            session_id: "ag-late-ghost".into(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: None,
            current_model_name: None,
            tier: None,
            is_load: false,
        },
    );
    assert_eq!(app.agent_open_tabs().len(), 3);

    // 3. 悬停非激活标签（codex #1）后点击其 `×` 关闭，再中键点击 builtin #0 关闭
    paint(&mut app);
    let codex_tab = app
        .hits
        .agent
        .hit_rect(AgentHit::AgentTab(1))
        .expect("codex tab visible in header");
    app.on_mouse_move(codex_tab.x + 8.0, codex_tab.y + codex_tab.h / 2.0);
    paint(&mut app);
    let codex_close = app
        .hits
        .agent
        .hit_rect(AgentHit::AgentTabClose(1))
        .expect("hovered inactive codex tab must show close button");
    let codex_pt = (
        codex_close.x + codex_close.w / 2.0,
        codex_close.y + codex_close.h / 2.0,
    );
    assert_eq!(
        app.hits.agent.hit_at(codex_pt.0, codex_pt.1),
        Some(AgentHit::AgentTabClose(1))
    );
    click(&mut app, codex_pt);
    assert_eq!(app.agent_open_tabs().len(), 2);

    paint(&mut app);
    let builtin_tab = app
        .hits
        .agent
        .hit_rect(AgentHit::AgentTab(0))
        .expect("builtin tab visible in header");
    app.on_mouse_move(builtin_tab.x + 10.0, builtin_tab.y + builtin_tab.h / 2.0);
    app.on_mouse_down(winit::event::MouseButton::Middle);
    assert_eq!(app.agent_open_tabs().len(), 1);
    assert_eq!(app.active_agent_backend_id(), "claude");

    // 4. 切回宽屏双栏验证侧栏 `ThreadClose` 与 `/sessions` 下拉 `PickerItemClose` 均不被整行遮挡
    app.switch_agent_backend_tab_offline("builtin", None, None);
    app.switch_agent_backend_tab_offline("codex", None, None);
    assert_eq!(app.agent_open_tabs().len(), 3);

    app.agent.maximized = true;
    app.relayout();
    paint(&mut app);
    let side_close = app
        .hits
        .agent
        .hit_rect(AgentHit::ThreadClose(0))
        .expect("active connecting codex tab must be visible and closeable in sidebar");
    let side_pt = (
        side_close.x + side_close.w / 2.0,
        side_close.y + side_close.h / 2.0,
    );
    assert_eq!(
        app.hits.agent.hit_at(side_pt.0, side_pt.1),
        Some(AgentHit::ThreadClose(0)),
        "hit_at on sidebar close icon must resolve ThreadClose rather than ThreadSelect"
    );
    click(&mut app, side_pt);
    assert_eq!(app.agent_open_tabs().len(), 2);

    app.open_agent_picker(crate::app::agent::AgentPickerKind::Session);
    paint(&mut app);
    let pick_close = app
        .hits
        .agent
        .hit_rect(AgentHit::PickerItemClose(0))
        .expect("open tab in /sessions picker must expose close button");
    let pick_pt = (
        pick_close.x + pick_close.w / 2.0,
        pick_close.y + pick_close.h / 2.0,
    );
    assert_eq!(
        app.hits.agent.hit_at(pick_pt.0, pick_pt.1),
        Some(AgentHit::PickerItemClose(0)),
        "hit_at on session picker close icon must resolve PickerItemClose rather than PickerItem"
    );
    click(&mut app, pick_pt);
    assert_eq!(app.agent_open_tabs().len(), 1);

    // 5. 同内核新建第二个建连中标签并立即关闭后，迟到的 SessionReady 不得复活已关闭标签
    let _ = app.close_agent_modal();
    assert_eq!(app.active_agent_backend_id(), "claude");
    assert_eq!(app.agent.transcript.session_id.as_deref(), Some("cl-close-1"));
    let claude_spec = winc_agent::acp::resolve_acp_spec(Some("claude"), "claude");
    let cwd = app.agent_cwd();
    app.open_new_backend_tab_state(&claude_spec, None, None, &cwd);
    assert_eq!(app.agent_open_tabs().len(), 2);
    app.close_agent_tab_at(1);
    assert_eq!(app.agent_open_tabs().len(), 1);
    app.handle_agent_acp_event(
        "claude",
        AcpEvent::SessionReady {
            session_id: "cl-aborted-new".into(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: None,
            current_model_name: None,
            tier: None,
            is_load: false,
        },
    );
    assert_eq!(
        app.agent_open_tabs().len(),
        1,
        "stale SessionReady from a closed connecting tab on the same backend must not resurrect a tab"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// 【Winc Agent】【会话权限】无参数，验证外部会话不继承旧权限且按配置项刷新菜单，无返回值。
#[test]
fn session_mode_capabilities_are_replaced_on_ready() {
    use crate::app::agent::{AgentModal, AgentPickerKind};
    let mut app = blank_app(false);
    app.agent.open = true;
    app.agent.active_backend = "claude".into();
    app.agent.connecting = true;
    app.agent.preferred_execution_mode = Some("yolo".into());
    app.agent.modes = vec![mode_info("yolo", "Full")];
    app.agent.current_mode = "yolo".into();
    app.handle_agent_acp_event(
        "claude",
        AcpEvent::SessionReady {
            session_id: "external".into(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: None,
            current_model_name: None,
            tier: None,
            is_load: false,
        },
    );
    assert!(app.agent.modes.is_empty());
    app.apply_agent_mode("yolo");
    assert!(app.agent.current_mode.is_empty());
    let mut option = model_option("plan", "Plan");
    option.id = "permissionMode".into();
    option.category = "mode".into();
    app.handle_agent_acp_event("claude", AcpEvent::ConfigUpdated(vec![option]));
    assert_eq!(app.agent.current_mode, "plan");
    app.open_agent_picker(AgentPickerKind::Mode);
    assert!(matches!(&app.agent.modal, Some(AgentModal::Picker(picker))
        if picker.items.len() == 1 && picker.items[0].id == "plan" && picker.items[0].active));
}
