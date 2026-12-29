//! 【窗口】【生命周期】窗口状态、显示、焦点与系统控件。

mod geometry;
mod layout;
mod paint;
#[cfg(test)]
mod reclaim_tests;

use super::*;

/// 窗口持续不可见（最小化或完全被遮挡）满该时长后，释放可重建的预览位图缓存。
///
/// 60 秒长于常规窗口切换（`Cmd+Tab`），避免切回时闪烁；长时间放后台时释放 PDF、Markdown 图片
/// 与大图缩放等位图缓存。
const UNSEEN_RECLAIM_DELAY: Duration = Duration::from_secs(60);

impl App {
    /// 当前窗口是否是独立的设置窗口。
    pub(crate) fn is_settings_window(&self) -> bool {
        self.window.settings_only
    }

    /// 是否为光标所在位置最上层的窗口。
    ///
    /// 只在 macOS 上查询，见 [`under_cursor`](crate::macos::under_cursor)；其他系统只把鼠标移动
    /// 发给光标下最上层的窗口，恒为是。
    pub(crate) fn under_cursor(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Some(window) = &self.window.handle {
            let log = &self.frame.frame_log;
            return log.time_query(|| crate::macos::under_cursor(window));
        }
        true
    }

    /// 是否认为光标位于窗口内：收到过鼠标移动，且此后没有按光标离开处理。
    pub(crate) fn cursor_inside(&self) -> bool {
        self.pointer.cursor_inside
    }

    /// 处理光标离开窗口：清除悬停状态，并解除标签宽度的锁定。
    pub(crate) fn cursor_left(&mut self) {
        self.leave_commit_drag();
        self.pointer.cursor_inside = false;
        if self.settings.hover.take().is_some() {
            self.request_redraw();
        }
        self.dismiss_pointer_hover();
        self.overlays.tooltip.lsp_dismissed = false;
        if self.tabs.width_lock.take().is_some() || self.preview.markdown.drag.clear_hover() {
            self.request_redraw();
        }
        self.set_hover(Hover::None);
    }

    /// 处理双击顶栏空白处。
    ///
    /// macOS 上执行系统偏好中的标题栏双击动作（缩放或最小化），其他平台切换最大化。
    pub(in crate::app) fn title_bar_double_click(&self) {
        let Some(window) = &self.window.handle else {
            return;
        };

        #[cfg(target_os = "macos")]
        crate::macos::title_bar_double_click(window);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            self.toggle_maximized();
        }
    }

    /// 告诉渲染器窗口是否在前台（有焦点且没有被完全遮住）：转入后台时马上把空闲的呈现缓冲
    /// 标成可清除。
    ///
    /// 测量模式下窗口不激活、完全透明，系统把它当作在后台；仍按前台处理，测得的内存与平时
    /// 使用时可比。
    pub(super) fn update_foreground(&mut self, foreground: bool) {
        if let Some(renderer) = &mut self.frame.renderer {
            renderer.set_foreground(foreground || self.frame.bench.silent());
        }
    }

    /// 设置窗口标题（程序坞和「窗口」菜单中显示的名字）。
    ///
    /// `AppKit` 修改标题时会重排标题栏并把那三个控制按钮恢复到默认位置，因此随后重新摆放
    /// 一次。
    pub(in crate::app) fn set_window_title(&self, title: &str) {
        if let Some(window) = &self.window.handle {
            window.set_title(title);
        }
        self.place_traffic_lights();
    }

    /// 隐藏窗口（macOS 上关闭窗口时）：应用留在程序坞中，点击图标时由 [`App::show_window`]
    /// 重新显示。
    ///
    /// 全屏的窗口不直接隐藏，否则留下黑色的全屏空间：还有别的窗口时它随后被关掉，由系统退出
    /// 全屏；否则先退出全屏，完成后再隐藏（[`App::finish_hiding`]）。
    pub(in crate::app) fn hide_window(&mut self) {
        self.window.hidden = true;
        // 隐藏后窗口可能随即移除，不再收到失去焦点的事件。
        #[cfg(target_os = "macos")]
        self.withdraw_selection();
        #[cfg(target_os = "macos")]
        if let Some(window) = (self.window.handle.as_ref()).filter(|w| w.fullscreen().is_some())
            && (self.link.shared.others() || self.link.traffic_lights.is_some())
        {
            if !self.link.shared.others() {
                window.set_fullscreen(None);
                self.window.hide_after_fullscreen = true;
            }
            return;
        }
        if let Some(window) = &self.window.handle {
            #[cfg(all(unix, not(target_os = "macos")))]
            crate::x11::xim::close(window);
            window.set_visible(false);
        }
    }

    /// 关闭时开始的退出全屏已经完成：隐藏窗口（见 [`App::hide_window`]）。
    #[cfg(target_os = "macos")]
    pub(in crate::app) fn finish_hiding(&mut self) {
        let windowed =
            (self.link.traffic_lights.as_ref()).is_none_or(crate::macos::TrafficLights::windowed);
        if !self.window.hide_after_fullscreen || !windowed {
            return;
        }
        self.window.hide_after_fullscreen = false;
        if self.window.hidden
            && let Some(window) = &self.window.handle
        {
            window.set_visible(false);
        }
    }

    /// 打开 `targets` 里的文件（目录跳过：已经是本窗口的目录），`文件:行:列` 跳到该位置，再把
    /// 窗口切到前台。
    pub(crate) fn open_files(&mut self, targets: &[crate::cli::Target]) {
        self.open_files_for_caller(targets, None);
    }

    /// 转交的 `--wait` 请求按实际打开的标签等待，同一文件可能同时有文本标签和插件页面。
    pub(crate) fn open_files_for_caller(
        &mut self,
        targets: &[crate::cli::Target],
        answer: Option<std::sync::mpsc::Sender<bool>>,
    ) {
        let mut ids = Vec::new();
        if self.window.hidden && !self.store.problems.is_empty() {
            self.refresh_config_notice(true);
        }
        for target in targets {
            if self.is_folder(&target.path) {
                continue;
            }
            // 项目文件：窗口已按其第一个目录选定，此处载入项目。
            if crate::app::workspace::project::is_project(&target.path) {
                self.open_folder(&target.path);
                continue;
            }
            self.open_path_or_new(&target.path, target.pos);
            if answer.is_some()
                && let Some(doc) = self.editor.active()
            {
                ids.push(doc.id);
            }
        }
        if let Some(answer) = answer {
            self.wait_for_tabs(ids, answer);
        }
        self.raise();
    }

    /// 窗口是否完全不可见（见 `occluded`、`minimized`）；测量时为假：窗口透明，系统将其视为
    /// 不可见，但仍需绘制。
    pub(in crate::app) fn unseen(&self) -> bool {
        (self.window.occluded || self.window.minimized) && !self.frame.bench.silent()
    }

    /// 窗口尺寸变化后记录窗口是否最小化（见 `WindowState::minimized`），返回是否最小化。
    ///
    /// 最小化时暂停显示链接：Windows 上显示链接仍随合成器的刷新回调，最小化期间不绘制，没有
    /// 一帧会将其暂停。
    pub(super) fn note_minimized(&mut self) -> bool {
        // Windows 上最小化的窗口内容区可能不为 0，按系统报告的状态判断。
        self.window.minimized = self.window.handle.as_ref().is_some_and(|window| {
            let size = window.inner_size();
            size.width == 0
                || size.height == 0
                || (cfg!(windows) && window.is_minimized() == Some(true))
        });
        #[cfg(any(target_os = "macos", windows))]
        if self.window.minimized
            && let Some(link) = &mut self.frame.display_link
        {
            link.set_running(false);
        }
        self.sync_unseen_reclaim();
        self.window.minimized
    }

    /// 窗口变得完全看不见或又看得见（`WindowEvent::Occluded`）。
    pub(super) fn set_occluded(&mut self, occluded: bool) {
        self.window.occluded = occluded;
        if occluded {
            self.frame.after_paint = None;
        }
        let unseen = self.unseen();
        if let Some(renderer) = &mut self.frame.renderer {
            renderer.set_occluded(unseen);
        }
        self.sync_unseen_reclaim();
        if !occluded {
            self.request_redraw();
        }
    }

    /// 各窗格是否存在可释放的预览位图缓存。
    fn has_reclaimable_preview_bitmaps(&self) -> bool {
        self.preview.has_reclaimable_bitmaps()
            || self
                .parked_previews()
                .any(crate::app::preview::PanePreview::has_reclaimable_bitmaps)
    }

    /// 根据当前可见性更新后台位图回收的计时状态：进入不可见且存在可回收位图时开始计时，恢复可见时取消。
    fn sync_unseen_reclaim(&mut self) {
        if self.unseen() {
            if matches!(self.window.unseen_reclaim, UnseenReclaim::Visible)
                && self.has_reclaimable_preview_bitmaps()
            {
                self.window.unseen_reclaim =
                    UnseenReclaim::Pending(Instant::now() + UNSEEN_RECLAIM_DELAY);
            }
        } else {
            self.window.unseen_reclaim = UnseenReclaim::Visible;
        }
    }

    /// 窗口持续不可见满 [`UNSEEN_RECLAIM_DELAY`] 时释放各窗格的预览位图缓存，返回下一次唤醒时刻。
    pub(super) fn unseen_reclaim_tick(&mut self, now: Instant) -> Option<Instant> {
        let UnseenReclaim::Pending(at) = self.window.unseen_reclaim else {
            return None;
        };
        if !self.unseen() {
            self.window.unseen_reclaim = UnseenReclaim::Visible;
            return None;
        }
        if now < at {
            return Some(at);
        }
        self.window.unseen_reclaim = UnseenReclaim::Reclaimed;
        self.preview.release_bitmaps();
        for preview in self.parked_previews_mut() {
            preview.release_bitmaps();
        }
        None
    }

    /// 本窗口的字体和字形缓存，给之后新开的窗口共用。
    pub(crate) fn fonts(&self) -> FontSystem {
        self.frame.fonts.clone()
    }

    /// 把窗口切到前台：关着的重新显示，最小化的还原。
    ///
    /// Wayland 上应用不能自行切到前台，有激活令牌（见 [`App::set_activation`]）时凭令牌请合成器
    /// 切换；其他情况请系统切换。
    pub(crate) fn raise(&mut self) {
        self.show_window();
        if let Some(window) = &self.window.handle {
            window.set_minimized(false);
            #[cfg(all(unix, not(target_os = "macos")))]
            let activated = (self.opening.activation.take()).is_some_and(|token| {
                if crate::wayland::is_wayland(window) {
                    crate::wayland::activate(window, token)
                } else {
                    crate::x11::activate(window, &token.into_raw())
                }
            });
            #[cfg(not(all(unix, not(target_os = "macos"))))]
            let activated = false;
            if !activated {
                focus_window(window);
            }
        }
        self.request_redraw();
    }

    /// 记下新启动的 winc 交来的激活令牌 `token`（见 [`crate::instance::LaunchTokens`]），在下一次
    /// 建系统窗口或切到前台时使用一次。不使用 X11、Wayland 的平台上忽略。
    pub(crate) fn set_activation(&mut self, token: Option<String>) {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            self.opening.activation = token.map(winit::window::ActivationToken::from_raw);
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let _ = token;
    }

    /// 是否显示状态栏（`statusBar`）。
    pub(crate) fn status_bar_shown(&self) -> bool {
        self.config.status_bar != Some(false)
    }

    /// 返回从本窗口打开的新窗口的位置（外框左上角，物理像素）和本窗口的缩放比例：比本窗口往
    /// 右下错开，形成层叠。
    ///
    /// 本窗口最小化时按最小化之前正常显示的位置（`WindowState::frame`）错开：
    /// 最小化期间系统报告的位置不在屏幕上，Windows 上为 (-32000, -32000)。本窗口隐藏，
    /// 或最小化且没有记下正常显示的位置时返回 `None`，新窗口改用上次关闭窗口时记下的位置。
    pub(crate) fn cascade_from(&self) -> Option<((f64, f64), f64)> {
        let bounds = self.window_bounds()?;
        Some((
            super::placement::cascaded(bounds.position, bounds.scale),
            bounds.scale,
        ))
    }

    /// 返回本窗口的外框范围；用于将独立设置窗口居中显示在来源窗口所在的显示器上。隐藏或无法取得
    /// 有效位置时返回 `None`。
    pub(crate) fn window_bounds(&self) -> Option<super::WindowBounds> {
        let window = self.window.handle.as_ref()?;
        if self.window.hidden {
            return None;
        }
        if window.is_minimized() == Some(true) {
            let frame = self.window.frame?;
            return Some(super::WindowBounds {
                position: frame.position?,
                size: (frame.width * frame.scale, frame.height * frame.scale),
                scale: frame.scale,
            });
        }
        let at = window.outer_position().ok()?;
        let size = window.outer_size();
        Some(super::WindowBounds {
            position: (f64::from(at.x), f64::from(at.y)),
            size: (f64::from(size.width), f64::from(size.height)),
            scale: window.scale_factor(),
        })
    }

    /// 窗口建不起来（系统窗口或渲染器）：还有别的窗口时只放弃这一个（标成关掉，应用层去掉它），
    /// 否则结束。
    pub(super) fn give_up_window(&mut self, event_loop: &ActiveEventLoop) {
        if self.link.shared.others() {
            self.window.handle = None;
            self.window.hidden = true;
        } else {
            event_loop.exit();
        }
    }

    /// 窗口是否最大化。
    pub(crate) fn is_maximized(&self) -> bool {
        self.window
            .handle
            .as_ref()
            .is_some_and(|window| window.is_maximized())
    }

    /// 窗口是否处于全屏；隐藏的窗口不算。
    pub(crate) fn is_fullscreen(&self) -> bool {
        self.window.fullscreen && !self.window.hidden
    }

    /// 按系统窗口更新 [`WindowState::fullscreen`]；进入、退出全屏都会改变窗口大小，在窗口大小
    /// 改变时调用。
    ///
    /// Windows 上窗口从全屏变为非全屏时，进入全屏前取消过的最大化在这里恢复，与退出全屏的途径
    /// 无关。进入全屏前取消最大化引起的大小改变不是这种变化，不恢复。
    pub(in crate::app) fn sync_fullscreen(&mut self) {
        let window = self.window.handle.as_ref();
        let fullscreen = window.is_some_and(|window| window.fullscreen().is_some());
        #[cfg(windows)]
        if self.window.fullscreen
            && !fullscreen
            && std::mem::take(&mut self.window.fullscreen_was_maximized)
            && let Some(window) = window
        {
            window.set_maximized(true);
        }
        self.window.fullscreen = fullscreen;
    }

    /// 让窗口进入全屏；macOS 上窗口独占一个桌面空间。
    pub(crate) fn enter_fullscreen(&mut self) {
        if let Some(window) = &self.window.handle {
            // winit#4756：最大化的无装饰窗口直接全屏时，客户区仍被限制在工作区。
            #[cfg(windows)]
            if window.is_maximized() {
                self.window.fullscreen_was_maximized = true;
                window.set_maximized(false);
            }
            window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
    }

    /// 当前窗口是否支持置顶。winit 在 Wayland 上不实现窗口层级的调整。
    pub(in crate::app) fn can_toggle_always_on_top(&self) -> bool {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

        self.window
            .handle
            .as_ref()
            .and_then(|window| window.window_handle().ok())
            .is_some_and(|handle| !matches!(handle.as_raw(), RawWindowHandle::Wayland(_)))
    }

    /// 切换当前窗口置顶（命令「切换窗口置顶」），其他窗口的层级不变；只在本次运行中有效。
    ///
    /// 置顶不改变界面上的任何内容，因此切换后给出提示。
    pub(in crate::app) fn toggle_always_on_top(&mut self) {
        use winit::window::WindowLevel;

        let Some(window) = &self.window.handle else {
            return;
        };
        let on = !self.window.always_on_top;
        self.window.always_on_top = on;
        window.set_window_level(if on {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        });
        let message = if on {
            winc_i18n::t!("window-always-on-top-on")
        } else {
            winc_i18n::t!("window-always-on-top-off")
        };
        self.notify(NoticeKind::Info, message);
    }

    /// 进入或退出全屏（命令「切换全屏」）。
    ///
    /// macOS 上「窗口」菜单的「进入全屏幕」（`⌃⌘F`）先于键位表收到按键，由 `AppKit` 切换，
    /// 不经过这里；命令面板和自定义的快捷键经过这里。
    pub(in crate::app) fn toggle_fullscreen(&mut self) {
        if self.is_fullscreen() {
            if let Some(window) = &self.window.handle {
                window.set_fullscreen(None);
            }
        } else {
            self.enter_fullscreen();
        }
    }

    /// 重新显示隐藏的窗口，并让它成为前台窗口；窗口没有隐藏时不做任何事。
    ///
    /// 先在隐藏的窗口上画好一帧（开始页）再显示，不会先显示关闭前的画面。
    pub(in crate::app) fn show_window(&mut self) {
        if !self.window.hidden {
            return;
        }
        self.window.hidden = false;
        self.code_subscriptions();
        #[cfg(target_os = "macos")]
        {
            self.window.hide_after_fullscreen = false;
        }
        // 关着时系统当它看不见；显示之前先画好一帧，不等 `Occluded(false)`。
        self.set_occluded(false);
        self.ensure_open_terminal_tab();
        self.relayout();
        self.request_redraw();
        self.redraw();
        if let Some(window) = &self.window.handle {
            window.set_visible(true);
            focus_window(window);
        }
    }

    /// 把窗口左上角的三个控制按钮放进顶栏并垂直居中（见 `crate::macos::TrafficLights`），
    /// 并按它们的实际位置调整右侧按钮的布局。
    ///
    /// 切换窗口外观、修改标题或改变窗口大小后 `AppKit` 会把它们恢复到默认位置，因此需要再次
    /// 摆放。
    pub(super) fn place_traffic_lights(&self) {
        #[cfg(target_os = "macos")]
        if let (Some(window), Some(lights)) = (&self.window.handle, &self.link.traffic_lights)
            && lights.place()
        {
            // 每次重绘都会重新计算布局。
            window.request_redraw();
        }
    }
}

/// 返回窗口所在显示器相邻两帧的间隔。
///
/// 查询不到刷新率，或刷新率低于 30 Hz 时按 60 Hz 计算。
pub(in crate::app) fn frame_interval(window: &Window) -> Duration {
    let millihertz = window
        .current_monitor()
        .and_then(|m| m.refresh_rate_millihertz())
        .filter(|&mhz| mhz >= 30_000)
        .unwrap_or(60_000);
    Duration::from_micros(1_000_000_000 / u64::from(millihertz))
}

/// 请系统把窗口 `window` 切到前台。
///
/// Windows 上不使用 `Window::focus_window`：该方法先模拟按下 Alt 键，会使其他进程转让来的前台
/// 权限失效（见 `crate::windows::focus_window`）。
fn focus_window(window: &Window) {
    #[cfg(windows)]
    crate::windows::focus_window(window);
    #[cfg(not(windows))]
    window.focus_window();
}

/// 窗口持续不可见时的预览位图回收状态。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum UnseenReclaim {
    /// 窗口可见，不计时。
    #[default]
    Visible,
    /// 已进入不可见状态，到达该时刻后释放预览位图缓存。
    Pending(Instant),
    /// 本次不可见期间已释放过，恢复可见前不再重复计时。
    Reclaimed,
}

/// 系统窗口及其状态：窗口句柄、是否有焦点、是否隐藏、是否由应用绘制窗口按钮、保存的位置。
pub struct WindowState {
    pub(in crate::app) handle: Option<Arc<Window>>,
    /// 是否由应用绘制标题栏和窗口按钮（见 `lifecycle::title_bar`）。
    pub(crate) controls: bool,
    /// 顶栏两端窗口按钮的排布：各按钮在哪一端、按什么顺序（见 `WindowControls`）。
    ///
    /// 建窗口时按桌面的设置确定（Linux 上见 `crate::gnome`），设置变化时更新。
    pub(in crate::app) buttons: WindowControls,
    pub(crate) focused: bool,
    /// 窗口失去过焦点，现场等待记录（见 `Winc::record_windows`）。
    pub(crate) session_due: bool,
    /// 窗口是否已关闭（隐藏）而应用仍在运行。
    ///
    /// macOS 上关闭窗口不退出应用，点击程序坞中的图标时重新显示窗口。
    pub(crate) hidden: bool,
    /// 当前窗口是否仅用于承载独立「设置」界面。
    pub(crate) settings_only: bool,
    /// 窗口正常显示（未最大化、全屏或最小化）时的大小和位置，关闭时记录。
    ///
    /// 最小化期间不更新；从最小化的窗口打开新窗口时按该位置错开（见 `App::cascade_from`）。
    pub(crate) frame: Option<winc_config::WindowFrame>,
    /// 下一次记录 `frame` 的时刻（见 `App::window_frame_tick`）；没有待记录的变化时为 `None`。
    pub(in crate::app) frame_due: Option<Instant>,
    /// 窗口宽度变化后，较大文件重新自动换行的时刻（见 `App::window_resize_tick`）。
    pub(in crate::app) resize_due: Option<Instant>,
    /// 最近一次已写入状态文件的（目录键，窗口位置与最大化状态），避免未变化时重复写盘。
    pub(in crate::app) persisted_frame: Option<(Option<PathBuf>, winc_config::WindowFrame)>,
    /// 窗口是否完全不可见（被遮挡、最小化或位于其他桌面）；不可见时不绘制，窗口画面标记为可清除。
    pub(in crate::app) occluded: bool,
    /// 窗口是否因最小化而尺寸为 0：Windows 上最小化时如此，且不发出 `WindowEvent::Occluded`。
    /// 为真时同样不绘制，也不按 0 尺寸重新排版：按 0 尺寸排版的一帧会改变各区域的滚动位置。
    pub(in crate::app) minimized: bool,
    /// 窗口持续不可见时的预览位图回收状态（见 [`App::unseen_reclaim_tick`]）。
    pub(in crate::app) unseen_reclaim: UnseenReclaim,
    /// 关闭时窗口处于全屏：退出全屏完成后再隐藏（见 `App::hide_window`）。
    #[cfg(target_os = "macos")]
    pub(in crate::app) hide_after_fullscreen: bool,
    /// 已公开给辅助功能接口的选区（见 `App::publish_selection`）；尚未公开或已撤下时为 `None`。
    #[cfg(target_os = "macos")]
    pub(in crate::app) published: Option<crate::app::selected::Picked>,
    /// 最近一次写入 PRIMARY 选区的选区（见 `App::share_primary_selection`）；尚未写入时为 `None`。
    #[cfg(target_os = "linux")]
    pub(in crate::app) primary: Option<crate::app::selected::Picked>,
    /// 当前正在显示的桌面门户文件对话框（见 `App::pick`）：防重入并保持 Wayland 导出标识存活。
    #[cfg(all(unix, not(target_os = "macos")))]
    pub(in crate::app) file_dialog: Option<crate::portal::ParentWindow>,
    /// 窗口是否仍处于启动时的遮蔽状态（见 `crate::windows::show_cloaked`）；第一帧提交后解除。
    #[cfg(windows)]
    pub(in crate::app) cloaked: bool,
    /// 窗口是否全屏，窗口大小改变时更新（见 `App::sync_fullscreen`）。全屏时应用绘制的标题栏
    /// 不显示窗口按钮，也不能拖动窗口或改变窗口大小。
    pub(in crate::app) fullscreen: bool,
    /// 为进入全屏临时还原了最大化窗口；退出全屏时取出并清零，以恢复最大化。
    #[cfg(windows)]
    pub(in crate::app) fullscreen_was_maximized: bool,
    /// 窗口是否置顶（见 `App::toggle_always_on_top`）。
    always_on_top: bool,
    /// 系统窗口四角的圆角半径（系统逻辑像素，不含界面缩放；顺序为左上、右上、右下、左下）。
    ///
    /// 由 `App::sync_window_corners` 更新；没有圆角或无法读取时为 0。
    pub(in crate::app) corner_radii: [f32; 4],
    /// 系统是否支持窗口圆角（见 `crate::windows::request_round_corners`），窗口创建时确定。
    #[cfg(windows)]
    pub(in crate::app) corners_supported: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            handle: None,
            controls: false,
            buttons: WindowControls::default(),
            focused: true,
            session_due: false,
            hidden: false,
            settings_only: false,
            frame: None,
            frame_due: None,
            resize_due: None,
            persisted_frame: None,
            occluded: false,
            minimized: false,
            unseen_reclaim: UnseenReclaim::Visible,
            #[cfg(target_os = "macos")]
            hide_after_fullscreen: false,
            #[cfg(target_os = "macos")]
            published: None,
            #[cfg(target_os = "linux")]
            primary: None,
            #[cfg(all(unix, not(target_os = "macos")))]
            file_dialog: None,
            #[cfg(windows)]
            cloaked: false,
            fullscreen: false,
            #[cfg(windows)]
            fullscreen_was_maximized: false,
            always_on_top: false,
            corner_radii: [0.0; 4],
            #[cfg(windows)]
            corners_supported: false,
        }
    }
}
