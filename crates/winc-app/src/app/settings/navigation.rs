//! 【设置】【导航】处理搜索、键盘选择与页面滚动。

use super::*;

impl App {
    /// 是否在显示搜索结果：分类栏顶部的搜索框不为空白。
    pub(crate) fn settings_searching(&self) -> bool {
        !self.settings.search.text().trim().is_empty()
    }

    /// 各可选模块是否开启，决定设置中列出哪些页。
    pub(crate) fn settings_modules(&self) -> winc_layout::Modules {
        winc_layout::Modules {
            git: self.git_enabled(),
            terminal: self.terminal_enabled(),
            remote: self.remote_enabled(),
            plugins: self.plugins_enabled(),
            lsp: self
                .contributions()
                .is_some_and(|active| active.has_servers()),
            debug: !self.settings.listed.debug_adapters.is_empty(),
        }
    }

    /// 返回键盘上下移动经过的设置项：搜索时为搜索结果，否则为各页的全部设置项。
    pub(super) fn settings_items(&self) -> Vec<Setting> {
        let (listed, modules) = (&self.settings.listed, self.settings_modules());
        if self.settings_searching() {
            Setting::found(self.settings.search.text(), listed, modules)
        } else if let Some(plugin) = listed.plugin_page {
            self.plugin_page_items(plugin)
        } else {
            Setting::all(listed, modules)
                .into_iter()
                .flat_map(|setting| {
                    let actions = match setting {
                        Setting::Plugin(index) => Some(Setting::PluginActions(index)),
                        _ => None,
                    };
                    (setting == Setting::InstallPlugin)
                        .then_some(Setting::PluginSearch)
                        .into_iter()
                        .chain(std::iter::once(setting))
                        .chain(actions)
                })
                .filter(|setting| {
                    !matches!(setting, Setting::PluginsEmpty | Setting::CommunityStatus)
                })
                .collect()
        }
    }

    pub(in crate::app) fn plugin_search_changed(&mut self) {
        self.settings.listed.plugin_filter =
            self.settings.plugin_query.text().trim().to_lowercase();
        self.plugin_list_filtered(Setting::PluginSearch);
    }

    /// 插件列表只显示分类为 `category` 的插件，`None` 时显示全部分类。
    pub(in crate::app) fn set_plugin_category(&mut self, category: Option<winc_config::plugin::Category>) {
        self.settings.listed.plugin_category = category;
        self.plugin_list_filtered(Setting::PluginCategory);
    }

    /// 搜索词或分类变化后重新筛选插件列表，回到顶部并选中 `selected`。
    fn plugin_list_filtered(&mut self, selected: Setting) {
        let listed = &mut self.settings.listed;
        listed.sort_installed();
        listed.refresh_plugin_filter();
        if listed.plugin_tab == winc_layout::PluginTab::Marketplace {
            self.ensure_market_detail();
        }
        self.settings.selected = selected;
        self.settings.scroll = 0.0;
        self.settings.hover = None;
        self.settings.cache = None;
        self.settings.scroll_base = None;
        self.request_redraw();
    }

    /// 把焦点移到分类栏顶部的搜索框，全选其中的文字。
    pub(in crate::app) fn focus_settings_search(&mut self) {
        self.settings_leave_field();
        self.set_recording(false);
        self.settings.search.select_all();
        self.set_focus(Focus::SettingsSearch);
        self.reset_blink();
        self.request_redraw();
    }

    /// 搜索框的内容变化后：结果从顶部显示，选中第一条结果；清空后回到搜索之前选中的项。
    pub(in crate::app) fn settings_search_changed(&mut self) {
        if self.settings_searching() {
            let _ = self.exit_settings_agent_subpage();
        }
        if self.settings_searching()
            && self.settings.selected.page() == SettingsPage::Plugins
            && self.settings.plugin_page.is_none()
        {
            self.settings
                .plugin_list_scroll
                .get_or_insert(self.settings.scroll);
        }
        self.settings.scroll = 0.0;
        self.settings.keyboard = false;
        if self.settings_searching() {
            if let Some(&first) = self.settings_items().first() {
                let before = (self.settings.before_search).map_or(self.settings.selected, |b| b.0);
                self.settings.selected = first;
                self.settings.before_search = Some((before, first));
            }
            self.look_up_found_secrets();
        } else if let Some((before, first)) = self.settings.before_search.take()
            && self.settings.selected == first
        {
            self.settings.selected = before;
            self.settle_settings_selection();
        }
        if !self.settings_searching() {
            if let Some(index) = self.settings.listed.plugin_page {
                if self.settings.selected.page() != SettingsPage::Plugins {
                    self.settings.selected = Setting::PluginHeader(index);
                }
            } else {
                let saved = self.settings.plugin_list_scroll.take();
                if self.settings.selected.page() == SettingsPage::Plugins {
                    self.settings.scroll = saved.unwrap_or(0.0);
                }
            }
        }
        self.request_redraw();
    }

    /// 搜索结果中有系统凭据存储中的密钥时，查找它们是否已保存：结果不属于当前页时，打开页面时
    /// 的查找没有覆盖到。
    fn look_up_found_secrets(&mut self) {
        let items = self.settings_items();
        for secret in crate::credentials::AppSecret::ALL {
            if items.contains(&secret.setting()) {
                self.look_up_app_secret(secret);
            }
        }
    }

    /// 从搜索框进入结果列表：键盘焦点回到浮层，选中第一条结果；没有结果时不处理。搜索框为空时
    /// 回到当前页。
    pub(in crate::app) fn settings_enter_results(&mut self) {
        if !self.settings_searching() {
            if self.settings.plugin_page.is_some() {
                self.set_focus(Focus::Settings);
                self.request_redraw();
            } else {
                self.settings_show_page(self.settings.selected.page());
            }
            self.settings.keyboard = true;
            return;
        }
        let Some(&first) = self.settings_items().first() else {
            return;
        };
        self.settings.before_search = None;
        self.settings.selected = first;
        self.settings.keyboard = true;
        self.set_focus(Focus::Settings);
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    /// 切换到 `page`，并选中该页的第一项。
    ///
    /// 正在编辑时先离开输入框（见 [`App::settings_leave_field`]）。进入快捷键页时，光标直接
    /// 位于搜索框中。
    pub(in crate::app) fn settings_show_page(&mut self, page: SettingsPage) {
        // 未列出的页（模块关闭后正在淡出的那一项）不切换过去。
        if !SettingsPage::listed(self.settings_modules()).any(|listed| listed == page) {
            return;
        }
        self.settings_leave_field();
        let _ = self.exit_settings_agent_subpage();
        self.close_plugin_settings();
        self.settings.plugin_list_scroll = None;
        self.settings.before_search = None;
        self.settings.key_spot = None;
        // 换页即离开搜索结果；选中的结果在该页时仍选中它。
        if self.settings_searching() {
            self.settings.search.set_text("");
            self.settings.scroll = 0.0;
        }
        if self.settings.selected.page() != page {
            self.settings.selected = page.first(&self.settings.listed);
            self.settings.scroll = 0.0;
            self.settings.error = self.broken_font(page);
        }
        self.set_recording(false);
        let focus = if page == SettingsPage::Keys {
            Focus::KeySearch
        } else {
            Focus::Settings
        };
        self.set_focus(focus);
        self.settings_nav_into_view();
        self.reset_blink();
        self.request_redraw();
        if page == SettingsPage::Plugins {
            self.settings.listed.sort_installed();
            self.settings.listed.refresh_plugin_filter();
            self.community_page_opened();
            self.plugin_updates_page_opened();
            self.look_up_app_secret(crate::credentials::AppSecret::GithubToken);
        }
        if page == SettingsPage::LanguageServices {
            self.look_up_listed_plugin_secrets();
        }
        if page == SettingsPage::Ai {
            self.look_up_app_secret(crate::credentials::AppSecret::AiApiKey);
        }
    }

    /// 返回快捷键页当前帧的几何布局，内容按搜索框中的文字筛选。
    pub(crate) fn keys_layout(&self) -> KeysLayout {
        let open = self.settings.key_edit.as_ref().map(|edit| edit.row);
        let (closing, t) = match self.settings.key_slide {
            Some((closing, clock)) => (closing, clock.progress()),
            None => (None, 1.0),
        };
        self.keys_layout_with(KeyRows { open, closing, t })
    }

    /// 返回快捷键页各行高度按 `rows` 计算时的几何布局。
    pub(crate) fn keys_layout_with(&self, rows: KeyRows) -> KeysLayout {
        let query = self.settings.keys_query.text();
        let recorded = self.settings.keys_recorded;
        let keep =
            |row: &winc_keymap::Row| winc_keymap::row_matches(row, query, Os::CURRENT, recorded);
        let settings = self.settings_layout();
        let scroll = self.settings.scroll;
        let source = (winc_keymap::current_rows(), self.plugin_key_rows().page);
        let layout = KeysLayout::compute(&settings, source.clone(), keep, rows, scroll);
        // 收起一行后列表变短，滚动量超出范围时内容贴住底部。
        let max = layout.max_scroll();
        if scroll <= max {
            return layout;
        }
        KeysLayout::compute(&settings, source, keep, rows, max)
    }

    /// 录制按键时处理一次按键 `stroke`：写入搜索框。
    ///
    /// 最多记录两个按键（两步组合键），第三个按键重新开始记录。
    pub(in crate::app) fn record_stroke(&mut self, stroke: Stroke) {
        let label = stroke.label(Os::CURRENT);
        let field = &mut self.settings.keys_query;
        let text = if self.settings.keys_recorded && field.text().split(' ').count() == 1 {
            format!("{} {label}", field.text())
        } else {
            label
        };
        field.set_text(&text);
        field.set_caret(text.len(), false);
        self.settings.keys_recorded = true;
        self.settings.scroll = 0.0;
        self.request_redraw();
    }

    /// 开始（`on` 为 `true`）或停止录制按键。
    ///
    /// macOS 上菜单栏中带快捷键的菜单项（「设置…」的 ⌘,、「退出」的 ⌘Q 等）先于窗口收到按键；
    /// 录制期间暂停这些快捷键，按键仍然送到窗口、写进搜索框。
    pub(in crate::app) fn set_recording(&mut self, on: bool) {
        if self.settings.recording == on {
            return;
        }
        self.settings.recording = on;
        // 没有窗口（测试中）时没有菜单栏，也不在主线程上。
        #[cfg(target_os = "macos")]
        if self.window.handle.is_some() {
            crate::macos::suspend_menu_shortcuts(on);
        }
    }

    /// 开始或停止录制按键；开始时清空搜索框。
    pub(in crate::app) fn toggle_recording(&mut self) {
        self.set_recording(!self.settings.recording);
        if self.settings.recording {
            self.settings.keys_query.set_text("");
            self.settings.keys_recorded = false;
            self.settings.scroll = 0.0;
        }
        self.set_focus(Focus::KeySearch);
        self.reset_blink();
        self.request_redraw();
    }

    /// 上下移动选中项，`down` 为 `true` 时向下；到达首尾后停止。
    ///
    /// 正在编辑时先离开输入框（见 [`App::settings_leave_field`]）。
    pub(in crate::app) fn settings_move(&mut self, down: bool) {
        self.settings_leave_field();
        if self.settings_move_check(down) {
            return;
        }

        let all = self.settings_items();
        if all.is_empty() {
            return;
        }
        let next = match all
            .iter()
            .position(|&setting| setting == self.settings.selected)
        {
            Some(position) if down => (position + 1).min(all.len() - 1),
            Some(position) => position.saturating_sub(1),
            None if self.settings.selected.page() == SettingsPage::Plugins => all
                .iter()
                .position(|setting| setting.page() == SettingsPage::Plugins)
                .unwrap_or(0),
            None => usize::from(down && all.len() > 1),
        };

        self.settings.keyboard = true;
        // 搜索结果在同一列中，跨页移动不回到顶部。
        if all[next].page() != self.settings.selected.page() && !self.settings_searching() {
            self.settings.scroll = 0.0;
            self.settings.error = self.broken_font(all[next].page());
        }
        self.settings.selected = all[next];
        self.settings_enter_checks(down);
        self.set_recording(false);
        self.set_focus(match all[next] {
            Setting::KeySearch => Focus::KeySearch,
            Setting::PluginSearch => Focus::PluginSearch,
            _ => Focus::Settings,
        });
        if !self.settings_searching() && all[next].page() == SettingsPage::Plugins {
            self.community_page_opened();
        }
        self.settings_nav_into_view();
        self.settings_scroll_into_view();
        self.request_redraw();
    }

    /// 打开设置，切到 `setting` 所在的页，选中并滚动到这一项；选中的一行铺上底色，便于找到。
    pub(in crate::app) fn show_setting(&mut self, setting: Setting) {
        self.open_settings_target(crate::winc::SettingsTarget::Setting(setting));
    }

    /// 滚动设置页，使选中的设置项进入可见范围。
    pub(in crate::app) fn settings_scroll_into_view(&mut self) {
        let layout = self.settings_layout();
        let selected = self.settings.selected;
        if selected == Setting::PluginBreadcrumb {
            self.settings.scroll = 0.0;
            return;
        }
        // 标题行中的搜索框和「添加插件」不随正文滚动。
        if matches!(selected, Setting::PluginSearch | Setting::InstallPlugin) {
            return;
        }
        let row_setting = match selected {
            Setting::PluginActions(index) if self.settings.listed.plugin_page.is_some() => {
                Setting::PluginHeader(index)
            }
            Setting::PluginActions(index) => Setting::Plugin(index),
            Setting::PluginReset(plugin, index, kind) => {
                Setting::PluginValue(plugin, index, kind, SettingsPage::Plugins)
            }
            _ => selected,
        };
        let Some(row) = layout.row(row_setting) else {
            return;
        };
        let rect = if row.setting.control() == SettingControl::ThemeList {
            let dark = row.setting == Setting::DarkTheme;
            theme_tile(row.control, self.theme_slot(dark))
        } else {
            row.row
        };

        // 行的位置已减去滚动量，先换算回内容坐标再比较；上方多露出 `SETTINGS_GROUP_GAP`，
        // 使分组的上沿可见。
        let top = rect.y - layout.body.y + self.settings.scroll - SETTINGS_GROUP_GAP;
        let bottom = rect.bottom() - layout.body.y + self.settings.scroll;

        let scroll = scroll_to_show(self.settings.scroll, top, bottom, layout.body.h);
        self.settings.scroll = scroll.clamp(0.0, layout.max_scroll());
    }

    /// 把当前页在分类列表中的一项滚到可见范围内：从其他地方切换过来的页（如打开快捷键页）、
    /// 用键盘移到的下一页在列表下方时，也能看到它被选中。
    pub(crate) fn settings_nav_into_view(&mut self) {
        let layout = self.settings_layout();
        if layout.nav_body.h <= 0.0 {
            return;
        }
        let page = self.settings.selected.page();
        let Some(&(_, row)) = layout.pages.iter().find(|(p, _)| *p == page) else {
            return;
        };
        // 行的位置已减去滚动量，先换算回内容坐标再比较。
        let list = layout.nav_body;
        let top = row.y - list.y + layout.nav_scroll;
        let bottom = row.bottom() - list.y + layout.nav_scroll;
        let scroll = scroll_to_show(layout.nav_scroll, top, bottom, list.h);
        self.settings.nav_scroll = scroll.clamp(0.0, layout.nav_max_scroll);
    }

    /// 按滚轮增量 `dy`（逻辑像素）滚动分类列表，滚动位置限制在有效范围内；列表移动后鼠标下方
    /// 的分类随之改变。
    pub(in crate::app) fn settings_nav_scroll_by(&mut self, dy: f32) {
        let layout = self.settings_layout();
        self.settings.nav_scroll = (layout.nav_scroll - dy).clamp(0.0, layout.nav_max_scroll);
        let (x, y) = self.pointer.mouse;
        self.settings.hover = self.settings_part_at(x, y);
        self.request_redraw();
    }

    /// 按滚轮增量 `dy`（逻辑像素）滚动当前页，滚动位置限制在有效范围内。
    pub(in crate::app) fn settings_scroll_by(&mut self, dy: f32) {
        if self.settings_agent_subpage().is_some() {
            self.wheel_settings_agent_subpage(dy);
            return;
        }
        if self.settings.selected.page() == SettingsPage::Plugins && !self.settings_searching() {
            let layout = self.settings_layout();
            let (mx, my) = self.pointer.mouse;
            if let Some(split) = &layout.plugin_split
                && split.list.w > 0.0
                && split.detail.contains(mx, my)
            {
                let max = self.settings.plugin_detail_max_scroll;
                self.settings.plugin_detail_scroll =
                    (self.settings.plugin_detail_scroll.min(max) - dy).clamp(0.0, max);
                self.settings.scrolled_at = Some(Instant::now());
                self.request_redraw();
                return;
            }
        }
        let (_, max) = self.settings_scroll_area();
        // 列表收短后（如快捷键页收起一行）滚动量可能超出范围，从有效范围内的位置起算。
        self.settings.scroll = (self.settings.scroll.min(max) - dy).clamp(0.0, max);
        self.settings.scrolled_at = Some(Instant::now());
        if self.settings.selected.page() == SettingsPage::Plugins {
            let (x, y) = self.pointer.mouse;
            self.update_settings_pointer(x, y);
        }
        self.request_redraw();
    }

    /// 当前设置页的滚动区域和最大滚动量。快捷键与插件分栏页按列表计算。
    pub(in crate::app) fn settings_scroll_area(&self) -> (Rect, f32) {
        if self.settings.selected.page() == SettingsPage::Keys {
            let keys = self.keys_layout();
            (keys.list, keys.max_scroll())
        } else {
            let layout = self.settings_layout();
            let area = layout
                .plugin_split
                .as_ref()
                .filter(|s| s.list.w > 0.0)
                .map_or(layout.body, |s| s.list);
            (area, layout.max_scroll())
        }
    }

    /// 处理 `←` `→`（`forward` 为 `true` 时为 `→`）：数值减一或加一，主题在缩略图之间移动一张。
    pub(in crate::app) fn settings_step(&mut self, forward: bool) {
        let setting = self.settings.selected;
        self.settings.keyboard = true;
        if self.settings_searching() && setting.page() == SettingsPage::Plugins {
            return;
        }

        match setting.control() {
            SettingControl::Stepper => self.settings_adjust(setting, forward),
            SettingControl::ThemeList => {
                let dark = setting == Setting::DarkTheme;
                let next = step_index(
                    self.theme_slot(dark),
                    self.appearance.themes.list(dark).len(),
                    forward,
                );
                self.set_named_theme(dark, next);
                self.settings_scroll_into_view();
            }
            SettingControl::Themes => {
                let current = THEME_CHOICES
                    .iter()
                    .position(|(c, _)| *c == self.appearance.theme_choice)
                    .unwrap_or(0);
                let next = step_index(current, THEME_CHOICES.len(), forward);
                self.set_theme_choice(THEME_CHOICES[next].0);
            }
            SettingControl::Switch => self.settings_set_switch(setting, forward),
            SettingControl::Font if forward => self.settings_open_menu(setting),
            SettingControl::Font
            | SettingControl::Command
            | SettingControl::Action
            | SettingControl::Choice
            | SettingControl::Search
            | SettingControl::Product
            | SettingControl::Preview
            | SettingControl::Link
            | SettingControl::Button
            | SettingControl::Checks => {}
        }
    }

    /// 处理 `↩` 或空格：输入框进入编辑，开关切换，格式化命令、「添加语言…」「排除的语言」弹出菜单，
    /// 字重进入编辑，其他数值项和主题项向前一步（等同 `→`），版本号复制到剪贴板，链接在浏览器中
    /// 打开，搜索项把焦点移到搜索框。
    pub(in crate::app) fn settings_activate(&mut self) {
        self.settings.keyboard = true;
        let setting = self.settings.selected;
        if self.settings_searching() && self.open_plugin_search_hit(setting) {
            return;
        }
        if !self.setting_editable(setting) {
            return;
        }
        match setting {
            Setting::Plugin(index) => return self.open_plugin_settings(index),
            Setting::PluginActions(index) => return self.open_plugin_menu(index),
            Setting::PluginSearch => {
                self.set_focus(Focus::PluginSearch);
                self.reset_blink();
                self.request_redraw();
                return;
            }

            Setting::PluginBreadcrumb => {
                self.close_plugin_settings();
                return;
            }
            Setting::PluginReset(plugin, index, kind) => {
                let row = Setting::PluginValue(plugin, index, kind, SettingsPage::Plugins);
                return self.settings_reset(row);
            }
            Setting::PluginKey(..) => return self.open_plugin_key(setting),
            Setting::PluginRequired(..) => return self.settings_open_link(setting),
            Setting::PluginHeader(index) if !self.plugin_has_switch(index) => return,
            _ => {}
        }
        match setting.control() {
            SettingControl::Font => self.settings_start_editing(setting),
            _ if setting.is_font_weight() => self.settings_start_editing(setting),
            SettingControl::Switch => self.settings_toggle(setting),
            SettingControl::Command
            | SettingControl::Action
            | SettingControl::Choice
            | SettingControl::Button => self.settings_open_menu(setting),
            SettingControl::Product => self.settings_copy_value(setting),
            SettingControl::Preview => {}
            SettingControl::Link => self.settings_open_link(setting),
            SettingControl::Stepper | SettingControl::Themes | SettingControl::ThemeList => {
                self.settings_step(true)
            }
            SettingControl::Search => self.set_focus(Focus::KeySearch),
            SettingControl::Checks => self.toggle_plugin_check(setting, self.plugin_check_focus()),
        }
    }
}
