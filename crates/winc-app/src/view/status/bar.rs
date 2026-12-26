//! 【状态栏】【编辑器】绘制 IDE 信息与状态栏操作。

use super::*;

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
    let mut status_hits = std::mem::take(&mut app.hits.status);
    status_hits.clear();

    let small = app.fonts.ui_small;
    let markdown_preview = doc.filter(|doc| {
        doc.preview_mode() == winc_editor::PreviewMode::Preview
            && doc.preview_kind() == Some(winc_editor::PreviewKind::Markdown)
            && doc.can_lock()
            && !combined
    });
    let lock_doc = shown.filter(|doc| doc.can_lock()).or(markdown_preview);
    let mut update_items = Vec::new();
    if let Some(button) = update_button(app) {
        update_items.push((StatusKey::Update, button.label, Some(StatusItem::Update)));
    }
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
    let mut branch_items = Vec::new();
    if live
        .or_else(|| app.motion.module_fx.branch_label.clone())
        .is_some()
        && share > 0.0
    {
        if app.git.status.is_some() && app.git_has_locations() {
            let (name, worktree) = app.git_location_label();
            let name = worktree.map_or(name.clone(), |worktree| format!("{name} › {worktree}"));
            branch_items.push((StatusKey::Worktree, name, Some(StatusItem::Worktree)));
        }
        let label = app
            .motion
            .module_fx
            .branch_label
            .clone()
            .unwrap_or_default();
        branch_items.push((StatusKey::Branch, label, Some(StatusItem::Branch)));
    }
    let mut picture_items = Vec::new();
    if let Some(picture) = doc.and_then(|d| d.picture()) {
        if !picture.missing().is_empty() {
            let features = picture.missing().join(t!("workspace-list-separator"));
            let text = t!("workspace-status-not-shown", features = features);
            picture_items.push((StatusKey::PictureMissing, text, None));
        }
        let size = format!("{} × {}", picture.width, picture.height);
        picture_items.push((StatusKey::PictureSize, size, None));
        let file = winc_preview::image::size_label(picture.file_size);
        picture_items.push((StatusKey::PictureFile, file, None));
        picture_items.push((StatusKey::PictureFormat, picture.format.to_owned(), None));
    }
    let mut pdf_items = Vec::new();
    if let Some((page, total)) = app.preview.pdf.page {
        let text = t!("preview-pdf-page", page = page + 1, total = total);
        pdf_items.push((StatusKey::PdfPage, text, None));
    }
    let mut doc_items = Vec::new();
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
        doc_items = vec![
            (StatusKey::Position, position, Some(StatusItem::Position)),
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
        ];
    } else if let Some(view) = doc.and_then(|d| d.hex.as_deref()) {
        // 十六进制视图：光标所在的偏移和选中的字节数；编码一项可以切回文本。
        let range = view.selection();
        let offset = format!("0x{:X}", view.head);
        let position = match range.end - range.start {
            0 | 1 => t!("hex-status-offset", offset = offset),
            n => t!("hex-status-selected", offset = offset, count = n),
        };
        let hex = t!("editor-encoding-hex").to_owned();
        doc_items = vec![
            (StatusKey::Position, position, Some(StatusItem::Position)),
            (StatusKey::Encoding, hex, Some(StatusItem::Encoding)),
        ];
    }
    // 字数在源码和 Markdown 预览中都显示，合并差异标签没有。
    if !combined && let Some((total, selected)) = app.word_count() {
        doc_items.insert(0, (StatusKey::Words, words_label(total, selected), None));
    }
    if let Some(label) = app.lsp_status() {
        let label = lsp_label(label, app.lsp_counts());
        doc_items.push((StatusKey::Lsp, label, Some(StatusItem::Lsp)));
    }
    let flags: Vec<(&'static str, bool)> = shown
        .map(|doc| {
            [
                (doc.readonly, t!("workspace-status-readonly"), true),
                (doc.is_large(), t!("workspace-status-large-file"), false),
            ]
            .into_iter()
            .filter(|(on, ..)| *on)
            .map(|(_, text, locked)| (text, locked))
            .collect()
        })
        .unwrap_or_default();

    // 窄窗口下先收起插件项，为 Winc 自身的状态项保留空间。
    let mut builtin_reserve = CRUMB_PAD;
    if let Some((label, ..)) = super::super::terminal::debug_status_badge(app) {
        builtin_reserve +=
            frame.measure(Font::ui(small), &label) + super::super::terminal::STATUS_CHROME + 6.0;
    }
    if lock_doc.is_some() {
        builtin_reserve += ICON_BUTTON_W + ITEM_GAP;
    }
    builtin_reserve += group_reserve(frame, small, &update_items);
    builtin_reserve += group_reserve(frame, small, &branch_items) * share;
    builtin_reserve += group_reserve(frame, small, &picture_items);
    builtin_reserve += group_reserve(frame, small, &pdf_items);
    builtin_reserve += group_reserve(frame, small, &doc_items);
    for (text, locked) in &flags {
        let icon_w = if *locked { 13.0 } else { 0.0 };
        builtin_reserve += frame.measure(Font::ui(small), text) + icon_w + 16.0 + ITEM_GAP;
    }
    let plugin_min_x = bar.x + MIN_RIGHT_X + builtin_reserve;

    // 图标按钮在最右边：内置按钮的顺序见 `STATUS`，其后是插件面板开关和插件按钮。
    let button_hits = super::super::bar_buttons::draw_status_builtins(app, frame, bar, &mut right);
    draw_plugin_panel_toggles(app, frame, bar, &mut right, plugin_min_x, &mut status_hits);
    let mut plugin_hits = std::mem::take(&mut app.hits.plugin_status);
    let changed = super::super::bar_buttons::draw_status_buttons(
        app,
        frame,
        bar,
        &mut right,
        ITEM_GAP,
        plugin_min_x,
        &mut plugin_hits,
    );
    // 代码插件的文字项默认紧挨着插件按钮，左对齐的排在右侧一组的开头（见下方）。
    super::super::bar_buttons::draw_status_texts(
        app,
        frame,
        bar,
        &mut right,
        ITEM_GAP,
        plugin_min_x,
        false,
        &mut status_hits,
    );
    draw_agent_toggle(app, frame, bar, &mut right, &mut status_hits);
    if !app.agent.open && app.config.agent_enabled != Some(false) && right > 280.0 {
        let (entry, hit) = super::agent::entry(app, frame, bar, right);
        app.hits.agent.push(entry, hit);
        right = entry.x - 8.0;
    }
    if app.agent_workspace_mode() {
        app.status.motion = motion;
        app.hits.status = status_hits;
        app.hits.status_buttons = button_hits;
        app.hits.plugin_status = plugin_hits;
        super::agent::draw(app, frame, bar, right);
        return;
    }
    draw_debug_status(app, frame, bar, &mut right, &mut status_hits);

    // 只读开关位于远程/插件按钮左侧；文档因自身的状态而只读时不显示。
    // 只看 Markdown 预览时没有文本，同一个开关也显示（包括开启「全部只读」时，便于关闭）。
    if let Some(doc) = lock_doc
        && let Some((pill, center)) = icon_slot(bar, &mut right, 1.0)
    {
        let item = StatusItem::ReadOnly;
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
        status_hits.push((pill.intersect(bar), item));
    }

    // 图标区已扣完 `ITEM_GAP`，文字项绘制时 pill 向右扩 `CRUMB_PAD`，这里先让出 `CRUMB_PAD`
    // 使图标区与左侧文字区之间的 pill 间距同样为 `ITEM_GAP`。
    right -= CRUMB_PAD;

    // 后台检查更新找到了新版本：在终端开关左边放一个更新按钮（见 [`update_button`]）。
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        &[StatusKey::Update],
        update_items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    // Git 模块开着、目录在仓库里时是工作树（有多个位置时）和分支名，分支名有上游时跟着领先落后的
    // 提交数，有分支操作在跑时跟着在做什么。点击弹出系统菜单。开关模块、换仓库时淡入淡出
    // （`App::track_modules`），消失途中用最后绘制的分支名。排在文档信息右侧：光标位置、选区和字数
    // 改变宽度时不移动分支名。
    if !branch_items.is_empty() {
        let start = right;
        draw_group(
            frame,
            app,
            &mut motion,
            animate,
            &[StatusKey::Worktree, StatusKey::Branch],
            branch_items,
            opacity,
            bar,
            &mut right,
            &mut status_hits,
        );
        right = start - (start - right) * share;
    }

    // 图片、SVG 预览：依次显示图片大小（像素）、文件大小、格式，以及 SVG 中未能绘制的特性。
    // 切换源代码与预览的按钮在标签栏右端（`Layout::preview`）。
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        PICTURE,
        picture_items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    // PDF 预览：视口中线所在的页和总页数。
    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        PDF,
        pdf_items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    draw_group(
        frame,
        app,
        &mut motion,
        animate,
        DOCUMENT,
        doc_items,
        1.0,
        bar,
        &mut right,
        &mut status_hits,
    );

    if !flags.is_empty() {
        // 只读和大文件是需要留意的状态，用带底色的小胶囊排在右侧一组的最左边。
        let mut chip_right = right + CRUMB_PAD;
        for (text, locked) in flags {
            let icon_w = if locked { 13.0 } else { 0.0 };
            let w = frame.measure(Font::ui(app.fonts.ui_small), text) + icon_w + 16.0;
            let chip = Rect::new(chip_right - w, bar.y + 4.0, w, bar.h - 8.0);
            if chip.x < bar.x + MIN_RIGHT_X {
                break;
            }
            frame.rect_clipped(chip, chip.h / 2.0, p.selected_inactive, bar);

            if locked {
                let cy = icon_center_y(app, chip, app.fonts.ui_small);
                icons::lock(frame, (chip.x + 13.0, cy), p.text_muted, bar);
            }

            let x = chip.x + 8.0 + icon_w;
            ui_text_small(frame, app, x, chip, text, p.text_muted, bar);
            chip_right = chip.x - ITEM_GAP;
            right = chip_right - CRUMB_PAD;
        }
    }
    let mut pill_right = right + CRUMB_PAD;
    super::super::bar_buttons::draw_status_texts(
        app,
        frame,
        bar,
        &mut pill_right,
        ITEM_GAP,
        bar.x + MIN_RIGHT_X,
        true,
        &mut status_hits,
    );
    right = pill_right - CRUMB_PAD;

    let left = Rect::new(bar.x, bar.y, (right - 16.0 - bar.x).max(0.0), bar.h);
    let mut x = bar.x + 14.0;
    let mut hits = std::mem::take(&mut app.hits.crumbs);
    hits.clear();

    // 远程连接（SSH / WSL / Docker）时在状态栏最左侧以胶囊完整展示主机名/IP，
    // 优先保证完整辨认，点击可管理端口转发或切换主机。
    let size = app.fonts.ui_small;
    if let Some((label, troubled)) = app.remote_status_badge() {
        let icon_w = 16.0;
        let pad_x = 8.0;
        let pill_x = bar.x + ISLAND_MARGIN;
        let max_pill_w = (left.right() - pill_x).max(0.0);
        let max_text_w = (max_pill_w - pad_x * 2.0 - icon_w).max(0.0);
        if max_text_w > 0.0 {
            let shown = ellipsize(frame, &label, size, max_text_w);
            let text_w = frame.measure(Font::ui(size), &shown);
            let pill_w = (pad_x * 2.0 + icon_w + text_w).min(max_pill_w);
            let pill = Rect::new(pill_x, bar.y + 4.0, pill_w, bar.h - 8.0);
            let item = StatusItem::Remote;
            let hovered = app.pointer.hover == Hover::Status(item);
            let pressed = app.overlays.menu_button == Some(MenuButton::Status(item));
            let ink = if troubled { p.warning } else { p.text };
            if troubled {
                let fill = p.warning.alpha(if pressed {
                    0.28
                } else if hovered {
                    0.22
                } else {
                    0.16
                });
                frame.rect_clipped(pill, RADIUS_ROW, fill, left);
            } else {
                frame.rect_clipped(pill, RADIUS_ROW, p.selected_inactive, left);
                if hovered || pressed {
                    frame.rect_clipped(pill, RADIUS_ROW, p.hover, left);
                }
            }
            let cy = icon_center_y(app, pill, size);
            icons::remote_small(frame, (pill.x + pad_x + 5.5, cy), ink, left);
            ui_text_small(frame, app, pill.x + pad_x + icon_w, pill, &shown, ink, left);
            status_hits.push((pill.intersect(left), item));
            x = pill.right() + 12.0;
        }
    }

    // 消息和 Vim 模式的状态先占位，消息最多占左侧的一半；路径和键路径排在余下的宽度内。
    let half = ((left.right() - x).max(0.0)) / 2.0;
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
    app.hits.status_buttons = button_hits;
    // 状态栏的插件按钮在绘制时才排好，排布变化时插件设置页「按钮与命令」一组随之更新。
    app.hits.plugin_status = plugin_hits;
    if changed {
        app.refresh_plugin_shown();
    }
}
