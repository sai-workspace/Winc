//! 更改列表的滚动、行过渡与吸顶标题。

use super::*;

/// 绘制改动列表：按目录排成树（或者平铺），滚动时所在的组、目录固定在顶部。
pub(super) fn draw_list(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &CommitParts,
    status: &Status,
    hits: &mut Vec<(Rect, CommitTarget)>,
) {
    let list = parts.list;
    let root = app.git.root.as_deref().unwrap_or(Path::new(""));
    let multi = app.commit_multi_selected();

    // 组、目录正在展开或收起：按动画中的那一版绘制。子行的位置不动，只露出已经露出来的那一段，
    // 下面的行随之上下移动。被展开、收起的行及其上方各行位置不变，行号在动画前后相同，仍记录
    // 命中区域，悬停底色不因动画中断；其余各行在动画期间不记录。
    if let Some(motion) = &app.git.commit.motion {
        let cx = ListContext {
            list,
            status,
            root,
            rows: &motion.rows,
            multi,
        };
        let (block, hidden) = (motion.block(), motion.hidden());
        // 当前仓库的改动列表在动画中的高度：各个仓库一节的底按它先铺好。
        let scroll = drawn_scroll(app.commit_block_scroll());
        let (after, _) =
            crate::layout::tree_row_slot(list, scroll, motion.rows.len(), Some(block), hidden);
        let height = after.y - (list.y - scroll);
        draw_sections(app, frame, list, height);
        for v in 0..motion.rows.len() {
            let (rect, clip) = crate::layout::tree_row_slot(list, scroll, v, Some(block), hidden);
            let clip = clip.intersect(list);
            if clip.h <= 0.0 || rect.bottom() < list.y || rect.y > list.bottom() {
                continue;
            }
            let mut row_hits = Vec::new();
            frame.within(clip, |frame| {
                draw_row(app, frame, &cx, v, rect.y, &mut row_hits);
            });
            if v <= motion.parent {
                hits.extend(row_hits);
            }
        }
        // 其他仓库的各行跟在最后一行之后，随展开、收起上下移动；动画期间不记录命中区域。
        draw_other_rows(app, frame, list, height, &mut Vec::new());
        // 固定的行仍然盖在上面（展开收起的是它们下面的行），否则动画过程中会先消失再出现。
        let mut ignored = Vec::new();
        draw_sticky(app, frame, &cx, &mut ignored);
        return;
    }

    let rows = app.commit_rows();
    let cx = ListContext {
        list,
        status,
        root,
        rows: &rows,
        multi,
    };
    // 多仓库时当前仓库的改动列表排在它的标题行下面，按它自己的滚动量排（见
    // `App::commit_block_scroll`）；它那一节收起时不画。各个仓库一节的底先铺好，行画在上面。
    let block = app.commit_block_len() as f32 * COMMIT_ROW;
    draw_sections(app, frame, list, block);
    // 某个仓库一节或一组正在展开、收起：改动列表按动画中的位置和高度画，只露出已露出的一段；
    // 它可能随上方的仓库移动，动画期间不记录命中区域、不画固定的行。
    if app.git.commit.fold_motion.is_some() {
        let layout = others::OtherLayout::new(app, list, block);
        let top = layout.block_top();
        let clip = Rect::new(list.x, top, list.w, layout.block()).intersect(list);
        if clip.h > 0.0 {
            for i in 0..rows.len() {
                let y = top + i as f32 * COMMIT_ROW;
                if y + COMMIT_ROW > clip.y && y < clip.bottom() {
                    frame.within(clip, |frame| {
                        draw_row(app, frame, &cx, i, y, &mut Vec::new());
                    });
                }
            }
        }
        draw_other_rows(app, frame, list, block, hits);
        return;
    }
    if app.current_section_folded() {
        draw_other_rows(app, frame, list, block, hits);
        return;
    }
    let scroll = drawn_scroll(app.commit_block_scroll());
    let first = (scroll / COMMIT_ROW).floor().max(0.0) as usize;
    let visible = (list.h / COMMIT_ROW).ceil() as usize + 1;

    for i in (first..rows.len()).take(visible) {
        let y = list.y + i as f32 * COMMIT_ROW - scroll;
        draw_row(app, frame, &cx, i, y, hits);
    }
    draw_other_rows(app, frame, list, block, hits);

    draw_sticky(app, frame, &cx, hits);
}

/// 刷新以后各行过渡中的一帧（见 `CommitShift`）：离开的行按刷新前的状态画，和收起目录一样高度
/// 收到 0、同时淡出；新出现的行像展开一样长出来、淡入；留下的行跟着上下移动。列表空了、或从空
/// 变成有时，空状态同时淡入、淡出。
///
/// 过渡只有一百多毫秒，其间各行都在移动，不记录命中区域，不画固定在顶部的行。
pub(super) fn draw_shift(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &CommitParts,
    status: &Status,
    hits: &mut Vec<(Rect, CommitTarget)>,
) {
    let Some(shift) = &app.git.commit.shift else {
        return;
    };
    let list = parts.list;
    let root = app.git.root.as_deref().unwrap_or(Path::new(""));
    let multi = app.commit_multi_selected();
    let rows = app.commit_rows();
    let old = ListContext {
        list,
        status: &shift.status,
        root,
        rows: &shift.rows,
        multi,
    };
    let new = ListContext {
        rows: &rows,
        status,
        ..old
    };
    let t = shift.clock.progress();
    let split: HashSet<&Path> = if app.git.commit.staging() {
        shift
            .status
            .entries
            .iter()
            .chain(&status.entries)
            .filter(|e| CommitGroup::Staged.holds(e, true) && CommitGroup::Changes.holds(e, true))
            .map(|e| e.path.as_path())
            .collect()
    } else {
        HashSet::new()
    };
    let after: HashMap<RowId<'_>, usize> = (0..rows.len())
        .map(|j| (row_id(status, &rows, j, &split), j))
        .collect();
    let before: HashMap<RowId<'_>, usize> = (0..shift.rows.len())
        .map(|i| (row_id(&shift.status, &shift.rows, i, &split), i))
        .collect();

    // 两个列表为空时空状态一个淡出、一个淡入，另一边的行同时出现或离开。
    let mut ignored = Vec::new();
    match (shift.rows.is_empty(), rows.is_empty()) {
        (true, false) => frame.with_opacity(1.0 - t, |frame| {
            draw_empty(app, frame, parts, &mut ignored);
        }),
        (false, true) => frame.with_opacity(t, |frame| draw_empty(app, frame, parts, hits)),
        _ => {}
    }

    // 把两版的行按顺序并成一列：留下的行按新的顺序；离开的行排在它在旧列表里后面那一个留下的
    // 行之前。离开的行高度从一行收到 0，新出现的从 0 长到一行，留下的行跟着上下移动，彼此不重叠。
    let mut slots: Vec<(Slot, f32)> = Vec::with_capacity(rows.len() + shift.rows.len());
    let mut next_old = 0;
    let mut leave_until = |slots: &mut Vec<(Slot, f32)>, until: usize| {
        while next_old < until.min(shift.rows.len()) {
            let id = row_id(&shift.status, &shift.rows, next_old, &split);
            if !after.contains_key(&id) {
                slots.push((Slot::Old(next_old), 1.0 - t));
            }
            next_old += 1;
        }
    };
    for j in 0..rows.len() {
        match before.get(&row_id(status, &rows, j, &split)) {
            Some(&i) => {
                leave_until(&mut slots, i);
                slots.push((Slot::New(j), 1.0));
            }
            None => slots.push((Slot::New(j), t)),
        }
    }
    leave_until(&mut slots, shift.rows.len());

    let scroll = shift.scroll + (app.git.commit.scroll - shift.scroll) * t;
    let before = app.commit_rows_before() as f32 * COMMIT_ROW;
    let mut y = list.y - scroll + before;
    for (slot, share) in slots {
        let h = COMMIT_ROW * share;
        let room = Rect::new(list.x, y, list.w, h).intersect(list);
        if room.h > 0.0 {
            let (cx, i) = match slot {
                Slot::Old(i) => (&old, i),
                Slot::New(j) => (&new, j),
            };
            frame.within(room, |frame| {
                frame.with_opacity(share, |frame| draw_row(app, frame, cx, i, y, &mut ignored));
            });
        }
        y += h;
    }
}

/// [`draw_shift`] 里并起来的一格：刷新前的第几行（离开的），或者刷新后的第几行。
#[derive(Clone, Copy)]
enum Slot {
    Old(usize),
    New(usize),
}

/// 刷新前后用来匹配改动行。部分暂存的文件按组区分，其余文件可以从一组移到另一组。
#[derive(PartialEq, Eq, Hash)]
enum RowId<'a> {
    Group(CommitGroup),
    Dir(CommitGroup, &'a Path),
    File(&'a Path, Option<CommitGroup>),
}

/// 状态 `status` 下第 `row` 行的 [`RowId`]。
fn row_id<'a>(
    status: &'a Status,
    rows: &'a CommitRows,
    row: usize,
    split: &HashSet<&Path>,
) -> RowId<'a> {
    match &rows[row] {
        CommitRow::Group(group) => RowId::Group(*group),
        CommitRow::Dir { group, dir, .. } => RowId::Dir(*group, dir),
        CommitRow::File { index, .. } => {
            let path = status.entries[*index].path.as_path();
            RowId::File(
                path,
                split.contains(path).then(|| rows.group_of(row)).flatten(),
            )
        }
    }
}

/// 固定在顶部的组、目录：遮住下面滚过去的行，下沿一道细线。
///
/// 点击时先滚到那一行再收起或展开，勾选框仍可点击；命中范围记在 `hits` 最前面，先于
/// 下面的行判定。被下一个组、目录往上推的那一行只画在它自己那一格里，从上一层固定的行
/// 下面滑走，不遮住上一层，否则滚动时上下两行会叠在一起。
fn draw_sticky(
    app: &App,
    frame: &mut Frame<'_>,
    cx: &ListContext<'_>,
    hits: &mut Vec<(Rect, CommitTarget)>,
) {
    let p = &*app.palette;
    let list = cx.list;
    let sticky = app.commit_sticky(cx.rows);
    let mut pinned = Vec::new();
    for s in &sticky {
        let slot = Rect::new(
            list.x,
            list.y + s.level as f32 * COMMIT_ROW,
            list.w,
            COMMIT_ROW,
        )
        .intersect(list);
        let mut row_hits = Vec::new();
        frame.within(slot, |frame| {
            frame.surface_clipped(s.rect, 0.0, p.sidebar_bg, list);
            // 多仓库时固定的行也在当前仓库一节里：遮住卡片以后补上卡片的底色。
            if app.commit_base_level() > 0 {
                let band = Rect::new(list.x + 8.0, s.rect.y, list.w - 16.0, COMMIT_ROW);
                frame.rect_clipped(band, 0.0, others::current_fill(app), list);
            }
            if matches!(cx.rows[s.row], CommitRow::Group(_))
                && app.pointer.hover == Hover::Commit(CommitTarget::Sticky(s.row, s.level))
            {
                let band = Rect::new(
                    list.x + 8.0,
                    s.rect.y + 1.0,
                    list.w - 16.0,
                    COMMIT_ROW - 2.0,
                );
                frame.rect_clipped(band, RADIUS_ROW, p.hover, list);
            }
            draw_row(app, frame, cx, s.row, s.rect.y, &mut row_hits);
        });
        for (rect, target) in row_hits {
            let target = match target {
                CommitTarget::Group(_) | CommitTarget::Dir(_) => {
                    CommitTarget::Sticky(s.row, s.level)
                }
                other => other,
            };
            let rect = rect.intersect(slot);
            if rect.h > 0.0 {
                pinned.push((rect, target));
            }
        }
    }
    if let Some(bottom) = sticky.iter().map(|s| s.rect.bottom()).reduce(f32::max) {
        let line = Rect::new(list.x, bottom - 1.0, list.w, 1.0);
        frame.rect_clipped(line, 0.0, p.separator, list);
        // 固定的各行下面被遮住的行点不到。
        let covered = Rect::new(list.x, list.y, list.w, bottom - list.y);
        hits.retain(|(rect, _)| !covered.contains(rect.x + 1.0, rect.y + rect.h / 2.0));
    }
    hits.splice(0..0, pinned);
}

/// 列表下方还有内容时，列表的下端渐隐到侧栏的底色。`rest` 是还能向下滚动的距离（逻辑像素）。
///
/// 渐隐的高度与标签栏两端的渐隐（`TAB_FADE`）相同，强度随 `rest` 在该高度内线性变化。
pub(super) fn draw_list_fade(app: &App, frame: &mut Frame<'_>, list: Rect, rest: f32) {
    use crate::view::workspace::top_bar::TAB_FADE;
    let strength = (rest / TAB_FADE).min(1.0);
    if strength <= 0.0 || list.h < 2.0 * TAB_FADE {
        return;
    }
    let edge = Rect::new(list.x, list.bottom() - TAB_FADE, list.w, TAB_FADE);
    let color = app.palette.sidebar_bg;
    frame.within(list.intersect(app.layout.sidebar), |frame| {
        frame.with_opacity(strength, |frame| fade_up(app, frame, edge, color));
    });
}
