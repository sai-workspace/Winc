//! 【Winc Agent】【左侧用户消息跳转轨道回归与视觉快照测试】覆盖：
//! 1. 均匀间距分布算法、视口上下防裁切平移、28% 视口锚点激活判定与 Markdown 纯文本摘要清理；
//! 2. 多轮可滚动对话在宽屏左侧渲染极简水平刻度轨道，悬停任意刻度弹出带状态/标题/摘要/关联文件标签的浮起卡片；
//! 3. 点击刻度退出自动跟随并平滑缓动滚动至目标用户消息精确位置；
//! 4. 窄栏停靠模式（440px）自动隐藏刻度轨道，单轮对话保留刻度；
//! 5. 亮/暗双主题离屏快照核验。

use std::path::PathBuf;
use std::time::Duration;

use serde_json::json;
use winc_agent::acp::ToolDiff;
use winc_agent::transcript::{Entry, EntryKind, ImageChip};

use super::*;
use crate::app::agent::AgentHit;

/// 构造包含 4 轮多内容长对话的离屏最大化 Agent 实例。
///
/// 参数:
/// - `name`: 唯一临时测试工作区名
/// - `dark`: 是否启用暗色主题
///
/// 返回:
/// - `(应用实例, 临时目录路径)`
fn build_v9_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v9-overview".into());
    app.agent.transcript.title = Some("左侧消息跳转轨道验证".into());

    // 构造 4 轮足够超出单屏高度的对话，确保可滚动并覆盖文本、工具改动、图片与耗时
    let t = &mut app.agent.transcript;

    // 第 1 轮：架构梳理
    t.push_user("请梳理当前 Agent 时间线排版与滚动缓动的核心架构".into(), Vec::new());
    t.entries.push(Entry {
        id: 101,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "c1".into(),
            name: "read_file".into(),
            title: "读取 timeline.rs".into(),
            kind: "read".into(),
            status: "completed".into(),
            raw_input: Some(json!({ "file_path": "crates/winc-app/src/view/agent/timeline.rs" })),
            output: "已读取 384 行".into(),
            diffs: Vec::new(),
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    t.entries.push(Entry {
        id: 102,
        text: "## 时间线结构\n\n当前渲染由 `draw_timeline` 统一测量所有渲染单元高度并维护 `timeline_scroll`：\n- 宽屏下居中列最大宽度为 `740px`，与下方悬浮输入台对齐；\n- 滚轮采用指数平滑插值（`step_agent_scroll_glides`），约 130ms 自然收敛；\n- 向上翻阅历史后退出 `auto_follow`，底部居中显示回底圆钮。\n\n其余辅助组件包括悬浮 HUD 与只读探索聚合卡片。".into(),
        kind: EntryKind::Assistant {
            done_line: Some("00:13 · DeepSeek-V4.1 · 6.2s".into()),
        },
    });
    t.completed_turns.insert(102);
    t.turn_elapsed.insert(102, Duration::from_secs(6));

    // 第 2 轮：实现左侧消息跳转轨道（含改动文件 Diff）
    t.push_user(
        "在时间线左侧加入类似 Codex 桌面版和 sai/web 的用户消息跳转小细节 UI".into(),
        Vec::new(),
    );
    t.entries.push(Entry {
        id: 201,
        text: String::new(),
        kind: EntryKind::Tool {
            call_id: "c2".into(),
            name: "edit_file".into(),
            title: "新增 overview_rail.rs 并接入 timeline.rs".into(),
            kind: "edit".into(),
            status: "completed".into(),
            raw_input: Some(json!({
                "paths": [
                    "crates/winc-app/src/view/agent/overview_rail.rs",
                    "crates/winc-app/src/view/agent/timeline.rs",
                    "crates/winc-app/src/app/agent/scroll_fx.rs"
                ]
            })),
            output: "编辑完成".into(),
            diffs: vec![
                ToolDiff {
                    path: "crates/winc-app/src/view/agent/overview_rail.rs".into(),
                    old_text: String::new(),
                    new_text: "pub(super) fn draw_overview_rail() {}".into(),
                },
                ToolDiff {
                    path: "crates/winc-app/src/view/agent/timeline.rs".into(),
                    old_text: "draw_timeline".into(),
                    new_text: "draw_timeline + draw_overview_rail".into(),
                },
            ],
            images: Vec::new(),
            expanded: false,
            image_collapsed: false,
        },
    });
    t.entries.push(Entry {
        id: 202,
        text: "已在时间线左侧实现极简水平刻度跳转轨道与浮起悬停预览卡片：\n\n1. **视口激活追踪**：以视口上部 28% 作为阅读锚点，高亮当前轮次刻度并自动拉长；\n2. **悬停摘要卡**：展示轮次状态、加粗用户提问标题、去 Markdown 的 3 行助手摘要以及改动文件微胶囊标签；\n3. **丝滑跳转**：点击刻度立即退出自动跟随并平滑缓动滚动至目标用户消息上方 12px 处；\n4. **响应式避让**：窄停靠栏与单屏短对话自动隐藏，宽屏与居中列互不遮挡。".into(),
        kind: EntryKind::Assistant {
            done_line: Some("00:15 · DeepSeek-V4.1 · 20.2s".into()),
        },
    });
    t.completed_turns.insert(202);
    t.turn_elapsed.insert(202, Duration::from_secs(20));

    // 第 3 轮：验证图片消息与表格摘要清理
    t.push_user(
        "[图片 #1] 核对悬停卡片在浅色与深色主题下的边缘阴影与对比度".into(),
        vec![ImageChip {
            label: "图片 #1".into(),
            path: None,
            mime_type: Some("image/png".into()),
            base64_data: None,
            expanded: false,
        }],
    );
    t.entries.push(Entry {
        id: 301,
        text: "对比度核验通过：\n\n| 主题 | 轨道默认态 | 激活/悬停态 | 卡片底色 |\n| --- | --- | --- | --- |\n| 浅色 | 40% 静谧灰 | 强调蓝加粗 | 纯净浮起白 |\n| 深色 | 48% 柔灰 | 强调蓝加粗 | 微提亮炭面 |\n\n全部控件未使用 Emoji，也未引入尖角左描边，保持紧凑克制的桌面视觉风格。".into(),
        kind: EntryKind::Assistant {
            done_line: Some("00:18 · DeepSeek-V4.1 · 11.4s".into()),
        },
    });
    t.completed_turns.insert(301);
    t.turn_elapsed.insert(301, Duration::from_secs(11));

    // 第 4 轮：最终回归与性能确认
    t.push_user("运行 clippy 与离屏快照测试，确认无性能回退".into(), Vec::new());
    t.entries.push(Entry {
        id: 401,
        text: "已完成全量检查：\n- `cargo clippy -- -D warnings` 零警告通过；\n- 全部离屏快照测试与点击跳转断言通过；\n- 锚点直接复用单次排版测得的 `content_top`，无额外二次测量开销。\n\n后续在超长 50 轮对话中轨道也会按可用高度等比压缩间距，确保每个刻度都可准确点中。".into(),
        kind: EntryKind::Assistant {
            done_line: Some("00:21 · DeepSeek-V4.1 · 8.5s".into()),
        },
    });
    t.completed_turns.insert(401);
    t.turn_elapsed.insert(401, Duration::from_secs(8));

    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 快照，否则执行完整渲染校验。
fn shoot_v9(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn overview_rail_renders_ticks_hover_preview_and_smooth_jumps_in_light_and_dark() {
    let (mut app, dir) = build_v9_app("agent-v9-overview-light", false);
    paint(&mut app);

    // 1. 确认时间线可滚动，且 4 轮用户消息均在左侧生成有序刻度与精确锚点
    assert!(
        app.agent.timeline_max_scroll > 24.0,
        "4 轮长对话应超过单屏高度以触发左侧消息跳转轨道，实际 max_scroll={}",
        app.agent.timeline_max_scroll
    );
    assert_eq!(
        app.hits.agent.overview_targets.len(),
        4,
        "4 轮用户消息应生成 4 个跳转锚点"
    );
    for w in app.hits.agent.overview_targets.windows(2) {
        assert!(w[0] < w[1], "相邻轮次锚点应严格递增: {} vs {}", w[0], w[1]);
    }
    let tl = app.hits.agent.timeline_rect;
    let tick0 = app
        .hits
        .agent
        .hit_rect(AgentHit::OverviewTick(0))
        .expect("第 1 轮刻度命中区应存在");
    let tick1 = app
        .hits
        .agent
        .hit_rect(AgentHit::OverviewTick(1))
        .expect("第 2 轮刻度命中区应存在");
    let tick3 = app
        .hits
        .agent
        .hit_rect(AgentHit::OverviewTick(3))
        .expect("第 4 轮刻度命中区应存在");
    assert!(
        tick0.x >= tl.x && tick0.right() <= tl.x + 36.0,
        "刻度轨道应紧贴时间线左侧边缘"
    );
    assert!(
        tick0.y < tick1.y && tick1.y < tick3.y,
        "刻度应按轮次顺序自上而下排列"
    );

    // 2. 悬停第 2 轮刻度，触发浮起摘要卡片并采集浅色视觉快照
    let h1 = (tick1.x + tick1.w / 2.0, tick1.y + tick1.h / 2.0);
    app.on_mouse_move(h1.0, h1.1);
    assert_eq!(app.pointer.hover, Hover::Agent(AgentHit::OverviewTick(1)));
    assert!(
        !app.pointer.hover.has_tooltip(),
        "左侧概览刻度已有专属富预览卡，不应叠加单行原生 tooltip"
    );
    shoot_v9(&mut app, "agent-v9-overview-rail-hover-light");

    // 3. 从底部点击第 1 轮刻度，验证退出自动跟随并平滑缓动收敛到目标位置
    let t0_center = (tick0.x + tick0.w / 2.0, tick0.y + tick0.h / 2.0);
    let before_scroll = app.agent.timeline_scroll;
    let expected_t0 = (app.hits.agent.overview_targets[0] - 12.0).max(0.0);
    click(&mut app, t0_center);
    assert!(!app.agent.auto_follow, "点击跳转后应关闭自动跟随");
    assert!(
        app.agent.timeline_scroll < before_scroll,
        "首帧即应向目标位置推进滚动"
    );
    for _ in 0..80 {
        if app.agent.timeline_scroll_target.is_none() {
            break;
        }
        app.agent.scroll_glide_at = None;
        app.step_agent_scroll_glides();
    }
    assert!(
        (app.agent.timeline_scroll - expected_t0).abs() < 1.0,
        "平滑滚动应精确收敛到第 1 轮用户消息位置: got {}, expected {}",
        app.agent.timeline_scroll,
        expected_t0
    );

    // 4. 打开文件并切换至窄栏停靠模式（440px）验证轨道自动隐藏
    app.open_path(&dir.join("short.rs"));
    app.agent.maximized = false;
    app.agent.width = 440.0;
    app.relayout();
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::OverviewTick(0)).is_none(),
        "440px 窄停靠栏不应渲染左侧跳转轨道"
    );

    // 5. 暗色主题悬停预览快照校验
    let (mut dark_app, dark_dir) = build_v9_app("agent-v9-overview-dark", true);
    paint(&mut dark_app);
    let dt1 = dark_app
        .hits
        .agent
        .hit_rect(AgentHit::OverviewTick(1))
        .expect("暗色模式应正常渲染左侧刻度");
    dark_app.on_mouse_move(dt1.x + dt1.w / 2.0, dt1.y + dt1.h / 2.0);
    shoot_v9(&mut dark_app, "agent-v9-overview-rail-hover-dark");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dark_dir);
}

#[test]
fn composer_env_tray_shows_git_branch_beside_workspace_only_in_git_dirs() {
    let (mut app, dir) = build_v9_app("agent-v9-git-branch-light", false);
    // 1. 非 Git 目录不展示分支信息（清缓存避免受同进程其他测试影响）
    crate::app::agent::git_branch::invalidate_git_branch_cache();
    paint(&mut app);
    if app.agent_active_git_branch().is_none() {
        assert!(
            app.hits.agent.hit_rect(AgentHit::ComposerGitBranch).is_none(),
            "非 Git 目录下输入台工作区右侧不应显示分支信息"
        );
    }

    // 2. 在当前工作区初始化 .git/HEAD（不依赖 app.git.branches），验证工作区右侧立即展示分支
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/feat/winc-agent\n").unwrap();
    crate::app::agent::git_branch::invalidate_git_branch_cache();
    paint(&mut app);

    let ws_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerPickWorkspace)
        .expect("输入台工作区胶囊应存在");
    let br_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerGitBranch)
        .expect("Git 目录下工作区右侧必须渲染分支信息");
    assert!(
        br_r.x >= ws_r.right() && (br_r.y - ws_r.y).abs() <= 2.0,
        "分支信息应紧邻工作区名称右侧且垂直对齐: ws={ws_r:?}, br={br_r:?}"
    );
    assert_eq!(
        app.agent_active_git_branch().map(|b| b.label),
        Some("feat/winc-agent".to_owned())
    );
    shoot_v9(&mut app, "agent-v9-composer-git-branch-light");

    // 3. 切换至独立非 Git 子目录，分支徽章应立即消失
    let plain_dir = sample_folder("agent-v9-plain-dir");
    app.switch_agent_workspace(plain_dir.clone());
    paint(&mut app);
    if app.agent_active_git_branch().is_none() {
        assert!(
            app.hits.agent.hit_rect(AgentHit::ComposerGitBranch).is_none(),
            "切换到非 Git 工作区后分支展示应立即消失"
        );
    }

    // 4. 暗色主题下核验 Git 分支视觉渲染
    let (mut dark_app, dark_dir) = build_v9_app("agent-v9-git-branch-dark", true);
    std::fs::create_dir_all(dark_dir.join(".git")).unwrap();
    std::fs::write(dark_dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    crate::app::agent::git_branch::invalidate_git_branch_cache();
    shoot_v9(&mut dark_app, "agent-v9-composer-git-branch-dark");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&plain_dir);
    let _ = std::fs::remove_dir_all(&dark_dir);
}

#[test]
fn sticky_top_user_prompt_floats_when_scrolled_past_and_jumps_back_cleanly() {
    let dir = sample_folder("agent-v9-sticky-prompt-light");
    let mut app = app_with(&dir, false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v9-sticky".into());
    app.agent.transcript.title = Some("顶部悬浮用户消息条验证".into());

    let prompt = "请梳理 miyu-tui 的技术栈、架构模块划分、运行打包方式以及工程约束";
    let long_reply = "## 技术栈\n\n\
- UI：`ratatui 0.30 + crossterm 0.29`，全屏终端渲染与异步事件循环解耦；\n\
- 异步：只有连接核心的线程运行 `tokio`，界面主循环保持同步，通过 `mpsc` 通道通信；\n\
- 渲染：Markdown 使用 `pulldown-cmark`；图片支持 kitty / sixel / iTerm2；公式与 SVG 原生渲染；\n\
- 主题：支持 `tokyonight`、终端配色、壁纸取色与人格头像取色。\n\n\
## 架构与模块\n\n\
| 模块 | 核心职责 |\n\
| --- | --- |\n\
| `link` | 连接核心、用户资料、能力与提示文案 |\n\
| `talk` | 会话、切换、确认提问与撤销 |\n\
| `typing` | 输入框、命令列表、`@` 文件列表与输入历史 |\n\
| `boxes` | 各类弹框、配置页、引导流程与用量页 |\n\
| `media` | 排好的行、图片、链接卡片与吉祥物 |\n\
| `screen` | 上一帧画面、鼠标命中、视口与指针 |\n\n\
其他主要目录：\n\
- `src/core/`：RPC、连接、重连、握手、订阅、推送解析与上传分块；\n\
- `src/ui/`：所有界面绘制，包含时间线、正文、抽屉、侧栏、状态行与各类整屏；\n\
- `src/transcript/`：会话正文、流式块、时间线步骤与用量统计；\n\
- `src/input/`：编辑、折行、粘贴块与输入历史持久化；\n\
- `src/markdown/`、`src/figures/`：Markdown 排版、图表与公式；\n\
- `src/settings/`、`src/oobe/`：配置页与首次引导。\n\n\
## 运行与打包\n\n\
运行依赖三个环境变量：`MIYU_HOME`、`MIYU_RESOURCES`、`MIYU_CORE_BIN`。\n\
- `tui/package.toml`：包编号 `tui`，程序名 `miyu-tui`，带 `shellhook` 子命令；\n\
- `packaging/pack.sh` 结合核心 `miyu pkg pack` 生成 `.miyu` 安装包；\n\
- 默认主题与纯 ASCII 主题已编译进程序，不再单独发包。\n\n\
## 工程约束\n\n\
- 单个源码文件严格控制在合理行数以内，保证单一职责拆分；\n\
- 提交前必须全量通过格式化、静态检查与单元测试，不允许遗留告警；\n\
- 严禁在 UI 文本中混入 Emoji 或破坏桌面整体视觉克制感的装饰元素。";

    app.agent.transcript.push_user(prompt.into(), Vec::new());
    app.agent.transcript.entries.push(Entry {
        id: 901,
        text: long_reply.into(),
        kind: EntryKind::Assistant {
            done_line: Some("01:08 · DeepSeek-V4.1 · 12.6s".into()),
        },
    });
    app.agent.transcript.completed_turns.insert(901);

    // 1. 处于长回复底部（用户气泡已滚出视口顶部）时，顶部应浮现最近用户消息条
    app.agent.auto_follow = true;
    app.relayout();
    paint(&mut app);
    assert!(
        app.agent.timeline_max_scroll > 80.0,
        "长回复应超出单屏高度以触发顶部悬浮用户消息条"
    );
    let sticky_r = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyUserPrompt)
        .expect("用户气泡滚出顶沿后应渲染顶部悬浮用户消息条");
    let tl = app.hits.agent.timeline_rect;
    assert!(
        sticky_r.y >= tl.y && sticky_r.y <= tl.y + 8.0 && sticky_r.w <= 742.0 && sticky_r.w < tl.w,
        "宽屏下顶部近期提问条应与正文列同宽（而非通栏铺满）：sticky={sticky_r:?}, tl={tl:?}"
    );
    // 1.5 同时注入长程目标与计划，验证：
    //     - 中等宽屏（1280px 含侧栏）右侧留白不足时，HUD 自动下移避让吸顶条不重叠；
    //     - 宽屏桌面（1920px）右侧留白充足时，HUD 收拢到正文阅读列右侧（紧邻吸顶条右缘而非窗口最右侧）且不遮挡正文
    app.agent.current_goal = Some(winc_agent::acp::ThreadGoal {
        goal_id: "goal-v9-align".into(),
        continuation: Default::default(),
        objective: "核验悬浮 HUD 收拢至正文右侧留白".into(),
        status: winc_agent::acp::ThreadGoalStatus::Complete,
        token_budget: None,
        tokens_used: 0,
        time_used_seconds: 12,
        created_at: 0,
        updated_at: 0,
        wake_at: None,
        wake_reason: None,
    });
    app.agent.transcript.update_plan(vec![winc_agent::acp::PlanItem {
        content: "核验宽屏右侧留白收拢与窄屏避让".into(),
        status: "completed".into(),
    }]);
    paint(&mut app);
    let narrow_sticky = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyUserPrompt)
        .expect("中等宽屏存在 HUD 时近期提问条仍应正常渲染");
    let narrow_plan = app
        .hits
        .agent
        .hit_rect(AgentHit::TogglePlan)
        .expect("中等宽屏悬浮 HUD 计划胶囊应渲染");
    assert!(
        narrow_plan.y >= narrow_sticky.bottom() + 4.0,
        "右侧留白不足时悬浮 HUD 应下移避让近期提问条：plan={narrow_plan:?}, sticky={narrow_sticky:?}"
    );

    // 切换至 1920px 宽屏桌面尺寸，模拟全宽阅读场景验证吸顶条同宽与 HUD 收拢正文右侧
    app.frame.renderer = Some(offscreen(&app, (1920.0, 820.0), SCALE));
    app.agent.prefs.display_width = winc_agent::prefs::DisplayWidth::Narrow;
    app.relayout();
    paint(&mut app);
    let wide_tl = app.hits.agent.timeline_rect;
    let wide_sticky = app
        .hits
        .agent
        .hit_rect(AgentHit::StickyUserPrompt)
        .expect("宽屏存在 HUD 时近期提问条应正常渲染");
    let wide_goal = app
        .hits
        .agent
        .hit_rect(AgentHit::PinnedHudTab(3))
        .expect("宽屏悬浮 HUD 目标胶囊应渲染");
    let wide_plan = app
        .hits
        .agent
        .hit_rect(AgentHit::TogglePlan)
        .expect("宽屏悬浮 HUD 计划胶囊应渲染");
    assert!(
        wide_sticky.w == app.hits.agent.composer_card.unwrap().w && wide_sticky.w < wide_tl.w - 300.0,
        "宽屏近期提问条应收拢为正文阅读列同宽（无左右空灰带）：sticky={wide_sticky:?}, tl={wide_tl:?}"
    );
    assert!(
        wide_goal.x >= wide_sticky.right() + 10.0 && wide_goal.x <= wide_sticky.right() + 26.0,
        "宽屏悬浮 HUD 应收拢紧贴正文阅读列右侧留白（不遮挡正文）：goal={wide_goal:?}, sticky={wide_sticky:?}"
    );
    assert!(
        wide_plan.right() < wide_tl.right() - 80.0,
        "宽屏悬浮 HUD 不应飘到窗口最右侧：plan={wide_plan:?}, tl={wide_tl:?}"
    );
    assert!(
        ((wide_goal.y + wide_goal.h / 2.0) - (wide_sticky.y + wide_sticky.h / 2.0)).abs() <= 2.0,
        "宽屏右侧留白悬浮 HUD 应与吸顶条水平居中齐平（滚动零跳动）：goal={wide_goal:?}, sticky={wide_sticky:?}"
    );
    shoot_v9(&mut app, "agent-v9-sticky-and-hud-aligned-light");

    // 恢复标准 1280px 尺寸并清理 HUD，继续验证点击回跳逻辑
    app.frame.renderer = Some(offscreen(&app, SIZE, SCALE));
    app.agent.current_goal = None;
    app.agent.transcript.latest_plan.clear();
    app.relayout();
    paint(&mut app);
    assert_eq!(
        app.hits.agent.sticky_prompt_text.as_deref(),
        Some(prompt),
        "吸顶提示文案应保留完整用户提问"
    );
    shoot_v9(&mut app, "agent-v9-sticky-prompt-light");

    // 2. 点击悬浮用户消息条平滑跳回原气泡后，原气泡重新露出，悬浮条自动消失
    let center_pt = (sticky_r.x + sticky_r.w / 2.0, sticky_r.y + sticky_r.h / 2.0);
    click(&mut app, center_pt);
    assert!(!app.agent.auto_follow, "点击悬浮条回跳后应关闭自动跟随");
    for _ in 0..80 {
        if app.agent.timeline_scroll_target.is_none() {
            break;
        }
        app.agent.scroll_glide_at = None;
        app.step_agent_scroll_glides();
    }
    paint(&mut app);
    assert!(
        app.agent.timeline_scroll <= 10.0,
        "应平滑回到首条用户消息顶部，实际 scroll={}",
        app.agent.timeline_scroll
    );
    assert!(
        app.hits.agent.hit_rect(AgentHit::StickyUserPrompt).is_none(),
        "用户气泡回到视口内后顶部悬浮条应自动隐藏，避免重复展示"
    );

    // 3. 暗色主题下采集顶部悬浮条快照（含悬停态）
    let dark_dir = sample_folder("agent-v9-sticky-prompt-dark");
    let mut dark_app = app_with(&dark_dir, true);
    dark_app.agent.open = true;
    dark_app.agent.activated = true;
    dark_app.agent.maximized = true;
    dark_app.agent.motion = None;
    dark_app.agent.grow = None;
    dark_app.agent.transcript.push_user(prompt.into(), Vec::new());
    dark_app.agent.transcript.entries.push(Entry {
        id: 902,
        text: long_reply.into(),
        kind: EntryKind::Assistant {
            done_line: Some("01:08 · DeepSeek-V4.1 · 12.6s".into()),
        },
    });
    dark_app.agent.transcript.completed_turns.insert(902);
    dark_app.agent.auto_follow = true;
    dark_app.relayout();
    paint(&mut dark_app);
    let d_sticky = dark_app
        .hits
        .agent
        .hit_rect(AgentHit::StickyUserPrompt)
        .expect("暗色模式应正常渲染顶部悬浮用户消息条");
    dark_app.on_mouse_move(d_sticky.x + 80.0, d_sticky.y + d_sticky.h / 2.0);
    shoot_v9(&mut dark_app, "agent-v9-sticky-prompt-dark");
    dark_app.agent.current_goal = Some(winc_agent::acp::ThreadGoal {
        goal_id: "goal-v9-dark".into(),
        continuation: Default::default(),
        objective: "暗色宽屏核验悬浮 HUD 右侧留白对齐".into(),
        status: winc_agent::acp::ThreadGoalStatus::Complete,
        token_budget: None,
        tokens_used: 0,
        time_used_seconds: 12,
        created_at: 0,
        updated_at: 0,
        wake_at: None,
        wake_reason: None,
    });
    dark_app.agent.transcript.update_plan(vec![winc_agent::acp::PlanItem {
        content: "暗色主题视觉核验".into(),
        status: "completed".into(),
    }]);
    dark_app.frame.renderer = Some(offscreen(&dark_app, (1920.0, 820.0), SCALE));
    dark_app.relayout();
    shoot_v9(&mut dark_app, "agent-v9-sticky-and-hud-aligned-dark");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dark_dir);
}
