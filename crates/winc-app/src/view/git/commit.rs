//! 侧栏的提交视图：标题行与工具按钮、Git 上下文（位置、分支和同步）、说明条（合并、变基暂停时）、
//! 分组并按目录排成树的改动列表，以及底部的提交卡片（多行提交信息、「修改上次提交」、写明提交
//! 范围的「提交 ⌄」拆分按钮）；没有更改时空状态下面是下一步，底部是还没推送的上一次提交。
//!
//! 每个文件占一行：勾选框、文件图标、文件名（平铺时其后以淡色显示所在目录）、右端着色的
//! 状态字母及其左侧的文本增删行数（`+N −M`）；悬停时增删行数替换为操作按钮。分组标题行常态
//! 下在文件数徽标左侧汇总该组的 `+A −D`，悬停时替换为整组操作按钮。
//! 坐标均为逻辑像素。

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::f32::consts::FRAC_PI_2;
use std::path::Path;

use winc_editor::git::{Change, Entry, Head, Operation, Status};
use winc_i18n::t;

use crate::app::animation::stage;
use crate::app::git::log::display_local;
use crate::app::{
    ActionStrip, COMMIT_ROW, CommitGroup, CommitLabels, CommitName, CommitOverflow, CommitParts,
    CommitRow, CommitRows, CommitScope, CommitTarget, Focus, LabelCause, LabelView, MESSAGE_LINE,
    MESSAGE_PAD, PeekView, StashLine, SyncState, WorktreeLine,
};
use crate::icons::Direction;
use crate::view::workspace::diagnostics::draw_diag_wave;
use crate::view::workspace::sidebar::{
    BADGE_CENTER, BADGE_ROOM, CHAIN_FOLD, CHAIN_GAP, CHAIN_SEPARATOR, FADE_FROM, NAME_FADE,
    fold_chain, git_color, retracting_color,
};
use crate::view::*;

mod list;
use list::*;
mod compose;
use compose::*;
mod others;
use others::{draw_other_rows, draw_sections};
mod actions;
mod header;
mod names;
use actions::*;
mod history;
mod overflow;
mod row;
mod stash;
mod worktrees;

use header::*;
pub(in crate::view) use history::draw_history_card;
use history::*;
use names::*;
pub(in crate::view::git) use names::{dir_parts, draw_name, file_parts, parts_width};
pub(in crate::view) use overflow::commit_overflow;
pub(in crate::view) use overflow::draw_commit_overflow;
pub(in crate::view) use overflow::draw_commit_overflow_closing;
pub(in crate::view::git) use overflow::shown_width;
use row::*;
use stash::*;
use worktrees::*;

/// Git 上下文按钮里文字右边到按钮右边的宽度（逻辑像素）：空隙加下拉箭头。
const CONTEXT_PICK_TAIL: f32 = 18.0;
/// 上下文一行中跟在分隔符之后的按钮里，图标中心和文字左边离按钮左边的距离（逻辑像素）：
/// 图标 12 宽，左右各留 6。
const LOCATION_LEAD: (f32, f32) = (12.0, 24.0);
/// 同步控件里提交数左边的留白（逻辑像素）。
const SYNC_TEXT_LEFT: f32 = 8.0;
/// 「修改上次提交」的勾选框中心离那一段左边的距离（逻辑像素）：边长 12 的勾选框左边留 1。
const AMEND_CHECK: f32 = 7.0;
/// 「修改上次提交」的文字离该区域左边的距离（逻辑像素）：勾选框右边再隔 8，与设置里勾选项中
/// 勾选框与文字的间隔相同。
const AMEND_TEXT: f32 = 21.0;
/// 「修改上次提交」文字右边可点击的宽度（逻辑像素）。
const AMEND_END: f32 = 6.0;
/// 数量徽标的高度（逻辑像素）：各处的徽标一样高，在所在行中上下居中。
const COUNT_PILL: f32 = 14.0;

/// 绘制提交视图，返回提交信息里光标的矩形（窗口坐标，逻辑像素），供输入法定位候选框。
pub(in crate::view) fn draw_commit(app: &mut App, frame: &mut Frame<'_>) -> Option<Rect> {
    // 提交信息框随内容长高：先按框的宽度折好行（框的宽度和高度无关，卡片和分支行同宽，卡片
    // 收起时也仍然折），框的高度按行数定，绘制时继续使用折好的行。
    app.track_history();
    app.track_stash_height();
    app.track_worktree_height();
    app.sections_tracked();
    let row = app.commit_parts().branch;
    let width = message_area(app, Rect::new(row.x, 0.0, row.w, 0.0)).w;
    let focused = app.focus == Focus::CommitMessage;
    let mut field = std::mem::take(&mut app.git.commit.message);
    let wrap = wrap_area_field(app, frame, width, &mut field, focused);
    app.git.commit.message = field;
    app.set_commit_message_lines(wrap.lines());
    // 底行的勾选框、按钮和「撤销」按文字宽度排：先量好，排版时就用上了。
    let size = app.fonts.ui_small;
    let text = commit_button_text(app);
    app.set_commit_labels(CommitLabels {
        amend: AMEND_TEXT + frame.measure(Font::ui(size), &amend_text(app)) + AMEND_END,
        button: frame.measure(Font::ui(size), &text),
        undo: frame.measure(Font::ui(size), t!("git-commit-undo")),
        push: frame.measure(Font::ui(size), t!("git-commit-push-button")),
    });
    app.drop_outdated_commit_motion();
    let parts = app.commit_parts();
    // 改动变少（提交、外部的 `git` 操作）或列表变高后，滚动位置可能超出内容，所有行都画不出来。
    // 展开、收起的动画中列表按动画结束时的行计算，由动画自己处理。
    let moving = app.git.commit.motion.is_some() || app.git.commit.fold_motion.is_some();
    if !moving && app.git.status.is_some() {
        app.git.commit.scroll = app.git.commit.scroll.min(app.commit_max_scroll());
    }
    let mut hits = Vec::new();
    draw_header(app, frame, &parts, &mut hits);
    let animate = app.animate_commit_names();
    app.git.commit.names.begin_frame(animate);
    match (&app.git.status, &app.git.problem) {
        (Some(status), _) if app.git.commit.shift.is_some() && !app.current_section_folded() => {
            draw_shift(app, frame, &parts, status, &mut hits);
            // 其他仓库的各行直接画在过渡结束后的位置。
            let block = app.commit_block_len() as f32 * COMMIT_ROW;
            draw_sections(app, frame, parts.list, block);
            draw_other_rows(app, frame, parts.list, block, &mut hits);
        }
        (Some(status), _) if !status.entries.is_empty() => {
            draw_list(app, frame, &parts, status, &mut hits);
        }
        // 当前仓库没有更改而其他仓库有内容可列：不画空状态，列出其他仓库。
        (Some(_), _) if !app.commit_other_rows().is_empty() => {
            draw_sections(app, frame, parts.list, 0.0);
            draw_other_rows(app, frame, parts.list, 0.0, &mut hits);
        }
        (Some(_), _) => draw_empty(app, frame, &parts, &mut hits),
        // 没有可用的 `git` 时原因里已经写明处理办法，刷新不能解决。
        (None, Some(problem)) if app.git.missing => draw_note(app, frame, &parts, problem, true),
        (None, Some(problem)) => {
            let text = t!("git-commit-view-problem", problem = problem.as_str());
            draw_note(app, frame, &parts, &text, true);
        }
        (None, None) if app.git_no_repository() => {
            draw_no_repository(app, frame, &parts, &mut hits)
        }
        (None, None) => draw_note(app, frame, &parts, t!("git-commit-view-loading"), false),
    }
    app.git.commit.names.end_frame();
    // 列表的滚动条贴在列表右边，盖在固定的行上面；放得下时没有。
    let content = app.commit_max_scroll() + parts.list.h;
    let scroll = drawn_scroll(app.git.commit.scroll);
    draw_list_fade(app, frame, parts.list, content - parts.list.h - scroll);
    draw_scrollbar(
        app,
        frame,
        ScrollArea::Commit,
        0,
        parts.list,
        scroll,
        content,
    );
    let widths = context_widths(app, frame, parts.branch);
    let widths = app.track_context_row(widths);
    draw_context(app, frame, &parts, widths, &mut hits);
    draw_banner(app, frame, &parts, &mut hits);
    draw_history(app, frame, &parts, &mut hits);
    // 提交历史一组的滚动条贴在组内各行的右边，放得下时没有。
    if let Some(rows) = app.history_rows_area() {
        let scroll = drawn_scroll(app.git.commit.history.drawer.scroll);
        let content = app.history_max_scroll() + rows.h;
        let track = rows.intersect(app.layout.sidebar);
        draw_scrollbar(
            app,
            frame,
            ScrollArea::CommitHistory,
            0,
            track,
            scroll,
            content,
        );
    }
    draw_worktrees(app, frame, &parts, &mut hits);
    draw_stashes(app, frame, &parts, &mut hits);
    draw_undo(app, frame, &parts, &mut hits);
    let caret = draw_compose(app, frame, &parts, wrap, &mut hits);
    app.hits.commit = hits;
    app.git.commit.hits_generation = app.git.generation;
    app.git.commit.history.hits_drawn();
    caret
}

/// 储藏一组的标题和各条储藏的名字离底色左边的距离（逻辑像素）：标题紧跟在箭头后面，和改动列表组
/// 标题的箭头同一列。各条储藏和标题的文字对齐：行前面没有勾选框和图标，再缩进一层只会留下
/// 一块空白。
const STASH_TITLE: f32 = ARROW + 10.0;
/// 正在查看的储藏下面各个文件的图标离行左边的距离（逻辑像素）：比储藏名再缩进一级。
const STASH_FILE: f32 = STASH_TITLE + 12.0;
/// 储藏那一行悬停时「应用」文字两侧的留白（逻辑像素），和「上一次提交」那一栏的「撤销」相同。
const STASH_APPLY_PAD: f32 = 6.0;

/// 没有改动时列表区的空状态：「暂无待提交的更改」，下面是当前分支与上游的
/// 关系（已同步、领先、落后、还没发布），有上游时再一行淡色写上游的名字（很长时截短，不和关系
/// 挤在一行里折断）；有事可做时最下面是一个强调色的按钮（推送、拉取、同步或发布），只写动作。
///
/// 正在获取、拉取、推送时按钮灰掉，进度在分支行右端的同步控件上。
fn draw_empty(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &CommitParts,
    hits: &mut Vec<(Rect, CommitTarget)>,
) {
    let p = &*app.palette;
    let list = parts.list;
    let (label, detail, upstream) = next_step(app);
    let bottom = draw_empty_state(
        app,
        frame,
        (list, sidebar_span(app)),
        t!("git-commit-view-empty"),
        detail.as_deref(),
    );
    let mut bottom = bottom;
    if let Some(upstream) = upstream {
        let size = app.fonts.ui_small;
        let row = Rect::new(list.x, bottom, list.w, 22.0);
        // 两边和上面的说明一样各留 16，放不下时从中间截短，两端的远程名和分支名都留着。
        let shown = fit(frame, upstream, size, (list.w - 32.0).max(0.0), true);
        let w = frame.measure(Font::ui(size), &shown);
        let x = list.x + ((list.w - w) / 2.0).max(16.0);
        ui_text_small(frame, app, x, row, &shown, p.text_dim, list);
        bottom = row.bottom();
    }
    let Some(label) = label else {
        return;
    };
    let Some(rect) = empty_action_rect(app, frame, list, bottom, &label) else {
        return;
    };
    let enabled = app.git.branch.running.is_none();
    let hovered = app.pointer.hover == Hover::Commit(CommitTarget::NextStep);
    draw_action_button(
        app,
        frame,
        rect,
        &label,
        ButtonRole::Primary,
        enabled,
        hovered,
    );
    if enabled {
        hits.push((rect, CommitTarget::NextStep));
    }
}

/// 打开的目录不是 Git 仓库时列表区的空状态：一句说明，下面是「初始化仓库」（主按钮）和
/// 「克隆仓库…」两个按钮，上下排列。
fn draw_no_repository(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &CommitParts,
    hits: &mut Vec<(Rect, CommitTarget)>,
) {
    let list = parts.list;
    let detail = t!("git-no-repository-detail");
    let title = t!("git-not-a-repository");
    let mut top = draw_empty_state(app, frame, (list, sidebar_span(app)), title, Some(detail));
    let buttons = [
        (
            CommitTarget::InitRepository,
            t!("git-op-init"),
            ButtonRole::Primary,
        ),
        (
            CommitTarget::CloneRepository,
            t!("git-no-repository-clone"),
            ButtonRole::Normal,
        ),
    ];
    let enabled = app.git.branch.running.is_none();
    for (target, label, role) in buttons {
        let Some(rect) = empty_action_rect(app, frame, list, top, label) else {
            return;
        };
        let hovered = app.pointer.hover == Hover::Commit(target);
        draw_action_button(app, frame, rect, label, role, enabled, hovered);
        if enabled {
            hits.push((rect, target));
        }
        top = rect.bottom();
    }
}

/// 没有改动时的下一步：按钮上的动作（和上游一致、没有远程或这时不同步时为 `None`）、写在标题
/// 下面的当前分支与上游的关系（没有远程时为 `None`：标题已经说明没有更改，不再重复），以及
/// 上游的名字（没有上游时为 `None`）。
fn next_step(app: &App) -> (Option<String>, Option<String>, Option<&str>) {
    let upstream = (app.git.branches.iter())
        .find(|b| b.current)
        .and_then(|b| b.upstream.as_deref());
    let (action, relation) = match app.git_sync_state() {
        SyncState::Push(count) => (
            Some(t!("git-commit-next-push")),
            t!("git-commit-empty-ahead", count = count),
        ),
        SyncState::Pull(count) => (
            Some(t!("git-commit-next-pull")),
            t!("git-commit-empty-behind", count = count),
        ),
        SyncState::Both { ahead, behind } => (
            Some(t!("git-commit-next-both")),
            t!("git-commit-empty-diverged", ahead = ahead, behind = behind),
        ),
        SyncState::Publish => (
            Some(t!("git-commit-next-publish")),
            t!("git-commit-empty-unpublished").to_owned(),
        ),
        SyncState::InSync => (None, t!("git-commit-empty-in-sync").to_owned()),
        SyncState::NoRemote | SyncState::Hidden => return (None, None, None),
    };
    (action.map(str::to_owned), Some(relation), upstream)
}

/// 列表的位置上写一行说明（没有改动、正在读取、出错的原因）。
///
/// 出错时用警告色，前面一个警告图标，放不下时折成几行。
fn draw_note(app: &App, frame: &mut Frame<'_>, parts: &CommitParts, text: &str, warn: bool) {
    let p = &*app.palette;
    let list = parts.list;
    let x = list.x + 16.0;
    let room = (list.right() - 16.0 - x - if warn { 18.0 } else { 0.0 }).max(40.0);
    let color = if warn { p.warning } else { p.text_dim };
    // 按宽度折行：逐个字符量，放不下就换行。
    let mut lines = vec![String::new()];
    let mut width = 0.0;
    for c in text.chars() {
        let w = frame.measure(Font::ui(app.fonts.ui_small), c.encode_utf8(&mut [0; 4]));
        if width + w > room && !lines.last().is_some_and(String::is_empty) {
            lines.push(String::new());
            width = 0.0;
        }
        width += w;
        if let Some(line) = lines.last_mut() {
            line.push(c);
        }
    }
    for (i, line) in lines.iter().enumerate() {
        let row = Rect::new(list.x, list.y + 4.0 + i as f32 * 20.0, list.w, 20.0);
        let mut text_x = x;
        if warn && i == 0 {
            icons::warning(frame, (x + 6.0, row.y + row.h / 2.0), p.warning, list);
            text_x += 18.0;
        } else if warn {
            text_x += 18.0;
        }
        label(
            frame,
            app,
            app.fonts.ui_small,
            (text_x, row),
            line,
            color,
            list,
        );
    }
}

/// 画列表各行时共用的状态：每一行都要读取，一帧只取一次。
struct ListContext<'a> {
    list: Rect,
    status: &'a Status,
    /// 仓库的根目录。
    root: &'a Path,
    /// 画的是哪一版列表行（展开收起的动画期间是动画中的那一版）。
    rows: &'a CommitRows,
    /// 是否有多个文件被选中：目录行下面的文件全部选中时，目录行才画成选中状态。
    ///
    /// 每行是否选中按 `App::commit_is_selected` 查集合：几千个改动、多选时，逐项线性查找
    /// 会在一帧里做上千万次比较。
    multi: bool,
}

/// 在行底色 `row` 右端用淡色写数字 `count`，右边和行右端的悬停按钮对齐。
pub(in crate::view) fn draw_count_pill(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    count: &str,
    clip: Rect,
) {
    let p = &*app.palette;
    // 数字右边和悬停按钮的右边缘对齐（`draw_count_pill_in` 留 4）。没有底色：行右端还有状态
    // 字母和悬停按钮，数字只用淡色。
    let row = Rect::new(row.x, row.y, row.w + 4.0 - END_PAD, row.h);
    let clear = p.hover.alpha(0.0);
    draw_count_pill_in(app, frame, row, count, (clear, p.text_dim), clip);
}

/// 与 [`draw_count_pill`] 相同，但徽标的底色和字色是 `colors`。
pub(in crate::view) fn draw_count_pill_in(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    count: &str,
    (fill, ink): (Color, Color),
    clip: Rect,
) {
    let size = app.fonts.ui_small;
    let w = frame.measure(Font::ui(size), count) + 12.0;
    // 只对行内的偏移取整：行高为奇数时（如分支选择器中让出分隔线的分组标题行）不落在半个
    // 像素上，滚动时也与行一起移动。
    let h = COUNT_PILL.min(row.h);
    let top = row.y + ((row.h - h) / 2.0).round();
    let pill = Rect::new(row.right() - 4.0 - w, top, w, h);
    frame.rect_clipped(pill, pill.h / 2.0, fill, clip);
    caps_label(frame, app, size, (pill.x + 6.0, pill), count, ink, clip);
}

/// 组、目录行（第 `i` 行）前面的箭头：展开时朝下，收起时朝右；这一行正在展开或收起时
/// 跟着动画转到对应角度。
fn chevron(
    app: &App,
    frame: &mut Frame<'_>,
    at: (f32, f32),
    (i, open): (usize, bool),
    color: Color,
    clip: Rect,
) {
    let turned = match &app.git.commit.motion {
        Some(m) if m.parent == i => 1.0 - m.hidden() / (m.count as f32 * COMMIT_ROW),
        _ => f32::from(u8::from(open)),
    };
    icons::chevron_turned(frame, at, 6.0, turned * FRAC_PI_2, color, clip);
}

/// 改动行悬停时右端按钮的边长（逻辑像素，取自调参）。
const ACTION: f32 = 20.0;

/// 行右端那一列的中心离行底色右边的距离（逻辑像素）：悬停的按钮、状态字母都以它为中心。
///
/// 行底色离侧栏右边 8，加上 12 正好是 20：标题行的工具按钮、分支行的同步图标（离侧栏右边 8，
/// 宽 24）的中心也在这里，从上到下是一列。
const END_CENTER: f32 = 12.0;
/// 行右端靠右排的东西（数量徽标、储藏的时间）离行底色右边的距离（逻辑像素）：和悬停按钮的右边缘
/// 对齐。
const END_PAD: f32 = END_CENTER - ACTION / 2.0;

/// `+N −M` 增删两段之间的空隙（逻辑像素）。
const STAT_PAIR_GAP: f32 = 4.0;
/// 行尾 `+N −M` 左侧与文件名、组标题之间的空隙（逻辑像素）。
const STAT_NAME_GAP: f32 = 8.0;
/// 为文件名或组标题保留的最小宽度（逻辑像素）：剩余空间不足时隐藏 `+N −M`。
const STAT_NAME_MIN: f32 = 60.0;
/// `+N −M` 的颜色浓度：增删的颜色调淡后仍能一眼分辨，又不压过文件名和状态字母。
const STAT_INK: f32 = 0.6;

/// 返回文件 `entry` 在当前视图模式与分组下应显示的文本增删行数。
///
/// 暂存区视图下「暂存的更改」取暂存区相对 `HEAD`、「更改」取工作区相对暂存区；勾选式视图取
/// 工作区相对 `HEAD` 的净变更。未跟踪文件的每一行都记为新增；冲突、二进制与无文本行变更返回
/// `None`。
pub(super) fn file_line_stats(
    status: &Status,
    entry: &Entry,
    staging: bool,
    staged_group: bool,
) -> Option<(usize, usize)> {
    match (staging, staged_group) {
        (true, true) => status.line_counts.staged_of(entry),
        (true, false) => status.line_counts.unstaged_of(entry),
        (false, _) => status.line_counts.whole_of(entry),
    }
}

/// 汇总一组文件的文本增删行数；全部无文本行变更时返回 `None`。
pub(super) fn group_line_stats<'a>(
    status: &Status,
    entries: impl IntoIterator<Item = &'a Entry>,
    staging: bool,
    staged_group: bool,
) -> Option<(usize, usize)> {
    let (mut added, mut removed) = (0usize, 0usize);
    for entry in entries {
        if let Some((a, r)) = file_line_stats(status, entry, staging, staged_group) {
            added += a;
            removed += r;
        }
    }
    (added > 0 || removed > 0).then_some((added, removed))
}

/// 返回行尾 `+N −M` 的右边缘横坐标（逻辑像素），与 [`actions_home`] 中悬停按钮的右边缘对齐。
pub(super) fn stat_right(band: Rect, tail: f32) -> f32 {
    end_slot(band).x.min(band.right() - END_PAD - tail) - ActionStrip::GAP
}

/// 行尾 `+N −M` 的排版结果，供名称截断与绘制共用。为 0 的一边不写。
pub(super) struct LineStatLayout {
    /// 各段：（文字，左边缘，是否为删除）。
    parts: Vec<(String, f32, bool)>,
    /// 第一段的左边缘。
    left: f32,
}

impl LineStatLayout {
    /// 计算 `stats` 靠 `right` 右对齐时的位置；关闭了 `git.lineCounts`、没有文本变更，或留给
    /// `text_x` 起的名称的宽度不足 `min_room` 时返回 `None`。
    pub(super) fn place(
        app: &App,
        frame: &mut Frame<'_>,
        stats: Option<(usize, usize)>,
        (text_x, min_room, right): (f32, f32, f32),
    ) -> Option<Self> {
        let (added, removed) = stats.filter(|_| app.git_line_counts_shown())?;
        let font = Font::ui(app.fonts.ui_small);
        let mut parts = Vec::new();
        let mut x = right;
        for (sign, count, deleted) in [("−", removed, true), ("+", added, false)] {
            if count == 0 {
                continue;
            }
            let text = format!("{sign}{count}");
            if !parts.is_empty() {
                x -= STAT_PAIR_GAP;
            }
            x -= frame.measure(font, &text);
            parts.push((text, x, deleted));
        }
        if parts.is_empty() || x - STAT_NAME_GAP - text_x < min_room {
            return None;
        }
        parts.reverse();
        Some(Self { parts, left: x })
    }

    /// 左侧名称允许绘制到的最右横坐标（逻辑像素）。
    pub(super) fn text_end(&self) -> f32 {
        self.left - STAT_NAME_GAP
    }

    /// 在行 `band` 中绘制 `+N −M`；`opacity` 用于名称收回时的淡入。
    pub(super) fn draw(
        &self,
        app: &App,
        frame: &mut Frame<'_>,
        band: Rect,
        opacity: f32,
        clip: Rect,
    ) {
        let p = &*app.palette;
        for (text, x, deleted) in &self.parts {
            let ink = if *deleted { p.git_deleted } else { p.git_added };
            let ink = ink.alpha(ink.a * STAT_INK * opacity);
            ui_text_small(frame, app, *x, band, text, ink, clip);
        }
    }
}

/// 改动列表里一行的各列（逻辑像素）：箭头的中心离底色左边 `ARROW`，每深一层往右缩进
/// `INDENT`（与文件视图的树共用 `theme::TREE_INDENT`，16），图标和名字之间隔 `LABEL_GAP`。
///
/// 箭头和图标之间多一列勾选框：勾选框的中心在箭头右边 `CHECK`，图标从勾选框中心往右
/// `ICON` 开始。间距均取自调参。
const ARROW: f32 = 10.0;
const INDENT: f32 = winc_theme::TREE_INDENT;
const CHECK: f32 = 16.0;
const ICON: f32 = 12.0;
const LABEL_GAP: f32 = 5.0;

/// 部分暂存的文件会出现两次。文件名、状态字母和悬停展开的长文件名都取所在行的状态。
fn file_change(entry: &Entry, staged: Option<bool>) -> Change {
    match staged {
        Some(true) => entry.staged,
        Some(false) => entry.unstaged,
        None => None,
    }
    .unwrap_or_else(|| entry.shown())
}

/// 改动列表中一行文件名的位置与内容。
///
/// 包括文件名起点（相对行底色左边）、文件名、平铺时其后以淡色显示的目录、文件名的颜色，
/// 以及悬停时该行的底色。
struct RowText {
    /// 文件名的起点，相对行底色左边（逻辑像素）。
    offset: f32,
    name: String,
    dir: Option<String>,
    /// 名字是并起来的几级目录（`a/b/c`），由 [`draw_dir_parts`] 绘制。
    folder: bool,
    color: Color,
    /// 悬停时该行的底色；没有悬停时也是 `Some` 的行同样铺色。
    shade: Option<Color>,
}

/// 返回深 `depth` 层的文件行的勾选框在第几列缩进。
///
/// 按目录排成树时比所在目录深一层，平铺时不缩进。
/// 返回箭头到勾选框中心的距离（逻辑像素）：暂存区视图中没有勾选框，为 0。
fn check_gap(app: &App) -> f32 {
    if app.git.commit.staging() { 0.0 } else { CHECK }
}

fn file_column(app: &App, depth: usize) -> usize {
    if app.git.commit.flat() { 0 } else { depth + 1 }
}

/// 返回第 `row` 行名字的排法（组标题行返回 `None`）；列位置与 [`draw_row`] 使用同一组常量。
fn row_text(
    app: &App,
    status: &Status,
    root: &Path,
    (rows, row): (&CommitRows, usize),
) -> Option<RowText> {
    let p = &*app.palette;
    // 箭头、勾选框、图标、图标那一列宽、间隔（见 `draw_row` 和 `ARROW` 那一组常量）。
    let base = app.commit_base_level();
    let offset = |level: usize| {
        let indent = (level + base) as f32 * INDENT;
        ARROW + indent + check_gap(app) + ICON + icons::FOLDER_WIDTH + LABEL_GAP
    };
    match rows.get(row)? {
        CommitRow::Group(_) => None,
        CommitRow::Dir { label, depth, .. } => Some(RowText {
            offset: offset(depth + 1),
            name: label.clone(),
            dir: None,
            folder: true,
            color: p.text,
            shade: Some(p.hover),
        }),
        CommitRow::File { index, depth } => {
            let entry = status.entries.get(*index)?;
            let name = entry
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let dir = entry
                .path
                .parent()
                .and_then(|p| p.strip_prefix(root).ok())
                .filter(|p| app.git.commit.flat() && !p.as_os_str().is_empty())
                .map(|p| p.to_string_lossy().into_owned());
            let side = app
                .git
                .commit
                .staging()
                .then(|| rows.group_of(row) == Some(CommitGroup::Staged));
            let selected = app.commit_file_row_selected(rows, row, *index, entry);
            Some(RowText {
                offset: offset(file_column(app, *depth)),
                name,
                dir,
                folder: false,
                color: git_color(p, file_change(entry, side)),
                shade: row_color(p, selected, app.focus == Focus::CommitList, true),
            })
        }
    }
}

/// 平铺时文件名和后面的目录之间的距离（逻辑像素）。
const DIR_GAP: f32 = 8.0;
