//! 设置浮层（⌘,）的绘制：遮住整个窗口的模态卡片，左侧是分类栏，右侧是当前页。
//!
//! 分类、滚动位置和控件状态来自 `app::settings`；本模块按 [`SettingsLayout`] 给出的
//! 几何绘制，并记录当前页中各控件的可点击区域。

mod rows;
use rows::*;
mod inputs;
use inputs::*;
mod agent_embed;
mod keys;
mod plugins;
mod themes;

pub(crate) use plugins::CachedMdLayout;
use themes::{draw_icon_grid, draw_theme_grid};

use std::borrow::Cow;

use cpui_render::{Color, Font, Frame, Rect, Stroke};

use super::*;
use crate::app::DialogCache;
use crate::app::Focus;
use crate::icons::Direction;
use winc_config::ThemeChoice;
use winc_i18n::t;
use winc_layout::{
    ActionButton, PLUGIN_SETTING_INDENT, ProductParts, Setting, SettingControl, SettingRow,
    SettingsLayout, SettingsPage, SettingsPart, StepperParts, THEME_CHOICES, settings_thumb,
    theme_segment,
};

/// 返回设置浮层的布局：绘制期间渲染器不在 `App` 中，文字改用 `frame` 量宽度。
fn layout(app: &App, frame: &mut Frame<'_>) -> SettingsLayout {
    app.settings_layout_with(&mut |text, kind| frame.measure(app.settings_font(kind), text))
}

/// 绘制设置浮层：遮罩、卡片、分类栏、标题和当前页的内容。
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>) {
    let layout = layout(app, frame);
    if app.settings.motion.is_some() {
        // 动画开头：底下的窗口已绘制完成，保存为快照；再绘制一张原大、不透明的卡片并保存，
        // 之后恢复底下的窗口。后续每帧直接用这两张快照（`draw_cached`），不必每帧重绘整个窗口
        // 和整张卡片（在 2× 缩放的屏幕上每帧需要二三十毫秒，动画只有几帧，会明显掉帧）。
        let base = frame.capture(frame.bounds());
        draw_dialog(app, frame, &layout);
        let card = frame.capture(layout.card);
        app.settings.cache = Some(DialogCache { base, card });
        draw_motion(app, frame, &layout);
        return;
    }

    // 遮罩颜色很淡，只略微压暗下层内容，卡片自身靠阴影浮起。遮罩铺满整个窗口（与动画途中相同），
    // 卡片移到哪里，下方都已压暗。
    let p = &*app.palette;
    frame.rect(app.layout.window, p.scrim_strong);
    // 开始滚动或拖动时保存已绘制的窗口和遮罩，期间不再重绘（`draw_scrolling`）。
    if app.settings.scrolled_at.is_some() && app.settings.scroll_base.is_none() {
        app.settings.scroll_base = Some(frame.capture(frame.bounds()));
    }
    super::draw_card_frame(frame, p, layout.card, RADIUS_CARD);
    draw_dialog(app, frame, &layout);
}

/// 绘制设置页滚动或拖动期间的一帧：恢复保存的窗口画面（含遮罩），只重绘卡片，返回 `true`。
///
/// 没有快照，或窗口尺寸、缩放比例已变化时返回 `false`，由调用方完整绘制并重新保存快照。
pub(crate) fn draw_scrolling(app: &mut App, frame: &mut Frame<'_>) -> bool {
    if !app.settings_reuses_base(frame.bounds(), frame.scale()) {
        return false;
    }
    let Some(base) = app.settings.scroll_base.take() else {
        return false;
    };
    // `tint` 全透明时 `restore_tinted` 原样恢复快照。
    frame.restore(&base, app.palette.scrim_strong.alpha(0.0));
    app.settings.scroll_base = Some(base);
    let layout = layout(app, frame);
    super::draw_card_frame(frame, &app.palette, layout.card, RADIUS_CARD);
    draw_dialog(app, frame, &layout);
    true
}

/// 设置浮层出现、消失的动画途中：有开头存下的快照时，直接拿来绘制这一帧，返回 `true`；没有
/// 快照或窗口尺寸、缩放倍数变化时返回 `false`，仍然绘制（绘制时重新保存快照）。
pub(crate) fn draw_cached(app: &mut App, frame: &mut Frame<'_>) -> bool {
    if app.settings.motion.is_none() {
        return false;
    }
    let layout = layout(app, frame);
    let scale = frame.scale();
    let fresh =
        app.settings.cache.as_ref().is_some_and(|c| {
            c.base.covers(frame.bounds(), scale) && c.card.covers(layout.card, scale)
        });
    if !fresh {
        return false;
    }
    draw_motion(app, frame, &layout);
    true
}

/// 绘制动画途中的一帧：恢复底下的窗口、压上淡入淡出的遮罩（一次绘制完成）；卡片当作一个图层叠
/// 上去，与 `⌘P` 面板、输入条用同一套方式（`super::blend_card`、`dialog_curve`）。
fn draw_motion(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &*app.palette;
    let curve = match app.settings.motion {
        Some((opening, clock)) => crate::app::animation::dialog_curve(opening, clock),
        None => (1.0, 1.0),
    };
    let Some(cache) = &app.settings.cache else {
        return;
    };
    // 卡片半透明时，透过卡片看到的下层也该压暗：遮罩铺满整个窗口。
    frame.with_opacity(curve.0, |frame| frame.restore(&cache.base, p.scrim_strong));
    super::blend_card(frame, p, (layout.card, &cache.card), RADIUS_CARD, curve);
}

/// 绘制独立设置窗口：铺满整个窗口，左侧分类栏与右侧内容区以细分隔线相接，不画遮罩与卡片阴影。
pub(super) fn draw_standalone(app: &mut App, frame: &mut Frame<'_>) {
    let layout = layout(app, frame);
    let p = &*app.palette;
    frame.rect(layout.card, p.editor_bg);
    frame.rect(layout.nav, p.group_bg);
    frame.rect(
        Rect::new(layout.nav.right() - 1.0, layout.card.y, 1.0, layout.card.h),
        p.separator,
    );
    draw_dialog_contents(app, frame, &layout);
}

/// 绘制设置卡片：两栏、标题和当前页的内容。
fn draw_dialog(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &*app.palette;

    // 分为两栏：左侧用分组的底色，右侧用编辑区底色，中间不绘制分隔线。阴影和细边另行绘制。
    frame.rounded(layout.card, RADIUS_CARD, p.editor_bg);
    let r = RADIUS_CARD;
    frame.rect_clipped(layout.nav, [r, 0.0, 0.0, r], p.group_bg, layout.card);
    draw_dialog_contents(app, frame, layout);
}

/// 绘制设置两栏内的搜索框、分类导航、标题栏与正文内容（卡片模式与独立窗口共用）。
fn draw_dialog_contents(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let search_caret = draw_search(app, frame, layout);
    frame.within(layout.nav_body, |frame| draw_nav(app, frame, layout));
    // 分类放不下时，列表右侧的滚动条与正文的相同：滚动时或鼠标移到右边缘时显示。
    let thumb = settings_thumb(layout.nav_body, layout.nav_scroll, layout.nav_max_scroll);
    let area = thumb.map(|_| layout.nav_body);
    let look = app.scrollbar_look(ScrollArea::SettingsNav, 0, layout.nav_scroll, area);
    if let Some(thumb) = thumb {
        let color = look.color(app.palette.scrollbar, app.palette.scrollbar_active);
        frame.rounded(thumb, 2.0, color);
    }
    if let Some(subpage) = app.settings_agent_subpage() {
        agent_embed::draw_header(app, frame, layout, subpage);
    } else {
        draw_header(app, frame, layout);
    }
    let tools_caret = (layout.row(Setting::InstallPlugin).copied())
        .and_then(|row| plugins::draw_toolbar(app, frame, &row, layout.header));

    // 滚动内容被限制在标题下方的区域内：滚到上方的行不会压在标题上，滚到下方的行不会绘制到
    // 卡片之外。「快捷键」页的搜索框在标题行中，由该页自行裁剪。
    let caret = if let Some(subpage) = app.settings_agent_subpage() {
        frame.within(layout.body, |frame| {
            agent_embed::draw_body(app, frame, layout.body, subpage)
        })
    } else if layout.page == SettingsPage::Keys && !layout.searching {
        keys::draw(app, frame, layout.body)
    } else if let Some(split) = &layout.plugin_split {
        if split.list.w > 0.0 || split.detail.w > 0.0 {
            plugins::draw_split_body(app, frame, layout, split)
        } else {
            plugins::draw_tab_bar(app, frame, layout, split);
            frame.within(split.content, |frame| draw_body(app, frame, layout))
        }
    } else {
        frame.within(layout.body, |frame| draw_body(app, frame, layout))
    };
    let caret = caret.or(search_caret).or(tools_caret);
    if caret.is_some() {
        app.ime.cursor = caret;
    }
}

fn draw_search(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) -> Option<Rect> {
    let focused = app.focus == Focus::SettingsSearch;
    let area = draw_search_box(app, frame, layout.search, app.palette.group_bg, focused);
    let mut field = std::mem::take(&mut app.settings.search);
    let placeholder = t!("settings-search-placeholder");
    let caret = crate::view::draw_bar_field(app, frame, area, &mut field, placeholder, focused);
    app.settings.search = field;
    caret
}

/// 绘制搜索框的边框和图标，返回输入文字的区域。
fn draw_search_box(
    app: &App,
    frame: &mut Frame<'_>,
    search: Rect,
    base: Color,
    focused: bool,
) -> Rect {
    let p = &*app.palette;
    field_box(app, frame, search, base, focused, false);
    let cy = search.y + search.h / 2.0;
    icons::magnifier(frame, (search.x + 14.0, cy), p.text_dim, search);
    let x = search.x + 26.0;
    Rect::new(x, search.y, (search.right() - 8.0 - x).max(0.0), search.h)
}

/// 绘制分类栏：每项一个图标加名称，行样式与文件树的行相同：当前页铺选中底色，悬停的项铺淡底色。
fn draw_nav(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    for &(page, row) in &layout.pages {
        // 「语言服务器」「Git」「终端」「调试」「远程」五项随各自的模块淡入淡出（`App::track_modules`），
        // 高度在布局中按显示比例收放；图标和文字仍按整行的高度居中，不随高度挤压。
        let opacity = match page {
            SettingsPage::Terminal => app
                .motion
                .module_fx
                .terminal
                .opacity(app.terminal_enabled()),
            SettingsPage::Git => app.motion.module_fx.git.opacity(app.git_enabled()),
            SettingsPage::Remote => app.motion.module_fx.remote.opacity(app.remote_enabled()),
            SettingsPage::LanguageServices => app.motion.module_fx.lsp.opacity(app.lsp_enabled()),
            SettingsPage::Debug => app.motion.module_fx.debug.opacity(app.debug_enabled()),
            _ => 1.0,
        };
        let full = Rect::new(row.x, row.y, row.w, SETTINGS_NAV_ROW);
        frame.with_opacity(opacity, |frame| {
            draw_nav_row(app, frame, layout, page, row, full);
        });
    }
}

/// 绘制分类栏中的一项：`row` 是该项当前占的区域（底色），`full` 是整行高度的区域（图标、文字）。
fn draw_nav_row(
    app: &App,
    frame: &mut Frame<'_>,
    layout: &SettingsLayout,
    page: SettingsPage,
    row: Rect,
    full: Rect,
) {
    let p = &*app.palette;
    // 搜索时正文是各页的结果，不标出当前页。
    let current = page == layout.page && !layout.searching;
    let hovered = app.settings.hover == Some(SettingsPart::Page(page));
    // 当前页铺一层不带色相的底色，悬停的项铺淡底色。
    if current {
        frame.rect_clipped(row, RADIUS_TAB, p.selected_inactive, layout.nav);
    } else if hovered {
        frame.rect_clipped(row, RADIUS_TAB, p.hover, layout.nav);
    }

    let icon = (full.x + 16.0, full.y + full.h / 2.0);
    match page {
        SettingsPage::General => icons::sliders(frame, icon, p.text, layout.nav),
        SettingsPage::Appearance => icons::appearance(frame, icon, p.text, layout.nav),
        SettingsPage::Editor => icons::code(frame, icon, p.text, layout.nav),
        SettingsPage::Files => icons::files(frame, icon, 1.0, p.text, layout.nav),
        SettingsPage::Markdown => icons::markdown(frame, icon, p.text, layout.nav),
        SettingsPage::Format => icons::format(frame, icon, p.text, layout.nav),
        SettingsPage::LanguageServices => icons::language_server(frame, icon, p.text, layout.nav),
        SettingsPage::Plugins => icons::package(frame, icon, p.text, layout.nav),
        SettingsPage::Git => icons::git(frame, icon, 1.0, p.text, layout.nav),
        SettingsPage::Terminal => icons::console(frame, icon, p.text, layout.nav),
        SettingsPage::Debug => icons::bug_scaled(frame, icon, 1.0, p.text, layout.nav),
        SettingsPage::Remote => icons::remote(frame, icon, p.text, layout.nav),
        SettingsPage::Ai => icons::stroke(frame, icons::Icon::Cpu, icon, p.text, layout.nav),
        SettingsPage::Modules => icons::modules(frame, icon, p.text, layout.nav),
        SettingsPage::Keys => icons::keyboard(frame, icon, p.text, layout.nav),
        SettingsPage::About => icons::about(frame, icon, p.text, layout.nav),
    }
    let color = p.text;
    ui_text(
        frame,
        app,
        full.x + 32.0,
        full,
        page.title(),
        color,
        layout.nav,
    );
}

/// 绘制标题「设置 › 外观」和右上角的关闭按钮；标题各段之间用箭头隔开，与状态栏中的路径样式相同。
///
/// 标题下方不画分隔线：内容滚到标题下面时直接被裁去。
fn draw_header(app: &App, frame: &mut Frame<'_>, layout: &SettingsLayout) {
    let p = &*app.palette;
    let header = layout.header;
    let x = ui_text(
        frame,
        app,
        header.x + SETTINGS_PAD,
        header,
        t!("settings-title"),
        p.text_muted,
        header,
    );
    let arrow = (x + 10.0, header.y + header.h / 2.0);
    icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, header);
    let page = if layout.searching {
        t!("settings-search-results")
    } else {
        layout.page.title()
    };
    if let Some(back) = layout.plugin_back {
        plugins::draw_breadcrumb(app, frame, layout, back);
    } else {
        ui_text(frame, app, x + 20.0, header, page, p.text, header);
    }

    let close = layout.close;
    if close.w > 0.0 {
        let hovered = app.settings.hover == Some(SettingsPart::Close);
        draw_button(frame, p, close, layout.card, hovered, false);
        icons::close(frame, center(close), 7.0, p.text_muted, close);
    }
    if app.is_settings_window() && app.settings.scroll > 0.5 {
        let (x, y) = (header.x, header.bottom() - 1.0);
        frame.rect(Rect::new(x, y, layout.card.right() - x, 1.0), p.separator);
    }
}

/// 绘制标题下方的各组设置：组上方是小标题，每组一块圆角底色，行与行之间一条细线。
///
/// 返回输入框内光标的矩形（供输入法候选框定位）。
fn draw_body(app: &mut App, frame: &mut Frame<'_>, layout: &SettingsLayout) -> Option<Rect> {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let body = layout.body;

    // 没有匹配的设置项：在正文顶部说明，与组内名称左对齐。
    if layout.searching && layout.rows.is_empty() {
        let x = body.x + SETTINGS_PAD + SETTINGS_INSET;
        let line = Rect::new(x, body.y, body.w, SETTINGS_ROW);
        let text = t!("settings-search-empty");
        ui_text(frame, app, x, line, text, p.text_muted, body);
        return None;
    }

    for (rect, title) in &layout.headings {
        ui_text_small(
            frame,
            app,
            rect.x,
            *rect,
            title,
            p.text_dim,
            rect.intersect(body),
        );
    }
    for &group in &layout.groups {
        frame.rect_clipped(group, RADIUS_CARD, p.group_bg, body);
    }
    for &line in &layout.separators {
        frame.rect_clipped(line, 0.0, p.separator, body);
    }

    let mut caret = None;
    for row in &layout.rows {
        if row.row.bottom() < body.y || row.row.y > body.bottom() {
            continue;
        }
        let row_caret = if !layout.searching && !app.setting_editable(row.setting) {
            frame.with_opacity(0.65, |frame| draw_row(app, frame, row, body, false))
        } else {
            draw_row(app, frame, row, body, layout.searching)
        };
        caret = caret.or(row_caret);
    }

    // 「关于」页最下方的版权与许可声明：小号淡色，居中；放不下时在末尾截短。
    if let Some(line) = layout.footer {
        let size = app.fonts.ui_small;
        let text = winc_layout::legal_line();
        let text = ellipsize(frame, &text, size, line.w);
        let w = frame.measure(Font::ui(size), &text);
        let x = (line.x + (line.w - w) / 2.0).round();
        ui_text_small(frame, app, x, line, &text, p.text_dim, body);
    }

    // 窗口太矮、内容放不下时，右侧有一条细滚动条，滚动时或鼠标移到右边缘时显示。
    let page = app.settings.selected.page() as u64;
    let thumb = settings_thumb(body, app.settings.scroll, layout.max_scroll());
    let look = app.scrollbar_look(
        ScrollArea::Settings,
        page,
        app.settings.scroll,
        thumb.map(|_| body),
    );
    if let Some(thumb) = thumb {
        let color = look.color(p.scrollbar, p.scrollbar_active);
        frame.rounded(thumb, 2.0, color);
    }

    caret
}

/// 绘制「关于」页顶部的产品信息：应用图标、名称和版本号，水平居中（[`ProductParts`]）。
///
/// 图标按当前缩放从应用图标的 SVG 渲染，与屏幕像素一一对应；该页刚显示时逐层出现
/// （[`App::track_about_logo`]）。版本号点击复制，悬停时只在文字处
/// 铺悬停底色。
fn draw_product(app: &mut App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let parts = ProductParts::new(row.row);
    let size = (SETTINGS_LOGO * frame.scale()).round() as u32;
    let logo = parts.logo;
    // 逐层出现期间每帧渲染一张；完整之后用留存的应用图标。
    let built;
    let pixels: &[u8] = match app.about_logo_build() {
        Some(build) if build < 1.0 => {
            built = crate::app::setup::logo_frame(app.app_icon(), size, build);
            &built
        }
        _ => app.product_logo(size),
    };
    frame.pixels((logo.x, logo.y), size, size, pixels, clip);

    // 名称比界面文字大 7 点，随界面字号一同缩放。
    let name_size = app.fonts.ui + 7.0;
    let name = winc_layout::PRODUCT_NAME;
    let w = frame.measure(Font::ui(name_size), name);
    let x = (parts.name.x + (parts.name.w - w) / 2.0).round();
    label(frame, app, name_size, (x, parts.name), name, p.text, clip);

    let text = winc_layout::version_line();
    let w = frame.measure(Font::ui(app.fonts.ui), &text);
    let area = parts.version_area(w);
    if app.settings.hover == Some(SettingsPart::Copy(row.setting)) {
        frame.rect_clipped(area, RADIUS_ROW, p.hover, clip);
    }
    let x = (area.x + (area.w - w) / 2.0).round();
    ui_text(frame, app, x, area, &text, p.text_muted, clip);
}

/// 找到新版本 `version` 时的说明：不由应用自己更新的安装写明从哪里取得。
fn found_text(version: &str) -> String {
    #[cfg(not(target_os = "macos"))]
    {
        use crate::updates::Delivery;
        match crate::updates::delivery() {
            Some(Delivery::Download) => {
                return t!("settings-updates-found-download", version = version);
            }
            Some(Delivery::Pacman) => {
                return t!("settings-updates-found-pacman", version = version);
            }
            Some(Delivery::Scoop) => {
                return t!("settings-updates-found-scoop", version = version);
            }
            _ => {}
        }
    }
    t!("settings-updates-found", version = version)
}

/// 「关于」页「更新」一行下方的状态文字和颜色；也是状态栏更新按钮的悬停提示（见
/// `status::update_tooltip`）。
pub(in crate::view) fn update_status(app: &App) -> (String, Color) {
    use crate::winc::UpdateState;
    let p = &*app.palette;
    match &*app.link.shared.update_state.borrow() {
        UpdateState::Off => (t!("settings-updates-off").to_owned(), p.text_muted),
        UpdateState::Idle => (t!("settings-updates-idle").to_owned(), p.text_muted),
        UpdateState::Checking => (t!("settings-updates-checking").to_owned(), p.text_muted),
        UpdateState::Latest => (t!("settings-updates-latest").to_owned(), p.text_muted),
        UpdateState::Found(version) => (found_text(version), p.accent),
        UpdateState::Failed(None) => (t!("settings-updates-failed").to_owned(), p.text_muted),
        UpdateState::Failed(Some(failure)) => (
            t!(
                "settings-updates-failed-because",
                reason = failure.message()
            ),
            p.text_muted,
        ),
        UpdateState::Downloading(version, percent) => (
            t!(
                "settings-updates-downloading",
                version = version.as_str(),
                percent = *percent
            ),
            p.text_muted,
        ),
        UpdateState::Ready(version) => (
            t!("settings-updates-ready", version = version.as_str()),
            p.accent,
        ),
        UpdateState::InstallFailed(error) => (
            t!("settings-updates-install-failed", error = error.as_str()),
            p.error,
        ),
    }
}
