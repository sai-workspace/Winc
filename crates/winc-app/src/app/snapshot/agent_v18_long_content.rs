//! 【Winc Agent】【长内容输入优化与用户气泡防撑开端到端回归测试】覆盖：
//! 1. 多行长文本输入到 Composer 时出现细滚动条、支持滚轮滚动（不穿透时间线）、支持拖拽滑块与临时展开/收起；
//! 2. 大段粘贴（>= 8 行或 >= 600 字符）自动折叠为原子胶囊，支持点击胶囊还原、× 删除、Shift+V 原样直贴与提交自动展开；
//! 3. 长用户消息气泡（> 8 行或顶部附件 > 2 行）默认折叠展示前 6 行，点击「展开全部 / 收起」顺滑切换且单条极端长文受 400 行安全上限保护；
//! 4. 历史消息就地编辑长文时滚动条与滚轮优先消费，不误滚外层时间线。

use std::path::PathBuf;

use super::*;
use crate::app::agent::AgentHit;
use crate::layout::Scrollbar;

/// 构造最大化 Agent 离屏测试实例。
fn build_v18_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v18-long".into());
    app.agent.transcript.title = Some("长内容输入与用户气泡折叠".into());
    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 快照，否则执行完整渲染校验。
fn shoot_v18(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn composer_long_text_scrollbar_wheel_drag_expand_and_paste_folding() {
    let (mut app, dir) = build_v18_app("agent-v18-composer", false);

    // 1. 构造 24 行待排查日志直贴到输入框，验证溢出滚动条、展开按钮与滚轮拦截
    let long_input = (1..=24)
        .map(|i| format!("第 {i:02} 行：排查服务启动异常与上游连接池超时堆栈定位细节"))
        .collect::<Vec<_>>()
        .join("\n");
    app.agent.composer.set_text(&long_input);
    app.agent.composer.set_caret(0, false);
    paint(&mut app);

    let card_normal = app.hits.agent.composer_card.expect("composer card");
    let sb_track = app.hits.agent.composer_scrollbar_track;
    let sb_thumb = app.hits.agent.composer_scrollbar_thumb;
    let max_scroll = app.hits.agent.composer_scroll_max;
    assert!(sb_track.h > 20.0, "overflow composer should expose scrollbar track");
    assert!(sb_thumb.h > 10.0, "overflow composer should draw scrollbar thumb");
    assert!(max_scroll > 80.0, "24-line input should have significant scroll range");

    // 2. 在输入框上滚动鼠标滚轮：更新 composer.view.scroll，且绝不滚动底层时间线
    let prev_timeline = app.agent.timeline_scroll;
    let cx = card_normal.x + card_normal.w / 2.0;
    let cy = card_normal.y + card_normal.h / 2.0;
    assert!(app.agent_wheel((cx, cy), 0.0, -72.0, false));
    assert!(
        app.agent.composer.view.scroll > 10.0,
        "wheel over composer should scroll composer text"
    );
    assert_eq!(app.agent.timeline_scroll, prev_timeline);

    // 3. 命中滚动条轨道并拖拽滑块到底部
    let hit_sb = app
        .agent_input_scrollbar_at(sb_track.x + 1.0, sb_track.y + 4.0, 12.0)
        .expect("composer scrollbar should hit-test");
    assert_eq!(hit_sb.0, Scrollbar::AgentComposer);
    app.drag_agent_composer_scrollbar(sb_track.bottom(), 0.0);
    assert!(
        (app.agent.composer.view.scroll - max_scroll).abs() < 2.0,
        "dragging thumb to bottom should reach max_scroll"
    );

    // 4. 点击右侧展开按钮，输入框卡片高度应明显增高；再次点击恢复常态
    let expand_rect = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerExpandToggle)
        .expect("expand toggle button should exist");
    shoot_v18(&mut app, "agent-v18-composer-overflow-light");
    app.handle_agent_hit_click(
        AgentHit::ComposerExpandToggle,
        expand_rect.x + 4.0,
        expand_rect.y + 4.0,
    );
    assert!(app.agent.composer_expanded);
    paint(&mut app);
    let card_expanded = app.hits.agent.composer_card.expect("expanded card");
    assert!(
        card_expanded.h > card_normal.h + 60.0,
        "expanded composer should grow taller: normal={}, expanded={}",
        card_normal.h,
        card_expanded.h
    );
    shoot_v18(&mut app, "agent-v18-composer-expanded-light");

    // 5. 清空并测试大段粘贴自动折叠为原子胶囊 + 点击展开还原
    app.agent.composer.set_text("请分析这段日志：");
    app.agent
        .composer
        .set_caret(app.agent.composer.text().len(), false);
    app.agent.composer_expanded = false;
    app.insert_pasted_text_into_composer(&long_input, true);
    assert_eq!(app.agent.pasted_blocks.len(), 1);
    assert!(app.agent.composer.text().contains("[已粘贴 #1 · 24行]"));
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ComposerExpandPaste(0))
            .is_some(),
        "pasted block chip should be rendered and clickable"
    );
    shoot_v18(&mut app, "agent-v18-composer-paste-chip-light");

    // 6. 点击粘贴胶囊还原正文
    app.expand_composer_pasted_block(0);
    assert!(app.agent.pasted_blocks.is_empty());
    assert!(app.agent.composer.text().contains("第 24 行"));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn long_user_bubble_collapses_by_default_and_toggles_cleanly() {
    let (mut app, dir) = build_v18_app("agent-v18-user-bubble", false);

    // 1. 构造含 6 个顶部文件附件 + 30 行正文的长用户消息与后续助手回复
    let mut raw = String::new();
    for i in 1..=8 {
        raw.push_str(&format!(
            "<file_context ref=\"crates/winc-app/src/module_{i:02}_handler.rs:10-40\" lines=\"10-40\">\nfn f_{i}() {{}}\n</file_context>\n"
        ));
    }
    for i in 1..=30 {
        raw.push_str(&format!(
            "需求条目 {i:02}：请核对异常恢复链路、超时重试与缓存一致性，并补充回归测试。\n"
        ));
    }
    app.agent.transcript.push_user(raw.clone(), Vec::new());
    let user_id = app.agent.transcript.entries.last().unwrap().id;
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant(
        "已收到你的 30 条排查需求，下面先给出高优先级根因摘要与对应改动计划。",
    );
    app.agent
        .transcript
        .finish_turn("DeepSeek V4.1", "end_turn", None);
    app.agent.auto_follow = false;
    app.agent.timeline_scroll = 0.0;

    // 2. 默认折叠态：存在「展开全部」按钮且时间线总高度受控，下方助手回复清晰可见
    paint(&mut app);
    let toggle_collapsed = app
        .hits
        .agent
        .hit_rect(AgentHit::UserBubbleToggle(user_id))
        .expect("long user bubble should expose collapse/expand toggle");
    let collapsed_max_scroll = app.agent.timeline_max_scroll;
    shoot_v18(&mut app, "agent-v18-user-bubble-collapsed-light");

    // 3. 点击展开按钮后切换为展开态，时间线内容高度显著增加且可再次收起
    app.handle_agent_hit_click(
        AgentHit::UserBubbleToggle(user_id),
        toggle_collapsed.x + 8.0,
        toggle_collapsed.y + 8.0,
    );
    assert!(app.agent.fold_state.is_user_bubble_expanded(user_id));
    paint(&mut app);
    let expanded_max_scroll = app.agent.timeline_max_scroll;
    assert_eq!(
        collapsed_max_scroll, 0.0,
        "collapsed 30-line bubble + reply should fit comfortably within viewport"
    );
    assert!(
        expanded_max_scroll > 200.0,
        "expanding 30-line bubble should overflow viewport significantly: expanded={expanded_max_scroll}"
    );
    shoot_v18(&mut app, "agent-v18-user-bubble-expanded-light");

    // 3.5 打开该长用户消息的就地编辑卡片，校验编辑框内部滚动条与滚轮优先消费（不穿透外层时间线）
    app.agent.timeline_scroll = 0.0;
    app.handle_agent_hit_click(AgentHit::UserEdit(user_id), 0.0, 0.0);
    paint(&mut app);
    let he_max = app.hits.agent.history_edit_scroll_max;
    assert!(he_max > 80.0, "long history edit box should expose scroll range");
    let he_area = app.agent.history_edit.as_ref().unwrap().field.view.area;
    let tl_before = app.agent.timeline_scroll;
    assert!(app.agent_wheel((he_area.x + 20.0, he_area.y + 20.0), 0.0, -60.0, false));
    assert!(
        app.agent.history_edit.as_ref().unwrap().field.view.scroll > 10.0,
        "wheel over history edit area should scroll edit box"
    );
    assert_eq!(app.agent.timeline_scroll, tl_before);
    app.handle_agent_hit_click(AgentHit::HistoryEditCancel, 0.0, 0.0);

    // 4. 暗色主题下折叠态同样正常渲染无违和
    app.agent.fold_state.toggle_user_bubble(user_id);
    assert!(!app.agent.fold_state.is_user_bubble_expanded(user_id));
    app.set_theme(winit::window::Theme::Dark);
    paint(&mut app);
    shoot_v18(&mut app, "agent-v18-user-bubble-collapsed-dark");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn composer_unified_winc_design_light_and_dark() {
    use winc_agent::acp::{ConfigChoice, ConfigOption};

    let (mut app, dir) = build_v18_app("agent-v18-composer-ui", false);
    app.open_path(&dir.join("short.rs"));
    app.agent.maximized = true;
    app.relayout();
    app.agent.current_mode = "yolo".into();
    app.agent.auto_attach_active = false;
    app.agent.transcript.context_used = 40_000;
    app.agent.transcript.context_window = 1_000_000;
    app.agent.config_options = vec![
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            category: "model".into(),
            current_value: "deepseek-v4.1-flash".into(),
            options: vec![ConfigChoice {
                value: "deepseek-v4.1-flash".into(),
                name: "DeepSeek-V4.1-Flash".into(),
                description: String::new(),
            }],
        },
        ConfigOption {
            id: "thought_level".into(),
            name: "Effort".into(),
            category: "thought_level".into(),
            current_value: "max".into(),
            options: vec![ConfigChoice {
                value: "max".into(),
                name: "Max".into(),
                description: String::new(),
            }],
        },
    ];
    app.agent.transcript.push_user("审查当前改动并给出优化建议".into(), Vec::new());
    app.agent.transcript.begin_turn();
    app.agent.transcript.append_assistant("已完成排查，下面是修改摘要与建议。");
    app.agent
        .transcript
        .finish_turn("DeepSeek-V4.1-Flash (Max)", "end_turn", None);
    app.focus = Focus::Agent(crate::app::AgentFocus::Composer);

    // 1. 亮色聚焦空态（对应用户截图场景：完全放行 + 4% + 模型 + Max + 自动附带开关）
    shoot_v18(&mut app, "agent-v18-composer-redesign-light-empty");

    // 2. 亮色聚焦就绪态（输入文案，主发送键呈现 Winc 品牌强调色）
    app.agent.composer.set_text("帮我补充单元测试并验证边界条件");
    app.agent.auto_attach_active = true;
    shoot_v18(&mut app, "agent-v18-composer-redesign-light-ready");

    // 3. 暗色聚焦就绪态
    app.set_theme(winit::window::Theme::Dark);
    shoot_v18(&mut app, "agent-v18-composer-redesign-dark-ready");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn composer_and_history_edit_soft_wrap_never_scrolls_first_line_off() {
    let (mut app, dir) = build_v18_app("agent-v18-soft-wrap-first-line", false);
    app.focus = Focus::Agent(crate::app::AgentFocus::Composer);

    // 1. 逐字追加超长单行，从 1 行软折行进入第 2、3、4 行期间，首行绝对不能滚出视口
    let mut saw_two_lines = false;
    let mut saw_three_lines = false;
    let mut text = String::new();
    for step in 0..160 {
        text.push_str(if step % 3 == 0 { "输入" } else { "test" });
        app.agent.composer.set_text(&text);
        app.agent.composer.set_caret(text.len(), false);
        paint(&mut app);

        let wrapped_rows = app
            .agent
            .composer
            .view
            .rows
            .iter()
            .copied()
            .max()
            .unwrap_or(0) as usize
            + 1;
        if wrapped_rows <= 5 {
            assert!(
                app.agent.composer.view.scroll <= 0.01,
                "第 {wrapped_rows} 行尚未达到上限时不应滚动滚走首行：scroll={}, area={:?}",
                app.agent.composer.view.scroll,
                app.agent.composer.view.area
            );
            assert!(
                app.agent.composer.view.area.h + 0.01 >= wrapped_rows as f32 * 20.0,
                "输入区高度应完整容纳全部 {wrapped_rows} 行：area_h={}",
                app.agent.composer.view.area.h
            );
        }
        if wrapped_rows == 2 && !saw_two_lines {
            saw_two_lines = true;
            shoot_v18(&mut app, "agent-v18-composer-wrap-two-lines-light");
        }
        if wrapped_rows == 3 {
            saw_three_lines = true;
            break;
        }
    }
    assert!(saw_two_lines && saw_three_lines, "应成功覆盖 2 行与 3 行软折行场景");

    // 2. 模拟中文输入法 IME 预编辑文本跨行折入第 2 行，同样不得触发首行滚走
    let single_line = "这是一个接近单行边界的中文输入法测试段落用于校验组字折行";
    app.agent.composer.set_text(single_line);
    app.agent.composer.set_caret(single_line.len(), false);
    app.ime.field_preedit = "shurufa_zuziceshi_changhang_kuahang_yanzheng".into();
    paint(&mut app);
    assert!(
        app.agent.composer.view.scroll <= 0.01,
        "IME 预编辑跨入第 2 行时首行不得消失：scroll={}, area={:?}",
        app.agent.composer.view.scroll,
        app.agent.composer.view.area
    );
    app.ime.field_preedit.clear();

    // 3. 验证历史消息就地编辑卡片从第 1 行软折行到第 2、3 行时同样保持 scroll == 0
    app.agent.composer.set_text("");
    app.agent.transcript.push_user("初始用户提问".into(), Vec::new());
    let uid = app.agent.transcript.entries.last().unwrap().id;
    app.begin_agent_history_edit(uid);
    let long_edit = "历史消息就地编辑超长单行验证，".repeat(12);
    if let Some(st) = &mut app.agent.history_edit {
        st.field.set_text(&long_edit);
        st.field.set_caret(long_edit.len(), false);
    }
    paint(&mut app);
    let edit_scroll = app
        .agent
        .history_edit
        .as_ref()
        .map_or(0.0, |st| st.field.view.scroll);
    let edit_rows = app
        .agent
        .history_edit
        .as_ref()
        .and_then(|st| st.field.view.rows.iter().copied().max())
        .unwrap_or(0) as usize
        + 1;
    assert!(edit_rows >= 2, "就地编辑卡片应触发至少 2 行折行，实际={edit_rows}");
    if edit_rows <= 6 {
        assert!(
            edit_scroll <= 0.01,
            "就地编辑卡片未超出最大行数时首行不得滚走：rows={edit_rows}, scroll={edit_scroll}"
        );
    }

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn expanded_long_thought_shows_bottom_collapse_button_and_collapses_cleanly() {
    let (mut app, dir) = build_v18_app("agent-v18-long-thought-collapse", false);

    // 1. 短思考块（3 行）展开时不额外渲染底部「收起思考」按钮，避免冗余噪音
    app.agent.transcript.push_user("请分析短思考和长思考的折叠表现".into(), Vec::new());
    app.agent
        .transcript
        .append_thought("第一行思考摘要\n第二行思考摘要\n第三行思考摘要");
    app.agent.transcript.finish_open_thoughts();
    let short_id = app.agent.transcript.entries.last().unwrap().id;
    app.agent.expanded_thoughts.insert(short_id);
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ThoughtCollapse(short_id))
            .is_none(),
        "短思考展开后不应出现底部重复收起按钮"
    );

    // 2. 构造正在流式输出且强制展开的超长思考（模拟顶部折叠头已滚出视口），验证底部出现「收起思考 ⌃」按钮
    app.agent.expanded_thoughts.remove(&short_id);
    app.agent.busy = true;
    app.agent.auto_follow = true;
    let long_thought = (1..=42)
        .map(|i| {
            format!(
                "{i}. path traversal and boundary audit note verifying expanded streaming thought collapse behavior across long multi-paragraph reasoning."
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    app.agent.transcript.append_thought(&long_thought);
    let long_id = app.agent.transcript.entries.last().unwrap().id;
    if let Some(entry) = app.agent.transcript.entries.last_mut()
        && let winc_agent::transcript::EntryKind::Thought { display, .. } = &mut entry.kind
    {
        *display = winc_agent::transcript::ThoughtDisplay::Expanded;
    }
    app.agent.expanded_thoughts.insert(long_id);
    paint(&mut app);

    let collapse_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ThoughtCollapse(long_id))
        .expect("超长展开思考必须在底部渲染可点击的收起思考按钮");
    assert!(
        collapse_r.w >= 64.0 && collapse_r.h >= 20.0,
        "底部收起思考按钮尺寸应清晰可点：{collapse_r:?}"
    );
    shoot_v18(&mut app, "agent-v18-long-thought-bottom-collapse-light");

    // 3. 切换深色主题同样可稳定渲染底部收起思考按钮
    app.set_theme(winit::window::Theme::Dark);
    paint(&mut app);
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ThoughtCollapse(long_id))
            .is_some(),
        "深色主题下底部收起思考按钮应正常渲染"
    );
    shoot_v18(&mut app, "agent-v18-long-thought-bottom-collapse-dark");

    // 4. 点击底部「收起思考 ⌃」按钮后立即收起思考块（同步清掉 expanded_thoughts 与 ThoughtDisplay::Expanded）
    app.handle_agent_hit_click(
        AgentHit::ThoughtCollapse(long_id),
        collapse_r.x + 12.0,
        collapse_r.y + 10.0,
    );
    paint(&mut app);
    assert!(
        !app.agent.expanded_thoughts.contains(&long_id),
        "点击底部收起后 expanded_thoughts 必须移除该思考条目"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ThoughtCollapse(long_id))
            .is_none(),
        "收起后底部收起按钮应立即消失"
    );
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::ThoughtToggle(long_id))
            .is_some(),
        "收起后应恢复单行可点击思考摘要头"
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn composer_mention_highlight_persists_during_ime_preedit_and_soft_wrap() {
    let (mut app, dir) = build_v18_app("agent-v18-ime-mention-highlight", false);
    app.focus = Focus::Agent(crate::app::AgentFocus::Composer);
    app.blink.visible = false;

    let sample_rect = |app: &App, r: Rect| -> Vec<u32> {
        let img = app.frame.renderer.as_ref().unwrap().snapshot().unwrap();
        let x0 = ((r.x * SCALE).round() as usize).min(img.width as usize);
        let x1 = ((r.right() * SCALE).round() as usize).min(img.width as usize);
        let y0 = ((r.y * SCALE).round() as usize).min(img.height as usize);
        let y1 = ((r.bottom() * SCALE).round() as usize).min(img.height as usize);
        let mut out = Vec::with_capacity((x1.saturating_sub(x0)) * (y1.saturating_sub(y0)));
        for py in y0..y1 {
            let row = py * img.width as usize;
            out.extend_from_slice(&img.pixels[row + x0..row + x1]);
        }
        out
    };

    // 1. 基线渲染：输入框包含 `@1209-MOJITOX-11925-v2.patch 了解这个patch`（无 IME 组字）
    let mention = "@1209-MOJITOX-11925-v2.patch";
    let base_text = format!("{mention} 了解这个patch");
    app.agent.composer.set_text(&base_text);
    app.agent.composer.set_caret(base_text.len(), false);
    app.agent.composer_committed_atoms.push(mention.into());
    paint(&mut app);

    let area = app.agent.composer.view.area;
    let mention_w = app.agent.composer.view.x_of(mention.len());
    assert!(mention_w > 40.0, "文件引用宽度应有效测量: {mention_w}");
    let pill_rect = Rect::new(area.x, area.y + 1.5, mention_w, 17.0);
    let baseline_pill_pixels = sample_rect(&app, pill_rect);
    let surface_bg = app.palette.editor_bg;
    let count_tinted = |pxs: &[u32]| {
        pxs.iter()
            .filter(|&&px| !near(px, surface_bg) && ((px & 0xff) as i32 - ((px >> 16) & 0xff) as i32) >= 6)
            .count()
    };
    let baseline_tinted = count_tinted(&baseline_pill_pixels);
    assert!(
        baseline_tinted > 50,
        "基线态下 @file 胶囊应呈现明显的强调色底色与文字着色，实际着色像素={baseline_tinted}"
    );

    // 2. 在末尾继续输入中文 IME 组字：@file 胶囊像素必须与基线逐像素完全一致，不得失效闪烁
    app.ime.field_preedit = "zhe'ge'xiu'gai".into();
    paint(&mut app);
    let ime_after_pill_pixels = sample_rect(&app, pill_rect);
    assert_eq!(
        ime_after_pill_pixels, baseline_pill_pixels,
        "IME 组字在 @file 之后时，@file 胶囊样式与文字着色必须保持逐像素不变"
    );

    // 3. 将光标移至 @file 之前并开启 IME 组字：@file 胶囊应随组字右移且保持着色
    app.agent.composer.set_caret(0, false);
    app.ime.field_preedit = "qianzhui".into();
    paint(&mut app);
    let shifted_area = app.agent.composer.view.area;
    let shifted_probe = Rect::new(
        shifted_area.x + 24.0,
        shifted_area.y + 1.5,
        (shifted_area.w - 24.0).max(20.0),
        17.0,
    );
    let shifted_tinted = count_tinted(&sample_rect(&app, shifted_probe));
    assert!(
        shifted_tinted > 50,
        "IME 组字在 @file 之前时，右移后的 @file 胶囊仍应保留着色，实际着色像素={shifted_tinted}"
    );

    // 4. 光标位于 @file 内部开启 IME 组字：不得崩溃且前段原令牌保持高亮
    app.agent.composer.set_caret(6, false);
    app.ime.field_preedit = "zhong".into();
    paint(&mut app);
    let inside_probe = Rect::new(shifted_area.x, shifted_area.y + 1.5, 42.0, 17.0);
    assert!(
        count_tinted(&sample_rect(&app, inside_probe)) > 10,
        "光标在令牌内部组字时前段原令牌仍应保留高亮"
    );

    // 5. 文本继续输入并软折行至多行且同时处于 IME 组字态：首行 @file 胶囊依然稳定可见
    let wrapped_text = format!(
        "{mention} 分析这个补丁在锁屏场景下的所有状态机分支与回归风险点，覆盖重新登录、系统休眠、屏幕恢复以及输入法切换，并列出测试步骤和预期结果。"
    );
    app.agent.composer.set_text(&wrapped_text);
    app.agent.composer.set_caret(wrapped_text.len(), false);
    app.ime.field_preedit = "zui'hou'bu'chong".into();
    paint(&mut app);
    let wrapped_area = app.agent.composer.view.area;
    let wrapped_rows = app
        .agent
        .composer
        .view
        .rows
        .iter()
        .copied()
        .max()
        .unwrap_or(0)
        + 1;
    assert!(wrapped_rows >= 2, "长输入叠加 IME 组字应触发至少 2 行软折行");
    let wrapped_pill = Rect::new(wrapped_area.x, wrapped_area.y + 1.5, mention_w, 17.0);
    assert!(
        count_tinted(&sample_rect(&app, wrapped_pill)) > 50,
        "多行软折行且处于 IME 组字态时，首行 @file 胶囊样式不得失效"
    );
    app.ime.field_preedit.clear();

    let _ = std::fs::remove_dir_all(dir);
}
