//! 设置浮层的测试：模态行为、键盘遍历、快捷键打开、分类列表的滚动、窗口位置的记录，以及开始页的
//! 首次设置。

// 格式化设置页的测试用 sh 脚本冒充格式化工具。
mod appearance;
mod plugins;
mod transfer;

use super::*;

/// 验证打开设置浮层时，鼠标滚轮优先由设置正文消费，不会被下层 AI Agent 时间线或编辑区截获，
/// 且卡片外遮罩与主修饰键滚轮均不会穿透到底层。
#[test]
fn settings_wheel_scrolls_settings_instead_of_underlying_agent_or_editor() {
    use winc_agent::transcript::{Entry, EntryKind};
    use winit::event::{MouseScrollDelta, TouchPhase};
    use winit::keyboard::ModifiersState;

    // 1. 构造可滚动的多行文档与右侧停靠 Agent 面板，复现设置卡片同时跨在编辑区和 AI 面板之上的布局
    let dir = search_folder("settings-wheel-priority");
    let file = dir.join("long.rs");
    let content: String = (1..=160)
        .map(|i| format!("let line_{i} = {i};\n"))
        .collect();
    std::fs::write(&file, content).unwrap();

    let mut app = app_with(&file, false);
    app.frame.renderer = Some(offscreen(&app, (1280.0, 760.0), SCALE));
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = false;
    app.agent.width = 580.0;
    app.agent.motion = None;
    app.agent.grow = None;
    let body_block = "这是一段用于撑开 Agent 时间线高度的多行回复内容。\n".repeat(12);
    for round in 0..5u64 {
        app.agent
            .transcript
            .push_user(format!("第 {} 轮测试提问", round + 1), Vec::new());
        app.agent.transcript.entries.push(Entry {
            id: 100 + round,
            text: format!("## 第 {} 轮详细回答\n\n{}", round + 1, body_block),
            kind: EntryKind::Assistant {
                done_line: Some("12:00 · test".into()),
            },
        });
    }
    app.relayout();
    paint(&mut app);

    assert!(
        app.agent.timeline_max_scroll > 80.0,
        "底层 Agent 时间线应可滚动，当前 max_scroll={}",
        app.agent.timeline_max_scroll
    );
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 60.0;
    app.agent.timeline_scroll_target = None;
    app.editor.active_mut().unwrap().scroll_line = 10.0;
    paint(&mut app);

    // 2. 打开设置浮层并切换到「编辑器」页，确认正文可滚动且与底层 AI 面板和编辑区均存在重叠
    app.open_settings();
    app.settings.motion = None;
    app.settings_show_page(SettingsPage::Editor);
    paint(&mut app);

    let layout = app.settings_layout();
    assert!(
        layout.max_scroll() > 40.0,
        "设置「编辑器」页正文应可滚动，当前 max_scroll={}",
        layout.max_scroll()
    );
    let agent_rect = app.hits.agent.timeline_rect;
    let editor_rect = app.layout.editor;
    let over_agent = layout.body.intersect(agent_rect);
    let over_editor = layout.body.intersect(editor_rect);
    assert!(
        over_agent.w > 20.0 && over_agent.h > 20.0,
        "设置正文应覆盖部分 Agent 时间线: body={:?}, agent={:?}",
        layout.body,
        agent_rect
    );
    assert!(
        over_editor.w > 20.0 && over_editor.h > 20.0,
        "设置正文应覆盖部分编辑区: body={:?}, editor={:?}",
        layout.body,
        editor_rect
    );

    // 3. 在覆盖 Agent 时间线的设置正文区域滚动：只滚设置正文，底层 AI 与编辑区均不得移动
    let ax = over_agent.x + over_agent.w / 2.0;
    let ay = over_agent.y + over_agent.h / 2.0;
    app.on_mouse_move(ax, ay);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -2.0), TouchPhase::Moved);
    assert!(
        app.settings.scroll > 0.0,
        "覆盖 Agent 区域的设置正文应响应滚轮向下滚动"
    );
    assert!(
        (app.agent.timeline_scroll - 60.0).abs() < 0.01
            && app.agent.timeline_scroll_target.is_none(),
        "设置打开时底层 Agent 时间线不应消费滚轮: scroll={}, target={:?}",
        app.agent.timeline_scroll,
        app.agent.timeline_scroll_target
    );
    assert!(
        (app.editor.active().unwrap().scroll_line - 10.0).abs() < 0.01,
        "设置打开时底层编辑区不应消费滚轮"
    );

    // 4. 在覆盖编辑区的设置正文区域滚动（含无手势路径 on_wheel）：继续滚动设置正文，底层不动
    let after_first = app.settings.scroll;
    let ex = over_editor.x + over_editor.w / 2.0;
    let ey = over_editor.y + over_editor.h / 2.0;
    app.on_mouse_move(ex, ey);
    app.on_wheel(MouseScrollDelta::LineDelta(0.0, -1.0));
    assert!(
        app.settings.scroll > after_first,
        "覆盖编辑区区域的设置正文应继续响应滚轮滚动"
    );
    assert!(
        (app.editor.active().unwrap().scroll_line - 10.0).abs() < 0.01,
        "覆盖编辑区滚动设置时底层编辑区不应移动"
    );
    assert!(
        (app.agent.timeline_scroll - 60.0).abs() < 0.01
            && app.agent.timeline_scroll_target.is_none(),
        "覆盖编辑区滚动设置时底层 Agent 不应移动"
    );

    // 5. 鼠标落在设置卡片外的遮罩（底层分别为 Agent 时间线与编辑区）时，滚轮被完全拦截
    let locked_settings_scroll = app.settings.scroll;
    let outside_agent = (
        (layout.card.right() + agent_rect.right()) / 2.0,
        agent_rect.y + agent_rect.h / 2.0,
    );
    assert!(
        agent_rect.contains(outside_agent.0, outside_agent.1)
            && !layout.card.contains(outside_agent.0, outside_agent.1)
    );
    app.on_mouse_move(outside_agent.0, outside_agent.1);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -3.0), TouchPhase::Moved);
    assert!((app.settings.scroll - locked_settings_scroll).abs() < 0.01);
    assert!(
        (app.agent.timeline_scroll - 60.0).abs() < 0.01
            && app.agent.timeline_scroll_target.is_none()
    );

    let outside_editor = if layout.card.x > editor_rect.x + 8.0 {
        (
            (editor_rect.x + layout.card.x) / 2.0,
            editor_rect.y + editor_rect.h / 2.0,
        )
    } else {
        (
            over_editor.x + over_editor.w / 2.0,
            (editor_rect.y + layout.card.y) / 2.0,
        )
    };
    assert!(
        editor_rect.contains(outside_editor.0, outside_editor.1)
            && !layout.card.contains(outside_editor.0, outside_editor.1),
        "应找到位于设置卡片之外的编辑区遮罩坐标: point={outside_editor:?}, editor={editor_rect:?}, card={:?}",
        layout.card
    );
    app.on_mouse_move(outside_editor.0, outside_editor.1);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, -3.0), TouchPhase::Moved);
    assert!((app.settings.scroll - locked_settings_scroll).abs() < 0.01);
    assert!((app.editor.active().unwrap().scroll_line - 10.0).abs() < 0.01);

    // 6. 设置浮层打开时按住主修饰键滚轮不得缩放底层编辑区字号
    let font_before = app.fonts.code;
    app.pointer.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.on_mouse_move(ex, ey);
    app.on_wheel_event(MouseScrollDelta::LineDelta(0.0, 2.0), TouchPhase::Moved);
    assert!(
        (app.fonts.code - font_before).abs() < 0.01,
        "设置浮层打开时按住修饰键滚轮不应缩放底层编辑区字号"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_window_header_clears_window_controls() {
    let mut app = blank_app(false);
    app.config.plugins_enabled = Some(true);
    app.window.settings_only = true;
    app.window.controls = true;
    app.frame.renderer = Some(offscreen(&app, (860.0, 620.0), SCALE));
    app.set_window_controls(WindowControls::default());
    app.relayout();
    app.open_settings();
    app.settings_show_page(SettingsPage::Keys);
    let keys = app.keys_layout().header;
    shoot_if_asked(&mut app, "settings-window-keys");
    app.settings_show_page(SettingsPage::Plugins);
    shoot_if_asked(&mut app, "settings-window-plugins");
    let layout = app.settings_layout();
    let tools = layout.row(Setting::InstallPlugin).unwrap();
    let search = crate::layout::plugin_search_rect(tools);
    assert_eq!(app.window_control_rects().count(), 3);
    let items = [keys.search, keys.record, search, tools.control];
    let end = app.layout.controls.x - 8.0;
    assert!(
        items.iter().all(|r| r.w > 0.0 && r.right() <= end),
        "{items:?}, end = {end}"
    );
    assert!(keys.search.y >= layout.header.y && keys.search.bottom() <= layout.header.bottom());
    app.set_window_controls(WindowControls {
        left: WindowControl::ALL.to_vec(),
        right: Vec::new(),
    });
    let left_search = app.settings_layout().search;
    assert!(left_search.y >= app.layout.controls_left.bottom());
    assert!(left_search.w > 120.0);
}
