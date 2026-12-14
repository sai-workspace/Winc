//! 设置项输入框、开关与主题预览。

use super::*;

/// 绘制字体名和正在输入的格式化命令：平时是右对齐的一段文本（未设置时显示「系统默认」），
/// 悬停时铺输入框底色，点击后变成输入框，外圈为强调色（字体名无效时为错误色）。
///
/// 正在编辑时返回光标矩形，否则返回 `None`。
pub(super) fn draw_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
) -> Option<Rect> {
    let p = &*app.palette;
    let rect = row.control;
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == row.setting);
    let hovered = app.settings.hover == Some(SettingsPart::Field(row.setting));
    let font = row.setting.control() == SettingControl::Font;
    let browse = row.setting.is_plugin_path();
    let on_menu = (font && app.settings.hover == Some(SettingsPart::FontMenu(row.setting)))
        || (browse && app.settings.hover == Some(SettingsPart::Browse(row.setting)));
    let hovered = hovered || on_menu;
    let plugin_placeholder = app
        .plugin_value_placeholder(row.setting)
        .unwrap_or_default()
        .to_owned();
    let latex_auto = app.latex_tool_label();
    let (configured, placeholder) = match row.setting {
        Setting::PluginValue(..) | Setting::GithubToken => (
            app.plugin_value_text(row.setting)
                .filter(|text| !text.is_empty())
                .map(|text| text.replace('\n', " ⏎ ")),
            plugin_placeholder.as_str(),
        ),
        Setting::UiFont => (app.config.ui_font.clone(), t!("settings-font-default")),
        Setting::TerminalFont => (
            app.config.terminal_font.clone(),
            t!("settings-terminal-font-default"),
        ),
        Setting::MarkdownFont => (
            app.config.markdown_font.clone(),
            t!("settings-markdown-font-default"),
        ),
        Setting::FormatCommand(_) | Setting::FixCommand(_) => {
            (None, t!("settings-command-placeholder"))
        }
        Setting::LspCommand(..) => (None, t!("settings-lsp-command-placeholder")),
        Setting::TerminalShell | Setting::HostShell => {
            (None, t!("settings-terminal-shell-placeholder"))
        }
        Setting::HostServerDir => (app.host_value(row.setting), "~/.winc-server"),
        Setting::HostEnv(_) => (app.host_value(row.setting), ""),
        Setting::AddHostEnv => (None, t!("settings-host-env-placeholder")),
        Setting::Proxy => (None, t!("settings-proxy-placeholder")),
        Setting::AiHeader(name) => (app.config.ai_headers.get(name).cloned(), ""),
        Setting::AddAiHeader => (None, t!("settings-ai-header-placeholder")),
        Setting::GitPath => (app.config.git_path.clone(), t!("settings-git-path-auto")),
        Setting::LatexPath => (app.config.latex_path.clone(), latex_auto.as_str()),
        Setting::TerminalStartFolder => (
            app.config.terminal_start_folder.clone(),
            t!("settings-terminal-start-folder-default"),
        ),
        Setting::MarkdownImageFolder => (
            app.config.markdown_image_folder.clone(),
            t!("settings-markdown-image-folder-default"),
        ),
        Setting::MarkdownImageName => (
            app.config.markdown_image_name.clone(),
            t!("settings-markdown-image-name-default"),
        ),
        Setting::EditorRulers => (
            crate::app::rulers_text(&app.config.editor_rulers),
            t!("settings-editor-rulers-none"),
        ),
        Setting::WordSeparators => (
            app.config.word_separators.clone(),
            winc_core::movement::DEFAULT_WORD_SEPARATORS,
        ),
        Setting::FilesExclude => (
            crate::app::exclude_text(&app.config.files_exclude),
            t!("settings-files-exclude-none"),
        ),
        Setting::AiBaseUrl => (
            app.config.ai_base_url.clone(),
            t!("settings-ai-base-url-default"),
        ),
        Setting::AiModel => (app.config.ai_model.clone(), t!("settings-ai-model-unset")),
        Setting::AiReasoningEffort => (
            app.config.ai_reasoning_effort.clone(),
            t!("settings-ai-effort-unset"),
        ),
        // 密钥不显示明文，只显示末尾几位，用于区分不同的密钥。
        Setting::AiApiKey => (
            app.config.ai_api_key.as_deref().map(masked),
            t!("settings-ai-api-key-unset"),
        ),
        _ => (app.config.editor_font.clone(), t!("settings-font-default")),
    };
    // 字体和路径输入框的文字不进入右端的按钮。
    let area = if font || browse {
        let button = crate::layout::font_menu_button(rect);
        Rect::new(
            rect.x + 10.0,
            rect.y,
            (button.x - rect.x - 10.0).max(0.0),
            rect.h,
        )
    } else {
        rect.inset(10.0, 0.0)
    };
    let draw_arrows = |app: &App, frame: &mut Frame<'_>| {
        if font {
            let arrows = (
                rect.right() - SETTINGS_GLYPH_PAD - 3.0,
                rect.y + rect.h / 2.0,
            );
            icons::up_down(frame, arrows, app.palette.text_dim, clip);
        }
        if browse {
            let button = crate::layout::font_menu_button(rect);
            let center = (button.x + button.w / 2.0, button.y + button.h / 2.0);
            icons::more(frame, center, app.palette.text_dim, clip);
        }
    };

    if editing {
        let ring = if matches!(&app.settings.error, Some((s, _)) if *s == row.setting) {
            p.error
        } else {
            p.accent
        };
        frame.rect_clipped(rect.inset(-1.5, -1.5), RADIUS_ROW + 1.5, ring, clip);
        frame.rect_clipped(rect, RADIUS_ROW, p.editor_bg, clip);

        let focused = app.focus == Focus::Setting;
        let (setting, mut field) = app.settings.editing.take().expect("刚刚判断过在编辑");
        let caret = if field.is_multiline() {
            let wrap =
                crate::view::fields::wrap_area_field(app, frame, area.w, &mut field, focused);
            crate::view::fields::draw_area_field(
                app,
                frame,
                area,
                &mut field,
                wrap,
                placeholder,
                focused,
            )
        } else {
            draw_bar_field(app, frame, area, &mut field, placeholder, focused)
        };
        app.settings.editing = Some((setting, field));
        if on_menu {
            let button = crate::layout::font_menu_button(rect);
            frame.rect_clipped(button, RADIUS_ROW, p.hover, clip);
        }
        draw_arrows(app, frame);
        return caret;
    }

    if hovered {
        frame.rect_clipped(rect, RADIUS_ROW, p.hover, clip);
    }

    // 未设置时显示的「系统默认」「跟随编辑器」是菜单中的一项，与其他取值同色。
    let text = configured.map_or(Cow::Borrowed(placeholder), Cow::Owned);
    let color = p.text_muted;
    let size = app.fonts.ui;
    // 字体列表只写第一个字体，其后的后备字体以淡色的「+N」计数；字体名放不下时截去末尾，文件
    // 路径从中间截短以保留文件名。
    let list = if font {
        winc_config::font_list(Some(&text))
    } else {
        Vec::new()
    };
    let (main, more) = match list.split_first() {
        Some((first, rest)) if !rest.is_empty() => (*first, format!(" +{}", rest.len())),
        Some((first, _)) => (*first, String::new()),
        None => (text.as_ref(), String::new()),
    };
    let more_w = frame.measure(Font::ui(size), &more);
    let room = (area.w - more_w).max(0.0);
    let path = main.contains(['/', '\\']);
    let main = if font && !path {
        truncate_end(frame, main, size, room)
    } else {
        ellipsize(frame, main, size, room)
    };
    let w = frame.measure(Font::ui(size), &main) + more_w;
    // 没有下拉按钮时文字的右缘与组内分隔线的右端对齐。
    let (right, area) = if font {
        (area.right(), area)
    } else {
        (rect.right() - SETTINGS_GLYPH_PAD, rect)
    };
    let x = right - w;
    let end = ui_text(frame, app, x, area, &main, color, area);
    if !more.is_empty() {
        ui_text(frame, app, end, area, &more, p.text_dim, area);
    }
    draw_arrows(app, frame);
    None
}

/// 绘制开关：圆角底色，开启时为强调色、圆钮在右侧，关闭时为灰色、圆钮在左侧。
///
/// 刚切换时圆钮滑到另一侧，强调色随之淡入或淡出。
pub(super) fn draw_switch(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let track = row.control;
    let on = if app.switch_on(row.setting) { 1.0 } else { 0.0 };
    // 开启程度：0 为关闭，1 为开启，切换途中从原状态过渡到新状态。
    let t = match app.settings.switch_slide {
        Some((setting, clock)) if setting == row.setting => clock.between(1.0 - on, on),
        _ => on,
    };
    crate::view::controls::switch(frame, p, track, t, clip);
}

/// 绘制数值步进控件：「− 13 ＋」。
///
/// 按钮平时没有底色，悬停时才有；到达可调范围的上下限时，对应一侧的按钮变淡。
pub(super) fn draw_stepper(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let parts = StepperParts::new(row.control);
    let (value, at_min, at_max) = app.setting_value(row.setting);

    for (button, part, enabled) in [
        (parts.minus, SettingsPart::Decrease(row.setting), !at_min),
        (parts.plus, SettingsPart::Increase(row.setting), !at_max),
    ] {
        let hovered = enabled && app.settings.hover == Some(part);
        draw_button(frame, p, button, clip, hovered, false);

        let color = if enabled {
            p.text_muted
        } else {
            p.text_dim.alpha(p.text_dim.a * 0.5)
        };
        let c = center(button);
        match part {
            SettingsPart::Decrease(_) => icons::minus(frame, c, 8.0, color, clip),
            _ => icons::plus(frame, c, 8.0, color, clip),
        }
    }

    let w = frame.measure(Font::ui(app.fonts.ui), &value);
    let x = (parts.value.x + (parts.value.w - w) / 2.0).round();
    caps_label(
        frame,
        app,
        app.fonts.ui,
        (x, parts.value),
        &value,
        p.text,
        clip,
    );
}

/// 绘制「模式」：跟随系统、浅色、深色三段的分段控件，样式与顶栏的视图切换相同——一条底槽，
/// 选中的那一段凸起，悬停的那一段铺浅色。
pub(super) fn draw_mode(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let track = row.control;
    // 凸起的那一段：换了模式时从原来那一段滑过来（宽度也跟着变），先绘制，字压在上面。
    let index = |choice: ThemeChoice| THEME_CHOICES.iter().position(|c| c.0 == choice);
    let slot = index(app.theme_choice)
        .map(|i| theme_segment(track, i))
        .map(|to| match app.settings.mode_slide {
            Some((from, clock)) => match index(from).map(|i| theme_segment(track, i)) {
                Some(from) => Rect::new(
                    clock.between(from.x, to.x),
                    to.y,
                    clock.between(from.w, to.w),
                    to.h,
                ),
                None => to,
            },
            None => to,
        });
    crate::view::controls::segment_track(frame, p, track, p.group_bg, slot, clip);
    for (i, &(choice, label)) in THEME_CHOICES.iter().enumerate() {
        let label = label();
        let segment = theme_segment(track, i);
        let selected = app.theme_choice == choice;
        let hovered = app.settings.hover == Some(SettingsPart::Theme(choice));
        if hovered && !selected {
            frame.rect_clipped(segment, RADIUS_ROW, p.hover, clip);
        }
        let color = if selected || hovered {
            p.text
        } else {
            p.text_muted
        };
        let w = frame.measure(Font::ui(app.fonts.ui_small), label);
        let x = (segment.x + (segment.w - w) / 2.0).round();
        ui_text_small(frame, app, x, segment, label, color, clip);
    }
}

/// 绘制浅色或深色主题的格子：每个主题一张小窗口缩略图（用它自己的配色绘制），下方是名称。
///
/// 选定的格子外圈是 2 像素的强调色，和缩略图之间隔一圈组底色；悬停的外圈是一道淡边。
/// 在缩略图 `body`（圆角 `radius`）外画选中或悬停外圈：外扩 `outer` 像素，内侧隔 1 像素组底色。
#[allow(clippy::too_many_arguments)]
fn draw_tile_ring(
    frame: &mut Frame<'_>,
    p: &Palette,
    body: Rect,
    radius: f32,
    outer: f32,
    selected: bool,
    hovered: bool,
    clip: Rect,
) {
    let ring = if selected {
        Some(p.accent)
    } else if hovered {
        Some(p.text_dim)
    } else {
        None
    };
    if let Some(ring) = ring {
        frame.rect_clipped(body.inset(-outer, -outer), radius + outer, ring, clip);
        frame.rect_clipped(body.inset(-1.0, -1.0), radius + 1.0, p.group_bg, clip);
    }
}

/// 在格子 `tile` 的缩略图 `thumb` 下方水平居中绘制截断后的名称。
fn draw_tile_label(
    app: &App,
    frame: &mut Frame<'_>,
    tile: Rect,
    thumb: Rect,
    text: &str,
    selected: bool,
    clip: Rect,
) {
    let p = &*app.palette;
    let name = Rect::new(tile.x, thumb.bottom() + 4.0, tile.w, tile.h - thumb.h - 4.0);
    let color = if selected { p.text } else { p.text_muted };
    let label = truncate_end(frame, text, app.fonts.ui_small, name.w);
    let w = frame.measure(Font::ui(app.fonts.ui_small), &label);
    let x = (name.x + (name.w - w) / 2.0).round();
    ui_text_small(frame, app, x, name, &label, color, name.intersect(clip));
}

pub(super) fn draw_theme_grid(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let dark = row.setting == Setting::DarkTheme;
    let chosen = app.theme_slot(dark);
    for (i, theme) in app.themes.list(dark).iter().enumerate() {
        let tile = theme_tile(row.control, i);
        if tile.inset(-2.5, -2.5).intersect(clip).h <= 0.0 {
            continue;
        }
        let thumb = theme_thumb(tile);
        let selected = chosen == i;
        let hovered = app.settings.hover == Some(SettingsPart::NamedTheme(dark, i));
        draw_tile_ring(frame, p, thumb, THUMB_RADIUS, 2.5, selected, hovered, clip);
        mini_window(frame, &theme.palette, thumb, clip);
        // 缩略图自带一圈很淡的边，和组底色相近的缩略图（深色放在深色上）也有清楚的轮廓。
        outline(frame, p.popup_border, thumb, THUMB_RADIUS, clip);
        draw_tile_label(app, frame, tile, thumb, theme.name(), selected, clip);
    }
}

/// 绘制应用图标的各个款式：每个款式一个图标，下方是名称。
///
/// 图标按当前缩放从款式的 SVG 渲染，与屏幕像素一一对应，留存到关闭设置。选定的款式外圈是
/// 2 像素的强调色，和图标之间隔一圈组底色；悬停的外圈是一道淡边。
pub(super) fn draw_icon_grid(app: &mut App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let palette = std::sync::Arc::clone(&app.palette);
    let chosen = app.app_icon();
    for (i, icon) in winc_config::AppIcon::ALL.into_iter().enumerate() {
        let tile = icon_tile(row.control, i);
        if tile.inset(-3.0, -3.0).intersect(clip).h <= 0.0 {
            continue;
        }
        let thumb = icon_thumb(tile);
        let size = (thumb.w * frame.scale()).round() as u32;
        let selected = chosen == icon;
        let hovered = app.settings.hover == Some(SettingsPart::AppIcon(icon));
        // 图标四周有透明边，圆环贴着可见的底板画。
        let margin = thumb.w * ICON_MARGIN;
        let body = thumb.inset(margin, margin);
        let radius = body.w * 222.0 / 920.0;
        draw_tile_ring(frame, &palette, body, radius, 3.0, selected, hovered, clip);
        frame.pixels(
            (thumb.x, thumb.y),
            size,
            size,
            app.icon_thumb(i, size),
            clip,
        );
        draw_tile_label(
            app,
            frame,
            tile,
            thumb,
            crate::layout::app_icon_label(icon),
            selected,
            clip,
        );
    }
}

/// 主题缩略图的圆角半径（逻辑像素）。
const THUMB_RADIUS: f32 = 6.0;

/// 绘制一个示意用的小窗口，用来预览一套配色：按主窗口的布局等比缩小，窗框底色上左边一张
/// 侧栏卡片、右边一张编辑区卡片；侧栏是几行文件名（一行选中），编辑区顶上一个当前标签，
/// 下面几行行号和带语法颜色的代码，其中一行是当前行、一行是新增的（铺差异的底色）。
fn mini_window(frame: &mut Frame<'_>, p: &Palette, rect: Rect, clip: Rect) {
    // 一行文字的粗细和行距按缩略图的高度定：缩略图按 66 逻辑像素高设计，`unit` 是一个设计单位
    // 的高度。
    let unit = rect.h / 66.0;
    let bar = (2.0 * unit).max(1.5);
    let pitch = 6.5 * unit;
    let pad = (4.0 * unit).round();
    let radius = 3.0 * unit;
    let line = |frame: &mut Frame<'_>, x: f32, y: f32, w: f32, color: Color| {
        frame.rect_clipped(Rect::new(x, y, w, bar), bar / 2.0, color, clip);
    };

    frame.rect_clipped(rect, THUMB_RADIUS, p.frame_bg, clip);
    let top = (8.0 * unit).round();
    let inner = Rect::new(
        rect.x + pad,
        rect.y + top,
        rect.w - pad * 2.0,
        rect.h - top - pad,
    );
    let side_w = (inner.w * 0.3).round();
    let side = Rect::new(inner.x, inner.y, side_w, inner.h);
    let editor = Rect::new(
        side.right() + pad,
        inner.y,
        inner.right() - side.right() - pad,
        inner.h,
    );
    frame.rect_clipped(side, radius, p.sidebar_bg, clip);
    frame.rect_clipped(editor, radius, p.editor_bg, clip);

    // 窗框顶上左边三个小圆点（窗口按钮的位置），用最淡的字色。
    for i in 0..3 {
        let d = 2.5 * unit;
        let dot = Rect::new(
            rect.x + pad + 1.0 + i as f32 * 4.5 * unit,
            rect.y + 3.0 * unit,
            d,
            d,
        );
        frame.rect_clipped(dot, d / 2.0, p.text_dim.alpha(0.6), clip);
    }

    // 文件树：第三行是选中的行，一行是改动的文件（Git 的修改色）。
    let rows: [(f32, Color); 6] = [
        (0.55, p.text_muted),
        (0.7, p.text_muted),
        (0.6, p.text),
        (0.75, p.git_modified),
        (0.5, p.text_muted),
        (0.65, p.git_added),
    ];
    for (i, (w, color)) in rows.into_iter().enumerate() {
        let y = side.y + 5.0 * unit + i as f32 * pitch;
        if i == 2 {
            let back = Rect::new(side.x + 2.0, y - 2.0 * unit, side.w - 4.0, bar + 4.0 * unit);
            frame.rect_clipped(back, 1.5 * unit, p.selected, clip);
        }
        let indent = if i == 0 { 0.0 } else { 3.0 * unit };
        line(
            frame,
            side.x + 4.0 * unit + indent,
            y,
            (side.w - 10.0 * unit) * w,
            color,
        );
    }

    // 标签栏：一个当前标签（主题的底色和细边）。
    let tab = Rect::new(
        editor.x + 3.0 * unit,
        editor.y + 3.0 * unit,
        (editor.w * 0.34).round(),
        7.0 * unit,
    );
    frame.rect_clipped(tab, 2.0 * unit, p.tab_edge, clip);
    frame.rect_clipped(tab.inset(0.5, 0.5), 2.0 * unit, p.tab_fill, clip);
    line(
        frame,
        tab.x + 3.0 * unit,
        tab.y + (tab.h - bar) / 2.0,
        tab.w - 6.0 * unit,
        p.text,
    );

    // 代码：行号一列，右边是几行有语法颜色的代码。第三行是当前行，第五行是新增的行。
    let gutter = editor.x + 4.0 * unit;
    let x0 = editor.x + 12.0 * unit;
    let room = editor.right() - 4.0 * unit - x0;
    let code: [(f32, &[(Color, f32)]); 6] = [
        (0.0, &[(p.syntax_comment, 0.55)]),
        (
            0.0,
            &[
                (p.syntax_keyword, 0.14),
                (p.syntax_function, 0.28),
                (p.syntax_text, 0.08),
            ],
        ),
        (
            0.1,
            &[
                (p.syntax_keyword, 0.1),
                (p.syntax_text, 0.12),
                (p.syntax_string, 0.32),
            ],
        ),
        (0.1, &[(p.syntax_property, 0.16), (p.syntax_builtin, 0.2)]),
        (0.1, &[(p.syntax_function, 0.2), (p.syntax_number, 0.08)]),
        (0.0, &[(p.syntax_text, 0.06)]),
    ];
    for (i, (indent, parts)) in code.into_iter().enumerate() {
        let y = tab.bottom() + 5.0 * unit + i as f32 * pitch;
        let band = Rect::new(editor.x, y - 2.0 * unit, editor.w, bar + 4.0 * unit);
        let number = if i == 2 {
            frame.rect_clipped(band, 0.0, p.current_line, clip);
            p.gutter_text_current
        } else if i == 4 {
            frame.rect_clipped(band, 0.0, p.diff_added.line, clip);
            let mark = Rect::new(gutter + 4.0 * unit, band.y, 1.0 * unit, band.h);
            frame.rect_clipped(mark, 0.0, p.diff_added.mark, clip);
            p.gutter_text
        } else {
            p.gutter_text
        };
        line(frame, gutter, y, 3.0 * unit, number);
        let mut x = x0 + indent * room;
        for &(color, w) in parts {
            let w = (w * room).round();
            line(frame, x, y, w, color);
            x += w + 2.0 * unit;
        }
    }
}

/// 绘制圆角矩形外沿 1 逻辑像素的细边。
///
/// 矩形内部已经绘制了内容，不能先铺边色再铺底色，因此用四条直线和四段圆弧描边。
pub(super) fn outline(frame: &mut Frame<'_>, color: Color, rect: Rect, radius: f32, clip: Rect) {
    let inner = rect.inset(0.5, 0.5);
    let shapes = Stroke::rounded_rect(Rect::new(inner.x, inner.y, inner.w, inner.h), radius - 0.5);
    frame.stroke(&shapes, 1.0, color, clip);
}

/// 返回密钥 `key` 的显示文本：8 个圆点加末尾 4 个字符；不超过 8 个字符时只显示圆点。
fn masked(key: &str) -> String {
    let count = key.chars().count();
    let shown = if count > 8 { 4 } else { 0 };
    let tail: String = key.chars().skip(count - shown).collect();
    format!("{}{tail}", "•".repeat(8))
}
