//! 设置项输入框、开关与步进按钮。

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
    let debug_auto = match row.setting {
        Setting::DebugAdapter(name) => app.debug_adapter_command(name).to_owned(),
        _ => String::new(),
    };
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
        Setting::RemoteServerDir => (app.host_value(row.setting), "~/.winc-server"),
        Setting::RemoteEnv(_) => (app.host_value(row.setting), ""),
        Setting::AddRemoteEnv => (None, t!("settings-host-env-placeholder")),
        Setting::HostServerDir => (
            app.host_value(row.setting),
            app.config
                .remote_server_dir
                .as_deref()
                .unwrap_or("~/.winc-server"),
        ),
        Setting::HostEnv(_) => (app.host_value(row.setting), ""),
        Setting::AddHostEnv => (None, t!("settings-host-env-placeholder")),
        Setting::Proxy => (None, t!("settings-proxy-placeholder")),
        Setting::AiHeader(name) => (app.config.ai_headers.get(name).cloned(), ""),
        Setting::AddAiHeader => (None, t!("settings-ai-header-placeholder")),
        Setting::GitPath => (app.config.git_path.clone(), t!("settings-git-path-auto")),
        Setting::LatexPath => (app.config.latex_path.clone(), latex_auto.as_str()),
        Setting::DebugAdapter(name) => (
            app.config.debug_adapters.get(name).cloned(),
            debug_auto.as_str(),
        ),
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
        Setting::FilesFallbackEncodings => (
            crate::app::fallback_encodings_text(&app.config.files_fallback_encodings),
            t!("settings-files-fallback-encodings-none"),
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
        Setting::AiApiKey => (app.ai_api_key_text(), app.ai_api_key_placeholder()),
        _ => (app.config.editor_font.clone(), t!("settings-font-default")),
    };
    // 字体和路径输入框的文字不进入右端的按钮。
    let area = if font || browse {
        let button = winc_layout::font_menu_button(rect);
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
            let button = winc_layout::font_menu_button(rect);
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
            let wrap = super::fields::wrap_area_field(app, frame, area.w, &mut field, focused);
            super::fields::draw_ui_area(app, frame, area, &mut field, wrap, placeholder, focused)
        } else {
            draw_bar_field(app, frame, area, &mut field, placeholder, focused)
        };
        app.settings.editing = Some((setting, field));
        if on_menu {
            let button = winc_layout::font_menu_button(rect);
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
    super::controls::switch(frame, p, track, t, clip);
}

/// 绘制数值步进控件：「− 13 ＋」。
///
/// 按钮平时没有底色，悬停时才有，到达可调范围的上下限时，对应一侧的按钮变淡。可以直接输入的
/// 数值悬停时铺底色，正在输入时换成输入框并返回光标矩形。
pub(super) fn draw_stepper(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
) -> Option<Rect> {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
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

    if let Some((setting, mut field)) = (app.settings.editing).take_if(|(s, _)| *s == row.setting) {
        let rect = parts.value;
        frame.rect_clipped(rect.inset(-1.5, -1.5), RADIUS_ROW + 1.5, p.accent, clip);
        frame.rect_clipped(rect, RADIUS_ROW, p.editor_bg, clip);
        let focused = app.focus == Focus::Setting;
        let caret = draw_bar_field(app, frame, rect.inset(2.0, 0.0), &mut field, "", focused);
        app.settings.editing = Some((setting, field));
        return caret;
    }

    if app.settings.hover == Some(SettingsPart::Field(row.setting)) {
        frame.rect_clipped(parts.value, RADIUS_ROW, p.hover, clip);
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
    None
}

/// 绘制「模式」：跟随系统、浅色、深色三段的分段控件，样式与顶栏的视图切换相同——一条底槽，
/// 选中的那一段凸起，悬停的那一段铺浅色。
pub(super) fn draw_mode(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let track = row.control;
    // 凸起的那一段：换了模式时从原来那一段滑过来（宽度也跟着变），先绘制，字压在上面。
    let index = |choice: ThemeChoice| THEME_CHOICES.iter().position(|c| c.0 == choice);
    let slot = index(app.appearance.theme_choice)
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
    super::controls::segment_track(frame, p, track, p.group_bg, slot, clip);
    for (i, &(choice, label)) in THEME_CHOICES.iter().enumerate() {
        let label = label();
        let segment = theme_segment(track, i);
        let selected = app.appearance.theme_choice == choice;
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

/// 绘制圆角矩形外沿 1 逻辑像素的细边。
///
/// 矩形内部已经绘制了内容，不能先铺边色再铺底色，因此用四条直线和四段圆弧描边。
pub(super) fn outline(frame: &mut Frame<'_>, color: Color, rect: Rect, radius: f32, clip: Rect) {
    let inner = rect.inset(0.5, 0.5);
    let shapes = Stroke::rounded_rect(Rect::new(inner.x, inner.y, inner.w, inner.h), radius - 0.5);
    frame.stroke(&shapes, 1.0, color, clip);
}
