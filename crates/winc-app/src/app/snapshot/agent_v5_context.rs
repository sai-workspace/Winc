//! 【Winc Agent】【上下文窗口可视化与交互回归测试】覆盖：
//! 1. 复刻上下文窗口页亮/暗主题完整渲染（双栏 KPI、六分类双层 Treemap、45°斜线剩余空间、
//!    分段筛选条、明细列表占比条与底栏「本会话」趋势折线图）；
//! 2. Treemap / 20×6 单元网格模式切换、分类筛选点击、Treemap 区块点击筛选与「显示全部 N 项」展开；
//! 3. 点击底部上下文容量仪表盘与执行 `/context` 命令均能基于真实会话状态聚合打开上下文窗口。

use std::path::PathBuf;

use winc_agent::acp::{AcpEvent, SessionUpdate, TurnUsage};

use super::*;
use crate::app::agent::context_window::{
    ContextCategory, ContextViewMode, sample_context_snapshot_for_test,
};
use crate::app::agent::{AgentHit, AgentModal};

/// 构造用于上下文窗口测试的离屏最大化 Agent 应用实例。
fn build_context_app(name: &str, dark: bool) -> (App, PathBuf) {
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

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存截图，否则仅离屏绘制并验证无崩溃。
fn shoot_ctx(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn context_window_visual_treemap_grid_and_interactive_filters() {
    // 1. 亮色主题 Treemap 完整页面快照与交互校验
    let (mut app, dir) = build_context_app("agent-v5-context-light", false);
    app.open_agent_context_window_with_snapshot(sample_context_snapshot_for_test());
    shoot_ctx(&mut app, "agent-v5-context-light");

    assert!(app.hits.agent.modal_card.is_some());
    assert!(
        app.hits.agent.context_tile_tips.len() >= 6,
        "Treemap 应生成多分类区块并注册悬停提示"
    );

    // 2. 点击网格视图切换按钮，校验切换至 20×6 网格模式并输出网格截图
    let grid_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::ContextViewMode(true))
        .expect("应绘制网格模式切换按钮");
    let gx = grid_btn.x + grid_btn.w / 2.0;
    let gy = grid_btn.y + grid_btn.h / 2.0;
    app.handle_agent_hit_click(AgentHit::ContextViewMode(true), gx, gy);
    match app.agent.modal.as_ref() {
        Some(AgentModal::Context(ctx)) => {
            assert_eq!(ctx.view_mode, ContextViewMode::Grid);
        }
        _ => panic!("点击网格模式后上下文弹窗应保持打开"),
    }
    shoot_ctx(&mut app, "agent-v5-context-grid-light");

    // 3. 切回 Treemap 后测试分类筛选（「工具」）与再次点击重置为「全部」
    app.handle_agent_hit_click(AgentHit::ContextViewMode(false), gx, gy);
    let tools_slot = ContextCategory::Tools.filter_slot();
    app.handle_agent_hit_click(AgentHit::ContextFilter(tools_slot), 0.0, 0.0);
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert_eq!(ctx.filter, Some(ContextCategory::Tools));
        let indices = ctx.filtered_indices();
        assert!(!indices.is_empty());
        assert!(
            indices
                .iter()
                .all(|&i| ctx.snapshot.items[i].category == ContextCategory::Tools),
            "按「工具」筛选后列表仅应保留工具类条目"
        );
    } else {
        panic!("上下文浮层意外关闭");
    }

    // 切回「全部」并点击「显示全部 N 项」展开全部明细
    app.handle_agent_hit_click(AgentHit::ContextFilter(0), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::ContextExpandAll, 0.0, 0.0);
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert_eq!(ctx.filter, None);
        assert!(ctx.show_all);
    }
    paint(&mut app);

    // 4. 暗色主题 Treemap 快照
    let (mut dark_app, dark_dir) = build_context_app("agent-v5-context-dark", true);
    dark_app.open_agent_context_window_with_snapshot(sample_context_snapshot_for_test());
    shoot_ctx(&mut dark_app, "agent-v5-context-dark");

    // 5. 鼠标悬停至 Treemap 首个区块：立即呈现浮层详卡、聚光提亮、邻块柔化及图例/明细行联动高亮
    let tile0 = app
        .hits
        .agent
        .hit_rect(AgentHit::ContextTile(0))
        .expect("Treemap 首个区块应存在可悬停热区");
    app.on_mouse_move(tile0.x + tile0.w / 2.0, tile0.y + tile0.h / 2.0);
    assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Pointer);
    shoot_ctx(&mut app, "agent-v5-context-treemap-hover-light");

    let dark_tile0 = dark_app
        .hits
        .agent
        .hit_rect(AgentHit::ContextTile(0))
        .expect("暗色 Treemap 首个区块应存在可悬停热区");
    dark_app.on_mouse_move(dark_tile0.x + dark_tile0.w / 2.0, dark_tile0.y + dark_tile0.h / 2.0);
    assert_eq!(
        dark_app.pointer.cursor_icon,
        winit::window::CursorIcon::Pointer
    );
    shoot_ctx(&mut dark_app, "agent-v5-context-treemap-hover-dark");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dark_dir);
}

#[test]
fn context_window_opens_from_composer_meter_and_live_telemetry() {
    let (mut app, dir) = build_context_app("agent-v5-context-live", false);

    // 1. 灌入真实会话、用量更新与完成事件
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionReady {
            session_id: "sess-live-ctx-01".into(),
            config_options: Vec::new(),
            modes: Vec::new(),
            current_mode: Some("default".into()),
            current_model_name: Some("Gemini 4 Pro".into()),
            tier: None,
            is_load: false,
        },
    );
    app.agent.transcript.title = Some("实时遥测验证".into());
    app.agent
        .transcript
        .push_user("请检查核心模块架构".into(), Vec::new());
    app.agent
        .transcript
        .append_assistant("已完成核心模块架构梳理并汇总调用链。");
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "sess-live-ctx-01".into(),
            update: SessionUpdate::Usage {
                used: 18_400,
                size: 200_000,
            },
        },
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 1,
            stop_reason: "end_turn".into(),
            usage: Some(TurnUsage {
                input_tokens: 1_200,
                output_tokens: 480,
                thought_tokens: 0,
                cached_read_tokens: 17_200,
                total_tokens: 18_880,
            }),
        },
    );
    paint(&mut app);

    // 2. 点击输入栏底部上下文容量仪表盘打开上下文窗口
    let meter = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerContextMeter)
        .expect("存在上下文用量时输入台右下角应绘制容量指示器");
    app.handle_agent_hit_click(
        AgentHit::ComposerContextMeter,
        meter.x + meter.w / 2.0,
        meter.y + meter.h / 2.0,
    );
    match app.agent.modal.as_ref() {
        Some(AgentModal::Context(ctx)) => {
            assert_eq!(ctx.snapshot.used_tokens, 18_400);
            assert_eq!(ctx.snapshot.window_tokens, 200_000);
            assert_eq!(ctx.snapshot.cached_tokens, 17_200);
            assert_eq!(ctx.snapshot.fresh_tokens, 1_200);
            assert!(ctx.snapshot.counted);
            assert!(ctx.snapshot.cache_hit_percent() > 90.0);
            assert!(!ctx.snapshot.items.is_empty());
        }
        _ => panic!("点击底部上下文仪表盘应打开上下文窗口浮层"),
    }

    // 3. 关闭后通过 `/context` 指令也能打开
    assert!(app.close_agent_modal());
    app.execute_agent_input_text("/context".into());
    assert!(matches!(app.agent.modal, Some(AgentModal::Context(_))));

    let _ = std::fs::remove_dir_all(&dir);
}
