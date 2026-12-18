//! 【状态栏】【编辑器】绘制 IDE 信息与状态栏操作。

use super::*;

/// 绘制状态栏，并更新路径段和右侧可点击项的命中区域（`StatusState::crumb_hits`、
/// `StatusState::hits`）。
pub(in crate::view) fn draw_status(app: &mut App, frame: &mut Frame<'_>) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let bar = app.layout.status;
    frame.surface(bar, p.frame_bg);
    // 隐藏时只剩窗口底边的边距；Vim 命令行临时占用这一行。
    let prompt = app.vim_prompt_open();
    if !prompt && !app.status_bar_shown() {
        return;
    }
    // 标识色只淡染状态栏内部，左右与卡片对齐，文字、图标和悬停态沿用主题配色。
    if let Some(&rgb) = app
        .editor
        .root()
        .and_then(|root| app.status.colors.get(root))
    {
        let band = bar.inset(ISLAND_MARGIN, ISLAND_GAP / 2.0);
        frame.rect_clipped(band, RADIUS_ROW, Color::hex(rgb).alpha(0.16), bar);
    }
    if prompt {
        draw_command_line(app, frame);
        return;
    }
    // 绘制各组时同时读取 `app`，因此过渡状态先移出，绘制结束后恢复。
    let animate = app.animate_status();
    let mut motion = std::mem::take(&mut app.status.motion);

    let doc = app.editor.active();
    // 无法显示文本的文件没有光标、编码等信息；仍在读取中的文件这些信息也尚不可用。
    // 「未提交的更改」标签下面是一个空文档，没有光标、编码和语言可说。
    let combined = app.combined_active();
    let shown = doc.filter(|d| d.shows_text() && !d.is_pending() && !combined);
    let mut right = bar.right() - 14.0;
    let mut status_hits = Vec::new();

    // 最右边始终是设置按钮，不随模块和当前文档变化：悬停时与其他可点击项一样铺按钮底色。
    let item = StatusItem::Settings;
    let (pill, center) = icon_slot(bar, &mut right, GEAR_INK, 1.0);
    let hovered = app.pointer.hover == Hover::Status(item);
    draw_button(frame, p, pill, bar, hovered, false);
    let color = if hovered { p.text } else { p.text_muted };
    icons::gear(frame, center, color, bar);
    status_hits.push((pill, item));

    // 终端模块开着时左边是终端面板的开关：悬停时与其他可点击项一样铺按钮底色，面板开着时图标亮、
    // 保存时灰。面板保存、后台有命令结束了时右上角一个小点（失败了是红的），和标签上的一样。开关模
    // 块时淡入淡出，左边的几项跟着滑过去（`App::track_modules`）；消失途中点不到。
    let enabled = app.terminal_enabled();
    let share = app.motion.module_fx.terminal.share(enabled);
    let opacity = app.motion.module_fx.terminal.opacity(enabled);
    if share > 0.0 {
        let item = StatusItem::Terminal;
        let (pill, center) = icon_slot(bar, &mut right, BOX_INK, share);
        let open = app.terminal.primary.open;
        let hovered = enabled && app.pointer.hover == Hover::Status(item);
        frame.with_opacity(opacity, |frame| {
            draw_button(frame, p, pill, bar, hovered, false);
        });
        let color = if open || hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::terminal(frame, center, color.alpha(opacity), bar);
        let t = &app.terminal;
        let unseen = (0..t.group_count())
            .filter(|&at| {
                if t.editor_at(at).is_none()
                    && t.group_dock(at) == crate::app::terminal::Dock::Other
                {
                    !t.group_shown(at)
                } else {
                    !open
                }
            })
            .flat_map(|at| t.group_tabs(at))
            .filter_map(|tab| tab.group_mark())
            .filter(|&mark| mark != crate::app::terminal::TabMark::Busy);
        // 收起的终端里最要紧的一个点：运行中的不算。
        if let Some(mark) = unseen.min() {
            let dot = terminal::mark_color(p, mark);
            let at = Rect::new(pill.right() - 7.0, pill.y + 2.0, 5.0, 5.0);
            frame.rect_clipped(at, 2.5, dot.alpha(opacity), bar);
        }
        if app.terminal_enabled() {
            status_hits.push((pill, item));
        }
    }

    draw_other_terminal_toggle(app, frame, bar, &mut right, &mut status_hits);
    draw_git_panel_toggle(app, frame, bar, &mut right, &mut status_hits);
    if !app.agent_workspace_mode() {
        draw_agent_toggle(app, frame, bar, &mut right, &mut status_hits);
    }
    if !app.agent.open && app.config.agent_enabled != Some(false) && right > 280.0 {
        let (entry,hit) = super::agent::entry(app, frame, bar, right);
        app.hits.agent.push(entry,hit);
        right = entry.x - 8.0;
    }

    // 远程模块开着时终端开关左边是连接远端主机的按钮：点击打开主机面板。打开的目录在远端
    // 主机上时图标亮，否则灰。出现、消失的方式与终端开关相同。
    let enabled = app.remote_enabled();
    let share = app.motion.module_fx.remote.share(enabled);
    let opacity = app.motion.module_fx.remote.opacity(enabled);
    if share > 0.0 {
        let item = StatusItem::Remote;
        let (pill, center) = icon_slot(bar, &mut right, BOX_INK, share);
        let connected = app.editor.root().is_some_and(winc_backend::is_remote);
        let hovered = enabled && app.pointer.hover == Hover::Status(item);
        // 转发的菜单开着时按钮画成按下的样子。
        let pressed = app.overlays.menu_button == Some(MenuButton::Status(item));
        frame.with_opacity(opacity, |frame| {
            draw_button(frame, p, pill, bar, hovered, pressed);
        });
        // 打开着远端目录而连接已断开、或对端迟迟没有响应时用提醒色。
        let troubled = (app.editor.root().and_then(winc_backend::locate)).is_some_and(|at| {
            !winc_backend::remote::is_connected(&at.target)
                || winc_backend::remote::is_stalled(&at.target)
        });
        let color = if troubled {
            p.warning
        } else if connected || hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::remote(frame, center, color.alpha(opacity), bar);
        if enabled {
            status_hits.push((pill, item));
        }
    }

    draw_notices_button(app, frame, bar, &mut right, &mut status_hits);
    if app.agent_workspace_mode() {
        app.status.motion = motion;
        app.hits.status = status_hits;
        super::agent::draw(app, frame, bar, right);
        return;
    }
    let plugin_hits = crate::view::plugin_buttons::draw_status_buttons(app, frame, bar, &mut right);

    // 只读开关位于远程按钮左侧；文档因自身的状态而只读时不显示。
    // 只看 Markdown 预览时没有文本，同一个开关锁定预览里的编辑。
    let lock_doc = (shown.filter(|doc| doc.can_lock()))
        .or_else(|| doc.filter(|doc| doc.preview_lockable() && !combined));
    if let Some(doc) = lock_doc {
        let item = StatusItem::ReadOnly;
        let (pill, center) = icon_slot(bar, &mut right, LOCK_INK, 1.0);
        let locked = doc.readonly_reason().is_some();
        let hovered = app.pointer.hover == Hover::Status(item);
        let pressed = app.overlays.menu_button == Some(MenuButton::Status(item));
        draw_button(frame, p, pill, bar, hovered || locked, pressed);
        let color = if locked || hovered {
            p.text
        } else {
            p.text_muted
        };
        icons::status_lock(frame, center, !locked, color, bar);
        status_hits.push((pill, item));
    }

    // 后台检查更新找到了新版本：在终端开关左边放一个更新按钮（见 [`update_button`]）。
    let mut items = Vec::new();
    if let Some(button) = update_button(app) {
        items.push((StatusKey::Update, button.label, Some(StatusItem::Update)));
    }
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        &[StatusKey::Update],
        items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    // Git 模块开着、目录在仓库里时是工作树（有多个位置时）和分支名，分支名有上游时跟着领先落后的
    // 提交数，有分支操作在跑时跟着在做什么。点击弹出系统菜单。开关模块、换仓库时淡入淡出
    // （`App::track_modules`），消失途中用最后绘制的分支名。排在文档信息右侧：光标位置、选区和字数
    // 改变宽度时不移动分支名。
    let live = app
        .git
        .status
        .as_ref()
        .and_then(branch_label)
        .map(|mut label| {
            if let Some(running) = &app.git.branch.running {
                label.push_str(" · ");
                label.push_str(&t!(
                    "workspace-status-branch-running",
                    task = running.as_str()
                ));
            } else if let Some(operation) = app.git.status.as_ref().and_then(|s| s.operation) {
                label.push_str(" · ");
                let operation = operation.label();
                label.push_str(&t!(
                    "workspace-status-branch-operation",
                    operation = operation
                ));
            }
            label
        });
    let share = app.motion.module_fx.branch.share(live.is_some());
    let opacity = app.motion.module_fx.branch.opacity(live.is_some());
    if live.is_some() {
        app.motion.module_fx.branch_label.clone_from(&live);
    }
    if let Some(label) = live.or_else(|| app.motion.module_fx.branch_label.clone())
        && share > 0.0
    {
        let start = right;
        let mut items = Vec::new();
        if app.git.status.is_some() && app.git_has_locations() {
            let (name, worktree) = app.git_location_label();
            let name = worktree.map_or(name.clone(), |worktree| format!("{name} › {worktree}"));
            items.push((StatusKey::Worktree, name, Some(StatusItem::Worktree)));
        }
        items.push((StatusKey::Branch, label, Some(StatusItem::Branch)));
        draw_group(
            frame,
            app,
            &mut motion,
            animate,
            &[StatusKey::Worktree, StatusKey::Branch],
            items,
            opacity,
            bar,
            &mut right,
            &mut status_hits,
        );
        right = start - (start - right) * share;
    }

    // 图片、SVG 预览：依次显示图片大小（像素）、文件大小、格式，以及 SVG 中未能绘制的特性。
    // 切换源代码与预览的按钮在标签栏右端（`Layout::preview`）。
    let mut items = Vec::new();
    if let Some(picture) = doc.and_then(|d| d.picture()) {
        if !picture.missing().is_empty() {
            let features = picture.missing().join(t!("workspace-list-separator"));
            let text = t!("workspace-status-not-shown", features = features);
            items.push((StatusKey::PictureMissing, text, None));
        }
        let size = format!("{} × {}", picture.width, picture.height);
        items.push((StatusKey::PictureSize, size, None));
        let file = winc_preview::image::size_label(picture.file_size);
        items.push((StatusKey::PictureFile, file, None));
        items.push((StatusKey::PictureFormat, picture.format.to_owned(), None));
    }
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        PICTURE,
        items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    // PDF 预览：视口中线所在的页和总页数。
    let mut items = Vec::new();
    if let Some((page, total)) = app.preview.pdf.page {
        let text = t!("preview-pdf-page", page = page + 1, total = total);
        items.push((StatusKey::PdfPage, text, None));
    }
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        PDF,
        items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    let mut items = Vec::new();
    if let Some(doc) = shown {
        let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
        let selected = doc.selection.to() - doc.selection.from();
        let language = doc.highlighter.language();
        let extra = doc.extra_selections();
        let position = if extra.is_empty() {
            let position = format!("{}:{}", line + 1, col + 1);
            // 选区跨过多行时同时显示行数。
            match (selected, doc.text().lines_spanned(doc.selection.range())) {
                (0, _) => position,
                (n, 1) => t!(
                    "workspace-status-position-selected",
                    position = position,
                    count = n
                ),
                (n, lines) => t!(
                    "workspace-status-position-lines",
                    position = position,
                    lines = lines,
                    count = n
                ),
            }
        } else {
            // 多光标：显示选区个数和一共选中的字符数。
            let count = extra.len() + 1;
            match selected + doc.extra_selected_chars() {
                0 => t!("workspace-status-selections", count = count),
                n => t!(
                    "workspace-status-selections-chars",
                    count = count,
                    chars = n
                ),
            }
        };
        let indent = indent_label(doc.indent(), doc.tab_width(app.editor.tab_width));
        // 仅供查看的标签（格式化输出）没有可修改的缩进、行尾和编码。
        let clickable = |item| doc.title.is_none().then_some(item);

        items = vec![(StatusKey::Position, position, Some(StatusItem::Position))];
        if let Some((total, selected)) = app.word_count() {
            let words = match selected {
                0 => t!("workspace-status-words", count = total),
                n => t!(
                    "workspace-status-words-selected",
                    selected = n,
                    count = total
                ),
            };
            items.insert(0, (StatusKey::Words, words, None));
        }
        items.extend([
            (
                StatusKey::LineEnding,
                doc.line_ending.label().to_owned(),
                clickable(StatusItem::LineEnding),
            ),
            (
                StatusKey::Encoding,
                winc_editor::encoding::label(doc.encoding).to_owned(),
                clickable(StatusItem::Encoding),
            ),
            (StatusKey::Indent, indent, clickable(StatusItem::Indent)),
            (
                StatusKey::Language,
                language.name.to_owned(),
                clickable(StatusItem::Language),
            ),
        ]);
    } else if let Some(view) = doc.and_then(|d| d.hex.as_deref()) {
        // 十六进制视图：光标所在的偏移和选中的字节数；编码一项可以切回文本。
        let range = view.selection();
        let offset = format!("0x{:X}", view.head);
        let position = match range.end - range.start {
            0 | 1 => t!("hex-status-offset", offset = offset),
            n => t!("hex-status-selected", offset = offset, count = n),
        };
        let hex = t!("editor-encoding-hex").to_owned();
        items = vec![
            (StatusKey::Position, position, Some(StatusItem::Position)),
            (StatusKey::Encoding, hex, Some(StatusItem::Encoding)),
        ];
    }
    if let Some(label) = app.lsp_status() {
        let label = lsp_label(label, app.lsp_counts());
        items.push((StatusKey::Lsp, label, Some(StatusItem::Lsp)));
    }
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        DOCUMENT,
        items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    if let Some(doc) = shown {
        // 只读和大文件是需要留意的状态，用带底色的小胶囊排在右侧一组的最左边。
        let flags = [
            (doc.readonly, t!("workspace-status-readonly"), true),
            (doc.is_large(), t!("workspace-status-large-file"), false),
        ];

        for (_, text, locked) in flags.into_iter().filter(|(on, ..)| *on) {
            let icon_w = if locked { 13.0 } else { 0.0 };
            let w = frame.measure(Font::ui(app.fonts.ui_small), text) + icon_w + 16.0;
            let chip = Rect::new(right + 8.0 - w, bar.y + 4.0, w, bar.h - 8.0);
            frame.rounded(chip, chip.h / 2.0, p.selected_inactive);

            if locked {
                let cy = icon_center_y(app, chip, app.fonts.ui_small);
                icons::lock(frame, (chip.x + 13.0, cy), p.text_muted, bar);
            }

            let x = chip.x + 8.0 + icon_w;
            ui_text_small(frame, app, x, chip, text, p.text_muted, bar);
            right = chip.x - 10.0;
        }
    }

    let left = Rect::new(bar.x, bar.y, (right - 16.0 - bar.x).max(0.0), bar.h);
    let mut x = bar.x + 14.0;
    let mut hits = Vec::new();

    // 消息和 Vim 模式的状态先占位，消息最多占左侧的一半；路径和键路径排在余下的宽度内。
    let size = app.fonts.ui_small;
    let half = left.w / 2.0;
    let vim = app.vim_status();
    let message = app.status_text().map(std::borrow::Cow::into_owned);
    let message = message.as_deref();
    let mut reserved = 0.0;
    if let Some(vim) = &vim {
        reserved += frame.measure(Font::ui(size), vim) + 16.0;
    }
    if let Some(message) = message {
        reserved += frame.measure(Font::ui(size), message).min(half);
    }

    if doc.is_some() {
        let crumbs = app.crumbs();
        let budget = (left.right() - x - 24.0 - reserved).max(0.0);
        // 工作区以外的文件只有一段完整路径，最多占左侧的一半。
        let max = if crumbs.len() == 1 {
            budget.min(half)
        } else {
            budget
        };
        let names: Vec<&str> = crumbs.iter().map(|crumb| crumb.name.as_str()).collect();
        let path = crumbs.first().is_some_and(|crumb| crumb.path.is_some());
        let shown = crumbs::fit(frame, &names, path, size, max);
        let used = crumbs::width(frame, &shown, size);

        for (at, part) in shown.iter().enumerate() {
            let (i, name) = (part.index, &part.name);
            let crumb = i.map(|i| &crumbs[i]);
            if at > 0 {
                let arrow = (
                    x + CRUMB_GAP / 2.0,
                    icon_center_y(app, bar, app.fonts.ui_small),
                );
                icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, left);
                x += CRUMB_GAP;
            }

            // 有路径的段可点击：悬停时铺按钮底色，其目录菜单打开时显示为按下状态。
            if let Some(i) = i.filter(|_| crumb.is_some_and(|crumb| crumb.path.is_some())) {
                let w = frame.measure(Font::ui(app.fonts.ui_small), name);
                let pill = Rect::new(x - CRUMB_PAD, bar.y + 4.0, w + 2.0 * CRUMB_PAD, bar.h - 8.0);
                let hovered = app.pointer.hover == Hover::Crumb(i);
                draw_button(
                    frame,
                    p,
                    pill,
                    left,
                    hovered,
                    app.overlays.menu_button == Some(MenuButton::Crumb(i)),
                );
                if pill.x < left.right() {
                    let visible = pill.w.min(left.right() - pill.x);
                    hits.push((Rect::new(pill.x, pill.y, visible, pill.h), i));
                }
            }

            let color = if i.is_some_and(|i| i + 1 == crumbs.len()) {
                p.text
            } else {
                p.text_muted
            };
            x = ui_text_small(frame, app, x, bar, name, color, left);
        }

        // 配置文件中光标所在的键路径：接在文件名之后，颜色较淡，放不下时从中间截短，余下的
        // 宽度不超过 `MIN_TEXT` 时不显示。
        let room = budget - used - CRUMB_GAP;
        if let Some(path) = app.key_path().filter(|_| room > MIN_TEXT) {
            let arrow = (
                x + CRUMB_GAP / 2.0,
                icon_center_y(app, bar, app.fonts.ui_small),
            );
            icons::chevron(frame, arrow, 6.5, Direction::Right, p.text_dim, left);
            x += CRUMB_GAP;
            let path = ellipsize(frame, &path, app.fonts.ui_small, room);
            x = ui_text_small(frame, app, x, bar, &path, p.text_muted, left);
        }

        x += 24.0;
    }

    // Vim 模式的状态（模式、未完成的按键）排在消息之前。
    if let Some(vim) = vim {
        x = ui_text_small(frame, app, x, bar, &vim, p.text, left) + 16.0;
    }

    // 消息放不下时从中间截短，悬停时提示全文；可用宽度不超过 `MIN_TEXT` 时不显示。
    let room = left.right() - x;
    app.hits.status_message = None;
    if let Some(message) = message
        && room > MIN_TEXT
    {
        let shown = ellipsize(frame, message, app.fonts.ui_small, room);
        let end = ui_text_small(frame, app, x, bar, &shown, p.status_message, left);
        if shown != message {
            app.hits.status_message = Some(Rect::new(x, bar.y, end - x, bar.h));
        }
    }

    app.status.motion = motion;
    app.hits.crumbs = hits;
    app.hits.status = status_hits;
    // 状态栏的插件按钮在绘制时才排好，排布变化时插件设置页「按钮与命令」一组随之更新。
    if app.hits.plugin_status != plugin_hits {
        app.hits.plugin_status = plugin_hits;
        app.refresh_plugin_shown();
    }
}
