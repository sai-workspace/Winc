//! 设置浮层的状态和操作，改动立刻生效并写回配置文件。
//!
//! [`SettingsState`] 保存选中的分类、页内滚动位置和正在编辑的控件；改动先更新运行时状态，
//! 再写回 [`winc_config::Config`]。关闭浮层时先离开输入框。

pub(crate) mod about;
mod adopt;
pub(in crate::app) mod ai_key;
mod card;
mod choices;
pub(in crate::app) mod diagnostics;
mod fields;
mod fonts;
mod formatters;
mod headers;
mod host;
mod import_theme;
mod layout;
mod lists;
mod navigation;
mod plugin_keys;
pub(super) mod shortcuts;
mod stepper;
mod switches;
mod transfer;
mod user_themes;
mod values;

pub(crate) use lists::{exclude_text, rulers_text};
use stepper::step;
pub(in crate::app) use transfer::{EXPORTED_SETTINGS, SETTINGS_EXTENSIONS};
pub(crate) use values::ProxyMode;

use winc_editor::format::{
    Auto, FormatError, PRESETS, Plan, Program, Task, knows_how_to_install, presets,
};
use winc_i18n::t;
use winc_syntax::Language;

use super::editor::format::{host_command, task_commands, task_commands_mut};
use super::input::context_menu::{MenuTarget, menu_below, tool_setting as tool_setting_of};
use super::*;
use winc_keymap::{Os, Stroke};
use winc_layout::{KeyRows, KeysLayout, Listed, SettingsText, SettingsView, theme_tile};

/// 设置浮层的状态。
#[derive(Debug, Default)]
pub struct SettingsState {
    /// 独立设置窗口所依据的编辑窗口和目录，用于按实际主机检查和安装语言服务器。
    pub(crate) lsp_context: Option<(crate::winc::WindowKey, PathBuf)>,
    /// 上次打开导入菜单时找到的 VS Code 配色主题。
    pub(crate) theme_sources: Vec<winc_theme::vscode::Source>,
    /// 保存前只在外观页绘制这套配色。
    pub(crate) theme_preview: Option<Box<winc_theme::vscode::Import>>,
    /// 预览时允许替换的同名用户主题。
    replace_theme: Option<PathBuf>,
    /// 关闭设置或选择另一来源后丢弃前一次读取。
    theme_read: Option<std::sync::mpsc::Receiver<import_theme::ReadResult>>,
    /// 浮层是否打开。
    ///
    /// 打开时覆盖整个窗口，键盘和鼠标都先交给浮层。
    pub open: bool,
    /// 是否在用自定义的提交信息提示词；打开浮层时读取一次，绘制时不读磁盘。
    pub(crate) custom_commit_prompt: bool,
    /// 本次打开了只对新终端生效的设置、且已有终端：关闭浮层时提示。
    pub(crate) new_terminal_hint: bool,
    /// 当前选中的设置项，由键盘上下键或鼠标点击选中；右侧显示的是该设置项所在的那一页。
    pub selected: Setting,
    /// 是否用键盘移动过选中项。
    ///
    /// 只有此时才给选中的那一行铺底色，使用鼠标时不显示。
    pub keyboard: bool,
    /// 选中的插件多选设置中键盘焦点所在选项的下标。
    pub(crate) check: usize,
    /// `check` 所属的一行。选中项经鼠标、搜索、通知或重新载入换到别的行时与选中项不同，
    /// `check` 随之作废。
    pub(crate) check_row: Option<Setting>,
    /// 正在编辑字体名或格式化命令时，对应的设置项和输入框的当前内容。
    pub editing: Option<(Setting, TextField)>,
    /// 开始编辑前的字体设置；按 `Esc` 或关闭浮层时退回该值。
    pub editing_original: Option<String>,
    /// 字体名无法识别等错误：出错的设置项和原因，原因用错误色写在该行输入框的左侧。
    ///
    /// 离开输入框后，输入退回原值，原因仍留在该行，换页、再次编辑或关闭浮层时清除。
    pub error: Option<(Setting, String)>,
    /// 分类列表的纵向滚动位置（逻辑像素）。
    pub nav_scroll: f32,
    /// 当前页内容的纵向滚动位置（逻辑像素），换页时回到顶部。
    pub scroll: f32,
    /// 插件分栏右侧详情区的纵向滚动位置与最大滚动量（逻辑像素）。
    pub(crate) plugin_detail_scroll: f32,
    pub(crate) plugin_detail_max_scroll: f32,
    /// 插件分栏切换时的整栏柔和淡入时钟（切插件或顶部分段标签时使用）。
    pub(crate) plugin_detail_fade: Option<super::animation::Clock>,
    /// 插件右侧详情区仅正文区域的柔和淡入时钟（切子标签或文档加载完成时使用，不重刷顶部标题栏）。
    pub(crate) plugin_body_fade: Option<super::animation::Clock>,
    /// 插件页顶部分段标签切换时的滑块过渡。
    pub(crate) plugin_tab_slide: Option<(winc_layout::PluginTab, super::animation::Clock)>,
    /// 插件页右侧详情子标签切换时的滑块过渡。
    pub(crate) plugin_subtab_slide: Option<(winc_layout::SettingsPart, super::animation::Clock)>,
    /// 插件说明和仓库说明按各自的固定来源缓存。
    pub(in crate::app) community_readme_cache:
        std::collections::HashMap<plugins::MarketDoc, CommunityInlineReadme>,
    /// 已安装插件右侧详情的本地 `OVERVIEW.md` / `README.md` 解析缓存（上限 16 条）。
    pub(crate) local_readme_cache:
        std::collections::HashMap<PathBuf, Option<Arc<winc_preview::markdown::Markdown>>>,
    /// 当前右侧详情区展示的 Markdown 单槽位预排版缓存（切插件或关设置时释放）。
    pub(crate) plugin_md_layout: Option<crate::view::CachedMdLayout>,
    /// 当前插件详情页对应的安装目录。
    pub(super) plugin_page: Option<PathBuf>,
    /// 进入搜索结果或插件详情页之前，已安装插件列表的滚动位置。
    pub(super) plugin_list_scroll: Option<f32>,
    /// 鼠标悬停的部件。
    pub hover: Option<SettingsPart>,
    /// 「系统集成」一组的状态（Windows），打开设置和切换开关时从注册表读出。
    pub(crate) integration: crate::shell_integration::Integration,
    /// 取值与默认不同的设置项：名称后面有「恢复默认」。打开设置和配置变化时重新算。
    pub changed: Vec<Setting>,
    /// 随状态列出的行。
    ///
    /// 格式化页的语言在打开设置后、后台第一次算出工具选择时按语言表的顺序排列，此后只会增加，
    /// 不会减少，已列出的语言也不换位置；Vim 的冲突键随 Vim 模式和键位表的变化重新算。
    pub listed: Listed,
    /// 格式化页每一行（格式化工具、修复工具）与语言服务器页每种语言一行上显示的内容。
    pub tool_rows: Vec<(Setting, FormatRow)>,
    /// 格式化页各行所用的工具选择，在后台计算。
    pub tool_plans: formatters::ToolPlans,
    /// 正在后台查询工具所在的系统中装了哪些工具，查完后重新计算各行。
    pub probing: bool,
    /// 分类栏顶部的搜索框：按设置项的名称和说明搜索，不为空白时正文换成搜索结果。
    pub search: TextField,
    /// 插件页的筛选框。
    pub(crate) plugin_query: TextField,
    /// 本窗口已经发出的社区插件请求数。
    pub(in crate::app) community_request: u64,
    /// 搜索开始前选中的设置项，以及搜索时自动选中的第一条结果：清空搜索框时仍选中后者（没有另选
    /// 结果）则回到前者。进入结果或换页后为 `None`。
    pub before_search: Option<(Setting, Setting)>,
    /// 「关于」页顶部的产品图标：渲染时的边长（物理像素）和 RGBA 像素；关闭浮层时释放。
    ///
    /// 渲染失败时像素为空，不再重试，图标不显示。
    pub logo: Option<(u32, Vec<u8>)>,
    /// 这次显示「关于」页是否已经播放过图标的动画；离开该页或重新打开设置后再播放一次。
    pub logo_played: bool,
    /// 快捷键页的搜索框：按命令名或按键搜索。
    pub keys_query: TextField,
    /// 是否正在录制按键：按下的键写入搜索框，不执行。
    pub recording: bool,
    /// 搜索框中的内容是否为录制的按键（按键搜索，而不是按名称搜索）。
    pub keys_recorded: bool,
    /// 「快捷键」页中正在修改的一行。
    pub(crate) key_edit: Option<shortcuts::KeyEdit>,
    /// 「快捷键」页中一行展开、收起的过渡：同时收起的另一行和时钟；展开的是 `key_edit` 的一行。
    pub key_slide: Option<(Option<winc_keymap::RowId>, super::animation::Clock)>,
    /// 从插件设置页跳到「快捷键」页时标出的一行，修改搜索、点击或修改快捷键后取消。
    pub key_spot: Option<winc_keymap::RowId>,
    /// 「导入…」菜单列出的来源，打开菜单时查找。
    pub(crate) import_sources: Vec<winc_keymap::import::Source>,
    /// 浮层正在出现（`true`）或消失（`false`）的动画：出现时遮罩淡入，卡片整张淡入、从 95%
    /// 放大到原大；消失时整张淡出、略微缩小。
    ///
    /// 消失期间 `open` 已经是 `false`，键盘和鼠标已经交回主界面，此时仍需绘制最后一帧。
    pub motion: Option<(bool, super::animation::Clock)>,
    /// 「颜色模式」换了以后，凸起的那一段从原来那一段（`ThemeChoice`）滑过去。
    pub mode_slide: Option<(ThemeChoice, super::animation::Clock)>,
    /// 刚切换的开关（`Setting`）：圆钮滑到另一侧，底色渐变到新状态的颜色。
    pub switch_slide: Option<(Setting, super::animation::Clock)>,
    /// 出现、消失动画用的快照，动画开头画一次存下来，动画结束就释放。
    pub cache: Option<DialogCache>,
    /// 设置页滚动或拖动期间保存的窗口画面（含遮罩），用于代替逐帧重绘浮层下方的界面。
    pub scroll_base: Option<cpui_render::Capture>,
    /// 最近一次滚动或拖动的时刻；两者都未进行时为 `None`。
    pub scrolled_at: Option<Instant>,
    /// 卡片相对窗口中央的偏移（逻辑像素），拖动标题行时改变；窗口存在期间保留，再次打开时
    /// 卡片仍在原处。
    pub offset: (f32, f32),
}

/// 市场右侧详情中内联 Markdown 文档的加载与解析状态。
#[derive(Debug, Clone)]
pub(crate) enum CommunityInlineReadme {
    Loading,
    Ready(Arc<winc_preview::markdown::Markdown>),
    Failed,
}

/// 设置浮层出现、消失的动画用的两张快照：动画开头画一次，途中每帧直接拿来用。
#[derive(Debug)]
pub struct DialogCache {
    /// 浮层底下的整个窗口（主界面，不含浮层）。
    pub base: cpui_render::Capture,
    /// 画好的卡片：原大、不透明，不含阴影。
    pub card: cpui_render::Capture,
}

/// 格式化页中一种语言的一行（格式化工具或修复工具），或语言服务器页中一种语言的一行：右侧显示
/// 工具，名称下方显示来源和提醒。
#[derive(Debug, Clone, PartialEq)]
pub struct FormatRow {
    /// 按钮上显示的文字：工具名（例如「Ruff」）；自己写的命令为「自定义」；
    /// 没有可用工具时为「未设置」。
    pub tool: String,
    /// 是否没有可用的工具（按钮上写「未设置」）：此时按钮文字画成淡色。
    pub unset: bool,
    /// 名称下方那一行：工具的确定方式（例如「自动 · 根据 pyproject.toml」），
    /// 指定了命令时为命令本身。
    pub detail: String,
    /// 自动选择会选中的工具（例如「Ruff（pyproject.toml）」），显示在菜单中「自动」之下；
    /// 选不出来时为 `None`。
    pub auto: Option<String>,
    /// 项目设置（`.winc/config.json`）中写的命令。
    ///
    /// 当前使用项目命令时为该命令，其余情况为 `None`。
    pub project: Option<String>,
    /// 「未安装」等提醒，接在 `detail` 之后。
    pub warning: Option<String>,
    /// 没装但知道安装方法的工具，菜单中有「安装方法…」。
    pub install: Vec<String>,
    /// 菜单最后一项：会用上工具或服务器的一行为「停用」，其余可去掉的行为「移除」。只有格式化
    /// 工具和语言服务器的行有这一项。
    pub removal: Option<crate::app::input::context_menu::MenuCommand>,
}

impl SettingsState {
    /// 返回 `task`（格式化或修复）那一组列出的语言。
    fn listed_of(&mut self, task: Task) -> &mut Vec<&'static str> {
        match task {
            Task::Format => &mut self.listed.format,
            Task::Fix => &mut self.listed.fix,
        }
    }

    /// 返回设置项 `setting`（`FormatCommand`、`FixCommand` 或 `LspCommand`）那一行上显示的内容。
    pub fn tool_row(&self, setting: Setting) -> Option<&FormatRow> {
        self.tool_rows
            .iter()
            .find(|(s, _)| *s == setting)
            .map(|(_, r)| r)
    }
}

/// 返回工具设置项对应的（任务种类，语言 ID）；不是工具设置项时返回 `None`。
fn tool_setting(setting: Setting) -> Option<(Task, &'static str)> {
    match setting {
        Setting::FormatCommand(id) => Some((Task::Format, id)),
        Setting::FixCommand(id) => Some((Task::Fix, id)),
        _ => None,
    }
}

/// 界面缩放的档位（百分比）：设置菜单中列出，快捷键依次经过。
///
/// 100% 附近每档 10%，便于微调；更大的倍数每档 25%，较少几次即可放大到上限。
pub(crate) const ZOOM_STEPS: [u16; 9] = [70, 80, 90, 100, 110, 125, 150, 175, 200];

impl App {
    /// 插件设置页当前是否有滑块或淡入过渡在进行。
    pub(in crate::app) fn plugin_settings_animating(&self) -> bool {
        self.settings.plugin_detail_fade.is_some()
            || self.settings.plugin_body_fade.is_some()
            || self.settings.plugin_tab_slide.is_some()
            || self.settings.plugin_subtab_slide.is_some()
    }

    /// 表单或插件设置页当前是否有旋转加载器或骨架脉冲。
    pub(in crate::app) fn plugin_settings_spinning(&self) -> bool {
        if self
            .overlays
            .form_dialog
            .as_ref()
            .is_some_and(|d| d.running.is_some())
        {
            return true;
        }
        let in_plugins = (self.settings.open || self.is_settings_window())
            && self.settings.selected.page() == SettingsPage::Plugins
            && self.settings.listed.plugin_page.is_none();
        if !in_plugins || self.settings.listed.plugin_tab != winc_layout::PluginTab::Marketplace {
            return false;
        }
        if self.community_loading() || self.downloading_registry_plugin().is_some() {
            return true;
        }
        matches!(
            self.market_readme(self.settings.listed.selected_community),
            Some(CommunityInlineReadme::Loading)
        )
    }

    /// 独立设置不绘制编辑器的通知栈，失败时用窗口内提示框说明原因。
    pub(crate) fn show_settings_error(&mut self, message: &str) {
        use crate::app::lifecycle::alert::AlertButton;
        self.show_in_app_alert(
            message,
            "",
            vec![AlertButton::cancel(t!("common-close"))],
            None,
            false,
            |_, _| None,
        );
    }

    /// 在独立设置窗口中把 `request` 交给最近活跃的主编辑窗口，设置窗口保持打开。
    pub(in crate::app) fn hand_to_editor(&self, request: crate::winc::EditorRequest) {
        self.link
            .shared
            .request(crate::winc::Request::InEditor(request));
    }

    /// 执行独立设置窗口交来的 `request`，本窗口是接收它的主编辑窗口。
    pub(crate) fn run_editor_request(&mut self, request: crate::winc::EditorRequest) {
        use crate::winc::EditorRequest as Request;
        match request {
            Request::OpenFile(path) => self.open_path(&path),
            Request::OpenProjectConfig => self.open_project_config(),
            Request::PluginDoc(folder, kind) => self.open_plugin_doc(&folder, kind),
            Request::Output(title, text) => self.show_output_tab(&title, &text),
            Request::PluginLog(plugin, text) => self.show_plugin_log_text(&plugin, &text),
            Request::ShowPluginLog(plugin, fallback) => {
                if let Some(text) = self.plugin_runtime.command_runs.logs.text(&plugin) {
                    self.show_plugin_log_text(&plugin, &text);
                } else if let Some(text) = fallback {
                    self.show_plugin_log_text(&plugin, &text);
                } else {
                    self.show_plugin_log(&plugin);
                }
            }
            Request::ReleaseNotes => self.open_release_notes(crate::release_notes::Scope::All),
            Request::CommunityReadme(doc) => self.open_community_readme_of(doc),
            Request::Changelog(title, text) => self.show_changelog_tab(&title, text),
            Request::RunPluginCommand(id) => self.run_plugin_command_by_id(&id),
        }
    }

    /// 从设置里打开一个可编辑文件：独立设置窗口路由到最近活跃的主编辑窗口，浮层模式关闭设置并在当前窗口打开。
    pub(in crate::app) fn open_from_settings(&mut self, path: PathBuf) {
        if self.is_settings_window() {
            self.hand_to_editor(crate::winc::EditorRequest::OpenFile(path));
        } else {
            self.close_settings();
            self.open_path(&path);
        }
    }

    /// 打开全局配置文件（`config.json`）；文件尚未创建时先写入当前配置。
    pub(in crate::app) fn open_global_config(&mut self) {
        let Some(path) = self.store.config_path.clone() else {
            return;
        };
        if !winc_backend::fs::exists(&path) {
            self.save_config();
        }
        self.open_from_settings(path);
    }

    /// 打开或新建当前项目的 `.winc/config.json`（多根目录时取主目录）。
    ///
    /// 独立设置窗口将请求交由最近活跃的主编辑窗口处理；远端项目在后台线程准备文件，避免阻塞
    /// 界面线程。
    pub(in crate::app) fn open_project_config(&mut self) {
        if self.is_settings_window() {
            self.hand_to_editor(crate::winc::EditorRequest::OpenProjectConfig);
            return;
        }
        let Some(root) = self.editor.root().map(Path::to_path_buf) else {
            self.flash(t!("settings-open-project-config-no-folder"));
            return;
        };
        self.close_settings();
        let path = winc_config::project_config_path(&root);
        if winc_backend::is_remote(&path) {
            if let Some(at) = winc_backend::locate(&path)
                && !winc_backend::remote::is_connected(&at.target)
            {
                self.notify(
                    NoticeKind::Error,
                    t!("workspace-remote-lost", host = at.target.display_name()),
                );
                return;
            }
            if let Some(proxy) = self.link.proxy.clone() {
                let _ = std::thread::Builder::new()
                    .name("winc-project-config".into())
                    .spawn(move || {
                        let result = prepare_project_config(&path).map_err(|e| e.to_string());
                        let _ = proxy
                            .send_event(crate::app::UserEvent::ProjectConfigReady(path, result));
                    });
                return;
            }
        }
        let result = prepare_project_config(&path).map_err(|e| e.to_string());
        self.project_config_ready(path, result);
    }

    /// 项目配置文件准备完成后在编辑器中打开；新建的 `{}` 文件把光标放在两个括号之间。
    pub(in crate::app) fn project_config_ready(
        &mut self,
        path: PathBuf,
        result: Result<bool, String>,
    ) {
        match result {
            Ok(created) => {
                self.open_path_then(&path, move |app| {
                    if created {
                        app.jump_to(0, 1, 0);
                    }
                });
            }
            Err(error) => {
                self.notify(
                    NoticeKind::Error,
                    t!("settings-open-project-config-failed", error = error),
                );
            }
        }
    }

    /// 同步设置页依赖运行态的动态列表（如已信任 Git 仓库），并使设置布局缓存失效。
    pub(in crate::app) fn sync_settings_listed(&mut self) {
        self.settings.listed.git_trusted_repos = self
            .state
            .trusted_repos()
            .iter()
            .map(|(path, _)| {
                (
                    winc_editor::display_name(path).into_owned(),
                    path.display().to_string(),
                )
            })
            .collect();
        self.settings.cache = None;
    }

    /// 打开设置；窗口模式下请求打开或聚焦全局单例的独立「设置」窗口，无头测试下在当前窗口内打开浮层。
    pub(crate) fn open_settings(&mut self) {
        self.open_settings_target(crate::winc::SettingsTarget::Default);
    }

    /// 打开设置并定位到 `target`；窗口模式下路由到全局单例独立设置窗口，无头测试下在当前窗口打开。
    pub(crate) fn open_settings_target(&mut self, target: crate::winc::SettingsTarget) {
        if !self.is_settings_window() && self.window.handle.is_some() {
            self.link
                .shared
                .request(crate::winc::Request::OpenSettings(target));
            return;
        }
        self.open_settings_local(target);
    }

    pub(crate) fn set_lsp_settings_context(
        &mut self,
        context: Option<(crate::winc::WindowKey, PathBuf)>,
    ) {
        if self.settings.lsp_context != context {
            self.settings_cancel_field();
            self.settings.lsp_context = context;
            self.settings.cache = None;
            self.settings.error = None;
            self.refresh_host_rows();
            if self.settings.open {
                self.format.formatter.forget_tools();
                self.settings.listed.format.clear();
                self.settings.listed.fix.clear();
                self.settings.tool_plans.restart(self.format_dir());
                self.refresh_format_rows(true);
            }
            self.reset_lsp_settings();
        }
    }

    /// 在本窗口内打开设置（若已打开则直接定位）并切换到 `target` 指定的分类页、设置项或插件页。
    pub(crate) fn open_settings_local(&mut self, target: crate::winc::SettingsTarget) {
        let fresh = !self.settings.open;
        self.open_settings_now();
        match target {
            crate::winc::SettingsTarget::Default if fresh => {
                self.restore_settings_view();
            }
            crate::winc::SettingsTarget::Default => {}
            crate::winc::SettingsTarget::Page(page) => {
                self.settings_show_page(page);
            }
            crate::winc::SettingsTarget::Setting(setting) => {
                self.settings_show_page(setting.page());
                self.settings.selected = setting;
                self.settings.keyboard = true;
                self.settings_scroll_into_view();
            }
            crate::winc::SettingsTarget::Plugin(index) => {
                self.open_plugin_settings_local(index);
            }
            crate::winc::SettingsTarget::Marketplace(query) => {
                self.settings_show_page(SettingsPage::Plugins);
                self.search_community_plugins(&query);
            }
            crate::winc::SettingsTarget::Shortcut(row) => {
                self.settings_show_page(SettingsPage::Keys);
                self.set_recording(false);
                self.settings.keys_query.set_text("");
                self.settings.keys_recorded = false;
                self.settings.scroll = 0.0;
                self.start_key_edit(row, true);
            }
        }
        self.request_redraw();
    }

    /// 在当前窗口中初始化并打开设置。
    fn open_settings_now(&mut self) {
        if self.settings.open {
            return;
        }

        // 先关闭其他浮层和菜单：设置浮层位于最上层，不与它们同时显示。
        if self.overlays.picker.open {
            self.close_picker();
        }
        self.close_form_dialog();
        self.finish_name_input();

        self.settings.open = true;
        self.sync_settings_listed();
        self.settings.custom_commit_prompt = !matches!(self.read_commit_prompt(), Ok(None));
        self.settings.motion = if self.is_settings_window() {
            None
        } else {
            self.clock(super::animation::DIALOG_IN)
                .map(|clock| (true, clock))
        };
        self.settings.cache = None;
        self.settings.nav_scroll = 0.0;
        self.settings.scroll = 0.0;
        self.settings.plugin_page = None;
        self.settings.plugin_list_scroll = None;
        self.settings.selected = Setting::default();
        self.settings.logo_played = false;
        self.settings.search.set_text("");
        self.settings.plugin_query.set_text("");
        self.settings.keys_query.set_text("");
        self.settings.keys_recorded = false;
        self.settings.before_search = None;
        self.settings.error = self.broken_font(self.settings.selected.page());
        self.settings.keyboard = false;
        self.settings.hover = None;
        self.settings.listed = Listed::default();
        if self.plugins.is_some() {
            self.refresh_plugin_details();
        }
        if self.plugins_enabled() {
            self.refresh_community_view();
        }
        self.refresh_debug_rows();
        self.refresh_vim_key_rows();
        self.refresh_ai_header_rows();
        self.refresh_host_rows();
        // 每次打开设置重新检查项目中的文件和工具的安装情况，新增的配置、新安装的工具随之列出。
        self.format.formatter.forget_tools();
        self.settings.tool_plans.restart(self.format_dir());
        self.refresh_format_rows(true);
        self.reset_lsp_settings();
        self.settings.integration = crate::shell_integration::read();
        self.refresh_changed_settings();
        // 列出字体要读取字体文件，先在后台读好，打开字体菜单时不必等待；「默认 Shell」菜单中的
        // shell 同样在后台检测。
        std::thread::spawn(cpui_render::installed_fonts);
        self.detect_terminal_shells();
        // 能否找到工具取决于用户 shell 中的 `PATH`，因此在后台获取该环境，取到之后再补上提醒。
        if let Some(proxy) = self.link.proxy.clone() {
            self.format.formatter.prepare(move || {
                let _ = proxy.send_event(UserEvent::FormatterReady);
            });
        }
        self.set_focus(Focus::Settings);
        self.set_hover(Hover::None);
        self.request_redraw();
    }

    /// 关闭设置浮层。
    ///
    /// 正在编辑的字体名按 `Esc` 处理：没有按回车确认就不生效。
    pub(crate) fn close_settings(&mut self) {
        if !self.settings.open {
            return;
        }

        self.remember_settings_view();
        self.settings_cancel_field();
        self.cancel_key_edit();
        let _ = self.exit_settings_agent_subpage();
        if self.settings_dragging() {
            self.pointer.drag = Drag::None;
        }
        self.settings.plugin_md_layout = None;
        if self.is_settings_window() {
            self.set_recording(false);
            self.ime.field_preedit.clear();
            self.remember_window();
            self.hide_window();
            return;
        }
        self.settings.open = false;
        if std::mem::take(&mut self.settings.new_terminal_hint) {
            let message = t!("terminal-git-editor-new-only");
            self.notify_with(NoticeKind::Info, message, NoticeAction::NewTerminal);
        }
        self.pointer.settings_plugin_pressed = None;
        self.settings.theme_preview = None;
        self.settings.replace_theme = None;
        self.settings.theme_sources.clear();
        self.settings.theme_read = None;
        self.settings.listed.theme_import = None;
        if matches!(
            self.settings.selected,
            Setting::ThemePreview
                | Setting::SaveTheme
                | Setting::ReplaceTheme
                | Setting::CancelTheme
        ) {
            self.settings.selected = Setting::ImportTheme;
        }
        self.settings.motion = self
            .clock(super::animation::DIALOG_OUT)
            .map(|clock| (false, clock));
        self.settings.cache = None;
        self.settings.scroll_base = None;
        self.settings.scrolled_at = None;
        self.settings.mode_slide = None;
        self.settings.switch_slide = None;
        self.settings.error = None;
        self.settings.hover = None;
        self.settings.logo = None;
        self.ime.field_preedit.clear();

        self.set_recording(false);
        if matches!(
            self.focus,
            Focus::Settings
                | Focus::Setting
                | Focus::KeySearch
                | Focus::SettingsSearch
                | Focus::PluginSearch
        ) {
            self.set_focus(Focus::Editor);
        }

        self.request_redraw();
    }

    /// 返回当前设置界面应当记住的分类页与滚动位置：不记录搜索词、插件详情页或快捷键搜索等临时状态。
    pub(crate) fn settings_view_snapshot(&self) -> winc_config::SettingsView {
        let nav_scroll = self.settings.nav_scroll.max(0.0);
        if self.settings_searching() {
            let page = self
                .settings
                .before_search
                .map_or(SettingsPage::General, |(before, _)| before.page());
            return winc_config::SettingsView {
                page: page.key().to_owned(),
                scroll: 0.0,
                nav_scroll,
            };
        }
        if self.settings.plugin_page.is_some() {
            return winc_config::SettingsView {
                page: SettingsPage::Plugins.key().to_owned(),
                scroll: self.settings.plugin_list_scroll.unwrap_or(0.0).max(0.0),
                nav_scroll,
            };
        }
        let page = self.settings.selected.page();
        let keys_filtering =
            page == SettingsPage::Keys && !self.settings.keys_query.text().trim().is_empty();
        let scroll = if keys_filtering {
            0.0
        } else {
            self.settings.scroll.max(0.0)
        };
        winc_config::SettingsView {
            page: page.key().to_owned(),
            scroll,
            nav_scroll,
        }
    }

    /// 记住当前设置的分类页与滚动位置并写入状态文件。
    fn remember_settings_view(&mut self) {
        let view = self.settings_view_snapshot();
        self.update_state(move |state| {
            state.settings_view = Some(view);
        });
    }

    /// 普通打开设置时恢复上次关闭前停留的分类页与滚动位置；若该分类因模块关闭已不可见则保持通用页。
    fn restore_settings_view(&mut self) {
        let Some(view) = self.state.settings_view.clone() else {
            return;
        };
        let Some(page) = SettingsPage::from_key(&view.page) else {
            return;
        };
        if !SettingsPage::listed(self.settings_modules()).any(|listed| listed == page) {
            return;
        }
        self.settings_show_page(page);
        self.settings.nav_scroll = view.nav_scroll.max(0.0);
        self.settings.scroll = view.scroll.max(0.0);
        self.settings_nav_into_view();
    }

    /// 把配置中修改过的项写回配置文件，再改用文件中的配置，使程序运行期间手动修改的项生效。
    ///
    /// 写入失败时提示原因，不影响继续使用，下次写回时再写入这些项。服务器命令与磁盘上的修改冲突
    /// 时放弃对命令的修改，改用文件中的命令，主机的命令冲突时改用文件中的整个主机表，其他项不受
    /// 影响。原文件无法解析或含有注释时，先把原文件另存为一个副本再写入（写出的文件不保留注释），
    /// 并提示副本的位置。版本号（`config_rev`）加一，应用层据此把新配置发给其他窗口。
    pub(super) fn save_config(&mut self) {
        self.store.config_rev += 1;
        // `:set` 的改动只在本次运行中生效：写入时换回配置文件中的值。
        self.vim_swap_options();
        self.write_config();
        self.vim_swap_options();
        self.refresh_language_defaults();
        crate::app::remote::hosts::install(&self.config);
        if self.settings.open {
            self.refresh_changed_settings();
        }
    }

    pub(super) fn apply_saved_config(&mut self, config: Config) {
        self.store.saved_config = config.clone();
        // `:set` 的改动不写进配置文件：比较时换回配置文件中的值，读入之后照样保留。
        self.vim_swap_options();
        if config != self.config {
            self.store.config_rev += 1;
            // Vim 模式随之关闭时 `:set` 的改动不再保留。
            if config.vim_enabled != Some(true) {
                self.vim_sync_kept(Default::default());
            }
            self.adopt_config(config);
        }
        self.vim_swap_options();
    }

    /// 把配置写入配置文件。
    fn write_config(&mut self) {
        let Some(path) = &self.store.config_path else {
            return;
        };

        let result = self.config.save_to(path, &self.store.saved_config);
        if let Err(e) = &result
            && let Some(conflict) = winc_config::CommandConflict::of(e)
        {
            let mut config = self.config.clone();
            conflict.discard(&mut config, &mut self.store.saved_config);
            self.adopt_config(config);
        }
        if let Some(config) = self.report_config_write(result) {
            self.store.saved_config = config.clone();
            if config != self.config {
                self.adopt_config(config);
            }
        }
    }

    /// 显示写入结果；只把已经落盘的配置交给调用方使用。
    pub(super) fn report_config_write(
        &mut self,
        result: std::io::Result<winc_config::Saved>,
    ) -> Option<Config> {
        match result {
            Ok(saved) => {
                if let Some(backup) = saved.backup {
                    let path = backup.path.display().to_string();
                    self.notify(
                        NoticeKind::Warning,
                        if backup.comments {
                            t!("settings-config-comments-backed-up", path = path)
                        } else {
                            t!("settings-config-backed-up", path = path)
                        },
                    );
                }
                Some(saved.config)
            }
            Err(e) => {
                let message = t!("settings-config-write-failed", error = e.to_string());
                if self.is_settings_window() {
                    self.show_settings_error(&message);
                } else {
                    self.notify(NoticeKind::Error, message);
                }
                None
            }
        }
    }
}

/// 配置与状态文件的写回：文件的路径、配置文件当前的内容和配置的版本号。
pub(crate) struct Store {
    /// 用户配置和当前工作区各配置文件最近一次读到的问题。
    pub(in crate::app) problems: Vec<winc_config::ConfigProblem>,
    /// 本窗口可用的语言的 id，包括插件提供的。插件尚未加载时为 `None`。
    pub(in crate::app) languages: Option<Vec<&'static str>>,
    /// 配置文件当前的内容，即上次读入或写出时的配置。
    ///
    /// 写回时只写入 `config` 中与本字段不同的项，
    /// 因此运行期间在配置文件中手动修改的其他项保持不变。
    pub(crate) saved_config: Config,
    /// 配置写回的文件；`None` 时只修改内存中的配置（测试使用，避免改动用户的配置）。
    pub config_path: Option<PathBuf>,
    /// 状态写回的文件；`None` 时只记录在内存中（测试和性能测量使用，避免改动用户的历史）。
    pub state_path: Option<PathBuf>,
    /// 向后台提交过几次状态文件的读写；只采用最后一次送回的状态。
    pub(crate) state_requests: u64,
    /// 配置的版本号：本窗口每写入一次配置文件加 1，应用层据此把新配置发给其他窗口。
    pub(crate) config_rev: u64,
}

/// 确保项目配置文件 `path`（`<项目>/.winc/config.json`）存在：仅在文件明确不存在时创建父目录
/// 并写入 `{}\n`，避免在临时读取错误时误覆写已有配置。返回是否为本次新建。
fn prepare_project_config(path: &Path) -> std::io::Result<bool> {
    match winc_backend::fs::metadata(path) {
        Ok(_) => return Ok(false),
        Err(error) if !winc_backend::fs::is_absent(&error) => return Err(error),
        Err(_) => {}
    }
    if let Some(parent) = path.parent() {
        winc_backend::fs::create_dir_all(parent)?;
    }
    winc_backend::fs::write(path, "{}\n")?;
    Ok(true)
}

/// 在长度 `len` 的选项列表中从 `current` 向左或向右移一格，到两端后停止，不绕回。
fn step_index(current: usize, len: usize, forward: bool) -> usize {
    if forward {
        (current + 1).min(len.saturating_sub(1))
    } else {
        current.saturating_sub(1)
    }
}
