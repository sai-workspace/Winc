//! 【Winc Agent】【工作区页面】统一正文宽度、滚动裁剪、表单与操作命中区。

mod bots;
mod controls;
mod editor;
mod execution;
mod inbox;
mod profile;
mod reports;
mod schedules;
mod settings;

use crate::app::agent::personal_panel::{
    Frequency, HubAction as A, HubField as Field, HubLink, PersonalHit as Hit,
    PersonalHubModalState as State, PersonalHubTab as Tab, PlanAction as Plan, Preference as Pref,
    ReviewAction as Review, RunAction as Run, Section as S, SettingKey, Switch, bot_mode_label_zh,
    bot_role_label_zh,
};
use crate::app::agent::{AgentFocus, AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, truncate_end, ui_text, ui_text_small,
};
use cpui_render::{Color, Font, Frame, Rect};
use winc_theme::Palette;

/// 【Winc Agent】【功能页面】将 app 当前页绘制到 frame 的 card，兼容设置内嵌和独立弹窗，无返回值。
pub(in crate::view::agent) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let embedded = app.is_agent_modal_embedded_in_settings();
    let Some(AgentModal::PersonalHub(mut st)) = app.agent.modal.take() else {
        return;
    };
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let page = st.page && !embedded;
    let (title, hint) = match st.active_tab {
        Tab::Bots => ("Bot 管理", "管理常驻助手、工作区权限和启动方式"),
        Tab::Inbox => ("待处理", "查看审批内容、回答问题和处理建议"),
        Tab::Schedule => ("自动化", "管理计划、本地执行和回执 · 时间均为 UTC"),
        Tab::Settings => ("设置", "调整输入、编辑器和工作区行为"),
    };
    let detail = st.active_tab == Tab::Bots && st.profile_index().is_some();
    let width = (card.w - if card.w < 520.0 { 22.0 } else { 52.0 }).clamp(1.0, 820.0);
    let margin = if page && !detail {
        44.0
    } else if page {
        34.0
    } else {
        10.0
    };
    let body = Rect::new(
        (card.x + (card.w - width) / 2.0).round(),
        card.y + margin,
        width,
        (card.h - margin - 8.0).max(1.0),
    );
    let mut pane = Pane {
        app,
        frame,
        p,
        clip: body,
        y: body.y,
    };
    if detail {
        profile::header(&mut pane, &st);
    } else {
        let head = pane.row(32.0);
        let strong = Font::ui(pane.app.fonts.ui + 3.0);
        pane.frame
            .text(strong, (head.x, head.y + 22.0), title, p.text, head);
        let close = if embedded {
            "返回"
        } else if page {
            "返回对话"
        } else {
            "关闭"
        };
        pane.button(
            Rect::new(head.right() - 74.0, head.y + 3.0, 74.0, 26.0),
            close,
            Hit::Close,
            false,
        );
        if matches!(st.active_tab, Tab::Bots | Tab::Inbox | Tab::Schedule) && head.w >= 242.0 {
            pane.button(
                Rect::new(head.right() - 134.0, head.y + 3.0, 52.0, 26.0),
                "刷新",
                Hit::Refresh,
                false,
            );
        }
        pane.caption(hint);
        pane.y += 10.0;
        if matches!(st.active_tab, Tab::Bots | Tab::Inbox | Tab::Schedule) {
            let tabs = [
                (Tab::Bots, "Bot", st.bots.len()),
                (Tab::Inbox, "待处理", st.inbox.len()),
                (Tab::Schedule, "自动化", st.up_next.len()),
            ];
            let bar = pane.row(34.0);
            for (i, (tab, name, count)) in tabs.into_iter().enumerate() {
                let w = (bar.w / 3.0).min(126.0);
                let r = Rect::new(bar.x + i as f32 * w, bar.y, w, 32.0);
                let label = if w > 74.0 {
                    format!("{name}  {count}")
                } else {
                    name.into()
                };
                pane.tab(r, &label, Hit::SelectTab(tab.slot()), tab == st.active_tab);
            }
            pane.divider();
            pane.y += 10.0;
        }
    }
    // 【Winc Agent】【状态提示】短消息在底部换行，长错误进入滚动区，防止窄窗口截断原目录或审批结果
    let note = st.status_note.as_ref().map(|(text, error)| {
        let lines = crate::view::agent::markdown::wrap_text_lines(
            pane.frame,
            text,
            pane.app.fonts.ui_small,
            (body.w - 4.0).max(1.0),
        );
        (lines, if *error { p.error } else { p.git_added })
    });
    let footer = note.as_ref().map_or(0.0, |(lines, _)| {
        let h = 11.0 + 21.0 * lines.len() as f32;
        if h <= ((body.bottom() - pane.y) / 3.0).min(74.0) {
            h
        } else {
            0.0
        }
    });
    let viewport = Rect::new(
        body.x,
        pane.y,
        body.w,
        (body.bottom() - pane.y - footer).max(1.0),
    );
    let y = viewport.y - st.scroll;
    let content = pane.frame.within(viewport, |frame| {
        let mut list = Pane {
            app: pane.app,
            frame,
            p,
            clip: Rect::new(
                viewport.x,
                viewport.y,
                (viewport.w - 8.0).max(1.0),
                viewport.h,
            ),
            y,
        };
        if footer == 0.0
            && let Some((text, error)) = &st.status_note
        {
            list.wrapped(text, if *error { p.error } else { p.git_added });
            list.y += 6.0;
        }
        match st.active_tab {
            Tab::Bots if detail => profile::draw(&mut list, &mut st),
            Tab::Bots => bots::draw(&mut list, &mut st),
            Tab::Schedule => schedules::draw(&mut list, &mut st),
            Tab::Inbox => inbox::draw(&mut list, &mut st),
            Tab::Settings => settings::draw(&mut list),
        }
        list.y - y + 8.0
    });
    let clamped = st.scroll.clamp(0.0, (content - viewport.h).max(0.0));
    if clamped != st.scroll {
        st.scroll = clamped;
        pane.app.request_redraw();
    }
    super::draw_modal_scrollbar(
        pane.app,
        pane.frame,
        Rect::new(viewport.right() - 6.0, viewport.y, 6.0, viewport.h),
        st.scroll,
        content,
        viewport.h,
        36.0,
        body,
    );
    if let Some((lines, ink)) = note
        && footer > 0.0
    {
        pane.y = viewport.bottom() + 5.0;
        for line in lines.iter() {
            let r = pane.row(21.0);
            ui_text_small(pane.frame, pane.app, r.x, r, line, ink, body);
        }
    }
    pane.app.agent.modal = Some(AgentModal::PersonalHub(st));
}

struct Pane<'a, 'b> {
    app: &'a mut App,
    frame: &'a mut Frame<'b>,
    p: &'a Palette,
    clip: Rect,
    y: f32,
}

impl Pane<'_, '_> {
    /// 【Winc Agent】【排版】按高度 h 预留一行，返回其位置。
    fn row(&mut self, h: f32) -> Rect {
        let r = Rect::new(self.clip.x, self.y, self.clip.w, h);
        self.y += h;
        r
    }

    /// 【Winc Agent】【分隔】绘制一条水平细线，无参数和返回值。
    fn divider(&mut self) {
        let r = self.row(1.0);
        self.frame.rect_clipped(r, 0.0, self.p.separator, self.clip);
    }

    /// 【Winc Agent】【文案】将 text 按 ink 与 small 字号裁剪在 r 内，无返回值。
    fn label(&mut self, r: Rect, text: &str, ink: Color, small: bool) {
        if r.bottom() <= self.clip.y || r.y >= self.clip.bottom() || r.w <= 0.0 {
            return;
        }
        let size = if small {
            self.app.fonts.ui_small
        } else {
            self.app.fonts.ui
        };
        let text = truncate_end(self.frame, text, size, r.w);
        if small {
            ui_text_small(self.frame, self.app, r.x, r, &text, ink, self.clip);
        } else {
            ui_text(self.frame, self.app, r.x, r, &text, ink, self.clip);
        }
    }

    /// 【Winc Agent】【说明】绘制 text 为次要信息，无返回值。
    fn caption(&mut self, text: &str) {
        let r = self.row(22.0);
        self.label(r, text, self.p.text_muted, true);
    }

    /// 【Winc Agent】【多行详情】按实际字宽换行绘制 text，使用 ink 着色，保留原有分行和可滚动高度。
    fn wrapped(&mut self, text: &str, ink: Color) {
        let lines = crate::view::agent::markdown::wrap_text_lines(
            self.frame,
            text,
            self.app.fonts.ui_small,
            (self.clip.w - 4.0).max(1.0),
        );
        for line in lines.iter() {
            let r = self.row(21.0);
            if r.bottom() > self.clip.y && r.y < self.clip.bottom() {
                ui_text_small(self.frame, self.app, r.x, r, line, ink, self.clip);
            }
        }
    }

    /// 【Winc Agent】【标题】绘制 text 为区块标题，无返回值。
    fn title(&mut self, text: &str) {
        let r = self.row(30.0);
        self.label(r, text, self.p.text, false);
    }

    /// 【Winc Agent】【点击】按 r 和 hit 注册可见区域，返回悬停状态。
    fn hit(&mut self, r: Rect, hit: Hit) -> bool {
        let r = r.intersect(self.clip);
        let action = AgentHit::Personal(hit);
        if r.w > 1.0 && r.h > 1.0 {
            self.app.hits.agent.push(r, action);
        }
        self.app.pointer.hover == Hover::Agent(action)
    }

    /// 【Winc Agent】【按钮】在 r 绘制 text 和 hit，primary 标记主操作，无返回值。
    fn button(&mut self, r: Rect, text: &str, hit: Hit, primary: bool) {
        let hovered = self.hit(r, hit);
        if r.bottom() <= self.clip.y || r.y >= self.clip.bottom() {
            return;
        }
        let text = truncate_end(self.frame, text, self.app.fonts.ui, (r.w - 10.0).max(0.0));
        draw_action_button(
            self.app,
            self.frame,
            r,
            &text,
            if primary {
                ButtonRole::Primary
            } else {
                ButtonRole::Normal
            },
            true,
            hovered,
        );
    }

    /// 【Winc Agent】【操作组】按 actions 的名称、事件和主次顺序排列按钮，宽度不足自动换行，无返回值。
    fn actions(&mut self, actions: &[(&str, Hit, bool)]) {
        let mut x = self.clip.x;
        self.y += 5.0;
        for &(name, hit, primary) in actions {
            let width = ui::action_button_w(self.app, self.frame, name, 54.0).min(self.clip.w);
            if x + width > self.clip.right() && x > self.clip.x {
                self.y += 33.0;
                x = self.clip.x;
            }
            self.button(Rect::new(x, self.y, width, 26.0), name, hit, primary);
            x += width + 7.0;
        }
        self.y += 34.0;
    }

    /// 【Winc Agent】【页签】按 rect、text 和 hit 绘制页签，active 表示选中，无返回值。
    fn tab(&mut self, rect: Rect, text: &str, hit: Hit, active: bool) {
        if self.hit(rect, hit) {
            self.frame.rect_clipped(rect, 6.0, self.p.hover, self.clip);
        }
        let w = self.frame.measure(Font::ui(self.app.fonts.ui), text);
        let x = rect.x + ((rect.w - w) / 2.0).max(2.0);
        self.label(
            Rect::new(x, rect.y, rect.right() - x, rect.h),
            text,
            if active {
                self.p.text
            } else {
                self.p.text_muted
            },
            false,
        );
        if active {
            self.frame.rect_clipped(
                Rect::new(rect.x + 6.0, rect.bottom() - 1.0, rect.w - 12.0, 2.0),
                1.0,
                self.p.accent,
                self.clip,
            );
        }
    }

    /// 【Winc Agent】【输入】在 r 中绘制 field 和 hint，按 focused 绘制光标并登记 hit，无返回值。
    fn input(&mut self, r: Rect, field: &mut TextField, hint: &str, hit: Hit, focused: bool) {
        let focused = focused && self.app.focus == Focus::Agent(AgentFocus::Modal);
        ui::draw_bordered_card(
            self.frame,
            r,
            7.0,
            if focused {
                self.p.accent
            } else {
                ui::hairline(self.p)
            },
            self.p.editor_bg,
            self.clip,
        );
        let caret = draw_bar_field(
            self.app,
            self.frame,
            r.inset(9.0, 3.0),
            field,
            hint,
            focused,
        );
        if focused {
            self.app.ime.cursor = caret;
        }
        self.hit(r, hit);
    }

    /// 【Winc Agent】【开关】在 r 显示名称 name、说明 hint 和状态 on，点击触发 hit，无返回值。
    fn toggle(&mut self, r: Rect, name: &str, hint: &str, on: bool, hit: Hit) {
        if self.hit(r, hit) {
            self.frame.rect_clipped(r, 6.0, self.p.hover, self.clip);
        }
        self.label(
            Rect::new(r.x + 5.0, r.y + 5.0, r.w - 65.0, 23.0),
            name,
            self.p.text,
            false,
        );
        self.label(
            Rect::new(r.x + 5.0, r.y + 28.0, r.w - 65.0, 20.0),
            hint,
            self.p.text_muted,
            true,
        );
        let track = Rect::new(r.right() - 42.0, r.y + (r.h - 19.0) / 2.0, 34.0, 19.0);
        self.frame.rect_clipped(
            track,
            9.5,
            if on { self.p.accent } else { self.p.text_dim },
            self.clip,
        );
        let knob = Rect::new(
            track.x + if on { 17.0 } else { 2.0 },
            track.y + 2.0,
            15.0,
            15.0,
        );
        self.frame
            .rect_clipped(knob, 7.5, self.p.text_on_accent, self.clip);
        self.divider();
    }

    /// 【Winc Agent】【分组间距】结束当前列表项，无参数和返回值。
    fn end(&mut self) {
        self.y += 10.0;
        self.divider();
        self.y += 10.0;
    }
}
