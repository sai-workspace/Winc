//! 到期任务、后台轮询与窗口退出收尾。

use super::*;

impl App {
    /// 在事件循环空闲之前处理到期的提示、光标闪烁、动画和后台轮询。
    ///
    /// 返回本窗口下一次唤醒的时刻；无需唤醒时返回 `None`。应用层取各窗口中最早的时刻（见
    /// [`crate::winc`]）。窗口何时退出由应用层决定，本窗口只设置 `Closing::quit_requested`。
    pub(crate) fn tick(&mut self) -> Option<Instant> {
        let now = Instant::now();
        // 启动时系统交来的文件和目录在首次空闲之前打开，之后才能确定窗口仍然为空。
        if self.window.handle.is_some() {
            self.open_startup_terminal();
        }
        self.track_navigation();
        self.enforce_tab_limit();
        self.check_lsp_rename();
        self.sync_debug_breakpoints();
        self.discover_tick();

        if self.status.until.is_some_and(|t| now >= t) {
            self.status.message = None;
            self.status.until = None;
            self.request_redraw();
        }

        let notice_due = self.notice_tick(now);

        if self
            .git
            .commit
            .committed
            .as_ref()
            .is_some_and(|(_, t)| now >= *t)
        {
            self.git.commit.committed = None;
            self.request_redraw();
        }

        let committed = self.git.commit.committed.as_ref().map(|(_, t)| *t);
        let mut wake = [
            self.status.until,
            notice_due,
            committed,
            self.hint_tick(now),
            self.touch_tick(now),
        ]
        .into_iter()
        .flatten()
        .min();

        let resize = self.terminal_resize_tick(now);
        earliest(&mut wake, resize);
        let find = self.terminal_find_wake(now);
        earliest(&mut wake, find);
        let held = self.terminal_held_input_tick(now);
        earliest(&mut wake, held);
        let mapping = self.vim_tick(now);
        earliest(&mut wake, mapping);
        earliest(&mut wake, self.gif_tick(now));
        let pdf_tools = self.pdf_tools_tick(now);
        earliest(&mut wake, pdf_tools);
        let copied = self.markdown_copied_tick(now);
        earliest(&mut wake, copied);
        let chord = self.chord_tick(now);
        earliest(&mut wake, chord);
        // 当前标签正在读取且保留上一帧未绘制时，到期仍未读取完成则绘制「正在读取」。
        if self.disk.loads.held {
            match self.holding_frame(now) {
                Some(until) => earliest(&mut wake, Some(until)),
                None => {
                    self.disk.loads.held = false;
                    self.request_redraw();
                }
            }
        }
        earliest(&mut wake, self.reading_tick(now));
        earliest(&mut wake, self.terminal_settle_tick(now));
        earliest(&mut wake, self.auto_save_tick(now));
        let copying = self.copy_tick(now);
        earliest(&mut wake, copying);
        earliest(&mut wake, self.code_tick(now));
        earliest(&mut wake, self.picker_source_tick(now));
        if self.step_agent_animation() {
            earliest(&mut wake, Some(now + self.frame.frame_interval));
        }
        earliest(&mut wake, self.tick_agent_async_turns(now));
        // 1. 【Winc Agent】【会话时间】到期后由新一帧根据可见行重新安排唤醒
        if let Some(at) = self.hits.agent.sidebar_time_refresh {
            if now >= at {
                self.hits.agent.sidebar_time_refresh = None;
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }
        if let Some((_, _, at)) = self.agent.toast {
            earliest(&mut wake, Some(at + std::time::Duration::from_secs(4)));
        }
        if self.git_trust_due() {
            self.check_git_trust();
        }

        // 鼠标在标题指示条上停留满 `TOC_HOVER_DELAY`：展开标题列表。
        if let Some(since) = self.preview.markdown.toc_rest
            && !self.preview.markdown.toc_shown
        {
            let at = since + winc_theme::TOC_HOVER_DELAY;
            if now >= at {
                self.preview.markdown.toc_shown = true;
                self.preview.markdown.toc_close = None;
                self.preview.markdown.toc_fade = self.clock(animation::TOC_FADE);
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        let delay = self.tooltip_delay();
        let tooltip_at = self.overlays.tooltip.since.map(|since| since + delay);

        let tipped = self.pointer.hover.has_tooltip() || self.page_tip().is_some();
        if tipped
            && !self.overlays.tooltip.shown
            && self.popup().is_none()
            && !self.overlays.has_native_menu()
            && let Some(at) = tooltip_at
        {
            if now >= at {
                self.overlays.tooltip.shown = true;
                self.request_inline_blame_preview(now);
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        // 后台线程唤醒界面的事件经过节流，被丢弃的最后一批结果要等到下一个有匹配的文件或搜索
        // 结束才会送达。因此搜索进行中按 `GLOBAL_POLL` 的间隔主动收取结果，
        // 避免列表长时间停留在不完整的状态。
        if self.panels.global.engine.is_running() {
            self.poll_global();
            earliest(&mut wake, Some(now + GLOBAL_POLL));
        }

        // 全局搜索的条件变化后，延迟 `SEARCH_DELAY` 到达 `global.due` 再开始搜索，合并连续的输入。
        if let Some(due) = self.panels.global.due {
            if now >= due {
                self.run_global_search();
            } else {
                earliest(&mut wake, Some(due));
            }
        }

        // 方向键浏览结果的防抖到期时打开最后选中的匹配。
        earliest(&mut wake, self.poll_browse(now));
        earliest(&mut wake, self.poll_search_dialog(now));

        // 开启闪烁时才定时唤醒，并要求窗口有焦点且可见、焦点位于可输入位置、当前文档可以编辑文字
        // （或光标在差异里）、没有进行中的输入法组字；图片预览和无法打开的文件不显示光标。关闭闪烁
        // 或离上次输入超过 `BLINK_STOP` 后光标保持亮起；Vim 的普通与可视模式块状光标同样闪烁。
        let typing = self.takes_text() || self.vim_caret().is_some();

        // 焦点在终端时由程序的指定或 `terminal.cursorBlinking` 决定是否闪烁，其余位置由
        // `editor.cursorBlinking` 决定。
        let blinks = if self.focus == Focus::Terminal {
            (self.terminal.tab()).is_none_or(|tab| self.terminal_cursor(tab.cursor).1)
        } else {
            self.config.cursor_blinking != Some(false)
        };
        let blinking = blinks && now.duration_since(self.blink.epoch) < BLINK_STOP;

        if !self.window.focused {
            // 窗口没有焦点时不显示光标（终端的光标改为绘制空心框），
            // 也不停留在失焦前所处的闪烁相位。
            if self.blink.visible {
                self.blink.visible = false;
                self.request_redraw();
            }
        } else if !self.unseen() && typing && blinking && self.ime.preedit.is_empty() {
            let phase = now.duration_since(self.blink.epoch).as_millis() / BLINK.as_millis();
            let visible = phase.is_multiple_of(2);

            if visible != self.blink.visible {
                self.blink.visible = visible;
                self.request_blink_redraw();
            }

            earliest(
                &mut wake,
                Some(self.blink.epoch + BLINK * (phase as u32 + 1)),
            );
        } else if !self.blink.visible {
            self.blink.visible = true;
            self.request_redraw();
        }

        earliest(&mut wake, self.tree_drag_tick(now));
        #[cfg(all(unix, not(target_os = "macos")))]
        earliest(&mut wake, self.xim_tick(now));

        earliest(&mut wake, self.file_hover_tick(now));
        self.flush_page_drop();

        earliest(&mut wake, self.window_frame_tick(now));
        earliest(&mut wake, self.window_resize_tick(now));

        earliest(&mut wake, self.backup_tick(now));

        earliest(&mut wake, self.tab_drag_tick(now));

        earliest(&mut wake, self.changes_tick(now));

        earliest(&mut wake, self.git_status_tick(now));
        earliest(&mut wake, self.git_coalesce_tick(now));

        earliest(&mut wake, self.sync_outline(now));

        earliest(&mut wake, self.blame_tick(now));

        earliest(&mut wake, self.auto_fetch_tick(now));
        earliest(&mut wake, self.plugin_update_tick(now));

        // 停止绘制后处理空闲的呈现缓冲（每块与窗口大小相同）：
        // 标记为可清除或释放，无需等到下一次绘制。
        if let Some(renderer) = &mut self.frame.renderer
            && let Some(at) = renderer.purgeable_at()
        {
            if at <= Instant::now() {
                renderer.make_idle_purgeable();
                // macOS 分批回收呈现缓冲，备用缓冲和仍在使用的缓冲可能有下一次回收期限。
                earliest(&mut wake, renderer.purgeable_at().filter(|&next| next > at));
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        earliest(&mut wake, self.unseen_reclaim_tick(now));

        earliest(&mut wake, self.scrollbar_tick(now));

        earliest(&mut wake, self.settings_scroll_tick(now));

        earliest(&mut wake, self.bench_wheel_tick(now));

        earliest(&mut wake, self.format_progress_tick(now));

        earliest(&mut wake, self.log_tick(now));
        earliest(&mut wake, self.definition_tick(now));
        earliest(&mut wake, self.lsp_feature_tick(now));

        if let Some(at) = self.frame.next_frame {
            if now >= at {
                self.frame.next_frame = None;
                self.request_redraw();
            } else {
                earliest(&mut wake, Some(at));
            }
        }

        if self.frame.dirty
            && !self.unseen()
            && let Some(window) = &self.window.handle
        {
            window.request_redraw();
        }

        wake
    }

    /// 在事件循环结束前收尾：等待后台保存完成，停止格式化，补写同意退出后的修改，记录会话状态。
    pub(crate) fn prepare_exit(&mut self) {
        self.overlays.picker.source = None;
        self.stop_code_plugins();
        self.wait_for_saves();
        self.cancel_all_formatting();
        // 同意退出后不再定时写备份，但其他窗口仍在询问期间本窗口的文档可能再被修改，因此按当前
        // 内容再写一次备份，使下次启动恢复最新内容。未经询问直接退出时（未保存的内容均已有
        // 备份，或系统注销、关机）同样按当前内容写一次，不丢失最近的修改。
        if self.backup.job.is_some() || self.backup_pending() {
            self.back_up_for_quit();
        }
        self.remember_window();
        self.vim_persist();
        self.save_session();
        self.shutdown_debugging();
    }
}

/// 将 `at` 并入下一次唤醒的时间，取两者中较早的一个；`at` 为 `None` 时不变。
fn earliest(wake: &mut Option<Instant>, at: Option<Instant>) {
    *wake = (*wake).into_iter().chain(at).min();
}
