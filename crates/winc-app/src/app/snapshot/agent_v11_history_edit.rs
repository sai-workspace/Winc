//! 【Winc Agent】【历史用户消息就地编辑与分支重发回归及视觉快照测试】覆盖：
//! 1. 内置内核空闲态在历史用户消息气泡旁展示编辑入口，忙碌态或外部 ACP 后端自动隐藏；
//! 2. 点击编辑图标原地展开复用底部输入台壳体的编辑卡片，完整保留原正文与图片缩略图；
//! 3. 支持编辑卡片内删除图片联动清理占位文本、经 `+` 附加文件引用与点击 `×` 取消编辑；
//! 4. 提交后暂存待发分支消息，收到内核 `SessionTreeNavigated` 回放后自动在目标父节点下发送新消息；
//! 5. 亮/暗双主题离屏快照核验。

use std::path::PathBuf;

use winc_agent::acp::{AcpEvent, SessionTreeNavigated, SessionUpdate};
use winc_agent::transcript::{Entry, EntryKind, ImageChip};

use super::*;
use crate::app::Focus;
use crate::app::agent::AgentHit;

/// 返回一张预编码的最小 2x2 RGBA PNG Base64 样本（零额外 crate 依赖，兼容 Linux/Windows/macOS）。
fn sample_png_base64() -> String {
    "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAG0lEQVR4nGMwaHjwP2zNh/8MDtNe/FfJOfcfAFv8CptsAL/XAAAAAElFTkSuQmCC"
        .to_owned()
}

/// 构造包含 3 轮对话（含第 2 轮附图）的内置内核测试界面，返回 `(App, 目录, [第1/2/3轮用户条目ID])`。
fn build_v11_history_app(name: &str, dark: bool) -> (App, PathBuf, [u64; 3]) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.active_backend = "builtin".into();
    app.agent.transcript.session_id = Some("sess-v11-history-edit".into());
    app.agent.transcript.title = Some("历史消息编辑与分支重发".into());

    let t = &mut app.agent.transcript;

    // 1. 第 1 轮：纯文本问答
    t.push_user("先帮我梳理一下 Winc 的会话分支树结构".into(), Vec::new());
    let u0 = t.entries.last().unwrap().id;
    t.entries.push(Entry {
        id: 101,
        text: "会话树以 SessionTree 为核心，通过 parent_id 与 Leaf 节点支持无损分叉。".into(),
        kind: EntryKind::Assistant {
            done_line: Some("00:12 · DeepSeek-V4.1 · 2.4s".into()),
        },
    });
    t.completed_turns.insert(101);

    // 2. 第 2 轮：带真实 PNG 图片的用户消息
    let img_b64 = sample_png_base64();
    let chip = ImageChip {
        label: "[图片 #1]".into(),
        path: None,
        mime_type: Some("image/png".into()),
        base64_data: Some(img_b64),
        expanded: true,
    };
    t.push_user("[图片 #1] 帮我检查这个布局有没有遮挡".into(), vec![chip]);
    let u1 = t.entries.last().unwrap().id;
    t.entries.push(Entry {
        id: 201,
        text: "右侧对齐正常，建议历史消息就地编辑直接复用下方输入台壳体。".into(),
        kind: EntryKind::Assistant {
            done_line: Some("00:13 · DeepSeek-V4.1 · 3.1s".into()),
        },
    });
    t.completed_turns.insert(201);

    // 3. 第 3 轮：后续追问
    t.push_user("最后帮我补齐单元测试".into(), Vec::new());
    let u2 = t.entries.last().unwrap().id;
    t.entries.push(Entry {
        id: 301,
        text: "已补充内核父节点解析单测与 GUI 离屏快照回归。".into(),
        kind: EntryKind::Assistant {
            done_line: Some("00:14 · DeepSeek-V4.1 · 1.9s".into()),
        },
    });
    t.completed_turns.insert(301);

    app.relayout();
    (app, dir, [u0, u1, u2])
}

fn shoot_v11(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

/// 【Winc Agent】【历史消息】传入 app 和消息 id，移动鼠标至气泡并返回编辑按钮矩形。
fn hover_edit(app: &mut App, id: u64) -> Rect {
    let bubble = app.hits.agent.hit_rect(AgentHit::UserBubble(id)).unwrap();
    app.on_mouse_move(bubble.right() - 9.0, bubble.y + 8.0);
    paint(app);
    let edit = app.hits.agent.hit_rect(AgentHit::UserEdit(id)).unwrap();
    assert!(edit.y >= bubble.bottom() && edit.right() <= bubble.right());
    edit
}

#[test]
fn history_user_message_inline_edit_reuses_composer_and_forks_branch_in_light_and_dark() {
    let (mut app, dir, [u0, u1, u2]) = build_v11_history_app("agent-v11-history-light", false);
    paint(&mut app);

    // 1. 【Winc Agent】【悬停操作】只在指向的气泡下方显示时间、复制与编辑
    let bubble = app.hits.agent.hit_rect(AgentHit::UserBubble(u1)).unwrap();
    assert!(app.hits.agent.hit_rect(AgentHit::UserEdit(u1)).is_none());
    assert!(app.hits.agent.hit_rect(AgentHit::UserBubbleCopy(u1)).is_none());
    let edit_u1 = hover_edit(&mut app, u1);
    let copy = app.hits.agent.hit_rect(AgentHit::UserBubbleCopy(u1)).unwrap();
    assert!(copy.right() <= edit_u1.x);
    assert!(app.hits.agent.hit_rect(AgentHit::UserEdit(u0)).is_none());
    assert!(app.hits.agent.hit_rect(AgentHit::UserEdit(u2)).is_none());
    assert_eq!(bubble, app.hits.agent.hit_rect(AgentHit::UserBubble(u1)).unwrap());
    shoot_v11(&mut app, "agent-user-actions");
    app.on_mouse_move(copy.x + 8.0, copy.y + 10.0);
    paint(&mut app);
    assert_eq!(app.hits.agent.hit_at(copy.x + 8.0, copy.y + 10.0), Some(AgentHit::UserBubbleCopy(u1)));
    click(&mut app, (copy.x + 8.0, copy.y + 10.0));
    assert_eq!(app.clipboard.copied.as_deref(), Some("[图片 #1] 帮我检查这个布局有没有遮挡"));
    app.on_mouse_move(copy.right() + 1.0, copy.y + 10.0);
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::UserEdit(u1)).is_some());
    app.on_mouse_move(bubble.right() - 9.0, bubble.y + 8.0);
    paint(&mut app);

    // 2. 忙碌态与外部 ACP 后端均应隐藏历史编辑入口
    app.agent.busy = true;
    paint(&mut app);
    assert!(app.hits.agent.hit_rect(AgentHit::UserBubbleCopy(u1)).is_some());
    assert!(
        app.hits.agent.hit_rect(AgentHit::UserEdit(u1)).is_none(),
        "执行忙碌态不应暴露历史消息编辑按钮"
    );
    app.agent.busy = false;
    app.agent.active_backend = "codex".into();
    paint(&mut app);
    assert!(
        app.hits.agent.hit_rect(AgentHit::UserEdit(u1)).is_none(),
        "外部 ACP 后端不支持内置树分支导航，不应暴露编辑按钮"
    );
    app.agent.active_backend = "builtin".into();
    paint(&mut app);

    // 3. 点击第 2 轮历史消息编辑图标，原地展开复用输入台壳体的编辑卡片并完整还原图片缩略图
    click(
        &mut app,
        (edit_u1.x + edit_u1.w / 2.0, edit_u1.y + edit_u1.h / 2.0),
    );
    paint(&mut app);
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::HistoryEdit));
    {
        let st = app
            .agent
            .history_edit
            .as_ref()
            .expect("点击编辑图标后应进入就地编辑态");
        assert_eq!(st.entry_id, u1);
        assert_eq!(st.user_turn_idx, 1);
        assert_eq!(st.field.text(), "[图片 #1] 帮我检查这个布局有没有遮挡");
        assert_eq!(st.images.len(), 1);
        assert!(st.images[0].thumb.is_some(), "原消息附图应还原出真实缩略图");
    }
    assert!(app.hits.agent.hit_rect(AgentHit::HistoryEditInput).is_some());
    assert!(app.hits.agent.hit_rect(AgentHit::HistoryEditAttach).is_some());
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::HistoryEditPreviewImage(0))
            .is_some()
    );
    let rm_img = app
        .hits
        .agent
        .hit_rect(AgentHit::HistoryEditRemoveImage(0))
        .expect("编辑卡片缩略图应提供右上角移除按钮");
    assert!(
        app.hits
            .agent
            .hit_rect(AgentHit::HistoryEditCancel)
            .is_some(),
        "编辑卡片应提供取消按钮"
    );
    assert!(app.hits.agent.hit_rect(AgentHit::HistoryEditSubmit).is_some());

    // 采集亮色主题下就地编辑卡片（含真实缩略图与上下文气泡）视觉快照
    shoot_v11(&mut app, "agent-v11-history-edit-light");

    // 4. 测试删图联动移除占位文本、经 `+` 附加文件引用至编辑框以及点击 `×` 取消编辑
    click(
        &mut app,
        (rm_img.x + rm_img.w / 2.0, rm_img.y + rm_img.h / 2.0),
    );
    paint(&mut app);
    {
        let st = app.agent.history_edit.as_ref().unwrap();
        assert!(st.images.is_empty(), "点击缩略图关闭按钮后应移除图片");
        assert_eq!(st.field.text(), "帮我检查这个布局有没有遮挡");
    }
    if let Some(st) = &mut app.agent.history_edit {
        st.picking_attachment = true;
    }
    app.attach_agent_file_or_image(&dir.join("short.rs"));
    assert!(
        app.agent
            .history_edit
            .as_ref()
            .unwrap()
            .field
            .text()
            .contains("@short.rs"),
        "编辑卡片内触发的附件选择应写入历史编辑框而非底部主输入台"
    );
    assert!(
        app.agent.composer.text().is_empty(),
        "底部主输入台不应被历史编辑附件污染"
    );

    paint(&mut app);
    let cancel_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::HistoryEditCancel)
        .expect("移除图片并附加文件后编辑卡片仍应提供取消按钮");
    click(
        &mut app,
        (cancel_btn.x + cancel_btn.w / 2.0, cancel_btn.y + cancel_btn.h / 2.0),
    );
    paint(&mut app);
    assert!(app.agent.history_edit.is_none());
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::Composer));

    // 5. 重新打开第 2 轮编辑，改写文案并点击发送，再喂入内核 `SessionTreeNavigated` 回放验证自动分支重发
    let edit_u1_again = hover_edit(&mut app, u1);
    click(
        &mut app,
        (
            edit_u1_again.x + edit_u1_again.w / 2.0,
            edit_u1_again.y + edit_u1_again.h / 2.0,
        ),
    );
    if let Some(st) = &mut app.agent.history_edit {
        st.images.clear();
        st.field.set_text("改写后的第二轮问题：请改成紧凑两列布局");
    }
    paint(&mut app);
    let submit_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::HistoryEditSubmit)
        .expect("非空编辑内容应激活发送按钮");
    click(
        &mut app,
        (submit_btn.x + submit_btn.w / 2.0, submit_btn.y + submit_btn.h / 2.0),
    );
    assert!(app.agent.history_edit.is_none());
    assert_eq!(
        app.agent
            .pending_branch_prompt
            .as_ref()
            .map(|p| p.display_text.as_str()),
        Some("改写后的第二轮问题：请改成紧凑两列布局")
    );

    // 模拟内置内核完成 `__before_user_turn__:1` 节点切换并回放第 1 轮历史
    app.handle_agent_acp_event(
        "builtin",
        AcpEvent::SessionTreeNavigated(SessionTreeNavigated {
            session_id: "sess-v11-history-edit".into(),
            target_leaf_id: Some("node-a0-parent".into()),
            updates: vec![
                SessionUpdate::UserMessageChunk {
                    sent_at_ms: None,
                    text: "先帮我梳理一下 Winc 的会话分支树结构".into(),
                    images: Vec::new(),
                },
                SessionUpdate::AgentMessageChunk(
                    "会话树以 SessionTree 为核心，通过 parent_id 与 Leaf 节点支持无损分叉。".into(),
                ),
            ],
            used_tokens: 1_200,
            context_window: 128_000,
            current_mode: "agent".into(),
            model_name: Some("DeepSeek-V4.1".into()),
            config_options: Vec::new(),
        }),
    );

    assert!(
        app.agent.pending_branch_prompt.is_none(),
        "分支切换回放完成后应自动消费并发送待发新分支消息"
    );
    assert!(app.agent.busy, "发送改写后的新分支消息后应进入执行态");
    let user_texts: Vec<&str> = app
        .agent
        .transcript
        .entries
        .iter()
        .filter(|e| matches!(e.kind, EntryKind::User { .. }))
        .map(|e| e.text.as_str())
        .collect();
    assert_eq!(
        user_texts,
        vec![
            "先帮我梳理一下 Winc 的会话分支树结构",
            "改写后的第二轮问题：请改成紧凑两列布局",
        ],
        "时间线应回退至第 1 轮后直接接续改写后的第 2 轮新分支消息"
    );

    // 6. 暗色主题下采集历史用户消息就地编辑卡片视觉快照
    let (mut dark_app, dark_dir, [_du0, du1, _du2]) =
        build_v11_history_app("agent-v11-history-dark", true);
    paint(&mut dark_app);
    let dark_edit = hover_edit(&mut dark_app, du1);
    shoot_v11(&mut dark_app, "agent-user-actions-dark");
    click(
        &mut dark_app,
        (dark_edit.x + dark_edit.w / 2.0, dark_edit.y + dark_edit.h / 2.0),
    );
    shoot_v11(&mut dark_app, "agent-v11-history-edit-dark");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dark_dir);
}

#[test]
fn history_edit_card_dismisses_on_outside_click_and_keeps_focus_inside() {
    let (mut app, dir, [u0, u1, _u2]) =
        build_v11_history_app("agent-v11-history-click-outside", false);
    paint(&mut app);

    // 1. 打开第 2 轮历史消息的就地编辑卡片
    let edit_u1 = hover_edit(&mut app, u1);
    click(
        &mut app,
        (edit_u1.x + edit_u1.w / 2.0, edit_u1.y + edit_u1.h / 2.0),
    );
    paint(&mut app);
    let card = app
        .hits
        .agent
        .history_edit_card
        .expect("展开历史消息编辑卡片时应记录卡片可见矩形");
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::HistoryEdit));

    // 2. 点击卡片底部提示区空白（位于卡片内但非按钮）：应保持展开与编辑焦点
    click(&mut app, (card.x + card.w * 0.45, card.bottom() - 16.0));
    paint(&mut app);
    assert!(
        app.agent.history_edit.is_some(),
        "点击历史编辑卡片内部空白处不应收起编辑框"
    );
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::HistoryEdit));

    // 3. 点击卡片内图片预览打开浮层并关闭浮层期间：不应误关闭底层历史编辑框
    let preview_r = app
        .hits
        .agent
        .hit_rect(AgentHit::HistoryEditPreviewImage(0))
        .unwrap();
    click(
        &mut app,
        (preview_r.x + preview_r.w / 2.0, preview_r.y + preview_r.h / 2.0),
    );
    paint(&mut app);
    assert!(app.agent.modal.is_some());
    assert!(app.agent.history_edit.is_some());
    // 点击浮层外部关闭图片预览浮层
    click(&mut app, (4.0, 4.0));
    paint(&mut app);
    assert!(app.agent.modal.is_none());
    assert!(
        app.agent.history_edit.is_some(),
        "关闭图片预览浮层时不应连带关闭底层历史编辑框"
    );

    // 4. 点击卡片外时间线空白处：应自动收起编辑框
    let outside_y = (card.bottom() + 24.0).min(app.hits.agent.timeline_rect.bottom() - 8.0);
    click(&mut app, (card.x + 8.0, outside_y));
    paint(&mut app);
    assert!(
        app.agent.history_edit.is_none(),
        "点击历史编辑卡片外部时间线区域应自动收起编辑框"
    );

    // 5. 再次打开第 2 轮编辑，点击另一轮编辑图标可直接切换至该轮编辑
    let edit_u1_again = hover_edit(&mut app, u1);
    click(
        &mut app,
        (
            edit_u1_again.x + edit_u1_again.w / 2.0,
            edit_u1_again.y + edit_u1_again.h / 2.0,
        ),
    );
    paint(&mut app);
    assert_eq!(app.agent.history_edit.as_ref().map(|s| s.entry_id), Some(u1));
    let edit_u0 = hover_edit(&mut app, u0);
    click(
        &mut app,
        (edit_u0.x + edit_u0.w / 2.0, edit_u0.y + edit_u0.h / 2.0),
    );
    paint(&mut app);
    assert_eq!(
        app.agent.history_edit.as_ref().map(|s| s.entry_id),
        Some(u0),
        "点击另一轮历史消息编辑按钮应平滑切换至该轮编辑"
    );

    // 6. 点击底部主输入台：收起历史编辑框并将焦点切到底部输入台
    let composer_r = app.hits.agent.hit_rect(AgentHit::ComposerInput).unwrap();
    click(
        &mut app,
        (
            composer_r.x + composer_r.w / 2.0,
            composer_r.y + composer_r.h / 2.0,
        ),
    );
    paint(&mut app);
    assert!(app.agent.history_edit.is_none());
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::Composer));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn history_edit_supports_slash_at_workspace_external_and_hash_skill_completion() {
    let (mut app, dir, [_u0, u1, _u2]) =
        build_v11_history_app("agent-v11-history-completions", false);
    // 在工作区外创建兄弟目录用于验证历史编辑态下的 `@` 外部路径过滤
    let ext_dir = dir.parent().unwrap().join(format!(
        "winc_hist_ext_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&ext_dir);
    std::fs::create_dir_all(&ext_dir).unwrap();
    std::fs::write(ext_dir.join("outside_note.md"), "# note\n").unwrap();

    paint(&mut app);
    let edit_u1 = hover_edit(&mut app, u1);
    click(
        &mut app,
        (edit_u1.x + edit_u1.w / 2.0, edit_u1.y + edit_u1.h / 2.0),
    );
    paint(&mut app);
    assert!(app.agent.history_edit.is_some());

    // 1. `@` 工作区文件补全：浮窗锚定在历史编辑卡片旁，点击候选行不触发外部收起且写入历史编辑框
    {
        let st = app.agent.history_edit.as_mut().unwrap();
        st.field.set_text("检查 @sho");
        st.field.set_caret("检查 @sho".len(), false);
    }
    app.on_agent_history_edit_changed();
    paint(&mut app);
    let at_menu = app
        .agent
        .completion_menu
        .as_ref()
        .expect("历史编辑框输入 @sho 应弹出工作区文件补全菜单");
    assert_eq!(at_menu.kind, winc_agent::completion::CompletionKind::File);
    assert!(
        at_menu.items.iter().any(|it| it.label == "@short.rs"),
        "工作区文件候选应包含 short.rs"
    );
    let popup_card = app
        .hits
        .agent
        .completion_card
        .expect("历史编辑补全浮窗应已渲染并登记命中矩形");
    let edit_card = app.hits.agent.history_edit_card.unwrap();
    assert!(
        (popup_card.x - edit_card.x).abs() <= 1.0,
        "历史编辑态补全浮窗应水平对齐历史编辑卡片：popup={popup_card:?}, edit={edit_card:?}"
    );
    let item0 = app
        .hits
        .agent
        .hit_rect(AgentHit::CompletionItem(0))
        .expect("补全浮窗首行应可点击");
    click(
        &mut app,
        (item0.x + item0.w / 2.0, item0.y + item0.h / 2.0),
    );
    paint(&mut app);
    assert!(
        app.agent.history_edit.is_some(),
        "点击历史编辑关联的补全候选行不应误触点击外部收起"
    );
    {
        let st = app.agent.history_edit.as_ref().unwrap();
        assert!(
            st.field.text().contains("@short.rs "),
            "采纳的工作区文件应写入历史编辑框：{:?}",
            st.field.text()
        );
        assert!(
            st.committed_atoms.iter().any(|a| a == "@short.rs"),
            "采纳的文件应登记为历史编辑原子令牌"
        );
    }
    assert!(app.agent.composer.text().is_empty(), "底部主输入台不应受影响");

    // 2. `@` 工作区外文件补全：支持绝对路径过滤并采纳写入历史编辑框
    let ext_query = format!("参考 @{}/out", ext_dir.to_string_lossy().replace('\\', "/"));
    {
        let st = app.agent.history_edit.as_mut().unwrap();
        st.field.set_text(&ext_query);
        st.field.set_caret(ext_query.len(), false);
    }
    app.on_agent_history_edit_changed();
    let ext_menu = app
        .agent
        .completion_menu
        .as_ref()
        .expect("历史编辑框输入工作区外路径应弹出外部文件补全菜单");
    assert_eq!(ext_menu.items[0].label, "@outside_note.md");
    app.accept_agent_completion();
    assert!(
        app.agent
            .history_edit
            .as_ref()
            .unwrap()
            .field
            .text()
            .contains("outside_note.md "),
        "外部文件补全应正确写入历史编辑框"
    );

    // 3. `#` 技能补全：触发技能候选并可通过 Tab/accept 写入历史编辑框，Esc 先关补全再关编辑
    {
        let st = app.agent.history_edit.as_mut().unwrap();
        st.field.set_text("按 #");
        st.field.set_caret("按 #".len(), false);
    }
    app.on_agent_history_edit_changed();
    let skill_menu = app
        .agent
        .completion_menu
        .as_ref()
        .expect("历史编辑框输入 # 应弹出技能补全菜单");
    assert_eq!(skill_menu.kind, winc_agent::completion::CompletionKind::Skill);
    assert!(!skill_menu.items.is_empty());
    let first_skill_insert = skill_menu.items[0].insert_text.clone();
    // 第一次 Esc 仅收起补全菜单，保持历史编辑卡片打开
    assert!(app.dismiss_agent_completion());
    assert!(app.agent.completion_menu.is_none());
    assert!(app.agent.history_edit.is_some());
    // 重新触发后采纳
    app.agent.completion_suppress_offset = None;
    app.on_agent_history_edit_changed();
    app.accept_agent_completion();
    assert!(
        app.agent
            .history_edit
            .as_ref()
            .unwrap()
            .field
            .text()
            .contains(&first_skill_insert),
        "采纳的技能应写入历史编辑框"
    );

    // 4. `/` 斜杠命令补全：行首输入 `/he` 弹出 `/help`，Tab 写入 `/help `，Enter 直接关闭编辑并执行指令
    {
        let st = app.agent.history_edit.as_mut().unwrap();
        st.field.set_text("/he");
        st.field.set_caret("/he".len(), false);
    }
    app.on_agent_history_edit_changed();
    let cmd_menu = app
        .agent
        .completion_menu
        .as_ref()
        .expect("历史编辑框行首输入 /he 应弹出斜杠命令补全菜单");
    assert_eq!(cmd_menu.kind, winc_agent::completion::CompletionKind::Command);
    assert_eq!(cmd_menu.items[0].label, "/help");
    app.accept_agent_completion();
    assert_eq!(app.agent.history_edit.as_ref().unwrap().field.text(), "/help ");

    // 再次输入 `/help` 并按 Enter（或点击候选项）直接收起编辑框并执行该命令
    {
        let st = app.agent.history_edit.as_mut().unwrap();
        st.field.set_text("/help");
        st.field.set_caret("/help".len(), false);
    }
    app.on_agent_history_edit_changed();
    app.agent_history_edit_enter(false);
    assert!(
        app.agent.history_edit.is_none(),
        "历史编辑框采纳行首斜杠命令执行后应收起编辑态"
    );
    assert!(app.agent.completion_menu.is_none());

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&ext_dir);
}

#[test]
fn history_edit_card_accepts_dropped_files_dirs_and_images() {
    let (mut app, dir, [_u0, u1, _u2]) =
        build_v11_history_app("agent-v11-history-drop", false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    let note = root.join("notes.md");
    std::fs::write(&note, "history drop\n").unwrap();
    let spaced_dir = root.join("sub dir");
    std::fs::create_dir_all(&spaced_dir).unwrap();
    let pic = root.join("extra.png");
    write_png(
        &pic,
        &Snapshot {
            pixels: vec![0x0016A34A; 16],
            width: 4,
            height: 4,
        },
    )
    .unwrap();
    paint(&mut app);

    let edit_u1 = hover_edit(&mut app, u1);
    click(
        &mut app,
        (edit_u1.x + edit_u1.w / 2.0, edit_u1.y + edit_u1.h / 2.0),
    );
    paint(&mut app);

    let edit_card = app
        .hits
        .agent
        .history_edit_card
        .expect("历史编辑卡片应可见并记录矩形");
    let center = (
        edit_card.x + edit_card.w * 0.5,
        edit_card.y + edit_card.h * 0.5,
    );
    assert_eq!(
        app.drop_zone(center.0, center.1),
        crate::app::DropZone::Agent(crate::app::agent::AgentDropTarget::HistoryEdit)
    );

    app.pointer.mouse = center;
    app.hover_file();
    paint(&mut app);
    app.end_file_hover();

    let images_before = app.agent.history_edit.as_ref().unwrap().images.len();
    app.drop_file_at(&note, center.0, center.1);
    app.drop_file_at(&spaced_dir, center.0, center.1);
    app.drop_file_at(&pic, center.0, center.1);

    let st = app.agent.history_edit.as_ref().unwrap();
    assert!(
        st.field.text().contains("@notes.md "),
        "实际={:?}",
        st.field.text()
    );
    assert!(
        st.field.text().contains("@\"sub dir\" "),
        "实际={:?}",
        st.field.text()
    );
    assert!(
        st.committed_atoms.iter().any(|a| a == "@notes.md"),
        "历史编辑原子表应登记拖入文件"
    );
    assert_eq!(st.images.len(), images_before + 1);
    assert!(
        st.field.text().contains("[图片 #2]"),
        "拖入图片应插入递增占位符：{:?}",
        st.field.text()
    );
    assert_eq!(app.focus, Focus::Agent(crate::app::AgentFocus::HistoryEdit));
    assert!(app.agent.composer.text().is_empty());
    assert!(app.agent.attached_images.is_empty());

    let _ = std::fs::remove_dir_all(&dir);
}
