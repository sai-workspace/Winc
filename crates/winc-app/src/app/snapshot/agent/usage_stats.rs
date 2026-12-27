//! 【Winc Agent】【用量统计回归】使用独立会话目录验证会话菜单、命令、弹窗、真实点击与主题适配。

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use winc_agent::usage_stats::Period;
use winit::keyboard::{Key, NamedKey};

use super::*;
use crate::app::agent::usage_stats::{UsageAction, UsagePanel};

/// 【Winc Agent】【会话样本】向 root 写入最近 30 天的请求，返回预期的新输入和输出合计。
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
        tokens += input + output;
        rows.push(
            json!({"type":"message","id":i.to_string(),"timestamp":"","message":{
                "role":"assistant", "provider":provider, "model":model,
                "timestamp": ts - day * 86_400_000,
                "usage":{"input":input,"output":output,"cache_read":input * 4,"cache_write":240,
                    "thought":output/2,"cost_usd":cost}
            }})
            .to_string(),
        );
    }
    std::fs::write(dir.join("session_usage.jsonl"), rows.join("\n")).unwrap();
    tokens
}

/// 【Winc Agent】【读取视图】返回 app 当前用量面板，焦点错误时终止测试。
fn panel(app: &App) -> &UsagePanel {
    match &app.agent.modal {
        Some(AgentModal::Usage(panel)) => panel,
        _ => panic!("应打开用量统计面板"),
    }
}

/// 【Winc Agent】【接收结果】驱动 app 的后台回传并检查本次结果，无返回值。
fn settle(app: &mut App) {
    let start = Instant::now();
    while panel(app).loader.loading() {
        app.receive_agent_usage();
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(4));
    }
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
        if let Some(AgentModal::Usage(panel)) = &mut app.agent.modal {
            panel.root = Some(root.clone());
        }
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
            let card = app.hits.agent.modal_card.unwrap();
            assert!(card.right() <= app.layout.window.right());
            assert!(panel(&app).max_scroll > 0.0);
            app.on_mouse_move(card.x + 50.0, card.y + 160.0);
            app.on_wheel(MouseScrollDelta::LineDelta(0.0, -3.0));
            assert!(panel(&app).scroll > 0.0);
            assert!(app.handle_usage_key(&Key::Named(NamedKey::End), false));
            shoot_if_asked(&mut app, "usage-narrow-models");
            assert_eq!(panel(&app).max_scroll, panel(&app).scroll);
        }
        click_target(&mut app, AgentHit::ModalClose);
        assert!(app.agent.modal.is_none());
        app.execute_agent_input_text("/stats".into());
        assert_eq!(panel(&app).period, Period::Month);
        assert!(app.close_agent_modal());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
