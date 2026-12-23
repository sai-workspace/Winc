//! 【设置】【布局】计算设置项位置和鼠标命中区域。

use super::*;

impl App {
    /// 返回设置浮层中窗口坐标 (`x`, `y`) 处的部件。
    ///
    /// 先判断上一帧绘制出的「安装方法…」和「恢复默认」，再判断布局中的部件。滚动到标题之下而
    /// 不可见的链接不可点击。
    pub(in crate::app) fn settings_part_at(&self, x: f32, y: f32) -> Option<SettingsPart> {
        let layout = self.settings_layout();
        if self.settings_agent_subpage().is_some() {
            if layout.close.contains(x, y) {
                return Some(SettingsPart::Close);
            }
            if layout.search.contains(x, y) {
                return Some(SettingsPart::SearchField);
            }
            if self
                .hits
                .agent
                .settings_back_rects
                .iter()
                .any(|r| r.contains(x, y))
            {
                return Some(SettingsPart::AgentBack);
            }
            if layout.nav_body.contains(x, y) {
                return layout
                    .pages
                    .iter()
                    .find(|(_, r)| r.contains(x, y))
                    .map(|(page, _)| SettingsPart::Page(*page));
            }
            return None;
        }
        if layout.page == SettingsPage::Keys
            && !layout.searching
            && let Some(part) = self.keys_part_at(&layout, x, y)
        {
            return Some(part);
        }
        if self.plugins_enabled() && layout.body.contains(x, y) {
            if let Some(split) = &layout.plugin_split
                && split.selected.is_some()
                && split.detail.contains(x, y)
                && !split.detail_body().contains(x, y)
            {
                return winc_layout::hit(&split.detail_actions, x, y);
            }
            let part = self.plugin_settings_part_at(&layout, x, y);
            if part.is_some()
                || layout
                    .plugin_split
                    .as_ref()
                    .is_some_and(|split| split.tab_bar.contains(x, y))
            {
                return part;
            }
        }
        let link = self
            .hits
            .install_links
            .iter()
            .find(|(_, r)| r.contains(x, y) && layout.body.contains(x, y));
        if let Some(&(setting, _)) = link {
            return Some(SettingsPart::Install(setting));
        }
        let reset = (self.hits.reset_links.iter())
            .find(|(_, r)| r.contains(x, y) && layout.body.contains(x, y));
        if let Some(&(setting, _)) = reset
            && layout.row(setting).is_some()
            && !(layout.searching && matches!(setting, Setting::PluginValue(..)))
        {
            return Some(SettingsPart::Reset(setting));
        }
        match layout.part_at(x, y, &self.appearance.themes)? {
            // 版本号和链接只有文字那一块可点，与悬停底色一致。
            part @ (SettingsPart::Copy(setting) | SettingsPart::Link(setting)) => {
                let area = self.settings_value_area(&layout, setting)?;
                area.contains(x, y).then_some(part)
            }
            // 不支持应用内更新时不显示「检查更新」按钮，社区列表加载中禁用刷新按钮。
            SettingsPart::Action(Setting::Updates) if !self.updates_supported() => None,
            SettingsPart::Action(Setting::CommunityRefresh) if self.community_loading() => None,
            SettingsPart::Switch(Setting::Plugin(index) | Setting::PluginHeader(index))
                if !self.plugin_has_switch(index) =>
            {
                None
            }
            SettingsPart::Field(
                setting @ (Setting::PluginValue(..) | Setting::GithubToken | Setting::AiApiKey),
            )
            | SettingsPart::Action(setting @ Setting::PluginValue(..))
            | SettingsPart::Switch(setting @ Setting::PluginValue(..))
            | SettingsPart::Browse(setting @ Setting::PluginValue(..))
                if !self.setting_editable(setting) =>
            {
                None
            }
            SettingsPart::Action(
                Setting::PluginsEmpty | Setting::CommunityStatus | Setting::PluginDetails(_),
            ) => None,
            part => Some(part),
        }
    }

    /// 返回「关于」页中版本号或链接 `setting` 实际占的区域（悬停底色和点击范围）；不在布局
    /// `layout` 中时返回 `None`。
    pub(in crate::app) fn settings_value_area(
        &self,
        layout: &SettingsLayout,
        setting: Setting,
    ) -> Option<Rect> {
        let row = layout.row(setting)?;
        let measure = |text: &str| {
            (self.frame.renderer.as_ref()).map_or(0.0, |r| {
                r.font_system().measure(Font::ui(self.fonts.ui), text)
            })
        };
        Some(if setting == Setting::Version {
            let text_w = measure(&winc_layout::version_line());
            winc_layout::ProductParts::new(row.row).version_area(text_w)
        } else {
            let text = winc_layout::about_value(setting).unwrap_or_default();
            let content = measure(&text) + winc_layout::LINK_ICON_W;
            winc_layout::value_area(row.control, content)
        })
    }

    /// 返回设置浮层当前帧的几何布局，绘制、悬停和点击共用同一份。
    ///
    /// 说明和按钮标签用渲染器量宽度；绘制期间渲染器不在 `App` 中，绘制时改用
    /// [`Self::settings_layout_with`]，以同一份字形缓存量出相同的结果。
    pub(crate) fn settings_layout(&self) -> SettingsLayout {
        let renderer = self.frame.renderer.as_ref();
        self.settings_layout_with(&mut |text, kind| {
            let font = self.settings_font(kind);
            renderer.map_or(0.0, |r| r.font_system().measure(font, text))
        })
    }

    /// 设置浮层中 `kind` 这类文字所用的字体。
    pub(crate) fn settings_font(&self, kind: SettingsText) -> Font {
        Font::ui(match kind {
            SettingsText::Description => self.fonts.ui_small,
            SettingsText::Label => self.fonts.ui,
        })
    }

    /// 同 [`Self::settings_layout`]，文字的宽度由 `measure` 给出。
    pub(crate) fn settings_layout_with(
        &self,
        measure: &mut dyn FnMut(&str, SettingsText) -> f32,
    ) -> SettingsLayout {
        let view = SettingsView {
            page: self.settings.selected.page(),
            query: self.settings.search.text(),
            listed: &self.settings.listed,
            terminal: self
                .motion
                .module_fx
                .terminal
                .share(self.terminal_enabled()),
            git: self.motion.module_fx.git.share(self.git_enabled()),
            remote: self.motion.module_fx.remote.share(self.remote_enabled()),
            lsp: self.motion.module_fx.lsp.share(self.lsp_enabled()),
            debug: self.motion.module_fx.debug.share(self.debug_enabled()),
            plugins: self.plugins_enabled(),
            editing: self.settings.editing.as_ref().map(|(s, _)| *s),
            nav_scroll: self.settings.nav_scroll,
            scroll: self.settings.scroll,
            detail_scroll: self.settings.plugin_detail_scroll,
            offset: self.settings.offset,
            standalone: self.is_settings_window(),
            controls: self.layout.controls,
            nav_top: if !self.is_settings_window() || self.window.fullscreen {
                0.0
            } else if self.layout.controls_left.w > 0.0 {
                winc_theme::SETTINGS_HEADER
            } else if cfg!(target_os = "macos") {
                winc_theme::SETTINGS_STANDALONE_HEADER
            } else {
                0.0
            },
        };
        SettingsLayout::compute(
            self.layout.window,
            self.window.controls && !self.window.fullscreen && self.window.buttons.close_on_left(),
            &view,
            &self.appearance.themes,
            measure,
        )
    }
}
