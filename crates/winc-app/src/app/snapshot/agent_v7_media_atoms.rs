//! 【Winc Agent】【媒体附件上传、占位文本原子删除与用户气泡图片渲染回归测试】覆盖：
//! 1. 系统文件选择器上传图片与普通文件（生成 `[图片 #N]` / `@path` 占位文本）；
//! 2. 输入台缩略图本体点击看原图，右上角 `×` 独立移除图片并联动删除占位文本；
//! 3. `[图片 #N]`、`#skill`、`@path` 整块 Backspace / Delete 原子删除与左右方向键整块跳过；
//! 4. 补全菜单开启状态下仍保留逐字退格修正查询词；
//! 5. 发送单图与多图用户消息后，用户气泡真实解码并渲染圆角图片缩略图且支持点击看原图。

use std::path::PathBuf;

use cpui_render::Snapshot;
use winc_agent::completion::{CompletionItem, CompletionKind, CompletionMenu};

use super::*;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::workspace::files::Pick;

/// 构造离屏最大化 Agent 应用实例。
fn build_v7_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v7-media".into());
    app.agent.transcript.title = Some("媒体上传与用户气泡图片".into());
    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 快照，否则执行完整渲染校验。
fn shoot_v7(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

/// 生成一张带鲜明色块图案的合法 PNG 文件写入磁盘并返回字节切片。
fn write_sample_png(path: &std::path::Path, width: u32, height: u32, accent_rgb: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height) as usize);
    let ar = (accent_rgb >> 16) & 0xff;
    let ag = (accent_rgb >> 8) & 0xff;
    let ab = accent_rgb & 0xff;
    for y in 0..height {
        for x in 0..width {
            let border = x < 4 || y < 4 || x + 4 >= width || y + 4 >= height;
            let stripe = ((x / 12) + (y / 12)) % 2 == 0;
            let px = if border {
                accent_rgb
            } else if stripe {
                let r = (ar + (x * 40 / width.max(1))).min(255);
                let g = (ag + (y * 40 / height.max(1))).min(255);
                let b = ab;
                (r << 16) | (g << 8) | b
            } else {
                0x00F1F5F9
            };
            pixels.push(px);
        }
    }
    let snap = Snapshot {
        pixels,
        width,
        height,
    };
    write_png(path, &snap).unwrap();
    std::fs::read(path).unwrap()
}

#[test]
fn plus_picker_attaches_image_and_file_with_placeholder_and_atomic_deletion() {
    let (mut app, dir) = build_v7_app("agent-v7-atoms", false);
    let png_path = dir.join("diagram.png");
    let png2_path = dir.join("screen.png");
    write_sample_png(&png_path, 160, 100, 0x002563EB);
    write_sample_png(&png2_path, 120, 120, 0x0016A34A);

    // 1. 模拟系统文件选择器选中图片：自动生成 `[图片 #1]` 占位文本并挂载缩略图
    app.on_picked(Pick::AgentAttachFile, Some(png_path.clone()));
    assert_eq!(app.agent.attached_images.len(), 1);
    assert_eq!(app.agent.attached_images[0].label, "[图片 #1]");
    assert_eq!(app.agent.attached_images[0].source_path.as_deref(), Some(png_path.as_path()));
    assert!(app.agent.attached_images[0].thumb.is_some());
    assert_eq!(app.agent.composer.text(), "[图片 #1]");

    paint(&mut app);
    let preview_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerPreviewImage(0))
        .expect("输入台缩略图本体应注册 ComposerPreviewImage 热区");
    let remove_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ComposerRemoveImage(0))
        .expect("输入台缩略图右上角应注册独立 ComposerRemoveImage 热区");

    // 校验点击缩略图中心命中「查看原图」而不是误删，点击右上角 `×` 命中「移除」
    let center_hit = app
        .hits
        .agent
        .hit_at(preview_r.x + preview_r.w / 2.0, preview_r.y + preview_r.h / 2.0);
    assert_eq!(center_hit, Some(AgentHit::ComposerPreviewImage(0)));
    let close_hit = app
        .hits
        .agent
        .hit_at(remove_r.x + remove_r.w / 2.0, remove_r.y + remove_r.h / 2.0);
    assert_eq!(close_hit, Some(AgentHit::ComposerRemoveImage(0)));

    // 点击缩略图查看原图：图片不消失且打开内置图片查看器浮层
    app.handle_agent_hit_click(AgentHit::ComposerPreviewImage(0), 0.0, 0.0);
    assert_eq!(app.agent.attached_images.len(), 1);
    assert!(
        matches!(
            app.agent.modal.as_ref(),
            Some(AgentModal::ImageViewer(st)) if st.label.contains("[图片 #1]")
        ),
        "点击输入台缩略图应打开内置图片查看器"
    );
    assert!(app.close_agent_modal());

    // 点击右上角 `×`：同时移除缩略图与输入框中的 `[图片 #1]` 占位文本
    app.handle_agent_hit_click(AgentHit::ComposerRemoveImage(0), 0.0, 0.0);
    assert!(app.agent.attached_images.is_empty());
    assert!(app.agent.composer.text().trim().is_empty());

    // 2. 连续上传 2 张图片 + 1 个普通文件 + 采纳 1 个 `#skill` 补全项，验证全部原子删除与光标跳过
    app.on_picked(Pick::AgentAttachFile, Some(png_path));
    app.on_picked(Pick::AgentAttachFile, Some(png2_path));
    app.on_picked(Pick::AgentAttachFile, Some(dir.join("src/main.rs")));
    assert_eq!(app.agent.attached_images.len(), 2);
    assert_eq!(app.agent.composer.text(), "[图片 #1] [图片 #2] @src/main.rs ");

    // 模拟采纳 `#code-review ` 技能补全
    app.agent.composer.insert("#co");
    let caret = app.agent.composer.caret();
    app.agent.completion_menu = Some(CompletionMenu {
        kind: CompletionKind::Skill,
        replace_start: caret - 3,
        items: vec![CompletionItem {
            label: "#code-review".into(),
            insert_text: "#code-review ".into(),
            description: "代码审查".into(),
            badge: None,
            accent_primary: true,
            command_name: None,
        }],
        loading: false,
    });
    app.agent.completion_selected = 0;
    app.accept_agent_completion();
    assert_eq!(
        app.agent.composer.text(),
        "[图片 #1] [图片 #2] @src/main.rs #code-review "
    );

    // 退格 1 次：整块原子删除 `#code-review `
    assert!(app.composer_try_atomic_delete(false));
    assert_eq!(app.agent.composer.text(), "[图片 #1] [图片 #2] @src/main.rs ");

    // 退格 1 次：整块原子删除 `@src/main.rs `（保留前导分隔空格，继续输入不粘连）
    assert!(app.composer_try_atomic_delete(false));
    assert_eq!(app.agent.composer.text(), "[图片 #1] [图片 #2] ");

    // 再退格 1 次：整块原子删除 `[图片 #2] ` 且同步移除第 2 张图片缩略图
    assert!(app.composer_try_atomic_delete(false));
    assert_eq!(app.agent.composer.text(), "[图片 #1] ");
    assert_eq!(app.agent.attached_images.len(), 1);
    assert_eq!(app.agent.attached_images[0].label, "[图片 #1]");

    // 移动光标到 `[图片 #1]` 末尾后按一次左箭头：应直接整块跳至位置 0，不落入占位文本内部
    let end_of_img1 = "[图片 #1]".len();
    app.agent.composer.set_caret(end_of_img1, false);
    assert!(app.composer_try_atomic_arrow(false, false));
    assert_eq!(app.agent.composer.caret(), 0);

    // 再按一次右箭头：直接整块跳回 `[图片 #1]` 末尾
    assert!(app.composer_try_atomic_arrow(true, false));
    assert_eq!(app.agent.composer.caret(), end_of_img1);

    // 移至位置 0 按一次 Delete（前向删除）：整块移除 `[图片 #1] ` 并清空图片列表
    app.agent.composer.set_caret(0, false);
    assert!(app.composer_try_atomic_delete(true));
    assert!(app.agent.composer.text().is_empty());
    assert!(app.agent.attached_images.is_empty());

    // 3. 补全菜单开启时退格不触发原子整块删除（保留逐字修正查询词）
    app.agent.composer.set_text("@src/ma");
    app.agent.composer.set_caret(app.agent.composer.text().len(), false);
    app.agent.completion_menu = Some(CompletionMenu {
        kind: CompletionKind::File,
        replace_start: 0,
        items: vec![CompletionItem {
            label: "src/main.rs".into(),
            insert_text: "@src/main.rs ".into(),
            description: String::new(),
            badge: None,
            accent_primary: false,
            command_name: None,
        }],
        loading: false,
    });
    assert!(
        !app.composer_try_atomic_delete(false),
        "补全菜单激活时应允许逐字退格过滤，不应触发整块原子删除"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_bubble_renders_attached_images_and_supports_click_to_view() {
    let (mut app, dir) = build_v7_app("agent-v7-user-bubble-images", false);
    let img1_path = dir.join("ui-card.png");
    let img2_path = dir.join("palette-a.png");
    let img3_path = dir.join("palette-b.png");
    write_sample_png(&img1_path, 220, 140, 0x002563EB);
    write_sample_png(&img2_path, 140, 140, 0x0016A34A);
    write_sample_png(&img3_path, 140, 140, 0x00EA580C);

    // 1. 附加首图并保留在输入台截图（校验缩略图与 `[图片 #1]` 占位文本同步展示）
    app.agent.composer.set_text("请帮我看一下这张截图的布局");
    app.agent
        .composer
        .set_caret(app.agent.composer.text().len(), false);
    app.on_picked(Pick::AgentAttachFile, Some(img1_path));
    shoot_v7(&mut app, "agent-v7-composer-image-placeholder-light");

    // 2. 提交首条单图用户消息（含占位文本与真实图片载荷）
    app.submit_agent_composer();
    assert!(app.agent.attached_images.is_empty());
    let first_user_id = app.agent.transcript.entries.last().unwrap().id;
    app.agent.busy = false;
    app.agent.in_flight_prompts.clear();
    app.agent
        .transcript
        .append_assistant("已收到图片，卡片边框与留白比例清晰，下面继续对比两组配色方案。");
    app.agent
        .transcript
        .finish_turn("Gemini 4 Pro", "end_turn", None);

    // 3. 连续附加 2 张图片并发送多图用户消息
    app.on_picked(Pick::AgentAttachFile, Some(img2_path));
    app.on_picked(Pick::AgentAttachFile, Some(img3_path));
    app.agent.composer.insert(" 对比这两张配色方案");
    app.submit_agent_composer();
    let second_user_id = app.agent.transcript.entries.last().unwrap().id;
    app.agent.busy = false;
    app.agent.in_flight_prompts.clear();
    app.agent
        .transcript
        .append_assistant("绿色系更适合状态指示，橙色系更适合警告与工具结果区分。");
    app.agent
        .transcript
        .finish_turn("Gemini 4 Pro", "end_turn", None);

    // 4. 离屏渲染并核验用户气泡真实解码、图片尺寸与点击查看原图热区
    shoot_v7(&mut app, "agent-v7-user-bubble-images-light");

    assert!(
        app.agent
            .image_cache
            .keys()
            .any(|k| k.starts_with(&format!("user:{first_user_id}:"))),
        "首条用户气泡图片必须解码写入 image_cache"
    );
    assert!(
        app.agent
            .image_cache
            .keys()
            .filter(|k| k.starts_with(&format!("user:{second_user_id}:")))
            .count()
            == 2,
        "多图用户气泡的 2 张图片均须解码写入 image_cache"
    );

    let r1 = app
        .hits
        .agent
        .hit_rect(AgentHit::UserImageOpen(first_user_id, 0))
        .expect("单图用户气泡必须渲染可点击图片区域");
    assert!(r1.w >= 50.0 && r1.h >= 40.0, "单图气泡缩略图尺寸异常：{r1:?}");

    let r2_0 = app
        .hits
        .agent
        .hit_rect(AgentHit::UserImageOpen(second_user_id, 0))
        .expect("多图用户气泡第 1 张图应注册点击热区");
    let r2_1 = app
        .hits
        .agent
        .hit_rect(AgentHit::UserImageOpen(second_user_id, 1))
        .expect("多图用户气泡第 2 张图应注册点击热区");
    assert!(r2_1.x > r2_0.x, "多图用户气泡应横向整齐并排");

    // 点击用户气泡图片：打开内置图片查看器浮层并展示正确标题
    app.handle_agent_hit_click(AgentHit::UserImageOpen(first_user_id, 0), 0.0, 0.0);
    assert!(
        matches!(
            app.agent.modal.as_ref(),
            Some(AgentModal::ImageViewer(st)) if st.label.contains("[图片 #1]")
        ),
        "点击用户气泡图片应打开内置图片查看器"
    );
    assert!(app.close_agent_modal());

    // 5. 暗色主题用户气泡附图快照
    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
    app.relayout();
    shoot_v7(&mut app, "agent-v7-user-bubble-images-dark");

    let _ = std::fs::remove_dir_all(&dir);
}

/// 【Winc Agent】【图片引用】无参数，验证多图折行、稳定编号和移除操作，无返回值。
#[test]
fn image_badges_and_refs_survive_middle_removal() {
    let (mut app, dir) = build_v7_app("multi-image-references", false);
    let path = dir.join("screen.png");
    write_sample_png(&path, 88, 127, 0x0016A34A);
    for _ in 0..3 {
        app.on_picked(Pick::AgentAttachFile, Some(path.clone()));
    }
    app.agent.composer.insert(" 在正文输出相同的东西 [图片 #2]");
    paint(&mut app);
    let remove = app.hits.agent.hit_rect(AgentHit::ComposerRemoveImage(1)).unwrap();
    click(&mut app,(remove.x+remove.w/2.0, remove.y+remove.h/2.0));
    assert_eq!(app.agent.attached_images.len(),2);
    assert_eq!(app.agent.attached_images[1].label, "[图片 #3]");
    assert!(!app.agent.composer.text().contains("[图片 #2]"));
    shoot_if_asked(&mut app,"image-references");
    for _ in 0..6 {
        app.on_picked(Pick::AgentAttachFile, Some(path.clone()));
    }
    app.frame.renderer=Some(offscreen(&app,(360.0,620.0),SCALE));
    app.relayout();
    paint(&mut app);
    for i in 0..8 {
        assert!(app.hits.agent.hit_rect(AgentHit::ComposerPreviewImage(i)).is_some());
    }
    let _ = std::fs::remove_dir_all(dir);
}
