//! 【终端】【图形协议】验证图像传输、显示、删除和响应。

use super::*;
use crate::Terminal;
use crate::protocol::Size;

#[test]
fn kitty_graphics_query_chunked_transmit_and_delete() {
    let mut term = Terminal::new(40, 10, 100);
    term.resize(Size {
        cols: 40,
        rows: 10,
        width: 320,
        height: 160,
    });

    // 1. Query: replies OK with image id and leaves cursor untouched.
    term.feed(b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\");
    assert_eq!(term.take_responses(), b"\x1b_Gi=31;OK\x1b\\");
    assert!(term.take_events().is_empty());
    assert_eq!(term.cursor(), (0, 0));

    // 2. Chunked transmit+display (2x2 RGBA = 16 bytes -> base64 split across 2 chunks).
    // Base64 of 16 zero bytes: "AAAAAAAAAAAAAAAAAAAAAA=="
    term.feed(b"\x1b_Ga=T,f=32,s=2,v=2,i=5,c=4,r=2,m=1;AAAAAAAAAA\x1b\\");
    assert!(term.take_events().is_empty());
    term.feed(b"\x1b_Gm=0;AAAAAAAAAAAA==\x1b\\after");
    assert_eq!(term.take_responses(), b"\x1b_Gi=5;OK\x1b\\");
    let events = term.take_events();
    assert_eq!(events.len(), 1);
    match &events[0] {
        Event::Graphics(GraphicsEvent::Transmit {
            id,
            format,
            width,
            height,
            data,
            placement: Some(p),
            ..
        }) => {
            assert_eq!(
                (*id, *format, *width, *height),
                (5, ImageFormat::Rgba, 2, 2)
            );
            assert_eq!(data.len(), 16);
            assert_eq!((p.line, p.col, p.cols, p.rows), (0, 0, 4, 2));
        }
        other => panic!("unexpected event: {other:?}"),
    }
    // Cursor advanced 1 row down (r=2 -> row 1) and 4 cols right, then printed "after".
    assert_eq!(term.cursor(), (1, 9));
    assert_eq!(term.line(1).trimmed(), "    after");

    // 3. Delete by id with free.
    term.feed(b"\x1b_Ga=d,d=I,i=5\x1b\\");
    assert_eq!(
        term.take_events(),
        [Event::Graphics(GraphicsEvent::Delete(ImageDelete::ById {
            id: 5,
            placement_id: 0,
            free: true,
        }))]
    );

    // 4. iTerm2 OSC 1337 inline image (BEL terminated) + normal OSC 0 continuity.
    term.feed(b"\x1b]1337;File=inline=0;width=4:AAAA\x07");
    assert!(term.take_events().is_empty());
    // Minimal 1x1 GIF89a header ("GIF89a\x01\x00\x01\x00" -> base64 "R0lGODlhAQABAA==")
    term.feed(b"\x1b]1337;File=inline=1;width=6;height=2:R0lGODlhAQABAA==\x07\x1b]0;ok\x07");
    let events = term.take_events();
    assert_eq!(events.len(), 2);
    match &events[0] {
        Event::Graphics(GraphicsEvent::Transmit {
            format: ImageFormat::Png,
            width: 1,
            height: 1,
            placement: Some(p),
            ..
        }) => {
            assert_eq!((p.cols, p.rows), (6, 2));
            assert!(p.fit_cells);
        }
        other => panic!("unexpected event: {other:?}"),
    }
    assert_eq!(events[1], Event::Title("ok".into()));
}

/// 临时文件介质只删除临时目录里名字合规的文件，带 `..` 的路径不得删到目录之外的文件。
#[test]
fn temp_medium_deletes_only_named_temp_files() {
    let dir = std::env::temp_dir().join(format!("winc-medium-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("tty-graphics-protocol")).unwrap();
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, b"keep").unwrap();
    let image = dir.join("x-tty-graphics-protocol.png");
    std::fs::write(&image, b"data").unwrap();

    let escape = dir
        .join("tty-graphics-protocol")
        .join("..")
        .join("victim.txt");
    let escape = escape.to_str().unwrap().as_bytes();
    assert!(read_medium_file(escape, 0, None, true).is_err());
    assert!(victim.exists());

    let named = image.to_str().unwrap().as_bytes();
    assert_eq!(read_medium_file(named, 0, None, true).unwrap(), b"data");
    assert!(!image.exists());

    std::fs::remove_dir_all(dir).unwrap();
}
