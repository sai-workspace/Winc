//! 【Jev】【路由截图】核对两种主题下的折叠、预选明细与降级信息。

use super::*;
use crate::app::agent::AgentHit;

/// 【Jev】【路由交互】无参数，验证点击前后明细占用高度及下一条工具的热区，无返回值。
#[test]
fn route_toggle_reflows_scores_and_degraded_output() {
    for dark in [false, true] {
        let name = if dark {
            "jev-route-dark"
        } else {
            "jev-route-light"
        };
        let dir = sample_folder(name);
        let mut app = app_with(&dir, dark);
        app.agent.open = true;
        app.agent.activated = true;
        app.agent.maximized = true;
        app.agent.motion = None;
        app.agent.grow = None;
        app.agent.auto_follow = false;
        app.agent.transcript.session_id = Some(name.into());
        app.relayout();
        // 1. 构造包含预选和降级两类结果的工具记录
        let mut route = |id: &str, status: &str, title: &str, output: &str| {
            app.agent.transcript.upsert_tool(
                id.into(),
                Some("jev_route".into()),
                Some(title.into()),
                Some("jev_route".into()),
                Some(status.into()),
                None,
                Some(output.into()),
                Vec::new(),
            )
        };
        let first = route(
            "route",
            "completed",
            "工具 worker · 技能 fast-context (92ms)",
            "阶段: 回合前导预选 | 候选: 27（工具 12 / 技能 10 / 记忆 5）| 阈值: 0.65 | 耗时: 92ms\n命中结果 (2 项):\n  [工具] worker  p=0.98\n  [技能] fast-context  p=0.82\n未达标参考（按概率降序）:\n  [记忆] 最近工作区  p=0.54",
        );
        let second = route(
            "fallback",
            "degraded",
            "评估降级，直连主模型 (820ms)",
            "状态: 已安全跳过预选并继续主对话\n耗时: 820ms\n原因: 超时",
        );
        paint(&mut app);
        let header = |app: &App, id| app.hits.agent.hit_rect(AgentHit::ToolToggle(id)).unwrap();
        let before = header(&app, second).y;
        let first_head = header(&app, first);
        assert!(first_head.h <= 28.0);
        // 2. 展开预选与降级卡片，再次收起验证原位恢复
        click(&mut app, (first_head.x + 25.0, first_head.y + 12.0));
        shoot_if_asked(&mut app, name);
        let fallback = header(&app, second);
        assert!(fallback.y > before + 120.0);
        click(&mut app, (fallback.x + 25.0, fallback.y + 12.0));
        paint(&mut app);
        assert!(app.agent.expanded_tools.contains(&second));
        click(&mut app, (first_head.x + 25.0, first_head.y + 12.0));
        paint(&mut app);
        assert!((header(&app, second).y - before).abs() < 2.0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
