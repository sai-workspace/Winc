//! 提交说明输入区与提交操作。

use super::*;

/// 返回提交信息框 `rect` 内放置文字行的区域。
///
/// 上下留 [`MESSAGE_PAD`]；行高中字形上下各有 `(MESSAGE_LINE - 字号) / 2` 的空白，左右的留白
/// 加上同样的宽度，使文字与边框的可见间距四边相等。
pub(super) fn message_area(app: &App, rect: Rect) -> Rect {
    let side = MESSAGE_PAD + (MESSAGE_LINE - app.fonts.ui).max(0.0) / 2.0;
    rect.inset(side, MESSAGE_PAD)
}

/// 绘制底部的提交卡片：提交信息（折好的行是 `wrap`），底行左边是「修改上次提交」，右边是「提交 ⌄」
/// 拆分按钮。不显示卡片时什么也不画。
///
/// 整张卡片就是提交信息的输入框：平时没有边框，铺一层比侧栏深一点的中性底色；有焦点时换成编辑区的底
/// 色，外圈画强调色，和搜索框一样。
///
/// 卡片滑进、滑出时有一部分在视图底部下面，整张裁在侧栏里；滑出途中已经不该再提交，不响应点击。
pub(super) fn draw_compose(
    app: &mut App,
    frame: &mut Frame<'_>,
    parts: &CommitParts,
    wrap: AreaWrap,
    hits: &mut Vec<(Rect, CommitTarget)>,
) -> Option<Rect> {
    let panel = app.layout.sidebar;
    let mut leaving = Vec::new();
    let hits = if app.commit_compose_shown() {
        hits
    } else {
        &mut leaving
    };
    frame.within(panel, |frame| draw_card(app, frame, parts, wrap, hits))
}

/// 绘制提交卡片本身，见 [`draw_compose`]。
fn draw_card(
    app: &mut App,
    frame: &mut Frame<'_>,
    parts: &CommitParts,
    wrap: AreaWrap,
    hits: &mut Vec<(Rect, CommitTarget)>,
) -> Option<Rect> {
    let card = parts.card?;
    let p = &*app.palette;
    let panel = app.layout.sidebar;
    let focused = app.focus == Focus::CommitMessage;
    field_box(app, frame, card, p.sidebar_bg, focused, false);
    // 框高过渡途中文字按过渡结束后的高度排版，只绘制在当前的框内，行的位置和滚动量不随框高变化。
    let rect = parts.message;
    let area = message_area(app, parts.message_settled);
    let mut field = std::mem::take(&mut app.git.commit.message);
    // 占位文字只写快捷键：分支就在上面一行，长分支名写进来会被截掉。
    let key = if cfg!(target_os = "macos") {
        "⌘↩"
    } else {
        "Ctrl+Enter"
    };
    let placeholder = if app.git.commit.amend {
        t!("git-commit-message-amend-placeholder").to_owned()
    } else {
        t!("git-commit-message-placeholder", key = key)
    };
    let caret = frame.within(rect, |frame| {
        draw_area_field(app, frame, area, &mut field, wrap, &placeholder, focused)
    });
    app.git.commit.message = field;
    let clip = panel.intersect(card);

    // 「修改上次提交」整段可点击。悬停时加深勾选框的边框和文字，不铺底色：勾选框与按钮左对齐，
    // 底色的边缘会与它重合。
    if let Some(amend) = parts.amend {
        let hovered = app.pointer.hover == Hover::Commit(CommitTarget::Amend);
        let cy = amend.y + amend.h / 2.0;
        let state = (app.git.commit.amend || app.git.commit.into.is_some()).then_some(true);
        let border = p.text_dim.alpha(if hovered { 1.0 } else { 0.55 });
        let ink = if hovered { p.text } else { p.text_muted };
        let check = (amend.x + AMEND_CHECK, cy);
        icons::checkbox(
            frame,
            check,
            state,
            p.accent,
            border,
            p.text_on_accent,
            clip,
        );
        let x = amend.x + AMEND_TEXT;
        ui_text_small(frame, app, x, amend, &amend_text(app), ink, clip);
        hits.push((amend, CommitTarget::Amend));
    }

    // 「提交 ⌄」：强调色的拆分按钮，左边「✓ 提交」，右边一道细竖线隔开下拉箭头。无法提交（见
    // `CommitState::blocker`）时按钮整体变淡且悬停不变色；变基暂停时无需勾选即可继续；正在提交时保
    // 持强调色、不响应悬停。底行放得下时「提交并推送…」排在提交按钮旁边，放不下时推送在下拉菜单里。
    let (main, menu) = (parts.commit, parts.commit_menu);
    // 下拉箭头紧贴提交按钮时两者连成一个拆分按钮，否则各自成块。
    let joined = parts.push.is_none() && (menu.x - main.right()).abs() < 0.5;
    let whole = match joined {
        true => Rect::new(main.x, main.y, menu.right() - main.x, main.h),
        false => main,
    };
    let busy = app.git.commit.busy;
    let ready = !busy
        && app
            .git
            .status
            .as_ref()
            .is_some_and(|s| app.commit_blocker(s).is_none());
    // 刚提交成功时提交信息已清空，按钮本应变淡；显示「已提交」期间仍使用强调色。
    let done = app.git.commit.committed.as_ref().filter(|_| !busy);
    // 不能提交时铺一层很淡的强调色、字用淡强调色：仍看得出这是主按钮，旁边灰色的「提交并推送…」
    // 是次要按钮。不把蓝底和白字一起调淡：浅色主题里那样的对比度不足。
    let (fill, ink, shade) = if ready || busy || done.is_some() {
        (
            p.accent_fill,
            p.text_on_accent,
            p.text_on_accent.alpha(0.12),
        )
    } else {
        (p.accent.alpha(0.12), p.accent.alpha(0.6), p.hover)
    };
    frame.rounded(whole, RADIUS_ROW, fill);
    let open = app.overlays.menu_button == Some(crate::app::MenuButton::CommitButton);
    let hover = |target: CommitTarget| !busy && app.pointer.hover == Hover::Commit(target);
    if hover(CommitTarget::Commit) && ready {
        frame.rect_clipped(main, RADIUS_ROW, shade, whole);
    }
    hits.push((main, CommitTarget::Commit));
    let menu_lit = hover(CommitTarget::CommitMenu) || open;
    if let Some(push) = parts.push {
        draw_push_button(app, frame, push, ready, panel.intersect(card));
        hits.push((push, CommitTarget::CommitPush));
    }
    if let Some(rect) = parts.generate {
        draw_generate_button(app, frame, rect, panel.intersect(card));
        hits.push((rect, CommitTarget::Generate));
    }
    if !joined {
        draw_button(frame, p, menu, panel.intersect(card), menu_lit, open);
        let arrow = if menu_lit { p.text } else { p.text_muted };
        icons::chevron(frame, center(menu), 6.0, Direction::Down, arrow, menu);
    } else {
        if menu_lit {
            frame.rect_clipped(menu, RADIUS_ROW, shade, whole);
        }
        let divider = Rect::new(menu.x, menu.y + 6.0, 1.0, menu.h - 12.0);
        frame.rect_clipped(divider, 0.0, ink.alpha(ink.a * 0.3), whole);
        icons::chevron(frame, center(menu), 6.0, Direction::Down, ink, whole);
    }
    hits.push((menu, CommitTarget::CommitMenu));
    let size = app.fonts.ui_small;
    let text = commit_button_text(app);
    let text_w = frame.measure(Font::ui(size), &text);
    let x = (main.x + (main.w - text_w) / 2.0).round();
    let clip = panel.intersect(main);
    ui_text_small(frame, app, x, main, &text, ink, clip);

    // 首行的格式提示（过长、没有空行）：不阻止提交，用提示色靠右写在「修改上次提交」一行；
    // 没有那一行时写在按钮和下拉箭头之间。放不下时不写。
    if let Some(hint) = app.commit_message_hint() {
        let (left, row) = match parts.amend {
            Some(amend) => (amend.right() + 8.0, amend),
            None => (
                parts.push.map_or(main.right(), |push| push.right()) + 8.0,
                main,
            ),
        };
        let right = match parts.amend {
            Some(_) => menu.right() - 4.0,
            None => parts.generate.unwrap_or(menu).x - 8.0,
        };
        let hint_w = frame.measure(Font::ui(size), &hint);
        if right - left >= hint_w {
            let room = Rect::new(left, row.y, right - left, row.h);
            let clip = panel.intersect(card).intersect(room);
            ui_text_small(frame, app, right - hint_w, row, &hint, p.warning, clip);
        }
    }

    caret
}

/// 画与提交按钮并排的「提交并推送…」：次要按钮，淡底色、正文色的字；`ready` 为假（这时无法
/// 提交）时字变淡，悬停不变色。
fn draw_push_button(app: &App, frame: &mut Frame<'_>, rect: Rect, ready: bool, clip: Rect) {
    let p = &*app.palette;
    frame.rect_clipped(rect, RADIUS_ROW, p.hover, clip);
    if ready && app.pointer.hover == Hover::Commit(CommitTarget::CommitPush) {
        frame.rect_clipped(rect, RADIUS_ROW, p.hover, clip);
    }
    let text = t!("git-commit-push-button");
    let width = frame.measure(Font::ui(app.fonts.ui_small), text);
    let x = (rect.x + (rect.w - width) / 2.0).round();
    let ink = if ready { p.text } else { p.text_dim };
    ui_text_small(frame, app, x, rect, text, ink, clip.intersect(rect));
}

/// 绘制「生成提交信息」：无底色的图标按钮，悬停时铺底色；生成期间图标换为转动的圆弧，按钮保持
/// 按下时的底色。
fn draw_generate_button(app: &App, frame: &mut Frame<'_>, rect: Rect, clip: Rect) {
    let p = &*app.palette;
    let running = app.git.commit.generating.running();
    let hovered = app.pointer.hover == Hover::Commit(CommitTarget::Generate);
    draw_button(frame, p, rect, clip, hovered, running);
    let color = if hovered || running {
        p.text
    } else {
        p.text_muted
    };
    let clip = clip.intersect(rect);
    match running {
        true => icons::spinner(frame, center(rect), 5.0, icons::spin_turn(), color, clip),
        false => icons::stroke(frame, icons::Icon::Edit, center(rect), color, clip),
    }
}

/// 提交按钮上的文字；按钮上只有文字，没有图标。
///
/// 合并、变基暂停时按钮用于完成当前操作；刚提交成功时短暂显示新提交的提交号；平时写明提交几个
/// 文件，分支写在上方的分支行里。
pub(super) fn commit_button_text(app: &App) -> String {
    let busy = app.git.commit.busy;
    let done = app.git.commit.committed.as_ref().filter(|_| !busy);
    let operation = app.git.status.as_ref().and_then(|s| s.operation);
    let clean = (app.git.status.as_ref()).is_some_and(|s| s.entries.is_empty());
    let text = match (busy, operation, app.git.commit.amend) {
        _ if let Some((oid, _)) = done => t!("git-commit-button-committed", oid = oid.as_str()),
        _ if app.commit_pushes() => return t!("menu-commit-and-push").to_owned(),
        (false, None, _) if app.git.commit.into.is_some() => {
            return t!("git-commit-button-rebase").to_owned();
        }
        (true, ..) => t!("git-commit-button-committing").to_owned(),
        (false, Some(Operation::Rebase), _) => t!("git-commit-button-continue-rebase").to_owned(),
        (false, Some(Operation::Merge), _) => t!("git-commit-button-finish-merge").to_owned(),
        (false, Some(Operation::CherryPick), _) => {
            t!("git-commit-button-finish-cherry-pick").to_owned()
        }
        (false, Some(Operation::Revert), _) => t!("git-commit-button-finish-revert").to_owned(),
        (false, None, true) => t!("git-commit-button-amend").to_owned(),
        (false, None, false) if clean => t!("git-commit-button-nothing").to_owned(),
        (false, None, false) => t!("git-commit-button").to_owned(),
    };
    match app.commit_scope().filter(|_| !busy && done.is_none()) {
        Some(CommitScope::Staged(count)) => t!("git-commit-button-files", count = count),
        Some(CommitScope::All(_)) => t!("git-commit-button-all").to_owned(),
        Some(CommitScope::Nothing) | None => text,
    }
}

/// 提交信息上方那一行勾选项的文字：「修改上次提交」，修正、压缩到历史提交时写明到哪个提交。
pub(super) fn amend_text(app: &App) -> String {
    match &app.git.commit.into {
        Some(into) => {
            let commit = crate::app::git::log::short(&into.oid);
            match into.squash {
                true => t!("git-commit-into-squash", commit = commit),
                false => t!("git-commit-into-fixup", commit = commit),
            }
        }
        None => t!("git-commit-amend").to_owned(),
    }
}
