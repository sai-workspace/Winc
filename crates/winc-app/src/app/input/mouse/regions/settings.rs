//! 【鼠标】【设置页】处理设置控件、滚动条和内嵌子页的交互。

use super::*;

impl App {
    /// 返回在设置页滚动条上 (`x`, `y`) 处按下时抓住滑块的位置（相对滑块上沿）；点在轨道上滑块
    /// 以外时为滑块长度的一半，使滑块跳到鼠标处。不在滚动条上或内容放得下时返回 `None`。
    ///
    /// 可点击的范围与唤出滚动条的范围相同：滚动区域右边 [`SCROLLBAR_HIT`] 以内。
    pub(in crate::app::input::mouse) fn settings_scrollbar_at(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(Scrollbar, f32)> {
        let layout = self.settings_layout();
        let (bar, area, scroll, max) = if layout.nav_body.contains(x, y) {
            (
                Scrollbar::SettingsNav,
                layout.nav_body,
                layout.nav_scroll,
                layout.nav_max_scroll,
            )
        } else if self.settings_agent_subpage().is_some() {
            return None;
        } else {
            let (area, max) = self.settings_scroll_area();
            (Scrollbar::Settings, area, self.settings.scroll, max)
        };
        let thumb = settings_thumb(area, scroll, max)?;
        if !area.contains(x, y) || x < area.right() - SCROLLBAR_HIT {
            return None;
        }
        let grab = if (thumb.y..thumb.bottom()).contains(&y) {
            y - thumb.y
        } else {
            thumb.h / 2.0
        };
        Some((bar, grab))
    }

    /// 拖动设置页滚动条的滑块到纵坐标 `y`；`grab` 为按下点相对滑块上沿的距离。
    pub(in crate::app::input::mouse) fn drag_settings_scrollbar(
        &mut self,
        bar: Scrollbar,
        y: f32,
        grab: f32,
    ) {
        let (area, max) = if bar == Scrollbar::SettingsNav {
            let layout = self.settings_layout();
            (layout.nav_body, layout.nav_max_scroll)
        } else {
            self.settings_scroll_area()
        };
        let Some(thumb) = settings_thumb(area, 0.0, max) else {
            return;
        };
        let track = settings_track(area);
        let scroll = scroll_for_thumb(track.y, track.h, thumb.h, y, grab, max);
        if bar == Scrollbar::SettingsNav {
            self.settings.nav_scroll = scroll;
        } else {
            self.settings.scroll = scroll;
            self.settings.scrolled_at = Some(Instant::now());
        }
        self.request_redraw();
    }

    pub(in crate::app::input::mouse) fn set_settings_cursor(&mut self, part: Option<SettingsPart>) {
        let editing = self.settings.editing.as_ref().map(|(s, _)| *s);
        let (x, y) = self.pointer.mouse;
        let icon = match part {
            None if self.settings_agent_subpage().is_some()
                && self.settings_layout().body.contains(x, y) =>
            {
                if self.agent_field_at(x, y).is_some() {
                    CursorIcon::Text
                } else if self
                    .hits
                    .agent
                    .hit_at(x, y)
                    .is_some_and(crate::app::agent::AgentHit::is_pointer)
                {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                }
            }
            Some(SettingsPart::Field(s))
                if s.control() == SettingControl::Font
                    || s.is_font_weight()
                    || editing == Some(s) =>
            {
                CursorIcon::Text
            }
            Some(
                SettingsPart::KeySearch | SettingsPart::PluginSearch | SettingsPart::SearchField,
            ) => CursorIcon::Text,
            Some(
                SettingsPart::Link(_)
                | SettingsPart::AgentBack
                | SettingsPart::RequiredInstall(_)
                | SettingsPart::Switch(_)
                | SettingsPart::Action(_)
                | SettingsPart::PluginBack
                | SettingsPart::PluginMenu(_)
                | SettingsPart::PluginDoc(..)
                | SettingsPart::PluginUpdate(_)
                | SettingsPart::PluginTab(_)
                | SettingsPart::PluginSelect(_)
                | SettingsPart::CommunityMenu(_)
                | SettingsPart::CommunitySelect(_)
                | SettingsPart::CommunityUrl(_)
                | SettingsPart::MarketDetailTab(_)
                | SettingsPart::InstalledDetailTab(_)
                | SettingsPart::PluginSearchHit(_)
                | SettingsPart::Browse(_),
            ) => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        };
        self.set_cursor_icon(icon);
    }

    /// 处理设置浮层打开时的点击。
    ///
    /// 点在卡片外面（遮罩上）时关闭设置，不会同时点到下方的内容。正在编辑时，点到输入框
    /// 以外的地方先离开输入框（见 [`App::settings_leave_field`]），再处理这次点击。
    pub(in crate::app::input::mouse) fn click_settings(&mut self, x: f32, y: f32) {
        let layout = self.settings_layout();
        let part = self.settings_part_at(x, y);

        if !layout.card.contains(x, y) {
            self.close_settings();
            return;
        }
        // 顶部一条的空白处：独立窗口调用系统窗口拖动，浮层卡片拖动卡片，正在编辑的输入框保持不变。
        if part.is_none() && layout.title_strip().contains(x, y) {
            if self.is_settings_window() {
                if let Some(window) = &self.window.handle {
                    let _ = window.drag_window();
                }
            } else {
                let grab = (x - layout.card.x, y - layout.card.y);
                self.pointer.drag = Drag::SettingsCard { grab };
            }
            return;
        }

        if !self.keeps_key_edit(part) {
            self.cancel_key_edit();
        }
        let editing = self.settings.editing.as_ref().map(|(s, _)| *s);
        if editing.is_some() && part != editing.map(SettingsPart::Field) {
            self.settings_leave_field();
        }

        // 鼠标点击之后不再显示键盘选中的底色。
        self.settings.keyboard = false;
        if self.focus == Focus::PluginSearch && part != Some(SettingsPart::PluginSearch) {
            self.set_focus(Focus::Settings);
        }

        // 右边缘的滚动条：没有点到控件时按下即抓住滑块。
        if part.is_none()
            && let Some((bar, grab)) = self.settings_scrollbar_at(x, y)
        {
            self.grab_scrollbar(bar, grab);
            return;
        }

        match part {
            Some(SettingsPart::Close) => self.close_settings(),
            Some(SettingsPart::AgentBack) => {
                // 【Winc Agent】【设置导航】箭头和供应商名称返回父页，第二个入口 AI 返回设置列表
                let ai = self.hits.agent.settings_back_rects.get(1);
                if !ai.is_some_and(|r| r.contains(x, y))
                    && let Some(crate::app::agent::AgentModal::Connect(st)) = &mut self.agent.modal
                    && st.leave_model_settings()
                {
                    self.request_redraw();
                    return;
                }
                let _ = self.exit_settings_agent_subpage();
            }
            Some(SettingsPart::Page(page)) => self.settings_show_page(page),
            Some(SettingsPart::Reset(setting)) => self.settings_reset(setting),
            Some(SettingsPart::Field(setting)) => {
                self.settings.selected = setting;
                if editing == Some(setting) {
                    // 已经在编辑这一项时：点击定位光标，拖动选择文字。
                    self.set_focus(Focus::Setting);
                    self.click_field(x, y);
                } else if setting.control() == SettingControl::Command {
                    self.settings_open_menu(setting);
                } else {
                    self.settings_start_editing(setting);
                }
            }
            Some(SettingsPart::FontMenu(setting)) => self.settings_open_menu(setting),
            Some(SettingsPart::Browse(setting)) => {
                self.settings.selected = setting;
                self.browse_plugin_setting(setting);
            }
            Some(SettingsPart::Decrease(setting)) => {
                self.settings.selected = setting;
                self.settings_adjust(setting, false);
            }
            Some(SettingsPart::Increase(setting)) => {
                self.settings.selected = setting;
                self.settings_adjust(setting, true);
            }
            Some(SettingsPart::Theme(choice)) => {
                self.settings.selected = winc_layout::Setting::Theme;
                self.set_theme_choice(choice);
            }
            Some(SettingsPart::NamedTheme(dark, index)) => {
                self.settings.selected = if dark {
                    winc_layout::Setting::DarkTheme
                } else {
                    winc_layout::Setting::LightTheme
                };
                self.set_named_theme(dark, index);
            }
            Some(SettingsPart::Switch(setting)) => {
                self.settings.selected = setting;
                self.settings_toggle(setting);
            }
            Some(SettingsPart::Check(setting, index)) => {
                self.settings.selected = setting;
                self.toggle_plugin_check(setting, index);
            }
            Some(SettingsPart::Action(setting)) => {
                if setting.page() == winc_layout::SettingsPage::Plugins {
                    self.settings.selected = setting;
                }
                self.settings_open_menu(setting);
            }
            Some(part @ SettingsPart::PluginMenu(_)) => {
                self.pointer.settings_plugin_pressed = Some(part);
            }
            Some(SettingsPart::PluginTab(tab)) => {
                if self.settings.listed.plugin_tab != tab {
                    self.show_plugin_tab(tab);
                }
            }
            Some(SettingsPart::MarketDetailTab(tab)) => {
                let prev = self.settings.listed.market_detail_tab;
                if prev != tab {
                    self.settings.listed.market_detail_tab = tab;
                    self.switch_plugin_detail_tab(SettingsPart::MarketDetailTab(prev));
                    let sel = self.settings.listed.selected_community;
                    self.ensure_community_inline_readme(sel);
                }
            }
            Some(SettingsPart::InstalledDetailTab(tab)) => {
                let prev = self.settings.listed.installed_detail_tab;
                if prev != tab {
                    self.settings_leave_field();
                    self.settings.listed.installed_detail_tab = tab;
                    self.switch_plugin_detail_tab(SettingsPart::InstalledDetailTab(prev));
                    let sel = self.settings.listed.selected_installed;
                    self.prepare_installed_plugin_detail(sel);
                }
            }
            Some(SettingsPart::PluginSelect(index)) => {
                if self.settings.listed.selected_installed != index {
                    self.settings_leave_field();
                    self.settings.listed.selected_installed = index;
                    self.reset_plugin_detail();
                }
                self.settings.selected = winc_layout::Setting::Plugin(index);
                self.prepare_installed_plugin_detail(index);
            }
            Some(SettingsPart::CommunitySelect(index)) => {
                if self.settings.listed.selected_community != index {
                    self.settings.listed.selected_community = index;
                    self.settings.listed.market_detail_tab = winc_layout::MarketDetailTab::Readme;
                    self.reset_plugin_detail();
                }
                self.settings.selected = winc_layout::Setting::CommunityPlugin(index);
                self.ensure_community_inline_readme(index);
            }
            Some(SettingsPart::CommunityUrl(index)) => self.open_community_plugin_url(index),
            Some(SettingsPart::PluginBack) => {
                self.close_plugin_settings();
            }
            Some(SettingsPart::PluginDoc(index, kind)) => self.open_plugin_doc_at(index, kind),
            Some(SettingsPart::PluginUpdate(index)) => self.update_plugin_at(index),
            Some(SettingsPart::PluginSearchHit(setting)) => {
                self.open_plugin_search_hit(setting);
            }
            Some(SettingsPart::CommunityMenu(index)) => self.open_community_plugin_menu(index),
            Some(SettingsPart::Record) => self.toggle_recording(),
            Some(SettingsPart::Keymap) => self.open_keymap_menu(),
            Some(
                part @ (SettingsPart::KeyRow(_)
                | SettingsPart::KeyEdit(_)
                | SettingsPart::KeyReset(_)
                | SettingsPart::KeyVim(..)
                | SettingsPart::KeyRemove(_)
                | SettingsPart::KeySave
                | SettingsPart::KeyCancel),
            ) => self.click_keys_part(part),
            Some(SettingsPart::KeySearch) => {
                self.set_recording(false);
                self.set_focus(Focus::KeySearch);
                self.click_field(x, y);
            }
            Some(SettingsPart::PluginSearch) => {
                self.settings.selected = winc_layout::Setting::PluginSearch;
                self.set_focus(Focus::PluginSearch);
                self.click_field(x, y);
            }
            Some(SettingsPart::SearchField) => {
                self.settings_leave_field();
                let _ = self.exit_settings_agent_subpage();
                self.set_recording(false);
                self.set_focus(Focus::SettingsSearch);
                self.click_field(x, y);
            }
            Some(SettingsPart::Copy(setting)) => self.settings_copy_value(setting),
            Some(SettingsPart::Link(setting)) => self.settings_open_link(setting),
            Some(SettingsPart::RequiredInstall(setting)) => self.run_required_install(setting),
            Some(SettingsPart::Install(winc_layout::Setting::LspCommand(id, slot))) => {
                self.settings_install_lsp(id, slot);
            }
            Some(SettingsPart::Install(id)) => {
                self.settings_choose_tool(id, MenuCommand::ToolInstall);
            }
            None => {
                if self.settings_agent_subpage().is_some() && layout.body.contains(x, y) {
                    self.click_settings_agent_subpage(x, y);
                    return;
                }
                // 点在卡片内的空白处：落在某一行上时选中该行，焦点回到浮层。
                if let Some(row) = layout.rows.iter().find(|r| r.row.contains(x, y)) {
                    self.settings.selected = row.setting;
                }
                if self.focus == Focus::Setting {
                    self.set_focus(Focus::Settings);
                }
            }
        }

        self.request_redraw();
    }

    /// 指针仍在同一个插件行按钮上时执行该按钮。
    pub(in crate::app::input::mouse) fn release_settings_plugin_button(&mut self) -> bool {
        let Some(part) = self.pointer.settings_plugin_pressed.take() else {
            return false;
        };
        let (x, y) = self.pointer.mouse;
        if self.settings.open
            && !self.overlays.has_dialog()
            && !self.modal_open()
            && self.settings_part_at(x, y) == Some(part)
            && let SettingsPart::PluginMenu(index) = part
        {
            self.settings.selected = winc_layout::Setting::PluginActions(index);
            self.open_plugin_menu(index);
        }
        self.request_redraw();
        true
    }
}
