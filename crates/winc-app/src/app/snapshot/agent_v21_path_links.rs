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
use crate::app::agent::path_links::{
    PathProbeCache, enrich_markdown_blocks, enrich_markdown_blocks_with_roots,
};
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

/// 【Winc Agent】【回复链接】验证正文与表格内的网页链接能独立点击并复制原始地址
#[test]
fn assistant_markdown_web_links_in_paragraph_and_table() {
    let (mut app, dir) = build_v21_app("agent-v21-web-links", false);
    let repo = "https://github.com/DEEIX-AI/Winc";
    let pr = "https://github.com/DEEIX-AI/Winc/pull/1674#discussion";
    let reply = format!(
        "官方上游 [DEEIX-AI/Winc]({repo}) 更新了。[忽略](custom:ignored)\n\n\
         | PR | 改动内容 |\n| --- | --- |\n| [#1674]({pr}) | 全局搜索 |"
    );
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant(&reply);
    app.agent.transcript.finish_turn("test", "end_turn", None);
    paint(&mut app);

    // 1. 仅允许系统支持的外链进入点击目标列表
    assert_eq!(app.hits.agent.url_targets, [repo, pr]);
    for (index, url) in [repo, pr].into_iter().enumerate() {
        // 2. 从实际排版坐标触发悬停、点击与右键复制
        let hit = AgentHit::ToolOpenUrl(index);
        let rect = app.hits.agent.hit_rect(hit).expect("链接应具有可点击区域");
        let point = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        app.on_mouse_move(point.0, point.1);
        assert_eq!(app.pointer.hover, Hover::Agent(hit));
        assert_eq!(app.pointer.cursor_icon, winit::window::CursorIcon::Pointer);
        click(&mut app, point);
        right_click(&mut app, point);
        assert!(menu_commands(&app).contains(&(MenuCommand::CopyLinkUrl, true)));
        app.run_menu_command(MenuCommand::CopyLinkUrl);
        assert_eq!(app.clipboard_text().as_deref(), Some(url));
    }
    let _ = std::fs::remove_dir_all(dir);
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
    let report_point = (report_r.x + report_r.w / 2.0, report_r.y + report_r.h / 2.0);
    app.on_mouse_move(report_point.0, report_point.1);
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
    let report_point_dark = (
        report_r_dark.x + report_r_dark.w / 2.0,
        report_r_dark.y + report_r_dark.h / 2.0,
    );
    app.on_mouse_move(report_point_dark.0, report_point_dark.1);
    shoot_v21(&mut app, "agent-v21-path-links-hover-dark");

    // 3. 右键点击可点击路径弹出完整 FileRef 上下文菜单，并验证复制绝对/相对路径
    right_click(&mut app, report_point_dark);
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
    assert!(app.agent_workspace_mode() && app.layout.editor.w > 0.0, "应在 Agent 模式打开编辑器");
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
        first_ms < 1_000,
        "40 KiB 对抗文本首次路径识别受配额保护应快速完成，实际耗时 {first_ms}ms"
    );

    // 确认缓存热命中路径下重复识别不再产生磁盘探测且真实文件 `Cargo.toml` 已成功链接
    let stats_after_first = cache.stat_calls;
    let reads_after_first = cache.read_dir_calls;
    let mut parsed2 = winc_preview::markdown::parse(&big);
    let t1 = Instant::now();
    enrich_markdown_blocks(&mut parsed2.blocks, &dir, &mut cache);
    let second_ms = t1.elapsed().as_millis();
    assert!(
        second_ms < 1_000,
        "命中探测缓存后的第二次识别应快速完成，实际耗时 {second_ms}ms"
    );
    assert_eq!(
        cache.stat_calls, stats_after_first,
        "命中探测缓存后的第二次识别不应新增 metadata 探测"
    );
    assert_eq!(
        cache.read_dir_calls, reads_after_first,
        "命中顶层目录缓存后的第二次识别不应新增 read_dir 探测"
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

#[test]
fn cross_repo_relative_paths_mentioned_dirs_and_trailing_line_hints_open_cleanly() {
    let (mut app, ws_a) = build_v21_app("agent-v21-cross-ws-a", false);
    let repo_b = sample_folder("agent-v21-cross-repo-b");
    let ws_c = sample_folder("agent-v21-cross-ws-c");

    // 1. 复现真实跨仓库场景：当前工作区仅含补丁文件，目标源码位于回复提及的外部目录 repo_b
    let patch_file = ws_a.join("1209-MOJITOX-11925-v2.patch");
    std::fs::write(&patch_file, "--- a/file\n+++ b/file\n").unwrap();

    let java_rel = "zui_src/liquid/src/com/android/systemui/liquid/clock/LiquidGaussianClockTextView.java";
    let java_abs = repo_b.join(java_rel);
    std::fs::create_dir_all(java_abs.parent().unwrap()).unwrap();
    let java_body: String = (1..=470)
        .map(|n| format!("// line {n}\n"))
        .collect();
    std::fs::write(&java_abs, &java_body).unwrap();

    let ws_c_file = ws_c.join("pkg/extra_mod.rs");
    std::fs::create_dir_all(ws_c_file.parent().unwrap()).unwrap();
    std::fs::write(&ws_c_file, "pub fn from_ws_c() {}\n").unwrap();
    app.agent.workspaces.push(ws_c.clone());

    let repo_b_str = repo_b.to_string_lossy().to_string();
    let reply1 = format!(
        "## 结论\n\n\
         `1209-MOJITOX-11925-v2.patch` 只解决冒号不居中；改动仅 1 个文件，且已应用到 `{repo_b_str}`（分支 `mojito_a17_qssi_mp261120`）。\n\n\
         ## Patch 实现\n\n\
         文件：\n\
         `{java_rel}`（工作区 L416-461）\n\n\
         补丁前缀 `b/{java_rel}` 与另一工作区 `pkg/extra_mod.rs` 也应可点击。"
    );

    app.agent.transcript.push_user("了解这个 patch".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant(&reply1);
    app.agent.transcript.finish_turn("DeepSeek-V4.1-Flash", "end_turn", None);
    paint(&mut app);

    // 2. 验证：补丁文件、绝对目录 repo_b、跨目录相对路径+括号行号 L416、b/ 前缀及已登记工作区相对路径全部命中
    let targets = app.hits.agent.file_targets.clone();
    assert!(
        targets.iter().any(|(p, l)| p.ends_with("1209-MOJITOX-11925-v2.patch") && l.is_none()),
        "当前工作区补丁文件应命中，实际={targets:?}"
    );
    assert!(
        targets.iter().any(|(p, l)| p == &repo_b_str && l.is_none()),
        "回复提及的真实绝对目录 repo_b 应识别为可打开目录，实际={targets:?}"
    );
    let java_idx = targets
        .iter()
        .position(|(p, l)| p.ends_with("LiquidGaussianClockTextView.java") && *l == Some(416))
        .unwrap_or_else(|| {
            panic!("跨目录长相对路径及紧邻（工作区 L416-461）行号应一并识别，实际={targets:?}")
        });
    assert!(
        targets.iter().any(|(p, l)| p.ends_with("LiquidGaussianClockTextView.java") && l.is_none()),
        "带 b/ 补丁前缀的相对路径也应回退解析成功，实际={targets:?}"
    );
    assert!(
        targets.iter().any(|(p, _)| p.ends_with("extra_mod.rs")),
        "已登记的其余工作区中的相对路径应可回退命中，实际={targets:?}"
    );

    // 3. 点击跨目录相对路径链接：应直接在左侧编辑器打开 repo_b 下的真实源码并精准跳转至第 416 行
    let java_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::ToolOpenFile(java_idx))
        .expect("LiquidGaussianClockTextView.java 应注册点击热区");
    click(&mut app, (java_rect.x + 8.0, java_rect.y + java_rect.h / 2.0));
    let opened = app.editor.active().expect("点击跨目录路径后应在编辑器中打开目标文件");
    assert!(
        opened
            .path
            .as_ref()
            .is_some_and(|p| p.ends_with("LiquidGaussianClockTextView.java")),
        "应打开 LiquidGaussianClockTextView.java，实际={:?}",
        opened.path
    );
    let caret_line = opened.text().pos_to_line_col(opened.selection.head).0;
    assert_eq!(caret_line, 415, "应精准定位到 1-based 第 416 行（0-based 第 415 行）");

    // 4. 后续轮次即便未重复写出 repo_b，凭借会话级已验证目录记忆仍能继续识别相对路径
    app.agent.maximized = true;
    app.agent.transcript.push_user("继续查看实现细节".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent
        .transcript
        .append_assistant(&format!("后续分析见 `{java_rel}`（第 12 行）。"));
    app.agent.transcript.finish_turn("DeepSeek-V4.1-Flash", "end_turn", None);
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .file_targets
            .iter()
            .any(|(p, l)| p.ends_with("LiquidGaussianClockTextView.java") && *l == Some(12)),
        "后续轮次未重复绝对目录时，应借由会话目录记忆继续识别相对路径与中文括号行号，实际={:?}",
        app.hits.agent.file_targets
    );

    let _ = std::fs::remove_dir_all(ws_a);
    let _ = std::fs::remove_dir_all(repo_b);
    let _ = std::fs::remove_dir_all(ws_c);
}

#[test]
fn multi_workspace_prose_slashes_and_redraws_issue_zero_redundant_stats() {
    // 1. 构造 4 个工作区（主工作区 + 3 个额外工作区），仅在第 3 个额外工作区放入真实目标文件
    let ws_main = sample_folder("agent-v21-perf-main");
    let ws_e1 = sample_folder("agent-v21-perf-e1");
    let ws_e2 = sample_folder("agent-v21-perf-e2");
    let ws_e3 = sample_folder("agent-v21-perf-e3");
    let target_rel = "mod_x/target_perf.rs";
    let target_abs = ws_e3.join(target_rel);
    std::fs::create_dir_all(target_abs.parent().unwrap()).unwrap();
    std::fs::write(&target_abs, "pub fn fast_path() {}\n").unwrap();

    let extra_roots = vec![ws_e1.clone(), ws_e2.clone(), ws_e3.clone()];
    let prose = format!(
        "请核对 read/write、PC/移动端、UTF-8/GBK、true/false、O(1)/O(N)、foo/bar/baz.rs、\
         a/fake_root/item.rs、/v1/responses、/api/v1/users、/nonexistent/a/b.txt 与普通标识符 `TextPaint`、`Grep -i`。\n\n\
         唯一真实跨工作区文件：`{target_rel}`（L1）。"
    );

    // 2. 首次多工作区探测：全部伪斜杠与不存在绝对根段必须被顶层内存集零 stat 拦截，仅真实文件发出 1 次 metadata
    let mut cache = PathProbeCache::default();
    let mut parsed = winc_preview::markdown::parse(&prose);
    enrich_markdown_blocks_with_roots(&mut parsed.blocks, &ws_main, &extra_roots, &mut cache);

    let target_str = target_abs.to_string_lossy().to_string();
    let found_target = parsed.blocks.iter().any(|b| match b {
        winc_preview::markdown::Block::Paragraph(inl) => {
            inl.links.iter().any(|u| u.contains(&target_str))
        }
        _ => false,
    });
    assert!(found_target, "额外工作区中的真实文件必须被准确识别");

    let max_expected_stats = if cfg!(windows) { 4 } else { 1 };
    assert!(
        cache.stat_calls <= max_expected_stats,
        "多工作区伪斜杠与不存在根路径不应触发冗余 metadata（期望 <= {max_expected_stats}，实际 {}）",
        cache.stat_calls
    );
    assert!(
        cache.read_dir_calls <= 5,
        "每个根目录顶层条目缓存 15 秒内至多 read_dir 一次，实际={}",
        cache.read_dir_calls
    );

    // 3. 第二次探测同一文本：全部命中探测缓存与顶层目录缓存，新增 stat 与 read_dir 严格为 0
    let stats_after_first = cache.stat_calls;
    let reads_after_first = cache.read_dir_calls;
    let mut parsed2 = winc_preview::markdown::parse(&prose);
    enrich_markdown_blocks_with_roots(&mut parsed2.blocks, &ws_main, &extra_roots, &mut cache);
    assert_eq!(
        cache.stat_calls, stats_after_first,
        "重复探测相同文本不应新增任何 metadata 系统调用"
    );
    assert_eq!(
        cache.read_dir_calls, reads_after_first,
        "重复探测相同工作区不应新增任何 read_dir 系统调用"
    );

    // 4. 端到端渲染帧：连续重绘、暗色主题切换与列宽缩放均复用缓存/AST，严格 0 新增文件系统调用
    let (mut app, ws_gui) = build_v21_app("agent-v21-perf-gui", false);
    app.agent.workspaces.push(ws_e1.clone());
    app.agent.workspaces.push(ws_e2.clone());
    app.agent.workspaces.push(ws_e3.clone());
    app.agent.transcript.push_user("压测渲染热路径".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant(&prose);
    app.agent
        .transcript
        .finish_turn("DeepSeek-V4.1-Flash", "end_turn", None);
    paint(&mut app);

    let entry_id = app
        .agent
        .transcript
        .entries
        .iter()
        .rev()
        .find(|e| matches!(e.kind, winc_agent::transcript::EntryKind::Assistant { .. }))
        .expect("应存在助手回复条目")
        .id;
    let width_bits_before = app
        .agent
        .markdown_cache
        .entries
        .get(&entry_id)
        .expect("首帧后应写入 Markdown 排版缓存")
        .width_bits;
    let gui_stats_0 = app.agent.markdown_cache.path_probe.stat_calls;
    let gui_reads_0 = app.agent.markdown_cache.path_probe.read_dir_calls;

    // 连续重绘 8 帧（模拟 60fps 滚动/悬停）：走 is_fresh 零分配快路径
    for _ in 0..8 {
        paint(&mut app);
    }
    assert_eq!(
        app.agent.markdown_cache.path_probe.stat_calls, gui_stats_0,
        "缓存命中连续重绘不得新增任何 metadata 调用"
    );
    assert_eq!(
        app.agent.markdown_cache.path_probe.read_dir_calls, gui_reads_0,
        "缓存命中连续重绘不得新增任何 read_dir 调用"
    );

    // 切换明暗主题并改变停靠宽度触发真实重排：应复用 parsed_blocks，0 新增 stat/read_dir
    app.set_theme(winit::window::Theme::Dark);
    app.agent.hide_welcome_editor = false;
    app.agent.maximized = false;
    app.agent.width = 460.0;
    app.relayout();
    paint(&mut app);

    let width_bits_after = app
        .agent
        .markdown_cache
        .entries
        .get(&entry_id)
        .expect("缩放后排版缓存仍应存在")
        .width_bits;
    assert_ne!(
        width_bits_after, width_bits_before,
        "测试用例应实际触发阅读列宽变化以验证 AST 复用路径"
    );
    assert_eq!(
        app.agent.markdown_cache.path_probe.stat_calls, gui_stats_0,
        "主题切换与窗口缩放复用已增强 AST，不得重新探测磁盘"
    );
    assert_eq!(
        app.agent.markdown_cache.path_probe.read_dir_calls, gui_reads_0,
        "主题切换与窗口缩放复用已增强 AST，不得重新遍历目录"
    );
    assert!(
        app.hits
            .agent
            .file_targets
            .iter()
            .any(|(p, l)| p.ends_with("target_perf.rs") && *l == Some(1)),
        "缩放复用 AST 后可点击本地路径与行号仍须完整保留"
    );

    let _ = std::fs::remove_dir_all(ws_main);
    let _ = std::fs::remove_dir_all(ws_e1);
    let _ = std::fs::remove_dir_all(ws_e2);
    let _ = std::fs::remove_dir_all(ws_e3);
    let _ = std::fs::remove_dir_all(ws_gui);
}
