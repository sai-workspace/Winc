//! 输入框的绘制：会换行的多行输入区、单行的输入条，以及插入点。

use super::*;

/// 多行输入框的行高（逻辑像素）。
pub(super) const AREA_LINE: f32 = 20.0;

/// 多行输入框（[`TextField::multiline`]）按宽度折好的行：[`wrap_area_field`] 排一次，框的高度
/// 按它的行数定，再交给 [`draw_area_field`] 绘制：一帧里只测量一次宽度、只做一次折行。
pub(super) struct AreaWrap {
    /// 排版用的文字：输入法组字中的文字插在光标处。
    display: String,
    /// 输入法组字文字插入点在 `field.text()` 中的字节偏移。
    preedit_at: usize,
    /// 组字中的文字的字节数。
    preedit: usize,
    /// 每个显示行的起点（`display` 里的字节偏移）。
    row_starts: Vec<usize>,
    /// 组字文字的起点和终点：（行，x）；没有组字时都是光标的位置。
    preedit_span: ((u32, f32), (u32, f32)),
    /// 光标的位置：（行，x）。组字时位于输入法在组字文字中的光标处，输入法要求隐藏时为 `None`。
    caret: Option<(u32, f32)>,
    /// `display` 坐标系下全部字素边界（含组字文字），用于 IME 组字期间稳定绘制内联高亮。
    display_boundaries: Vec<Boundary>,
    /// `display` 坐标系下各软折行行尾 `(行号, display字节偏移, 行尾x)`，避免折行末字符漏画高亮。
    display_ends: Vec<(u32, usize, f32)>,
    /// 每个字素边界的（输入框文字里的字节偏移，x），见 [`FieldView::stops`]。
    stops: Vec<(usize, f32)>,
    /// 每个边界在第几个显示行，见 [`FieldView::rows`]。
    rows: Vec<u32>,
    /// 因宽度不足而折行的各显示行的末尾，见 [`FieldView::ends`]。
    ends: Vec<(u32, usize, f32)>,
}

impl AreaWrap {
    /// 折行以后有几行。
    pub(super) fn lines(&self) -> usize {
        self.row_starts.len()
    }
}

/// 折行过程中的一个字素边界：`display` 中的字节偏移、x 坐标和所在的显示行。
struct Boundary {
    pos: usize,
    x: f32,
    row: u32,
}

/// 把多行输入框 `field` 的文字按 `width` 折行，换行符开始新的一行；记下每个字素边界在哪一行、
/// 哪个位置（供点击、拖选和上下移动）。
///
/// 一行放不下时在最近的可折行处折行，整个词移到下一行；一个词比一行还宽时从放不下的字素处
/// 折行。哪里可以折行与编辑区相同（[`winc_core::wrap::can_break`]）：`，。）` 不放在行首，`（`
/// 不留在行末。有焦点时输入法组字中的文字插在光标处一起折行。
pub(crate) fn wrap_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    width: f32,
    field: &mut TextField,
    focused: bool,
) -> AreaWrap {
    let preedit = if focused {
        app.ime.field_preedit.as_str()
    } else {
        ""
    };
    let caret = field.caret();
    let pl = preedit.len();
    // 排版用的文字：组字中的文字插在光标处。记下的边界都换回输入框文字里的位置。
    let display = {
        let text = tabs_as_spaces(field.text());
        format!("{}{preedit}{}", &text[..caret], &text[caret..])
    };
    let to_field = |pos: usize| if pos <= caret { pos } else { pos - pl };
    let in_preedit = |pos: usize| pos > caret && pos <= caret + pl;

    // 复用上一帧的三张表，不必每帧重新分配。
    let mut stops = std::mem::take(&mut field.view.stops);
    let mut rows = std::mem::take(&mut field.view.rows);
    let mut ends = std::mem::take(&mut field.view.ends);
    stops.clear();
    rows.clear();
    ends.clear();
    let (mut x, mut row) = (0.0, 0u32);
    let mut all = vec![Boundary { pos: 0, x, row }];
    let mut display_ends: Vec<(u32, usize, f32)> = Vec::new();
    // 每个显示行的起点（排版文字里的字节偏移）。
    let mut row_starts = vec![0];
    // 当前行中最近一个可折行的边界在 `all` 中的下标，以及上一个字素的最后一个字符。
    let mut opportunity: Option<usize> = None;
    let mut previous: Option<char> = None;
    let widths = grapheme_widths(frame, Font::ui(app.fonts.ui), &display);
    for ((start, grapheme), &w) in display.grapheme_indices(true).zip(&widths) {
        let end = start + grapheme.len();
        if grapheme == "\n" {
            row += 1;
            x = 0.0;
            row_starts.push(end);
            opportunity = None;
            previous = None;
            all.push(Boundary { pos: end, x, row });
            continue;
        }
        let first = grapheme.chars().next().unwrap_or(' ');
        if previous.is_some_and(|p| winc_core::wrap::can_break(p, first)) {
            opportunity = Some(all.len() - 1);
        }
        previous = grapheme.chars().next_back();
        // 放不下：从最近的可折行处起换到下一行；该行没有可折行处时只把这个字素换到下一行。
        // 折行处的边界归入下一行的开头，上一行末尾的位置另记在 `ends` 中。
        while x > 0.0 && x + w > width {
            let last = all.len() - 1;
            let at = opportunity.filter(|&i| all[i].x > 0.0).unwrap_or(last);
            let shift = all[at].x;
            display_ends.push((row, all[at].pos, shift));
            if !in_preedit(all[at].pos) {
                ends.push((row, to_field(all[at].pos), shift));
            }
            row += 1;
            row_starts.push(all[at].pos);
            for boundary in &mut all[at..] {
                boundary.x -= shift;
                boundary.row = row;
            }
            x -= shift;
            opportunity = None;
        }
        x += w;
        all.push(Boundary { pos: end, x, row });
    }
    // 组字文字的起点和终点；没有组字时两者都是光标的位置。
    let place = |pos: usize| {
        let found = all.iter().find(|b| b.pos >= pos).or(all.last());
        found.map_or((0, 0.0), |b| (b.row, b.x))
    };
    let (mut pre_start, mut pre_end) = (place(caret), place(caret + pl));
    // 光标位于折行处并显示在上一行末尾。
    if pl == 0
        && field.caret_upstream()
        && let Some(&(row, _, x)) = ends.iter().find(|&&(_, pos, _)| pos == caret)
    {
        (pre_start, pre_end) = ((row, x), (row, x));
    }
    let caret_at = match pl {
        0 => Some(pre_end),
        _ => app.preedit_cursor(preedit).map(|at| place(caret + at)),
    };
    for boundary in all.iter().filter(|b| !in_preedit(b.pos)) {
        stops.push((to_field(boundary.pos), boundary.x));
        rows.push(boundary.row);
    }
    AreaWrap {
        display,
        preedit_at: caret,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret: caret_at,
        display_boundaries: all,
        display_ends,
        stops,
        rows,
        ends,
    }
}

/// 多行输入框内单个语义片段的内联高亮样式（如 `@file`、`#skill`、`[图片 #N]`），
/// 不改变字符宽度，保证光标、选区与 IME 定位像素零偏移。
#[derive(Debug, Clone, Copy)]
pub(crate) struct FieldHighlight {
    /// 高亮起点（`field.text()` 中的 UTF-8 字节偏移）。
    pub(crate) start: usize,
    /// 高亮终点（`field.text()` 中的 UTF-8 字节偏移）。
    pub(crate) end: usize,
    /// 圆角底色。
    pub(crate) bg: Color,
    /// 可选 1px 圆角细描边颜色。
    pub(crate) border: Option<Color>,
    /// 覆盖的前景文字颜色。
    pub(crate) fg: Color,
}

/// 在 `area` 里绘制多行输入框 `field`：选区、文字、组字的下划线和光标，`wrap` 是按 `area` 的
/// 宽度折好的行（见 [`wrap_area_field`]）。
///
/// 文字超出高度时纵向滚动，使光标所在的行始终可见。
///
/// 有焦点时返回光标的矩形，供输入法候选框定位。
pub(crate) fn draw_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    wrap: AreaWrap,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    draw_area_field_highlighted(app, frame, area, field, wrap, placeholder, focused, &[])
}

/// 在 `area` 里绘制支持语义内联高亮（`@file`、`#skill` 等）的多行输入框 `field`。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 输入区绘制矩形
/// - `field`: 多行文本框状态
/// - `wrap`: 本帧已折行几何
/// - `placeholder`: 空输入时的占位提示
/// - `focused`: 是否持有键盘焦点
/// - `highlights`: 按 `start` 升序排列的无重叠高亮区间切片
///
/// 返回:
/// - 有焦点时返回光标矩形供 IME 候选窗定位
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_area_field_highlighted(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    wrap: AreaWrap,
    placeholder: &str,
    focused: bool,
    highlights: &[FieldHighlight],
) -> Option<Rect> {
    let p = &*app.palette;
    let AreaWrap {
        display,
        preedit_at,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret,
        display_boundaries,
        display_ends,
        stops,
        rows,
        ends,
    } = wrap;

    // 纵向滚动：光标或文字变了，光标（组字文字的末尾）所在的行露在区域里；都没变时保持
    // 滚轮设定的滚动量。滚动量不超出文字范围。
    let caret_row = pre_end.0;
    // 预留 0.01px 浮点容差，避免 `card.bottom() - pad - y` 产生如 `39.999996` 的微误差而被 `floor()` 误判少一行
    let visible = ((area.h + 0.01) / AREA_LINE).floor().max(1.0) as u32;
    let last_row = row_starts.len() as u32 - 1;
    let follow = (field.caret(), display.len());
    let mut scroll = field.view.scroll;
    if field.view.follow != Some(follow) {
        let caret_top = caret_row as f32 * AREA_LINE;
        if caret_top < scroll {
            scroll = caret_top;
        } else if caret_row >= visible
            && caret_top + AREA_LINE > scroll + visible as f32 * AREA_LINE
        {
            scroll = (caret_row + 1 - visible) as f32 * AREA_LINE;
        }
    }
    let max = (last_row + 1).saturating_sub(visible) as f32 * AREA_LINE;
    let scroll = scroll.clamp(0.0, max);
    let top = area.y - scroll;
    field.view = FieldView {
        area,
        origin: area.x,
        scroll,
        stops,
        rows,
        ends,
        top,
        line_height: AREA_LINE,
        measured: None,
        follow: Some(follow),
        wheeled: None,
    };
    let view = &field.view;
    let band = |row: u32| Rect::new(area.x, top + row as f32 * AREA_LINE, area.w, AREA_LINE);

    if display.is_empty() {
        ui_text(frame, app, area.x, band(0), placeholder, p.text_dim, area);
        // 光标与输入文字后的位置相同，位于文字起点，不向左越出文字区域。
        if focused && app.blink.visible {
            draw_field_caret(frame, p, area.x, band(0), area.inset(-3.0, 0.0));
        }
        return focused.then(|| Rect::new(area.x, area.y + 2.0, 2.0, 16.0));
    }

    // 1. 内联语义高亮圆角底色（支持 IME 组字与软折行，按 `display` 字素边界精确对齐）
    let display_highlights = remap_highlights_for_display(highlights, preedit_at, pl, display.len());
    if !display_highlights.is_empty() {
        let mut b_start = 0;
        for r in 0..=last_row {
            let b_end = b_start
                + display_boundaries[b_start..].partition_point(|b| b.row <= r);
            let in_row = &display_boundaries[b_start..b_end];
            b_start = b_end;
            let (Some(first), Some(last_b)) = (in_row.first(), in_row.last()) else {
                continue;
            };
            let line = band(r);
            if line.bottom() <= area.y || line.y >= area.bottom() {
                continue;
            }
            let (row_end_pos, row_end_x) = display_ends
                .iter()
                .find(|&&(er, _, _)| er == r)
                .map_or((last_b.pos, last_b.x), |&(_, pos, x)| (pos, x));
            let x_at = |pos: usize| {
                if pos >= row_end_pos {
                    row_end_x
                } else {
                    in_row
                        .iter()
                        .find(|b| b.pos >= pos)
                        .map_or(row_end_x, |b| b.x)
                }
            };
            for hl in &display_highlights {
                let (a, b) = (hl.start.max(first.pos), hl.end.min(row_end_pos));
                if a >= b {
                    continue;
                }
                let x0 = (area.x + x_at(a) - 2.0).max(area.x);
                let x1 = (area.x + x_at(b) + 2.0).min(area.right());
                let pill = Rect::new(x0, line.y + 1.5, (x1 - x0).max(4.0), AREA_LINE - 3.0);
                if let Some(bd) = hl.border {
                    frame.rect_clipped(pill, 4.0, bd, area);
                    frame.rect_clipped(pill.inset(1.0, 1.0), 3.0, hl.bg, area);
                } else {
                    frame.rect_clipped(pill, 4.0, hl.bg, area);
                }
            }
        }
    }

    // 2. 选区：逐行绘制（有选区时没有组字，边界就是输入框里的位置）。边界按行排列，逐行向下计算。
    let (from, to) = field.selection();
    if from != to {
        let color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        let mut start = 0;
        for r in 0..=last_row {
            let end = start + view.rows[start..].partition_point(|&row| row <= r);
            let in_row = &view.stops[start..end];
            start = end;
            let (Some(first), Some(last)) = (in_row.first(), in_row.last()) else {
                continue;
            };
            let (a, b) = (from.max(first.0), to.min(last.0));
            // 这一行里有选中的字，或者选区跨过了这一行末尾的换行符。
            let crosses_end = from <= last.0 && to > last.0;
            if a >= b && !crosses_end {
                continue;
            }
            let x_at = |pos: usize| in_row.iter().find(|s| s.0 >= pos).map_or(last.1, |s| s.1);
            // 选区跨过行尾时多绘制 6 逻辑像素，表示换行符也被选中。
            let tail = if to > last.0 { 6.0 } else { 0.0 };
            let (x0, x1) = (area.x + x_at(a), area.x + x_at(b) + tail);
            let rect = Rect::new(x0, band(r).y + 1.0, (x1 - x0).max(2.0), AREA_LINE - 2.0);
            frame.rect_clipped(rect, 3.0, color, area);
        }
    }

    // 3. 文字：每个显示行一段；存在内联高亮时按 `display` 字素边界坐标分段着色，确保光标与组字像素零偏移。
    let color = if focused { p.text } else { p.text_muted };
    let mut b_cursor = 0;
    for (r, &start) in row_starts.iter().enumerate() {
        let row_u32 = r as u32;
        let b_end = b_cursor
            + display_boundaries[b_cursor..].partition_point(|b| b.row <= row_u32);
        let in_row = &display_boundaries[b_cursor..b_end];
        b_cursor = b_end;

        let end = row_starts.get(r + 1).copied().unwrap_or(display.len());
        let segment = display[start..end].trim_end_matches('\n');
        let line = band(row_u32);
        if line.bottom() <= area.y || line.y >= area.bottom() {
            continue;
        }
        if display_highlights.is_empty() {
            ui_text(frame, app, area.x, line, segment, color, area);
            continue;
        }
        let seg_end = start + segment.len();
        let (row_end_pos, row_end_x) = display_ends
            .iter()
            .find(|&&(er, _, _)| er == row_u32)
            .map_or_else(
                || in_row.last().map_or((seg_end, 0.0), |b| (b.pos, b.x)),
                |&(_, pos, x)| (pos, x),
            );
        let x_at = |pos: usize| {
            if pos >= row_end_pos {
                row_end_x
            } else {
                in_row
                    .iter()
                    .find(|b| b.pos >= pos)
                    .map_or(row_end_x, |b| b.x)
            }
        };
        let mut cursor = start;
        for hl in &display_highlights {
            let ov_start = hl.start.max(cursor);
            let ov_end = hl.end.min(seg_end);
            if ov_start >= ov_end {
                continue;
            }
            if cursor < ov_start && display.is_char_boundary(cursor) && display.is_char_boundary(ov_start) {
                let plain = &display[cursor..ov_start];
                ui_text(frame, app, area.x + x_at(cursor), line, plain, color, area);
            }
            if display.is_char_boundary(ov_start) && display.is_char_boundary(ov_end) {
                let tinted = &display[ov_start..ov_end];
                ui_text(frame, app, area.x + x_at(ov_start), line, tinted, hl.fg, area);
            }
            cursor = ov_end;
        }
        if cursor < seg_end && display.is_char_boundary(cursor) && display.is_char_boundary(seg_end) {
            let tail = &display[cursor..seg_end];
            ui_text(frame, app, area.x + x_at(cursor), line, tail, color, area);
        }
    }

    // 组字文字下面一道强调色的下划线（跨行时每行各绘制一段）。
    if pl > 0 {
        for r in pre_start.0..=pre_end.0 {
            let x0 = if r == pre_start.0 { pre_start.1 } else { 0.0 };
            let x1 = if r == pre_end.0 { pre_end.1 } else { area.w };
            let line = band(r);
            let underline = Rect::new(area.x + x0, line.y + line.h / 2.0 + 8.0, x1 - x0, 1.0);
            frame.rect_clipped(underline, 0.0, p.accent, area);
        }
    }

    if let Some((row, x)) = caret.filter(|_| focused && app.blink.visible && from == to) {
        draw_field_caret(frame, p, area.x + x, band(row), area.inset(-3.0, 0.0));
    }
    let (row, x) = caret.unwrap_or(pre_end);
    focused.then(|| Rect::new(area.x + x, band(row).y + 2.0, 2.0, 16.0))
}

/// 将 `field.text()` 字节坐标系下的内联高亮映射至包含 IME 组字文本的 `display` 字节坐标系。
///
/// 参数:
/// - `highlights`: 按 `start` 升序排列的原始无重叠高亮切片（`field.text()` 字节偏移）
/// - `preedit_at`: IME 组字插入点在 `field.text()` 中的字节偏移
/// - `preedit_len`: IME 组字文本字节数（`0` 表示未处于组字状态）
/// - `display_len`: 拼接后 `display` 字符串的总字节数
///
/// 返回:
/// - 映射到 `display` 字节坐标系后的有序无重叠高亮向量
fn remap_highlights_for_display(
    highlights: &[FieldHighlight],
    preedit_at: usize,
    preedit_len: usize,
    display_len: usize,
) -> Vec<FieldHighlight> {
    if highlights.is_empty() {
        return Vec::new();
    }
    if preedit_len == 0 {
        return highlights
            .iter()
            .copied()
            .filter_map(|mut hl| {
                hl.end = hl.end.min(display_len);
                (hl.start < hl.end).then_some(hl)
            })
            .collect();
    }
    let mut mapped = Vec::with_capacity(highlights.len() + 1);
    for &hl in highlights {
        if hl.start >= hl.end {
            continue;
        }
        // 1. 位于组字插入点左侧的高亮字节区间不变
        if hl.end <= preedit_at {
            let end = hl.end.min(display_len);
            if hl.start < end {
                mapped.push(FieldHighlight { end, ..hl });
            }
        // 2. 位于组字插入点右侧的高亮整体后移 `preedit_len` 字节
        } else if hl.start >= preedit_at {
            let start = (hl.start + preedit_len).min(display_len);
            let end = (hl.end + preedit_len).min(display_len);
            if start < end {
                mapped.push(FieldHighlight { start, end, ..hl });
            }
        // 3. 光标落在高亮内部组字时跳过组字片段，保留两侧原令牌着色
        } else {
            let left_end = preedit_at.min(display_len);
            if hl.start < left_end {
                mapped.push(FieldHighlight {
                    start: hl.start,
                    end: left_end,
                    ..hl
                });
            }
            let right_start = (preedit_at + preedit_len).min(display_len);
            let right_end = (hl.end + preedit_len).min(display_len);
            if right_start < right_end {
                mapped.push(FieldHighlight {
                    start: right_start,
                    end: right_end,
                    ..hl
                });
            }
        }
    }
    mapped
}

/// 输入光标的宽度（逻辑像素）。
const CARET_W: f32 = 1.5;

/// 绘制输入光标：在 `row` 内垂直居中，不超出 `clip`。
///
/// `x` 是字素边界的横坐标，光标以该边界为中线：两侧的字形都不被光标遮住。
fn draw_field_caret(frame: &mut Frame<'_>, p: &Palette, x: f32, row: Rect, clip: Rect) {
    let x = (x - CARET_W / 2.0).min(clip.right() - CARET_W);
    frame.rect_clipped(
        Rect::new(x, row.y + (row.h - 16.0) / 2.0, CARET_W, 16.0),
        0.0,
        p.caret,
        clip,
    );
}

/// 遮盖输入框中一个圆点占的宽度（逻辑像素）。
const MASK_W: f32 = 10.0;
/// 遮盖输入框中圆点的直径（逻辑像素）：不随字体变化，圆点大小在各平台上一致。
const MASK_DOT: f32 = 6.0;

/// 从 `x` 起绘制 `count` 个圆点，返回末尾的横坐标。
fn draw_mask(frame: &mut Frame<'_>, x: f32, area: Rect, count: usize, color: Color) -> f32 {
    let y = area.y + (area.h - MASK_DOT) / 2.0;
    for i in 0..count {
        let dot_x = x + i as f32 * MASK_W + (MASK_W - MASK_DOT) / 2.0;
        let dot = Rect::new(dot_x, y, MASK_DOT, MASK_DOT);
        frame.rect_clipped(dot, MASK_DOT / 2.0, color, area);
    }
    x + count as f32 * MASK_W
}

/// 绘制浮动条中的一个输入框：选区、文本、输入法组字和光标。
///
/// 文本比 `area` 宽时横向滚动，使光标始终可见。同时把本次绘制的几何信息写入 `field.view`，
/// 供点击和拖选时使用。失去焦点时文字变淡并保留非活动选区。
///
/// 有焦点时返回光标的矩形，供输入法候选框定位。
pub(super) fn draw_bar_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    draw_single_line_field(app, frame, area, field, placeholder, focused, true)
}

/// 绘制表单中的一个单行输入框：选区、文本、输入法组字和光标。
///
/// 复用单行输入框的测量、横向滚动、组字与光标逻辑，但失去焦点时不绘制选区，且已有取值
/// 保持正文文字颜色，仅空输入框以淡色显示占位文字。
pub(super) fn draw_form_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    draw_single_line_field(app, frame, area, field, placeholder, focused, false)
}

fn draw_single_line_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    placeholder: &str,
    focused: bool,
    dim_unfocused: bool,
) -> Option<Rect> {
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui);
    let put = |frame: &mut Frame<'_>, x: f32, text: &str, color: Color| {
        ui_text(frame, app, x, area, text, color, area)
    };
    let preedit = if focused {
        app.ime.field_preedit.as_str()
    } else {
        ""
    };
    // 遮盖输入框把每个字素绘制为一个圆点，输入法组字中的文本同样遮盖。
    let masked = field.is_masked();
    let count = |text: &str| text.graphemes(true).count();

    // 记录每个字素簇（grapheme）边界相对文本起点的 x 偏移（逻辑像素）。文字和字号都没变时沿用
    // 上一帧量好的结果（`FieldView::measured`）：输入框每帧都画，文字很长时测量是主要开销。
    let mut stops = std::mem::take(&mut field.view.stops);
    let size = font.size;
    let fresh = field
        .view
        .measured
        .as_ref()
        .is_some_and(|(text, at)| text == field.text() && *at == size);
    if !fresh || stops.is_empty() {
        stops.clear();
        let mut width = 0.0;
        stops.push((0, 0.0));
        let widths = match masked {
            true => Vec::new(),
            false => grapheme_widths(frame, font, &tabs_as_spaces(field.text())),
        };
        for (k, (start, grapheme)) in field.text().grapheme_indices(true).enumerate() {
            width += widths.get(k).copied().unwrap_or(MASK_W);
            stops.push((start + grapheme.len(), width));
        }
        field.view.measured = Some((field.text().to_owned(), size));
    }
    let width = stops.last().map_or(0.0, |&(_, x)| x);

    // 仅当光标（连同输入法组字中的文本）超出可见范围时才横向滚动；文本变短时滚动量相应回收。
    let caret_x = stops[stops.partition_point(|&(pos, _)| pos < field.caret())].1;
    let preedit_w = if masked {
        count(preedit) as f32 * MASK_W
    } else {
        frame.measure(font, preedit)
    };
    let room = area.w - 4.0;
    let mut scroll = field.view.scroll;
    // 滚轮滚动之后，光标和文字都未变化时不跟随光标。
    let here = (field.caret(), field.text().len());
    let wheeled = field
        .view
        .wheeled
        .filter(|&at| at == here && preedit.is_empty());

    if wheeled.is_none() {
        if caret_x + preedit_w - scroll > room {
            scroll = caret_x + preedit_w - room;
        }
        scroll = scroll.min(caret_x);
    }

    scroll = scroll.min((width + preedit_w - room).max(0.0)).max(0.0);
    let origin = area.x - scroll;
    field.view = FieldView {
        area,
        origin,
        scroll,
        stops,
        measured: field.view.measured.take(),
        wheeled,
        ..FieldView::default()
    };

    let text = tabs_as_spaces(field.text());
    let text = text.as_ref();
    let caret_rect = |x: f32| Rect::new(x, area.y + (area.h - 16.0) / 2.0, 2.0, 16.0);

    if text.is_empty() && preedit.is_empty() {
        let shown = fit(frame, placeholder, app.fonts.ui, area.w, false);
        ui_text(frame, app, area.x, area, &shown, p.text_dim, area);

        // 没有文本时，光标绘制在占位文本左侧，不覆盖占位文本的第一个字符。
        if focused && app.blink.visible {
            draw_field_caret(frame, p, area.x - 3.0, area, area.inset(-3.0, 0.0));
        }

        return focused.then(|| caret_rect(area.x));
    }

    let (from, to) = field.selection();

    if from != to && (focused || dim_unfocused) {
        let (x0, x1) = (origin + field.view.x_of(from), origin + field.view.x_of(to));
        let rect = Rect::new(x0, area.y + (area.h - 20.0) / 2.0, x1 - x0, 20.0);
        let color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        frame.rect_clipped(rect, 3.0, color, area);
    }

    // 输入法组字中的文本插在光标处，绘制在光标前后两段文本之间。
    let color = if focused || !dim_unfocused {
        p.text
    } else {
        p.text_muted
    };
    let (before, after) = text.split_at(field.caret());
    let mut x = if masked {
        draw_mask(frame, origin, area, count(before), color)
    } else {
        put(frame, origin, before, color)
    };

    // 光标：组字时位于输入法在组字文字中的光标处，输入法要求隐藏时不显示。
    let mut caret = Some(x);
    if !preedit.is_empty() {
        let start = x;
        x = if masked {
            draw_mask(frame, x, area, count(preedit), p.text)
        } else {
            put(frame, x, preedit, p.text)
        };
        let underline = Rect::new(start, area.y + area.h / 2.0 + 8.0, x - start, 1.0);
        frame.rect_clipped(underline, 0.0, p.accent, area);
        caret = app.preedit_cursor(preedit).map(|at| {
            let head = &preedit[..at];
            match masked {
                true => start + count(head) as f32 * MASK_W,
                false => start + frame.measure(font, head),
            }
        });
    }

    if masked {
        draw_mask(frame, x, area, count(after), color);
    } else {
        put(frame, x, after, color);
    }

    // 有选区时不显示光标，选区本身已指示位置。
    if let Some(caret) = caret.filter(|_| focused && app.blink.visible && from == to) {
        draw_field_caret(frame, p, caret, area, area.inset(-3.0, 0.0));
    }

    focused.then(|| caret_rect(caret.unwrap_or(x)))
}

/// 返回绘制用的文字：制表符换成空格。两者都占一个字节，字素边界的字节偏移不变。
fn tabs_as_spaces(text: &str) -> std::borrow::Cow<'_, str> {
    match text.contains('\t') {
        true => text.replace('\t', " ").into(),
        false => text.into(),
    }
}

/// 返回 `text` 中每个字素按字体 `font` 绘制时所占的宽度（逻辑像素），换行符为 0。
///
/// 界面文字整行排版，有字距调整和连字：单独量每个字素再相加，会与绘制出的位置错开。每段（两个
/// 换行符之间）各按一行排版。
fn grapheme_widths(frame: &mut Frame<'_>, font: Font, text: &str) -> Vec<f32> {
    let mut widths = Vec::new();
    for (k, paragraph) in text.split('\n').enumerate() {
        if k > 0 {
            widths.push(0.0);
        }
        let chars: Vec<char> = paragraph.chars().collect();
        let advances = frame.advances(font, &chars);
        let mut at = 0;
        for grapheme in paragraph.graphemes(true) {
            let n = grapheme.chars().count();
            widths.push(advances[at..at + n].iter().sum());
            at += n;
        }
    }
    widths
}
