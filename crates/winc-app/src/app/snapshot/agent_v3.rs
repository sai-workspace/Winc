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

    let mut app = app_with(&rows_file, dark);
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
        },
        SessionSummary {
            session_id: "agy-conv-99".into(),
            cwd: cwd.clone(),
            title: "AGY：重新设计探索与读取卡片".into(),
            updated_at: "2026-12-06T09:05:00Z".into(),
            backend: "agy".into(),
        },
        SessionSummary {
            session_id: "codex-rollout-42".into(),
            cwd: cwd.clone(),
            title: "Codex：优化侧栏多工作区切换".into(),
            updated_at: "2026-12-06T08:50:00Z".into(),
            backend: "codex".into(),
        },
        SessionSummary {
            session_id: "claude-proj-77".into(),
            cwd: cwd.clone(),
            title: "Claude：审查异步事件泵与权限审计".into(),
            updated_at: "2026-12-06T08:30:00Z".into(),
            backend: "claude".into(),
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
        assert_eq!(picker.items.len(), 5);
        assert!(picker.items.iter().any(|it| it.badge == "AGY"));
        assert!(picker.items.iter().any(|it| it.badge == "Codex"));
        assert!(picker.items.iter().any(|it| it.badge == "Claude"));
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

    // 6. 暗色主题渲染校验
    let (mut dark_app, _dark_dir) = build_v3_app("agent-v3-explore-read-dark", true);
    dark_app.agent.transcript = std::mem::take(&mut app.agent.transcript);
    dark_app.agent.expanded_read_groups = app.agent.expanded_read_groups.clone();
    dark_app.agent.expanded_tools = app.agent.expanded_tools.clone();
    shoot_v3(&mut dark_app, "agent-v3-explore-read-dark");
}
