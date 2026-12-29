//! 侧栏顶部的「文件」「搜索」视图切换按钮，以及全局搜索面板的绘制。

use std::f32::consts::FRAC_PI_2;

use cpui_render::{Font, Frame, Rect};
use winc_i18n::t;

use super::*;
use crate::app::{Focus, OutlineTarget, PickerPart, ResultRow, SearchHistorySource, SyncState};
use winc_layout::{
    PANEL_CHEVRON, PANEL_LEFT, PANEL_TEXT, PanelButton, PanelParts, PanelTool, RowAction,
    SearchButton, SidebarView, row_actions,
};

mod results;
use results::*;
mod tips;
pub(in crate::view) use tips::tooltip;
mod overflow;
mod terminal_tips;
mod tree;

use overflow::{actions_lag, draw_text, file_text, moved_back, sync_name, text_width};
pub(in crate::view) use overflow::{
    draw_result_overflow, draw_result_overflow_closing, result_overflow,
};

/// 视图切换里的图标比原大小略小（约占 13 逻辑像素，放在 22 逻辑像素的一段里四周留出 4.5）。
const VIEW_ICON: f32 = 0.93;

/// 结果行上悬停按钮左侧渐隐区域的宽度（逻辑像素，取自调参）。
///
/// 其下的文本在该区域内逐渐淡出，而不是被直接截断。
const COVER_FADE: f32 = 20.0;

/// 绘制顶栏里侧栏开关右边的视图切换（文件、搜索、提交）。
///
/// 各段放在一条浅灰的底槽里，当前视图那一段凸起来：浅色配色里是白底、一圈细边，深色配色里比
/// 底槽亮一档；图标都是线条风格、同一个颜色，选中靠凸起的底分辨。悬停的那一段铺浅色，提示写
/// 名字和快捷键。有未提交的改动时「提交」那一段右上角是一个强调色的小圆点。
/// 侧栏收起、动画途中超出侧栏的部分不绘制。
pub(super) fn draw_view_tabs(app: &App, frame: &mut Frame<'_>) {
    let p = &*app.palette;
    let clip = app.layout.sidebar;
    let tabs = app.sidebar_tabs();
    let (Some(first), Some(last)) = (tabs.clone().next(), tabs.clone().last()) else {
        return;
    };
    let track = Rect::new(
        first.0.x - 2.0,
        first.0.y - 2.0,
        last.0.right() - first.0.x + 4.0,
        first.0.h + 4.0,
    );
    frame.rect_clipped(track, RADIUS_TAB, p.hover, clip);
    let track_bg = over(p.sidebar_bg, p.hover);
    let (raised, edge) = segment_colors(p, track_bg);

    // 凸起的那一段：切换视图时从上一个视图的位置滑过来（`Sidebar::view_slide`），先绘制，
    // 图标压在上面。
    let at = |view: SidebarView| tabs.clone().find(|t| t.1 == view).map(|t| t.0);
    if let Some(to) = at(app.panels.sidebar.view) {
        let slot = match app
            .panels
            .sidebar
            .view_slide
            .and_then(|(from, clock)| Some((at(from)?, clock)))
        {
            Some((from, clock)) => Rect::new(clock.between(from.x, to.x), to.y, to.w, to.h),
            None => to,
        };
        frame.rect_clipped(slot, RADIUS_ROW, edge, clip);
        frame.rect_clipped(slot.inset(0.5, 0.5), RADIUS_ROW - 0.5, raised, clip);
    }

    for (rect, view) in tabs {
        let on = app.panels.sidebar.view == view;
        let hovered = app.pointer.hover == Hover::ViewTab(view);
        // 图标外圈（改动小圆点的隔圈）用这一段的底色。
        let base = if on {
            raised
        } else if hovered {
            frame.rect_clipped(rect, RADIUS_ROW, p.hover, clip);
            over(track_bg, p.hover)
        } else {
            track_bg
        };
        // 选中的一段靠凸起的底分辨，图标与其他段一样用淡一档的字色；悬停时才加深。若选中段
        // 用正文色，选中的图标会明显重于相邻的几段。
        let color = if hovered { p.text } else { p.text_muted };
        // 模块的视图出现、消失途中（`App::view_tab_share`）这一段按比例变窄，图标跟着淡入淡出、
        // 从小到大，只绘制在这一段里，不压到旁边。
        let share = app.view_tab_share(view);
        let (color, scale, clip) = if share < 1.0 {
            let opacity = app.view_tab_opacity(view);
            let color = color.alpha(color.a * opacity);
            (color, VIEW_ICON * (0.6 + 0.4 * share), rect.intersect(clip))
        } else {
            (color, VIEW_ICON, clip)
        };
        match view {
            SidebarView::Files => icons::files(frame, center(rect), scale, color, clip),
            SidebarView::Search => icons::search(frame, center(rect), scale, color, clip),
            SidebarView::Commit => icons::git(frame, center(rect), scale, color, clip),
            SidebarView::Agent => icons::chat(frame, center(rect), color, clip),
            SidebarView::Plugin(id) => {
                app.draw_plugin_view_icon(frame, id, center(rect), color, clip)
            }
        }
        let changed = match view {
            SidebarView::Commit => share >= 1.0 && app.commit_count_text().is_some(),
            SidebarView::Plugin(id) => app.plugin_view_badge(id),
            _ => false,
        };
        if changed {
            draw_change_dot(frame, p, rect, base, clip);
        }
    }
}

/// 分段控件里凸起那一段的底色和细边：浅色配色是叠了 [`SEGMENT_LIGHT`] 白色的卡片底色、淡黑边；
/// 深色配色是比底槽 `track` 亮一档的灰、淡白边。
///
/// 都是不透明色，叠在底槽上不会透出下面。浅色配色的卡片近白时凸起的一段接近纯白；卡片带颜色
/// （例如米色）时同样偏向该颜色，不显得突兀。
pub(in crate::view) fn segment_colors(p: &Palette, track: Color) -> (Color, Color) {
    let white = Color::hex(0xFFFFFF);
    if p.dark {
        let raised = over(track, white.alpha(0.09));
        (raised, over(track, white.alpha(0.14)))
    } else {
        let raised = over(p.editor_bg, white.alpha(SEGMENT_LIGHT));
        (raised, over(track, Color::hex(0x000000).alpha(0.08)))
    }
}

/// 浅色配色中分段控件凸起的一段在卡片底色上叠加的白色不透明度（0 到 1）。
///
/// 取自调参：内置浅色配色的卡片叠加后每个通道与纯白相差不超过 6（最暖的 `#F7F4EE` 为
/// `#FDFCFA`）；米色卡片 `#F2E5BC` 叠加后为 `#FBF7EB`，仍明显亮于底槽。
const SEGMENT_LIGHT: f32 = 0.7;

/// 在图标按钮 `button` 的右上角、图标外面绘制一个强调色的小圆点，表示有未提交的改动；外面
/// 一圈按钮底色 `ring`，与按钮底色隔开。
///
/// 具体几个改动写在悬停提示和列表的组标题里。
///
/// 圆点放在图标（中心 ±7 逻辑像素）与按钮边（±14 逻辑像素）之间：压在图标上会遮住 Git 图标
/// 右上的提交标记。
fn draw_change_dot(frame: &mut Frame<'_>, p: &Palette, button: Rect, ring: Color, clip: Rect) {
    let (cx, cy) = center(button);
    let r = 2.5;
    // 段是横着的长方形：圆点放在图标右上、段里面，不伸到底槽外。
    let (x, y) = (cx + 11.5, cy - 6.5);
    let dot = Rect::new(x - r, y - r, 2.0 * r, 2.0 * r);
    frame.rect_clipped(dot.inset(-1.5, -1.5), r + 1.5, ring, clip);
    frame.rect_clipped(dot, r, p.accent, clip);
}

/// 绘制全局搜索面板，返回有焦点的输入框的光标矩形（供输入法候选框定位）。
pub(super) fn draw_panel(app: &mut App, frame: &mut Frame<'_>) -> Option<Rect> {
    app.sync_result_rows();
    // 查找、替换输入框随内容长高：先按框的宽度折好行（宽度和高度无关），框的高度按行数定，
    // 绘制时继续使用折好的行。
    let wraps = {
        let parts = app.panel_parts();
        let width = parts.query_text_area().w;
        let (query_focused, replace_focused) = (
            app.focus == Focus::GlobalQuery,
            app.focus == Focus::GlobalReplace,
        );
        let mut query = std::mem::take(&mut app.panels.global.query);
        let mut replace = std::mem::take(&mut app.panels.global.replace);
        let wraps = (
            wrap_ui_area(app, frame, width, &mut query, query_focused),
            wrap_ui_area(app, frame, width, &mut replace, replace_focused),
        );
        app.panels.global.query = query;
        app.panels.global.replace = replace;
        wraps
    };
    app.set_search_field_lines((wraps.0.lines(), wraps.1.lines()));
    let parts = app.panel_parts();
    draw_panel_header(app, frame, &parts);

    // 绘制输入框时需要更新其中记录的几何信息：先将输入框从 `app` 中取出，绘制后放回。
    let mut fields = [
        std::mem::take(&mut app.panels.global.query),
        std::mem::take(&mut app.panels.global.replace),
        std::mem::take(&mut app.panels.global.include),
        std::mem::take(&mut app.panels.global.exclude),
    ];
    let caret = draw_panel_inputs(app, frame, &parts, &mut fields, wraps);
    let [query, replace, include, exclude] = fields;
    app.panels.global.query = query;
    app.panels.global.replace = replace;
    app.panels.global.include = include;
    app.panels.global.exclude = exclude;

    draw_summary(app, frame, &parts);
    draw_results(app, frame, &parts);

    caret
}

/// 绘制面板第一行右端的工具按钮（左边是共用的项目和分支）。
fn draw_panel_header(app: &App, frame: &mut Frame<'_>, parts: &PanelParts) {
    let p = &*app.palette;
    let header = parts.header;

    for (rect, tool) in parts.tools {
        if rect.w == 0.0 {
            continue;
        }
        let enabled = app.panel_tool_enabled(tool);
        let open = tool == PanelTool::More
            && app.overlays.menu_button == Some(crate::app::MenuButton::SearchMore);
        let hovered = enabled && app.pointer.hover == Hover::Panel(PanelButton::Tool(tool));
        draw_button(frame, p, rect, header, hovered, open);

        let color = match (enabled, hovered || open) {
            (false, _) => p.text_dim,
            (true, true) => p.text,
            (true, false) => p.text_muted,
        };
        let c = center(rect);

        match tool {
            PanelTool::More => icons::more(frame, c, color, header),
            PanelTool::Refresh => icons::refresh(frame, c, color, header),
            PanelTool::Clear => icons::clear_results(frame, c, color, header),
            PanelTool::OpenInEditor => icons::open_file(frame, c, color, header),
            PanelTool::OpenDialog => icons::float_window(frame, c, color, header),
            // 图标是点击后换成的显示方式，同日志里文件列表的开关。
            PanelTool::Layout if app.search_tree() => icons::list_view(frame, c, color, header),
            PanelTool::Layout => icons::tree_view(frame, c, color, header),
            PanelTool::CollapseAll if app.panels.global.all_collapsed() => {
                icons::expand_all(frame, c, color, header);
            }
            PanelTool::CollapseAll => icons::collapse_all(frame, c, color, header),
        }
    }
}

/// 侧栏里的输入框，见 [`field_box`]。
fn draw_field_box(app: &App, frame: &mut Frame<'_>, rect: Rect, focused: bool, error: bool) {
    field_box(app, frame, rect, app.palette.sidebar_bg, focused, error);
}

/// 绘制查找、替换、包含、排除四个输入框及其旁边的按钮，返回有焦点的输入框的光标矩形。
fn draw_panel_inputs(
    app: &App,
    frame: &mut Frame<'_>,
    parts: &PanelParts,
    [query, replace, include, exclude]: &mut [TextField; 4],
    (query_wrap, replace_wrap): (AreaWrap, AreaWrap),
) -> Option<Rect> {
    let p = &*app.palette;
    let g = &app.panels.global;
    let panel = app.panel_rect();
    let hovered = |button| app.pointer.hover == Hover::Panel(button);
    let error = g.engine.error().is_some() && g.due.is_none();

    let focused = app.focus == Focus::GlobalQuery;
    draw_field_box(app, frame, parts.query, focused, error);

    // 输入框左端是展开替换的箭头。
    draw_button(
        frame,
        p,
        parts.expand,
        panel,
        hovered(PanelButton::Expand),
        false,
    );
    // 箭头按替换行展开的比例从朝右旋转到朝下。
    let turned = g.replace_share() * FRAC_PI_2;
    icons::chevron_turned(
        frame,
        center(parts.expand),
        6.5,
        turned,
        p.text_muted,
        panel,
    );

    crate::view::find_bar::draw_history_button(
        app,
        frame,
        parts.history,
        panel,
        hovered(PanelButton::History),
        SearchHistorySource::Panel,
    );

    // 过渡途中文字按过渡结束后的高度排版，只绘制在当前的框内。
    let (query_h, replace_h) = g.settled_field_heights();
    let lines = |area: Rect, height: f32| {
        // 文字行在第一行的高度上居中。
        let pad = (winc_layout::PANEL_FIELD - AREA_LINE) / 2.0;
        Rect::new(area.x, area.y + pad, area.w, height - 2.0 * pad)
    };
    let area = lines(parts.query_text_area(), query_h);
    let mut caret = frame.within(parts.query, |frame| {
        draw_ui_area(
            app,
            frame,
            area,
            query,
            query_wrap,
            t!("workspace-search-placeholder"),
            focused,
        )
    });

    let toggles = [
        (
            parts.case_toggle,
            g.case_sensitive,
            hovered(PanelButton::Case),
        ),
        (parts.word_toggle, g.whole_word, hovered(PanelButton::Word)),
        (parts.regex_toggle, g.regex, hovered(PanelButton::Regex)),
    ];
    draw_search_options(app, frame, toggles, panel);

    // 输入框最右端是「过滤」：展开了包含、排除，或者包含、排除不为空时用强调色。
    let button = parts.details;
    let folder = app.editor.workspace.is_some();
    let active = g.details_open
        || (folder && (g.include_ignored || g.open_only))
        || g.mask_applied()
        || !g.exclude.text().is_empty();
    draw_button(
        frame,
        p,
        button,
        panel,
        hovered(PanelButton::Details),
        g.details_open,
    );
    let color = if active { p.accent } else { p.text_muted };
    icons::filter(frame, center(button), color, panel);

    // 展开、收起途中只绘制露出的部分（`replace_band`），并按展开比例淡入淡出。
    if parts.replace.h > 0.0 {
        let c = frame.within(reveal(parts.replace_band), |frame| {
            frame.with_opacity(g.replace_share(), |frame| {
                let focused = app.focus == Focus::GlobalReplace;
                draw_field_box(app, frame, parts.replace, focused, false);
                let area = lines(
                    PanelParts::text_area(parts.replace, parts.replace_all.x),
                    replace_h,
                );
                let c = frame.within(parts.replace, |frame| {
                    draw_ui_area(
                        app,
                        frame,
                        area,
                        replace,
                        replace_wrap,
                        t!("workspace-search-replace-placeholder"),
                        focused,
                    )
                });

                // 全部替换：图标按钮，与上一行的正则开关在水平方向上对齐；没有结果时置灰。
                let button = parts.replace_all;
                let enabled = g.engine.total() > 0;

                draw_button(
                    frame,
                    p,
                    button,
                    panel,
                    enabled && hovered(PanelButton::ReplaceAll),
                    false,
                );

                let color = if enabled { p.text_muted } else { p.text_dim };
                icons::replace_all(frame, center(button), color, panel);
                c
            })
        });
        caret = caret.or(c);
    }

    // 包含、排除：输入框内左侧是淡色的标签，其后才是输入区，标签不另占一行。
    if parts.include.h > 0.0 {
        let fields = [
            (
                parts.include,
                include,
                Focus::GlobalInclude,
                t!("workspace-search-include"),
                t!("workspace-search-include-example"),
            ),
            (
                parts.exclude,
                exclude,
                Focus::GlobalExclude,
                t!("workspace-search-exclude"),
                t!("workspace-search-exclude-example"),
            ),
        ];
        let glob_error = error && g.engine.is_filter_error();

        let c = frame.within(reveal(parts.details_band), |frame| {
            frame.with_opacity(g.details_share(), |frame| {
                let mut caret = None;
                for (rect, field, focus, title, placeholder) in fields {
                    let focused = app.focus == focus;
                    let error = glob_error && !field.text().is_empty();
                    draw_field_box(app, frame, rect, focused, error);
                    let title_x = rect.x - 8.0 + PANEL_LEFT;
                    let end = ui_text_small(frame, app, title_x, rect, title, p.text_muted, rect);
                    // 两个输入框的右端各让给一个开关：「仅在打开的文件中搜索」「也搜索被忽略的
                    // 文件」。
                    let right = if focus == Focus::GlobalExclude {
                        parts.ignored_toggle.x - 2.0
                    } else {
                        parts.mask_toggle.x - 2.0
                    };
                    let area = Rect::new(end + 8.0, rect.y, (right - end - 8.0).max(0.0), rect.h);
                    let c = draw_bar_field(app, frame, area, field, placeholder, focused);
                    caret = caret.or(c);
                }
                // 文件掩码开关：打开时有底色，掩码有内容时再用强调色。关掉时文字留着。
                let button = parts.mask_toggle;
                let hover = hovered(PanelButton::Mask);
                draw_button(frame, p, button, panel, hover, !g.mask_off);
                let color = if g.mask_applied() {
                    p.accent
                } else {
                    p.text_muted
                };
                icons::wildcard(frame, center(button), color, panel);
                // 没有打开目录时两个开关宽度为 0，不绘制（见 `PanelParts::new`）。
                if folder {
                    let button = parts.ignored_toggle;
                    let on = g.include_ignored;
                    draw_button(frame, p, button, panel, hovered(PanelButton::Ignored), on);
                    let color = if on { p.accent } else { p.text_muted };
                    icons::ignored_files(frame, center(button), color, panel);
                    let button = parts.open_toggle;
                    let on = g.open_only;
                    draw_button(frame, p, button, panel, hovered(PanelButton::OpenOnly), on);
                    let color = if on { p.accent } else { p.text_muted };
                    icons::open_files(frame, center(button), color, panel);
                }
                caret
            })
        });
        caret = caret.or(c);
    }

    caret
}

/// 返回展开、收起途中输入框可绘制的范围：露出的部分 `band`，下沿多留 1 像素。
///
/// 焦点和出错的外圈由 `field_box` 绘制在输入框外 1 像素处；不留出这 1 像素时，
/// 完全展开后最下面一个输入框外圈的底边会被裁掉。
fn reveal(band: Rect) -> Rect {
    Rect::new(band.x, band.y, band.w, band.h + 1.0)
}

/// 绘制结果统计行：显示「3 个文件中有 12 个结果」等统计，或搜索中、没有结果、出错的状态。
///
/// 没有内容时这一行不占空间（`parts.summary` 高度为 0），不绘制。
fn draw_summary(app: &App, frame: &mut Frame<'_>, parts: &PanelParts) {
    if parts.summary.h <= 0.0 {
        return;
    }
    let p = &*app.palette;
    let g = &app.panels.global;
    let engine = &g.engine;
    let row = parts.summary;
    let files = engine.results.len();
    let total = engine.total();
    let searching = engine.is_running() || g.due.is_some();

    let (text, color) = if let Some(error) = engine.error().filter(|_| g.due.is_none()) {
        (error.to_owned(), p.error)
    } else if g.query.text().is_empty() {
        (String::new(), p.text_dim)
    } else if searching && total == 0 {
        (t!("workspace-search-searching").to_owned(), p.text_dim)
    } else {
        // 截断了、有行因正则回溯过多而放弃查找，或远端没能搜完：计数是下限。
        let more = if engine.is_truncated() || engine.gave_up() || engine.remote_failed() {
            "+"
        } else {
            ""
        };
        let text = if searching {
            t!(
                "workspace-search-summary-searching",
                files = files,
                total = total,
                more = more
            )
        } else {
            t!(
                "workspace-search-summary",
                files = files,
                total = total,
                more = more
            )
        };
        // 没有语义引用能力时按名字搜索，结果中也可能包含同名的其他符号。
        let text = if g.saved_options.is_some() {
            t!("workspace-search-text-matches", summary = text.as_str())
        } else {
            text
        };
        (text, p.text_muted)
    };

    // 文本与输入框里的文字对齐。
    let x = row.x + PANEL_LEFT;
    let max = (parts.query.right() - x).max(0.0);
    let text = ellipsize(frame, &text, app.fonts.ui_small, max);
    ui_text_small(frame, app, x, row, &text, color, row);
}

/// 结果行右端那一格：匹配数、行号和悬停时浮出的按钮共用一条右边和一条上下中线，按钮出来时
/// 原地顶替匹配数、行号，左边的文字不动。
struct RowEnd {
    /// 最右一个按钮（「从结果中移除」）的位置（`row_actions`）。
    slot: Rect,
    /// 数字在这一格里左右留的空：一位数正好居中，多一位往左长一位。
    pad: f32,
    /// 行号一栏的宽度：结果里最大的行号有几位就留几位，各匹配行一样宽，右对齐。
    numbers: f32,
    /// 按钮浮出来了（悬停或选中），匹配数、行号不绘制。
    covered: bool,
}

/// 返回 `fg` 叠在不透明的 `bg` 上得到的颜色，结果不透明。
///
/// 用于绘制与下层完全相同的底色，以遮盖其上的文本。
pub(in crate::view) fn over(bg: Color, fg: Color) -> Color {
    let mix = |b: f32, f: f32| b + (f - b) * fg.a;
    Color {
        r: mix(bg.r, fg.r),
        g: mix(bg.g, fg.g),
        b: mix(bg.b, fg.b),
        a: 1.0,
    }
}
