//! 【Winc Agent】【用量页头】页面标题、统计范围、导航操作与空状态。

use super::*;
use crate::view::{ButtonRole, draw_action_button};

/// 【Winc Agent】【固定页头】在 app 的 column 顶部按 page、report 和单位 unit 绘制筛选控件到 frame，返回可滚动正文范围。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    column: Rect,
    page: &UsagePage,
    report: Option<&Report>,
    unit: TokenUnit,
) -> Rect {
    let palette = app.palette.clone();
    let p = &*palette;
    let head = Rect::new(column.x, column.y, column.w, 30.0);
    let title_text = t!("agent-usage-title");
    let title_font = Font::ui(app.fonts.ui + 3.0).bold();
    let title_w = frame.measure(title_font, title_text).ceil();
    let unit_x = head.x + title_w + 10.0;
    let unit_w = head.w.min(94.0);
    let back_text = t!("agent-usage-back");
    let back_w = ui::action_button_w(app, frame, back_text, 74.0);
    let icon = unit_x + unit_w + 8.0 + 32.0 + back_w > head.right();
    let w = if icon { 26.0 } else { back_w };
    let back = Rect::new(head.right() - w, head.y + 2.0, w, 26.0);
    let refresh = Rect::new(back.x - 32.0, back.y, 26.0, 26.0);
    // 1. 【Winc Agent】【页面操作】给系统窗口控件留出顶栏，极窄时只绘制返回箭头
    let hot = hit(app, UsageAction::Back, back, column);
    if icon {
        draw_button(frame, p, back, column, hot, false);
        icons::chevron(
            frame,
            center(back),
            5.0,
            icons::Direction::Left,
            p.text,
            back,
        );
    } else {
        draw_action_button(app, frame, back, back_text, ButtonRole::Normal, true, hot);
    }
    let hot = hit(app, UsageAction::Refresh, refresh, column);
    draw_button(frame, p, refresh, column, hot, false);
    icons::refresh(
        frame,
        center(refresh),
        if hot { p.text } else { p.text_muted },
        refresh,
    );
    let title = Rect::new(
        head.x,
        head.y,
        title_w.min(refresh.x - head.x - 4.0),
        head.h,
    );
    label(
        frame,
        title,
        title_text,
        title_font,
        p.text,
        Align::Left,
        column,
    );

    // 2. 【Winc Agent】【单位切换】先给返回和刷新留出空间，极窄时将单位移至时段下方
    let units = [
        (UsageAction::Unit(TokenUnit::Chinese), "万/亿"),
        (UsageAction::Unit(TokenUnit::International), "K/M"),
    ];
    let selector = if head.w >= 540.0 && unit_x + unit_w + 12.0 <= refresh.x - 256.0 {
        Rect::new(refresh.x - 256.0, head.y + 1.0, 240.0, 28.0)
    } else {
        Rect::new(column.x, head.bottom() + 28.0, column.w.min(284.0), 28.0)
    };
    let unit_rect = if unit_x + unit_w + 8.0 <= refresh.x {
        Rect::new(unit_x, head.y + 2.0, unit_w, 26.0)
    } else {
        Rect::new(head.x, selector.bottom() + 6.0, unit_w, 26.0)
    };
    segments(
        app,
        frame,
        unit_rect,
        &units,
        UsageAction::Unit(unit),
        column,
    );

    // 3. 【Winc Agent】【时间筛选】使用快照内的实际区间，窄栏将时段控件换到下一行
    let periods = [
        t!("agent-usage-today"),
        t!("agent-usage-week"),
        t!("agent-usage-month"),
        t!("agent-usage-all"),
    ];
    let options =
        std::array::from_fn::<_, 4, _>(|i| (UsageAction::Period(Period::OPTIONS[i]), periods[i]));
    let source = t!("agent-usage-source");
    let interval = report
        .filter(|r| page.period != Period::Today && r.totals.calls > 0)
        .and_then(|r| Some((r.series.first()?, r.series.last()?)))
        .map(|(first, last)| {
            let from = first.range.split(' ').next().unwrap_or_default();
            let to = last.range.split(' ').next_back().unwrap_or_default();
            if from == to {
                from.to_owned()
            } else {
                format!("{from} – {to}")
            }
        });
    let caption = interval.map_or_else(
        || source.to_owned(),
        |dates| format!("{source}  ·  {dates}"),
    );
    let font = Font::ui(12.0);
    let sub = Rect::new(column.x, head.bottom() + 1.0, column.w, 21.0);
    let caption = if frame.measure(font, &caption) <= sub.w {
        &caption
    } else {
        source
    };
    label(frame, sub, caption, font, p.text_muted, Align::Left, column);
    segments(
        app,
        frame,
        selector,
        &options,
        UsageAction::Period(page.period),
        column,
    );
    let mut y = selector.bottom().max(sub.bottom()).max(unit_rect.bottom()) + 12.0;
    let mut notes = Vec::new();
    if let Some(data) = &page.loader.snapshot {
        if page.loader.loading() {
            notes.push(t!("agent-usage-updating").to_owned());
        } else if page.loader.failed {
            notes.push(t!("agent-usage-stale").to_owned());
        }
        if data.skipped > 0 {
            notes.push(t!("agent-usage-skipped", count = data.skipped.to_string()));
        }
    }
    for note in notes {
        for text in wrap_text_lines(frame, &note, font.size, column.w - 2.0).iter() {
            let row = Rect::new(column.x, y - 6.0, column.w, 18.0);
            label(frame, row, text, font, p.text_muted, Align::Left, column);
            y += 20.0;
        }
    }
    Rect::new(column.x, y, column.w, (column.bottom() - y).max(0.0))
}

/// 【Winc Agent】【空状态】按 page 读取状态在 frame 的 body 内绘制主题 p 对应的提示，无返回值。
pub(super) fn empty(frame: &mut Frame<'_>, p: &Palette, body: Rect, page: &UsagePage) {
    let (message, hint) = if page.loader.failed && page.loader.snapshot.is_none() {
        (t!("agent-usage-failed"), t!("agent-usage-retry"))
    } else if page.loader.snapshot.is_none() {
        (t!("agent-usage-loading"), "")
    } else {
        (t!("agent-usage-empty"), t!("agent-usage-empty-hint"))
    };
    let lines = wrap_text_lines(frame, hint, 12.0, body.w - 2.0);
    let y = body.y + ((body.h - 24.0 - 21.0 * lines.len() as f32) * 0.39).max(0.0);
    let row = Rect::new(body.x, y, body.w, 24.0);
    label(
        frame,
        row,
        message,
        Font::ui(14.0).bold(),
        p.text,
        Align::Center,
        body,
    );
    let mut line = Rect::new(row.x, row.bottom(), row.w, 21.0);
    for text in lines.iter() {
        label(
            frame,
            line,
            text,
            Font::ui(12.0),
            p.text_muted,
            Align::Center,
            body,
        );
        line.y += line.h;
    }
}
