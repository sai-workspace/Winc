//! 状态栏绘制。
//!
//! 左侧是当前文档的路径和临时消息；右侧依次是光标位置、行尾、编码、缩进和语言。行尾、编码、
//! 缩进可点击，点击后弹出菜单修改；语言可点击，点击后列出所有语言。

use winc_core::Lines;
use winc_i18n::t;

use super::*;
use crate::app::{StatusEntry, StatusItem, StatusKey, StatusMotion, indent_label};
use crate::icons::Direction;

mod crumbs;
mod agent;
mod bar;
pub(super) use bar::draw_status;

/// 路径中相邻两段文字之间的距离（逻辑像素），箭头绘制在正中。
const CRUMB_GAP: f32 = 22.0;

/// 状态栏右侧相邻两项文字之间的距离（逻辑像素）。
const STATUS_GAP: f32 = 15.0;
/// 状态栏右侧相邻两个按钮底色（pill）之间的统一间距（逻辑像素），与文字项 `STATUS_GAP - 2 * CRUMB_PAD` 一致。
const ITEM_GAP: f32 = STATUS_GAP - 2.0 * CRUMB_PAD;
/// 状态栏右侧图标按钮的统一宽度（逻辑像素）。
const ICON_BUTTON_W: f32 = icons::SIDEBAR_WIDTH + 2.0 * CRUMB_PAD;
/// 状态栏右侧元素允许贴近左边界的最小留白（逻辑像素）；窄窗口下放不下的项直接隐藏。
const MIN_RIGHT_X: f32 = 6.0;
/// 提示种类图标的墨迹宽度（逻辑像素），与图标的绘制大小 11×11 相同。
const MARK_INK: f32 = 11.0;

/// 路径中一段的底色在文字两侧各超出的宽度（逻辑像素）。
///
/// 箭头半宽约 2.4 逻辑像素（`6.5 / 4 + 1.5 / 2`：箭头尺寸 6.5 的四分之一加半个笔宽），因此
/// 底色与相邻箭头之间还留有约 3.6 逻辑像素的间隙（`CRUMB_GAP / 2 - CRUMB_PAD - 2.4`）。
const CRUMB_PAD: f32 = 5.0;

/// 状态栏左侧一段文字截短后仍然显示的最小宽度（逻辑像素）。
///
/// 取自调参：小号界面字体下约为「…」加三四个汉字的宽度，更窄时文字无法辨认。
const MIN_TEXT: f32 = 60.0;

/// 文档组的项，按从左到右的顺序。
const DOCUMENT: &[StatusKey] = &[
    StatusKey::Words,
    StatusKey::Position,
    StatusKey::LineEnding,
    StatusKey::Encoding,
    StatusKey::Indent,
    StatusKey::Language,
    StatusKey::Lsp,
];

/// 图片预览组的项，按从左到右的顺序。
const PICTURE: &[StatusKey] = &[
    StatusKey::PictureMissing,
    StatusKey::PictureSize,
    StatusKey::PictureFile,
    StatusKey::PictureFormat,
];

/// PDF 预览组的项。
const PDF: &[StatusKey] = &[StatusKey::PdfPage];

/// 分支图标的宽度（逻辑像素），位于分支名左侧。
const BRANCH_ICON: f32 = 14.0;

/// 下拉箭头的宽度（逻辑像素），位于分支名右侧。
const BRANCH_ARROW: f32 = 12.0;

/// 更新按钮中图标所占的宽度（逻辑像素）：直径 11 的图标，加上与文字之间的间距。
const UPDATE_ICON: f32 = 16.0;

/// 更新失败时按钮的底色：出错色的不透明度，悬停时为第二个值。
///
/// 取 0.18：与搜索面板中将被替换的文字的底色相同，红字在上面清楚可读。
const UPDATE_ERROR_TINT: (f32, f32) = (0.18, 0.27);

/// 分支图标的线条超出内容左边的最大距离（逻辑像素，取自调参），裁剪时为其留出余量。
const ICON_OVERHANG: f32 = 2.0;

/// 状态项文字中代表错误图标的字符（Unicode 私用区）：绘制时换成图标，其后是条数。
const ERROR_MARK: char = '\u{E000}';
/// 状态项文字中代表警告图标的字符，见 [`ERROR_MARK`]。
const WARNING_MARK: char = '\u{E001}';
/// 一个图标记号所占的宽度（逻辑像素）：与前文的间距 8、图标 11、图标与条数的间距 3。
const MARK_ADVANCE: f32 = 22.0;

/// 返回状态栏一组文字项按稳定数字宽度计的预留宽度（含项间距），用于窄窗口下优先保留内置状态。
fn group_reserve(
    frame: &mut Frame<'_>,
    size: f32,
    entries: &[(StatusKey, String, Option<StatusItem>)],
) -> f32 {
    if entries.is_empty() {
        return 0.0;
    }
    let widest = widest_digit(frame, size);
    entries
        .iter()
        .map(|(key, text, item)| entry_width(frame, size, widest, *key, text, *item).1 + STATUS_GAP)
        .sum()
}

fn widest_digit(frame: &mut Frame<'_>, size: f32) -> char {
    ('0'..='9')
        .map(|digit| {
            (
                frame.measure(Font::ui(size), digit.encode_utf8(&mut [0; 4])),
                digit,
            )
        })
        .fold((0.0, '0'), |a, b| if b.0 > a.0 { b } else { a })
        .1
}

fn entry_width(
    frame: &mut Frame<'_>,
    size: f32,
    widest: char,
    key: StatusKey,
    text: &str,
    item: Option<StatusItem>,
) -> (f32, f32) {
    let extra = match item {
        Some(StatusItem::Branch | StatusItem::Worktree) => BRANCH_ICON + BRANCH_ARROW,
        Some(StatusItem::Update) => UPDATE_ICON,
        _ => 0.0,
    };
    // 下载的百分比按「100%」计宽：从个位数涨到 100 时按钮不变宽。
    let stable: String = if key == StatusKey::Update && text.ends_with('%') {
        format!("{widest}{widest}{widest}%")
    } else {
        text.chars()
            .map(|c| if c.is_ascii_digit() { widest } else { c })
            .collect()
    };
    (
        measure_marked(frame, size, text) + extra,
        measure_marked(frame, size, &stable) + extra,
    )
}

/// 从 `right` 起向左绘制状态栏右侧的一组项，并把可点击项的命中区域追加到 `hits`。
///
/// `group` 列出该组可能出现的全部项，`entries` 是本帧要显示的项，宽度与不透明度由 `motion`
/// 计算。`opacity` 为整组内容的不透明度，小于 1 时各项随之淡化且不可点击。返回时 `right` 位于
/// 最左一项左侧一个 `STATUS_GAP` 处。
#[allow(clippy::too_many_arguments)]
fn draw_group(
    frame: &mut Frame<'_>,
    app: &App,
    motion: &mut StatusMotion,
    animate: bool,
    group: &[StatusKey],
    entries: Vec<(StatusKey, String, Option<StatusItem>)>,
    opacity: f32,
    bar: Rect,
    right: &mut f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let size = app.fonts.ui_small;
    // 占用宽度按最宽的数字计算每一位数字：光标移动时位数不变，宽度也不变。
    let widest = widest_digit(frame, size);
    let entries = entries
        .into_iter()
        .map(|(key, text, item)| {
            let (content, width) = entry_width(frame, size, widest, key, &text, item);
            StatusEntry {
                key,
                content,
                width,
                text,
                item,
            }
        })
        .collect();

    let p = &*app.palette;
    for row in motion.sync(group, entries, animate).into_iter().rev() {
        let w = row.width;
        *right -= w;
        let pill = Rect::new(
            *right - CRUMB_PAD,
            bar.y + 4.0,
            w + 2.0 * CRUMB_PAD,
            bar.h - 8.0,
        );
        if pill.x < bar.x + MIN_RIGHT_X {
            *right -= STATUS_GAP * row.share;
            continue;
        }
        // 更新按钮一直铺着底色，出现、消失时随宽度伸缩、随文字淡入淡出；图标在左端。
        if row.key == StatusKey::Update
            && let Some(button) = update_button(app)
        {
            let hovered =
                row.item.is_some() && app.pointer.hover == Hover::Status(StatusItem::Update);
            let (fill, ink) = button.colors(p, hovered);
            let alpha = row.alpha.max(row.previous.as_ref().map_or(0.0, |f| f.2)) * opacity;
            frame.rect_clipped(pill, RADIUS_ROW, fill.alpha(fill.a * alpha), bar);
            let clip = bar.intersect(pill);
            let center = (*right + UPDATE_ICON / 2.0 - 2.5, bar.y + bar.h / 2.0);
            button.draw_icon(frame, center, ink.alpha(ink.a * row.alpha * opacity), clip);
            if let Some(item) = row.item.filter(|_| opacity >= 1.0) {
                hits.push((pill.intersect(bar), item));
            }
        } else if let Some(item) = row.item.filter(|_| opacity >= 1.0) {
            // 可点击项与路径各段的样式相同：悬停时铺按钮底色，菜单打开时显示为按下状态。
            draw_button(
                frame,
                p,
                pill,
                bar,
                app.pointer.hover == Hover::Status(item),
                app.overlays.menu_button == Some(MenuButton::Status(item))
                    || (item == StatusItem::Branch
                        && app.branch_picker_from(crate::app::GitAnchor::Status))
                    || (item == StatusItem::Worktree && app.worktree_picker_from_status()),
            );
            hits.push((pill.intersect(bar), item));
        }
        // 内容靠右对齐（更新按钮除外，见下）。宽度过渡途中内容可能宽于占用宽度，超出部分不绘制，
        // 以免与左侧的项重叠。裁剪范围向左多留 `ICON_OVERHANG`：分支图标的线条略超出内容的左边，
        // 不留时会被裁去。
        let clip = bar.intersect(Rect::new(
            *right - ICON_OVERHANG,
            bar.y,
            w + ICON_OVERHANG,
            bar.h,
        ));
        // 更新按钮的文字紧跟在左端的图标后面，百分比按「100%」留出的空位在右边。
        let start = |content: f32| {
            if row.key == StatusKey::Update {
                *right
            } else {
                *right + w - content
            }
        };
        if let Some((text, content, alpha)) = &row.previous {
            let x = start(*content);
            draw_content(frame, app, x, bar, clip, text, row.key, alpha * opacity);
        }
        let (text, content) = &row.text;
        let x = start(*content);
        draw_content(frame, app, x, bar, clip, text, row.key, row.alpha * opacity);
        *right -= STATUS_GAP * row.share;
    }
}

/// 在 `x` 处绘制 `key` 一项的内容，不透明度为 `alpha`，超出 `clip` 的部分不绘制。
///
/// 工作树和分支的左侧是图标，右侧是下拉箭头。更新按钮的图标由 `draw_group` 画在按钮左端，
/// 这里只画文字，颜色随按钮的状态变化。
#[allow(clippy::too_many_arguments)]
fn draw_content(
    frame: &mut Frame<'_>,
    app: &App,
    x: f32,
    bar: Rect,
    clip: Rect,
    text: &str,
    key: StatusKey,
    alpha: f32,
) {
    if alpha <= 0.0 {
        return;
    }
    let p = &*app.palette;
    let fade = |c: Color| c.alpha(c.a * alpha);
    let hovered = app.pointer.hover == Hover::Status(StatusItem::Update);
    let ink = match update_button(app).filter(|_| key == StatusKey::Update) {
        Some(button) => button.colors(p, hovered).1,
        None => p.text_muted,
    };
    let picker = matches!(key, StatusKey::Branch | StatusKey::Worktree);
    let icon = match key {
        _ if picker => BRANCH_ICON,
        StatusKey::Update => UPDATE_ICON,
        _ => 0.0,
    };
    if picker {
        let cy = icon_center_y(app, bar, app.fonts.ui_small);
        let text_w = frame.measure(Font::ui(app.fonts.ui_small), text);
        if key == StatusKey::Branch {
            icons::branch_small(frame, (x + 4.0, cy), fade(p.text_muted), clip);
        } else {
            icons::folder_small(frame, (x + 4.0, cy), fade(p.text_muted), clip);
        }
        let arrow = (x + icon + text_w + 7.0, cy);
        icons::chevron(frame, arrow, 5.5, Direction::Down, fade(p.text_dim), clip);
    }
    let mut x = x + icon;
    if key == StatusKey::Branch {
        // 分支名后面和上游差的提交数：落后蓝色、领先绿色，其余文字的颜色不变。
        let (name, counts, rest) = branch_parts(text);
        x = ui_text_small(frame, app, x, bar, name, fade(ink), clip);
        if !counts.is_empty() {
            x += frame.measure(Font::ui(app.fonts.ui_small), " ");
        }
        let paint = |side| fade(git::track::ink(p, side));
        x = git::track::draw(frame, app, (x, bar), &counts, clip, paint);
        ui_text_small(frame, app, x, bar, rest, fade(ink), clip);
        return;
    }
    // 文字中的图标记号换成错误、警告图标，颜色与行号栏的问题圆点相同。
    let mut rest = text;
    while let Some(at) = rest.find([ERROR_MARK, WARNING_MARK]) {
        x = ui_text_small(frame, app, x, bar, &rest[..at], fade(ink), clip);
        let center = (
            x + 8.0 + MARK_INK / 2.0,
            icon_center_y(app, bar, app.fonts.ui_small),
        );
        if rest[at..].starts_with(ERROR_MARK) {
            icons::error(frame, center, fade(p.error), clip);
        } else {
            icons::warning(frame, center, fade(p.warning), clip);
        }
        x += MARK_ADVANCE;
        rest = &rest[at + ERROR_MARK.len_utf8()..];
    }
    ui_text_small(frame, app, x, bar, rest, fade(ink), clip);
}

/// 返回状态项文字 `text` 按小号界面字体绘制的宽度（逻辑像素），图标记号按 [`MARK_ADVANCE`] 计。
fn measure_marked(frame: &mut Frame<'_>, size: f32, text: &str) -> f32 {
    let is_mark = |c| c == ERROR_MARK || c == WARNING_MARK;
    let marks = text.chars().filter(|&c| is_mark(c)).count();
    let words: f32 = (text.split(is_mark))
        .map(|part| frame.measure(Font::ui(size), part))
        .sum();
    words + MARK_ADVANCE * marks as f32
}

/// 返回字数项的文字：没有选中文字时只写总字数，否则同时写选中的字数。
fn words_label(total: usize, selected: usize) -> String {
    match selected {
        0 => t!("workspace-status-words", count = total),
        n => t!(
            "workspace-status-words-selected",
            selected = n,
            count = total
        ),
    }
}

/// 返回语言服务器状态项的文字：状态文案，就绪时其后是错误、警告的图标记号和条数，没有的一项
/// 省略。
fn lsp_label(mut label: String, counts: Option<(usize, usize)>) -> String {
    use std::fmt::Write as _;
    let (errors, warnings) = counts.unwrap_or_default();
    for (mark, count) in [(ERROR_MARK, errors), (WARNING_MARK, warnings)] {
        if count > 0 {
            let _ = write!(label, "{mark}{count}");
        }
    }
    label
}

/// 状态栏上的更新按钮：按钮上显示点击会做什么，版本号、进度的细节和失败的原因在悬停提示里。
struct UpdateButton {
    /// 按钮左端的图标。
    icon: UpdateIcon,
    /// 按钮上的文字。
    label: String,
}

/// 更新按钮的图标，表示更新进行到哪一步。
#[derive(Clone, Copy, PartialEq, Eq)]
enum UpdateIcon {
    /// 找到了新版本，点击下载安装（macOS 上打开 Sparkle 的更新窗口）。
    Download,
    /// 正在下载，已下载的百分比。
    Progress(u8),
    /// 已经装好（Windows 上为已下载），点击重新启动。
    Restart,
    /// 下载或安装失败，点击重试。
    Retry,
}

impl UpdateButton {
    /// 返回按钮的底色和文字、图标的颜色；`hovered` 为鼠标是否在按钮上。
    ///
    /// 平时铺淡强调色，不和代码抢注意力；只有「重新启动」铺满强调色：更新要等这一步才完成。
    /// 「更新」悬停时也铺满，表示可以点；失败时铺淡的出错色（[`UPDATE_ERROR_TINT`]）。
    fn colors(&self, p: &Palette, hovered: bool) -> (Color, Color) {
        match self.icon {
            UpdateIcon::Restart => (p.accent_fill, p.text_on_accent),
            UpdateIcon::Download if hovered => (p.accent_fill, p.text_on_accent),
            UpdateIcon::Retry => {
                let (rest, hover) = UPDATE_ERROR_TINT;
                (p.error.alpha(if hovered { hover } else { rest }), p.error)
            }
            UpdateIcon::Download | UpdateIcon::Progress(_) => (p.selected, p.accent),
        }
    }

    /// 以 `center` 为中心、用 `color` 绘制按钮的图标。
    fn draw_icon(&self, frame: &mut Frame<'_>, center: (f32, f32), color: Color, clip: Rect) {
        match self.icon {
            UpdateIcon::Download => icons::download(frame, center, color, clip),
            UpdateIcon::Progress(percent) => {
                let track = color.alpha(color.a * 0.3);
                let fraction = f32::from(percent) / 100.0;
                icons::progress_ring(frame, center, fraction, color, track, clip);
            }
            UpdateIcon::Restart => icons::refresh(frame, center, color, clip),
            UpdateIcon::Retry => icons::warning(frame, center, color, clip),
        }
    }
}

/// 返回状态栏上的更新按钮；后台检查没有找到新版本时为 `None`。
///
/// macOS 上下载、安装和重新启动都在 Sparkle 的窗口里进行，按钮一直是「更新」。
fn update_button(app: &App) -> Option<UpdateButton> {
    use crate::winc::UpdateState;
    app.link.shared.update.borrow().as_ref()?;
    let (icon, label) = match &*app.link.shared.update_state.borrow() {
        UpdateState::Downloading(_, percent) => {
            (UpdateIcon::Progress(*percent), format!("{percent}%"))
        }
        UpdateState::Ready(_) => (
            UpdateIcon::Restart,
            t!("workspace-status-update-restart").to_owned(),
        ),
        UpdateState::InstallFailed(_) => (
            UpdateIcon::Retry,
            t!("workspace-status-update-retry").to_owned(),
        ),
        _ => (
            UpdateIcon::Download,
            t!("workspace-status-update").to_owned(),
        ),
    };
    Some(UpdateButton { icon, label })
}

/// 返回更新按钮的悬停提示：与「关于」页的更新状态相同，写明版本号、进度或失败的原因。
///
/// 找到新版本后再次检查失败时，按钮仍是「更新」，提示仍写找到的版本。
pub(in crate::view) fn update_tooltip(app: &App) -> Option<String> {
    use crate::winc::UpdateState;
    let version = app.link.shared.update.borrow().clone()?;
    let tip = match &*app.link.shared.update_state.borrow() {
        UpdateState::Downloading(..) | UpdateState::Ready(_) | UpdateState::InstallFailed(_) => {
            return Some(super::settings::update_status(app).0);
        }
        _ => t!("settings-updates-found", version = version.as_str()),
    };
    Some(tip)
}

/// 在状态栏所在的一行绘制 Vim 模式的命令行或查找：开头是 `:`、`/` 或 `?`，其后是输入框。
fn draw_command_line(app: &mut App, frame: &mut Frame<'_>) {
    let Some(mut field) = app.bars.goto_input.take() else {
        return;
    };
    let p = &*app.palette;
    let bar = app.layout.status;
    let title = match app.bars.prompt_kind {
        crate::app::PromptKind::VimSearch { forward: true } => "/",
        crate::app::PromptKind::VimSearch { forward: false } => "?",
        _ => ":",
    };
    let start = super::ui_text(frame, app, bar.x + 14.0, bar, title, p.text, bar) + 2.0;
    let area = Rect::new(start, bar.y, (bar.right() - 14.0 - start).max(0.0), bar.h);
    let focused = app.focus == crate::app::Focus::Prompt;
    let caret = super::fields::draw_bar_field(app, frame, area, &mut field, "", focused);
    app.bars.goto_input = Some(field);
    if caret.is_some() {
        app.ime.cursor = caret;
    }
    // 状态栏的各项没有绘制，不可点击。
    app.hits.crumbs = Vec::new();
    app.hits.status = Vec::new();
    app.hits.status_message = None;
    app.hits.status_buttons.clear();
    app.hits.plugin_status.clear();
}

/// 状态栏上的分支：分支名（分离头指针时是提交号），和上游有差异时加上落后的 `↓N`、领先的
/// `↑M`。
fn branch_label(status: &winc_editor::git::Status) -> Option<String> {
    use winc_editor::git::Head;
    let mut label = match status.head.as_ref()? {
        Head::Branch(name) => name.clone(),
        Head::Detached(oid) => format!("({oid})"),
    };
    for count in git::track::counts(status.ahead, status.behind) {
        label.push(' ');
        label.push_str(&count.text);
    }
    Some(label)
}

/// 把 [`branch_label`] 写出的文字（其后可以接着 ` · ` 和正在做的事）拆成分支名、提交数和其余
/// 的文字。Git 的分支名里没有空格，名字之后以空格隔开的 `↓N`、`↑M` 就是提交数。
fn branch_parts(text: &str) -> (&str, Vec<git::track::Count>, &str) {
    let name = text.split(' ').next().unwrap_or_default();
    let mut rest = &text[name.len()..];
    let mut counts = Vec::new();
    while let Some(word) = rest.strip_prefix(' ') {
        let word = word.split(' ').next().unwrap_or_default();
        let side = match word.chars().next() {
            Some('↓') => git::track::Side::Behind,
            Some('↑') => git::track::Side::Ahead,
            _ => break,
        };
        counts.push(git::track::Count {
            text: word.to_owned(),
            side,
        });
        rest = &rest[1 + word.len()..];
    }
    (name, counts, rest)
}

/// 在 `right` 左边排一个统一宽度的图标按钮，`right` 左移按钮宽度与 [`ITEM_GAP`]（乘以
/// `share`：开关模块时左边各项跟着滑动）；窄窗口下放不下时返回 `None`。
pub(super) fn icon_slot(bar: Rect, right: &mut f32, share: f32) -> Option<(Rect, (f32, f32))> {
    icon_slot_min(bar, right, share, bar.x + MIN_RIGHT_X)
}

/// 同 [`icon_slot`]，允许指定最左边界 `min_x`。
fn icon_slot_min(bar: Rect, right: &mut f32, share: f32, min_x: f32) -> Option<(Rect, (f32, f32))> {
    let w = ICON_BUTTON_W;
    let x = *right - w;
    let pill = Rect::new(x, bar.y + 4.0, w, bar.h - 8.0);
    if pill.x < min_x {
        return None;
    }
    *right -= (w + ITEM_GAP) * share;
    Some((pill, (x + w / 2.0, bar.y + bar.h / 2.0)))
}

/// 调试会话进行中或正在构建时，在状态栏绘制紧凑的状态胶囊；点击重新呼出调试面板。
fn draw_debug_status(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    right: &mut f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let Some((label, dot, tint, text_color)) = super::terminal::debug_status_badge(app) else {
        return;
    };
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small);
    let text_w = frame.measure(font, &label);
    let pill_w = text_w + super::terminal::STATUS_CHROME;
    let pill_h = 18.0;
    if *right - pill_w < bar.x + 120.0 {
        return;
    }
    let pill = Rect::new(
        *right - pill_w,
        bar.y + (bar.h - pill_h) / 2.0,
        pill_w,
        pill_h,
    );
    *right = pill.x - 6.0;
    let item = StatusItem::Debug;
    let hovered = app.pointer.hover == Hover::Status(item);
    let bg = if hovered { p.hover } else { tint };
    frame.rect_clipped(pill, pill_h / 2.0, bg, bar);
    let (pad, size) = (super::terminal::STATUS_PAD, super::terminal::STATUS_DOT);
    let dot_r = Rect::new(pill.x + pad, pill.y + (pill.h - size) / 2.0, size, size);
    frame.rect_clipped(dot_r, size / 2.0, dot, bar);
    let color = if hovered && text_color == p.text_muted {
        p.text
    } else {
        text_color
    };
    let x = dot_r.right() + super::terminal::STATUS_GAP;
    ui_text_small(frame, app, x, pill, &label, color, bar);
    hits.push((pill.intersect(bar), item));
}

/// 绘制状态栏上 Agent 停靠栏开关：开启或激活时显示在 Git 面板按钮左侧，运行或待审批时右上角带提示圆点。
fn draw_agent_toggle(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    right: &mut f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let p = &*app.palette;
    let enabled = app.agent_button();
    let share = app.motion.module_fx.agent.share(enabled);
    if share <= 0.0 {
        return;
    }
    let opacity = app.motion.module_fx.agent.opacity(enabled);
    let item = StatusItem::Agent;
    let Some((pill, center)) = icon_slot(bar, right, share) else {
        return;
    };
    let hovered = enabled && app.pointer.hover == Hover::Status(item);
    frame.with_opacity(opacity, |frame| {
        draw_button(frame, p, pill, bar, hovered, false);
    });
    let lit = app.agent.open || hovered;
    let color = if lit { p.text } else { p.text_muted };
    icons::chat(frame, center, color.alpha(opacity), bar);
    let waiting = app.agent.permission.is_some()
        || app.agent.elicitation.is_some()
        || app
            .agent
            .parallel_sessions
            .values()
            .any(|s| s.permission.is_some() || s.elicitation.is_some());
    if waiting || app.agent.busy {
        let dot = if waiting { p.warning } else { p.accent };
        let at = Rect::new(pill.right() - 7.0, pill.y + 2.0, 5.0, 5.0);
        frame.rect_clipped(at, 2.5, dot.alpha(opacity), bar);
    }
    if enabled {
        hits.push((pill, item));
    }
}

/// 绘制状态栏上插件面板页面的开关：每个面板页面一个，从左到右按插件和页面的顺序排列。图标是
/// 页面自己的图标，页面显示在面板中时亮，否则灰。`right` 是左边剩下的右沿，画完后左移，位置
/// 记入 `hits`。
fn draw_plugin_panel_toggles(
    app: &App,
    frame: &mut Frame<'_>,
    bar: Rect,
    right: &mut f32,
    min_x: f32,
    hits: &mut Vec<(Rect, StatusItem)>,
) {
    let p = &*app.palette;
    for at in (0..app.plugin_panel_page_count()).rev() {
        let Some((pill, center)) = icon_slot_min(bar, right, 1.0, min_x) else {
            break;
        };
        let item = StatusItem::PluginPanel(at);
        let hovered = app.pointer.hover == Hover::Status(item);
        draw_button(frame, p, pill, bar, hovered, false);
        let lit = app.plugin_panel_page_shown(at) || hovered;
        let color = if lit { p.text } else { p.text_muted };
        app.draw_panel_page_icon(frame, at, center, color, bar);
        hits.push((pill.intersect(bar), item));
    }
}
