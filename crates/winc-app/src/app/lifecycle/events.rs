//! 事件循环：处理窗口事件和后台送回的事件，并安排下一次唤醒。

mod dispatch;
mod tick;

use winc_config::WindowFrame;

use super::placement::{
    DEFAULT_HEIGHT, DEFAULT_WIDTH, MIN_HEIGHT, MIN_WIDTH, place, place_default, place_settings,
    screens, window_position,
};
use super::*;

impl ApplicationHandler<UserEvent> for App {
    /// 在事件循环结束前保存会话状态；关闭窗口、`⌘Q`、程序坞中的「退出」都经由此处。
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.prepare_exit();
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.handle.is_some() {
            return;
        }

        // 背景图层在创建窗口的同时生成，第一帧绘制时通常已经就绪。窗口大小按上次的估计，
        // 缩放系数按主屏幕的估计，图层的大小允许与实际所需的有出入。
        let expected =
            (self.state.window).map_or((DEFAULT_WIDTH, DEFAULT_HEIGHT), |w| (w.width, w.height));
        let screen = event_loop.primary_monitor();
        let scale = screen.map_or(1.0, |screen| screen.scale_factor() as f32);
        self.request_wallpaper(((expected.0 as f32, expected.1 as f32), scale));

        let (title, saved, frame, width, height, min_w, min_h) = if self.is_settings_window() {
            let zoom = self.zoom();
            let (min_w, min_h) = super::appearance::settings_window_min(zoom);
            let default = (
                (f64::from(winc_theme::SETTINGS_W) * f64::from(zoom)).round(),
                (f64::from(winc_theme::SETTINGS_H) * f64::from(zoom)).round(),
            );
            let saved = self.saved_window_frame();
            let parent = self.opening.parent_bounds.take();
            let screens = screens(event_loop);
            let (placed_frame, placed) =
                place_settings(saved, parent, default, (min_w, min_h), &screens);
            (
                winc_i18n::t!("settings-title").to_owned(),
                saved,
                placed_frame.map(|f| (f, placed.position)),
                placed.width,
                placed.height,
                min_w,
                min_h,
            )
        } else {
            let title =
                (self.window_title()).unwrap_or_else(|| winc_layout::PRODUCT_NAME.to_owned());
            let saved = self.saved_window_frame();
            // 从已有窗口打开的新窗口使用记录的大小（没有记录时使用默认大小），位置相对来源窗口向
            // 右下方偏移。偏移后的位置与记录的位置都按当前显示器校验，不在任何显示器上时由系统决定。
            let cascade = self.opening.cascade.take().map(|(at, scale)| WindowFrame {
                position: Some(at),
                scale,
                ..saved.unwrap_or(WindowFrame {
                    position: None,
                    width: DEFAULT_WIDTH,
                    height: DEFAULT_HEIGHT,
                    scale,
                    maximized: false,
                })
            });
            let frame = cascade.or(saved);
            let screens = screens(event_loop);
            let placed = frame.map_or_else(|| place_default(&screens), |f| place(&f, &screens));
            (
                title,
                saved,
                frame.map(|f| (f, placed.position)),
                placed.width,
                placed.height,
                MIN_WIDTH,
                MIN_HEIGHT,
            )
        };
        // 建窗口之前能定下的外观；X11、Wayland 上总能定下。
        let theme = forced_theme(&self.appearance.theme_choice).or_else(|| self.system_theme());
        let mut attributes = Window::default_attributes()
            .with_title(&title)
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(min_w, min_h))
            .with_theme(theme)
            .with_visible(false);
        if let Some((frame, position)) = frame {
            // Windows 上窗口在遮蔽之后最大化（见下文 `show_cloaked`）。
            attributes = attributes.with_maximized(frame.maximized && cfg!(not(windows)));
            if let Some(at) = position {
                attributes = attributes.with_position(window_position(at, frame.scale));
            }
        }

        // 窗口按钮在顶栏两端的排布：Linux 上跟随桌面的设置（见 `crate::gnome`），其他平台都在右端。
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(controls) = crate::gnome::current() {
            self.window.buttons = controls;
        }

        // 由应用绘制标题栏时不使用系统的边框和标题栏（见 `App::sync_title_bar`）。
        self.sync_title_bar();
        attributes = attributes.with_decorations(!self.window.controls);
        #[cfg(windows)]
        {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            // 图标由构建脚本嵌入可执行文件；窗口类没有默认图标，需要在此处指定。
            // 小图标（ICON_SMALL）与任务栏图标（ICON_BIG）按各自系统尺寸分别加载，避免任务管理器拉伸。
            let small = crate::windows::small_icon_size()
                .and_then(|size| winit::window::Icon::from_resource(1, Some(size)).ok());
            let large = winit::window::Icon::from_resource(1, None).ok();
            if let Some(icon) = small.or_else(|| large.clone()) {
                attributes = attributes.with_window_icon(Some(icon));
            }
            if let Some(icon) = large {
                attributes = attributes.with_taskbar_icon(Some(icon));
            }
            // 文件由窗口自己的放下目标接收（见 `crate::windows::FileDrop`）。
            attributes = attributes.with_drag_and_drop(false);
        }
        // Wayland 的 app_id 和 X11 的 WM_CLASS 取自窗口名称，需与桌面项 `winc.desktop` 一致：
        // 任务栏、停靠栏据此找到图标并归组，窗口规则据此匹配。未设置时 Wayland 不上报 app_id。
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            use winit::platform::startup_notify::WindowAttributesExtStartupNotify;
            use winit::platform::wayland::WindowAttributesExtWayland;
            use winit::platform::x11::ActiveEventLoopExtX11;
            attributes = attributes.with_name("winc", "winc");
            // X11 的停靠栏找不到桌面项（AppImage 不安装桌面项）时显示窗口自身的图标。Wayland 上
            // 图标只由桌面项按 app_id 提供，不设置，也就不必解码。
            if event_loop.is_x11()
                && let Some(icon) = super::window_icon::window_icon()
            {
                attributes = attributes.with_window_icon(Some(icon));
            }
            // 激活令牌：Wayland 上新窗口凭该令牌切换到前台，X11 上凭该令牌结束启动通知。
            if let Some(token) = self.opening.activation.take() {
                attributes = attributes.with_activation_token(token);
            }
        }
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attributes = attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true);
        }

        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                eprintln!("winc: 无法创建窗口：{e}");
                self.give_up_window(event_loop);
                return;
            }
        };

        #[cfg(target_os = "macos")]
        {
            crate::macos::keep_title_bar_drags(&window);
            self.ime.context = crate::macos::hook_text_input(&window, self.link.proxy.clone());
            crate::macos::expose_selection(&window);
        }
        // 命中测试回调须在窗口显示之前安装。窗口遮蔽期间显示并最大化，第一帧在用户看到窗口之前
        // 画好，提交后解除遮蔽（见 `App::redraw`）。
        #[cfg(windows)]
        {
            // 系统设置变化时经窗口自己的代理通知应用，没有代理时不通知。
            let proxy = self.link.proxy.clone();
            let theme_changed = Box::new(move |theme| {
                if let Some(proxy) = &proxy {
                    let _ = proxy.send_event(UserEvent::SystemThemeChanged(theme));
                }
            });
            let proxy = self.link.proxy.clone();
            let new_file = Box::new(move || {
                if let Some(proxy) = &proxy {
                    let _ = proxy.send_event(UserEvent::TitleBarNewFile);
                }
            });
            self.input.touch.window_input = crate::windows::WindowInput::new(
                &window,
                self.window.controls,
                theme_changed,
                new_file,
            );
            self.input.touch.file_drop = (self.link.proxy.clone())
                .and_then(|proxy| crate::windows::FileDrop::attach(&window, proxy));
            // 同时把窗口的圆角偏好设为圆角：标题栏由应用绘制时，系统默认不一定绘制圆角。
            self.window.corners_supported = crate::windows::request_round_corners(&window);
            crate::windows::keep_shadow(&window, self.window.controls);
            let maximized = frame.is_some_and(|(frame, _)| frame.maximized);
            self.window.cloaked = crate::windows::show_cloaked(&window, maximized);
        }

        // 窗口初始即为最大化时无法测量还原后的大小，先使用记录的大小。
        self.window.frame = saved;

        // 测量时窗口透明且鼠标点击穿透，必须在显示之前设置，保证没有任何一帧可见。
        #[cfg(target_os = "macos")]
        if self.frame.bench.silent() {
            crate::macos::make_invisible(&window);
        }

        // macOS 上没有固定主题时，窗口建好后才能查询系统外观。Windows、X11、Wayland 上建窗口之前
        // 就已定下。
        let theme = theme.or_else(|| window.theme()).unwrap_or(Theme::Dark);
        self.palette = self.theme_palette(theme == Theme::Dark);

        let [_, _, terminal] = font_specs(&self.config);

        // 配置中的字体找不到或无法绘制时仍使用默认字体启动，并提示用户；否则手动修改配置时写错
        // 字体名，用户只能看到设置未生效而不知道原因。仅在配置了字体时才解析字体。
        // 列表中的字体逐个检查，提示第一个不可用的；终端字体与编辑区字体相同时不重复提示。
        let missing: Vec<String> = [
            ("editor.font", &self.config.editor_font, true),
            ("ui.font", &self.config.ui_font, true),
            (
                "terminal.font",
                &self.config.terminal_font,
                !terminal.is_empty(),
            ),
            ("markdown.font", &self.config.markdown_font, true),
        ]
        .into_iter()
        .filter(|&(_, _, own)| own)
        .filter_map(|(key, value, _)| {
            let (_, name, _) = unusable_font(value)?;
            Some(winc_i18n::t!(
                "workspace-font-missing-item",
                key = key,
                name = name
            ))
        })
        .collect();

        let fonts = self.frame.fonts.clone();
        let renderer =
            match Renderer::with_font_system(window.clone(), self.palette.frame_bg, fonts) {
                Ok(renderer) => renderer,
                Err(e) => {
                    eprintln!("winc: 无法初始化渲染：{e}");
                    self.give_up_window(event_loop);
                    return;
                }
            };

        #[cfg(test)]
        let renderer = FrameRenderer::unpooled(renderer);
        self.frame.renderer = Some(renderer);
        self.window.handle = Some(window.clone());
        // 同步快捷方式的 `System.AppUserModel.ID`，并清理旧版自定义图标残留。
        #[cfg(windows)]
        if let Some(dir) = self.store.state_path.as_deref().and_then(Path::parent) {
            crate::windows::sync_shortcut_icon(dir);
        }
        self.start_setup_intro();
        self.note_window_frame();
        self.update_ime_area();
        #[cfg(target_os = "macos")]
        {
            let proxy = self.link.proxy.clone();
            self.link.traffic_lights = crate::macos::TrafficLights::new(
                &window,
                // 这三个按钮在卡片顶部的顶栏里垂直居中：顶栏上方有 `ISLAND_MARGIN` 的留白，
                // 按钮按高度为留白两倍加顶栏高度的区域居中。
                f64::from(2.0 * winc_theme::ISLAND_MARGIN + winc_theme::TOP_BAR),
                f64::from(winc_theme::TRAFFIC_LIGHT_LEFT),
                move || {
                    if let Some(proxy) = &proxy {
                        let _ = proxy.send_event(UserEvent::TrafficLightsMoved);
                    }
                },
            );
        }
        self.sync_zoom();
        self.sync_window_corners();
        self.place_traffic_lights();
        // 在窗口显示后询问：提示框依附于窗口。
        #[cfg(target_os = "macos")]
        if let Some(proxy) = &self.link.proxy {
            let _ = proxy.send_event(UserEvent::OfferMoveToApplications);
        }
        self.install_system_hooks();
        // 启动时恢复的目录在事件循环创建之前打开，此时才能开始监视、读取运行配置和恢复终端、
        // 辅助栏、侧栏。
        self.refresh_exclude();
        self.watch_folder();
        self.watch_extra_folders();
        self.load_run_configs_for_window();
        self.restore_terminal_for_window();
        self.restore_aux_for_window();
        self.restore_sidebar_for_window();
        self.restore_agent_for_window();

        // 开启「保存时格式化」时，启动后在后台预先读取用户 shell 的环境，避免第一次 `⌘S` 时等待；
        // 读取耗时取决于用户 shell 初始化脚本的速度。测量时不读取，避免干扰启动测量。
        if self.config.format_on_save == Some(true) && !self.frame.bench.silent() {
            self.format.formatter.prepare(|| {});
        }

        if self.editor.active.is_none()
            && self.editor.workspace.is_some()
            && self.panels.sidebar.visible
            && !self.agent_workspace_mode()
        {
            self.set_focus(Focus::Tree);
        }

        self.announce_readonly();

        if !missing.is_empty() {
            let fonts = missing.join(winc_i18n::t!("workspace-list-separator"));
            let message = match winc_keymap::shortcut(winc_keymap::Action::Settings) {
                Some(key) => winc_i18n::t!("workspace-font-missing-key", fonts = fonts, key = key),
                None => winc_i18n::t!("workspace-font-missing", fonts = fonts),
            };
            eprintln!("winc: {message}");
            self.notify(NoticeKind::Warning, message);
        }

        self.relayout();
        // 恢复的视口可以不包含光标；命令行指定的位置由首帧的 run_when_loaded 定位。
        self.clamp_scroll();

        // 先在尚未显示（Windows 上为遮蔽）的窗口上绘制第一帧，再显示窗口，避免出现一帧白屏。
        self.redraw();
        #[cfg(windows)]
        self.sync_window_input();

        #[cfg(target_os = "macos")]
        if self.frame.bench.silent() {
            // 测量时窗口显示但不抢占焦点（窗口已设为透明）。
            crate::macos::show_without_focus(&window);
        } else {
            window.set_visible(true);
        }
        #[cfg(not(target_os = "macos"))]
        window.set_visible(true);
        // X11 上有的窗口管理器忽略窗口显示之前的最大化请求，显示之后再请求一次。
        #[cfg(all(unix, not(target_os = "macos")))]
        if frame.is_some_and(|(frame, _)| frame.maximized) {
            window.set_maximized(true);
        }
        if std::mem::take(&mut self.opening.fullscreen) {
            self.enter_fullscreen();
        }

        // 显示链接绑定窗口所在的屏幕，因此在窗口显示之后才创建。
        #[cfg(target_os = "macos")]
        {
            let redraw = window.clone();
            self.frame.display_link =
                crate::macos::DisplayLink::new(&window, move || redraw.request_redraw());
        }
        #[cfg(windows)]
        {
            let shown = window.clone();
            let redraw = window.clone();
            self.frame.display_link = crate::windows::DisplayLink::new(
                move || super::window::frame_interval(&shown),
                move || {
                    redraw.request_redraw();
                },
            );
        }

        window.request_redraw();
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        self.handle_event(event);
        self.finish_input_event();
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        self.handle_window_event(event);
        self.finish_input_event();
    }
}

impl App {
    /// 事件处理完后更新焦点及输入法上下文，供下一次按键查询。
    fn finish_input_event(&mut self) {
        self.settle_focus();
        #[cfg(target_os = "macos")]
        self.update_input_context();
    }

    /// 处理窗口事件 `event`。
    fn handle_window_event(&mut self, event: WindowEvent) {
        if matches!(
            event,
            WindowEvent::KeyboardInput { .. }
                | WindowEvent::Ime(_)
                | WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                }
        ) {
            self.notice_focus_from_input();
        }
        // 本事件返回后 winit 按指定的大小调整窗口，大小须在此指定。
        #[cfg(windows)]
        if let WindowEvent::ScaleFactorChanged {
            scale_factor,
            inner_size_writer,
        } = &event
        {
            self.rescale_window(*scale_factor, inner_size_writer.clone());
        }
        match event {
            WindowEvent::CloseRequested => self.request_close_window(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Moved(_) => {
                // 窗口移动后，此前的按下不再参与顶栏双击的判定。触摸拖动窗口时系统接管输入，
                // 抬手事件可能不再送达，因此在此结束触摸。
                self.pointer.title_click = None;
                self.cancel_touch();
                self.window_frame_changed();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.cancel_touch();
                self.window_frame_changed();
                #[cfg(windows)]
                let restoring = self.window.minimized && matches!(event, WindowEvent::Resized(_));
                // 最小化时尺寸为 0：保留此前的排版，还原时按实际尺寸重新排版。
                if self.note_minimized() {
                    return;
                }
                // 缩放比例改变时窗口的大小仍是原来的，winit 随后设定新的大小并发出 `Resized`，等到
                // 两者一致时再排版。最大化和全屏的窗口大小不变，没有随后的 `Resized`。
                #[cfg(windows)]
                if matches!(event, WindowEvent::ScaleFactorChanged { .. })
                    && self.window.handle.as_ref().is_some_and(|window| {
                        !window.is_maximized() && window.fullscreen().is_none()
                    })
                {
                    return;
                }
                // 按过小的尺寸画出的一帧会在新的大小生效前被系统拉伸到整个窗口，等新的大小再画。
                #[cfg(windows)]
                if restoring && self.ensure_restored_size() {
                    return;
                }
                let prev_w = self.layout.window.w;
                let rescaled = self.frame.renderer.as_mut().is_some_and(|renderer| {
                    let before = renderer.scale();
                    renderer.resize();
                    renderer.scale() != before
                });
                if rescaled {
                    self.measure_fonts();
                }
                let next_w = self
                    .frame
                    .renderer
                    .as_ref()
                    .map_or(prev_w, |renderer| renderer.logical_size().0);
                self.note_window_resize(prev_w, next_w, Instant::now());
                self.sync_fullscreen();
                self.sync_window_corners();

                // 先摆放窗口控制按钮，布局按其本次的位置计算。
                self.place_traffic_lights();
                self.relayout();
                self.clamp_scroll();
                // 缩放时窗口大小每改变一帧，winit 同步发出该事件，新的窗口大小随这一帧的 Core
                // Animation 事务提交。在此同步绘制，新画面在同一事务中提交；只标记待重绘则绘制推迟
                // 到之后的事件循环，其间显示固定在左上角的上一帧画面。
                self.request_redraw();
                // Wayland 上改由随后的 `RedrawRequested` 绘制：它在合成器发出帧回调之后才送达，
                // 窗口被遮挡时不会在这里等合成器释放缓冲。
                if !self.waits_for_callback() {
                    self.redraw();
                }
            }
            WindowEvent::ThemeChanged(theme) => self.system_theme_changed(theme),
            WindowEvent::Focused(focused) => {
                // 窗口在文件对话框打开期间被激活（任务栏、Alt+Tab）：对话框回到前台。
                #[cfg(windows)]
                if focused && let Some(window) = &self.window.handle {
                    crate::windows::raise_file_dialog(window);
                }
                #[cfg(all(unix, not(target_os = "macos")))]
                if let Some(window) = &self.window.handle {
                    crate::x11::xim::focus(window, focused);
                }
                // winit 0.30 在 macOS 上可能先送达 `Focused(true)`，再送达创建窗口时排队的
                // `Focused(false)`，此后直到再次切换应用才有 `Focused(true)`：以窗口当前是否为
                // 键盘窗口为准。
                #[cfg(target_os = "macos")]
                let focused = self
                    .window
                    .handle
                    .as_ref()
                    .map_or(focused, |w| w.has_focus());
                self.focus_changed(focused);
            }
            // 窗口被完全遮挡、最小化或移到其他桌面时同样视为后台，恢复时按焦点状态处理。
            // 完全不可见时不绘制，并将呈现缓冲标记为可清除（打开多个窗口时只有可见窗口占用缓冲）；
            // 重新可见时立即重绘一帧。测量时窗口透明，系统将其视为不可见，此时仍然绘制。
            WindowEvent::Occluded(occluded) => {
                if occluded {
                    self.cancel_touch();
                }
                self.update_foreground(!occluded && self.window.focused);
                self.set_occluded(occluded);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers_changed(modifiers.state());
                let pressed = winit::keyboard::ModifiersKeyState::Pressed;
                self.pointer.option_side = (
                    modifiers.lalt_state() == pressed,
                    modifiers.ralt_state() == pressed,
                );
                if self.terminal.primary.open
                    || self.terminal.other.open
                    || self.terminal_in_editor()
                {
                    self.update_terminal_link();
                }
                self.update_text_link();
                self.text_drag_modifiers_changed();
                // 按住主修饰键时行尾追溯标注变为链接。
                if matches!(self.pointer.hover, Hover::InlineBlame(_)) {
                    self.update_cursor_icon();
                    self.request_redraw();
                }
                self.tab_switch_modifiers();
                // 拖动文字时按下、松开复制键，指针在移动与复制之间切换。
                if self.text_drop().is_some() {
                    self.update_cursor_icon();
                }
                // 按住 `⌥` 时分支选择器中的「拉取」变为「拉取并变基」，提交按钮变为「提交并推送」。
                if (self.overlays.picker.open && self.picker_has_actions()) || self.commit_shown() {
                    self.request_redraw();
                }
                // 拖动文件树项时按下、松开 `⌥` 在移动与复制之间切换，放置目标和拖动卡片随之更新。
                if self.tree_dragging().is_some() {
                    let (x, y) = self.pointer.mouse;
                    self.drag_tree_item(x, y);
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                #[cfg(all(unix, not(target_os = "macos")))]
                if let Some(window) = self.window.handle.clone() {
                    let forwarded = crate::x11::xim::key(&window, &event, self.pointer.modifiers);
                    self.poll_xim();
                    if forwarded {
                        return;
                    }
                }
                // 以输入法在按键时直接提交的文字（如拼音输入法下的中文标点）代替按键本身的字符。
                #[cfg(target_os = "macos")]
                let event = {
                    let Some((event, modifiers)) = crate::macos::with_inserted_text(event) else {
                        return;
                    };
                    if let Some(state) = modifiers {
                        self.modifiers_changed(state);
                    }
                    event
                };
                self.on_key(&event);
            }
            WindowEvent::Ime(ime) => self.on_ime(ime),
            WindowEvent::Touch(touch) => self.on_touch(touch),
            // 有接触点时指针位置由接触点决定；由触摸提升的鼠标事件不得再次触发点击或改变拖动目标。
            WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
                if self.touch_blocks_mouse() => {}
            // 窗口在光标所在位置被其他窗口遮挡时不响应移动，悬停状态按光标离开处理。
            WindowEvent::CursorMoved { .. } if !self.under_cursor() => self.cursor_left(),
            WindowEvent::CursorMoved { position, .. } => {
                self.frame.frame_log.pointer_moved();
                self.pointer.cursor_inside = true;
                let scale = self
                    .frame
                    .renderer
                    .as_ref()
                    .map_or(1.0, |renderer| renderer.scale());
                self.on_mouse_move(position.x as f32 / scale, position.y as f32 / scale);
            }
            WindowEvent::CursorLeft { .. } => self.cursor_left(),
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button,
                ..
            } => self.on_mouse_down(button),
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button,
                ..
            } => self.on_mouse_up(button),
            WindowEvent::MouseWheel { delta, phase, .. } => self.on_wheel_event(delta, phase),
            WindowEvent::PinchGesture { delta, .. } => self.pinch(delta as f32),
            WindowEvent::HoveredFile(_) => self.hover_file(),
            WindowEvent::HoveredFileCancelled => self.end_file_hover(),
            WindowEvent::DroppedFile(path) => self.drop_file(&path),
            #[cfg(all(unix, not(target_os = "macos")))]
            WindowEvent::ActivationTokenDone { serial, token } => {
                self.activation_token_done(serial, token);
            }
            _ => {}
        }
    }
}
