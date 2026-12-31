//! 【Winc Agent】【超长展开块吸顶折叠标题端到端回归测试】覆盖：
//! 1. 超长展开思考过程向下滚动时于近期提问条下方稳固吸顶、悬停提示与点击一步收起并锚定回位（短块不误触发）；
//! 2. 提问和工具标题共用吸顶栏，窄屏时状态栏避开两行，标题移出时同步缩小点击范围。
//! 3. 嵌套展开场景（`worked Xs` 内含展开长思考）遵循最内层优先，外层接管后点击可一键收起整段工作过程；
//! 4. 展开态超长用户气泡自动独占顶位（不与近期提问条重复），点击一步收起；
//! 5. 展开态连续只读探索组内嵌超长读取预览时 `depth=2` 优先吸顶，点击仅收起子项不误关探索组；
//! 6. `/context` 上下文详情弹窗多片段手风琴超长展开后视口顶沿吸顶，点击收起并回位。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;
use winc_agent::acp::{
    PlanItem, SystemPromptSnapshot, ThreadGoal, ThreadGoalStatus, ToolDefinitionSnapshot,
};
use winc_agent::transcript::{Entry, EntryKind, ThoughtDisplay};

use super::*;
use crate::app::agent::context_detail::{ContextDetailHit, ContextDetailScope, ContextDetailState};
use crate::app::agent::context_window::{
    ContextBreakdownItem, ContextCategory, ContextWindowModalState,
};
use crate::app::agent::fold_state::StickyFoldAction;
use crate::app::agent::{AgentHit, AgentModal};

/// 构造最大化 Agent 离屏测试实例。
fn build_v26_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v26-sticky-fold".into());
    app.agent.transcript.title = Some("超长展开块吸顶标题验证".into());
    app.relayout();
    (app, dir)
}

/// 【时间线】【吸顶底色】从 app 的离屏画面读取 row 左内边距中点的颜色，避开图标和文字。
fn sticky_row_color(app: &App, row: Rect) -> u32 {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let x = ((row.x + 7.0) * SCALE).round() as usize;
    let y = ((row.y + row.h / 2.0) * SCALE).round() as usize;
    image.pixels[y * image.width as usize + x]
}

/// 【时间线】【吸顶交互】检查 app 中两行的接缝和底部占位，依次返回提问行和折叠行的点击范围。
fn assert_sticky_rows(app: &App) -> (Rect, Rect) {
    // 1. 【时间线】【吸顶交互】接缝两侧都应命中可见行，不能触发后面的正文
    let prompt = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyUserPrompt)
        .expect("应显示近期提问行");
    let fold = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyFoldCollapse)
        .expect("应显示展开块标题行");
    let x = prompt.x + prompt.w * 0.5;
    let edge = prompt.bottom();
    assert_eq!(prompt.x, fold.x);
    assert_eq!(prompt.w, fold.w);
    assert_eq!(
        app.hits.agent.hit_at(x, edge - 0.5),
        Some(AgentHit::StickyUserPrompt)
    );
    assert_eq!(
        app.hits.agent.hit_at(x, edge + 0.5),
        Some(AgentHit::StickyFoldCollapse)
    );
    assert_eq!(edge, fold.y);

    // 2. 【时间线】【吸顶交互】推离期间按实际可见高度为右上角状态栏留出空间
    let timeline = app.hits.agent.timeline_rect;
    assert_eq!(prompt.intersect(timeline), prompt);
    assert_eq!(fold.intersect(timeline), fold);
    assert_eq!(
        app.hits.agent.sticky_prompt_height,
        fold.bottom() - timeline.y
    );
    (prompt, fold)
}

#[test]
fn sticky_fold_pins_long_thought_and_anchors_scroll_on_collapse() {
    let (mut app, dir) = build_v26_app("agent-v26-thought", false);

    // 1. 构造：用户提问 + 短展开思考（<200px 不应吸顶）+ 超长展开思考（64 行）+ 末尾回复
    let short_thought_text = "短思考第 1 行\n短思考第 2 行";
    let long_thought_text = (1..=64)
        .map(|i| {
            format!(
                "第 {i:02} 步深度推理：核对时间线吸顶折叠标题在滚动推离、嵌套层级与收起锚定回位时的几何边界条件。"
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    app.agent.transcript.entries.push(Entry {
        id: 1001,
        text: "请完整排查这次长思考与大段工具输出下的吸顶标题体验。".into(),
        kind: EntryKind::User { images: Vec::new(), steer: false },
    });
    app.agent.transcript.entries.push(Entry {
        id: 1002,
        text: short_thought_text.into(),
        kind: EntryKind::Thought {
            elapsed: Some(Duration::from_secs_f32(1.2)),
            display: ThoughtDisplay::Expanded,
            started: Instant::now(),
        },
    });
    app.agent.transcript.entries.push(Entry {
        id: 1003,
        text: long_thought_text,
        kind: EntryKind::Thought {
            elapsed: Some(Duration::from_secs_f32(28.4)),
            display: ThoughtDisplay::Collapsed,
            started: Instant::now(),
        },
    });
    app.agent.transcript.entries.push(Entry {
        id: 1004,
        text: (1..=20)
            .map(|i| format!("结论补充第 {i} 段：确保末尾可继续向下滚动并观测推离行为。"))
            .collect::<Vec<_>>()
            .join("\n\n"),
        kind: EntryKind::Assistant { done_line: None },
    });
    app.agent.expanded_thoughts.insert(1002);
    app.agent.expanded_thoughts.insert(1003);

    // 2. 停留在顶部时不应触发吸顶折叠栏
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 0.0;
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::StickyFoldCollapse).is_none(),
        "位于顶部时不应显示吸顶折叠标题栏"
    );

    // 3. 向下滚动至超长思考块中部：应同时呈现近期提问条与紧贴其下方的思考吸顶折叠栏
    app.agent.timeline_scroll = 460.0;
    shoot_if_asked(&mut app, "sticky-thought-light");
    let (prompt_r, fold_r) = assert_sticky_rows(&app);
    let target = app
        .hits
        .agent
        .sticky_fold
        .clone()
        .expect("应登记本帧吸顶折叠目标");
    assert_eq!(target.action, StickyFoldAction::Thought(1003));

    // 4. 悬停验证：应具备手形指针、可悬停提示状态与准确中文提示文案
    let base = sticky_row_color(&app, prompt_r);
    assert_eq!(base, sticky_row_color(&app, fold_r));
    let cx = fold_r.x + fold_r.w / 2.0;
    let cy = fold_r.y + fold_r.h / 2.0;
    app.on_mouse_move(cx, cy);
    shoot_if_asked(&mut app, "sticky-thought-hover");
    assert_eq!(base, sticky_row_color(&app, prompt_r));
    assert_ne!(base, sticky_row_color(&app, fold_r));
    assert_eq!(app.pointer.hover, Hover::Agent(AgentHit::StickyFoldCollapse));
    assert!(AgentHit::StickyFoldCollapse.has_tooltip());
    assert!(AgentHit::StickyFoldCollapse.is_pointer());
    assert!(
        target.tooltip.contains("已思考 28.4s"),
        "提示应包含原思考标题：{}",
        target.tooltip
    );

    // 5. 点击吸顶折叠栏：一键收起超长思考，并将滚动位置平滑锚定回该块标题原位
    click(&mut app, (cx, cy));
    assert!(
        !app.agent.expanded_thoughts.contains(&1003),
        "点击吸顶折叠栏后超长思考应立即收起"
    );
    let expected_scroll = (target.content_top - target.top_offset).max(0.0);
    assert!(
        (app.agent.timeline_scroll - expected_scroll).abs() <= 1.0,
        "收起后应锚定回该思考块标题原位：actual={}, expected={expected_scroll}",
        app.agent.timeline_scroll
    );
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::StickyFoldCollapse).is_none(),
        "思考块收起后吸顶折叠栏应立即消失"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sticky_fold_stacks_under_prompt_for_long_tool_and_hud_avoids_both() {
    let (mut app, dir) = build_v26_app("agent-v26-tool-hud", true);

    // 1. 构造超长展开 Code Mode 工具卡片 + 目标与计划悬浮 HUD（窄停靠右侧留白不足，验证避让双吸顶条）
    let long_js = (1..=58)
        .map(|i| format!("const step_{i:02} = await tools.read({{ path: \"src/mod_{i:02}.rs\" }});"))
        .collect::<Vec<_>>()
        .join("\n");
    app.agent.transcript.entries.push(Entry {
        id: 2001,
        text: "请执行批量源码巡检脚本并汇总异常。".into(),
        kind: EntryKind::User { images: Vec::new(), steer: false },
    });
    app.agent.transcript.entries.push(Entry {
        id: 2002,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "call-codemode-2002".into(),
            name: "execute_code".into(),
            title: "Code Mode".into(),
            kind: "execute".into(),
            status: "completed".into(),
            raw_input: Some(json!({ "code": long_js })),
            output: (1..=32)
                .map(|i| format!("ok: module_{i:02} verified"))
                .collect::<Vec<_>>()
                .join("\n"),
            diffs: Vec::new(),
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    app.agent.transcript.entries.push(Entry {
        id: 2003,
        text: (1..=36)
            .map(|i| format!("巡检收尾说明第 {i} 条：所有模块已完成基线校验。"))
            .collect::<Vec<_>>()
            .join("\n\n"),
        kind: EntryKind::Assistant { done_line: None },
    });
    app.agent.expanded_tools.insert(2002);
    app.agent.current_goal = Some(ThreadGoal {
        goal_id: "goal-v26".into(),
        continuation: Default::default(),
        objective: "验证双吸顶栏与 HUD 避让".into(),
        status: ThreadGoalStatus::Complete,
        token_budget: None,
        tokens_used: 0,
        time_used_seconds: 9,
        created_at: 0,
        updated_at: 0,
        wake_at: None,
        wake_reason: None,
    });
    app.agent.transcript.update_plan(vec![PlanItem {
        content: "核对 Code Mode 吸顶折叠与 HUD 避让".into(),
        status: "completed".into(),
    }]);

    // 2. 滚入展开的 Code Mode 工具中部，确认三者（提问条、工具吸顶条、HUD）垂直依次错开零重叠
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 320.0;
    shoot_if_asked(&mut app, "tool-sticky-code");

    let (prompt_r, fold_r) = assert_sticky_rows(&app);
    let hud_plan = app
        .hits
        .agent
        .hit_rect(AgentHit::TogglePlan)
        .expect("应展示右上角悬浮计划 HUD");
    assert!(
        hud_plan.y >= fold_r.bottom() + 4.0,
        "右侧留白不足时悬浮 HUD 应同时避让近期提问条与吸顶折叠栏：hud={hud_plan:?}, fold={fold_r:?}"
    );
    assert_eq!(
        app.hits.agent.sticky_fold.as_ref().map(|t| t.action),
        Some(StickyFoldAction::Tool(2002))
    );

    // 3. 【时间线】【标题推离】让工具末尾接近提问行，确认收起热区与可见部分同步变小
    let tool = app
        .hits
        .agent
        .tool_rects
        .iter()
        .find(|(_, id)| *id == 2002)
        .unwrap()
        .0;
    app.agent.timeline_scroll += tool.bottom() - fold_r.bottom() + 2.0;
    assert!(app.agent.timeline_scroll < app.agent.timeline_max_scroll);
    shoot_if_asked(&mut app, "sticky-tool-push-out");
    let (prompt_after, partial) = assert_sticky_rows(&app);
    assert_eq!(prompt_after, prompt_r);
    assert!(
        partial.h > 0.0 && partial.h < fold_r.h,
        "推离前后高度 {fold_r:?} {partial:?}"
    );
    assert!(app.hits.agent.hit_rect(AgentHit::TogglePlan).unwrap().y > partial.bottom());

    // 4. 点击尚未滚出视口的部分仍可收起正确的工具
    click(
        &mut app,
        (partial.x + partial.w / 2.0, partial.y + partial.h / 2.0),
    );
    assert!(
        !app.agent.expanded_tools.contains(&2002),
        "点击吸顶折叠栏应收起展开中的工具卡片"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

/// 【时间线】【窄屏吸顶】缩放多轮会话，核对提问回跳与展开块的独立命中，无参数和返回值。
#[test]
fn sticky_rows_keep_distinct_actions_in_a_narrow_conversation() {
    let dir = sample_folder("agent-sticky-narrow");
    let mut app = app_with(&dir.join("short.rs"), true);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.width = 320.0;
    // 1. 【时间线】【停靠栏】使用两轮对话和长标题，滚入第二轮展开的思考正文
    let chat = &mut app.agent.transcript;
    chat.push_user("上次的检查结果如何？".into(), Vec::new());
    chat.append_assistant("检查已完成。\n");
    let question = "请核对会话恢复后工具输出的位置，并给出改动范围和验证结果。";
    chat.push_user(question.into(), Vec::new());
    let prompt_id = chat.entries.last().unwrap().id;
    chat.entries.push(Entry {
        id: 7001,
        text: "对照历史记录，检查工具输出是否按原始顺序还原。\n".repeat(45),
        kind: EntryKind::Thought {
            elapsed: Some(Duration::from_secs(3)),
            display: ThoughtDisplay::Collapsed,
            started: Instant::now(),
        },
    });
    app.agent.expanded_thoughts.insert(7001);
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 520.0;

    shoot_if_asked(&mut app, "sticky-dock");
    assert!(!app.agent_workspace_mode() && app.layout.editor.w > 0.0);
    assert_sticky_rows(&app);

    // 2. 【时间线】【工作区】先检查常规宽度，再缩至仅保留图标操作的窄栏
    app.set_agent_workspace_mode(true);
    for (width, name) in [(820.0, "sticky-turn"), (244.0, "sticky-narrow")] {
        app.frame.renderer = Some(offscreen(&app, (width, 640.0), SCALE));
        shoot_if_asked(&mut app, name);
        assert_sticky_rows(&app);
        assert_eq!(app.hits.agent.sticky_prompt_text.as_deref(), Some(question));
        assert_eq!(app.hits.agent.sticky_prompt_entry_id, Some(prompt_id));
    }

    // 3. 【时间线】【提问回跳】点击右侧回跳图标只能定位提问，不能收起下方思考
    let (prompt, fold) = assert_sticky_rows(&app);
    let base = sticky_row_color(&app, fold);
    assert_eq!(base, sticky_row_color(&app, prompt));
    let at = (prompt.right() - 16.0, prompt.y + prompt.h * 0.5);
    app.on_mouse_move(at.0, at.1);
    shoot_if_asked(&mut app, "sticky-narrow-hover");
    assert_eq!(base, sticky_row_color(&app, fold));
    assert_ne!(base, sticky_row_color(&app, prompt));
    assert_eq!(app.pointer.hover, Hover::Agent(AgentHit::StickyUserPrompt));
    click(&mut app, at);
    assert!(app.agent.timeline_scroll_target.unwrap() < app.agent.timeline_scroll);
    assert!(app.agent.expanded_thoughts.contains(&7001));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sticky_fold_handles_nested_turn_work_and_long_user_bubble() {
    let (mut app, dir) = build_v26_app("agent-v26-nested-user", false);

    // 1. 构造：超长用户气泡（42 行，默认折叠，手动展开）+ 已完成工作过程（含长思考 + 多条中间项）+ 最终答复
    let long_user_msg = (1..=42)
        .map(|i| format!("需求规格第 {i:02} 条：展开长用户气泡滚动时顶部仅展示吸顶折叠栏，不与近期提问条重复。"))
        .collect::<Vec<_>>()
        .join("\n");
    let long_thought = (1..=45)
        .map(|i| format!("思考分析第 {i:02} 步：检查 worked Xs 与内嵌超长思考块的嵌套吸顶优先级。"))
        .collect::<Vec<_>>()
        .join("\n");

    app.agent.transcript.entries.push(Entry {
        id: 3001,
        text: long_user_msg,
        kind: EntryKind::User { images: Vec::new(), steer: false },
    });
    app.agent.transcript.entries.push(Entry {
        id: 3002,
        text: long_thought,
        kind: EntryKind::Thought {
            elapsed: Some(Duration::from_secs_f32(14.5)),
            display: ThoughtDisplay::Collapsed,
            started: Instant::now(),
        },
    });
    for i in 0..10u64 {
        app.agent.transcript.entries.push(Entry {
            id: 3010 + i,
            text: format!("中间工具分析步骤 #{i}：记录本轮执行过程上下文以构成足够高度的 worked Xs 区间。"),
            kind: EntryKind::Assistant { done_line: None },
        });
    }
    app.agent.transcript.entries.push(Entry {
        id: 3099,
        text: (1..=18)
            .map(|i| format!("最终答复第 {i:02} 段：全部校验结论汇总完毕。"))
            .collect::<Vec<_>>()
            .join("\n\n"),
        kind: EntryKind::Assistant {
            done_line: Some("18.0s · 2.1k tokens".into()),
        },
    });
    app.agent.transcript.completed_turns.insert(3099);

    // 2. 展开超长用户气泡并滚入其中部：应独占顶部吸顶槽（不重复渲染 StickyUserPrompt）
    app.agent.fold_state.toggle_user_bubble(3001);
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 260.0;
    shoot_if_asked(&mut app, "sticky-user-only-light");
    let tl = app.hits.agent.timeline_rect;
    assert!(
        app.hits.agent.hit_rect(AgentHit::StickyUserPrompt).is_none(),
        "仍在浏览已展开的超长用户气泡内部时不应重复显示近期提问条"
    );
    let user_fold_r = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyFoldCollapse)
        .expect("浏览展开的超长用户气泡中部时应吸顶显示用户消息收起栏");
    assert!(
        user_fold_r.y <= tl.y + 8.0,
        "无近期提问条时用户气泡吸顶栏应直接占据顶位：fold={user_fold_r:?}, tl={tl:?}"
    );
    assert_eq!(
        app.hits.agent.sticky_fold.as_ref().map(|t| t.action),
        Some(StickyFoldAction::UserBubble(3001))
    );
    click(&mut app, (user_fold_r.x + user_fold_r.w / 2.0, user_fold_r.y + user_fold_r.h / 2.0));
    assert!(
        !app.agent.fold_state.is_user_bubble_expanded(3001),
        "点击用户气泡吸顶栏后应立即收起超长用户消息"
    );

    // 3. 展开 `worked Xs` 及其内部长思考：滚入思考中部应优先吸顶内层 Thought（depth 1 > depth 0）
    app.agent.fold_state.toggle_turn_work(3099);
    app.agent.expanded_thoughts.insert(3002);
    app.agent.timeline_scroll = 460.0;
    paint(&mut app);
    assert_eq!(
        app.hits.agent.sticky_fold.as_ref().map(|t| t.action),
        Some(StickyFoldAction::Thought(3002)),
        "展开的 worked Xs 内浏览长思考时应优先展示最内层思考吸顶栏"
    );

    // 4. 收起内部思考后继续浏览 worked Xs 的其余中间内容：外层 TurnWork 接管吸顶，点击即可收起整个工作过程
    app.agent.expanded_thoughts.remove(&3002);
    app.agent.timeline_scroll = 320.0;
    paint(&mut app);
    let work_fold_r = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyFoldCollapse)
        .expect("在展开的 worked Xs 区间内向下滚动应吸顶展示 worked 标题栏");
    assert_eq!(
        app.hits.agent.sticky_fold.as_ref().map(|t| t.action),
        Some(StickyFoldAction::TurnWork(3099))
    );
    click(&mut app, (work_fold_r.x + work_fold_r.w / 2.0, work_fold_r.y + work_fold_r.h / 2.0));
    assert!(
        !app.agent.fold_state.is_turn_work_expanded(3099),
        "点击 worked Xs 吸顶栏后应一键收起整段工作过程"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn sticky_fold_handles_read_group_and_nested_expanded_read_child() {
    let (mut app, dir) = build_v26_app("agent-v26-read-group", false);

    // 1. 构造含 4 条连续读取的探索聚合组，并将第 2 条展开为长源码预览
    let long_file = (1..=80)
        .map(|i| format!("{i:>4} | pub fn verify_sticky_line_{i:02}() -> usize {{ {i} }}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.agent.transcript.entries.push(Entry {
        id: 4001,
        text: "请连续读取这几个模块文件并定位吸顶逻辑。".into(),
        kind: EntryKind::User { images: Vec::new(), steer: false },
    });
    for (offset, path) in [
        (0u64, "src/a.rs"),
        (1u64, "src/b.rs"),
        (2u64, "src/c.rs"),
        (3u64, "src/d.rs"),
    ] {
        let out = if offset == 1 {
            long_file.clone()
        } else {
            "1 | fn stub() {}\n".repeat(4)
        };
        app.agent.transcript.entries.push(Entry {
            id: 4010 + offset,
            text: String::new(),
            kind: EntryKind::Tool {
                call_id: format!("call-read-{offset}"),
                name: "read_file".into(),
                title: format!("read_file {path}"),
                kind: "read".into(),
                status: "completed".into(),
                raw_input: Some(json!({ "path": path })),
                output: out,
                diffs: Vec::new(),
                images: Vec::new(),
                expanded: false,
                image_collapsed: false,
            },
        });
    }
    app.agent.transcript.entries.push(Entry {
        id: 4099,
        text: (1..=20)
            .map(|i| format!("阅读总结第 {i} 段：确保末尾有充足可滚空间。"))
            .collect::<Vec<_>>()
            .join("\n\n"),
        kind: EntryKind::Assistant { done_line: None },
    });

    // 2. 展开探索聚合组（group_id = 4010）并展开其中第 2 条读取子项（id = 4011）且全量揭示预览行
    app.agent.expanded_read_groups.insert(4010);
    app.agent.expanded_tools.insert(4011);
    app.agent.fold_state.reveal_all(4011);
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 340.0;
    paint(&mut app);

    // 3. 滚入嵌套子文件预览中部时，最内层子项（depth=2）优先吸顶
    let child_fold_r = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyFoldCollapse)
        .expect("展开探索组内的超长子读取应触发吸顶标题栏");
    assert_eq!(
        app.hits.agent.sticky_fold.as_ref().map(|t| t.action),
        Some(StickyFoldAction::Tool(4011)),
        "探索组内超长子读取应以 depth=2 优先于外层探索组吸顶"
    );

    // 4. 点击吸顶栏仅收起该子文件预览，探索组保持展开
    click(
        &mut app,
        (
            child_fold_r.x + child_fold_r.w / 2.0,
            child_fold_r.y + child_fold_r.h / 2.0,
        ),
    );
    assert!(
        !app.agent.expanded_tools.contains(&4011),
        "点击嵌套子读取吸顶栏应仅收起该子读取预览"
    );
    assert!(
        app.agent.expanded_read_groups.contains(&4010),
        "收起子读取预览不应误收起外层探索聚合组"
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn context_detail_modal_sticky_accordion_header_collapses_and_anchors_scroll() {
    let (mut app, dir) = build_v26_app("agent-v26-context-modal", false);

    // 1. 构造含 2 个片段的上下文明细项，其中第 0 段包含 55 行长 Schema 文本，足以在详情视口内溢出滚动
    let long_schema = (1..=55)
        .map(|i| format!("  \"field_{i:02}\": {{ \"type\": \"string\", \"description\": \"校验上下文详情吸顶手风琴第 {i:02} 项\" }},"))
        .collect::<Vec<_>>()
        .join("\n");
    app.agent.last_system_prompt = Some(SystemPromptSnapshot {
        session_id: "sess-v26-ctx".into(),
        model_label: "workbuddy/deepseek-v4.1".into(),
        api_protocol: "openai-responses".into(),
        execution_mode: "default".into(),
        tool_mode: "direct".into(),
        cwd: dir.to_string_lossy().into_owned(),
        frozen: true,
        instruction_file: None,
        system_prompt: "You are Winc Agent.".into(),
        system_prompt_tokens: 400,
        direct_tools_tokens: 4_800,
        runtime_contexts: Vec::new(),
        direct_tools: vec![
            ToolDefinitionSnapshot {
                name: "mcp__audit__inspect_long".into(),
                namespace: "mcp".into(),
                description: "超长工具定义片段，用于测试详情视口手风琴吸顶收起".into(),
                parameters_json: format!("{{\n{long_schema}\n}}"),
                estimated_tokens: 3_600,
                direct: true,
                unlocked: true,
            },
            ToolDefinitionSnapshot {
                name: "mcp__audit__ping".into(),
                namespace: "mcp".into(),
                description: "次级工具定义片段".into(),
                parameters_json: "{}".into(),
                estimated_tokens: 1_200,
                direct: true,
                unlocked: true,
            },
        ],
        deferred_tools: Vec::new(),
        skills_summary: String::new(),
    });
    app.agent.transcript.context_window = 128_000;
    app.agent.transcript.context_used = 12_000;

    let snap = crate::app::agent::context_window::collect_context_window_snapshot(&mut app);
    let tools_idx = snap
        .items
        .iter()
        .position(|it: &ContextBreakdownItem| it.category == ContextCategory::Tools && it.pieces.len() > 1)
        .expect("快照中应存在多片段工具明细项");

    let mut detail = ContextDetailState::for_item(&snap, tools_idx);
    detail.expanded.insert(0);
    detail.scroll = 260.0;
    app.agent.modal = Some(AgentModal::Context(ContextWindowModalState {
        snapshot: snap,
        view_mode: crate::app::agent::context_window::ContextViewMode::Treemap,
        filter: None,
        show_all: false,
        scroll: 0.0,
        detail: Some(detail),
    }));

    // 2. 渲染后视口顶沿应出现第 0 段的吸顶手风琴标题栏
    paint(&mut app);
    let sticky_hit = AgentHit::ContextDetail(ContextDetailHit::CollapseStickyEntry(0));
    let sticky_r = app
        .hits
        .agent
        .hit_rect(sticky_hit)
        .expect("向下滚动展开的长手风琴片段时应在详情视口顶沿呈现吸顶标题栏");

    // 3. 点击吸顶标题栏：收起第 0 段并将详情滚动位置锚定回该段顶部
    click(&mut app, (sticky_r.x + 80.0, sticky_r.y + sticky_r.h / 2.0));
    let Some(AgentModal::Context(ctx)) = app.agent.modal.as_ref() else {
        panic!("上下文窗口模态框应保持打开");
    };
    let det = ctx.detail.as_ref().expect("上下文详情视图应保持打开");
    assert!(matches!(det.scope, ContextDetailScope::Item(i) if i == tools_idx));
    assert!(
        !det.expanded.contains(&0),
        "点击详情吸顶标题栏应立即收起对应的展开手风琴片段"
    );
    assert!(
        det.scroll <= 1.0,
        "第 0 段收起后滚动位置应平滑回位至其顶部（0.0），actual={}",
        det.scroll
    );

    std::fs::remove_dir_all(&dir).unwrap();
}
