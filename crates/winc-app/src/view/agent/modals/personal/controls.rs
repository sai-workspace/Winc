//! 【Winc Agent】【设置行】按统一行高绘制分组、图标、说明、右侧选项和开关。

use super::*;
use crate::icons::{self, Direction, Icon};
use crate::view::center;

pub(super) struct Row<'a> {
    icon: Option<Icon>,
    name: &'a str,
    hint: &'a str,
    value: String,
    hit: Hit,
    switch: Option<bool>,
    selected: bool,
}

impl<'a> Row<'a> {
    /// 【Winc Agent】【导航行】由图标 icon、标题 name、显示值 value 和子页 section 构造行。
    pub(super) fn link(icon: Icon, name: &'a str, value: impl Into<String>, section: S) -> Self {
        Self::action(Some(icon), name, value, Hit::Profile(Pref::Open(section)))
    }
    /// 【Winc Agent】【操作行】以可选图标 icon、名称 name、显示值 value 和事件 hit 构造行。
    pub(super) fn action(
        icon: Option<Icon>,
        name: &'a str,
        value: impl Into<String>,
        hit: Hit,
    ) -> Self {
        Self {
            icon,
            name,
            hint: "",
            value: value.into(),
            hit,
            switch: None,
            selected: false,
        }
    }
    /// 【Winc Agent】【开关行】以 icon、名称 name、当前值 on 和事件 hit 构造开关行。
    pub(super) fn toggle(icon: Option<Icon>, name: &'a str, on: bool, hit: Hit) -> Self {
        Self {
            switch: Some(on),
            ..Self::action(icon, name, "", hit)
        }
    }
    /// 【Winc Agent】【补充说明】为行添加说明 hint，返回当前行。
    pub(super) fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }
    /// 【Winc Agent】【选中状态】以 selected 标记当前选项，返回当前行。
    pub(super) fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }
    /// 【Winc Agent】【状态值】附加右侧值 value，返回当前行。
    pub(super) fn value(mut self, value: impl Into<String>) -> Self {
        self.value = value.into();
        self
    }
    /// 【Winc Agent】【行高度】无参数，按是否有说明返回逻辑高度。
    fn height(&self) -> f32 {
        if self.hint.is_empty() { 36.0 } else { 49.0 }
    }
}

impl Pane<'_, '_> {
    /// 【Winc Agent】【设置分组】按标题 title 和内容 rows 排布连续行，无返回值。
    pub(super) fn group(&mut self, title: &str, rows: &[Row<'_>]) {
        if rows.is_empty() {
            return;
        }
        self.y += 10.0;
        if !title.is_empty() {
            let title_r = self.row(26.0);
            self.label(
                Rect::new(title_r.x + 9.0, title_r.y, title_r.w - 12.0, title_r.h),
                title,
                self.p.text_muted,
                true,
            );
        }
        let height = rows.iter().map(Row::height).sum();
        let block = Rect::new(self.clip.x, self.y, self.clip.w, height);
        self.frame
            .rect_clipped(block, 9.0, self.p.group_bg, self.clip);
        for (i, row) in rows.iter().enumerate() {
            let r = self.row(row.height());
            if r.bottom() <= self.clip.y || r.y >= self.clip.bottom() {
                continue;
            }
            if i > 0 {
                let gap = if row.icon.is_some() { 36.0 } else { 12.0 };
                self.frame.rect_clipped(
                    Rect::new(r.x + gap, r.y, (r.w - gap - 12.0).max(0.0), 1.0),
                    0.0,
                    ui::soft_divider(self.p),
                    self.clip,
                );
            }
            self.preference_row(r, row);
        }
    }

    /// 【Winc Agent】【设置控件】在 r 内绘制 row 并登记整行点击，无返回值。
    fn preference_row(&mut self, r: Rect, row: &Row<'_>) {
        let cy = center(r).1;
        let hover = self.hit(r, row.hit);
        if hover {
            self.frame
                .rect_clipped(r.inset(2.0, 2.0), 7.0, self.p.hover, self.clip)
        }
        let p = self.p;
        let mut x = r.x + 12.0;
        if let Some(icon) = row.icon {
            icons::stroke(self.frame, icon, (x + 6.0, cy), p.text_muted, self.clip);
            x += 24.0;
        }
        let right = r.right() - 12.0;
        let edge = if let Some(on) = row.switch {
            let track = Rect::new(right - 29.0, cy - 8.0, 29.0, 16.0);
            self.frame.rect_clipped(
                track,
                8.0,
                if on { p.text } else { p.text_dim.alpha(0.55) },
                self.clip,
            );
            let knob = Rect::new(track.x + if on { 15.0 } else { 2.0 }, cy - 6.0, 12.0, 12.0);
            self.frame.rect_clipped(
                knob,
                6.0,
                if on { p.editor_bg } else { p.text_on_accent },
                self.clip,
            );
            track.x - 10.0
        } else {
            let pos = (right - 4.0, cy);
            if row.selected {
                icons::check(self.frame, pos, 9.0, p.accent, self.clip)
            } else {
                icons::chevron(
                    self.frame,
                    pos,
                    7.0,
                    Direction::Right,
                    p.text_dim,
                    self.clip,
                )
            }
            right - 17.0
        };
        let capacity = (edge - x).max(0.0);
        let name_w = self.frame.measure(Font::ui(self.app.fonts.ui), row.name);
        let value_w = self
            .frame
            .measure(Font::ui(self.app.fonts.ui_small), &row.value)
            .ceil()
            + 1.0;
        let width = if row.value.is_empty() {
            0.0
        } else {
            value_w.min((capacity - name_w.min(capacity * 0.58) - 10.0).max(0.0))
        };
        let available = (capacity - width - if width > 0.0 { 9.0 } else { 0.0 }).max(0.0);
        let ink = if row.selected { p.accent } else { p.text };
        if row.hint.is_empty() {
            self.label(Rect::new(x, r.y, available, r.h), row.name, ink, false)
        } else {
            self.label(
                Rect::new(x, r.y + 3.0, available, 22.0),
                row.name,
                ink,
                false,
            );
            self.label(
                Rect::new(x, r.y + 23.0, available, 21.0),
                row.hint,
                p.text_muted,
                true,
            );
        }
        self.label(
            Rect::new(edge - width, r.y, width, r.h),
            &row.value,
            p.text_muted,
            true,
        );
    }
}
