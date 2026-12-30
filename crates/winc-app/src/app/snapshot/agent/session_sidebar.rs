//! 【Winc Agent】【会话侧栏回归】用相同的会话样本核对两种工作区的来源、搜索和鼠标操作。

use super::*;
use crate::app::agent::context_menu::AgentMenuCommand;
use crate::app::input::context_menu::MenuCommand;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use winc_agent::acp::SessionSummary;
use winit::keyboard::ModifiersState;

/// 【Winc Agent】【准备侧栏】按目录 name 和主题 dark 创建离屏窗口，返回含同名、同编号跨后端会话的应用和临时目录。
fn sample(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("short.rs"), dark);
    open_agent_for_test(&mut app);
    app.panels.sidebar.visible = true;
    app.set_sidebar_view(SidebarView::Agent);
    app.agent.transcript.session_id = Some("active".into());
    app.agent.transcript.title = Some("核对侧栏布局和搜索结果".into());
    app.agent.fallback_model_name = "DeepSeek-V4.1-Flash".into();
    let cwd = app.agent_cwd();
    app.agent.recent_sessions = [
        ("builtin", "shared", "检查工作区切换"),
        ("codex-acp", "shared", "检查工作区切换"),
        ("agy", "a", "优化启动速度"),
        ("claude", "c", "核对日志窗口的滚动和多选操作"),
        ("custom-backend-long-name", "other", "整理发布内容"),
    ]
    .into_iter()
    .map(|(backend, id, title)| SessionSummary {
        session_id: id.into(),
        cwd: if id == "other" {
            "/other-project".into()
        } else {
            cwd.clone()
        },
        title: title.into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
        backend: backend.into(),
        parent_session_id: None,
    })
    .collect();
    (app, dir)
}

/// 【Winc Agent】【命中检查】按目标 hit 读取 app 的有效可见区域，确认中心位置归属并返回坐标。
fn point(app: &App, hit: AgentHit) -> (f32, f32) {
    let r = app
        .hits
        .agent
        .hit_rect(hit)
        .unwrap_or_else(|| panic!("缺少侧栏控件 {hit:?}"));
    let pos = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    assert_eq!(app.hits.agent.hit_at(pos.0, pos.1), Some(hit));
    pos
}

/// 【Winc Agent】【侧栏交互】点击 app 内的目标 hit 并重绘，无返回值。
fn press(app: &mut App, hit: AgentHit) {
    let pos = point(app, hit);
    click(app, pos);
    paint(app);
}

/// 【Winc Agent】【来源徽标】对比标题和时间均相同的两行，返回 app 中指定行 hit 右半部分的像素。
fn right_pixels(app: &App, hit: AgentHit) -> Vec<u32> {
    let rect = app.hits.agent.hit_rect(hit).unwrap();
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let x = ((rect.x + rect.w / 2.0) * SCALE).round() as usize;
    let end = (rect.right() * SCALE).round() as usize;
    let mut pixels = Vec::new();
    for y in (rect.y * SCALE).round() as usize..(rect.bottom() * SCALE).round() as usize {
        let offset = y * image.width as usize;
        pixels.extend_from_slice(&image.pixels[offset + x..offset + end]);
    }
    pixels
}

/// 【Winc Agent】【图标轮廓】从离屏画面 image 截取中心为 (x, y) 的图标，去掉底色、着色和留白后返回像素坐标，不可见时返回 None。
fn icon_shape_in(image: &cpui_render::Snapshot, x: f32, y: f32) -> Option<HashSet<(usize, usize)>> {
    let side = (16.0 * SCALE) as usize;
    let x = ((x - 8.0) * SCALE).round() as usize;
    let y = ((y - 8.0) * SCALE).round() as usize;
    let pixel = |i, j| image.pixels[(y + j) * image.width as usize + x + i];
    let bg = pixel(0, 0);
    // 1. 【Winc Agent】【轮廓取样】以本图标最大色差的一半作为边界，排除抗锯齿和主题差异
    let mut contrast = Vec::new();
    for j in 0..side {
        for i in 0..side {
            let delta = [0, 8, 16].map(|s| ((pixel(i, j) >> s) & 255).abs_diff((bg >> s) & 255));
            contrast.push(*delta.iter().max().unwrap());
        }
    }
    let peak = *contrast.iter().max().unwrap();
    if peak <= 40 {
        return None;
    }
    // 2. 【Winc Agent】【轮廓比较】会话行与筛选项的图标起点可能相差半个逻辑像素
    let points: Vec<_> = contrast
        .iter()
        .enumerate()
        .filter(|(_, value)| **value > peak / 2)
        .map(|(i, _)| (i % side, i / side))
        .collect();
    let left = points.iter().map(|p| p.0).min().unwrap();
    let top = points.iter().map(|p| p.1).min().unwrap();
    Some(
        points
            .into_iter()
            .map(|(x, y)| (x - left, y - top))
            .collect(),
    )
}

/// 【Winc Agent】【图标轮廓】从 app 的离屏画面截取中心为 (x, y) 的图标并返回轮廓，不可见时 panic。
fn icon_shape(app: &App, x: f32, y: f32) -> HashSet<(usize, usize)> {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    icon_shape_in(image, x, y).expect("来源图标不可见")
}

/// 【Winc Agent】【筛选图标】在按钮区域 rect 内横向搜索与目标轮廓 target 最接近的图标，返回最小差异。
fn filter_icon_difference(app: &App, rect: Rect, target: &HashSet<(usize, usize)>) -> f32 {
    let image = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
    let y = rect.y + rect.h / 2.0;
    let mut best = f32::MAX;
    let mut x = rect.x + 9.0;
    while x <= rect.right() - 9.0 {
        if let Some(shape) = icon_shape_in(image, x, y) {
            best = best.min(shape_difference(&shape, target));
        }
        x += 0.5;
    }
    best
}

/// 【Winc Agent】【图形差异】返回轮廓 a 与 b 中不重合的像素占比，允许不同底色下抗锯齿边缘有少量取整差异。
fn shape_difference(a: &HashSet<(usize, usize)>, b: &HashSet<(usize, usize)>) -> f32 {
    let shared = a.intersection(b).count();
    1.0 - shared as f32 / (a.len() + b.len() - shared) as f32
}

/// 【Winc Agent】【产品图标】无参数，核对各预设及自定义后端的图形，确保窄栏筛选图标匹配会话行，无返回值。
#[test]
fn session_sidebar_acp_icons_match_filters_and_distinguish_products() {
    for (theme, dark) in [("light", false), ("dark", true)] {
        let (mut app, dir) = sample(&format!("acp-icons-{theme}"), dark);
        let backends = [
            "antigravity",
            "codex-acp",
            "claude-code-acp",
            "gemini-acp",
            "opencode-acp",
            "custom-backend",
        ];
        let template = app.agent.recent_sessions[0].clone();
        app.agent.recent_sessions = backends
            .map(|backend| SessionSummary {
                backend: backend.into(),
                ..template.clone()
            })
            .into();
        // 1. 【Winc Agent】【图标区分】同编号、同名的会话仅按后端区分，别名应匹配对应预设
        app.set_agent_workspace_mode(true);
        paint(&mut app);
        press(&mut app, AgentHit::SidebarBackendFilter(5));
        app.on_mouse_move(700.0, 200.0);
        shoot_if_asked(&mut app, &format!("session-acp-{theme}"));
        let rows = app.agent_thread_rows();
        assert_eq!(rows.len(), backends.len());
        let expected = winc_agent::acp::BUILTIN_ACP_PRESET_IDS
            .into_iter()
            .chain(["custom-backend"]);
        assert!(rows.iter().map(|row| row.backend.as_str()).eq(expected));
        let mut shapes = Vec::new();
        for (idx, row) in rows.iter().enumerate() {
            let hit = AgentHit::RecentResume(idx);
            let rect = app.hits.agent.hit_rect(hit).unwrap();
            let shape = icon_shape(&app, rect.right() - 15.0, rect.bottom() - 11.5);
            assert!(
                shapes
                    .iter()
                    .all(|other| shape_difference(other, &shape) > 0.2),
                "{} 的图标重复",
                row.backend
            );
            shapes.push(shape);
        }
        // 2. 【Winc Agent】【窄栏图标】只比较图标区域，避免名称与时间影响结果
        app.set_agent_workspace_mode(false);
        app.panels.sidebar.width = winc_theme::MIN_PANEL_WIDTH;
        shoot_if_asked(&mut app, &format!("session-acp-narrow-{theme}"));
        for (idx, row) in rows.iter().enumerate() {
            let rect = app
                .hits
                .agent
                .hit_rect(AgentHit::RecentResume(idx))
                .unwrap();
            let shape = icon_shape(&app, rect.right() - 15.0, rect.bottom() - 11.5);
            assert!(
                shape_difference(&shape, &shapes[idx]) < 0.02,
                "{} 的窄栏图标不匹配",
                row.backend
            );
        }
        for (idx, slot) in [2, 3, 4].into_iter().enumerate() {
            let hit = AgentHit::SidebarBackendFilter(slot);
            let _ = point(&app, hit);
            let rect = app.hits.agent.hit_rect(hit).unwrap();
            let difference = filter_icon_difference(&app, rect, &shapes[idx]);
            assert!(
                difference < 0.02,
                "{} 的筛选图标不匹配：差异 {difference:.3}",
                rows[idx].backend,
            );
        }
        // 3. 【Winc Agent】【悬停来源】收起名称后仍显示完整的筛选目标和自定义后端标识
        for (hit, label) in [
            (AgentHit::SidebarBackendFilter(4), "Claude"),
            (AgentHit::RecentResume(4), "ACP · OpenCode"),
            (AgentHit::RecentResume(5), "ACP · custom-backend"),
        ] {
            let (x, y) = point(&app, hit);
            app.on_mouse_move(x, y);
            app.overlays.tooltip.since = Some(Instant::now() - Duration::from_secs(2));
            paint(&mut app);
            let last = app.overlays.tooltip.last.borrow();
            let (_, tip, _, _) = last.as_ref().expect("窄栏应显示完整来源");
            assert!(tip.contains(label), "{tip}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// 【Winc Agent】【来源显示】无参数，验证同名会话在明暗主题及两种工作区均有独立的来源标识和完整提示，无返回值。
#[test]
fn session_sidebar_distinguishes_equal_titles_across_backends() {
    for (theme, dark) in [("light", false), ("dark", true)] {
        let (mut app, dir) = sample(&format!("session-sidebar-{theme}"), dark);
        app.set_agent_workspace_mode(true);
        for (mode, workspace) in [("agent", true), ("ide", false)] {
            if !workspace {
                app.set_agent_workspace_mode(false);
            }
            app.on_mouse_move(700.0, 200.0);
            shoot_if_asked(&mut app, &format!("session-{mode}-{theme}"));
            let local = AgentHit::RecentResume(1);
            let remote = AgentHit::RecentResume(2);
            assert!(
                right_pixels(&app, local) != right_pixels(&app, remote),
                "{mode} 未区分同名会话来源"
            );
            assert!(app.hits.agent.sidebar_time_refresh.is_some());
            for (hit, source) in [(local, "内置"), (remote, "ACP · Codex")] {
                let pos = point(&app, hit);
                app.on_mouse_move(pos.0, pos.1);
                app.overlays.tooltip.since = Some(Instant::now() - Duration::from_secs(2));
                paint(&mut app);
                let last = app.overlays.tooltip.last.borrow();
                let (_, tip, _, _) = last.as_ref().expect("悬停会话应展示提示");
                assert!(
                    tip.contains(source) && tip.contains("检查工作区切换"),
                    "{tip}"
                );
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// 【Winc Agent】【来源筛选】无参数，验证窄栏、跨模式筛选、其他目录命中和清除条件后的折叠状态，无返回值。
#[test]
fn session_sidebar_filters_are_reachable_without_search_focus() {
    let (mut app, dir) = sample("session-sidebar-filter", false);
    app.panels.sidebar.width = winc_theme::MIN_PANEL_WIDTH;
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    for workspace in [true, false] {
        if !workspace {
            app.set_agent_workspace_mode(false);
            paint(&mut app);
        }
        let rail = app.hits.agent.thread_list_rect;
        for slot in 0..=5 {
            let (x, y) = point(&app, AgentHit::SidebarBackendFilter(slot));
            assert!(x > rail.x && x < rail.right() && y < rail.y);
        }
        press(&mut app, AgentHit::SidebarBackendFilter(1));
        assert_eq!(app.agent_thread_rows().len(), 2);
        assert!(
            app.agent_thread_rows()
                .iter()
                .all(|row| row.backend == "builtin")
        );
        press(&mut app, AgentHit::SidebarBackendFilter(2));
        assert_eq!(app.agent_thread_rows().len(), 1);
        assert_eq!(app.agent_thread_rows()[0].backend, "agy");
        press(&mut app, AgentHit::SidebarBackendFilter(5));
        assert_eq!(app.agent_thread_rows().len(), 4);
        point(&app, AgentHit::RecentResume(3));
        app.agent.sidebar_filter.set_text("other-project");
        paint(&mut app);
        assert_eq!(app.agent_thread_rows()[0].session_id, "other");
        assert_eq!(app.agent_thread_rows().len(), 1);
        press(&mut app, AgentHit::SidebarFilterClear);
        press(&mut app, AgentHit::SidebarBackendFilter(3));
        assert_eq!(app.agent_thread_rows()[0].backend, "codex");
        assert_eq!(app.agent_thread_rows().len(), 1);
        press(&mut app, AgentHit::SidebarBackendFilter(0));
        assert_eq!(app.agent_thread_rows().len(), 6);
        assert!(app.hits.agent.hit_rect(AgentHit::RecentResume(5)).is_none());
        if !workspace {
            assert!(
                right_pixels(&app, AgentHit::RecentResume(2))
                    != right_pixels(&app, AgentHit::RecentResume(3))
            );
            shoot_if_asked(&mut app, "session-ide-narrow");
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【历史操作】无参数，检查来源筛选、右键和多选在切换模式后仍按后端与会话编号定位，无返回值。
#[test]
fn session_sidebar_preserves_filters_and_selection_across_modes() {
    let (mut app, dir) = sample("session-sidebar-actions", true);
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    // 1. 【Winc Agent】【历史操作】两条同编号的会话可单独选择，来源筛选后排除不可见项
    app.pointer.modifiers = ModifiersState::SHIFT;
    press(&mut app, AgentHit::RecentResume(1));
    app.pointer.modifiers = ModifiersState::empty();
    press(&mut app, AgentHit::RecentResume(2));
    assert_eq!(app.sidebar_selected_session_count(), 2);
    press(&mut app, AgentHit::SidebarBackendFilter(5));
    assert_eq!(app.sidebar_selected_session_count(), 1);
    assert!(app.agent.sidebar_selected_sessions.contains("codex|shared"));
    point(&app, AgentHit::SidebarDeleteSelected);
    shoot_if_asked(&mut app, "session-agent-selected");
    // 2. 【Winc Agent】【历史操作】搜索和来源可叠加，切回 IDE 后仍然指向同一条项目历史
    app.agent.sidebar_filter.set_text("SHARED");
    app.set_agent_workspace_mode(false);
    paint(&mut app);
    let rows = app.agent_thread_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].backend, "codex");
    assert!(app.sidebar_row_is_selected(&rows[0]));
    press(&mut app, AgentHit::SidebarClearSelection);
    assert_eq!(app.sidebar_selected_session_count(), 0);
    let pos = point(&app, AgentHit::RecentResume(0));
    right_click(&mut app, pos);
    let commands = menu_commands(&app);
    for action in [
        AgentMenuCommand::OpenThread,
        AgentMenuCommand::SelectSession,
        AgentMenuCommand::DeleteSession,
    ] {
        assert!(commands.contains(&(MenuCommand::Agent(action), true)));
    }
    app.run_menu_command(MenuCommand::Agent(AgentMenuCommand::CopySessionId));
    assert_eq!(app.clipboard.copied.as_deref(), Some("shared"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【并行标签】无参数，验证两个模式下按来源过滤后的关闭按钮只关闭对应后台标签，无返回值。
#[test]
fn session_sidebar_filtered_close_targets_only_the_visible_tab() {
    let (mut app, dir) = sample("session-sidebar-close", false);
    for workspace in [true, false] {
        app.set_agent_workspace_mode(workspace);
        let mut transcript = winc_agent::Transcript::new();
        transcript.session_id = Some("shared".into());
        transcript.title = Some("修复切换工作区时的布局问题".into());
        let mut tab = crate::app::agent::sessions::ThreadSlot::for_test("codex", transcript, true);
        tab.fallback_model_name = "gpt-5.4".into();
        tab.changed_files.push(ToolDiff {
            path: "src/router.rs".into(),
            old_text: "old".into(),
            new_text: "new".into(),
        });
        let key = app.alloc_agent_tab_key();
        app.agent.parallel_sessions.insert(key.clone(), tab);
        paint(&mut app);
        press(&mut app, AgentHit::SidebarBackendFilter(3));
        assert_eq!(app.agent_thread_rows().len(), 1);
        let pos = point(&app, AgentHit::ThreadSelect(0));
        app.on_mouse_move(pos.0, pos.1);
        paint(&mut app);
        if workspace {
            shoot_if_asked(&mut app, "session-agent-running");
        }
        press(&mut app, AgentHit::ThreadClose(0));
        assert!(!app.agent.parallel_sessions.contains_key(&key));
        assert_eq!(app.agent.transcript.session_id.as_deref(), Some("active"));
        assert_eq!(app.agent_thread_rows()[0].session_id, "shared");
        point(&app, AgentHit::RecentResume(0));
        assert!(app.hits.agent.hit_rect(AgentHit::ThreadClose(0)).is_none());
        press(&mut app, AgentHit::SidebarBackendFilter(0));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【筛选和折叠】无参数，筛选期间可以收起分组，清除条件后恢复原来的各组状态，无返回值。
#[test]
fn session_sidebar_filtered_folds_are_independent() {
    let (mut app, dir) = sample("session-sidebar-groups", false);
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    // 1. 【Winc Agent】【普通视图】收起当前项目并展开其他对话
    press(&mut app, AgentHit::SidebarProjectToggle);
    press(&mut app, AgentHit::SidebarChatsToggle);
    assert!(app.hits.agent.hit_rect(AgentHit::ThreadSelect(0)).is_none());
    point(&app, AgentHit::RecentResume(5));
    // 2. 【Winc Agent】【筛选视图】首次展示所有结果，两个分组分别响应折叠
    press(&mut app, AgentHit::SidebarBackendFilter(5));
    point(&app, AgentHit::RecentResume(0));
    press(&mut app, AgentHit::SidebarProjectToggle);
    assert!(app.hits.agent.hit_rect(AgentHit::RecentResume(0)).is_none());
    point(&app, AgentHit::RecentResume(3));
    press(&mut app, AgentHit::SidebarChatsToggle);
    assert!(app.hits.agent.hit_rect(AgentHit::RecentResume(3)).is_none());
    // 3. 【Winc Agent】【切回列表】模式切换保留筛选折叠，条件变化展开新结果
    app.set_agent_workspace_mode(false);
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::RecentResume(3)).is_none());
    press(&mut app, AgentHit::SidebarBackendFilter(4));
    point(&app, AgentHit::RecentResume(0));
    press(&mut app, AgentHit::SidebarBackendFilter(0));
    assert!(app.hits.agent.hit_rect(AgentHit::ThreadSelect(0)).is_none());
    point(&app, AgentHit::RecentResume(5));
    press(&mut app, AgentHit::SidebarProjectToggle);
    point(&app, AgentHit::ThreadSelect(0));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【窄屏导航】无参数，检查小窗口中展开侧栏、按来源筛选、滚动和恢复全部会话，无返回值。
#[test]
fn session_sidebar_narrow_window_scroll_and_search() {
    let (mut app, dir) = sample("session-sidebar-small", false);
    let template = app.agent.recent_sessions[1].clone();
    for index in 0..18 {
        app.agent.recent_sessions.push(SessionSummary {
            session_id: format!("test-{index}"),
            title: format!("核对第 {index} 次构建"),
            ..template.clone()
        });
    }
    app.frame.renderer = Some(offscreen(&app, (450.0, 560.0), SCALE));
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    app.toggle_sidebar();
    paint(&mut app);
    press(&mut app, AgentHit::SidebarBackendFilter(3));
    let area = app.hits.agent.thread_list_rect;
    assert!(app.agent.thread_list_max_scroll > 0.0);
    assert!(app.agent_wheel((area.x + 40.0, area.y + 40.0), 0.0, -3000.0, false));
    paint(&mut app);
    point(&app, AgentHit::RecentResume(18));
    assert!(app.hits.agent.hit_rect(AgentHit::RecentResume(0)).is_none());
    app.agent.thread_list_scroll_target = Some(50.0);
    press(&mut app, AgentHit::SidebarFilterInput);
    app.agent.sidebar_filter.set_text("第 17 次");
    app.on_agent_field_edited(crate::app::AgentFocus::SidebarFilter);
    paint(&mut app);
    assert!(app.agent.thread_list_scroll_target.is_none());
    assert_eq!(app.agent_thread_rows().len(), 1);
    assert_eq!(app.agent_thread_rows()[0].session_id, "test-17");
    point(&app, AgentHit::RecentResume(0));
    shoot_if_asked(&mut app, "session-agent-small");
    press(&mut app, AgentHit::SidebarFilterClear);
    press(&mut app, AgentHit::SidebarBackendFilter(0));
    point(&app, AgentHit::SidebarShowMore);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【来源布局】按实际换行核对 app 中每行的列宽、边界与命中位置，返回列数和筛选区底边。
fn check_filter_grid(app: &App) -> (usize, f32) {
    let field = app
        .hits
        .agent
        .hit_rect(AgentHit::SidebarFilterInput)
        .unwrap();
    let list = app.hits.agent.thread_list_rect;
    let slots = [0, 1, 5, 2, 3, 4].map(|slot| {
        let hit = AgentHit::SidebarBackendFilter(slot);
        point(app, hit);
        app.hits.agent.hit_rect(hit).unwrap()
    });
    let columns = slots.iter().take_while(|r| r.y == slots[0].y).count();
    assert!(columns > 0, "筛选区应至少有一列");
    for (i, r) in slots.iter().enumerate() {
        assert!(r.y >= field.bottom() && r.bottom() <= list.y);
        assert!(r.x >= field.x && r.right() <= field.right());
        assert!((r.w - slots[0].w).abs() <= 1.0 && r.h >= 22.0);
        assert_eq!(r.x, slots[i % columns].x);
        assert_eq!(r.y, slots[i / columns * columns].y);
        if i % columns != 0 {
            assert!(r.x >= slots[i - 1].right());
        }
        if i >= columns {
            assert!(r.y >= slots[i - columns].bottom());
        }
    }
    assert!(slots[0].x - field.x <= 3.0 && field.right() - slots[5].right() <= 3.0);
    (columns, slots[5].bottom())
}

/// 【Winc Agent】【导航布局】无参数，核对来源分段换行、空 Bot 分区与搜索框的热区，无返回值。
#[test]
fn session_sidebar_grid_tracks_width_and_search_focus() {
    use crate::app::agent::workspace_mode::WorkspaceAction;
    let (mut app, dir) = sample("session-sidebar-grid", false);
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    let (_, bottom) = check_filter_grid(&app);
    let list = app.hits.agent.thread_list_rect;
    assert!(list.y - bottom < 16.0);
    let toggle = AgentHit::Workspace(WorkspaceAction::ToggleBots);
    assert!(app.hits.agent.hit_rect(toggle).is_none());
    point(&app, AgentHit::Workspace(WorkspaceAction::ManageBots));
    // 1. 聚焦和输入关键词都不移动列表，清空按钮只在有输入时出现
    press(&mut app, AgentHit::SidebarFilterInput);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::SidebarFilterClear)
            .is_none()
    );
    app.agent.sidebar_filter.set_text("工作区");
    app.on_agent_field_edited(crate::app::AgentFocus::SidebarFilter);
    shoot_if_asked(&mut app, "session-agent-search");
    assert_eq!(check_filter_grid(&app).1, bottom);
    assert_eq!(app.hits.agent.thread_list_rect.y, list.y);
    assert_eq!(app.agent_thread_rows().len(), 2);
    point(&app, AgentHit::RecentResume(1));
    press(&mut app, AgentHit::SidebarFilterClear);
    assert_eq!(app.agent_thread_rows().len(), 6);
    // 2. 编辑器侧栏展开时单行排列，缩窄后保持每列对齐
    app.set_agent_workspace_mode(false);
    app.panels.sidebar.width = 360.0;
    paint(&mut app);
    let (wide_columns, _) = check_filter_grid(&app);
    app.panels.sidebar.width = winc_theme::MIN_PANEL_WIDTH;
    paint(&mut app);
    let (narrow_columns, _) = check_filter_grid(&app);
    assert!(wide_columns > narrow_columns, "拉宽侧栏后应增加筛选列数");
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【项目筛选】无参数，核对筛选跳过空项目后保留原项目编号、折叠和新建入口，无返回值。
#[test]
fn session_sidebar_filtered_projects_keep_original_actions() {
    let (mut app, dir) = sample("session-sidebar-groups-search", true);
    let other = dir.join("second-project");
    app.agent.workspaces.push(other.clone());
    app.agent.recent_sessions.last_mut().unwrap().cwd = other.to_string_lossy().into_owned();
    app.set_agent_workspace_mode(true);
    paint(&mut app);
    let second = AgentHit::SidebarWorkspaceToggle(1);
    let first = AgentHit::SidebarProjectToggle;
    point(&app, first);
    point(&app, second);
    shoot_if_asked(&mut app, "session-agent-projects");
    // 1. 只匹配第二个项目，项目计数和新建按钮共用一列，折叠箭头仍可点击
    app.agent.sidebar_filter.set_text("发布");
    app.on_agent_field_edited(crate::app::AgentFocus::SidebarFilter);
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(first).is_none());
    let pos = point(&app, second);
    app.on_mouse_move(pos.0, pos.1);
    shoot_if_asked(&mut app, "session-agent-project-hover");
    point(&app, AgentHit::SidebarWorkspaceNewThread(1));
    app.overlays.tooltip.since = Some(Instant::now() - Duration::from_secs(2));
    paint(&mut app);
    {
        let last = app.overlays.tooltip.last.borrow();
        let (_, tip, _, _) = last.as_ref().expect("项目提示应保留完整目录");
        assert_eq!(tip, &other.display().to_string());
    }
    let folder = app.hits.agent.hit_rect(second).unwrap();
    assert_eq!(
        app.hits.agent.hit_at(folder.right() - 8.0, pos.1),
        Some(second)
    );
    point(&app, AgentHit::RecentResume(0));
    press(&mut app, second);
    assert!(app.hits.agent.hit_rect(AgentHit::RecentResume(0)).is_none());
    // 2. 没有匹配时清空滚动范围，清除查询后两组均恢复
    app.agent.sidebar_filter.set_text("没有这条会话");
    app.on_agent_field_edited(crate::app::AgentFocus::SidebarFilter);
    shoot_if_asked(&mut app, "session-agent-empty");
    assert_eq!(app.agent.thread_list_max_scroll, 0.0);
    assert!(app.hits.agent.hit_rect(second).is_none());
    press(&mut app, AgentHit::SidebarFilterClear);
    point(&app, first);
    point(&app, second);
    point(&app, AgentHit::RecentResume(5));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【标题检索】无参数，核对窄栏内标题末尾的命中片段和悬停原文，无返回值。
#[test]
fn session_sidebar_shows_search_match_beyond_title_cutoff() {
    let (mut app, dir) = sample("session-sidebar-tail", false);
    app.panels.sidebar.width = winc_theme::MIN_PANEL_WIDTH;
    let title = "核对多工作区下的对话渲染和滚动位置，更新 LayoutCache";
    app.agent.recent_sessions[0].title = title.into();
    app.agent.recent_sessions[0].session_id = "session-tail".into();
    let hit = AgentHit::RecentResume(0);
    // 1. 按编号搜索时标题仍从开头显示，按末尾文字搜索时可见片段需要变化
    app.agent.sidebar_filter.set_text("session-tail");
    app.on_agent_field_edited(crate::app::AgentFocus::SidebarFilter);
    paint(&mut app);
    let prefix = right_pixels(&app, hit);
    app.agent.sidebar_filter.set_text("cache");
    app.on_agent_field_edited(crate::app::AgentFocus::SidebarFilter);
    shoot_if_asked(&mut app, "session-ide-tail");
    assert_eq!(app.agent_thread_rows()[0].session_id, "session-tail");
    assert!(
        prefix != right_pixels(&app, hit),
        "搜索命中仍隐藏在省略号后"
    );
    // 2. 悬停显示完整原文，保留原始大小写和来源
    let pos = point(&app, hit);
    app.on_mouse_move(pos.0, pos.1);
    paint(&mut app);
    let (_, tip) = app.hits.agent.thread_tip.as_ref().unwrap();
    assert!(tip.contains(title) && tip.contains("内置"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// 【Winc Agent】【窄栏多选】无参数，检查大字号下的筛选换行、等待输入状态和批量操作位置，无返回值。
#[test]
fn session_sidebar_large_font_keeps_selection_actions_visible() {
    let (mut app, dir) = sample("session-sidebar-large", true);
    app.panels.sidebar.width = winc_theme::MIN_PANEL_WIDTH;
    app.fonts = winc_theme::ViewFonts::new(app.fonts.code, 17.0, app.fonts.terminal);
    app.frame.renderer = Some(offscreen(&app, (1040.0, 510.0), SCALE));
    // 1. 待审批的前台标签应保留状态与关闭入口
    app.agent.permission = Some(PermissionModalState::new(PermissionRequest {
        rpc_id: json!(1),
        session_id: "active".into(),
        tool_call_id: "tc-1".into(),
        title: "读取项目配置".into(),
        kind: "read".into(),
        raw_input: None,
        options: vec![PermissionOption {
            option_id: "allow".into(),
            name: "允许本次".into(),
            kind: "allow_once".into(),
        }],
        audit_escalation: None,
    }));
    shoot_if_asked(&mut app, "session-ide-waiting");
    let (_, bottom) = check_filter_grid(&app);
    point(&app, AgentHit::ThreadClose(0));
    assert!(
        right_pixels(&app, AgentHit::RecentResume(1))
            != right_pixels(&app, AgentHit::RecentResume(2)),
        "大字号下同名会话应保留可区分的来源"
    );
    app.agent.permission = None;
    // 2. 只校验删除按钮热区，点击取消退出多选
    app.pointer.modifiers = ModifiersState::SHIFT;
    press(&mut app, AgentHit::RecentResume(1));
    app.pointer.modifiers = ModifiersState::empty();
    assert_eq!(app.sidebar_selected_session_count(), 1);
    let delete = AgentHit::SidebarDeleteSelected;
    let cancel = AgentHit::SidebarClearSelection;
    point(&app, delete);
    point(&app, cancel);
    let first = app.hits.agent.hit_rect(delete).unwrap();
    let second = app.hits.agent.hit_rect(cancel).unwrap();
    let list = app.hits.agent.thread_list_rect;
    assert!(first.y >= bottom && first.bottom() <= list.y);
    assert!(first.x > list.x && first.right() <= second.x && second.right() <= list.right());
    assert!(first.w >= winc_theme::BUTTON_SMALL);
    assert_eq!(first.h, winc_theme::BUTTON_SMALL);
    assert!(app.agent.thread_list_max_scroll > 0.0);
    shoot_if_asked(&mut app, "session-ide-selected");
    press(&mut app, cancel);
    assert_eq!(app.sidebar_selected_session_count(), 0);
    assert!(app.hits.agent.hit_rect(delete).is_none());
    std::fs::remove_dir_all(dir).unwrap();
}
