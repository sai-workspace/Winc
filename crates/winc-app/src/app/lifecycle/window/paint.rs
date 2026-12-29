//! 【窗口】【帧绘制】处理重绘、滚动和性能测量。

use super::*;
use crate::app::scroll::set_scroll_line;

/// 预览滚动测量中每帧滚动的距离（逻辑像素）。
///
/// 取默认字号下约三行的高度：文本的滚动测量每帧滚动三行。
const BENCH_PREVIEW_STEP: f32 = 60.0;

impl App {
    /// 向渲染器声明下一帧的底色矩形（`view::base`），使其随窗口背景色一趟绘制。
    ///
    /// 同时让渲染器的背景图与配置一致（见 `App::sync_wallpaper`）。
    pub(in crate::app) fn declare_base(&mut self, renderer: &mut cpui_render::Renderer) {
        self.caches
            .minimap
            .get_mut()
            .sync_fonts(renderer.font_system().revision());
        self.sync_wallpaper(renderer);
        let (window, scale) = (self.layout.window, renderer.scale());
        if self.settings_reuses_base(window, scale) {
            // 滚动设置页时由保存的快照覆盖整个窗口，无需先填充背景。
            renderer.cover_next_frame(window);
        } else {
            renderer.base_next_frame(&view::base(self));
        }
    }

    /// 绘制一帧之前推进动画、滚动和预览，并重新排版。
    pub(in crate::app) fn prepare_frame(&mut self) {
        self.release_unused_diff_documents();
        self.check_lsp_rename();
        self.track_lsp();
        self.vim_sync();
        self.settle_animations();
        self.advance_wheel_glide();
        self.advance_fling(Instant::now());
        self.continue_drag_scroll();
        self.track_modules();
        self.track_about_logo();
        self.track_lsp_settings();
        self.track_commit_bars();
        self.track_search_rows();
        self.track_words();
        self.track_suggest();
        self.git_follow_active();
        self.relayout();
        self.run_when_loaded();
        self.advance_search();
        self.advance_images();
    }

    /// 按各区域在屏幕上的滚动位置（见 `App::begin_scroll_frame`）用 `renderer` 绘制并提交一帧，
    /// 返回是否画成。
    pub(in crate::app) fn draw_scrolled(&mut self, renderer: &mut FrameRenderer) -> bool {
        let scrolled = self.begin_scroll_frame();
        let damage = std::mem::replace(
            &mut self.frame.incremental.damage,
            crate::app::lifecycle::damage::FrameDamage::Full,
        );
        self.frame.incremental.partial = self.begin_frame_damage(renderer, damage);
        let drawn = renderer.draw(|frame| view::draw(self, frame));
        self.end_frame_damage();
        self.end_scroll_frame(scrolled);
        drawn
    }

    /// 立即同步绘制一帧，不等待下一轮事件循环，画法与平常的一帧相同（见 `App::prepare_frame`）。
    pub(in crate::app) fn paint_now(&mut self) {
        self.prepare_frame();
        if let Some(mut renderer) = self.frame.renderer.take() {
            self.declare_base(&mut renderer);
            self.draw_scrolled(&mut renderer);
            self.frame.renderer = Some(renderer);
        }
    }

    /// 同步绘制是否要改为等合成器的帧回调：Wayland 上合成器还占着窗口的缓冲时，呈现会一直等到
    /// 它释放，而所有窗口共用一个界面线程。收到帧回调后的重绘（`RedrawRequested`）不会遇到这种
    /// 等待。
    pub(in crate::app) fn waits_for_callback(&self) -> bool {
        #[cfg(all(unix, not(target_os = "macos")))]
        if let Some(window) = &self.window.handle {
            return crate::wayland::is_wayland(window);
        }
        false
    }

    /// 先画一帧再执行 `then`：做 `then` 需要这一帧留下的布局和命中区域。
    ///
    /// 需要等帧回调时（见 [`App::waits_for_callback`]）改为请求重绘，`then` 在下一帧画好后
    /// 执行。
    pub(in crate::app) fn paint_then(&mut self, then: impl FnOnce(&mut App) + 'static) {
        if self.waits_for_callback() {
            self.frame.after_paint = Some(Box::new(then));
            self.request_redraw();
        } else {
            self.paint_now();
            then(self);
        }
    }

    /// 绘制一帧并提交。
    ///
    /// 窗口看不见时跳过绘制；当前标签还在后台读取时保留上一帧；绘制后重新判断悬停目标，
    /// 并安排下一帧。
    pub(in crate::app::lifecycle) fn redraw(&mut self) {
        // 看不见时不画（`dirty` 留着），又看得见时再画；不再保留过期的帧后回调。
        if self.unseen() {
            self.frame.after_paint = None;
            return;
        }
        // 切换标签的路径很多，个别没经过 `activate_tab` 的也在绘制之前开始读（见
        // `Document::pending`）。
        self.load_active_in_background();
        // 当前标签在读：先不画，屏幕上留着上一帧，读好了或到时再画（见 `App::holding_frame`）。
        if self.holding_frame(Instant::now()).is_some() {
            self.disk.loads.held = true;
            self.frame.dirty = false;
            return;
        }
        self.prepare_frame();

        self.caches.highlight_pending = false;
        self.ime.cursor = None;
        // 此前的重画请求由这一帧满足；绘制之后（例如 `refresh_hover`）再提出的请求留到下一帧。
        self.frame.dirty = false;

        let Some(mut renderer) = self.frame.renderer.take() else {
            return;
        };
        let started = Instant::now();
        self.declare_base(&mut renderer);
        self.prepare_background_hover();
        let drawn = self.draw_scrolled(&mut renderer);
        let elapsed = started.elapsed();
        self.frame.renderer = Some(renderer);
        if !drawn {
            self.frame.frame_log.frame_skipped();
            self.retry_frame(started);
            return;
        }
        #[cfg(windows)]
        if std::mem::take(&mut self.window.cloaked)
            && let Some(window) = &self.window.handle
        {
            crate::windows::set_cloaked(window, false);
        }
        if self.frame.frame_log.enabled()
            && let Some(window) = &self.window.handle
        {
            let size = window.inner_size();
            let refresh = frame_interval(window);
            let reclaimed =
                (self.frame.renderer.as_mut()).map_or(0, |renderer| renderer.take_reclaimed());
            let size = (size.width, size.height);
            (self.frame.frame_log).record(elapsed, refresh, size, reclaimed);
        }
        self.refresh_hover();
        if let Some(then) = self.frame.after_paint.take() {
            then(self);
        }
        // 命中测试区域随本帧的布局更新；两帧之间的落指与抬手由 `on_touch` 另行同步。
        #[cfg(windows)]
        self.sync_window_input();

        // 高亮状态尚未推算完、大文件尚未搜完时，马上绘制下一帧，不按刷新率等：每帧本身有预算
        // （括号对 `BRACKET_BUDGET` 行、查找一个 8 ms 的时间片），已经不比刷新间隔短，按刷新率
        // 等反而常常错过一次刷新。
        let searching =
            self.bars.find.open || self.bars.find.pending_jump.is_some() || self.vim_highlights();
        // 表格中的查找不推进文本结果：此时不按文本搜索的完成状态要求下一帧。
        let table = self.table_find_subject()
            && (self.bars.find.open || self.preview.table_search.has_pending());
        self.frame.dirty |= self.caches.highlight_pending
            || (searching && !table && !self.bars.search.is_complete())
            || self.table_find_scanning();
        // 终端查找同样按时间片进行：这一帧之后再找一个时间片，没找完就马上绘制下一帧。
        self.frame.dirty |= self.terminal_find_tick();
        // 动画帧按显示器的刷新率安排。winit 在 macOS 上请求重画后立即绘制，不等待屏幕刷新，
        // 因此不能直接置 `dirty`，否则绘制频率会远高于刷新率。
        self.schedule_frame(started);
        self.update_ime_area();
        #[cfg(target_os = "macos")]
        self.publish_selection();
        #[cfg(target_os = "linux")]
        self.share_primary_selection();
        self.after_terminal_frame();
        self.frame.presented += 1;

        let loading = self.editor.active().is_some_and(|d| d.is_pending());
        if self.frame.presented >= 2 && !loading && !self.frame.bench.silent() {
            crate::telemetry::start(
                self.config.telemetry_enabled,
                self.store.state_path.as_deref(),
            );
        }
        let next = (self.frame.bench).on_present(self.frame.presented, elapsed, loading);
        match next {
            Next::Continue => {}
            // 应用层看到以后结束事件循环（测量时只有一个窗口）。
            Next::Exit => self.finish_bench(),
            // 当前显示 Markdown 预览时滚动预览，到达末尾后回到开头。
            Next::Scroll if self.preview.markdown.area.h > 0.0 => {
                let before = self.preview.markdown.scroll();
                self.scroll_markdown(-BENCH_PREVIEW_STEP);
                if self.preview.markdown.scroll() == before {
                    self.scroll_markdown_to(0.0);
                }
                self.request_redraw();
            }
            Next::Scroll => {
                let max = self.max_scroll_line();

                if let Some(doc) = self.editor.active_mut() {
                    let row = if doc.scroll_line + 3.0 > max {
                        0.0
                    } else {
                        doc.scroll_line + 3.0
                    };
                    set_scroll_line(doc, row);
                }

                self.request_redraw();
            }
            Next::Key { vim, step } => {
                let started = Instant::now();
                if self.markdown_live() {
                    self.start_live_editing();
                }
                if vim {
                    self.vim_bench_key(step);
                } else if step % 40 == 39 {
                    self.run(Command::Newline);
                } else {
                    self.run(Command::Insert("x".into()));
                }
                self.frame.bench.key_handled(started.elapsed());
                self.request_redraw();
            }
            Next::Move { step } => {
                // 每 10 帧按一次方向键：先向下 8 次，再向上 8 次。
                let started = Instant::now();
                if step % 10 == 0 {
                    self.start_live_editing();
                    let down = (step / 10 / 8) % 2 == 0;
                    let key = match down {
                        true => winit::keyboard::NamedKey::ArrowDown,
                        false => winit::keyboard::NamedKey::ArrowUp,
                    };
                    self.markdown_key(&winit::keyboard::Key::Named(key), false);
                }
                self.frame.bench.key_handled(started.elapsed());
                self.request_redraw();
            }
            Next::Preview => {
                self.set_preview_mode(winc_editor::PreviewMode::Preview);
                self.request_redraw();
            }
            Next::Terminal => self.toggle_terminal(),
            Next::Search(query) => {
                self.show_global_search(false, Some(query));
            }
            Next::QuickOpen => self.open_picker(),
            Next::Find(query) => {
                self.open_search(false);
                self.bars.find.input.set_text(&query);
                self.bars.search.query = query;
                self.search_changed();
            }
            Next::Highlight => {
                let max = self.max_scroll_line();
                if let Some(doc) = self.editor.active_mut() {
                    set_scroll_line(doc, max);
                }
                self.request_redraw();
            }
        }
        let ready = self.terminal_ready();
        if let Some(command) = self.frame.bench.terminal_command(ready) {
            self.terminal_input(format!("{command}\n").into_bytes());
        }
        let searching = self.bars.find.open || self.bars.find.pending_jump.is_some();
        let done = !self.caches.highlight_pending && (!searching || self.bars.search.is_complete());
        if self.frame.bench.on_progress(done) {
            self.finish_bench();
        }
        let scroll = self.editor.active().map_or(0.0, |doc| doc.scroll_line);
        if self.frame.bench.on_wheel_frame(scroll) {
            self.finish_bench();
        }
    }

    /// 测量结束后退出：按已同意退出处理当前的修改，退出时不再询问保存。
    fn finish_bench(&mut self) {
        self.closing.approved = self.unsaved_on_quit();
        self.closing.quit_requested = true;
    }

    /// 滚轮测量：到达送出时刻时，在编辑区上送出一格向下的鼠标滚轮滚动；返回之后需要唤醒的时刻。
    ///
    /// 文件尚未读完时不送出：总行数未定，滚动会停在已读到的末尾。
    pub(in crate::app) fn bench_wheel_tick(&mut self, now: Instant) -> Option<Instant> {
        let (send, next) = self.frame.bench.wheel_due(now);
        let loading = self.editor.active().is_some_and(|doc| doc.is_pending());
        if send && !loading {
            let text = self.layout.text;
            self.pointer.mouse = (text.x + text.w / 2.0, text.y + text.h / 2.0);
            let lines = self.wheel_step().1 / self.fonts.line_height;
            self.frame.bench.wheel_sent(lines);
            self.on_wheel(winit::event::MouseScrollDelta::LineDelta(0.0, -1.0));
        }
        next
    }
}
