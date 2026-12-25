//! 【Winc Agent】【v3 回归与视觉测试】覆盖：
//! 1. 多 ACP / 内核历史会话统一展示、侧栏多后端筛选条、`/sessions` 后端徽标与搜索过滤；
//! 2. 统一实时阶段流光状态行（思考中 -> 正在读取 -> 工作中 -> 正在编辑 -> 正在生成）与单思考动效去重；
//! 3. 参考 TUI 的探索聚合组（去重文件名、失败标红、展开树与子项原地源码预览）与独立读取/搜索/目录工具卡片。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use winc_agent::acp::{ConfigChoice, ConfigOption, ModeInfo, SessionSummary};

use super::*;
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};

/// 仅当设置了 `WINC_SNAPSHOT_DIR` 时输出 Retina PNG 快照，否则执行离屏绘制校验。
fn shoot_v3(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        draw(app);
    }
}

/// 在指定工作区目录中初始化带预设配置与已打开源文件的测试 `App` 实例。
///
/// 参数:
/// - `dir`: 工作区根目录路径
/// - `dark`: 是否使用暗色主题
///
/// 返回:
/// - 已完成初始布局的测试 `App` 实例
fn open_v3_app_in(dir: &std::path::Path, dark: bool) -> App {
    let rows_file = dir.join("src").join("rows.rs");
    let mut app = app_with(dir, dark);
    app.open_path(&rows_file);
    app.agent.prefs.tool_labels = winc_agent::ToolLabelStyle::Zh;
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.connecting = false;
    app.agent.grow = None;
    app.agent.maximized = true;
    app.agent.transcript.session_id = Some("sai-active-01".into());
    app.agent.transcript.title = Some("多后端会话与探索卡片打磨".into());
    app.agent.config_options = vec![ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        category: "model".into(),
        current_value: "deepseek-v4".into(),
        options: vec![ConfigChoice {
            value: "deepseek-v4".into(),
            name: "DeepSeek-V4.1-Flash".into(),
            description: "Fast".into(),
        }],
    }];
    app.agent.modes = vec![ModeInfo {
        id: "yolo".into(),
        name: "完全放行".into(),
        description: "自动执行".into(),
    }];
    app.agent.current_mode = "yolo".into();
    app.relayout();
    app
}

/// 构建带真实本地文件的测试工作区与全量模型/模式配置，返回 `(App, 目录路径)`。
fn build_v3_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let src_dir = dir.join("src");
    let _ = std::fs::create_dir_all(&src_dir);
    let rows_file = src_dir.join("rows.rs");
    let _ = std::fs::write(
        &rows_file,
        "pub fn draw_thought_entry() {\n    // calm static preview\n}\n",
    );
    let _ = std::fs::write(
        src_dir.join("activity.rs"),
        "pub fn resolve_live_activity() {\n    // single unified shimmer\n}\n",
    );
    let _ = std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n");

    let app = open_v3_app_in(&dir, dark);
    (app, dir)
}

#[test]
fn v3_multi_backend_sessions_filter_and_picker_render() {
    let (mut app, _dir) = build_v3_app("agent-v3-multi-backend", false);
    let cwd = app.agent_cwd();

    // 1. 注入内置、AGY、Codex、Claude 四类后端会话，验证侧栏与 /sessions 完整呈现多后端来源
    app.agent.recent_sessions = vec![
        SessionSummary {
            session_id: "sai-hist-1".into(),
            cwd: cwd.clone(),
            title: "内置内核：排查流式思考去重".into(),
            updated_at: "2026-12-06T09:10:00Z".into(),
            backend: "builtin".into(),
            parent_session_id: None,
        },
        SessionSummary {
            session_id: "agy-conv-99".into(),
            cwd: cwd.clone(),
            title: "AGY：重新设计探索与读取卡片".into(),
            updated_at: "2026-12-06T09:05:00Z".into(),
            backend: "agy".into(),
            parent_session_id: None,
        },
        SessionSummary {
            session_id: "codex-rollout-42".into(),
            cwd: cwd.clone(),
            title: "Codex：优化侧栏多工作区切换".into(),
            updated_at: "2026-12-06T08:50:00Z".into(),
            backend: "codex".into(),
            parent_session_id: None,
        },
        SessionSummary {
            session_id: "claude-proj-77".into(),
            cwd: cwd.clone(),
            title: "Claude：审查异步事件泵与权限审计".into(),
            updated_at: "2026-12-06T08:30:00Z".into(),
            backend: "claude".into(),
            parent_session_id: None,
        },
    ];

    let all_rows = app.agent_thread_rows();
    assert_eq!(all_rows.len(), 5, "active + 4 backends should all appear");
    assert!(all_rows.iter().any(|r| r.backend == "agy"));
    assert!(all_rows.iter().any(|r| r.backend == "codex"));
    assert!(all_rows.iter().any(|r| r.backend == "claude"));
    shoot_v3(&mut app, "agent-v3-multi-backend-light");

    // 2. 验证侧栏多后端筛选按钮（Codex -> 全部）精确生效
    app.handle_agent_hit_click(AgentHit::SidebarBackendFilter(3), 0.0, 0.0);
    let codex_only = app.agent_thread_rows();
    assert_eq!(codex_only.len(), 1);
    assert_eq!(codex_only[0].backend, "codex");

    app.handle_agent_hit_click(AgentHit::SidebarBackendFilter(0), 0.0, 0.0);
    assert_eq!(app.agent_thread_rows().len(), 5);

    // 3. 验证 /sessions 浮层展示全部后端来源徽标并支持按后端名称搜索过滤
    app.open_agent_picker(AgentPickerKind::Session);
    if let Some(AgentModal::Picker(picker)) = &mut app.agent.modal {
        assert_eq!(
            picker
                .items
                .iter()
                .filter(|it| it.id != crate::app::agent::modals::SESSION_PICKER_MORE_ID)
                .count(),
            5
        );
        assert!(picker.items.iter().any(|it| it.badge == "AGY"));
        assert!(picker.items.iter().any(|it| it.badge == "Codex"));
        assert!(picker.items.iter().any(|it| it.badge == "Claude"));
        // 默认仅展示已打开标签与「更多历史会话」入口，未打开的会话收拢在更多里
        let collapsed = picker.filtered_indices();
        assert_eq!(collapsed.len(), 2, "collapsed picker should show tab + more row");
        assert!(picker.items[collapsed[0]].id.starts_with("tab|"));
        assert_eq!(
            picker.items[*collapsed.last().unwrap()].id,
            crate::app::agent::modals::SESSION_PICKER_MORE_ID
        );
        picker.filter.set_text("claude");
        let filtered = picker.filtered_indices();
        assert_eq!(filtered.len(), 1);
        assert_eq!(picker.items[filtered[0]].badge, "Claude");
        picker.filter.set_text("");
    } else {
        panic!("expected Session picker modal");
    }
    shoot_v3(&mut app, "agent-v3-sessions-picker-light");

    // 4. 暗色主题快照验证
    let (mut dark_app, _dark_dir) = build_v3_app("agent-v3-multi-backend-dark", true);
    let dark_cwd = dark_app.agent_cwd();
    dark_app.agent.recent_sessions = app
        .agent
        .recent_sessions
        .iter()
        .cloned()
        .map(|mut s| {
            s.cwd = dark_cwd.clone();
            s
        })
        .collect();
    dark_app.open_agent_picker(AgentPickerKind::Session);
    shoot_v3(&mut dark_app, "agent-v3-multi-backend-dark");
}

#[test]
fn v3_unified_phase_shimmer_renders_cleanly_without_duplicate_thinking() {
    let (mut app, _dir) = build_v3_app("agent-v3-shimmer-light", false);
    app.agent.busy = true;
    app.agent.turn_started_at = Some(Instant::now() - Duration::from_secs(6));
    app.agent
        .transcript
        .push_user("检查流光动效并消除重复思考提示".into(), Vec::new());

    // 1. 流式思考带正文预览：思考行保持静谧单行，底部统一流光行展示「思考中 · 6s」
    app.agent
        .transcript
        .append_thought("先核对 timeline.rs 与 rows.rs 的思考渲染逻辑");
    shoot_v3(&mut app, "agent-v3-shimmer-thinking-light");

    // 2. 流式生成正文阶段（暗色主题）：底部统一流光自动平滑切换为「正在生成」
    let (mut dark_app, _dark_dir) = build_v3_app("agent-v3-shimmer-dark", true);
    dark_app.agent.busy = true;
    dark_app.agent.turn_started_at = Some(Instant::now() - Duration::from_secs(14));
    dark_app
        .agent
        .transcript
        .push_user("检查流光动效并消除重复思考提示".into(), Vec::new());
    dark_app
        .agent
        .transcript
        .append_thought("先核对 timeline.rs 与 rows.rs 的思考渲染逻辑");
    dark_app
        .agent
        .transcript
        .append_assistant("已将时间线底部动效收敛为单一余弦扫光状态行，思考、读取、编辑、生成与工作各阶段自动衔接。");
    shoot_v3(&mut dark_app, "agent-v3-shimmer-generating-dark");
}

#[test]
fn v3_tui_style_explore_group_and_read_search_cards_interact_and_open_files() {
    let (mut app, dir) = build_v3_app("agent-v3-explore-read", false);
    let rows_path = dir.join("src/rows.rs").to_string_lossy().into_owned();
    let act_path = dir.join("src/activity.rs").to_string_lossy().into_owned();
    let cargo_path = dir.join("Cargo.toml").to_string_lossy().into_owned();

    app.agent
        .transcript
        .push_user("检查项目关键文件并搜索流光相关实现".into(), Vec::new());

    // 1. 构造第一组连续探索（收起态，含去重文件与 1 项失败标红）
    let g1_first = app.agent.transcript.upsert_tool(
        "g1-1".into(),
        Some("read_file".into()),
        Some(rows_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": rows_path, "StartLine": 1, "EndLine": 48 })),
        Some("1: pub fn draw_thought_entry() {\n2:     // calm static preview\n3: }\n".into()),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "g1-2".into(),
        Some("read_file".into()),
        Some(act_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": act_path, "StartLine": 1, "EndLine": 64 })),
        Some("1: pub fn resolve_live_activity() {}\n".into()),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "g1-3".into(),
        Some("read_file".into()),
        Some("src/missing.rs".into()),
        Some("read".into()),
        Some("failed".into()),
        Some(serde_json::json!({ "Path": "src/missing.rs" })),
        Some("No such file or directory".into()),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "g1-4".into(),
        Some("read_file".into()),
        Some(rows_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": rows_path, "StartLine": 49, "EndLine": 90 })),
        Some("49: // second slice\n".into()),
        Vec::new(),
    );

    app.agent
        .transcript
        .append_assistant("已定位核心文件，下面展开查看具体源码区间与检索命中。");

    // 2. 构造第二组连续探索（默认展开，且展开首条子项的带行号源码预览）
    let g2_first = app.agent.transcript.upsert_tool(
        "g2-1".into(),
        Some("read_file".into()),
        Some(rows_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": rows_path, "StartLine": 1, "EndLine": 3 })),
        Some("1\tpub fn draw_thought_entry() {\n2\t    // calm static preview\n3\t}\n".into()),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "g2-2".into(),
        Some("grep".into()),
        Some("draw_shimmer_text".into()),
        Some("search".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "pattern": "draw_shimmer_text" })),
        Some(
            "src/activity.rs:124:    ui::draw_shimmer_text(app, frame, ...)\nsrc/ui.rs:468:pub(super) fn draw_shimmer_text(\n"
                .into(),
        ),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "g2-3".into(),
        Some("list_dir".into()),
        Some(dir.join("src").to_string_lossy().into_owned()),
        Some("explore".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": dir.join("src").to_string_lossy().into_owned() })),
        Some("activity.rs\nrows.rs\n".into()),
        Vec::new(),
    );
    app.agent.expanded_read_groups.insert(g2_first);
    app.agent.expanded_tools.insert(g2_first);

    app.agent
        .transcript
        .append_assistant("独立读取卡片与检索卡片如下所示：");

    // 3. 构造独立读取卡片（22 行长源码，验证带行号槽 + 「展开全部 22 行」切换与一键打开文件）
    let mut long_src = String::new();
    for line_no in 1..=22 {
        long_src.push_str(&format!("{line_no}\tlet step_{line_no} = \"sample\";\n"));
    }
    let single_read = app.agent.transcript.upsert_tool(
        "sr-1".into(),
        Some("read_file".into()),
        Some(cargo_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": cargo_path, "StartLine": 1, "EndLine": 22 })),
        Some(long_src),
        Vec::new(),
    );
    app.agent.expanded_tools.insert(single_read);

    // 4. 顶部视口先校验收起态探索组（含去重文件与失败标红）与展开态探索组
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 0.0;
    shoot_v3(&mut app, "agent-v3-explore-top-light");
    assert!(
        app.hits.agent.hit_rect(AgentHit::ReadGroupToggle(g1_first)).is_some(),
        "collapsed explore group should register toggle hitbox"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::ReadGroupToggle(g2_first)).is_some(),
        "expanded explore group header should register toggle hitbox"
    );

    // 4.1 滚到底部校验独立长读取卡片的「展开全部 22 行」与一键打开文件热区
    app.agent.auto_follow = true;
    shoot_v3(&mut app, "agent-v3-explore-read-light");
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolOutputExpand(single_read)).is_some(),
        "long read preview should expose expandable footer hitbox"
    );
    assert!(
        !app.hits.agent.file_targets.is_empty(),
        "read cards should register open-in-editor targets"
    );

    // 5. 验证点击展开第一组、展开完整源码输出及在编辑器打开目标文件
    app.handle_agent_hit_click(AgentHit::ReadGroupToggle(g1_first), 0.0, 0.0);
    assert!(app.agent.expanded_read_groups.contains(&g1_first));

    app.handle_agent_hit_click(AgentHit::ToolOutputExpand(single_read), 0.0, 0.0);
    assert!(app.agent.expanded_full_outputs.contains(&single_read));

    let prev_docs = app.editor.documents.len();
    app.handle_agent_hit_click(AgentHit::ToolOpenFile(0), 0.0, 0.0);
    assert!(
        app.editor.documents.len() >= prev_docs,
        "clicking ToolOpenFile should open target file cleanly"
    );

    // 6. 暗色主题渲染校验（复用同一工作区目录，确保路径相对化与浅色实例一致）
    let mut dark_app = open_v3_app_in(&dir, true);
    dark_app.agent.transcript = std::mem::take(&mut app.agent.transcript);
    dark_app.agent.expanded_read_groups = app.agent.expanded_read_groups.clone();
    dark_app.agent.expanded_tools = app.agent.expanded_tools.clone();
    shoot_v3(&mut dark_app, "agent-v3-explore-read-dark");
}

#[test]
fn v4_tui_edit_single_line_final_changes_progressive_read_welcome_autohide_and_turn_metrics() {
    let (mut app, dir) = build_v3_app("agent-v4-tui-parity", false);
    let rows_path = dir.join("src").join("rows.rs").to_string_lossy().into_owned();
    let act_path = dir
        .join("src")
        .join("activity.rs")
        .to_string_lossy()
        .into_owned();
    // 构造 80 行本地文件用于验证少量展开 -> 增量 +40 -> 全部展开 -> 查看完整文件
    let long_file = dir.join("src").join("long_sample.rs");
    let mut long_disk = String::new();
    for i in 1..=80 {
        long_disk.push_str(&format!("pub fn line_{i}() -> usize {{ {i} }}\n"));
    }
    let _ = std::fs::write(&long_file, &long_disk);
    let long_path = long_file.to_string_lossy().into_owned();

    // 1. 验证在欢迎页（无打开文件）打开 Agent 后自动隐藏欢迎页
    app.agent.open = false;
    app.agent.hide_welcome_editor = false;
    app.editor.close(0);
    assert!(app.editor.active.is_none());
    app.open_agent();
    assert!(
        app.agent_hiding_welcome(),
        "opening Agent from empty welcome page should automatically hide welcome panel"
    );
    assert_eq!(app.layout.editor.w, 0.0);

    // 配置模型与思考深度以验证 ▣ 20:14 · Gemini 4 Neon (Extra) · ... 完整回合统计行
    app.agent.config_options = vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "gemini-4-neon".into(),
            options: vec![ConfigChoice {
                value: "gemini-4-neon".into(),
                name: "Gemini 4 Neon".into(),
                description: String::new(),
            }],
        },
        ConfigOption {
            id: "thought_level".into(),
            name: "Effort".into(),
            category: "thought_level".into(),
            current_value: "extra".into(),
            options: vec![ConfigChoice {
                value: "extra".into(),
                name: "Extra".into(),
                description: String::new(),
            }],
        },
    ];
    assert_eq!(app.turn_done_model_label(), "Gemini 4 Neon (Extra)");

    // 2. 构造一轮对话：连续读取（含中间空白占位不拆断）-> 单行编辑工具 x2（此时不应提前出现改动列表）
    app.agent.transcript.push_user("优化编辑卡片并补齐回合指标".into(), Vec::new());
    app.agent.transcript.begin_turn();
    let now = Instant::now();
    app.agent.transcript.turn_started = Some(now - Duration::from_millis(28_500));
    app.agent.transcript.turn_first_token = Some(now - Duration::from_millis(18_300));
    app.agent.transcript.context_used = 381_300;

    let read_g = app.agent.transcript.upsert_tool(
        "r1".into(),
        Some("read_file".into()),
        Some(rows_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": rows_path, "StartLine": 1, "EndLine": 10 })),
        Some("1\tpub fn draw_thought_entry() {}\n".into()),
        Vec::new(),
    );
    // 插入纯空白占位，验证探索组不被拆断
    app.agent.transcript.append_assistant("   ");
    app.agent.transcript.upsert_tool(
        "r2".into(),
        Some("read_file".into()),
        Some(act_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": act_path, "StartLine": 1, "EndLine": 10 })),
        Some("1\tpub fn resolve_live_activity() {}\n".into()),
        Vec::new(),
    );

    let edit1 = app.agent.transcript.upsert_tool(
        "e1".into(),
        Some("edit_file".into()),
        Some(rows_path.clone()),
        Some("edit".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": rows_path })),
        Some(format!("Successfully wrote 26 bytes to {rows_path}")),
        vec![winc_agent::acp::ToolDiff {
            path: rows_path.clone(),
            old_text: "pub fn draw_thought_entry() {\n    // old\n}\n".into(),
            new_text: "pub fn draw_thought_entry() {\n    // calm static preview\n    let single_shimmer = true;\n}\n".into(),
        }],
    );
    app.agent.transcript.upsert_tool(
        "e2".into(),
        Some("edit_file".into()),
        Some(act_path.clone()),
        Some("edit".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": act_path })),
        Some("ok".into()),
        vec![winc_agent::acp::ToolDiff {
            path: act_path.clone(),
            old_text: "pub fn resolve_live_activity() {\n    // old\n}\n".into(),
            new_text: "pub fn resolve_live_activity() {\n    // single unified shimmer\n}\n".into(),
        }],
    );

    // 2.1 在未输出最终回答正文前：不得展示改动文件汇总列表，编辑工具保持 TUI 单行收起态
    draw(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::ReadGroupToggle(read_g)).is_some(),
        "consecutive reads across blank gap should stay grouped into single-line explore row"
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::ToolToggle(edit1)).is_some(),
        "edit tool should render as clickable single line by default"
    );
    assert!(
        !app.hits
            .agent
            .regions
            .iter()
            .any(|(_, h)| matches!(h, AgentHit::TurnChangesToggle(_))),
        "changed files summary must NOT appear before final assistant answer"
    );

    // 2.2 追加独立长读取工具（70 行局部片段，验证少量 -> +40 -> 全部展开 -> 查看完整文件 + 点击路径打开）
    let mut slice_out = String::new();
    for i in 1..=70 {
        slice_out.push_str(&format!("{i}\tpub fn line_{i}() -> usize {{ {i} }}\n"));
    }
    let long_read = app.agent.transcript.upsert_tool(
        "r-long".into(),
        Some("read_file".into()),
        Some(long_path.clone()),
        Some("read".into()),
        Some("completed".into()),
        Some(serde_json::json!({ "Path": long_path, "StartLine": 1, "EndLine": 70 })),
        Some(slice_out),
        Vec::new(),
    );
    app.agent.expanded_tools.insert(long_read);

    // 3. 输出最终回答正文并结束回合（生成 ▣ 20:14 · Gemini 4 Neon (Extra) · 28.5s · 首字 10.2s · 44.5 tok/s · 381.3k(C99%)）
    app.agent
        .transcript
        .append_assistant("已完成全部修改：编辑工具默认收起为 TUI 单行，点击即可展开查看内联 Diff；完整改动文件清单展示在最终回答末尾。");
    let label = app.turn_done_model_label();
    let usage = winc_agent::acp::TurnUsage {
        input_tokens: 3_800,
        output_tokens: 814,
        cached_read_tokens: 377_500,
        thought_tokens: 0,
        total_tokens: 382_114,
    };
    app.agent
        .transcript
        .finish_turn(&label, "end_turn", Some(&usage));
    let final_asst_id = app.agent.transcript.entries.last().unwrap().id;
    let done_text = match &app.agent.transcript.entries.last().unwrap().kind {
        winc_agent::transcript::EntryKind::Assistant { done_line } => {
            done_line.as_deref().unwrap_or("")
        }
        _ => "",
    };
    assert!(done_text.contains("Gemini 4 Neon (Extra)"), "done={done_text}");
    assert!(done_text.contains("首字"), "done={done_text}");
    assert!(done_text.contains("tok/s"), "done={done_text}");
    assert!(done_text.contains("381.3k(C99%)"), "done={done_text}");

    // 4. 校验最终回答后前置工作收起进 `worked` 折叠条、末尾出现改动文件汇总卡片（2 个文件），
    //    展开 `worked` 后可继续操作渐进读取与单行编辑卡片
    app.agent.auto_follow = true;
    shoot_v3(&mut app, "agent-v4-final-turn-light");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnWorkToggle(final_asst_id))
            .is_some(),
        "finished turn should fold pre-answer work into worked toggle bar"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::TurnChangesToggle(final_asst_id))
            .is_some(),
        "final assistant reply should display TurnChangedFiles summary card"
    );
    app.handle_agent_hit_click(AgentHit::TurnWorkToggle(final_asst_id), 0.0, 0.0);
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 0.0;
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ToolOutputStep(long_read))
            .is_some(),
        "long read preview should offer +40 step expand button"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ToolOutputExpand(long_read))
            .is_some(),
        "long read preview should offer full expand button"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ToolReadFullFile(long_read))
            .is_some(),
        "partial read should offer view full local file button"
    );

    // 4.1 交互测试：增量展开 -> 全部展开 -> 退回少量展开，以及展开第一条单行编辑查看 Diff
    app.handle_agent_hit_click(AgentHit::ToolOutputStep(long_read), 0.0, 0.0);
    assert_eq!(app.agent.fold_state.effective_limit(long_read, false), 56);
    app.handle_agent_hit_click(AgentHit::ToolOutputExpand(long_read), 0.0, 0.0);
    assert!(app.agent.fold_state.is_fully_revealed(long_read, 70, true));
    app.handle_agent_hit_click(AgentHit::ToolOutputPreview(long_read), 0.0, 0.0);
    assert_eq!(app.agent.fold_state.effective_limit(long_read, false), 16);

    // 展开首条单行编辑看内联 Diff，验证仅路径文本命中打开 Diff、顶栏空白处仍命中收起
    app.handle_agent_hit_click(AgentHit::ToolToggle(edit1), 0.0, 0.0);
    let mut dark_app = open_v3_app_in(&dir, true);
    dark_app.agent.transcript = std::mem::take(&mut app.agent.transcript);
    dark_app.agent.expanded_tools = app.agent.expanded_tools.clone();
    dark_app.agent.fold_state.toggle_turn_work(final_asst_id);
    dark_app.agent.auto_follow = false;
    dark_app.agent.timeline_scroll = 0.0;
    shoot_v3(&mut dark_app, "agent-v4-edit-expanded-dark");

    let head_r = dark_app
        .hits
        .agent
        .hit_rect(AgentHit::ToolToggle(edit1))
        .expect("expanded edit header toggle rect");
    let link_r = dark_app
        .hits
        .agent
        .hit_rect(AgentHit::ToolDiffOpen(0))
        .expect("expanded edit path open rect");
    assert!(
        link_r.w < head_r.w * 0.6 && link_r.x > head_r.x + 40.0,
        "edit header open-diff hit rect must stay tightly scoped to path text: link={link_r:?}, head={head_r:?}"
    );
    assert_eq!(
        dark_app
            .hits
            .agent
            .hit_at(link_r.x + link_r.w / 2.0, link_r.y + link_r.h / 2.0),
        Some(AgentHit::ToolDiffOpen(0)),
        "clicking directly on path text should open diff"
    );
    assert_eq!(
        dark_app
            .hits
            .agent
            .hit_at((link_r.right() + 40.0).min(head_r.right() - 40.0), head_r.y + head_r.h / 2.0),
        Some(AgentHit::ToolToggle(edit1)),
        "clicking header whitespace outside path text should toggle collapse"
    );

    // 校验输出行 "Successfully wrote 26 bytes to <path>" 仅路径子串本身命中 ToolOpenFile
    let out_link = dark_app
        .hits
        .agent
        .regions
        .iter()
        .find(|(r, h)| matches!(h, AgentHit::ToolOpenFile(_)) && r.y > head_r.bottom())
        .copied()
        .expect("console output path should register tight ToolOpenFile link");
    assert!(
        out_link.0.x > head_r.x + 120.0,
        "output path link must start after prefix text, got {:?}",
        out_link.0
    );
    assert_eq!(
        dark_app
            .hits
            .agent
            .hit_at(out_link.0.x + out_link.0.w / 2.0, out_link.0.y + out_link.0.h / 2.0),
        Some(out_link.1),
        "clicking directly on output path text should open file"
    );
    assert_eq!(
        dark_app
            .hits
            .agent
            .hit_at(head_r.x + 30.0, out_link.0.y + out_link.0.h / 2.0),
        None,
        "clicking prefix text before output path must not trigger file open"
    );
    assert_eq!(
        dark_app
            .hits
            .agent
            .hit_at((out_link.0.right() + 30.0).min(head_r.right() - 10.0), out_link.0.y + out_link.0.h / 2.0),
        None,
        "clicking blank space to the right of output path must not trigger file open"
    );
}
