//! 输入框的绘制：会换行的多行输入区、单行的输入条，以及插入点。

use super::*;

mod single;
mod image_reference;
mod page;
pub(super) use single::{draw_bar_field, draw_form_field};
pub(super) use crate::field::AreaWrap;
use crate::field::AreaBoundary as Boundary;

/// 多行输入框的行高（逻辑像素）。
pub(super) const AREA_LINE: f32 = 20.0;

/// 按界面字体折行。
pub(super) fn wrap_ui_area(
    app: &App,
    frame: &mut Frame<'_>,
    width: f32,
    field: &mut TextField,
    focused: bool,
) -> AreaWrap {
    wrap_area_field(app, frame, width, field, focused)
}

/// 把多行输入框 `field` 的文字按 `width` 折行，换行符开始新的一行；记下每个字素边界在哪一行、
/// 哪个位置（供点击、拖选和上下移动）。
pub(crate) fn wrap_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    width: f32,
    field: &mut TextField,
    focused: bool,
) -> AreaWrap {
    wrap_with_images(app, frame, width, field, focused, &[])
}

/// 【Winc 输入框】【图片折行】根据 app 字体与 frame 测量 field，按 width 和 focused 处理组字，返回 images 对应的原子折行布局。
pub(crate) fn wrap_with_images(
    app: &App, frame: &mut Frame<'_>, width: f32, field: &mut TextField, focused: bool,
    images: &[crate::app::agent::AttachedImage],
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
    let mut skip_until = 0;
    for ((start, grapheme), &w) in display.grapheme_indices(true).zip(&widths) {
        if start < skip_until { continue; }
        // 1. 【Winc 输入框】【图片折行】仅合并已附加图片，保留原始文本偏移和标签两侧的光标位置
        let token = (grapheme == "[" && !in_preedit(start+1))
            .then(|| images.iter().find(|img| !img.label.is_empty() && display[start..].starts_with(&img.label)
                && (pl == 0 || start >= caret+pl || start+img.label.len() <= caret)))
            .flatten();
        let (grapheme, w) = if let Some(img) = token {
            skip_until = start + img.label.len();
            opportunity = Some(all.len() - 1);
            (img.label.as_str(), image_reference::width(frame, app, &img.label).min(width))
        } else { (grapheme, w) };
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
        let found = all.get(all.partition_point(|b| b.pos < pos)).or(all.last());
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
    field.view.stops = stops;
    field.view.rows = rows;
    field.view.ends = ends;
    let end = display.len();
    AreaWrap {
        display,
        end,
        preedit_at: caret,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret: caret_at,
        display_boundaries: all,
        display_ends,
    }
}


fn wrap_display(
    widths: impl Iterator<Item = f32>,
    width: f32,
    mut view: Option<&mut FieldView>,
    display: String,
    (caret, pl, cursor): (usize, usize, Option<usize>),
    mut stable: impl FnMut(usize) -> bool,
) -> AreaWrap {
    let to_field = |pos: usize| if pos <= caret { pos } else { pos - pl };
    let in_preedit = |pos: usize| pos > caret && pos <= caret + pl;

    if let Some(view) = view.as_deref_mut() {
        view.stops.clear();
        view.rows.clear();
        view.ends.clear();
    }
    let (mut x, mut row) = (0.0, 0u32);
    let mut all = vec![Boundary { pos: 0, x, row }];
    // 每个显示行的起点（排版文字里的字节偏移）。
    let mut row_starts = vec![0];
    // 当前行中最近一个可折行的边界在 `all` 中的下标，以及上一个字素的最后一个字符。
    let mut opportunity: Option<usize> = None;
    let mut previous: Option<char> = None;
    'wrap: for ((start, grapheme), w) in display.grapheme_indices(true).zip(widths) {
        let end = start + grapheme.len();
        if grapheme == "\n" {
            row += 1;
            x = 0.0;
            row_starts.push(end);
            opportunity = None;
            previous = None;
            all.push(Boundary { pos: end, x, row });
            if stable(end) {
                break;
            }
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
            if !in_preedit(all[at].pos)
                && let Some(view) = view.as_deref_mut()
            {
                view.ends.push((row, to_field(all[at].pos), shift));
            }
            row += 1;
            row_starts.push(all[at].pos);
            for boundary in &mut all[at..] {
                boundary.x -= shift;
                boundary.row = row;
            }
            if stable(all[at].pos) {
                break 'wrap;
            }
            x -= shift;
            opportunity = None;
        }
        x += w;
        all.push(Boundary { pos: end, x, row });
    }
    let place = |pos: usize| {
        let found = all.get(all.partition_point(|b| b.pos < pos)).or(all.last());
        found.map_or((0, 0.0), |b| (b.row, b.x))
    };
    if let Some(view) = view {
        for boundary in all.iter().filter(|b| !in_preedit(b.pos)) {
            view.stops.push((to_field(boundary.pos), boundary.x));
            view.rows.push(boundary.row);
        }
    }
    AreaWrap {
        end: display.len(),
        display,
        preedit_at: caret,
        preedit: pl,
        row_starts,
        preedit_span: (place(caret), place(caret + pl)),
        caret: cursor.map(|at| place(caret + at)),
        display_boundaries: Vec::new(),
        display_ends: Vec::new(),
    }
}


/// 只计算达到显示上限之前的高度，不为不可见输入框建立字素坐标。
pub(super) fn area_rows(
    frame: &mut Frame<'_>,
    font: Font,
    width: f32,
    text: &str,
    limit: usize,
) -> usize {
    let mut count = 1;
    let mut x = 0.0;
    let mut opportunity = None;
    let mut previous = None;
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(1024);
        if end < rest.len() {
            end = rest
                .grapheme_indices(true)
                .find(|&(at, _)| at >= end)
                .map_or(rest.len(), |(at, _)| at);
        }
        let display = tabs_as_spaces(&rest[..end]);
        let widths = grapheme_widths(frame, font, &display);
        for (g, w) in display.graphemes(true).zip(widths) {
            if g == "\n" {
                count += 1;
                x = 0.0;
                opportunity = None;
                previous = None;
            } else {
                if previous
                    .is_some_and(|c| winc_core::wrap::can_break(c, g.chars().next().unwrap_or(' ')))
                {
                    opportunity = Some(x);
                }
                previous = g.chars().next_back();
                while x > 0.0 && x + w > width {
                    x -= opportunity.take().filter(|&at| at > 0.0).unwrap_or(x);
                    count += 1;
                }
                x += w;
            }
            if count >= limit {
                return limit;
            }
        }
        rest = &rest[end..];
    }
    count
}

/// 按界面字体和默认颜色绘制多行输入框。
pub(super) fn draw_ui_area(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    wrap: AreaWrap,
    placeholder: &str,
    focused: bool,
) -> Option<Rect> {
    draw_area_field(
        app,
        frame,
        area,
        field,
        &wrap,
        focused,
        (Font::ui(app.fonts.ui), placeholder, None),
    )
}

/// 字体、占位文字和按输入框字节偏移取色的函数。
pub(super) type AreaStyle<'a> = (Font, &'a str, Option<&'a dyn Fn(usize) -> Color>);

/// 在 `area` 里绘制多行输入框 `field`：选区、文字、组字的下划线和光标，`wrap` 是按 `area` 的
/// 宽度折好的行（见 [`wrap_area_field`]）。
///
/// 文字超出高度时纵向滚动，使光标所在的行始终可见。
///
/// 有焦点时返回光标的矩形，供输入法候选框定位。
pub(super) fn draw_area_field(
    app: &App,
    frame: &mut Frame<'_>,
    area: Rect,
    field: &mut TextField,
    wrap: &AreaWrap<impl crate::field::Starts>,
    focused: bool,
    (font, placeholder, colour): AreaStyle<'_>,
) -> Option<Rect> {
    let p = &*app.palette;
    let display = &wrap.display[..wrap.end];
    let row_starts = &wrap.row_starts;
    let pl = wrap.preedit;
    // 未组字时移动光标不改变折行，直接从字素边界取当前位置。
    let (pre_start, pre_end, caret) = if pl == 0 {
        let at = field.caret_place().unwrap_or_default();
        (at, at, Some(at))
    } else {
        (wrap.preedit_span.0, wrap.preedit_span.1, wrap.caret)
    };

    // 纵向滚动：光标或文字变了，光标（组字文字的末尾）所在的行露在区域里；都没变时保持
    // 滚轮设定的滚动量。滚动量不超出文字范围。
    let caret_row = caret.unwrap_or(pre_end).0;
    let visible = (area.h / AREA_LINE).floor().max(1.0) as u32;
    let last_row = wrap.lines() as u32 - 1;
    let follow = (field.caret(), wrap.display.len());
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
        top,
        line_height: AREA_LINE,
        measured: None,
        follow: Some(follow),
        wheeled: None,
        ..std::mem::take(&mut field.view)
    };
    let view = &field.view;
    let band = |row: u32| Rect::new(area.x, top + row as f32 * AREA_LINE, area.w, AREA_LINE);

    if display.is_empty() {
        let baseline = ui_baseline(app, band(0), font.size);
        frame.text(font, (area.x, baseline), placeholder, p.text_dim, area);
        // 光标与输入文字后的位置相同，位于文字起点，不向左越出文字区域。
        if focused {
            draw_field_caret(app, frame, p, area.x, band(0), area.inset(-3.0, 0.0));
        }
        return focused.then(|| Rect::new(area.x, area.y + 2.0, 2.0, 16.0));
    }

    // 选区：逐行绘制（有选区时没有组字，边界就是输入框里的位置）。边界按行排列，逐行向下计算。
    let first = (scroll / AREA_LINE).floor() as u32;
    let last = last_row.min(((scroll + area.h) / AREA_LINE).ceil() as u32);
    let (from, to) = field.selection();
    if from != to {
        let color = if focused {
            p.selection
        } else {
            p.selected_inactive
        };
        let mut start = view.rows.partition_point(|&row| row < first);
        for r in first..=last {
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

    // 文字：每个显示行一段，从这一行的起点到下一行的起点，去掉行尾的换行符。
    let color = if focused { p.text } else { p.text_muted };
    for r in first as usize..=last as usize {
        let start = row_starts.at(r)?;
        let end = row_starts.at(r + 1).unwrap_or(display.len());
        let segment = display[start..end].trim_end_matches('\n');
        let line = band(r as u32);
        if !segment.is_empty() && line.bottom() > area.y && line.y < area.bottom() {
            let baseline = ui_baseline(app, line, font.size);
            let Some(colour) = colour else {
                frame.text(font, (area.x, baseline), segment, color, area);
                continue;
            };
            let ink = |offset: usize| {
                let pos = start + offset;
                if pos < field.caret() {
                    colour(pos)
                } else if pos < field.caret() + pl {
                    p.text
                } else {
                    colour(pos - pl)
                }
            };
            let mut x = area.x;
            let mut begin = 0;
            let mut shade = ink(0);
            for (at, _) in segment.grapheme_indices(true).skip(1) {
                let next = ink(at);
                if next != shade {
                    x = frame.text_in(font, (x, baseline), segment, begin..at, shade, area);
                    begin = at;
                    shade = next;
                }
            }
            frame.text_in(
                font,
                (x, baseline),
                segment,
                begin..segment.len(),
                shade,
                area,
            );
        }
    }

    // 组字文字下面一道强调色的下划线（跨行时每行各绘制一段）。
    if pl > 0 {
        for r in pre_start.0.max(first)..=pre_end.0.min(last) {
            let x0 = if r == pre_start.0 { pre_start.1 } else { 0.0 };
            let x1 = if r == pre_end.0 { pre_end.1 } else { area.w };
            let line = band(r);
            let underline = Rect::new(area.x + x0, line.y + line.h / 2.0 + 8.0, x1 - x0, 1.0);
            frame.rect_clipped(underline, 0.0, p.accent, area);
        }
    }

    if let Some((row, x)) = caret.filter(|_| focused && from == to) {
        draw_field_caret(app, frame, p, area.x + x, band(row), area.inset(-3.0, 0.0));
    }
    let (row, x) = caret.unwrap_or(pre_end);
    focused.then(|| Rect::new(area.x + x, band(row).y + 2.0, 2.0, 16.0))
}

/// 输入光标的宽度（逻辑像素）。
const CARET_W: f32 = 1.5;

/// 绘制输入光标：在 `row` 内垂直居中，不超出 `clip`。
///
/// `x` 是字素边界的横坐标，光标以该边界为中线：两侧的字形都不被光标遮住。
fn draw_field_caret(app: &App, frame: &mut Frame<'_>, p: &Palette, x: f32, row: Rect, clip: Rect) {
    let x = (x - CARET_W / 2.0).min(clip.right() - CARET_W);
    let rect = Rect::new(x, row.y + (row.h - 16.0) / 2.0, CARET_W, 16.0);
    app.note_blink_rect(rect.intersect(clip));
    if app.blink.visible {
        frame.rect_clipped(rect, 0.0, p.caret, clip);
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
        end,
        preedit_at,
        preedit: pl,
        row_starts,
        preedit_span: (pre_start, pre_end),
        caret,
        display_boundaries,
        display_ends,
    } = wrap;
    let display = &display[..end.min(display.len())];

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
        top,
        line_height: AREA_LINE,
        measured: None,
        follow: Some(follow),
        wheeled: None,
        ..std::mem::take(&mut field.view)
    };
    let view = &field.view;
    let band = |row: u32| Rect::new(area.x, top + row as f32 * AREA_LINE, area.w, AREA_LINE);

    if display.is_empty() {
        ui_text(frame, app, area.x, band(0), placeholder, p.text_dim, area);
        // 光标与输入文字后的位置相同，位于文字起点，不向左越出文字区域。
        if focused {
            draw_field_caret(app, frame, p, area.x, band(0), area.inset(-3.0, 0.0));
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
                    let radius = if display
                        .get(a..b)
                        .is_some_and(crate::app::agent::composer_atoms::is_image_placeholder_label)
                    {
                        8.5
                    } else {
                        4.0
                    };
                    frame.rect_clipped(pill, radius, bd, area);
                    frame.rect_clipped(pill.inset(1.0, 1.0), radius - 1.0, hl.bg, area);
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
                if crate::app::agent::composer_atoms::is_image_placeholder_label(tinted) {
                    let span = Rect::new(area.x + x_at(ov_start), line.y, x_at(ov_end)-x_at(ov_start), line.h);
                    image_reference::draw(frame, app, span, tinted, hl.fg, area);
                } else {
                    ui_text(frame, app, area.x + x_at(ov_start), line, tinted, hl.fg, area);
                }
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

    if let Some((row, x)) = caret.filter(|_| focused && from == to) {
        draw_field_caret(app, frame, p, area.x + x, band(row), area.inset(-3.0, 0.0));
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
