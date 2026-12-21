//! 【Winc Agent】【上下文窗口详情钻取回归测试】覆盖：
//! 1. 总览页明细行、Treemap 区块、400 格网格与图例点击下钻至系统提示词全文、工具描述与 JSON Schema、
//!    技能块、运行期提醒、读取文件、工具结果与对话轮次；
//! 2. 手风琴展开/折叠、切换「查看全部{分类}」、单段与全文一键复制、滚轮滚动、`Esc` 优先返回总览；
//! 3. 超长正文渐进揭示（`展开更多 · 剩余 N 字符`）与复制始终保留完整未截断正文；
//! 4. 异步 `SystemPromptSnapshot` 到达时无缝刷新已打开的详情视图，以及亮/暗主题离屏截图验证。

use std::path::PathBuf;

use serde_json::json;
use winc_agent::acp::{AcpEvent, SystemPromptSnapshot, ToolDefinitionSnapshot, TurnUsage};

use super::*;
use crate::app::agent::context_detail::{
    ContextDetailHit, ContextDetailScope, ContextPieceRole, DEFAULT_REVEAL_CHARS, REVEAL_STEP_CHARS,
};
use crate::app::agent::context_window::{ContextCategory, ContextViewMode};
use crate::app::agent::{AgentHit, AgentModal};

/// 构造用于上下文详情测试的离屏最大化 Agent 应用实例。
fn build_detail_app(name: &str, dark: bool) -> (App, PathBuf) {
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

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 截图，否则执行完整渲染验证。
fn shoot_detail(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

/// 构造包含真实系统提示词、工具 Schema、技能块、运行期提醒与对话流的测试会话状态。
fn seed_rich_context_session(app: &mut App, dir: &Path) {
    app.agent.transcript.session_id = Some("sess-ctx-detail-01".into());
    app.agent.transcript.title = Some("上下文窗口详情钻取".into());
    app.agent.last_system_prompt = Some(SystemPromptSnapshot {
        session_id: "sess-ctx-detail-01".into(),
        model_label: "workbuddy/deepseek-v4.1".into(),
        api_protocol: "openai-responses".into(),
        execution_mode: "default".into(),
        tool_mode: "direct".into(),
        cwd: dir.to_string_lossy().into_owned(),
        frozen: true,
        instruction_file: Some("AGENTS.md (1280 字符)".into()),
        system_prompt: concat!(
            "## Identity\n",
            "You are an expert Rust and GUI systems engineer inside Winc.\n\n",
            "## Architecture Rules\n",
            "1. Keep every source file focused and under 750 lines.\n",
            "2. Always verify changes with clippy and offscreen snapshot tests.\n\n",
            "<available_skills>\n",
            "- fast-context: Semantic codebase retrieval via Rust CLI\n",
            "- code-review: Two-axis standards and spec review\n",
            "</available_skills>\n\n",
            "## Safety\n",
            "Never bypass access controls or emit destructive shell commands without confirmation."
        )
        .to_owned(),
        system_prompt_tokens: 2_600,
        direct_tools_tokens: 5_400,
        runtime_contexts: vec![
            "<runtime-context>\nbranch=feat/winc-agent\ndirty_files=4\n</runtime-context>".into(),
        ],
        direct_tools: vec![
            ToolDefinitionSnapshot {
                name: "mcp__t3_code__search".into(),
                namespace: "mcp".into(),
                description: "按语义与调用关系检索工作区代码片段，支持按路径过滤与数量限制。".into(),
                parameters_json: serde_json::to_string_pretty(&json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "检索关键词或语义描述" },
                        "limit": { "type": "integer", "default": 20 }
                    },
                    "required": ["query"]
                }))
                .unwrap(),
                estimated_tokens: 2_400,
                direct: true,
                unlocked: true,
            },
            ToolDefinitionSnapshot {
                name: "mcp__t3_code__outline".into(),
                namespace: "mcp".into(),
                description: "提取指定源文件的符号层级大纲（结构体、枚举与方法签名）。".into(),
                parameters_json: serde_json::to_string_pretty(&json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "相对或绝对文件路径" }
                    },
                    "required": ["path"]
                }))
                .unwrap(),
                estimated_tokens: 1_400,
                direct: true,
                unlocked: true,
            },
            ToolDefinitionSnapshot {
                name: "read_file".into(),
                namespace: "fs".into(),
                description: "读取本地文本文件指定行范围内容。".into(),
                parameters_json: serde_json::to_string_pretty(&json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "start_line": { "type": "integer" },
                        "end_line": { "type": "integer" }
                    },
                    "required": ["path"]
                }))
                .unwrap(),
                estimated_tokens: 900,
                direct: true,
                unlocked: true,
            },
            ToolDefinitionSnapshot {
                name: "edit_file".into(),
                namespace: "fs".into(),
                description: "按精确文本匹配局部替换目标文件内容。".into(),
                parameters_json: serde_json::to_string_pretty(&json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "target": { "type": "string" },
                        "replacement": { "type": "string" }
                    },
                    "required": ["path", "target", "replacement"]
                }))
                .unwrap(),
                estimated_tokens: 700,
                direct: true,
                unlocked: true,
            },
        ],
        deferred_tools: vec![ToolDefinitionSnapshot {
            name: "git_status".into(),
            namespace: "git".into(),
            description: "检查当前 Git 仓库工作树与暂存区变更状态。".into(),
            parameters_json: "{\n  \"type\": \"object\",\n  \"properties\": {}\n}".into(),
            estimated_tokens: 320,
            direct: false,
            unlocked: true,
        }],
        skills_summary: "共 2 (索引 2 · 隐藏 0)".into(),
    });

    app.agent
        .transcript
        .push_user("请核对上下文窗口并支持点击查看系统提示词与工具内容。".into(), Vec::new());
    app.agent
        .transcript
        .append_thought("先检查上下文快照结构和工具定义字段，确认 parameters_json 已下发。");
    app.agent.transcript.upsert_tool(
        "read-1".into(),
        Some("read_file".into()),
        Some("read_file crates/winc-app/src/view/header.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        Some(json!({ "path": "crates/winc-app/src/view/header.rs" })),
        Some("pub fn draw_header() {\n    // header layout\n}\n".repeat(12)),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "bash-1".into(),
        Some("bash".into()),
        Some("cargo test -p winc-app --lib agent".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(json!({ "command": "cargo test -p winc-app --lib agent" })),
        Some("running 53 tests\ntest result: ok. 53 passed; 0 failed\n".into()),
        Vec::new(),
    );
    app.agent
        .transcript
        .append_assistant("已完成上下文窗口详情钻取视图，可直接点击任意明细或区块查看全文。");

    app.agent.transcript.context_used = 36_800;
    app.agent.transcript.context_window = 200_000;
    for used in [12_400, 24_800, 36_800] {
        app.agent.transcript.record_context_usage(used, 1_048_576);
    }
    app.agent.context_requests = 6;
    app.agent.last_turn_usage = Some(TurnUsage {
        input_tokens: 1_800,
        output_tokens: 520,
        thought_tokens: 180,
        cached_read_tokens: 35_000,
        total_tokens: 37_500,
    });
}

#[test]
fn context_detail_prompt_and_tools_drilldown_and_copy() {
    let (mut app, dir) = build_detail_app("agent-v15-context-detail", false);
    seed_rich_context_session(&mut app, &dir);

    // 1. 先绘制主界面记录输入台位置，再打开上下文窗口总览
    paint(&mut app);
    app.open_agent_context_window();
    shoot_detail(&mut app, "agent-v15-context-overview-light");

    let (sys_idx, tools_idx, bash_idx, turn_idx) = {
        let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() else {
            panic!("应处于上下文窗口浮层");
        };
        let sys_idx = ctx
            .snapshot
            .items
            .iter()
            .position(|it| it.category == ContextCategory::SystemPrompt)
            .expect("应包含系统提示词明细项");
        let tools_idx = ctx
            .snapshot
            .items
            .iter()
            .position(|it| it.category == ContextCategory::Tools && it.name == "t3_code")
            .expect("应包含 t3_code 工具分组");
        let bash_idx = ctx
            .snapshot
            .items
            .iter()
            .position(|it| it.category == ContextCategory::ToolResults)
            .expect("应包含工具结果明细项");
        let turn_idx = ctx
            .snapshot
            .items
            .iter()
            .position(|it| it.category == ContextCategory::Conversation)
            .expect("应包含会话轮次");
        (sys_idx, tools_idx, bash_idx, turn_idx)
    };

    assert!(
        app.hits.agent.hit_rect(AgentHit::ContextRow(sys_idx)).is_some(),
        "总览明细行应注册可点击下钻命中区"
    );

    // 2. 点击「系统提示词」行，验证直达提示词全文、复制与 Esc 返回总览
    app.handle_agent_hit_click(AgentHit::ContextRow(sys_idx), 0.0, 0.0);
    shoot_detail(&mut app, "agent-v15-context-detail-prompt-light");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ContextDetail(ContextDetailHit::Back))
            .is_some(),
        "详情页顶栏应提供返回按钮"
    );
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::CopyPiece(sys_idx, 0)),
        0.0,
        0.0,
    );
    let copied_sys = app.clipboard.copied.clone().expect("点击复制应写入剪贴板");
    assert!(copied_sys.contains("expert Rust and GUI systems engineer"));
    assert!(
        !copied_sys.contains("<available_skills>"),
        "系统提示词正文应已剥离 <available_skills> 避免与技能分类重复"
    );

    // 按 Esc 优先回退至总览而不直接关闭上下文弹窗
    assert!(app.handle_agent_context_escape());
    match app.agent.modal.as_ref() {
        Some(AgentModal::Context(ctx)) => assert!(ctx.detail.is_none()),
        _ => panic!("从详情页按 Esc 应回到上下文总览页"),
    }

    // 3. 点击 `t3_code` 工具分组，校验展示每个工具描述与 JSON 参数 Schema、折叠与「查看全部工具」
    app.handle_agent_hit_click(AgentHit::ContextRow(tools_idx), 0.0, 0.0);
    shoot_detail(&mut app, "agent-v15-context-detail-tools-light");

    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ContextDetail(ContextDetailHit::ToggleEntry(0)))
            .is_some(),
        "工具分组详情应渲染首条工具手风琴头"
    );
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::CopyPiece(tools_idx, 0)),
        0.0,
        0.0,
    );
    let copied_tool = app.clipboard.copied.clone().expect("应成功复制单个工具定义");
    assert!(copied_tool.contains("=== 工具描述 ==="));
    assert!(copied_tool.contains("=== 参数 Schema (JSON) ==="));
    assert!(copied_tool.contains("\"query\""));

    // 折叠再展开第一项工具卡片
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::ToggleEntry(0)),
        0.0,
        0.0,
    );
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert!(!ctx.detail.as_ref().unwrap().expanded.contains(&0));
    }
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::ToggleEntry(0)),
        0.0,
        0.0,
    );
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert!(ctx.detail.as_ref().unwrap().expanded.contains(&0));
    }

    // 切换至「查看全部工具」分类汇总视图并校验滚轮滚动
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ContextDetail(ContextDetailHit::ShowCategoryAll))
            .is_some(),
        "存在多个工具分组时应显示「查看全部工具」按钮"
    );
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::ShowCategoryAll),
        0.0,
        0.0,
    );
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert_eq!(
            ctx.detail.as_ref().map(|d| d.scope),
            Some(ContextDetailScope::Category(ContextCategory::Tools))
        );
    }
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::ToggleExpandAll),
        0.0,
        0.0,
    );
    shoot_detail(&mut app, "agent-v15-context-detail-tools-all-light");
    let card = app.hits.agent.modal_card.expect("应存在浮卡外框");
    assert!(app.agent_wheel((card.x + 60.0, card.y + 120.0), 0.0, -96.0, false));
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert!(ctx.detail.as_ref().unwrap().scroll > 0.0);
    }

    // 4. 校验工具结果与对话轮次均携带真实入参/输出/思考片段
    app.handle_agent_hit_click(AgentHit::ContextRow(bash_idx), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::ContextDetail(ContextDetailHit::CopyAll), 0.0, 0.0);
    let copied_bash = app.clipboard.copied.clone().unwrap();
    assert!(copied_bash.contains("=== 调用参数 ==="));
    assert!(copied_bash.contains("cargo test -p winc-app --lib agent"));
    assert!(copied_bash.contains("53 passed"));

    app.handle_agent_hit_click(AgentHit::ContextRow(turn_idx), 0.0, 0.0);
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        let roles: Vec<ContextPieceRole> = ctx.snapshot.items[turn_idx]
            .pieces
            .iter()
            .map(|p| p.role)
            .collect();
        assert!(roles.contains(&ContextPieceRole::User));
        assert!(roles.contains(&ContextPieceRole::Thinking));
        assert!(roles.contains(&ContextPieceRole::ToolCall));
        assert!(roles.contains(&ContextPieceRole::Assistant));
    }

    // 5. 暗色主题下钻工具定义快照
    app.palette = std::sync::Arc::new(winc_theme::DARK.clone());
    app.handle_agent_hit_click(AgentHit::ContextRow(tools_idx), 0.0, 0.0);
    shoot_detail(&mut app, "agent-v15-context-detail-tools-dark");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_detail_treemap_grid_long_text_reveal_and_async_refresh() {
    let (mut app, dir) = build_detail_app("agent-v15-context-reveal", false);
    seed_rich_context_session(&mut app, &dir);

    // 1. 注入超长读取文件正文（超过默认 12,000 字符阈值），校验渐进揭示与全量复制
    let big_content = "fn process_frame(idx: usize) { /* long body */ }\n".repeat(520);
    assert!(big_content.chars().count() > DEFAULT_REVEAL_CHARS);
    app.agent.transcript.upsert_tool(
        "read-big".into(),
        Some("read_file".into()),
        Some("read_file crates/winc-app/src/view/big.rs".into()),
        Some("read".into()),
        Some("completed".into()),
        Some(json!({ "path": "crates/winc-app/src/view/big.rs" })),
        Some(big_content.clone()),
        Vec::new(),
    );

    paint(&mut app);
    app.open_agent_context_window();
    paint(&mut app);

    // 2. 点击 Treemap 区块直接进入详情页，再点击返回
    assert!(!app.hits.agent.context_tile_tips.is_empty());
    app.handle_agent_hit_click(AgentHit::ContextTile(0), 0.0, 0.0);
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert!(ctx.detail.is_some(), "点击 Treemap 区块应直接打开详情视图");
    }
    app.handle_agent_hit_click(AgentHit::ContextDetail(ContextDetailHit::Back), 0.0, 0.0);
    paint(&mut app);

    // 3. 切换 400 格单元网格并点击分类色块打开「技能」详情
    app.handle_agent_hit_click(AgentHit::ContextViewMode(true), 0.0, 0.0);
    paint(&mut app);
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert_eq!(ctx.view_mode, ContextViewMode::Grid);
    }
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ContextDetail(ContextDetailHit::OpenCategory(
                ContextCategory::Skills
            )))
            .is_some(),
        "400 格网格与图例应注册点击进入「技能」详情的命中区"
    );
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::OpenCategory(ContextCategory::Skills)),
        0.0,
        0.0,
    );
    app.handle_agent_hit_click(AgentHit::ContextDetail(ContextDetailHit::CopyAll), 0.0, 0.0);
    assert!(
        app.clipboard
            .copied
            .as_deref()
            .unwrap_or_default()
            .contains("<available_skills>"),
        "点击技能分类应直接展示并可复制 <available_skills> 原文"
    );

    // 4. 打开超大读取文件，校验「展开更多」按钮存在、点击后增量揭示，且复制始终为全量正文
    let big_idx = match app.agent.modal.as_ref() {
        Some(AgentModal::Context(ctx)) => ctx
            .snapshot
            .items
            .iter()
            .position(|it| it.category == ContextCategory::Files && it.name.contains("big.rs"))
            .expect("应存在 big.rs 文件明细项"),
        _ => panic!("上下文弹窗应保持打开"),
    };
    app.handle_agent_hit_click(AgentHit::ContextRow(big_idx), 0.0, 0.0);
    paint(&mut app);

    // 未展开前点击复制，仍必须复制完整未截断全文
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::CopyPiece(big_idx, 0)),
        0.0,
        0.0,
    );
    assert_eq!(app.clipboard.copied.as_deref(), Some(big_content.as_str()));

    // 滚动至当前已揭示正文的底部，验证「展开更多」按钮可见且点击后完成全文揭示
    if let Some(AgentModal::Context(ctx)) = &mut app.agent.modal {
        ctx.detail.as_mut().unwrap().scroll = 20_000.0;
    }
    paint(&mut app);

    let reveal_hit = AgentHit::ContextDetail(ContextDetailHit::RevealMore(big_idx, 0));
    assert!(
        app.hits.agent.hit_rect(reveal_hit).is_some(),
        "超长正文滚至底部后应展示「展开更多」按钮"
    );

    app.handle_agent_hit_click(reveal_hit, 0.0, 0.0);
    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        let d = ctx.detail.as_ref().unwrap();
        assert_eq!(
            d.reveal_limit(big_idx, 0),
            DEFAULT_REVEAL_CHARS + REVEAL_STEP_CHARS
        );
    }
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(reveal_hit).is_none(),
        "全文揭示完毕后「展开更多」按钮应自动隐藏"
    );

    // 5. 验证在详情页打开状态下收到异步 `SystemPromptSnapshot` 时无缝重绑定且不丢失详情态
    app.handle_agent_hit_click(
        AgentHit::ContextDetail(ContextDetailHit::OpenCategory(ContextCategory::SystemPrompt)),
        0.0,
        0.0,
    );
    app.agent.pending_context_refresh = true;
    let mut updated_snap = app.agent.last_system_prompt.clone().unwrap();
    updated_snap.system_prompt = "## Updated Prompt\nRefreshed live from builtin kernel.".into();
    app.handle_agent_acp_event("builtin", AcpEvent::SystemPromptSnapshot(updated_snap));

    if let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() {
        assert!(ctx.detail.is_some(), "异步刷新快照后应保持在详情页");
        let sys_item = ctx
            .snapshot
            .items
            .iter()
            .find(|it| it.category == ContextCategory::SystemPrompt)
            .unwrap();
        assert!(sys_item.pieces[0].text.contains("Refreshed live from builtin kernel."));
    } else {
        panic!("上下文弹窗不应被关闭");
    }

    let _ = std::fs::remove_dir_all(&dir);
}
/// 【上下文窗口】【趋势悬停】无参数，验证底栏趋势曲线注册请求点命中区并生成悬停请求详情文案。
///
/// 输入:
/// - 无
///
/// 输出:
/// - 无
#[test]
fn context_history_curve_registers_points_and_hover_tooltip() {
    let (mut app, dir) = build_detail_app("agent-v15-context-history", false);
    seed_rich_context_session(&mut app, &dir);
    paint(&mut app);
    app.open_agent_context_window();
    paint(&mut app);

    let (used, window) = match app.agent.modal.as_ref() {
        Some(AgentModal::Context(ctx)) => {
            let p = ctx.snapshot.history_points.get(1).expect("应保留请求级上下文历史点");
            assert_eq!(ctx.snapshot.history_points.len(), 3);
            (p.used_tokens, p.window_tokens)
        }
        _ => panic!("应打开上下文窗口浮层"),
    };
    for i in 0..3 {
        assert!(
            app.hits.agent.hit_rect(AgentHit::ContextHistoryPoint(i)).is_some(),
            "趋势曲线请求点 {i} 应注册悬停命中区"
        );
    }
    let label = crate::app::agent::context_window::history_point_label(1, used, window);
    assert!(
        label.starts_with("第 2 个请求：24.8K /") && label.contains('（'),
        "悬停提示应展示该请求用量与占比: {label}"
    );
    app.pointer.hover = crate::app::Hover::Agent(AgentHit::ContextHistoryPoint(1));
    paint(&mut app);

    let _ = std::fs::remove_dir_all(&dir);
}
