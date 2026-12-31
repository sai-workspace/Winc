//! 【Winc Agent】【GUI 全链路性能调优回归测试】覆盖：
//! 1. 动画空闲门控：`close_agent` 清空滚动目标、面板关闭/禁用动画/等待审批/空闲 Goal 时 `agent_animating()` 严格为 `false`；
//! 2. 只读回合零工作区刷新：`PromptFinished` 仅在写/命令工具执行后推进 `path_probe.epoch()`，纯只读回合不失效路径缓存；
//! 3. 流式 Markdown 增量前缀块复用与 LRU 上限：追加文本时已完成前置块复用同一 `Arc<LaidBlock>` 指针，缓存槽位严格 `<= 160`；
//! 4. 负缓存与弹窗缓存：损坏图片写入 `image_decode_failed` 避免重复解码、`/tree` `display_rows` 缓存复用且切换后失效、
//!    同品牌模型图标 `mark_waiting_in_flight` 合并去重；
//! 5. 大时间线 + 展开 Read/Command 卡片 + 多弹窗连续绘制稳定且高效。

use std::sync::Arc;
use std::time::Instant;

use winc_agent::ModelLogoFetchResult;
use winc_agent::acp::{
    AcpEvent, PermissionOption, PermissionRequest, SessionTreeNode, SessionTreeNodeKind,
    SessionTreeSnapshot, SessionUpdate, ThreadGoal, ThreadGoalStatus, ToolDiff,
};
use winc_agent::transcript::{EntryKind, ImageChip, ThoughtDisplay};

use super::*;
use crate::app::agent::modals::PermissionModalState;
use crate::app::agent::model_logos::ModelLogoCache;
use crate::app::agent::typeset_cache::MAX_MARKDOWN_CACHE_ENTRIES;

#[test]
fn animation_idle_gates_and_close_agent_prevent_background_redraw_loops() {
    let dir = sample_folder("agent-v25-anim-idle");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.motion = None;
    app.agent.grow = None;

    // 1. 仅空闲打开时绝不触发持续重绘
    assert!(!app.agent_animating(), "空闲面板不应触发持续动画");

    // 2. 开启 busy 时应激活流光动画，但关闭动画偏好后必须立即静默
    app.agent.busy = true;
    assert!(app.agent_animating(), "busy 且面板可见时应启用动画");
    app.config.ui_animations = Some(false);
    assert!(!app.agent_animating(), "禁用全局动画时必须停止 Agent 动画循环");
    app.config.ui_animations = Some(true);

    // 3. 挂起权限审批抽屉时推理已阻塞等待用户输入，不应继续 60Hz 空转
    app.agent.permission = Some(PermissionModalState::new(PermissionRequest {
        rpc_id: serde_json::json!(1),
        session_id: "s1".into(),
        tool_call_id: "tc-1".into(),
        title: "Allow read?".into(),
        kind: "read".into(),
        raw_input: None,
        options: vec![PermissionOption {
            option_id: "allow".into(),
            name: "Allow".into(),
            kind: "allow_once".into(),
        }],
        audit_escalation: None,
    }));
    assert!(
        !app.agent_animating(),
        "等待权限审批期间不应维持高帧率流光动画"
    );
    app.agent.permission = None;

    // 4. 空闲活跃 Goal（非 busy、无运行中工具）不应常驻动画空转
    app.agent.busy = false;
    app.agent.current_goal = Some(ThreadGoal {
        goal_id: "g-1".into(),
        continuation: Default::default(),
        objective: "完成性能调优".into(),
        status: ThreadGoalStatus::Active,
        token_budget: Some(100_000),
        tokens_used: 1200,
        time_used_seconds: 12,
        created_at: 0,
        updated_at: 0,
        wake_at: None,
        wake_reason: None,
    });
    assert!(
        !app.agent_animating(),
        "空闲活跃 Goal 在无运行中任务时不应维持 60Hz 动画"
    );

    // 5. 历史回合残留 running 工具不应拖累已完成的新回合；仅当前回合运行中工具才激活流光
    app.agent.transcript.push_user("回合 1".into(), Vec::new());
    app.agent.transcript.upsert_tool(
        "old-call".into(),
        Some("read_file".into()),
        Some("读取旧文件".into()),
        Some("read".into()),
        Some("running".into()),
        None,
        None,
        Vec::new(),
    );
    app.agent.transcript.push_user("回合 2".into(), Vec::new());
    app.agent.transcript.append_assistant("回合 2 已完成");
    assert!(
        !app.agent_animating(),
        "历史回合的残留 running 状态不应导致空闲面板持续动画"
    );
    app.agent.transcript.upsert_tool(
        "cur-call".into(),
        Some("run_command".into()),
        Some("cargo test".into()),
        Some("execute".into()),
        Some("running".into()),
        None,
        None,
        Vec::new(),
    );
    assert!(
        app.agent_animating(),
        "当前回合存在运行中工具时应激活流光动画"
    );

    // 6. 写入滞留滚动目标后调用 close_agent：必须清理滚动目标并立即停止动画
    app.agent.timeline_scroll_target = Some(120.0);
    app.agent.thread_list_scroll_target = Some(48.0);
    app.agent.busy = true;
    app.close_agent();
    app.agent.motion = None;
    assert_eq!(app.agent.timeline_scroll_target, None);
    assert_eq!(app.agent.thread_list_scroll_target, None);
    assert!(
        !app.agent_animating(),
        "面板和侧栏均关闭后 agent_animating() 必须严格返回 false"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn read_only_turn_skips_workspace_sync_while_mutating_turn_bumps_probe_epoch() {
    let dir = sample_folder("agent-v25-probe-epoch");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("s1".into());

    // 1. 纯只读回合结束时不触发全工作区 git/reread 扫描，也不失效路径缓存纪元
    let epoch0 = app.agent.markdown_cache.path_probe.epoch();
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "s1".into(),
            update: SessionUpdate::ToolCall {
                call_id: "tc-read".into(),
                name: "read_file".into(),
                title: "读取 Cargo.toml".into(),
                kind: "read".into(),
                status: "completed".into(),
                raw_input: None,
                output: Some("1: [package]".into()),
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    assert!(
        !app.agent.turn_touched_workspace,
        "纯只读工具不应标记 turn_touched_workspace"
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 1,
            stop_reason: "end_turn".into(),
            usage: None,
        },
    );
    assert_eq!(
        app.agent.markdown_cache.path_probe.epoch(),
        epoch0,
        "只读回合结束不应递增 path_probe 纪元"
    );

    // 2. 潜在修改工作区的命令工具（无内联 diffs）应延迟标记并在 PromptFinished 统一推进纪元
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "s1".into(),
            update: SessionUpdate::ToolCall {
                call_id: "tc-cmd".into(),
                name: "run_command".into(),
                title: "touch test.txt".into(),
                kind: "execute".into(),
                status: "completed".into(),
                raw_input: None,
                output: Some("ok".into()),
                diffs: Vec::new(),
                images: Vec::new(),
            },
        },
    );
    assert!(
        app.agent.turn_touched_workspace,
        "命令类工具应标记 turn_touched_workspace"
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 2,
            stop_reason: "end_turn".into(),
            usage: None,
        },
    );
    let epoch1 = app.agent.markdown_cache.path_probe.epoch();
    assert!(
        epoch1 > epoch0,
        "写入/命令回合结束后应推进 path_probe 纪元使本地路径与 Read 缓存同步失效"
    );
    assert!(
        !app.agent.turn_touched_workspace,
        "PromptFinished 后应复位 turn_touched_workspace"
    );

    // 3. 携带内联 diffs 的编辑工具已在 ToolCall 时立即同步工作区，PromptFinished 不重复二次同步
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::Update {
            session_id: "s1".into(),
            update: SessionUpdate::ToolCall {
                call_id: "tc-edit".into(),
                name: "edit_file".into(),
                title: "修改 Cargo.toml".into(),
                kind: "edit".into(),
                status: "completed".into(),
                raw_input: None,
                output: None,
                diffs: vec![ToolDiff {
                    path: "Cargo.toml".into(),
                    old_text: "a".into(),
                    new_text: "b".into(),
                }],
                images: Vec::new(),
            },
        },
    );
    let epoch2 = app.agent.markdown_cache.path_probe.epoch();
    assert!(epoch2 > epoch1, "携带 diffs 的编辑工具应立即推进 path_probe 纪元");
    assert!(
        !app.agent.turn_touched_workspace,
        "已即时同步工作区的 diff 工具不应残留脏标记导致 PromptFinished 重复扫描"
    );
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::PromptFinished {
            prompt_id: 3,
            stop_reason: "end_turn".into(),
            usage: None,
        },
    );
    assert_eq!(
        app.agent.markdown_cache.path_probe.epoch(),
        epoch2,
        "PromptFinished 不应重复递增已完成 diff 同步的纪元"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn streaming_markdown_reuses_completed_prefix_blocks_and_enforces_lru_cap() {
    let dir = sample_folder("agent-v25-md-stream");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.motion = None;
    app.agent.grow = None;

    // 1. 构造含标题、代码块与尾段的助手流式正文并绘制首帧
    app.agent
        .transcript
        .push_user("请给出 Rust 示例".into(), Vec::new());
    let base_md = "# 架构说明\n\n```rust\nfn fast_path(x: usize) -> usize {\n    x.saturating_mul(2)\n}\n```\n\n正在流式输出第一段";
    app.agent.transcript.append_assistant(base_md);
    let asst_id = app
        .agent
        .transcript
        .entries
        .last()
        .expect("assistant entry")
        .id;
    paint(&mut app);

    let (b0_ptr, b1_ptr) = {
        let cached = app
            .agent
            .markdown_cache
            .entries
            .get(&asst_id)
            .expect("markdown cached after first paint");
        assert!(
            cached.blocks.len() >= 3,
            "应包含标题、代码块与尾段至少 3 个排版块"
        );
        (
            Arc::as_ptr(&cached.blocks[0].2),
            Arc::as_ptr(&cached.blocks[1].2),
        )
    };

    // 2. 模拟流式增量追加至最后一段并重绘：前两个已完成块（含语法高亮代码块）必须 100% 复用指针
    app.agent
        .transcript
        .append_assistant("，继续补充更多流式细节与解释。");
    paint(&mut app);

    let (b0_ptr_after, b1_ptr_after) = {
        let cached = app
            .agent
            .markdown_cache
            .entries
            .get(&asst_id)
            .expect("markdown cached after streaming delta");
        (
            Arc::as_ptr(&cached.blocks[0].2),
            Arc::as_ptr(&cached.blocks[1].2),
        )
    };
    assert_eq!(
        b0_ptr, b0_ptr_after,
        "流式追加时已完成的首个标题块必须复用原 LaidBlock Arc"
    );
    assert_eq!(
        b1_ptr, b1_ptr_after,
        "流式追加时已完成的代码块必须复用原 LaidBlock Arc，避免重复语法高亮"
    );

    // 3. 批量写入超过 LRU 上限的条目，验证缓存容量严格受限于 MAX_MARKDOWN_CACHE_ENTRIES
    let p = Arc::clone(&app.palette);
    let base_size = app.fonts.ui;
    let mut renderer = app.frame.renderer.take().expect("offscreen renderer");
    renderer.draw(|frame| {
        for i in 0..(MAX_MARKDOWN_CACHE_ENTRIES + 24) {
            let id = 10_000 + i as u64;
            let text = format!("第 {i} 条缓存条目正文内容");
            let _ = app.agent.markdown_cache.get_or_layout(
                id,
                &text,
                &dir,
                &[],
                520.0,
                base_size,
                frame,
                p.text,
                p.text_muted,
                p.accent,
                p.editor_bg,
                p.dark,
                &|kind| p.token(kind),
            );
        }
    });
    app.frame.renderer = Some(renderer);
    assert!(
        app.agent.markdown_cache.entries.len() <= MAX_MARKDOWN_CACHE_ENTRIES,
        "Markdown 缓存槽位应严格有界（<= {MAX_MARKDOWN_CACHE_ENTRIES}），实际={}",
        app.agent.markdown_cache.entries.len()
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn image_negative_cache_tree_rows_cache_and_logo_in_flight_coalescing_work() {
    let dir = sample_folder("agent-v25-caches");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.motion = None;
    app.agent.grow = None;

    // 1. 损坏图片解码失败后应写入 image_decode_failed 负缓存，防止后续帧反复解码
    app.agent.transcript.push_user(
        "附带一张损坏图片".into(),
        vec![ImageChip {
            label: "[图片 #1]".into(),
            mime_type: Some("image/png".into()),
            path: None,
            base64_data: Some("!!!not-valid-base64!!!".into()),
            expanded: false,
        }],
    );
    paint(&mut app);
    assert!(
        !app.agent.image_decode_failed.is_empty(),
        "损坏图片解码失败后应记录至 image_decode_failed 负缓存"
    );

    // 2. /tree 分支视图 display_rows 应跨调用复用同一 Arc 并在折叠态变更时自动刷新
    let mut nodes = Vec::new();
    for i in 0..32 {
        let parent_id = (i > 0).then(|| format!("n-{}", i - 1));
        nodes.push(SessionTreeNode {
            id: format!("n-{i}"),
            short_id: format!("n{i}"),
            parent_id,
            kind: if i % 3 == 0 {
                SessionTreeNodeKind::User
            } else {
                SessionTreeNodeKind::ToolResult
            },
            has_tool_calls: false,
            timestamp: String::new(),
            summary: format!("节点 {i}"),
            detail_markdown: String::new(),
            user_text: (i % 3 == 0).then(|| format!("节点 {i}")),
            depth: 0,
            child_count: usize::from(i + 1 < 32),
            on_active_path: true,
            is_active_leaf: i == 31,
        });
    }
    app.open_agent_tree_modal(SessionTreeSnapshot {
        session_id: "s-tree".into(),
        session_title: "测试分支树".into(),
        cwd: dir.to_string_lossy().into_owned(),
        active_leaf_id: Some("n-31".into()),
        total_entries: nodes.len(),
        branch_count: 1,
        nodes,
    });
    paint(&mut app);
    if let Some(crate::app::agent::AgentModal::Tree(tree)) = app.agent.modal.as_mut() {
        let r1 = tree.display_rows();
        let r2 = tree.display_rows();
        assert!(
            Arc::ptr_eq(&r1, &r2),
            "折叠状态未变时 TreeViewerState::display_rows 应零重建复用 Arc"
        );
        tree.toggle_all_tools();
        let r3 = tree.display_rows();
        assert!(
            !Arc::ptr_eq(&r1, &r3) && r3.len() > r1.len(),
            "toggle_all_tools 后应失效缓存并展开全部工具节点"
        );
    } else {
        panic!("expected Tree modal");
    }

    // 3. ModelLogoCache 对共享候选品牌的多个查询键应合并在途状态并一次回传全部唤醒
    let mut logo_cache = ModelLogoCache::default();
    let cands = vec!["deepseek".to_owned()];
    logo_cache.mark_fetching("q-deepseek-a".into(), Some("deepseek".into()));
    assert!(
        logo_cache.is_candidate_in_flight("deepseek"),
        "首个查询键发起拉取后主候选应进入在途集合"
    );
    logo_cache.mark_waiting_in_flight("q-deepseek-b".into(), Some("deepseek".into()));
    assert!(
        logo_cache.contains_query("q-deepseek-b"),
        "共享同品牌的第二个查询键应登记在途等待，避免后续帧反复扫描磁盘缓存"
    );
    logo_cache.on_fetched(
        "q-deepseek-a".into(),
        Some(ModelLogoFetchResult {
            logo_id: "deepseek".into(),
            svg: r#"<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="currentColor"/></svg>"#
                .into(),
        }),
    );
    assert!(
        logo_cache
            .raster_for_query("q-deepseek-b", &cands, 16, app.palette.text)
            .is_some(),
        "同品牌在途回传后，共享等待的查询键应立即光栅化命中"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn large_timeline_with_expanded_cards_and_modals_renders_fast() {
    let dir = sample_folder("agent-v25-large-timeline");
    let big_file = dir.join("sample_large.rs");
    let mut file_body = String::new();
    for i in 1..=220 {
        file_body.push_str(&format!(
            "pub fn sample_perf_line_{i}(val: usize) -> usize {{ val + {i} }}\n"
        ));
    }
    std::fs::write(&big_file, &file_body).expect("write sample file");

    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.motion = None;
    app.agent.grow = None;

    // 1. 构建 40 轮长对话，涵盖 Read 展开卡、Command 折叠/展开卡与多段思考块
    for turn in 0..40 {
        app.agent.transcript.push_user(
            format!("第 {turn} 轮：请检查 sample_large.rs 的性能实现"),
            Vec::new(),
        );
        app.agent
            .transcript
            .append_thought(&format!("思考第 {turn} 轮的检查路径与行号范围。"));
        if let Some(last) = app.agent.transcript.entries.last_mut()
            && let EntryKind::Thought {
                elapsed, display, ..
            } = &mut last.kind
        {
            *elapsed = Some(std::time::Duration::from_millis(600));
            *display = ThoughtDisplay::Collapsed;
        }
        app.agent.transcript.upsert_tool(
            format!("read-{turn}"),
            Some("read_file".into()),
            Some("读取 sample_large.rs".into()),
            Some("read".into()),
            Some("completed".into()),
            Some(serde_json::json!({
                "path": big_file.to_string_lossy(),
                "offset": 1,
                "limit": 40
            })),
            Some("1: pub fn sample_perf_line_1(val: usize) -> usize { val + 1 }\n2: pub fn sample_perf_line_2(val: usize) -> usize { val + 2 }\n".into()),
            Vec::new(),
        );
        if turn >= 37
            && let Some(read_entry) = app.agent.transcript.entries.last()
        {
            app.agent.expanded_tools.insert(read_entry.id);
        }
        app.agent.transcript.upsert_tool(
            format!("cmd-{turn}"),
            Some("run_command".into()),
            Some("cargo check".into()),
            Some("execute".into()),
            Some("completed".into()),
            Some(serde_json::json!({ "command": "cargo check --workspace" })),
            Some("Command exited with code 0\nCommand output:\nFinished dev profile in 0.42s\n".into()),
            Vec::new(),
        );
        app.agent.transcript.append_assistant(&format!(
            "已完成第 {turn} 轮分析，详见 `sample_large.rs`：\n\n```rust\nlet x = {turn};\n```"
        ));
    }

    // 2. 预热首帧后连续绘制 6 帧并校验耗时与命中状态正常
    paint(&mut app);
    let t0 = Instant::now();
    for _ in 0..6 {
        paint(&mut app);
    }
    let elapsed_ms = t0.elapsed().as_millis();
    assert!(
        elapsed_ms < 2500,
        "40 轮大时间线含展开 Read 卡连续绘制 6 帧不应出现显著卡顿，实际={elapsed_ms}ms"
    );

    // 3. 依次打开并绘制 /model 与 /connect 弹窗，确认缓存初始化与绘制均无异常
    app.open_agent_model_picker();
    paint(&mut app);
    app.open_agent_connect_wizard();
    paint(&mut app);

    let _ = std::fs::remove_dir_all(dir);
}
