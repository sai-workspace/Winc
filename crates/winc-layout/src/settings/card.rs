//! 设置卡片、分组和各行控件的布局。

use super::*;

/// 计算设置浮层布局所需的界面状态。
#[derive(Debug, Clone, Copy)]
pub struct SettingsView<'a> {
    /// 当前页。
    pub page: SettingsPage,
    /// 分类栏顶部搜索框中的文字；不为空白时正文换成搜索结果。
    pub query: &'a str,
    /// 随状态列出的行（格式化页的语言、Vim 的冲突键）。
    pub listed: &'a Listed,
    /// 分类栏中「终端」一项的显示比例（0 到 1，开关终端模块时渐变，见
    /// [`SettingsPage::listed`]）。
    pub terminal: f32,
    /// 分类栏中「Git」一项的显示比例，同 [`Self::terminal`]。
    pub git: f32,
    /// 分类栏中「远程」一项的显示比例，同 [`Self::terminal`]。
    pub remote: f32,
    /// 是否显示插件页。
    pub plugins: bool,
    /// 是否显示语言服务器页。
    pub lsp: bool,
    /// 是否显示调试页，显示比例同 [`Self::terminal`]。
    pub debug: bool,
    /// 正在输入的设置项：输入格式化命令时换成更宽的输入框。
    pub editing: Option<Setting>,
    /// 分类列表的滚动量（像素）。
    pub nav_scroll: f32,
    /// 正文的滚动量（像素）。
    pub scroll: f32,
    /// 插件分栏右侧详情区的滚动量（像素）。
    pub detail_scroll: f32,
    /// 卡片相对窗口中央的偏移（逻辑像素），见 [`settings_card`]。
    pub offset: (f32, f32),
    /// 是否作为独立设置窗口铺满整个窗口，不画模态卡片边距与关闭按钮。
    pub standalone: bool,
    /// 独立窗口标题栏右端的窗口按钮区域。
    pub controls: Rect,
    /// 独立窗口左侧分类栏顶部为系统交通灯或左端窗口按钮留出的高度（逻辑像素）。
    pub nav_top: f32,
}

/// 返回设置卡片在窗口 `window` 中的位置：从中央移动 `offset`，四周至少留出 `SETTINGS_MARGIN`。
pub fn settings_card(window: Rect, (dx, dy): (f32, f32)) -> Rect {
    let w = SETTINGS_W.min(window.w - SETTINGS_MARGIN * 2.0).max(0.0);
    let h = SETTINGS_H.min(window.h - SETTINGS_MARGIN * 2.0).max(0.0);
    // 窗口过小时上下限颠倒，以下限为准，不用 `clamp`。
    let place = |start: f32, span: f32, size: f32, d: f32| {
        let centered = start + (span - size) / 2.0 + d;
        centered
            .min(start + span - SETTINGS_MARGIN - size)
            .max(start + SETTINGS_MARGIN)
            .round()
    };
    Rect::new(
        place(window.x, window.w, w, dx),
        place(window.y, window.h, h, dy),
        w,
        h,
    )
}

/// 设置浮层的整套几何。
///
/// 绘制、悬停和点击都从这里取位置，保证三者一致。
///
/// 卡片在整个窗口中居中（它覆盖侧栏和编辑区），大小固定，换页时不变化；窗口放不下时缩小到窗口以内。
/// 左侧是分类栏，右侧上方是标题和关闭按钮，下方是这一页的各组设置项，放不下时滚动。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SettingsLayout {
    /// 设置卡片。
    pub card: Rect,
    /// 左侧的分类栏。
    pub nav: Rect,
    /// 分类栏顶部的搜索框。
    pub search: Rect,
    /// 分类列表可滚动的区域，搜索框固定在上方。
    pub nav_body: Rect,
    /// 分类列表限制到有效范围内的滚动量。
    pub nav_scroll: f32,
    /// 分类列表的最大滚动量。
    pub nav_max_scroll: f32,
    /// 分类栏中的每一项及其位置。
    pub pages: Vec<(SettingsPage, Rect)>,
    /// 正在显示的页。
    pub page: SettingsPage,
    /// 是否在显示搜索结果（搜索框不为空白）：此时正文是 [`search_sections`] 的各组，分类栏中
    /// 不标出当前页。
    pub searching: bool,
    /// 右栏标题行，在独立窗口中避开窗口按钮。
    pub header: Rect,
    /// 插件设置页中用于返回列表的路径段。
    pub plugin_back: Option<Rect>,
    /// 关闭按钮。
    pub close: Rect,
    /// 标题下方可以滚动的区域。
    pub body: Rect,
    /// 每组的底色区域。
    pub groups: Vec<Rect>,
    /// 组上方的标题：标题所在行的位置和标题文字。
    pub headings: Vec<(Rect, Cow<'static, str>)>,
    /// 组内行与行之间的细线。
    pub separators: Vec<Rect>,
    /// 各设置行。
    pub rows: Vec<SettingRow>,
    /// 插件列表页的顶部标签与左右分栏几何；非插件列表页时为 `None`。
    pub plugin_split: Option<PluginSplit>,
    /// 「关于」页最下方版权与许可声明所在的行；其他页和搜索时为 `None`。
    pub footer: Option<Rect>,
    /// 内容的总高度（像素），用于计算最大滚动量。
    pub content_h: f32,
}

/// 一行设置：名称在左，控件靠右。
///
/// `row` 是整行，选中时的圆角底色铺满整行。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SettingRow {
    /// 这一行对应的设置项。
    pub setting: Setting,
    /// 整行的矩形。
    pub row: Rect,
    /// 控件的矩形。
    pub control: Rect,
}

impl SettingsLayout {
    /// 计算设置浮层的几何。`close_on_left` 为真时关闭按钮放在卡片的左上角（桌面把窗口的关闭按钮
    /// 放在左边时），分类栏的搜索框让到它右边。
    ///
    /// `measure` 按文字的种类返回其宽度（逻辑像素）：说明放不下一行时折行，该行随之加高；
    /// 文字按钮随标签加宽。
    pub fn compute(
        window: Rect,
        close_on_left: bool,
        view: &SettingsView<'_>,
        themes: &Themes,
        measure: &mut dyn FnMut(&str, SettingsText) -> f32,
    ) -> Self {
        let &SettingsView {
            page,
            query,
            listed,
            terminal,
            git,
            remote,
            plugins,
            lsp,
            debug,
            editing,
            nav_scroll,
            scroll,
            detail_scroll,
            offset,
            standalone,
            nav_top,
            ..
        } = view;
        let searching = !query.trim().is_empty();
        let card = if standalone {
            window
        } else {
            settings_card(window, offset)
        };

        let nav = Rect::new(card.x, card.y, SETTINGS_NAV_W.min(card.w), card.h);
        let right = Rect::new(nav.right(), card.y, (card.w - nav.w).max(0.0), card.h);
        let (header, close, search_x) = header::parts(card, right, close_on_left, view);
        // 「Git」「终端」「调试」「远程」四项的高度按显示比例收放，下方各项随之滑动。
        let nav::NavParts {
            search,
            list: nav_body,
            scroll: nav_scroll,
            max_scroll: nav_max_scroll,
            pages,
        } = nav::NavParts::compute(nav, search_x, nav_top, nav_scroll, |page| match page {
            SettingsPage::Terminal => terminal,
            SettingsPage::Debug => terminal * f32::from(u8::from(debug)),
            SettingsPage::LanguageServices => f32::from(u8::from(lsp)),
            SettingsPage::Git => git,
            SettingsPage::Remote => remote,
            SettingsPage::Plugins => f32::from(u8::from(plugins)),
            _ => 1.0,
        });
        let plugin_back = listed
            .plugin_page
            .filter(|_| page == SettingsPage::Plugins && !searching)
            .map(|_| plugins::plugin_back_rect(header, close, measure));
        let body = Rect::new(
            right.x,
            header.bottom(),
            right.w,
            (right.bottom() - header.bottom()).max(0.0),
        );

        let avail_w = (body.w - SETTINGS_PAD * 2.0).max(0.0);
        let group_w = if standalone {
            avail_w.min(680.0)
        } else {
            avail_w
        };
        let x = body.x + ((body.w - group_w) / 2.0).round();
        // 布局与内容高度使用同一像素偏移，避免小数滚动量改变滚动上限。
        let drawn = super::drawn_scroll(scroll);
        let mut y = body.y - drawn;
        let mut groups = Vec::new();
        let mut headings = Vec::new();
        let mut separators = Vec::new();
        let mut rows = Vec::new();
        let mut plugin_split = None;

        if page == SettingsPage::Plugins && !searching && listed.plugin_page.is_none() {
            rows.push(plugins::plugin_tools_row(
                header,
                header::controls_right(header, close, right.right()),
                measure,
            ));
            let res = plugins::compute_plugin_split(
                body,
                listed,
                scroll,
                detail_scroll,
                editing,
                themes,
                measure,
            );
            rows.extend(res.rows);
            if res.handles_body {
                let content_h = res.content_h;
                return SettingsLayout {
                    card,
                    nav,
                    search,
                    nav_body,
                    nav_scroll,
                    nav_max_scroll,
                    pages,
                    page,
                    searching,
                    header,
                    plugin_back,
                    close,
                    body,
                    groups,
                    headings,
                    separators,
                    rows,
                    plugin_split: Some(res.split),
                    footer: None,
                    content_h,
                };
            }
            plugin_split = Some(res.split);
            y = body.y + plugins::PLUGIN_TAB_BAR_H + 14.0 - drawn;
        }

        let sections = if searching {
            let modules = Modules {
                git: git > 0.0,
                terminal: terminal > 0.0,
                remote: remote > 0.0,
                plugins,
                lsp,
                debug,
            };
            search_sections(query, listed, modules)
        } else {
            page.sections(listed)
        };
        let mut placed = false;
        for section in sections {
            // 插件列表的搜索框和「添加插件」在标题行中，不随正文滚动。
            if section.items == [Setting::InstallPlugin] {
                if plugin_split.is_none() {
                    rows.push(plugins::plugin_tools_row(
                        header,
                        header::controls_right(header, close, right.right()),
                        measure,
                    ));
                }
                continue;
            }
            if std::mem::replace(&mut placed, true) {
                y += SETTINGS_GROUP_GAP;
            }
            let mut items = section.items.into_iter().peekable();
            if let Some(title) = section.title {
                // 与组的底色左对齐。
                let mut line = Rect::new(x, y, group_w, SETTINGS_TITLE);
                rows.extend(plugins::take_heading_action(
                    &mut items, &mut line, listed, measure,
                ));
                headings.push((line, listed.section_heading(title)));
                y += SETTINGS_TITLE;
            }
            // 正在输入的「添加请求头…」作为组的最后一行，右侧是输入框。
            let (in_group, below): (Vec<Setting>, Vec<Setting>) =
                items.partition(|&s| s.control() != SettingControl::Action || editing == Some(s));

            // 一组里各项都有说明时才写说明：各行等高。
            let described = in_group.iter().all(|s| s.description().is_some());
            let top = y;
            for (n, setting) in in_group.into_iter().enumerate() {
                if n > 0 {
                    let inner = group_w - SETTINGS_INSET * 2.0;
                    separators.push(Rect::new(x + SETTINGS_INSET, y, inner.max(0.0), 1.0));
                }
                let editing = editing == Some(setting);
                let place = (Rect::new(x, y, group_w, 0.0), editing, described);
                let h = listed
                    .plugin_row_height(setting, place, searching, measure)
                    .unwrap_or_else(|| {
                        row_height(setting, place, themes, &mut |text| {
                            measure(text, SettingsText::Description)
                        })
                    });
                let row = Rect::new(x, y, group_w, h);
                let control = control_rect(setting, row, editing);
                rows.push(SettingRow {
                    setting,
                    row,
                    control,
                });
                y += h;
            }
            if y > top {
                groups.push(Rect::new(x, top, group_w, y - top));
            }

            // 组下方的文字按钮：左边与组对齐，悬停底色只覆盖按钮自身的大小。
            for setting in below {
                y += 8.0;
                let action = ActionButton::new(setting, listed);
                let w = action.width(measure(action.label, SettingsText::Label), group_w);
                let row = Rect::new(x, y, w, SETTINGS_LINK_H);
                rows.push(SettingRow {
                    setting,
                    row,
                    control: row,
                });
                y += SETTINGS_LINK_H;
            }
        }

        // 「关于」页最下方：版权与许可声明，不可点击。
        let footer = (page == SettingsPage::About && !searching).then(|| {
            y += SETTINGS_FOOTER_GAP;
            let line = Rect::new(x, y, group_w, SETTINGS_DESC_LINE);
            y += SETTINGS_DESC_LINE;
            line
        });

        SettingsLayout {
            card,
            nav,
            search,
            nav_body,
            nav_scroll,
            nav_max_scroll,
            pages,
            page,
            searching,
            header,
            plugin_back,
            close,
            body,
            groups,
            headings,
            separators,
            rows,
            plugin_split,
            footer,
            content_h: y + drawn - body.y + SETTINGS_BOTTOM,
        }
    }

    /// 返回 `setting` 所在的行；没有时返回 `None`。
    pub fn row(&self, setting: Setting) -> Option<&SettingRow> {
        self.rows.iter().find(|r| r.setting == setting)
    }

    /// 返回正文的最大滚动量（像素）。
    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.body.h).max(0.0)
    }

    /// 卡片顶部与标题行同高的一条，横跨两栏：其中没有部件的地方可以拖动卡片。
    pub fn title_strip(&self) -> Rect {
        Rect::new(self.card.x, self.card.y, self.card.w, self.header.h)
    }
}
