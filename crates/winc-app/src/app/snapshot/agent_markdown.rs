//! 【Winc Agent】【Markdown 排版】验证会话中的代码折行、图表、公式与代码回退。

use super::*;
use crate::app::agent::AgentHit;
use winc_typeset::Item;

/// 【Winc Agent】【排版测试】接收离屏窗口与最大化标记，返回已开始一轮回复的应用。
fn conversation(mut app: App, maximized: bool) -> App {
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = maximized;
    app.agent.width = 380.0;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("diagram-test".into());
    app.agent.transcript.title = Some("任务流程".into());
    app.agent.transcript.begin_turn();
    app.relayout();
    app
}

/// 【Winc Agent】【代码折行】无参数，验证切换到窄栏后长行仍在卡片内且保留原文，无返回值。
#[test]
fn long_diff_wraps_with_the_card_and_preserves_source() {
    let mut app = conversation(blank_app(true), true);
    let path = "src/com/android/systemui/statusbar/NotificationShadeDepthController.kt";
    let code = format!("diff --git a/{path} b/{path}\n-old\n+new");
    app.agent
        .transcript
        .append_assistant(&format!("```diff\n{code}\n```"));

    // 1. 【Winc Agent】【代码折行】先按宽列排版，再停靠到侧栏，逐段核对实际文字边界
    let mut wide_height = 0.0;
    for (maximized, name) in [(true, "agent-diff-wide"), (false, "agent-diff-docked")] {
        app.agent.maximized = maximized;
        shoot_if_asked(&mut app, name);
        let (card, _) = app.hits.agent.code_block_rects[0];
        let cached = app.agent.markdown_cache.entries.values().next().unwrap();
        let (_, left, block) = &cached.blocks[0];
        let mut rendered = String::new();
        for item in &block.items {
            if let Item::Text { text, .. } = item {
                let right = left + item.span_x().1;
                assert!(right <= card.w, "文字右端 {right} 超出卡片宽度 {}", card.w);
                rendered.push_str(text);
            }
        }
        assert_eq!(rendered, code.replace('\n', ""));
        if maximized {
            wide_height = card.h;
            // 【Winc Agent】【代码折行】打开文档后切换到编辑器模式，确保会话实际停靠到侧栏
            app.editor.new_untitled();
        } else {
            assert!(card.w <= app.agent.width);
            assert!(card.h > wide_height, "窄栏折行后应增加卡片高度");
        }
    }

    // 2. 【Winc Agent】【代码折行】视觉折行不应给选区、复制或插入的源码增加换行符
    assert!(app.select_all_agent_assistant_entry());
    assert_eq!(app.agent_selected_text().as_deref(), Some(code.as_str()));
    let (_, cid) = app.hits.agent.code_block_rects[0];
    app.handle_agent_hit_click(AgentHit::CodeCopy(cid), 0.0, 0.0);
    assert_eq!(app.clipboard.copied.as_deref(), Some(code.as_str()));
    app.handle_agent_hit_click(AgentHit::CodeInsert(cid), 0.0, 0.0);
    let inserted = app.editor.active().unwrap().text().rope().unwrap();
    assert_eq!(inserted.to_string(), code);
}

/// 【Winc Agent】【图表测试】检查窗口中唯一的回复，确认图形可见、代码可复制，无返回值。
fn assert_diagram(app: &App) {
    let cached = app.agent.markdown_cache.entries.values().next().unwrap();
    let (_, _, diagram) = cached
        .blocks
        .iter()
        .find(|(_, _, block)| {
            block
                .items
                .iter()
                .any(|item| matches!(item, Item::Code { diagram: true, .. }))
        })
        .expect("应识别 Mermaid 图表");
    assert!(diagram.height.is_finite() && diagram.height > 0.0);
    assert!(
        diagram
            .items
            .iter()
            .any(|item| matches!(item, Item::Text { .. }))
    );
    assert!(
        !diagram.items.iter().any(|item| matches!(item,
            Item::Link { url, .. } if url.starts_with(winc_typeset::DETAILS)
        )),
        "会话图表不能折叠为预览专用的展开按钮"
    );
    assert!(
        app.hits
            .agent
            .code_blocks
            .iter()
            .any(|(_, text)| text.starts_with("flowchart") || text.starts_with("sequenceDiagram"))
    );
}

/// 【Winc Agent】【流式回复】无参数，验证追加公式后仍保留流程图和公式图元，无返回值。
#[test]
fn streamed_flowchart_and_math_render_together() {
    let mut app = conversation(blank_app(false), true);
    // 1. 在生成期间排版完整图表和其后的文字
    app.agent.transcript.append_assistant(
        "请求经过以下步骤。\n\n```mermaid\nflowchart LR\nA[提交请求] --> B{需要审批}\nB -->|是| C[等待确认]\nB -->|否| D[执行任务]\nC --> D\n```\n\n成功率",
    );
    paint(&mut app);
    assert_diagram(&app);
    // 2. 追加公式并复用图表所在的排版前缀
    app.agent
        .transcript
        .append_assistant("的计算方式如下。\n\n$$\nP = \\frac{n_{ok}}{n_{total}}\n$$\n");
    app.agent.transcript.finish_turn("test", "end_turn", None);
    shoot_if_asked(&mut app, "agent-flow-math");
    assert_diagram(&app);
    let cached = app.agent.markdown_cache.entries.values().next().unwrap();
    let formula = &cached.blocks.last().unwrap().2;
    assert!(
        formula
            .items
            .iter()
            .any(|item| matches!(item, Item::Spot { .. }))
    );
    assert!(
        formula
            .items
            .iter()
            .any(|item| matches!(item, Item::Text { .. }))
    );
}

/// 【Winc Agent】【窄屏会话】无参数，验证时序图和不支持的图表源码分别显示，无返回值。
#[test]
fn docked_sequence_and_unsupported_fence() {
    let dir = sample_folder("agent-diagram-dock");
    let mut app = conversation(app_with(&dir.join("short.rs"), true), false);
    app.agent.transcript.append_assistant(
        "```mermaid\nsequenceDiagram\nAlice->>Bob: Request\nBob-->>Alice: Result\n```\n\n```mermaid\nunknownDiagram\nA --> B\n```",
    );
    app.agent.transcript.finish_turn("test", "end_turn", None);
    shoot_if_asked(&mut app, "agent-sequence");
    assert!(app.hits.agent.composer_card.unwrap().w <= 380.0);
    assert_diagram(&app);
    let cached = app.agent.markdown_cache.entries.values().next().unwrap();
    assert!(
        cached
            .blocks
            .last()
            .unwrap()
            .2
            .items
            .iter()
            .any(|item| matches!(
                item, Item::Code { diagram: false, text, .. } if text.contains("unknownDiagram")
            ))
    );
    drop(app);
    std::fs::remove_dir_all(dir).unwrap();
}
