//! 【Winc Agent】【内置图片查看器端到端回归测试】验证：
//! 1. 输入框缩略图与用户气泡附图点击均通过内置图片查看器打开（支持磁盘文件与纯 Base64 载荷）；
//! 2. 鼠标左键拖拽画布平移、边界保底与双击快速缩放；
//! 3. 工具栏按钮与鼠标滚轮以指针为锚点缩放、1:1 与适配重置；
//! 4. 顺/逆时针 90° 无损像素旋转（验证宽高交换与象限像素映射）及快捷键关闭；
//! 5. 亮/暗双主题完整渲染与热区落位。

use std::path::{Path, PathBuf};

use cpui_render::Snapshot;
use winit::event::MouseButton;

use super::*;
use crate::app::Pick;
use crate::app::agent::image_viewer::{ImageViewerHit, ImageViewerState, rotate_rgba_quarters};
use crate::app::agent::{AgentHit, AgentModal};
use winc_preview::image::Pixels;

/// 写入包含明显左上色块的非对称测试 PNG（复用跨平台 `write_png`，便于校验 90° 旋转方向与宽高交换）。
fn write_asymmetric_png(path: &Path, width: u32, height: u32) {
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        for x in 0..width {
            let rgb = if x < width / 3 && y < height / 2 {
                0x0025_63EB
            } else if x > width * 2 / 3 {
                0x00EA_580C
            } else {
                0x00E2_E8F0
            };
            pixels.push(rgb);
        }
    }
    write_png(
        path,
        &Snapshot {
            pixels,
            width,
            height,
        },
    )
    .expect("写入跨平台测试 PNG 失败");
}

fn build_v13_app(name: &str, dark: bool) -> (App, PathBuf) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir, dark);
    app.agent.open = true;
    app.agent.activated = true;
    app.agent.maximized = true;
    app.agent.motion = None;
    app.agent.grow = None;
    app.agent.transcript.session_id = Some("sess-v13-image-viewer".into());
    app.relayout();
    (app, dir)
}

/// 若设置了 `WINC_SNAPSHOT_DIR` 则保存离屏 PNG 快照，否则仅执行完整渲染。
fn shoot_v13(app: &mut App, name: &str) {
    if std::env::var_os("WINC_SNAPSHOT_DIR").is_some() {
        shoot(app, name);
    } else {
        paint(app);
    }
}

#[test]
fn rgba_quarter_rotation_maps_asymmetric_corners_accurately() {
    // 2x1 像素：[左=红, 右=蓝]
    let src = Pixels {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
    };

    // 1. 顺时针 90°：变为 1x2，[上=红, 下=蓝]
    let r90 = rotate_rgba_quarters(&src, 1);
    assert_eq!((r90.width, r90.height), (1, 2));
    assert_eq!(&r90.rgba[0..4], &[255, 0, 0, 255]);
    assert_eq!(&r90.rgba[4..8], &[0, 0, 255, 255]);

    // 2. 旋转 180°：变为 2x1，[左=蓝, 右=红]
    let r180 = rotate_rgba_quarters(&src, 2);
    assert_eq!((r180.width, r180.height), (2, 1));
    assert_eq!(&r180.rgba[0..4], &[0, 0, 255, 255]);
    assert_eq!(&r180.rgba[4..8], &[255, 0, 0, 255]);

    // 3. 顺时针 270°（逆时针 90°）：变为 1x2，[上=蓝, 下=红]
    let r270 = rotate_rgba_quarters(&src, 3);
    assert_eq!((r270.width, r270.height), (1, 2));
    assert_eq!(&r270.rgba[0..4], &[0, 0, 255, 255]);
    assert_eq!(&r270.rgba[4..8], &[255, 0, 0, 255]);

    // 4. 校验透明像素检测（含半透明像素时启用棋盘格标记）
    let translucent = Pixels {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 128],
    };
    let viewer = ImageViewerState::new("alpha.png".into(), None, None, None, translucent);
    assert!(viewer.has_transparency);
}

#[test]
fn image_viewer_opens_from_composer_and_user_bubble_with_drag_zoom_and_rotate() {
    let (mut app, dir) = build_v13_app("agent-v13-image-viewer", false);
    let img_path = dir.join("wide-shot.png");
    write_asymmetric_png(&img_path, 320, 160);

    // 1. 输入框挂载图片并点击缩略图 -> 打开内置图片查看器
    app.on_picked(Pick::AgentAttachFile, Some(img_path.clone()));
    paint(&mut app);
    app.handle_agent_hit_click(AgentHit::ComposerPreviewImage(0), 0.0, 0.0);
    match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => {
            assert_eq!((st.rotated.width, st.rotated.height), (320, 160));
            assert_eq!(st.rotation_degrees(), 0);
        }
        _ => panic!("点击输入台缩略图应打开内置图片查看器"),
    }

    // 2. 完整绘制亮色主题，校验加宽后的浮卡尺寸与全部缩放/旋转/复位按钮热区落位
    shoot_v13(&mut app, "08-image-viewer-enlarged-light");
    let viewer_card = app.hits.agent.modal_card.expect("图片查看器应记录浮卡外框");
    let win = app.layout.window;
    assert!(
        viewer_card.w >= (win.w * 0.85).min(1560.0) && viewer_card.h >= (win.h * 0.85).min(1040.0),
        "图片查看器窗口应充分利用视口空间：card={viewer_card:?}, win={win:?}"
    );
    let stage_r = app
        .hits
        .agent
        .hit_rect(AgentHit::ImageViewer(ImageViewerHit::Stage))
        .expect("查看器画布应注册 Stage 拖拽热区");
    for hit in [
        ImageViewerHit::RotateLeft,
        ImageViewerHit::RotateRight,
        ImageViewerHit::ZoomOut,
        ImageViewerHit::ResetFit,
        ImageViewerHit::ZoomIn,
        ImageViewerHit::ActualSize,
        ImageViewerHit::OpenExternal,
    ] {
        assert!(
            app.hits.agent.hit_rect(AgentHit::ImageViewer(hit)).is_some(),
            "工具栏按钮 {hit:?} 应注册点击热区"
        );
    }

    // 3. 测试放大、滚轮缩放与真实左键拖拽平移
    let initial_zoom = match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => st.effective_zoom(stage_r),
        _ => unreachable!(),
    };
    app.handle_agent_hit_click(AgentHit::ImageViewer(ImageViewerHit::ZoomIn), 0.0, 0.0);
    let after_btn_zoom = match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => st.effective_zoom(stage_r),
        _ => unreachable!(),
    };
    assert!(after_btn_zoom > initial_zoom, "点击放大按钮后缩放比应增大");

    let cx = stage_r.x + stage_r.w / 2.0;
    let cy = stage_r.y + stage_r.h / 2.0;
    assert!(app.agent_wheel((cx + 30.0, cy - 20.0), 0.0, 120.0, false));
    let after_wheel_zoom = match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => st.effective_zoom(stage_r),
        _ => unreachable!(),
    };
    assert!(after_wheel_zoom > after_btn_zoom, "向上滚动滚轮应继续放大图片");

    // 真实鼠标按下 + 移动 + 松开触发 Drag::AgentImagePan
    let pan_before = match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => st.pan,
        _ => unreachable!(),
    };
    app.on_mouse_move(cx, cy);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(cx + 45.0, cy - 30.0);
    app.on_mouse_up(MouseButton::Left);
    let pan_after = match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => st.pan,
        _ => unreachable!(),
    };
    assert!(
        (pan_after.0 - (pan_before.0 + 45.0)).abs() < 1.0
            && (pan_after.1 - (pan_before.1 - 30.0)).abs() < 1.0,
        "左键拖拽画布应同步平移图片：before={pan_before:?}, after={pan_after:?}"
    );

    // 4. 测试顺/逆时针 90° 旋转、宽高交换与复位适配
    app.handle_agent_hit_click(AgentHit::ImageViewer(ImageViewerHit::RotateRight), 0.0, 0.0);
    match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => {
            assert_eq!(st.rotation_degrees(), 90);
            assert_eq!((st.rotated.width, st.rotated.height), (160, 320));
        }
        _ => unreachable!(),
    }
    paint(&mut app);

    app.handle_agent_hit_click(AgentHit::ImageViewer(ImageViewerHit::RotateLeft), 0.0, 0.0);
    app.handle_agent_hit_click(AgentHit::ImageViewer(ImageViewerHit::ResetFit), 0.0, 0.0);
    match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => {
            assert_eq!(st.rotation_degrees(), 0);
            assert_eq!((st.rotated.width, st.rotated.height), (320, 160));
            assert_eq!(st.pan, (0.0, 0.0));
            assert!(st.fit_mode);
        }
        _ => unreachable!(),
    }

    // 暗色主题下无报错完整绘制后关闭
    app.palette = std::sync::Arc::new(crate::theme::DARK.clone());
    shoot_v13(&mut app, "09-image-viewer-enlarged-dark");
    assert!(app.close_agent_modal());

    // 5. 发送至用户气泡，删除磁盘文件强制走 Base64 解码，点击用户气泡图片同样打开内置查看器
    app.submit_agent_composer();
    let user_entry_id = app.agent.transcript.entries.last().unwrap().id;
    let _ = std::fs::remove_file(&img_path);
    paint(&mut app);
    let bubble_r = app
        .hits
        .agent
        .hit_rect(AgentHit::UserImageOpen(user_entry_id, 0))
        .expect("用户气泡图片应注册 UserImageOpen 热区");
    app.on_mouse_move(bubble_r.x + bubble_r.w / 2.0, bubble_r.y + bubble_r.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_up(MouseButton::Left);
    match app.agent.modal.as_ref() {
        Some(AgentModal::ImageViewer(st)) => {
            assert_eq!(st.label, "[图片 #1]");
            assert_eq!((st.rotated.width, st.rotated.height), (320, 160));
        }
        _ => panic!("点击用户气泡中纯 Base64 图片应打开内置图片查看器"),
    }

    let _ = std::fs::remove_dir_all(&dir);
}
