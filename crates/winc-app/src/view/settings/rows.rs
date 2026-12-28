//! 设置项内容、动作与重置按钮。

use super::*;

/// 绘制一行设置：名称在左，控件靠右；较高的行在名称下方还有一行说明。
///
/// 用键盘移动时，选中的行铺一层圆角底色。分组下方的文字按钮（「添加语言…」）前有一个加号，
/// 使用强调色，悬停时铺淡底色。返回正在编辑的输入框的光标矩形。
pub(super) fn draw_row(
    app: &mut App,
    frame: &mut Frame<'_>,
    row: &SettingRow,
    clip: Rect,
    searching: bool,
) -> Option<Rect> {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let selected = app.settings.keyboard
        && app.settings.selected == row.setting
        && matches!(app.focus, Focus::Settings | Focus::Setting);
    let editing = matches!(&app.settings.editing, Some((s, _)) if *s == row.setting);
    // 「添加请求头…」输入时与其他输入框的行相同：左侧名称，右侧输入框。
    let action = row.setting.control() == SettingControl::Action && !editing;
    let hovered = app.settings.hover == Some(SettingsPart::Action(row.setting));
    let search_hovered =
        searching && app.settings.hover == Some(SettingsPart::PluginSearchHit(row.setting));
    if action && (hovered || selected || search_hovered) {
        let color = if selected {
            p.selected_inactive
        } else {
            p.hover
        };
        frame.rect_clipped(row.row, RADIUS_ROW, color, clip);
    } else if selected || search_hovered || (hovered && matches!(row.setting, Setting::Plugin(_))) {
        // 内缩 4 逻辑像素，使圆角在组的底色上清晰可见。
        frame.rect_clipped(
            row.row.inset(4.0, 4.0),
            RADIUS_ROW,
            if selected {
                p.selected_inactive
            } else {
                p.hover
            },
            clip,
        );
    }
    if action {
        draw_action(app, frame, row, clip.intersect(row.row));
        return None;
    }

    if plugins::draw_plugin_row(app, frame, row, clip) {
        return None;
    }
    let plugin_value = app.settings.listed.plugin_value(row.setting);
    let label = match row.setting {
        Setting::FormatCommand(id) | Setting::FixCommand(id) | Setting::LspCommand(id, _) => app
            .editor
            .find_language(id)
            .map_or(id, |language| language.name),
        Setting::GitTrustedRepo(i) => app
            .settings
            .listed
            .git_trusted_repos
            .get(i)
            .map_or("", |(name, _)| name.as_str()),
        _ => plugin_value.map_or_else(|| row.setting.label(), |value| value.title.as_str()),
    };
    let indent = if searching
        && matches!(
            row.setting,
            Setting::PluginValue(.., winc_layout::SettingsPage::Plugins)
        ) {
        PLUGIN_SETTING_INDENT
    } else {
        0.0
    };
    let x = row.row.x + SETTINGS_INSET + indent;
    let room = (winc_layout::description_room(row.row, row.control) - indent).max(0.0);
    let plugin_reset =
        !searching && plugin_value.is_some() && app.settings.changed.contains(&row.setting);
    let reset_room = if plugin_reset {
        frame.measure(Font::ui(app.fonts.ui_small), app.reset_label(row.setting)) + 14.0
    } else {
        0.0
    };
    let label = if plugin_value.is_some() {
        ellipsize(frame, label, app.fonts.ui, (room - reset_room).max(0.0))
    } else {
        Cow::Borrowed(label)
    };
    let show_reset = plugin_value.is_none() || plugin_reset;
    // 字体名无法识别时，用红色小字写在输入框左侧。
    let error = match &app.settings.error {
        Some((setting, error)) if *setting == row.setting => Some(error.clone()),
        _ => None,
    };
    let tall = row.row.h >= SETTINGS_ROW_TALL;
    match row.setting.control() {
        // 主题的缩略图排满整行，名称是上面的组标题。
        SettingControl::ThemeList | SettingControl::Product | SettingControl::Preview => {}
        _ if tall => {
            let (top, bottom) = two_lines(row.row);
            let end = ui_text(frame, app, x, top, &label, p.text, clip);
            if show_reset {
                draw_reset(app, frame, row.setting, (end, top), clip);
            }
            let bottom = Rect::new(x, bottom.y, room, bottom.h);
            match row.setting {
                // 编辑时用确认提示或错误原因代替设置说明。
                Setting::FormatCommand(_)
                | Setting::FixCommand(_)
                | Setting::LspCommand(..)
                | Setting::Proxy
                    if editing || (row.setting == Setting::Proxy && error.is_some()) =>
                {
                    let (hint, color) = match &error {
                        Some(error) => (error.as_str(), p.error),
                        None => (t!("settings-command-edit-hint"), p.text_muted),
                    };
                    let hint = ellipsize(frame, hint, app.fonts.ui_small, room);
                    ui_text_small(frame, app, x, bottom, &hint, color, clip);
                }
                Setting::FormatCommand(_) | Setting::FixCommand(_) | Setting::LspCommand(..) => {
                    draw_tool_detail(app, frame, row.setting, bottom)
                }
                // Git 模块开着但用不了：说明换成原因。
                Setting::GitModule
                    if app.git_enabled()
                        && let Some(problem) = &app.git.problem =>
                {
                    let cy = bottom.y + bottom.h / 2.0;
                    icons::warning(frame, (x + 6.0, cy), p.warning, clip);
                    let text = ellipsize(frame, problem, app.fonts.ui_small, room - 18.0);
                    ui_text_small(frame, app, x + 18.0, bottom, &text, p.warning, clip);
                }
                // 更新：说明换成当前的状态，找到新版本时用强调色。
                Setting::Updates => {
                    let (text, color) = update_status(app);
                    let text = ellipsize(frame, &text, app.fonts.ui_small, room);
                    ui_text_small(frame, app, x, bottom, &text, color, clip);
                }
                // 说明按布局时的宽度折行，最后一行仍放不下时在末尾截短。
                setting => {
                    let text = app.settings.listed.plugin_value(setting).map_or_else(
                        || app.settings.listed.description(setting).unwrap_or_default(),
                        |value| Cow::Borrowed(&value.description),
                    );
                    let size = app.fonts.ui_small;
                    let mut measure = |s: &str| frame.measure(Font::ui(size), s);
                    let lines =
                        winc_layout::description_lines(setting, &text, room, &mut measure);
                    let last = lines.len().saturating_sub(1);
                    for (i, line) in lines.into_iter().enumerate() {
                        let line = if i == last {
                            truncate_end(frame, line, size, room)
                        } else {
                            Cow::Borrowed(line)
                        };
                        let at =
                            Rect::new(x, bottom.y + i as f32 * SETTINGS_DESC_LINE, room, bottom.h);
                        ui_text_small(frame, app, x, at, &line, p.text_muted, clip);
                    }
                }
            }
        }
        _ => {
            let end = ui_text(frame, app, x, row.row, &label, p.text, clip);
            if let Setting::GitTrustedRepo(_) = row.setting
                && let Some(path) = app.settings.listed.description(row.setting)
            {
                let path_x = end + 10.0;
                let path_room = (row.control.x - 12.0 - path_x).max(0.0);
                if path_room >= frame.measure(Font::ui(app.fonts.ui_small), "…") {
                    let shown = ellipsize(frame, &path, app.fonts.ui_small, path_room);
                    ui_text_small(frame, app, path_x, row.row, &shown, p.text_muted, clip);
                }
            }
            if show_reset {
                draw_reset(app, frame, row.setting, (end, row.row), clip);
            }
            if let Some(error) = error {
                let right = row.control.x - 12.0;
                let room = (right - end - 16.0 - reset_room).max(0.0);
                let font = Font::ui(app.fonts.ui_small);
                if room >= frame.measure(font, "…") {
                    let error = ellipsize(frame, &error, app.fonts.ui_small, room);
                    let at = right - frame.measure(font, &error);
                    ui_text_small(frame, app, at, row.row, &error, p.error, clip);
                }
            }
        }
    }

    match row.setting.control() {
        SettingControl::Font => draw_field(app, frame, row, clip),
        // 程序路径、接口地址等填写的文本没有可选的菜单，始终绘制为输入框。
        SettingControl::Command if editing || row.setting.is_text_field() => {
            draw_field(app, frame, row, clip)
        }
        SettingControl::Command => {
            let (text, dim) = match app.settings.tool_row(row.setting) {
                Some(r) => (r.tool.clone(), r.unset),
                None if row.setting == Setting::Proxy => (app.proxy_text(), false),
                None if row.setting == Setting::TerminalShell => match app.configured_shell() {
                    Some(shell) => (shell.name, false),
                    None => (t!("settings-terminal-shell-default").to_owned(), false),
                },
                None if row.setting == Setting::HostShell => (app.host_shell_text(), false),
                None => (t!("format-tool-auto").to_owned(), false),
            };
            let hovered = app.settings.hover == Some(SettingsPart::Field(row.setting));
            super::controls::popup_value(app, frame, row.control, &text, dim, hovered, clip);
            None
        }
        SettingControl::Choice => {
            let (text, dim) = app.choice_text(row.setting);
            super::controls::popup_value(app, frame, row.control, &text, dim, hovered, clip);
            None
        }
        SettingControl::Switch => {
            draw_switch(app, frame, row, clip);
            None
        }
        SettingControl::Action if editing => draw_field(app, frame, row, clip),
        SettingControl::Action | SettingControl::Search | SettingControl::Checks => None,
        SettingControl::Link => {
            draw_link(app, frame, row, clip);
            None
        }
        SettingControl::Preview => {
            if let Some(theme) = &app.settings.theme_preview {
                draw_import_preview(app, frame, row.row, clip, theme);
            }
            None
        }
        SettingControl::Product => {
            draw_product(app, frame, row, clip);
            None
        }
        SettingControl::Button if row.setting == Setting::KeyMatches => {
            let count = winc_keymap::count_matches(app.settings.search.text());
            let label = t!("settings-key-matches-show", count = count);
            let role = ButtonRole::Normal;
            draw_action_button(app, frame, row.control, &label, role, true, hovered);
            None
        }
        SettingControl::Button
            if matches!(
                row.setting,
                Setting::OpenConfig
                    | Setting::OpenProjectConfig
                    | Setting::DefaultApps
                    | Setting::ExportSettings
                    | Setting::ImportSettings
                    | Setting::GitTrustedRepo(_)
                    | Setting::GitClearTrustedRepos
                    | Setting::AgentConnect
                    | Setting::AgentPromptConfig
                    | Setting::AgentCodeMode
                    | Setting::AgentWebSearch
                    | Setting::AgentSystemPrompt
                    | Setting::AgentPersonalBots
            ) =>
        {
            let label = match row.setting {
                Setting::OpenConfig | Setting::OpenProjectConfig => {
                    t!("settings-open-config-button")
                }
                Setting::DefaultApps => t!("settings-default-apps-button"),
                Setting::ExportSettings => t!("settings-export-button"),
                Setting::ImportSettings => t!("settings-import-button"),
                Setting::GitTrustedRepo(_) => t!("settings-git-trust-revoke"),
                Setting::GitClearTrustedRepos => t!("settings-git-trust-clear-button"),
                Setting::AgentConnect => t!("settings-agent-connect-button"),
                Setting::AgentPromptConfig => t!("settings-agent-prompt-config-button"),
                Setting::AgentCodeMode => t!("settings-agent-codemode-button"),
                Setting::AgentWebSearch => t!("settings-agent-web-search-button"),
                Setting::AgentSystemPrompt => t!("settings-agent-system-prompt-button"),
                Setting::AgentPersonalBots => t!("settings-agent-personal-bots-button"),
                _ => "",
            };
            draw_action_button(
                app,
                frame,
                row.control,
                label,
                ButtonRole::Normal,
                true,
                hovered,
            );
            None
        }
        SettingControl::Button => {
            // 不支持应用内更新时说明行已写明原因，不显示按钮；正在检查、下载时按钮变淡。找到
            // 新版本以后按钮接着更新（见 `App::update_action`）。
            use crate::app::UpdateAction;
            let action = app.update_action();
            if action != UpdateAction::None {
                let enabled = !matches!(action, UpdateAction::Busy | UpdateAction::Downloading);
                let label = action.label();
                let role = ButtonRole::Normal;
                draw_action_button(app, frame, row.control, label, role, enabled, hovered);
            }
            None
        }
        SettingControl::Stepper => {
            draw_stepper(app, frame, row, clip);
            None
        }
        SettingControl::Themes => {
            draw_mode(app, frame, row, clip);
            None
        }
        SettingControl::ThemeList => {
            draw_theme_grid(app, frame, row, clip);
            None
        }
    }
}

/// 绘制组下方的文字按钮，放不下的标签从末尾截断。
fn draw_action(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let button = ActionButton::new(row.setting, &app.settings.listed);
    let rect = row.row;
    let size = app.fonts.ui;
    let color = if row.setting == Setting::CancelTheme {
        if app.settings.hover == Some(SettingsPart::Action(row.setting)) {
            app.palette.text
        } else {
            app.palette.text_muted
        }
    } else {
        app.palette.accent
    };
    if button.plus {
        let center = (rect.x + SETTINGS_INSET, icon_center_y(app, rect, size));
        icons::plus(frame, center, ActionButton::PLUS, color, clip);
    }

    let x = rect.x + button.text_inset();
    let room = rect.right() - SETTINGS_INSET - x;
    let label = truncate_end(frame, button.label, size, room);
    let x = if row.setting.heading_action() {
        rect.right() - SETTINGS_INSET - frame.measure(Font::ui(size), &label)
    } else {
        x
    };
    ui_text(frame, app, x, rect, &label, color, clip);
}

/// 使用导入后实际采用的配色绘制代码、行号和选区。预览不修改窗口或编辑器的主题。
fn draw_import_preview(
    app: &App,
    frame: &mut Frame<'_>,
    row: Rect,
    clip: Rect,
    theme: &winc_theme::vscode::Import,
) {
    let p = &theme.palette;
    let area = row.inset(SETTINGS_INSET, 4.0);
    let title = Rect::new(area.x, area.y, area.w, 20.0);
    ui_text(
        frame,
        app,
        area.x,
        title,
        &theme.name,
        app.palette.text,
        clip,
    );
    let code = Rect::new(area.x, title.bottom() + 2.0, area.w, 48.0);
    frame.rect_clipped(code, RADIUS_ROW, p.editor_bg, clip);
    let mut line = Rect::new(code.x + 8.0, code.y + 4.0, code.w - 16.0, 20.0);
    let font = Font::ui(app.fonts.ui_small);
    for (i, parts) in [
        &[("// sample", p.syntax_comment)][..],
        &[
            ("function ", p.syntax_keyword),
            ("greet", p.syntax_function),
            ("() { ", p.syntax_text),
            ("return ", p.syntax_keyword),
            ("\"hi\"", p.syntax_string),
            ("; }", p.syntax_text),
        ],
    ]
    .into_iter()
    .enumerate()
    {
        ui_text_small(
            frame,
            app,
            line.x,
            line,
            if i == 0 { "1" } else { "2" },
            if i == 0 {
                p.gutter_text
            } else {
                p.gutter_text_current
            },
            clip,
        );
        let mut x = line.x + 24.0;
        for &(word, color) in parts {
            if word == "\"hi\"" {
                let selection = Rect::new(x, line.y, frame.measure(font, word), line.h);
                frame.rect_clipped(selection, 0.0, p.selection, clip);
            }
            x = ui_text_small(frame, app, x, line, word, color, clip);
        }
        line.y += line.h;
    }
    if theme.skipped > 0 {
        let note = t!("theme-import-skipped", count = theme.skipped);
        let at = Rect::new(area.x, code.bottom() + 2.0, area.w, 20.0);
        let note = ellipsize(frame, &note, app.fonts.ui_small, area.w);
        ui_text_small(frame, app, area.x, at, &note, app.palette.text_muted, clip);
    }
}

/// 改过的设置项在名称后面用淡色写「恢复默认」，并记录位置用于悬停和点击。`end`
/// 是名称的末尾，`line` 是名称所在的一行。鼠标悬停时文字换成强调色。
fn draw_reset(
    app: &mut App,
    frame: &mut Frame<'_>,
    setting: Setting,
    (end, line): (f32, Rect),
    clip: Rect,
) {
    if !app.settings.changed.contains(&setting) {
        return;
    }
    let p = &*app.palette;
    let hovered = app.settings.hover == Some(SettingsPart::Reset(setting));
    let focused = matches!(setting, Setting::PluginValue(plugin, index, kind, SettingsPage::Plugins)
        if app.settings.keyboard && app.focus == Focus::Settings
            && app.settings.selected == Setting::PluginReset(plugin, index, kind));
    let color = if hovered || focused {
        p.accent
    } else {
        p.text_dim
    };
    let x = end + 10.0;
    let label = app.reset_label(setting);
    let last = if matches!(setting, Setting::PluginValue(..)) {
        ui_text_small(frame, app, x, line, label, color, clip)
    } else {
        ui_text(frame, app, x, line, label, color, clip)
    };
    let hit = Rect::new(x - 4.0, line.y, last - x + 8.0, line.h);
    if focused {
        outline(frame, p.accent, hit.inset(0.0, 3.0), RADIUS_ROW, clip);
    }
    app.hits.reset_links.push((setting, hit));
}

/// 绘制「关于」页的链接：右对齐的显示名后跟外链箭头；在应用内打开的更新日志后跟朝右的箭头。
///
/// 悬停时只在内容处铺悬停底色（[`winc_layout::value_area`]），点击范围与之相同。
fn draw_link(app: &App, frame: &mut Frame<'_>, row: &SettingRow, clip: Rect) {
    let p = &*app.palette;
    let text = winc_layout::about_value(row.setting).unwrap_or_default();
    let text_w = frame.measure(Font::ui(app.fonts.ui), &text);
    let icon_w = winc_layout::LINK_ICON_W;
    let area = winc_layout::value_area(row.control, text_w + icon_w);
    if app.settings.hover == Some(SettingsPart::Link(row.setting)) {
        frame.rect_clipped(area, RADIUS_ROW, p.hover, clip);
    }
    let right = area.right() - SETTINGS_GLYPH_PAD;
    let center = (right - 4.5, area.y + area.h / 2.0);
    if row.setting == Setting::ReleaseNotes {
        icons::chevron(frame, center, 6.5, Direction::Right, p.text_dim, clip);
    } else {
        icons::external(frame, center, p.text_dim, clip);
    }
    ui_text(
        frame,
        app,
        right - icon_w - text_w,
        area,
        &text,
        p.text_muted,
        clip,
    );
}

/// 返回两行高的设置行中，名称所在的行和下方说明所在的行。
pub(super) fn two_lines(row: Rect) -> (Rect, Rect) {
    let top = Rect::new(row.x, row.y + 5.0, row.w, 26.0);
    let bottom = Rect::new(row.x, top.bottom() - 2.0, row.w, 20.0);
    (top, bottom)
}

/// 绘制一种语言名称下方的说明行：工具是如何确定的（指定了命令时为命令本身），其后是警告，
/// 可安装的工具再跟一个「安装方法…」链接。
///
/// 空间不足时先截短前面的说明文本，警告本身放不下时在末尾截短。说明为空时警告从行首开始。
fn draw_tool_detail(app: &mut App, frame: &mut Frame<'_>, setting: Setting, line: Rect) {
    let p = &*app.palette;
    let Some(row) = app.settings.tool_row(setting) else {
        return;
    };
    let size = app.fonts.ui_small;
    let link = match setting {
        Setting::LspCommand(..) if !app.terminal_enabled() => t!("lsp-install-with-terminal"),
        Setting::LspCommand(..) => t!("lsp-install"),
        _ => t!("format-install-link"),
    };
    // 说明、警告、链接之间的间距（逻辑像素）。
    const GAP: f32 = 10.0;

    let link_w = if row.install.is_empty() {
        0.0
    } else {
        GAP + frame.measure(Font::ui(size), link)
    };
    let gap = if row.detail.is_empty() { 0.0 } else { GAP };
    let warning = (row.warning.as_ref())
        .map(|w| ellipsize(frame, w, size, (line.w - gap - 16.0 - link_w).max(0.0)));
    let warning_w = warning
        .as_ref()
        .map_or(0.0, |w| gap + 16.0 + frame.measure(Font::ui(size), w));
    let room = (line.w - warning_w - link_w).max(0.0);
    let detail = ellipsize(frame, &row.detail, size, room);
    let mut x = ui_text_small(frame, app, line.x, line, &detail, p.text_muted, line);

    if let Some(warning) = &warning {
        x += gap;
        let icon = (x + 6.0, icon_center_y(app, line, size) - 0.5);
        icons::warning(frame, icon, p.warning, line);
        x = ui_text_small(frame, app, x + 16.0, line, warning, p.warning, line);
    }
    if !row.install.is_empty() {
        x += GAP;
        let end = ui_text_small(frame, app, x, line, link, p.accent, line);
        let hit = Rect::new(x - 2.0, line.y, end - x + 4.0, line.h);
        if app.settings.hover == Some(SettingsPart::Install(setting)) {
            let underline = Rect::new(x, (line.bottom() - 4.0).round(), end - x, 1.0);
            frame.rect_clipped(underline, 0.0, p.accent, line);
        }
        app.hits.install_links.push((setting, hit));
    }
}
