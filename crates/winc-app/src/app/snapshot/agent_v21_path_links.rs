//! 【Winc Agent】【助手可点击本地路径样式、交互与效率回归测试】覆盖：
//! 1. 行内代码绝对路径、纯正文相对路径、系统绝对路径、`:line` 行号定位与 `file://` 显式链接的识别与专属样式；
//! 2. 排除普通代码片段（如 `Grep -i`、`needle`）、不存在目录、网址 URL、日期与 `/goal` 斜杠命令；
//! 3. 悬停手形指针 + 淡蓝胶囊、左键直接打开并定位行号、右键 `FileRef` 全套菜单命令；
//! 4. 40 KiB 含千级伪路径的对抗文本在单次排版内受探测配额保护且毫秒级完成。

use std::path::PathBuf;
use std::time::Instant;

use super::*;
use crate::app::agent::AgentHit;
use crate::app::agent::context_menu::{AgentMenuCommand, AgentMenuTarget};
use crate::app::agent::path_links::{PathProbeCache, enrich_markdown_blocks};
use crate::app::input::context_menu::{MenuCommand, MenuEntry};

fn build_v21_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v21-paths".into());
    app.agent.transcript.title = Some("可点击路径与右键支持".into());
    app.relayout();
    (app, dir)
}

fn shoot_v21(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

fn menu_commands(app: &App) -> Vec<(MenuCommand, bool)> {
    app.overlays
        .context_menu
        .as_ref()
        .map(|m| {
            m.entries
                .iter()
                .filter_map(|e| match *e {
                    MenuEntry::Item(cmd, enabled) => Some((cmd, enabled)),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn assistant_clickable_paths_render_open_and_support_context_menu() {
    use AgentMenuCommand as Cmd;
    use MenuCommand as Global;

    let (mut app, dir) = build_v21_app("agent-v21-path-links", false);
    let report = dir.join("tool-audit-report-20261209.md");
    std::fs::write(&report, "# Audit Report\nline 2\nline 3 target\nline 4\n").unwrap();
    std::fs::create_dir_all(dir.join("tooltest")).unwrap();
    let nb = dir.join("tooltest/test.ipynb");
    std::fs::write(&nb, "{\n  \"cells\": []\n}\n").unwrap();
    let demo = dir.join("src/demo_jump.rs");
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        &demo,
        "fn l1() {}\nfn l2() {}\nfn l3() {}\nfn l4() {}\nfn line_five_target() {}\n",
    )
    .unwrap();

    let report_abs = report.to_string_lossy().replace('\\', "/");
    let reply = format!(
        "1. P1 · `Grep -i` 静默失效：`-i: true` 被丢弃，`needle` 查不到 5000 行 `NEEDLE`，不存在目录 `~/.config/NonExistentToolAudit/screenshots/` 保持普通灰胶囊。\n\n\
         **报告路径**：`{report_abs}`\n\n\
         测试目录已收敛，tooltest/test.ipynb 未被修改，行号跳转请看 `src/demo_jump.rs:5`，也可通过显式链接 [查看报告第 3 行](file://{report_abs}#L3) 打开，斜杠命令 /goal 与网址 https://example.com/a/b.rs 均不误判。"
    );
    app.agent.transcript.push_user("查看巡检报告与路径".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant(&reply);
    app.agent
        .transcript
        .finish_turn("DeepSeek-V4.1-Flash", "end_turn", None);
    paint(&mut app);

    // 1. 验证真实文件全部入表且无普通代码片段、网址或不存在目录误判
    let targets = app.hits.agent.file_targets.clone();
    assert!(
        targets.iter().any(|(p, l)| p.ends_with("tool-audit-report-20261209.md") && l.is_none()),
        "行内代码绝对路径应识别为可点击目标，实际={targets:?}"
    );
    assert!(
        targets.iter().any(|(p, l)| p.ends_with("tooltest/test.ipynb") && l.is_none()),
        "纯正文相对路径应识别为可点击目标，实际={targets:?}"
    );
    assert!(
        targets.iter().any(|(p, l)| p.ends_with("src/demo_jump.rs") && *l == Some(5)),
        "带 :5 行号的相对路径应识别路径与行号，实际={targets:?}"
    );
    assert!(
        targets.iter().any(|(p, l)| p.ends_with("tool-audit-report-20261209.md") && *l == Some(3)),
        "显式 file://#L3 链接应识别路径与行号，实际={targets:?}"
    );
    assert!(
        !targets.iter().any(|(p, _)| {
            p.contains("Grep")
                || p.contains("NonExistentToolAudit")
                || p.contains("example.com")
                || p.contains("goal")
        }),
        "普通代码、不存在目录、URL 与斜杠命令不得误判为本地路径，实际={targets:?}"
    );

    // 2. 悬停在报告绝对路径上应切换为手形指针并绘制淡蓝悬停胶囊（采集亮/暗双主题快照）
    let report_idx = targets
        .iter()
        .position(|(p, l)| p.ends_with("tool-audit-report-20261209.md") && l.is_none())
        .unwrap();
    let report_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ToolOpenFile(report_idx))
        .expect("报告路径应注册 ToolOpenFile 热区");
    app.on_mouse_move(report_r.x + 12.0, report_r.y + report_r.h / 2.0);
    assert_eq!(
        app.pointer.cursor_icon,
        winit::window::CursorIcon::Pointer,
        "悬停在可点击路径上必须切换为手形指针"
    );
    shoot_v21(&mut app, "agent-v21-path-links-hover-light");

    app.set_theme(winit::window::Theme::Dark);
    paint(&mut app);
    let report_r_dark = app
        .hits
        .agent
        .hit_rect(AgentHit::ToolOpenFile(report_idx))
        .unwrap();
    app.on_mouse_move(report_r_dark.x + 12.0, report_r_dark.y + report_r_dark.h / 2.0);
    shoot_v21(&mut app, "agent-v21-path-links-hover-dark");

    // 3. 右键点击可点击路径弹出完整 FileRef 上下文菜单，并验证复制绝对/相对路径
    right_click(
        &mut app,
        (report_r_dark.x + 12.0, report_r_dark.y + report_r_dark.h / 2.0),
    );
    assert!(matches!(
        app.overlays.context_menu.as_ref().map(|m| &m.target),
        Some(MenuTarget::Agent(AgentMenuTarget::FileRef { .. }))
    ));
    let cmds = menu_commands(&app);
    for expected in [
        (Global::Agent(Cmd::OpenToolFile), true),
        (Global::OpenWithDefaultApp, true),
        (Global::Agent(Cmd::AttachFileToComposer), true),
        (Global::CopyPath, true),
        (Global::CopyRelativePath, true),
        (Global::RevealInTree, true),
        (Global::Reveal, true),
    ] {
        assert!(
            cmds.contains(&expected),
            "路径右键菜单应包含 {expected:?}，实际={cmds:?}"
        );
    }
    app.run_menu_command(Global::CopyRelativePath);
    assert_eq!(
        app.clipboard.copied.as_deref(),
        Some("tool-audit-report-20261209.md")
    );

    // 4. 左键点击 `src/demo_jump.rs:5` 自动取消 Agent 最大化、在主编辑器打开文件并定位至第 5 行
    let jump_idx = app
        .hits
        .agent
        .file_targets
        .iter()
        .position(|(p, l)| p.ends_with("src/demo_jump.rs") && *l == Some(5))
        .unwrap();
    let jump_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ToolOpenFile(jump_idx))
        .unwrap();
    click(&mut app, (jump_r.x + 8.0, jump_r.y + jump_r.h / 2.0));
    assert!(!app.agent.maximized, "点击路径打开文件后应展示左侧主编辑器");
    let opened = app.editor.active().expect("应在编辑器中打开 demo_jump.rs");
    assert!(
        opened
            .path
            .as_ref()
            .is_some_and(|p| p.ends_with("src/demo_jump.rs")),
        "活动文档应为 demo_jump.rs，实际={:?}",
        opened.path
    );
    let caret_line = opened.text().pos_to_line_col(opened.selection.head).0;
    assert_eq!(caret_line, 4, "应精准定位到 1-based 第 5 行（0-based 第 4 行）");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn path_detection_handles_large_markdown_with_bounded_probes_and_fast_skip() {
    let dir = sample_folder("agent-v21-path-perf");
    let real = dir.join("Cargo.toml");
    let mut big = String::with_capacity(48 * 1024);
    for i in 0..800 {
        big.push_str(&format!(
            "第 {i} 段：检查 /goal 与 2026/12/09 还有 https://example.com/p/{i}/x.rs 以及不存在路径 /nonexistent/dir_{i}/file_{i}.txt 和 `Cargo.toml`。\n\n"
        ));
    }

    let mut cache = PathProbeCache::default();
    let mut parsed = winc_preview::markdown::parse(&big);
    let t0 = Instant::now();
    enrich_markdown_blocks(&mut parsed.blocks, &dir, &mut cache);
    let first_ms = t0.elapsed().as_millis();
    assert!(
        first_ms < 250,
        "40 KiB 对抗文本首次路径识别受配额保护应极速完成，实际耗时 {first_ms}ms"
    );

    // 确认缓存热命中路径下重复识别接近零耗时且真实文件 `Cargo.toml` 已成功链接
    let mut parsed2 = winc_preview::markdown::parse(&big);
    let t1 = Instant::now();
    enrich_markdown_blocks(&mut parsed2.blocks, &dir, &mut cache);
    let second_ms = t1.elapsed().as_millis();
    assert!(
        second_ms < 100,
        "命中探测缓存后的第二次识别应极速完成，实际耗时 {second_ms}ms"
    );
    let expected_suffix = real.to_string_lossy().to_string();
    let found_cargo = parsed2.blocks.iter().any(|b| match b {
        winc_preview::markdown::Block::Paragraph(inl) => {
            inl.links.iter().any(|u| u.contains(&expected_suffix))
        }
        _ => false,
    });
    assert!(found_cargo, "工作区顶层行内代码 `Cargo.toml` 应被零 stat 顶层表快速命中");

    let _ = std::fs::remove_dir_all(dir);
}
