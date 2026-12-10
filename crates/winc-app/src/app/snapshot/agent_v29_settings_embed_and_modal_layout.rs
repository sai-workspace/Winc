//! 【Winc Agent】【回归测试】验证「设置 → AI」框架内嵌子页交互、面包屑返回与导航切换，
//! 以及窄停靠栏/宽屏模式下各类 GUI 弹窗与锚定浮层的合理定位与尺寸保护。

use super::*;
use crate::app::agent::codemode_panel::CodeModeHit;
use crate::app::agent::{
    AgentHit, AgentModal, AgentPickerKind, ConnectHit, RouteHubTab, SettingsAgentSubpage,
};
use crate::layout::{Setting, SettingsPage, SettingsPart};
use winc_agent::acp::SystemPromptSnapshot;
use winc_agent::kernel::tools::exposure::ToolMode;

fn rect_center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn build_v29_app(name: &str) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let file_path = dir.join("short.rs");
    let mut app = app_with(&file_path, false);
    app.agent.open = false;
    app.agent.maximized = false;
    app.relayout();
    (app, dir)
}

#[test]
fn settings_ai_subpages_embed_inside_settings_framework_with_back_and_nav() {
    let (mut app, dir) = build_v29_app("agent-v29-settings-embed");

    // 1. 在 Agent 面板未打开的前提下，从「设置 → AI」打开 API 接入路由：应停留在设置卡片内，不强开停靠栏
    app.open_settings();
    app.settings_show_page(SettingsPage::Ai);
    paint(&mut app);

    app.settings_open_menu(Setting::AgentConnect);
    assert!(app.settings.open, "从设置打开 AI 配置时不应关闭设置浮层");
    assert!(
        !app.agent.open,
        "从设置配置 API 路由时不应强行拉起右侧 Agent 停靠栏"
    );
    assert_eq!(
        app.settings_agent_subpage(),
        Some(SettingsAgentSubpage::RouteHub)
    );
    assert!(matches!(app.agent.modal, Some(AgentModal::Connect(_))));

    paint(&mut app);
    let layout = app.settings_layout();
    let embedded_card = app
        .hits
        .agent
        .modal_card
        .expect("设置内嵌子页应注册正文区域为 modal_card");
    assert_eq!(
        embedded_card, layout.body,
        "设置内嵌子页必须严格渲染在设置卡片正文区域 layout.body 内"
    );
    assert!(
        app.hits.agent.settings_back_rects.len() >= 2,
        "标题栏应同时注册返回按钮与可点击 AI 面包屑"
    );

    // 2. 验证标题返回区命中 AgentBack，而正文区域不再穿透命中底层 AI 设置行
    let back_pt = rect_center(app.hits.agent.settings_back_rects[0]);
    assert_eq!(
        app.settings_part_at(back_pt.0, back_pt.1),
        Some(SettingsPart::AgentBack)
    );
    assert_eq!(
        app.settings_part_at(layout.body.x + 80.0, layout.body.y + 80.0),
        None,
        "内嵌子页激活时不应命中底层被遮盖的设置项"
    );

    // 3. 在设置内嵌框架里直接点击「ACP 后端」页签，验证无缝切换且仍保持在设置内嵌态
    let acp_tab = app
        .hits
        .agent
        .hit_rect(AgentHit::Connect(ConnectHit::SwitchRouteTab(RouteHubTab::Acp)))
        .expect("内嵌路由顶栏应绘制 ACP 后端页签");
    click(&mut app, rect_center(acp_tab));
    assert!(app.settings.open);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(SettingsAgentSubpage::RouteHub)
    );
    assert!(matches!(app.agent.modal, Some(AgentModal::AcpConfig(_))));

    // 4. 点击标题栏返回按钮应回到「设置 → AI」且保持设置浮层打开
    paint(&mut app);
    let back_btn = rect_center(app.hits.agent.settings_back_rects[0]);
    click(&mut app, back_btn);
    assert!(app.settings.open, "点击面包屑返回应停留在设置浮层内");
    assert!(app.settings_agent_subpage().is_none());
    assert!(app.agent.modal.is_none());
    assert_eq!(app.focus, Focus::Settings);

    // 5. 进入内嵌 Code Mode 子页，通过真实点击切换模式并关闭子页返回设置列表
    app.settings_open_menu(Setting::AgentCodeMode);
    assert!(app.settings.open);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(SettingsAgentSubpage::CodeMode)
    );
    paint(&mut app);
    let cm_only = app
        .hits
        .agent
        .hit_rect(AgentHit::CodeMode(CodeModeHit::SelectMode(2)))
        .expect("内嵌 Code Mode 子页应绘制 CodeModeOnly 单选项");
    click(&mut app, rect_center(cm_only));
    if let Some(AgentModal::CodeMode(st)) = app.agent.modal.as_ref() {
        assert_eq!(st.mode, ToolMode::CodeModeOnly);
    } else {
        panic!("点击模式项后应保持在 CodeMode 内嵌子页");
    }
    assert!(app.close_agent_modal());
    assert!(app.settings.open, "关闭内嵌子页应返回设置列表而非关闭整个设置");
    assert!(app.settings_agent_subpage().is_none());
    assert_eq!(app.focus, Focus::Settings);

    // 6. 进入内嵌 PromptConfig，点击左侧导航「通用」应平滑退出子页并切换设置页
    app.settings_open_menu(Setting::AgentPromptConfig);
    paint(&mut app);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(SettingsAgentSubpage::PromptConfig)
    );
    let general_pt = settings_point(&app, SettingsPart::Page(SettingsPage::General));
    click(&mut app, general_pt);
    assert!(app.settings.open);
    assert!(app.settings_agent_subpage().is_none());
    assert!(app.agent.modal.is_none());
    assert_eq!(app.settings.selected.page(), SettingsPage::General);

    // 7. 无活跃会话时点击「系统提示词审查」应在设置内展示引导空态，快照到达后就地渲染审查面板
    app.settings_show_page(SettingsPage::Ai);
    app.agent.transcript.session_id = None;
    app.agent.connecting = false;
    app.settings_open_menu(Setting::AgentSystemPrompt);
    paint(&mut app);
    assert!(app.settings.open);
    assert_eq!(
        app.settings_agent_subpage(),
        Some(SettingsAgentSubpage::SystemPrompt)
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::SettingsSubpageStartSession)
            .is_some(),
        "无活跃会话时内嵌系统提示词子页应展示一键启动会话按钮"
    );
    app.open_agent_system_prompt_modal(SystemPromptSnapshot {
        session_id: "embed-s1".into(),
        model_label: "deepseek-chat".into(),
        api_protocol: "openai-completions".into(),
        execution_mode: "default".into(),
        tool_mode: "Direct".into(),
        cwd: dir.to_string_lossy().into_owned(),
        frozen: true,
        instruction_file: None,
        system_prompt: "You are a helpful assistant.".into(),
        system_prompt_tokens: 120,
        direct_tools_tokens: 0,
        runtime_contexts: Vec::new(),
        direct_tools: Vec::new(),
        deferred_tools: Vec::new(),
        skills_summary: String::new(),
    });
    paint(&mut app);
    assert!(app.settings.open);
    assert!(matches!(app.agent.modal, Some(AgentModal::Inspector(_))));
    assert_eq!(app.hits.agent.modal_card, Some(app.settings_layout().body));

    // 8. 点击设置关闭按钮应同时清理内嵌子页状态
    let close_pt = settings_point(&app, SettingsPart::Close);
    click(&mut app, close_pt);
    assert!(!app.settings.open);
    assert!(app.settings_agent_subpage().is_none());
    assert!(app.agent.modal.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn narrow_dock_dialogs_avoid_crushing_and_context_aligns_with_dock_side() {
    let (mut app, dir) = build_v29_app("agent-v29-narrow-dock-placement");
    let models_path = dir.join("models.json");

    // 1. 打开窄右侧停靠栏（420px），编辑区保留在左侧
    app.agent.open = true;
    app.agent.maximized = false;
    app.agent.dock_left = false;
    app.agent.width = 420.0;
    app.relayout();
    paint(&mut app);

    let win = app.layout.window;
    let main = app.hits.agent.main_area;
    assert!(
        main.w <= 430.0,
        "预期处于窄停靠栏状态，实际 main_area.w={}",
        main.w
    );

    // 2. 宽对话框（Connect / CodeMode / Memory）在窄停靠栏下自动提升至主窗口光学居中，绝不挤压至 ~396px
    app.open_agent_connect_modal_with_path(models_path.clone());
    paint(&mut app);
    let connect_card = app.hits.agent.modal_card.expect("Connect 卡片矩形");
    assert!(
        connect_card.w >= 620.0,
        "窄停靠栏下 Connect 弹窗不应被挤压，实际宽度 {}",
        connect_card.w
    );
    let win_cx = win.x + win.w / 2.0;
    let card_cx = connect_card.x + connect_card.w / 2.0;
    assert!(
        (card_cx - win_cx).abs() <= 2.0,
        "窄停靠栏下 Connect 弹窗应水平居中于主窗口 (card_cx={card_cx}, win_cx={win_cx})"
    );
    let _ = app.close_agent_modal();

    app.open_agent_codemode_modal_with_path(models_path);
    paint(&mut app);
    let cm_card = app.hits.agent.modal_card.expect("CodeMode 卡片矩形");
    assert!(
        cm_card.w >= 540.0,
        "窄停靠栏下 CodeMode 弹窗不应被挤压，实际宽度 {}",
        cm_card.w
    );
    let _ = app.close_agent_modal();

    app.open_agent_memory_modal();
    paint(&mut app);
    let mem_card = app.hits.agent.modal_card.expect("Memory 卡片矩形");
    assert!(
        mem_card.w >= 720.0,
        "窄停靠栏下双栏 Memory 弹窗应保持完整宽度，实际宽度 {}",
        mem_card.w
    );
    let _ = app.close_agent_modal();

    // 3. 上下文窗口在右侧窄停靠栏下保持贴近输入台正上方，并沿右侧外沿向左舒展至可读宽度
    app.open_agent_context_window();
    paint(&mut app);
    let ctx_right = app.hits.agent.modal_card.expect("Context 卡片矩形");
    let composer = app.hits.agent.composer_card.expect("输入台卡片矩形");
    assert!(
        ctx_right.w >= 640.0,
        "右侧窄停靠栏下上下文 Treemap 不应被挤压，实际宽度 {}",
        ctx_right.w
    );
    assert!(
        ctx_right.bottom() <= composer.y + 1.0,
        "上下文窗口应位于输入台正上方"
    );
    assert!(
        (ctx_right.right() - (main.right() - 12.0)).abs() <= 4.0,
        "右侧停靠栏下上下文窗口右边应与停靠栏内边对齐 (card_r={}, main_r={})",
        ctx_right.right(),
        main.right()
    );

    // 4. 切至左侧窄停靠栏：上下文窗口应沿左侧外沿向右舒展
    app.agent.dock_left = true;
    app.relayout();
    paint(&mut app);
    let main_left = app.hits.agent.main_area;
    let ctx_left = app.hits.agent.modal_card.expect("左侧停靠 Context 矩形");
    assert!(ctx_left.w >= 640.0);
    assert!(
        (ctx_left.x - (main_left.x + 12.0)).abs() <= 4.0,
        "左侧停靠栏下上下文窗口左边应与停靠栏内边对齐 (card_x={}, main_x={})",
        ctx_left.x,
        main_left.x
    );
    let _ = app.close_agent_modal();

    // 5. 极窄停靠栏（310px）下打开 Model 选择器，宽度保持 340px 不被误压窄且严格留在窗口内
    app.agent.dock_left = false;
    app.agent.width = 310.0;
    app.relayout();
    paint(&mut app);
    app.open_agent_picker(AgentPickerKind::Model);
    paint(&mut app);
    let picker_card = app.hits.agent.modal_card.expect("Model 选择器矩形");
    assert!(
        picker_card.w >= 336.0,
        "极窄停靠栏下 Model 浮层不应被误压缩，实际宽度 {}",
        picker_card.w
    );
    assert!(
        picker_card.x >= win.x && picker_card.right() <= win.right(),
        "Model 浮层应完整落在窗口边界内"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn maximized_agent_dialogs_center_inside_main_area() {
    let (mut app, dir) = build_v29_app("agent-v29-maximized-placement");
    let models_path = dir.join("models.json");

    app.agent.open = true;
    app.agent.maximized = true;
    app.relayout();
    paint(&mut app);

    let main = app.hits.agent.main_area;
    assert!(
        main.w >= 700.0,
        "最大化模式下 main_area 应足够宽敞，实际 {}",
        main.w
    );

    app.open_agent_connect_modal_with_path(models_path);
    paint(&mut app);
    let card = app.hits.agent.modal_card.expect("宽屏 Connect 卡片矩形");
    assert!(
        card.x >= main.x && card.right() <= main.right(),
        "宽屏工作区下 Connect 弹窗应居中停留在 main_area 内 (card={card:?}, main={main:?})"
    );
    let main_cx = main.x + main.w / 2.0;
    let card_cx = card.x + card.w / 2.0;
    assert!(
        (card_cx - main_cx).abs() <= 2.0,
        "宽屏工作区下 Connect 弹窗应水平居中于 main_area"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
