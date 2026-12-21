//! 【Winc Agent】【内置网络搜索结构化卡片端到端回归测试】覆盖：
//! 1. 内置 `web_search` 返回 `DeepSeek` 标准 JSON 时渲染为结构化结果列表（序号、可点击标题、来源域名、日期、双行摘要、筛选胶囊），不再直出原始 JSON；
//! 2. 默认展示前 6 条结果并通过底栏「展开全部」切换展示全部结果，逐条注册 `AgentHit::ToolOpenUrl` 且悬停反馈正常；
//! 3. 右键命中搜索结果条目弹出专属外链菜单（默认浏览器打开、复制链接地址、复制原始输出），支持精准复制单条 URL；
//! 4. 展开态超长搜索卡片向下滚动时与顶部吸顶折叠标题栏无缝联动，报错纯文本与空结果均优雅降级渲染。

use std::path::PathBuf;

use serde_json::json;
use winc_agent::transcript::{Entry, EntryKind};

use super::*;
use crate::app::agent::context_menu::AgentMenuCommand;
use crate::app::agent::fold_state::StickyFoldAction;
use crate::app::agent::AgentHit;

/// 构造最大化 Agent 离屏测试实例。
fn build_v27_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v27-web-search".into());
    app.agent.transcript.title = Some("网络搜索结构化渲染验证".into());
    app.relayout();
    (app, dir)
}

/// 构造包含 `n` 条 `DeepSeek` 标准格式搜索结果的 JSON 输出字符串。
fn sample_search_json(n: usize) -> String {
    let results: Vec<serde_json::Value> = (1..=n)
        .map(|i| {
            json!({
                "title": format!("Rust Async Runtime Benchmark #{i}"),
                "url": format!("https://docs.rs/tokio/latest/tokio/item_{i}/?utm=test"),
                "snippet": format!("Raw snippet {i}"),
                "summary": format!("第 {i} 条优选摘要：介绍 Tokio 异步调度与高并发网络 I/O 优化要点，超出两行时自动截断省略，确保卡片紧凑易扫描。"),
                "site_name": format!("Docs.rs #{i}"),
                "date": format!("2026-11-{:02}T00:00:00+00:00", (i % 28).max(1)),
                "rerank_score": 2.5 - (i as f64 * 0.05),
                "authority": 4
            })
        })
        .collect();
    serde_json::to_string_pretty(&json!({
        "ok": true,
        "provider": "deepseek",
        "fallback_used": false,
        "query": "tokio async runtime",
        "count": n,
        "results": results,
        "attempts": ["deepseek: ok"]
    }))
    .unwrap()
}

#[test]
fn web_search_card_renders_structured_results_links_expand_all_and_right_click_menu() {
    let (mut app, dir) = build_v27_app("agent-v27-web-search", false);

    // 1. 注入用户提问 + 内置 `web_search`（9 条结构化 JSON 结果 + 域名/语言/日期筛选参数）
    app.agent.transcript.entries.push(Entry {
        id: 5001,
        text: "帮我搜一下 Tokio 异步运行时最新基准资料。".into(),
        kind: EntryKind::User { images: Vec::new(), steer: false },
    });
    app.agent.transcript.entries.push(Entry {
        id: 5002,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "call-ws-5002".into(),
            name: "web_search".into(),
            title: "web_search: tokio async runtime".into(),
            kind: "search".into(),
            status: "completed".into(),
            raw_input: Some(json!({
                "query": "tokio async runtime",
                "include_domains": ["docs.rs", "github.com"],
                "languages": ["zh", "en"],
                "after": "2026-01-01"
            })),
            output: sample_search_json(9),
            diffs: Vec::new(),
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    app.agent.transcript.entries.push(Entry {
        id: 5003,
        text: "以上为检索到的核心文档与基准说明。".into(),
        kind: EntryKind::Assistant { done_line: None },
    });

    // 2. 默认折叠态：单行紧凑展示，不应暴露内部链接热区
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 0.0;
    paint(&mut app);
    let head_collapsed = app
        .hits
        .agent
        .hit_rect(AgentHit::ToolToggle(5002))
        .expect("折叠态 web_search 应渲染可点击单行标题");
    assert!(
        head_collapsed.h <= 28.0,
        "折叠态网络搜索行应保持紧凑高度：h={}",
        head_collapsed.h
    );
    assert!(
        app.hits.agent.url_targets.is_empty(),
        "折叠态不应注册搜索结果外链热区"
    );

    // 3. 点击展开：默认展示前 6 条结果并呈现「展开全部 9 条结果」底栏
    click(
        &mut app,
        (
            head_collapsed.x + 24.0,
            head_collapsed.y + head_collapsed.h / 2.0,
        ),
    );
    paint(&mut app);
    assert!(app.agent.expanded_tools.contains(&5002));
    assert_eq!(
        app.hits.agent.url_targets.len(),
        6,
        "默认展开应展示前 6 条可点击网页结果"
    );
    assert_eq!(
        app.hits.agent.url_targets[0],
        "https://docs.rs/tokio/latest/tokio/item_1/?utm=test"
    );
    let url0_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ToolOpenUrl(0))
        .expect("第 1 条搜索结果应注册 ToolOpenUrl 热区");
    let expand_all_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ToolOutputExpand(5002))
        .expect("超出 6 条结果时底部应渲染「展开全部」按钮");

    // 4. 悬停第 1 条结果：指针样式与悬停提示均有效；右键弹出专属外链菜单并验证复制链接
    let u0_pt = (url0_r.x + 48.0, url0_r.y + url0_r.h / 2.0);
    app.on_mouse_move(u0_pt.0, u0_pt.1);
    paint(&mut app);
    assert_eq!(app.pointer.hover, Hover::Agent(AgentHit::ToolOpenUrl(0)));
    assert!(AgentHit::ToolOpenUrl(0).is_pointer());
    assert!(AgentHit::ToolOpenUrl(0).has_tooltip());

    right_click(&mut app, u0_pt);
    let cmds = menu_commands(&app);
    assert!(
        cmds.contains(&(MenuCommand::OpenWithDefaultApp, true)),
        "搜索结果右键菜单应包含默认浏览器打开：{cmds:?}"
    );
    assert!(
        cmds.contains(&(MenuCommand::CopyLinkUrl, true)),
        "搜索结果右键菜单应包含复制链接地址：{cmds:?}"
    );
    assert!(
        cmds.contains(&(MenuCommand::Agent(AgentMenuCommand::CopyToolOutput), true)),
        "搜索结果右键菜单应保留复制原始输出入口：{cmds:?}"
    );
    app.run_menu_command(MenuCommand::CopyLinkUrl);
    assert_eq!(
        app.clipboard_text().as_deref(),
        Some("https://docs.rs/tokio/latest/tokio/item_1/?utm=test"),
        "执行复制链接后剪贴板应写入精确 URL"
    );

    // 5. 点击「展开全部 9 条结果」：展开并渲染全部 9 条结果
    let collapsed_card_h = app
        .hits
        .agent
        .tool_rects
        .iter()
        .find(|(_, eid)| *eid == 5002)
        .map(|(r, _)| r.h)
        .unwrap_or(0.0);
    click(
        &mut app,
        (
            expand_all_r.x + 30.0,
            expand_all_r.y + expand_all_r.h / 2.0,
        ),
    );
    paint(&mut app);
    assert!(app.agent.expanded_full_outputs.contains(&5002));
    assert!(
        app.agent.timeline_max_scroll > 100.0,
        "全部展开 9 条搜索结果后时间线应可向下滚动"
    );
    let expanded_card_h = app
        .hits
        .agent
        .tool_rects
        .iter()
        .find(|(_, eid)| *eid == 5002)
        .map(|(r, _)| r.h)
        .unwrap_or(0.0);
    assert!(
        expanded_card_h >= collapsed_card_h,
        "展开全部 9 条结果后卡片高度不应小于 6 条态"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn web_search_card_integrates_with_sticky_fold_and_falls_back_on_error_text() {
    let (mut app, dir) = build_v27_app("agent-v27-sticky-and-fallback", true);
    // 【Agent】【搜索标题】固定本例断言使用的中文标签，避免读取开发机的英文偏好
    app.agent.prefs.tool_labels = winc_agent::transcript::ToolLabelStyle::Zh;

    // 1. 构造全部展开的 10 条搜索结果 + 报错纯文本搜索 + 空结果搜索（深色主题一并覆盖）
    app.agent.transcript.entries.push(Entry {
        id: 6001,
        text: "检索网络搜索吸顶联动与异常降级场景。".into(),
        kind: EntryKind::User { images: Vec::new(), steer: false },
    });
    app.agent.transcript.entries.push(Entry {
        id: 6002,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "call-ws-6002".into(),
            name: "web_search".into(),
            title: "web_search: deepseek search api".into(),
            kind: "search".into(),
            status: "completed".into(),
            raw_input: Some(json!({ "query": "deepseek search api" })),
            output: sample_search_json(10),
            diffs: Vec::new(),
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    app.agent.transcript.entries.push(Entry {
        id: 6003,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "call-ws-6003".into(),
            name: "web_search".into(),
            title: "web_search: rate limit test".into(),
            kind: "search".into(),
            status: "failed".into(),
            raw_input: Some(json!({ "query": "rate limit test" })),
            output: "[deepseek HTTP 429] rate limit exceeded".into(),
            diffs: Vec::new(),
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    app.agent.transcript.entries.push(Entry {
        id: 6004,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "call-ws-6004".into(),
            name: "web_search".into(),
            title: "web_search: empty query hit".into(),
            kind: "search".into(),
            status: "completed".into(),
            raw_input: Some(json!({ "query": "empty query hit" })),
            output: r#"{"ok":true,"provider":"deepseek","count":0,"results":[]}"#.into(),
            diffs: Vec::new(),
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    app.agent.transcript.entries.push(Entry {
        id: 6005,
        text: (1..=14)
            .map(|i| format!("收尾说明第 {i} 段：确保末尾可继续滚动验证。"))
            .collect::<Vec<_>>()
            .join("\n\n"),
        kind: EntryKind::Assistant { done_line: None },
    });

    app.agent.expanded_tools.insert(6002);
    app.agent.expanded_full_outputs.insert(6002);
    app.agent.expanded_tools.insert(6003);
    app.agent.expanded_tools.insert(6004);
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 320.0;
    paint(&mut app);

    // 2. 滚入超长展开网络搜索卡片中部：吸顶折叠栏应以结构化标题接管而非原始 JSON
    let fold_r = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyFoldCollapse)
        .expect("超长展开网络搜索卡片向下滚动时应触发吸顶折叠标题栏");
    let target = app
        .hits
        .agent
        .sticky_fold
        .clone()
        .expect("应记录网络搜索卡片的吸顶折叠目标");
    assert_eq!(target.action, StickyFoldAction::Tool(6002));
    assert!(
        target.tooltip.contains("联网搜索 · deepseek search api"),
        "吸顶折叠栏应使用清洗后的网络搜索标题：{}",
        target.tooltip
    );

    // 3. 点击吸顶栏一键收起该搜索卡片
    click(&mut app, (fold_r.x + fold_r.w / 2.0, fold_r.y + fold_r.h / 2.0));
    assert!(
        !app.agent.expanded_tools.contains(&6002),
        "点击吸顶栏后网络搜索卡片应收起"
    );

    // 4. 滚至底部确保报错纯文本卡片与空结果卡片均完成绘制且零异常外链误注册
    app.agent.timeline_scroll = app.agent.timeline_max_scroll;
    paint(&mut app);
    assert!(
        app.hits.agent.url_targets.is_empty(),
        "报错纯文本卡片与空结果卡片不应误注册外链热区"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
