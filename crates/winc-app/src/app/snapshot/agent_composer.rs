//! 【Winc Agent】【输入框布局】验证主工作区和窄停靠面板的工具位置与点击区域。

use super::*;
use crate::app::agent::{AgentDropTarget, AgentFocus};
use crate::app::agent::{AgentHit, AgentModal, AgentPickerKind};
use crate::app::{DropZone, Focus};
use winc_agent::acp::{ConfigChoice, ConfigOption};

/// 【Winc Agent】【显示宽度】验证宽度选择器与直接命令，并检查短对话的逐轮刻度和权限名称空间。
#[test]
fn display_width_changes_column_and_keeps_one_tick_per_question() {
    let mut app = blank_app(false);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.frame.renderer = Some(offscreen(&app, (1920.0, 820.0), SCALE));
    app.relayout();
    app.agent.transcript.push_user("第一问".into(), Vec::new());
    app.execute_agent_input_text("/width".into());
    paint(&mut app);
    let r = app.hits.agent.hit_rect(AgentHit::PickerItem(0)).unwrap();
    click(&mut app, (r.x + 12.0, r.y + 10.0));
    paint(&mut app);
    assert_eq!(app.hits.agent.composer_card.unwrap().w, 640.0);
    assert_eq!(app.hits.agent.overview_targets.len(), 1);
    assert!(app.hits.agent.hit_rect(AgentHit::ComposerPickMode).unwrap().w > 56.0);
    app.agent.transcript.push_user("第二问".into(), Vec::new());
    app.execute_agent_input_text("/width 稍宽".into());
    paint(&mut app);
    assert_eq!(app.hits.agent.composer_card.unwrap().w, 860.0);
    assert_eq!(app.hits.agent.overview_targets.len(), 2);
    app.execute_agent_input_text("/width full".into());
    paint(&mut app);
    let card = app.hits.agent.composer_card.unwrap();
    assert!(card.w > 860.0 && card.w <= app.hits.agent.main_area.w);
}

/// 【Winc Agent】【输入框布局】无参数，检查两种主题下的卡片高度、工作区位置与插话操作，无返回值。
#[test]
fn composer_keeps_workspace_below_card_and_actions_separate() {
    let dir = sample_folder("composer-workspace");
    for dark in [false, true] {
        let mut app = if dark {
            app_with(&dir.join("short.rs"), dark)
        } else {
            blank_app(dark)
        };
        app.agent.open = true;
        app.agent.fallback_model_name = "workbuddy/hy4flash-free (opus)".into();
        app.agent.activated = true;
        app.agent.maximized = !dark;
        app.agent.width = 340.0;
        app.agent.motion = None;
        app.agent.grow = None;
        app.agent.workspace_override = std::env::home_dir();
        app.agent.config_options = vec![ConfigOption {
            id: "thought_level".into(),
            name: "Thinking".into(),
            category: "thought_level".into(),
            current_value: "high".into(),
            options: vec![ConfigChoice {
                name: "High".into(),
                value: "high".into(),
                description: String::new(),
            }],
        }];
        if dark {
            app.agent.current_mode = "yolo".into();
            app.agent.busy = true;
            app.agent.transcript.context_window = 100_000;
            app.agent.transcript.context_used = 92_000;
            app.agent.composer.set_text("先检查测试结果");
        }
        app.relayout();
        shoot_if_asked(
            &mut app,
            if dark {
                "composer-narrow"
            } else {
                "composer-wide"
            },
        );
        let hits = &app.hits.agent;
        let card = hits.composer_card.unwrap();
        let workspace = hits.hit_rect(AgentHit::ComposerPickWorkspace).unwrap();
        let input = hits.hit_rect(AgentHit::ComposerInput).unwrap();
        if dark {
            assert!(card.w <= 340.0, "expected a docked panel, got {card:?}");
            let auto_chip = hits.hit_rect(AgentHit::ComposerToggleAutoAttach).unwrap();
            assert!(auto_chip.y > card.y && auto_chip.bottom() <= input.y);
            let meter = hits.hit_rect(AgentHit::ComposerContextMeter).unwrap();
            assert!(meter.y >= card.bottom() && meter.right() <= card.right());
        } else {
            assert!(card.w >= 700.0);
            assert!(hits.hit_rect(AgentHit::ComposerPickModel).unwrap().w > 150.0);
            assert!(hits.hit_rect(AgentHit::ComposerPickEffort).unwrap().w > 40.0);
            assert!(input.y > card.y && input.y - card.y <= 14.0);
        }
        assert!(workspace.y >= card.bottom());
        assert!(input.h >= 40.0);
        if app.agent.workspace_override.is_some() {
            assert_eq!(app.agent_active_workspace_name().as_deref(), Some("~"));
        }
        let mut actions = vec![
            AgentHit::ComposerAttachContext,
            AgentHit::ComposerPickMode,
            AgentHit::ComposerPickModel,
            AgentHit::ComposerPickEffort,
        ];
        if dark {
            actions.push(AgentHit::ComposerStop);
        }
        actions.push(AgentHit::ComposerSubmit);
        let mut left = card.x;
        for action in actions {
            let r = hits
                .hit_rect(action)
                .unwrap_or_else(|| panic!("missing {action:?}"));
            assert!(
                r.x >= left && r.right() <= card.right(),
                "{action:?}: {r:?}"
            );
            assert!(r.y >= input.bottom() && r.bottom() <= card.bottom());
            assert_eq!(hits.hit_at(r.x + r.w / 2.0, r.y + r.h / 2.0), Some(action));
            left = r.right();
        }
        // 1. 【Winc Agent】【输入框布局】通过真实鼠标事件验证图标和框外工作区可打开对应选择器
        for (action, kind) in [
            (AgentHit::ComposerPickMode, AgentPickerKind::Mode),
            (AgentHit::ComposerPickEffort, AgentPickerKind::Effort),
            (AgentHit::ComposerPickWorkspace, AgentPickerKind::Workspace),
        ] {
            let r = app.hits.agent.hit_rect(action).unwrap();
            click(&mut app, (r.x + r.w / 2.0, r.y + r.h / 2.0));
            assert!(
                matches!(&app.agent.modal, Some(AgentModal::Picker(pk)) if pk.kind == kind),
                "{action:?}"
            );
            app.close_agent_modal();
            paint(&mut app);
        }
        let model_r = app.hits.agent.hit_rect(AgentHit::ComposerPickModel).unwrap();
        click(&mut app, (model_r.x + model_r.w / 2.0, model_r.y + model_r.h / 2.0));
        assert!(matches!(&app.agent.modal, Some(AgentModal::ModelPicker(_))));
        app.close_agent_modal();
        paint(&mut app);
        // 2. 【Winc Agent】【输入框布局】首两行共用最小高度，第三行再向上扩展
        if !dark {
            app.agent.composer.set_text("1\n2");
            paint(&mut app);
            assert_eq!(app.hits.agent.composer_card.unwrap().h, card.h);
            app.agent.composer.set_text("1\n2\n3");
            paint(&mut app);
            assert!(app.hits.agent.composer_card.unwrap().h > card.h);
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// 【Winc Agent】【输入框拖放】验证外部拖入、文件树拖入（含按住 Alt）与跨窗口拖入在
/// 主输入台下的命中判定、遮挡回退、文件/带空格路径/目录/工作区根目录引用、图片附件与高亮绘制。
#[test]
fn composer_accepts_external_tree_and_cross_window_drops() {
    let dir = sample_folder("composer-file-drop");
    let mut app = app_with(&dir, false);
    let root = app.editor.workspace.as_ref().unwrap().root.clone();
    std::fs::create_dir_all(root.join("nested")).unwrap();
    let note = root.join("nested/note.md");
    std::fs::write(&note, "hello\n").unwrap();
    let spaced_dir = root.join("dir with space");
    std::fs::create_dir_all(&spaced_dir).unwrap();
    let spaced_file = spaced_dir.join("my file.txt");
    std::fs::write(&spaced_file, "spaced\n").unwrap();
    let drag_me = root.join("drag_me.txt");
    std::fs::write(&drag_me, "drag\n").unwrap();
    let shot = root.join("nested/shot.png");
    write_png(
        &shot,
        &Snapshot {
            pixels: vec![0x002563EB; 16],
            width: 4,
            height: 4,
        },
    )
    .unwrap();
    app.editor.workspace.as_mut().unwrap().refresh();

    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = false;
    app.agent.dock_left = false;
    app.agent.width = 360.0;
    app.agent.motion = None;
    app.agent.grow = None;
    app.relayout();
    paint(&mut app);

    let card = app
        .hits
        .agent
        .composer_card
        .expect("主对话输入台卡片应可见");
    let center = (card.x + card.w / 2.0, card.y + card.h / 2.0);
    assert_eq!(
        app.drop_zone(center.0, center.1),
        DropZone::Agent(AgentDropTarget::Composer)
    );

    // 1. 模态浮层遮挡时回退，不得误判为 Agent 输入框落点
    let model_btn = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerPickModel)
        .unwrap();
    click(
        &mut app,
        (model_btn.x + model_btn.w / 2.0, model_btn.y + model_btn.h / 2.0),
    );
    assert!(matches!(app.agent.modal, Some(AgentModal::ModelPicker(_))));
    assert!(!matches!(
        app.drop_zone(center.0, center.1),
        DropZone::Agent(_)
    ));
    app.close_agent_modal();
    paint(&mut app);

    // 2. 外部拖入：悬停高亮 + 普通文件、带空格文件、目录、工作区根目录
    app.pointer.mouse = center;
    app.hover_file();
    assert_eq!(
        app.file_hover(),
        Some(&DropZone::Agent(AgentDropTarget::Composer))
    );
    paint(&mut app);
    app.end_file_hover();

    app.drop_file_at(&note, center.0, center.1);
    assert_eq!(app.focus, Focus::Agent(AgentFocus::Composer));
    assert!(app.agent.composer.text().contains("@nested/note.md "));
    assert!(
        app.agent
            .composer_committed_atoms
            .iter()
            .any(|a| a == "@nested/note.md")
    );
    assert!(
        app.editor
            .documents
            .iter()
            .all(|d| d.path.as_deref() != Some(note.as_path())),
        "拖入 Agent 输入框不应在编辑器中打开该文件"
    );

    app.drop_file_at(&spaced_file, center.0, center.1);
    assert!(
        app.agent
            .composer
            .text()
            .contains("@nested/note.md @\"dir with space/my file.txt\" "),
        "实际文本={:?}",
        app.agent.composer.text()
    );
    app.drop_file_at(&spaced_dir, center.0, center.1);
    assert!(
        app.agent.composer.text().contains("@\"dir with space\" "),
        "拖入目录应生成目录引用：{:?}",
        app.agent.composer.text()
    );

    app.agent.composer.set_text("");
    app.agent.composer_committed_atoms.clear();
    app.drop_file_at(&root, center.0, center.1);
    let root_text = app.agent.composer.text();
    assert!(
        root_text.starts_with('@') && root_text.trim().len() > 1,
        "拖入工作区根目录不应生成空 `@`：{root_text:?}"
    );

    // 3. 外部拖入图片 + 紧接普通文件（校验 `[图片 #1]` 与自动前补空格）
    app.agent.composer.set_text("");
    app.agent.composer_committed_atoms.clear();
    app.agent.attached_images.clear();
    app.agent.next_image_seq = 0;
    app.drop_file_at(&shot, center.0, center.1);
    assert_eq!(app.agent.attached_images.len(), 1);
    assert_eq!(
        app.agent.attached_images[0].source_path.as_deref(),
        Some(shot.as_path())
    );
    assert_eq!(app.agent.composer.text(), "[图片 #1]");
    app.drop_file_at(&note, center.0, center.1);
    assert_eq!(app.agent.composer.text(), "[图片 #1] @nested/note.md ");

    // 4. 跨窗口文件树拖入：悬停标出落点，松手附加引用而不移动或复制磁盘文件
    app.agent.composer.set_text("");
    app.agent.composer_committed_atoms.clear();
    app.pointer.mouse = center;
    app.drag_over(std::slice::from_ref(&note), false);
    assert_eq!(
        app.file_hover(),
        Some(&DropZone::Agent(AgentDropTarget::Composer))
    );
    paint(&mut app);
    app.drop_dragged_in(vec![note.clone()], false);
    assert!(app.file_hover().is_none());
    assert_eq!(app.agent.composer.text(), "@nested/note.md ");
    assert!(note.is_file());

    // 5. 本窗口文件树拖入（即使按住 Alt 也不得触发复制/移动）
    app.agent.composer.set_text("");
    app.agent.composer_committed_atoms.clear();
    let drag_row_idx = row_of(&app, "drag_me.txt");
    let (rx, ry) = tree_row_center(&app, drag_row_idx);
    app.on_mouse_move(rx, ry);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(center.0, center.1);
    assert!(app.tree_dragging().is_some());
    assert_eq!(app.tree_agent_drop_rect(), app.hits.agent.composer_card);
    paint(&mut app);
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    app.on_mouse_up(MouseButton::Left);
    app.pointer.modifiers = winit::keyboard::ModifiersState::empty();
    assert!(app.tree_dragging().is_none());
    assert_eq!(app.agent.composer.text(), "@drag_me.txt ");
    assert!(drag_me.is_file());

    let _ = std::fs::remove_dir_all(dir);
}
