//! 【终端】【字符集群】绘制块光标字符与输入法组字。

use super::*;

/// 在格子 `at` 里按样式绘制 `cluster`，颜色统一用 `color`（块光标里的字）。
pub(in crate::view::terminal) fn draw_cluster(
    app: &App,
    frame: &mut Frame<'_>,
    cluster: &Cluster,
    at: Rect,
    color: Color,
    clip: Rect,
) {
    let attrs = cluster.style.attrs;
    if attrs.has(Attrs::HIDDEN) || draw_cell_graphic(frame, cluster.base, at, color, clip) {
        return;
    }
    let (cell, size) = (app.metrics.terminal_cell, app.fonts.terminal);
    let mut font = Font::new(TERMINAL_FONT, size);
    font.italic = attrs.has(Attrs::ITALIC);
    let cells = ((at.w / cell).round() as usize).max(1);
    let baseline = baseline_in(
        at,
        app.metrics.terminal.ascent,
        app.metrics.terminal.descent,
    );
    if let Some(unit) = sequence_prefix(&cluster.text)
        && frame.cell_sequence(size, (at.x, baseline), cell, cells, unit, color, clip)
    {
        return;
    }
    let text: String = std::iter::once(cluster.base)
        .chain(cluster.marks.iter().copied())
        .collect();
    if draw_shaped(
        frame,
        (font, cell),
        (at.x, baseline),
        &text,
        true,
        color,
        clip,
    )
    .is_some()
    {
        return;
    }
    frame.cell_char(
        font,
        (at.x, baseline),
        cell,
        cells,
        cluster.base,
        color,
        clip,
    );
    if attrs.has(Attrs::BOLD) {
        let x = at.x + 1.0 / frame.scale().max(1.0);
        frame.cell_char(font, (x, baseline), cell, cells, cluster.base, color, clip);
    }
    for &mark in &cluster.marks {
        draw_mark(
            frame,
            (font, cell),
            (Some((at.x, cells)), at.right(), baseline),
            mark,
            color,
            clip,
        );
    }
}

/// 返回组字文字的左边：从光标处 `x` 写到 `right` 外时整段左移。
///
/// 超过可用宽度时左端移出可见范围，保留正在输入的结尾。
pub(in crate::view::terminal) fn preedit_x(x: f32, text: &str, cell: f32, right: f32) -> f32 {
    let chars: Vec<char> = text.chars().collect();
    let cells = crate::view::editor::loose_cells(&chars, 1);
    x.min(right - cells.iter().sum::<usize>() as f32 * cell)
}

/// 输入法组字中的文字：绘制在 [`preedit_x`] 处，带强调色的下划线，遮住下面的格子；其中有
/// 输入法的光标时一并绘制，返回光标的横坐标。
pub(in crate::view::terminal) fn draw_preedit(
    app: &App,
    frame: &mut Frame<'_>,
    (x, y): (f32, f32),
    baseline: f32,
    clip: Rect,
) -> Option<f32> {
    let p = &*app.palette;
    let cell = app.metrics.terminal_cell;
    let preedit = app.preedit_at(Focus::Terminal);
    let chars: Vec<char> = preedit.chars().collect();
    let cells = crate::view::editor::loose_cells(&chars, 1);
    let width = cells.iter().sum::<usize>() as f32 * cell;
    frame.surface_clipped(
        Rect::new(x, y, width, app.fonts.terminal_line_height),
        0.0,
        p.terminal_bg,
        clip,
    );
    let mut px = x;
    let font = (Font::new(TERMINAL_FONT, app.fonts.terminal), cell);
    // emoji 序列随首字符整体绘制；`joined` 之前的字符已经绘制。
    let mut joined = 0;
    for (col, &width) in cells.iter().enumerate() {
        if col >= joined {
            let at = (px, baseline);
            let drawn = crate::view::editor::draw_grid_char;
            joined = col
                + drawn(
                    frame,
                    (font.0, cell, width as f32 * cell),
                    at,
                    (&chars, col),
                    p.terminal_preedit,
                    clip,
                );
        }
        px += width as f32 * cell;
    }
    frame.rect_clipped(
        Rect::new(x, baseline + 3.0, width, 1.0),
        0.0,
        p.accent,
        clip,
    );
    let at = crate::view::editor::preedit_cursor_x(app, preedit, &cells, x, cell)?;
    if app.blink.visible {
        let lh = app.fonts.terminal_line_height;
        let bar = Rect::new(at.round(), y + 1.0, 2.0, lh - 2.0);
        frame.rect_clipped(bar, 1.0, p.terminal_cursor, clip);
    }
    Some(at)
}
