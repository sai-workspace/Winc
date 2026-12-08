//! 【Winc Agent】【全量悬停与命中优先级回归测试】覆盖：
//! 1. Code Mode 与终端命令展开卡片的右上角复制键不再被标题行 `ToolToggle` 遮蔽；
//! 2. `AgentHit::is_pointer()` 正确映射 `ComposerCodeMode`、输入框与独立收起按钮指针；
//! 3. 侧栏工作区目录行右侧折叠箭头无悬停死区；
//! 4. 只读探索卡片拆分路径文本/打开按钮热区并使用独立 `ToolCollapse` 收起；
//! 5. 上下文窗口弹窗共享 `ModalClose` 的标题栏与关闭键互不串扰高亮。

use std::path::PathBuf;

use serde_json::json;

use super::*;
use crate::app::agent::codemode_panel::CodeModeHit;
use crate::app::agent::prompt_config_panel::PromptConfigHit;
use crate::app::agent::{AgentHit, AgentModal};

/// 构建已打开且全宽显示的 Agent 测试实例。
///
/// 参数:
/// - `name`: 临时样本目录名称
/// - `dark`: 是否启用暗色主题
///
/// 返回:
/// - `(应用实例, 临时样本目录路径)`
fn build_v22_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v22-hover".into());
    app.agent.transcript.title = Some("悬停交互回归".into());
    app.relayout();
    (app, dir)
}

/// 截取当前离屏渲染缓冲像素副本。
///
/// 参数:
/// - `app`: 应用状态
///
/// 返回:
/// - `(像素数组, 物理宽度, 物理高度)`
fn capture_frame(app: &App) -> (Vec<u32>, u32, u32) {
    let snap = app
        .frame
        .renderer
        .as_ref()
        .expect("测试实例应持有离屏渲染器")
        .snapshot()
        .expect("已完成绘制的测试实例应存在像素快照");
    (snap.pixels.clone(), snap.width, snap.height)
}

/// 统计两帧同尺寸离屏快照在指定逻辑矩形内的像素差异数。
///
/// 参数:
/// - `a`: 第一帧 `(像素数组, 物理宽度, 物理高度)`
/// - `b`: 第二帧 `(像素数组, 物理宽度, 物理高度)`
/// - `rect`: 需比对的逻辑像素矩形
///
/// 返回:
/// - 矩形内颜色发生变化的像素数量
fn diff_pixels_in_rect(a: &(Vec<u32>, u32, u32), b: &(Vec<u32>, u32, u32), rect: Rect) -> usize {
    let (pa, width, height) = a;
    let pb = &b.0;
    let x0 = ((rect.x * SCALE).floor().max(0.0) as u32).min(*width);
    let y0 = ((rect.y * SCALE).floor().max(0.0) as u32).min(*height);
    let x1 = ((rect.right() * SCALE).ceil().max(0.0) as u32).min(*width);
    let y1 = ((rect.bottom() * SCALE).ceil().max(0.0) as u32).min(*height);
    let mut changed = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            let idx = (y * *width + x) as usize;
            if pa[idx] != pb[idx] {
                changed += 1;
            }
        }
    }
    changed
}

#[test]
fn pointer_cursor_classification_matches_clickable_and_text_fields() {
    // 1. 可点击控件必须返回手形指针
    assert!(AgentHit::ComposerCodeMode.is_pointer());
    assert!(AgentHit::ToolCollapse(42).is_pointer());
    assert!(AgentHit::ThoughtCollapse(42).is_pointer());

    // 2. 弹窗内文本输入框禁止返回手形指针，以便呈现文本光标
    assert!(!AgentHit::PromptConfig(PromptConfigHit::Field(0)).is_pointer());
    assert!(!AgentHit::PromptConfig(PromptConfigHit::Field(1)).is_pointer());
    assert!(!AgentHit::CodeMode(CodeModeHit::YieldField).is_pointer());
}

#[test]
fn code_mode_and_command_copy_buttons_are_not_shadowed_by_tool_header() {
    let (mut app, dir) = build_v22_app("agent-v22-copy-unshadowed", false);
    app.agent
        .transcript
        .push_user("验证 Code Mode 与命令卡片复制键命中优先级".into(), Vec::new());

    // 1. 写入展开态 Code Mode 与终端命令两条工具卡片
    app.agent.transcript.upsert_tool(
        "cm-copy-1".into(),
        Some("exec".into()),
        Some("exec: copy test".into()),
        Some("code_mode".into()),
        Some("completed".into()),
        Some(json!({ "code": "const x = 1;\nconsole.log(x);" })),
        Some("cell-1 completed\n1".into()),
        Vec::new(),
    );
    app.agent.transcript.upsert_tool(
        "cmd-copy-1".into(),
        Some("run_command".into()),
        Some("cargo --version".into()),
        Some("execute".into()),
        Some("completed".into()),
        Some(json!({ "command": "cargo --version" })),
        Some("cargo 1.99.0".into()),
        Vec::new(),
    );

    let tool_ids: Vec<u64> = app
        .agent
        .transcript
        .entries
        .iter()
        .filter_map(|e| matches!(e.kind, winc_agent::transcript::EntryKind::Tool { .. }).then_some(e.id))
        .collect();
    assert_eq!(tool_ids.len(), 2);
    for &id in &tool_ids {
        app.agent.expanded_tools.insert(id);
    }

    paint(&mut app);

    // 2. 逐个验证两张卡片的 CodeCopy 按钮中心不会被 ToolToggle 遮蔽
    let cm_copy_id = (tool_ids[0] << 16) ^ 0xC0D3;
    let cmd_copy_id = (tool_ids[1] << 16) ^ 0xC0DE;
    for copy_hit in [AgentHit::CodeCopy(cm_copy_id), AgentHit::CodeCopy(cmd_copy_id)] {
        let rect = app
            .hits
            .agent
            .hit_rect(copy_hit)
            .expect("展开工具卡片应注册 CodeCopy 按钮热区");
        let cx = rect.x + rect.w / 2.0;
        let cy = rect.y + rect.h / 2.0;
        assert_eq!(
            app.hits.agent.hit_at(cx, cy),
            Some(copy_hit),
            "CodeCopy 热区中心应优先命中自身而非被整行 ToolToggle 遮蔽"
        );
        app.on_mouse_move(cx, cy);
        assert_eq!(app.pointer.hover, Hover::Agent(copy_hit));
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sidebar_workspace_chevron_has_no_hover_dead_zone() {
    let (mut app, dir) = build_v22_app("agent-v22-sidebar-chevron", false);
    paint(&mut app);

    // 1. 悬停侧栏工作区目录行中部触发悬浮新建按钮出现
    let folder_r = app
        .hits
        .agent
        .hit_rect(AgentHit::SidebarProjectToggle)
        .expect("侧栏应渲染当前工作区目录折叠行");
    let mid_y = folder_r.y + folder_r.h / 2.0;
    app.on_mouse_move(folder_r.x + 28.0, mid_y);
    assert_eq!(app.pointer.hover, Hover::Agent(AgentHit::SidebarProjectToggle));
    paint(&mut app);

    // 2. 悬停态重绘后移动至右侧折叠箭头区域，仍应稳定命中 SidebarProjectToggle
    let chev_x = folder_r.right() - 8.0;
    assert_eq!(
        app.hits.agent.hit_at(chev_x, mid_y),
        Some(AgentHit::SidebarProjectToggle),
        "目录行右侧折叠箭头处不应出现悬停死区"
    );
    app.on_mouse_move(chev_x, mid_y);
    assert_eq!(app.pointer.hover, Hover::Agent(AgentHit::SidebarProjectToggle));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explore_read_card_splits_open_hits_and_uses_independent_tool_collapse() {
    let (mut app, dir) = build_v22_app("agent-v22-explore-hits", false);
    let sample_file = dir.join("demo.rs");
    std::fs::write(&sample_file, "fn main() {\n    println!(\"ok\");\n}\n").unwrap();

    app.agent
        .transcript
        .push_user("读取示例文件".into(), Vec::new());
    app.agent.transcript.upsert_tool(
        "read-1".into(),
        Some("read_file".into()),
        Some(sample_file.to_string_lossy().into_owned()),
        Some("read".into()),
        Some("completed".into()),
        Some(json!({ "path": sample_file.to_string_lossy() })),
        Some("1: fn main() {\n2:     println!(\"ok\");\n3: }".into()),
        Vec::new(),
    );
    let entry_id = app
        .agent
        .transcript
        .entries
        .iter()
        .find_map(|e| matches!(e.kind, winc_agent::transcript::EntryKind::Tool { .. }).then_some(e.id))
        .expect("应存在只读工具条目");
    app.agent.expanded_tools.insert(entry_id);

    paint(&mut app);

    // 1. 路径文本与右上角快捷打开按钮使用两个独立 ToolOpenFile 索引，避免悬停串扰
    let open_hits: Vec<AgentHit> = app
        .hits
        .agent
        .regions
        .iter()
        .filter_map(|(_, h)| matches!(h, AgentHit::ToolOpenFile(_)).then_some(*h))
        .collect();
    assert_eq!(open_hits.len(), 2, "展开只读卡片应为图标与路径分别注册热区");
    assert_ne!(open_hits[0], open_hits[1], "快捷打开图标与路径文本不应复用同一 AgentHit");

    // 2. 底部收起按钮使用独立 ToolCollapse，点击后立即收起工具卡片
    let collapse_hit = AgentHit::ToolCollapse(entry_id);
    let collapse_r = app
        .hits
        .agent
        .hit_rect(collapse_hit)
        .expect("展开只读卡片底部应注册独立 ToolCollapse 热区");
    app.on_mouse_move(collapse_r.x + collapse_r.w / 2.0, collapse_r.y + collapse_r.h / 2.0);
    assert_eq!(app.pointer.hover, Hover::Agent(collapse_hit));

    app.handle_agent_hit_click(collapse_hit, 0.0, 0.0);
    assert!(
        !app.agent.expanded_tools.contains(&entry_id),
        "点击底部 ToolCollapse 应收起工具卡片"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn context_window_title_hover_does_not_cross_highlight_close_button() {
    let (mut app, dir) = build_v22_app("agent-v22-context-close-isolation", false);
    app.agent.transcript.context_used = 48_000;
    app.agent.transcript.context_window = 200_000;
    app.execute_agent_input_text("/context".into());
    assert!(matches!(app.agent.modal, Some(AgentModal::Context(_))));

    paint(&mut app);
    let base_shot = capture_frame(&app);
    let close_rects: Vec<Rect> = app
        .hits
        .agent
        .regions
        .iter()
        .filter_map(|(r, h)| (*h == AgentHit::ModalClose).then_some(*r))
        .collect();
    assert!(
        close_rects.len() >= 2,
        "/context 标题栏应分别注册标题折叠区与关闭按钮两个 ModalClose 区域"
    );
    let title_r = close_rects[0];
    let close_r = close_rects[1];

    // 1. 仅悬停左侧「上下文窗口 ▾」标题，右侧关闭按钮像素不得被连带点亮
    app.on_mouse_move(title_r.x + title_r.w / 2.0, title_r.y + title_r.h / 2.0);
    paint(&mut app);
    let hovered_shot = capture_frame(&app);

    assert!(
        diff_pixels_in_rect(&base_shot, &hovered_shot, title_r) > 0,
        "悬停左侧上下文窗口标题时应呈现悬停反馈"
    );
    assert_eq!(
        diff_pixels_in_rect(&base_shot, &hovered_shot, close_r),
        0,
        "悬停左侧标题时右侧关闭按钮不应被串扰高亮"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
