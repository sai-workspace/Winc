//! 【窗口】【预览缓存】验证后台回收和绘制回调的生命周期。

use super::*;

#[test]
fn after_paint_is_cleared_on_blur_and_occlusion() {
    let mut app = App::for_test(
        winc_editor::Editor::default(),
        winc_config::Config::default(),
    );
    app.frame.after_paint = Some(Box::new(|_| {}));
    app.focus_changed(false);
    assert!(app.frame.after_paint.is_none());

    app.frame.after_paint = Some(Box::new(|_| {}));
    app.set_occluded(true);
    assert!(app.frame.after_paint.is_none());
}

#[test]
fn unseen_reclaim_releases_preview_bitmaps_after_delay() {
    use winc_preview::image::{Picture, Pixels, Source};

    let mut app = App::for_test(
        winc_editor::Editor::default(),
        winc_config::Config::default(),
    );
    // Without preview bitmaps, occlusion should not arm a background timer.
    app.set_occluded(true);
    assert_eq!(app.window.unseen_reclaim, UnseenReclaim::Visible);
    app.set_occluded(false);

    let pixels = Arc::new(Pixels {
        width: 2,
        height: 2,
        rgba: vec![255; 16],
    });
    let picture = Arc::new(Picture {
        width: 2,
        height: 2,
        format: "PNG",
        file_size: 16,
        source: Source::Raster(Pixels {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }),
        transparent: false,
        density: 1,
    });
    let image_path = PathBuf::from("demo.png");

    app.preview.pdf.rendered.insert(0, Arc::clone(&pixels));
    app.preview.pdf.thumbs.insert(0, Arc::clone(&pixels));
    app.preview.markdown.images.insert(
        image_path.clone(),
        crate::app::preview::markdown::ImageSlot::Ready {
            width: 2,
            height: 2,
            density: 1,
            picture: Some(Arc::clone(&picture)),
            pixels: vec![Arc::clone(&pixels)],
            drawing: Vec::new(),
        },
    );
    app.preview.picture_cache = Some(crate::app::preview::images::PictureCache {
        doc: DocumentId(1),
        picture,
        sharp: None,
        base: Some(Pixels {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }),
    });

    app.set_occluded(true);
    let deadline = match app.window.unseen_reclaim {
        UnseenReclaim::Pending(at) => at,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_eq!(
        app.unseen_reclaim_tick(deadline - Duration::from_secs(1)),
        Some(deadline)
    );
    assert!(!app.preview.pdf.rendered.is_empty());
    assert!(app.preview.picture_cache.is_some());

    // Becoming visible before the deadline cancels reclamation without dropping caches.
    app.set_occluded(false);
    assert_eq!(app.window.unseen_reclaim, UnseenReclaim::Visible);
    assert_eq!(
        app.unseen_reclaim_tick(deadline + Duration::from_secs(1)),
        None
    );
    assert!(!app.preview.pdf.rendered.is_empty());

    // Staying unseen past the deadline releases bitmaps while preserving Markdown slot dimensions.
    app.set_occluded(true);
    let deadline = match app.window.unseen_reclaim {
        UnseenReclaim::Pending(at) => at,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_eq!(app.unseen_reclaim_tick(deadline), None);
    assert_eq!(app.window.unseen_reclaim, UnseenReclaim::Reclaimed);
    assert!(app.preview.pdf.rendered.is_empty());
    assert!(app.preview.pdf.thumbs.is_empty());
    assert!(app.preview.picture_cache.is_none());
    assert!(matches!(
        app.preview.markdown.images.get(&image_path),
        Some(crate::app::preview::markdown::ImageSlot::Ready {
            width: 2,
            height: 2,
            picture: None,
            pixels,
            ..
        }) if pixels.is_empty()
    ));

    // Repeated occlusion events while already reclaimed do not re-arm the timer.
    app.set_occluded(true);
    assert_eq!(app.window.unseen_reclaim, UnseenReclaim::Reclaimed);
}
