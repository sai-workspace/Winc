//! 【Winc Agent】【用量统计回归】使用独立会话目录验证会话菜单、命令、页面路由、真实点击与主题适配。

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winc_agent::usage_stats::Period;
use winc_config::TokenUnit;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::AgentFocus;
use crate::app::agent::usage_stats::{GroupBy, Trend, UsageAction, UsagePage};
use crate::app::agent::workspace_mode::WorkspaceAction;

/// 【Winc Agent】【会话样本】向 root 写入最近 30 天的请求，返回包含新输入、缓存读写和输出的预期总量。
fn populate(root: &Path) -> u64 {
    let dir = root.join("--sample--");
    std::fs::create_dir_all(&dir).unwrap();
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let mut rows = vec![json!({"type":"session","version":3,"id":"usage","timestamp":"2026-01-01T00:00:00Z","cwd":"/demo"}).to_string()];
    let mut tokens = 0;
    for i in 0..557_u64 {
        let (provider, model, cost) = match i % 3 {
            0 => ("DeepSeek", "deepseek-v4-pro", 0.04),
            1 => ("Kimi", "kimi-k2.5", 0.05),
            _ => ("OpenRouter", "qwen3.5-plus", 0.06),
        };
        let day = i * 30 / 557;
        let input = (640 + (day * 173 + 37) % 1200) * 15;
        let output = 1200 + (day * 193 + i) % 1800;
        let cache_read = input * 4;
        let cache_write = 240;
        tokens += input + cache_read + cache_write + output;
        rows.push(
            json!({"type":"message","id":i.to_string(),"timestamp":"","message":{
                "role":"assistant", "provider":provider, "model":model,
                "timestamp": ts - day * 86_400_000,
                "usage":{"input":input,"output":output,"cache_read":cache_read,"cache_write":cache_write,
                    "thought":output/2,"cost_usd":cost}
            }})
            .to_string(),
        );
    }
    std::fs::write(dir.join("session_usage.jsonl"), rows.join("\n")).unwrap();
    tokens
}

/// 【Winc Agent】【读取视图】返回 app 当前用量页，路由错误时终止测试。
fn panel(app: &App) -> &UsagePage {
    app.agent
        .workspace_ui
        .usage
        .as_deref()
        .expect("应打开用量页")
}

/// 【Winc Agent】【接收结果】驱动 app 的后台回传并检查本次结果，无返回值。
fn wait_for_refresh(app: &mut App) {
    let start = Instant::now();
    while panel(app).loader.loading() {
        app.receive_agent_usage();
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// 【Winc Agent】【刷新成功】等待 app 当前统计任务结束，核对成功快照，无返回值。
fn settle(app: &mut App) {
    wait_for_refresh(app);
    assert!(!panel(app).loader.failed);
    assert!(panel(app).loader.snapshot.is_some());
}

/// 【Winc Agent】【点击统计控件】在 app 中以真实鼠标事件点击 target 中心，无返回值。
fn click_target(app: &mut App, target: AgentHit) {
    let r = app
        .hits
        .agent
        .hit_rect(target)
        .unwrap_or_else(|| panic!("缺少控件 {target:?}"));
    click(app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
}

/// 【Winc Agent】【离屏统计交互】无参数，覆盖明暗主题、刷新、时间范围、趋势图与收窄后的滚动，无返回值。
#[test]
fn usage_stats_session_menu_ranges_chart_and_scroll() {
    for dark in [false, true] {
        let name = if dark { "usage-dark" } else { "usage-light" };
        let dir = sample_folder(name);
        let root = dir.join("sessions");
        let mut app = app_with(&dir, dark);
        open_agent_for_test(&mut app);
        app.agent.maximized = true;
        app.relayout();
        paint(&mut app);
        // 1. 【Winc Agent】【统计入口】从会话菜单进入统计，检查空数据和重新读取
        assert!(app.hits.agent.hit_rect(AgentHit::PickerUsage).is_none());
        click_target(&mut app, AgentHit::HeaderThreadSwitcher);
        paint(&mut app);
        click_target(&mut app, AgentHit::PickerUsage);
        paint(&mut app);
        assert!(app.agent.modal.is_none(), "用量统计应在工作区内打开");
        assert!(app.hits.agent.modal_card.is_none());
        assert!(app.hits.agent.composer_card.is_none());
        app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(root.clone());
        app.refresh_agent_usage();
        settle(&mut app);
        assert_eq!(
            panel(&app)
                .loader
                .snapshot
                .as_ref()
                .unwrap()
                .report(Period::Month)
                .totals
                .calls,
            0
        );
        paint(&mut app);
        let expected = populate(&root);
        click_target(&mut app, AgentHit::Usage(UsageAction::Refresh));
        settle(&mut app);
        let snap = panel(&app).loader.snapshot.as_ref().unwrap();
        let total = snap.report(Period::All).totals;
        assert_eq!(total.tokens(), expected);
        assert_eq!(total.calls, 557);
        assert_eq!(total.cost(), "≈$27.84");
        assert_eq!(total.hit_rate(), "80%");
        assert_eq!(total.read, total.input * 4);
        assert_eq!(total.write, total.calls * 240);
        assert_eq!(snap.report(Period::Month).providers.len(), 3);
        app.on_mouse_move(3.0, 3.0);
        shoot_if_asked(&mut app, name);
        // 2. 用户可在时段间切换，并从柱图选择单日用量
        assert_eq!(panel(&app).period, Period::Month);
        click_target(&mut app, AgentHit::Usage(UsageAction::Period(Period::Week)));
        paint(&mut app);
        assert_eq!(panel(&app).period, Period::Week);
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::Usage(UsageAction::Bucket(7)))
                .is_none()
        );
        let bar = AgentHit::Usage(UsageAction::Bucket(3));
        let r = app.hits.agent.hit_rect(bar).unwrap();
        app.on_mouse_move(r.x + r.w / 2.0, r.y + r.h / 2.0);
        assert_eq!(app.pointer.hover, Hover::Agent(bar));
        assert!(panel(&app).selected.is_none());
        click_target(&mut app, bar);
        app.on_mouse_move(3.0, 3.0);
        assert_eq!(panel(&app).selected, Some(3));
        if dark {
            shoot_if_asked(&mut app, "usage-week-selected");
        }
        assert!(app.handle_usage_key(&Key::Named(NamedKey::ArrowLeft), false));
        assert_eq!(panel(&app).period, Period::Today);
        assert!(panel(&app).selected.is_none());
        paint(&mut app);
        assert!(
            app.hits
                .agent
                .hit_rect(AgentHit::Usage(UsageAction::Bucket(23)))
                .is_some()
        );
        click_target(&mut app, AgentHit::Usage(UsageAction::Period(Period::All)));
        assert_eq!(panel(&app).period, Period::All);
        paint(&mut app);
        click_target(
            &mut app,
            AgentHit::Usage(UsageAction::Period(Period::Month)),
        );
        // 3. 窄窗口四列变两列，滚动后可读到所有模型，热区仍在窗口内
        if !dark {
            app.frame.renderer = Some(offscreen(&app, (446.0, 600.0), SCALE));
            app.relayout();
            shoot_if_asked(&mut app, "usage-narrow");
            let card = app.layout.agent;
            assert!(card.right() <= app.layout.window.right());
            assert!(panel(&app).max_scroll > 0.0);
            app.on_mouse_move(card.x + 50.0, card.y + 160.0);
            app.on_wheel(MouseScrollDelta::LineDelta(0.0, -3.0));
            assert!(panel(&app).scroll > 0.0);
            assert!(app.handle_usage_key(&Key::Named(NamedKey::End), false));
            shoot_if_asked(&mut app, "usage-narrow-models");
            assert_eq!(panel(&app).max_scroll, panel(&app).scroll);
        }
        click_target(&mut app, AgentHit::Usage(UsageAction::Back));
        assert!(app.agent.workspace_ui.usage.is_none());
        app.execute_agent_input_text("/stats".into());
        assert_eq!(panel(&app).period, Period::Month);
        assert!(app.agent.modal.is_none());
        assert!(app.handle_usage_key(&Key::Named(NamedKey::Escape), false));
        assert!(app.agent.workspace_ui.usage.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// 【Winc Agent】【报表操作】检查 app 当前帧的 action 位于正文内，点击并重绘，无返回值。
fn use_page(app: &mut App, action: UsageAction) {
    let target = AgentHit::Usage(action);
    let r = app
        .hits
        .agent
        .hit_rect(target)
        .unwrap_or_else(|| panic!("没有显示 {action:?}"));
    let area = app.layout.agent;
    assert!(r.x >= area.x && r.right() <= area.right());
    assert!(r.y >= area.y && r.bottom() <= area.bottom());
    assert!(target.is_pointer() && !target.is_modal_hit());
    click_target(app, target);
    paint(app);
    assert!(app.agent.modal.is_none() && app.hits.agent.modal_card.is_none());
}

/// 【Winc Agent】【单位切换】无参数，验证选择单位只改变显示，重开页面后沿用已保存的选择，无返回值。
#[test]
fn usage_stats_unit_switch_preserves_report_and_saves_preference() {
    let dir = sample_folder("usage-units");
    let root = dir.join("sessions");
    let path = dir.join("config.json");
    populate(&root);
    let mut app = app_with(&dir, false);
    open_agent_for_test(&mut app);
    app.store.config_path = Some(path.clone());
    app.set_agent_workspace_mode(true);
    app.open_agent_usage_stats();
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(root);
    app.refresh_agent_usage();
    settle(&mut app);
    paint(&mut app);

    // 1. 【Winc Agent】【显示单位】切换时保留时段和柱位，重复点击不再写入配置
    assert_eq!(app.config.agent_usage_unit, None);
    use_page(&mut app, UsageAction::Period(Period::Week));
    use_page(&mut app, UsageAction::Bucket(3));
    let totals = |app: &App| {
        panel(app)
            .loader
            .snapshot
            .as_ref()
            .unwrap()
            .report(Period::Week)
            .totals
    };
    let before = totals(&app);
    let intl = UsageAction::Unit(TokenUnit::International);
    let chinese = UsageAction::Unit(TokenUnit::Chinese);
    assert!(AgentHit::Usage(intl).has_tooltip() && AgentHit::Usage(chinese).has_tooltip());
    use_page(&mut app, intl);
    let revision = app.store.config_rev;
    use_page(&mut app, intl);
    assert_eq!(app.store.config_rev, revision);
    assert_eq!(app.config.agent_usage_unit, Some(TokenUnit::International));
    assert_eq!(
        Config::load_from(&path).0.agent_usage_unit,
        app.config.agent_usage_unit
    );
    assert_eq!(panel(&app).period, Period::Week);
    assert_eq!(panel(&app).selected, Some(3));
    assert!(!panel(&app).loader.loading());
    assert_eq!(totals(&app), before);
    app.on_mouse_move(2.0, 2.0);
    shoot_if_asked(&mut app, "usage-international");

    // 2. 【Winc Agent】【显示单位】分组、展开行和滚动位置均保持不变，重开时从配置恢复
    use_page(&mut app, UsageAction::Trend(Trend::Cache));
    use_page(&mut app, UsageAction::Group(GroupBy::Provider));
    use_page(&mut app, UsageAction::Expand(2));
    let scroll = panel(&app).scroll;
    use_page(&mut app, chinese);
    assert_eq!(panel(&app).trend, Trend::Cache);
    assert_eq!(panel(&app).group, GroupBy::Provider);
    assert_eq!(panel(&app).expanded, Some(2));
    assert_eq!(panel(&app).scroll, scroll);
    use_page(&mut app, UsageAction::Back);
    app.config = Config::load_from(&path).0;
    app.open_agent_usage_stats();
    paint(&mut app);
    assert_eq!(app.config.agent_usage_unit, Some(TokenUnit::Chinese));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【分组趋势】无参数，检查图表切换、分组明细、侧栏独立操作和离开页面后的焦点，无返回值。
#[test]
fn usage_stats_rail_groups_trends_and_keeps_the_draft() {
    let dir = sample_folder("usage-rail");
    let root = dir.join("sessions");
    populate(&root);
    let mut app = app_with(&dir.join("short.rs"), false);
    open_agent_for_test(&mut app);
    app.agent.transcript.session_id = Some("active".into());
    app.agent.transcript.title = Some("核对构建日志".into());
    app.agent.composer.set_text("保留这份草稿");
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    let field = app.agent.composer.view.area;
    let field_point = (field.x + 1.0, field.y + 1.0);
    assert_eq!(
        app.agent_field_at(field_point.0, field_point.1),
        Some(Focus::Agent(AgentFocus::Composer))
    );
    // 1. 【Winc Agent】【页面入口】从左侧导航进入，不再命中原输入框和时间线
    let rail = AgentHit::Workspace(WorkspaceAction::Usage);
    click_target(&mut app, rail);
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(root);
    app.refresh_agent_usage();
    settle(&mut app);
    paint(&mut app);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Panel));
    assert!(app.agent_field_at(field_point.0, field_point.1).is_none());
    assert!(app.hits.agent.timeline_rect.w == 0.0 && app.hits.agent.composer_card.is_none());
    assert!(app.agent.host.is_none());
    let snap = panel(&app).loader.snapshot.as_ref().unwrap();
    let v = snap.report(Period::Month).totals;
    assert_eq!(Trend::Cache.parts(v), Some((v.read as f64, v.write as f64)));
    assert_eq!(Trend::Calls.parts(v), Some((557.0, 0.0)));
    assert_eq!(Trend::Cost.parts(v), Some((v.cost_usd, 0.0)));
    assert!(v.reasoning > 0 && v.write > 0);
    // 2. 【Winc Agent】【指标切换】切换指标保留当前时段，分组按所选周期合计
    use_page(&mut app, UsageAction::Bucket(10));
    for trend in [Trend::Calls, Trend::Cost, Trend::Cache] {
        use_page(&mut app, UsageAction::Trend(trend));
        assert_eq!(panel(&app).trend, trend);
        assert_eq!(panel(&app).selected, Some(10));
    }
    use_page(&mut app, UsageAction::Expand(0));
    assert_eq!(panel(&app).expanded, Some(0));
    use_page(&mut app, UsageAction::Group(GroupBy::Provider));
    assert_eq!(panel(&app).group, GroupBy::Provider);
    assert!(panel(&app).expanded.is_none());
    use_page(&mut app, UsageAction::Expand(2));
    assert_eq!(panel(&app).expanded, Some(2));
    app.on_mouse_move(2.0, 2.0);
    shoot_if_asked(&mut app, "usage-providers");
    click_target(&mut app, rail);
    paint(&mut app);
    assert_eq!(panel(&app).expanded, Some(2));
    assert!(!panel(&app).loader.loading());
    use_page(&mut app, UsageAction::Period(Period::Week));
    assert!(panel(&app).selected.is_none() && panel(&app).expanded.is_none());
    // 3. 【Winc Agent】【恢复会话】侧栏筛选不关闭报表，返回对话后保留草稿和后端
    click_target(&mut app, AgentHit::SidebarFilterInput);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::SidebarFilter));
    assert!(app.agent.workspace_ui.usage.is_some());
    use_page(&mut app, UsageAction::Back);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Composer));
    assert!(app.hits.agent.composer_card.is_some());
    assert_eq!(app.agent.composer.text(), "保留这份草稿");
    assert_eq!(app.agent.transcript.session_id.as_deref(), Some("active"));
    assert!(app.agent.host.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【页面焦点】无参数，验证关闭活跃会话和收到提问时键盘仍由可见页面处理，无返回值。
#[test]
fn usage_stats_keeps_focus_when_sessions_close_or_questions_arrive() {
    let dir = sample_folder("usage-focus");
    let mut app = app_with(&dir.join("short.rs"), false);
    open_agent_for_test(&mut app);
    app.agent.transcript.session_id = Some("local".into());
    app.switch_agent_backend_tab_offline("codex", None, None);
    app.agent.transcript.session_id = Some("other".into());
    app.agent.connecting = false;
    app.set_agent_workspace_mode(true);
    app.open_agent_usage_stats();
    paint(&mut app);
    // 1. 【Winc Agent】【会话关闭】先切回相邻标签，再关闭最后一个标签，报表始终可见
    for expected in [Some("local"), None] {
        let key = app.agent.active_tab_key.clone();
        app.close_agent_tab_by_key(&key);
        paint(&mut app);
        assert_eq!(app.agent.transcript.session_id.as_deref(), expected);
        assert!(app.agent.workspace_ui.usage.is_some());
        assert_eq!(app.focus, Focus::Agent(AgentFocus::Panel));
    }
    // 2. 【Winc Agent】【后台提问】保留问题，返回对话后再将焦点交给表单
    app.open_agent_elicitation(ElicitationRequest {
        rpc_id: json!(1),
        session_id: "local".into(),
        elicitation_id: "question".into(),
        mode: "form".into(),
        message: "选择工作区".into(),
        url: None,
        fields: vec![ElicitationField {
            key: "project".into(),
            title: "工作区名称".into(),
            description: String::new(),
            required: true,
            kind: ElicitationFieldKind::Text {
                default: String::new(),
            },
            other_key: None,
            other_title: String::new(),
        }],
    });
    paint(&mut app);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Panel));
    use_page(&mut app, UsageAction::Back);
    assert!(app.agent.elicitation.is_some());
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Modal));
    assert!(app.agent.host.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【窄栏滚动】无参数，检查停靠页滚动、末行定位、窄屏导航和焦点切换，无返回值。
#[test]
fn usage_stats_dock_scrollbar_and_small_workspace() {
    let dir = sample_folder("usage-dock");
    let root = dir.join("sessions");
    populate(&root);
    let mut app = app_with(&dir.join("short.rs"), true);
    open_agent_for_test(&mut app);
    app.agent.width = 320.0;
    app.relayout();
    app.agent.composer.set_text("/stats");
    app.submit_agent_composer();
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(root);
    app.refresh_agent_usage();
    settle(&mut app);
    paint(&mut app);
    assert!(!app.agent_workspace_mode() && app.layout.editor.w > 0.0);
    assert!(app.agent.host.is_none());
    // 1. 【Winc Agent】【滚动隔离】真实拖动滚动条，不改变对话位置
    app.agent.timeline_scroll = 43.0;
    let thumb = app.hits.agent.scrollbar_thumb;
    let track = app.hits.agent.scrollbar_track;
    assert!(thumb.h > 0.0 && thumb.h < track.h);
    let x = thumb.x + thumb.w * 0.5;
    app.on_mouse_move(x, thumb.y + thumb.h * 0.5);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(x, track.bottom());
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert_eq!(panel(&app).scroll, panel(&app).max_scroll);
    let before = panel(&app).scroll;
    use_page(&mut app, UsageAction::Expand(2));
    assert_eq!(panel(&app).expanded, Some(2));
    assert!(panel(&app).scroll > before);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Usage(UsageAction::Expand(2)))
            .is_some()
    );
    assert_eq!(app.agent.timeline_scroll, 43.0);
    shoot_if_asked(&mut app, "usage-dock-expanded");
    use_page(&mut app, UsageAction::Expand(2));
    assert_eq!(panel(&app).expanded, None);
    assert_eq!(panel(&app).scroll, before);
    assert!(app.handle_usage_key(&Key::Named(NamedKey::Home), false));
    paint(&mut app);
    use_page(&mut app, UsageAction::Trend(Trend::Cache));
    shoot_if_asked(&mut app, "usage-dock");
    app.set_agent_workspace_mode(true);
    assert!(app.agent.workspace_ui.usage.is_none());
    // 2. 【Winc Agent】【单栏布局】从仅显示导航的窗口切换到内容，固定页头可直接返回
    app.frame.renderer = Some(offscreen(&app, (244.0, 420.0), SCALE));
    app.relayout();
    app.set_agent_navigation(true);
    paint(&mut app);
    assert_eq!(app.layout.agent.w, 0.0);
    click_target(&mut app, AgentHit::Workspace(WorkspaceAction::Usage));
    assert!(app.layout.agent.w > 0.0 && app.layout.agent_navigation.w == 0.0);
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(dir.join("sessions"));
    app.refresh_agent_usage();
    settle(&mut app);
    paint(&mut app);
    use_page(&mut app, UsageAction::Period(Period::Week));
    use_page(&mut app, UsageAction::Unit(TokenUnit::International));
    assert_eq!(app.config.agent_usage_unit, Some(TokenUnit::International));
    app.on_mouse_move(2.0, 2.0);
    shoot_if_asked(&mut app, "usage-tiny");
    // 3. 【Winc Agent】【窄屏读数】滚动到趋势区后可切换缓存指标并查看时段读数
    assert!(app.handle_usage_key(&Key::Named(NamedKey::PageDown), false));
    paint(&mut app);
    use_page(&mut app, UsageAction::Trend(Trend::Cache));
    let r = app
        .hits
        .agent
        .hit_rect(AgentHit::Usage(UsageAction::Trend(Trend::Cost)))
        .unwrap();
    assert!(app.agent_wheel((r.x + 5.0, r.y + 5.0), 0.0, -110.0, false));
    shoot_if_asked(&mut app, "usage-tiny-chart");
    assert!(app.handle_usage_key(&Key::Named(NamedKey::End), false));
    shoot_if_asked(&mut app, "usage-tiny-rows");
    use_page(&mut app, UsageAction::Expand(2));
    shoot_if_asked(&mut app, "usage-tiny-detail");
    use_page(&mut app, UsageAction::Back);
    assert!(app.hits.agent.composer_card.is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【异常计价】无参数，验证未计价、跳过损坏行、刷新失败保留快照及重试，无返回值。
#[test]
fn usage_stats_pricing_and_refresh_failures() {
    let dir = sample_folder("usage-pricing");
    let root = dir.join("sessions");
    let bucket = root.join("--sample--");
    std::fs::create_dir_all(&bucket).unwrap();
    let mut app = app_with(&dir, false);
    open_agent_for_test(&mut app);
    app.set_agent_workspace_mode(true);
    app.execute_agent_input_text("/stats".into());
    // 1. 【Winc Agent】【首次加载】普通文件不可作为目录读取，用户可在页头重试
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(dir.join("short.rs"));
    app.refresh_agent_usage();
    wait_for_refresh(&mut app);
    assert!(panel(&app).loader.failed && panel(&app).loader.snapshot.is_none());
    shoot_if_asked(&mut app, "usage-error");
    let path = bucket.join("session_usage.jsonl");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let mut rows = vec![json!({"type":"session", "version":3, "id":"cost", "timestamp":"2026-01-01T00:00:00Z", "cwd":"/demo"}).to_string(), "{bad".into()];
    for (i, (provider, model, days, price)) in [
        ("A", "same", 0, 0.0),
        ("B", "same", 0, 0.0),
        ("A", "second", 67, 0.32),
    ]
    .into_iter()
    .enumerate()
    {
        rows.push(json!({"type":"message","id":i.to_string(),"timestamp":"","message":{
            "role":"assistant", "provider":provider, "model":model, "timestamp": now - days * 86_400_000_u64,
            "usage":{"input":300, "output":70, "thought":50, "cost_usd":price}
        }}).to_string());
    }
    std::fs::write(&path, rows.join("\n")).unwrap();
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(root);
    use_page(&mut app, UsageAction::Refresh);
    settle(&mut app);
    paint(&mut app);
    let data = panel(&app).loader.snapshot.as_ref().unwrap();
    assert_eq!(data.skipped, 1);
    let month = data.report(Period::Month);
    assert_eq!(month.models.len(), 2);
    assert_eq!(month.totals.cost(), "—");
    assert_eq!(Trend::Cost.parts(month.totals), None);
    // 2. 【Winc Agent】【费用范围】近期没有计价，全部时段只有一次调用有价格
    use_page(&mut app, UsageAction::Trend(Trend::Cost));
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Usage(UsageAction::Bucket(0)))
            .is_none()
    );
    shoot_if_asked(&mut app, "usage-no-price");
    use_page(&mut app, UsageAction::Period(Period::All));
    let all = panel(&app)
        .loader
        .snapshot
        .as_ref()
        .unwrap()
        .report(Period::All);
    assert_eq!(all.totals.calls, 3);
    assert_eq!(all.totals.priced, 1);
    assert_eq!(all.totals.cost(), "≈$0.32");
    assert_eq!(GroupBy::Provider.rows(all).len(), 2);
    assert_eq!(GroupBy::Model.rows(all).len(), 3);
    use_page(&mut app, UsageAction::Group(GroupBy::Provider));
    use_page(&mut app, UsageAction::Expand(0));
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Usage(UsageAction::Expand(2)))
            .is_none()
    );
    app.on_mouse_move(2.0, 2.0);
    shoot_if_asked(&mut app, "usage-partial-price");
    // 3. 【Winc Agent】【刷新回退】失败后保留上次展开项，成功后清除失效的分组索引
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(path);
    use_page(&mut app, UsageAction::Refresh);
    wait_for_refresh(&mut app);
    assert!(panel(&app).loader.failed && panel(&app).loader.snapshot.is_some());
    assert_eq!(panel(&app).expanded, Some(0));
    app.agent.workspace_ui.usage.as_mut().unwrap().root = Some(dir.join("empty"));
    app.refresh_agent_usage();
    settle(&mut app);
    shoot_if_asked(&mut app, "usage-empty");
    assert_eq!(panel(&app).expanded, None);
    assert_eq!(panel(&app).max_scroll, 0.0);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::Usage(UsageAction::Expand(0)))
            .is_none()
    );
    std::fs::remove_dir_all(dir).unwrap();
}
