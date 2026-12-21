//! 【终端】【字符借格】验证私有区图标向右侧空格借宽的边界。

use super::*;
use winc_pty::Style;

fn paint(bg: Option<Color>) -> Paint {
    Paint {
        fg: Color::hex(0xffffff),
        shape: Color::hex(0xffffff),
        bg,
    }
}

#[test]
fn pua_icons_borrow_only_compatible_trailing_space() {
    let icon = '\u{f179}'; // Nerd Font Apple icon
    let style = Style::default();
    let seg = |start, end, text, style| Segment {
        start,
        end,
        text,
        style,
    };

    // 1. Same segment with trailing space -> borrows 1 cell.
    let parts = [seg(0, 2, "\u{f179} ", style)];
    let styles = [paint(None)];
    assert_eq!(
        spare_cell(icon, 1, 0, 0, " ", &parts, &styles, &[], 10.0, 100.0),
        1
    );

    // 2. Non-space next char -> does not borrow.
    let parts_tight = [seg(0, 2, "\u{f179}a", style)];
    assert_eq!(
        spare_cell(icon, 1, 0, 0, "a", &parts_tight, &styles, &[], 10.0, 100.0),
        0
    );

    // 3. Next segment starts with space & same bg -> borrows; different bg -> does not.
    let parts_split = [seg(0, 1, "\u{f179}", style), seg(1, 2, " ", style)];
    assert_eq!(
        spare_cell(
            icon,
            1,
            0,
            0,
            "",
            &parts_split,
            &[paint(None), paint(None)],
            &[],
            10.0,
            100.0,
        ),
        1
    );
    assert_eq!(
        spare_cell(
            icon,
            1,
            0,
            0,
            "",
            &parts_split,
            &[paint(None), paint(Some(Color::hex(0x222222)))],
            &[],
            10.0,
            100.0,
        ),
        0
    );

    // 4. Selection mark boundary between col 0 and col 1 -> does not borrow.
    let mark = [(1, 2, Color::hex(0x336699))];
    assert_eq!(
        spare_cell(icon, 1, 0, 0, " ", &parts, &styles, &mark, 10.0, 100.0),
        0
    );

    // 5. Powerline shape and last column of row -> do not borrow.
    assert_eq!(
        spare_cell('\u{e0b0}', 1, 0, 0, " ", &parts, &styles, &[], 10.0, 100.0),
        0
    );
    assert_eq!(
        spare_cell(icon, 1, 0, 0, " ", &parts, &styles, &[], 10.0, 10.0),
        0
    );
}
