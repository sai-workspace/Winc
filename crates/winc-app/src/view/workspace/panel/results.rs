//! 搜索结果的列表、文件行和匹配文本。

use super::*;

/// 绘制结果列表：每个文件一行（箭头、图标、文件名、所在目录、匹配数），其下每处匹配一行；以树形
/// 显示时文件排在各级目录下面，不写所在目录。
pub(super) fn draw_results(app: &mut App, frame: &mut Frame<'_>, parts: &PanelParts) {
    let area = parts.results;
    app.hits.search_open_folder = None;
    if app.editor.workspace.is_none() && app.panels.global.query.text().is_empty() {
        let hovered = app.pointer.hover == Hover::Panel(PanelButton::OpenFolder);
        app.hits.search_open_folder =
            no_folder::draw_open_folder(app, frame, (area, sidebar_span(app)), hovered);
        return;
    }
    if app.no_search_results() && app.panels.global.engine.remote_failed() {
        draw_empty_state(
            app,
            frame,
            (area, sidebar_span(app)),
            t!("workspace-search-remote-failed"),
            Some(t!("workspace-search-remote-failed-hint")),
        );
        return;
    }
    if app.no_search_results() {
        draw_empty_state(
            app,
            frame,
            (area, sidebar_span(app)),
            t!("workspace-search-no-results"),
            Some(match &app.panels.global {
                _ if app.editor.workspace.is_none() => {
                    t!("workspace-search-no-results-hint-no-folder")
                }
                g if g.open_only => t!("workspace-search-no-results-hint-open"),
                g if g.include_ignored => t!("workspace-search-no-results-hint"),
                _ => t!("workspace-search-no-results-hint-ignored"),
            }),
        );
        return;
    }
    let animate = app.animate_tree_labels();
    app.panels.global.names.begin_frame(animate);
    let scroll = drawn_scroll(app.panels.global.scroll);
    let rows = app.panels.global.rows().len();
    let replace_open = app.panels.global.replace_open;
    // 行号一栏按结果里最大的行号定宽（各文件的匹配按行号排序，最后一处就是最大的），滚动、
    // 悬停时都不变。
    let last_line = app
        .panels
        .global
        .engine
        .results
        .iter()
        .filter_map(|f| f.matches.last())
        .map(|m| m.line + 1)
        .max()
        .unwrap_or(1);
    let digit = frame.measure(Font::ui(app.fonts.ui_small), "0");
    let cx = ResultContext {
        area,
        selected: app
            .panels
            .global
            .selected_row()
            .map(|i| app.panels.global.rows()[i]),
        focused: app.focus == Focus::Results,
        replace_open,
        replacement: replace_open && app.panels.global.preview().is_some(),
        digit,
        numbers: digit * last_line.to_string().len() as f32,
    };

    // 文件正在折叠或展开时按动画中的结果行绘制：匹配行位置不变，只显示已露出的部分，
    // 其下方的行随之上下移动。动画时长很短，期间不显示悬停。
    let shared = &*app;
    if let Some(motion) = &shared.panels.global.motion {
        let (block, hidden) = (motion.block(), motion.hidden());
        for (v, &kind) in motion.rows.iter().enumerate() {
            let (row, clip) = crate::layout::tree_row_slot(area, scroll, v, Some(block), hidden);
            let clip = clip.intersect(area);
            if clip.h <= 0.0 || row.bottom() < area.y || row.y > area.bottom() {
                continue;
            }
            frame.within(clip, |frame| {
                draw_result_row(shared, frame, &cx, None, kind, row)
            });
        }
    } else {
        let first = (scroll / TREE_ROW).floor().max(0.0) as usize;
        let visible = (area.h / TREE_ROW).ceil() as usize + 1;
        for index in first..(first + visible).min(rows) {
            let row = shared.result_row_rect(index);
            let kind = shared.panels.global.rows()[index];
            draw_result_row(shared, frame, &cx, Some(index), kind, row);
        }
    }

    app.panels.global.names.end_frame();

    let content = (rows as f32 + 1.0) * TREE_ROW;
    draw_scrollbar(app, frame, ScrollArea::Panel, 0, area, scroll, content);
}

/// 结果列表中各行共用的绘制参数。
struct ResultContext {
    /// 结果列表区域，各行均裁剪在该区域内。
    area: Rect,
    /// 选中的结果行。
    selected: Option<ResultRow>,
    /// 焦点是否在结果列表上。
    focused: bool,
    /// 替换行是否展开；展开时悬停的行多显示一个「替换」按钮。
    replace_open: bool,
    /// 匹配行是否显示替换后的文本。
    replacement: bool,
    /// 单个数字的宽度（逻辑像素）。
    digit: f32,
    /// 行号列的宽度（逻辑像素），见 [`RowEnd::numbers`]。
    numbers: f32,
}

/// 绘制一个结果行：底色、内容，以及悬停或选中时右端浮出的按钮。
///
/// `index` 为该行在当前结果行中的序号，用于判断悬停；
/// 绘制折叠动画中的行时传 `None`，不显示悬停。
fn draw_result_row(
    app: &App,
    frame: &mut Frame<'_>,
    cx: &ResultContext,
    index: Option<usize>,
    kind: ResultRow,
    row: Rect,
) {
    let p = &*app.palette;
    let area = cx.area;
    let is_selected = cx.selected == Some(kind);
    let hovered = index.is_some_and(
        |index| matches!(app.pointer.hover, Hover::Result(i) | Hover::RowAction(i, _) if i == index),
    );
    let pill = Rect::new(row.x + 8.0, row.y + 1.0, row.w - 16.0, row.h - 2.0);

    let background = row_color(p, is_selected, cx.focused, hovered);
    if let Some(color) = background {
        frame.rect_clipped(pill, RADIUS_ROW, color, area);
    }

    // 写全名的那一行：按钮跟在全名之后，随名字展开滑出；名字在按钮之前截断，不用遮盖。
    let overflow = index.and_then(|i| app.panels.global.overflow.filter(|o| o.index == i));
    let (replace_rect, dismiss_rect) = row_actions(row, cx.replace_open);
    let end = RowEnd {
        slot: dismiss_rect,
        pad: (dismiss_rect.w - cx.digit) / 2.0,
        numbers: cx.numbers,
        covered: background.is_some(),
    };

    let moved = match (overflow, kind) {
        (Some(o), ResultRow::File(f)) => Some(moved_back(o.actions, actions_lag(app, frame, f))),
        _ => None,
    };
    // 以树形显示时按所在的层缩进：箭头、图标和文字一起右移，右端的计数、按钮不动。
    tree::draw_guides(app, frame, kind, row, area);
    let shift = tree::shift(app, kind);
    let content = Rect::new(row.x + shift, row.y, row.w - shift, row.h);
    match kind {
        ResultRow::Dir(d) => tree::draw_dir_row(app, frame, content, area, d, &end),
        ResultRow::File(f) => draw_file_row(app, frame, content, area, f, (&end, moved)),
        ResultRow::Match(f, m) => {
            draw_match_row(app, frame, content, area, (f, m), &end, cx.replacement);
        }
    }

    // 悬停或选中时，按钮浮现在右端匹配数、行号所在的位置：先用该行底色遮盖下方文本，
    // 遮盖区左侧带一段渐隐，再绘制按钮。
    let (replace_rect, dismiss_rect) = moved.unwrap_or((replace_rect, dismiss_rect));
    if let Some(background) = background {
        let left = replace_rect.map_or(dismiss_rect.x, |r| r.x) - 4.0;
        if moved.is_none() {
            let solid = over(p.sidebar_bg, background);
            let cover = Rect::new(left, pill.y, pill.right() - left, pill.h);
            let r = RADIUS_ROW;
            if app.has_wallpaper() {
                frame.surface_clipped(cover, 0.0, solid, area);
            } else {
                frame.rect_clipped(cover, [0.0, r, r, 0.0], solid, area);
            }
            fade(
                app,
                frame,
                Rect::new(left - COVER_FADE, pill.y, COVER_FADE, pill.h),
                solid,
                false,
            );
        }

        let hover_on =
            |action| index.is_some_and(|i| app.pointer.hover == Hover::RowAction(i, action));

        if let Some(rect) = replace_rect {
            draw_button(frame, p, rect, area, hover_on(RowAction::Replace), false);

            icons::replace_one(frame, center(rect), p.text_muted, area);
        }

        draw_button(
            frame,
            p,
            dismiss_rect,
            area,
            hover_on(RowAction::Dismiss),
            false,
        );

        icons::close(frame, center(dismiss_rect), 6.5, p.text_muted, area);
    }
}

/// 绘制第 `f` 个文件的结果行：箭头、文件图标、文件名、淡色的所在目录，右端是匹配数
/// （悬停时换成按钮）。
fn draw_file_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    f: usize,
    (end, moved): (&RowEnd, Option<(Option<Rect>, Rect)>),
) {
    let p = &*app.palette;
    let file = &app.panels.global.engine.results[f];
    let collapsed = app.panels.global.collapsed.contains(&file.path);
    let cy = icon_center_y(app, row, app.fonts.ui);
    // 折叠、展开途中，箭头按匹配行露出的比例旋转。
    let turned = match &app.panels.global.motion {
        Some(m) if m.rows.get(m.parent) == Some(&ResultRow::File(f)) => m.turned(),
        _ => f32::from(u8::from(!collapsed)),
    };
    let angle = turned * FRAC_PI_2;
    let chevron = (row.x + PANEL_CHEVRON, cy);
    icons::chevron_turned(frame, chevron, 6.0, angle, p.text_dim, clip);

    let Some(text) = file_text(app, f) else {
        return;
    };
    draw_file_icon(frame, p, (row.x + PANEL_LEFT, cy), text.name, clip);
    let x = row.x + PANEL_TEXT;

    // 右端的匹配数绘制为与按钮同高的胶囊；文字的右边界按胶囊计算，悬停时保持不变。
    let badge_x = tree::draw_count(app, frame, file.matches.len(), end, clip);

    // 写全名：完整绘制，按展开到的宽度露出，在跟过来的按钮之前截断。
    if let Some((replace, dismiss)) = moved {
        let full = text_width(app, frame, &text);
        let shown = sync_name(app, f, &text, true, full).map_or(full, |v| v.width);
        let first = replace.unwrap_or(dismiss);
        let right = (x + shown).min(first.x - 4.0);
        let reveal = Rect::new(clip.x, clip.y, (right - clip.x).max(0.0), clip.h).intersect(clip);
        draw_text(app, frame, (x, row), &text, reveal);
        return;
    }

    let right = badge_x - end.pad;
    let name_max = (right - x).max(0.0);
    let name = ellipsize(frame, text.name, app.fonts.ui, name_max);
    let mut end_x = ui_text(frame, app, x, row, &name, p.text, clip);

    // 所在目录跟在文件名之后，放不下时从中间截短，仍放不下则不绘制。非 UTF-8 的文件不能替换，
    // 此处改为显示说明。
    let note_max = right - end_x - 8.0;
    if !text.note.is_empty() && note_max > 24.0 {
        let note = ellipsize(frame, text.note, app.fonts.ui_small, note_max);
        end_x = ui_text_small(frame, app, end_x + 8.0, row, &note, text.color, clip);
    }
    sync_name(app, f, &text, false, end_x - x);
}

/// 绘制第 `f` 个文件的第 `m` 处匹配的结果行：一小段原文，其中匹配的文本带底色；
/// 展开替换（`replacing`）时，匹配的文本被划掉，其后紧跟替换后的文本。
///
/// 右端是行号（悬停时换成按钮）。展开替换时调用方先用 `GlobalSearch::preview` 更新替换预览，
/// 这里只读缓存好的那份。
fn draw_match_row(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    (f, m): (usize, usize),
    end: &RowEnd,
    replacing: bool,
) {
    let p = &*app.palette;
    let found = &app.panels.global.engine.results[f].matches[m];
    // 右端的行号（不用打开就知道在哪一行）在定宽的一栏里右对齐，末位和文件行匹配数的末位
    // 对齐；文本让出整栏，行号几位都不影响文本。
    let numbers_right = end.slot.right() - end.pad;
    if !end.covered {
        let number = (found.line + 1).to_string();
        let size = app.fonts.ui_small;
        let x = numbers_right - frame.measure(Font::ui(size), &number);
        caps_label(frame, app, size, (x, end.slot), &number, p.text_muted, clip);
    }
    let right = numbers_right - end.numbers - end.pad;
    let (preview, highlight) = (found.preview.as_str(), found.highlight.clone());
    let replaced = if replacing {
        app.panels
            .global
            .cached_preview()
            .map(|r| r.apply(preview, highlight.clone()))
    } else {
        None
    };

    let x0 = row.x + PANEL_TEXT;
    let (before, matched, after) = (
        &preview[..highlight.start],
        &preview[highlight.clone()],
        &preview[highlight.end..],
    );

    // 匹配位置离行首太远、整段放不下时，匹配之前的文本从左侧截去并换成「…」，使匹配的文本完整露出。
    let room = right - x0;
    let before_w = frame.measure(Font::ui(app.fonts.ui), before);
    let matched_w = frame.measure(Font::ui(app.fonts.ui), matched);
    // 展开替换时，替换后的文本也要露出来，因此计入宽度。
    let replaced_w = replaced
        .as_deref()
        .map_or(0.0, |r| frame.measure(Font::ui(app.fonts.ui), r) + 3.0);
    let overflow = before_w + matched_w + replaced_w + 8.0 - room;
    let mut x = x0;
    let mut before = before;

    // 从前面按字符逐个去掉，直到放得下，使「…」之后不会出现半个字符。
    if overflow > 0.0 && !before.is_empty() {
        x = ui_text(frame, app, x0, row, "…", p.text_dim, clip) + 1.0;
        let need = overflow + (x - x0);
        let mut dropped = 0.0;

        for (i, c) in before.char_indices() {
            if dropped >= need {
                before = &before[i..];
                break;
            }

            dropped += frame.measure(Font::ui(app.fonts.ui), c.encode_utf8(&mut [0; 4]));

            if i + c.len_utf8() == before.len() {
                before = "";
            }
        }
    }

    let clip = Rect::new(clip.x, clip.y, (right - clip.x).max(0.0), clip.h);
    x = ui_text(frame, app, x, row, before, p.text_muted, clip);

    let mark = Rect::new(x - 1.0, row.y + 5.0, matched_w + 2.0, row.h - 10.0);
    let mark_color = if replaced.is_some() {
        p.error.alpha(0.18)
    } else {
        p.search_match
    };
    frame.rect_clipped(mark, 3.0, mark_color, clip);
    let end = ui_text(frame, app, x, row, matched, p.text, clip);

    if let Some(new) = &replaced {
        // 被替换的文本划一道删除线，其后是替换后的文本，底色为绿色调。
        let strike = Rect::new(x, row.y + row.h / 2.0, end - x, 1.0);
        frame.rect_clipped(strike, 0.0, p.text_muted, clip);
        let new_w = frame.measure(Font::ui(app.fonts.ui), new);
        let added = Rect::new(end + 1.0, row.y + 5.0, new_w + 2.0, row.h - 10.0);
        frame.rect_clipped(added, 3.0, p.syntax_string.alpha(0.20), clip);
        x = ui_text(frame, app, end + 2.0, row, new, p.text, clip) + 1.0;
    } else {
        x = end;
    }

    ui_text(frame, app, x, row, after, p.text_muted, clip);
}
