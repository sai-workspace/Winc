//! 【Winc Agent】【丝滑滚动与动效帧驱动】统一管理 Agent 区域滚轮像素映射、60/120fps 指数平滑滚动插值
//! 以及流光/旋转动效的逐帧唤醒判定。

use std::time::Instant;

use winc_agent::transcript::EntryKind;

use super::modals::AgentModal;
use super::App;
mod modal;

impl App {
    /// 处理鼠标滚轮或触控板在 Agent 浮层、侧栏线程树或主时间线内的滚动，返回是否已消费。
    ///
    /// 参数:
    /// - `origin`: 鼠标窗口坐标 `(x, y)`
    /// - `dx`: 横向滚动像素量
    /// - `dy`: 纵向滚动像素量（已由 `scroll_by_wheel` 归一化为逻辑像素；正值向上，负值向下）
    /// - `smooth_glide`: `true` 表示鼠标滚轮整格事件，启用平滑缓动；`false` 表示高精度触控板直推
    ///
    /// 返回:
    /// - 命中 Agent 可滚区域并消费事件时返回 `true`
    pub(in crate::app) fn agent_wheel(
        &mut self,
        origin: (f32, f32),
        dx: f32,
        dy: f32,
        smooth_glide: bool,
    ) -> bool {
        let (x, y) = origin;
        if (dx.abs() < 0.01 && dy.abs() < 0.01) || self.covered_by_overlay(x, y) {
            return false;
        }
        let smooth_glide = smooth_glide && self.smooth_scrolling() && self.animations_on();

        // 0. 【Winc Agent】【顶栏标签】滚轮或触控板横向滚动多会话标签条
        if self.hits.agent.agent_tab_strip.w > 0.0
            && self.hits.agent.agent_tab_strip.contains(x, y)
        {
            let max = self.agent.agent_tabs_max_scroll;
            if max > 0.0 {
                let delta = if dx.abs() > dy.abs() { dx } else { dy };
                let next = (self.agent.agent_tabs_scroll - delta).clamp(0.0, max);
                if (next - self.agent.agent_tabs_scroll).abs() > 0.01 {
                    self.agent.agent_tabs_scroll = next;
                    self.request_redraw();
                }
            }
            return true;
        }

        // 1. 浮层/模态窗内部滚动（ImageViewer 滚轮锚点缩放；Picker/Inspector/Connect 等连续像素滚动；Tree 按行步进）
        if self.wheel_agent_modal_core(origin, dy, smooth_glide) {
            return true;
        }

        // 【Winc Agent】【用量滚动】只在主区域消费滚轮，侧栏与编辑器保留自身滚动位置
        if self.layout.agent.contains(x, y)
            && let Some(page) = &mut self.agent.workspace_ui.usage
        {
            page.scroll = (page.scroll - dy).clamp(0.0, page.max_scroll);
            self.request_redraw();
            return true;
        }

        // 2. 右上角悬浮状态面板内阻止事件穿透到底层时间线
        if self.hits.agent.pinned_hud_card.is_some_and(|r| r.contains(x, y)) {
            return true;
        }

        // 3. 左侧并行线程栏与主侧栏 Agent 视图平滑滚轮滚动
        if self.hits.agent.thread_list_rect.w > 0.0
            && self.hits.agent.thread_list_rect.contains(x, y)
        {
            let max = self.agent.thread_list_max_scroll;
            if max > 0.0 {
                if smooth_glide {
                    let base = self
                        .agent
                        .thread_list_scroll_target
                        .unwrap_or(self.agent.thread_list_scroll);
                    let target = (base - dy).clamp(0.0, max);
                    self.agent.thread_list_scroll_target = Some(target);
                    self.agent.scroll_glide_at = Some(Instant::now());
                    // 首帧立即推进 28%，兼顾零延迟手感与多帧丝滑过渡
                    self.agent.thread_list_scroll =
                        lerp_snap(self.agent.thread_list_scroll, target, 0.28);
                    if (self.agent.thread_list_scroll - target).abs() < 0.35 {
                        self.agent.thread_list_scroll = target;
                        self.agent.thread_list_scroll_target = None;
                    }
                } else {
                    self.agent.thread_list_scroll_target = None;
                    self.agent.thread_list_scroll =
                        (self.agent.thread_list_scroll - dy).clamp(0.0, max);
                }
                self.request_redraw();
            }
            return true;
        }

        // 【Winc Agent】【问答卡】长选项和核对列表独立滚动，到达边界后仍消费滚轮
        if let Some((area, max)) = self.hits.agent.question_scroll
            && area.contains(x, y)
            && let Some(el) = self.agent.elicitation.as_mut()
        {
            el.scroll = (el.scroll - dy).clamp(0.0, max);
            el.reveal_cursor = false;
            self.request_redraw();
            return true;
        }

        // 3.5 底部多行输入台优先消费滚轮，禁止穿透到底层编辑区或时间线
        if self.agent.open
            && self.hits.agent.composer_card.is_some_and(|r| r.contains(x, y))
        {
            let max = self.hits.agent.composer_scroll_max;
            if max > 0.0 {
                let next = (self.agent.composer.view.scroll - dy).clamp(0.0, max);
                if (next - self.agent.composer.view.scroll).abs() > 0.01 {
                    self.agent.composer.view.scroll = next;
                    self.request_redraw();
                }
            }
            return true;
        }

        // 3.6 历史用户消息就地编辑卡片存在内部滚动余量时优先消费滚轮，避免误滚外层时间线
        if self.agent.open
            && self.hits.agent.history_edit_scroll_max > 0.0
            && let Some(edit) = &mut self.agent.history_edit
            && (edit.field.view.area.contains(x, y)
                || self.hits.agent.history_edit_scrollbar_track.contains(x, y))
        {
            let max = self.hits.agent.history_edit_scroll_max;
            let next = (edit.field.view.scroll - dy).clamp(0.0, max);
            if (next - edit.field.view.scroll).abs() > 0.01 {
                edit.field.view.scroll = next;
                self.request_redraw();
            }
            return true;
        }

        // 4. 主对话或子 Agent 视图时间线滚动
        if self.agent.open
            && self.layout.agent.w > 0.0
            && self.layout.agent.contains(x, y)
            && self.hits.agent.timeline_rect.contains(x, y)
        {
            if let Some(cv) = &mut self.agent.child_view {
                let max = cv.max_scroll;
                if max > 0.0 {
                    let next = (cv.scroll - dy).clamp(0.0, max);
                    cv.scroll = next;
                    cv.auto_follow = next >= max - 2.0;
                    self.request_redraw();
                }
                return true;
            }
            let max = self.agent.timeline_max_scroll;
            if max > 0.0 {
                if smooth_glide {
                    let base = self
                        .agent
                        .timeline_scroll_target
                        .unwrap_or(self.agent.timeline_scroll);
                    let target = (base - dy).clamp(0.0, max);
                    self.agent.timeline_scroll_target = Some(target);
                    self.agent.scroll_glide_at = Some(Instant::now());
                    self.agent.timeline_scroll =
                        lerp_snap(self.agent.timeline_scroll, target, 0.28);
                    if (self.agent.timeline_scroll - target).abs() < 0.35 {
                        self.agent.timeline_scroll = target;
                        self.agent.timeline_scroll_target = None;
                    }
                    self.agent.auto_follow = target >= max - 2.0;
                } else {
                    self.agent.timeline_scroll_target = None;
                    let next = (self.agent.timeline_scroll - dy).clamp(0.0, max);
                    self.agent.timeline_scroll = next;
                    self.agent.auto_follow = next >= max - 2.0;
                }
                self.request_redraw();
            }
            return true;
        }
        false
    }

    /// 点击左侧消息概览轨道第 `idx` 个标记，平滑滚动跳转到对应用户消息位置。
    ///
    /// 参数:
    /// - `idx`: 概览轨道中的轮次序号（从 0 开始）
    pub(in crate::app) fn jump_to_agent_overview_tick(&mut self, idx: usize) {
        let Some(&content_top) = self.hits.agent.overview_targets.get(idx) else {
            return;
        };
        self.glide_agent_timeline_to(content_top);
    }

    /// 点击顶部悬浮的最近用户消息条，平滑滚动跳回该条用户消息原位置。
    pub(in crate::app) fn jump_to_agent_sticky_prompt(&mut self) {
        let Some(content_top) = self.hits.agent.sticky_prompt_target else {
            return;
        };
        self.glide_agent_timeline_to(content_top);
    }

    /// 退出自动跟随并启动时间线指数缓动平滑滚动到指定 `content_top` 锚点上方 `12px`。
    ///
    /// 参数:
    /// - `content_top`: 目标条目在时间线内容坐标系中的顶部纵坐标（逻辑像素）
    fn glide_agent_timeline_to(&mut self, content_top: f32) {
        if let Some(cv) = &mut self.agent.child_view {
            let max_scroll = cv.max_scroll.max(0.0);
            cv.auto_follow = false;
            cv.scroll = (content_top - 12.0).clamp(0.0, max_scroll);
            self.request_redraw();
            return;
        }
        // 1. 将目标偏移夹紧到合法可滚区间
        let max_scroll = self.agent.timeline_max_scroll.max(0.0);
        let target = (content_top - 12.0).clamp(0.0, max_scroll);

        // 2. 退出自动跟随并启动与滚轮一致的指数缓动平滑滚动
        self.agent.auto_follow = false;
        self.agent.pinned_hud_tab = None;
        self.agent.timeline_scroll_target = Some(target);
        self.agent.scroll_glide_at = Some(Instant::now());
        self.agent.timeline_scroll = lerp_snap(self.agent.timeline_scroll, target, 0.28);
        if (self.agent.timeline_scroll - target).abs() < 0.35 {
            self.agent.timeline_scroll = target;
            self.agent.timeline_scroll_target = None;
        }
        self.request_redraw();
    }

    /// 按帧步进 Agent 时间线与侧栏线程树的指数平滑滚动过渡。
    pub(in crate::app) fn step_agent_scroll_glides(&mut self) {
        if self.agent.timeline_scroll_target.is_none()
            && self.agent.thread_list_scroll_target.is_none()
        {
            self.agent.scroll_glide_at = None;
            return;
        }
        let now = Instant::now();
        let dt = self
            .agent
            .scroll_glide_at
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0)
            .clamp(0.001, 0.05);
        self.agent.scroll_glide_at = Some(now);
        // 指数衰减系数 18.0：约 130ms 自然收敛，触感轻盈跟手
        let alpha = 1.0 - (-dt * 18.0).exp();

        if let Some(target) = self.agent.timeline_scroll_target {
            let max_scroll = self.agent.timeline_max_scroll.max(0.0);
            let clamped = target.clamp(0.0, max_scroll);
            let next = lerp_snap(self.agent.timeline_scroll, clamped, alpha);
            if (next - clamped).abs() < 0.35 {
                self.agent.timeline_scroll = clamped;
                self.agent.timeline_scroll_target = None;
            } else {
                self.agent.timeline_scroll = next;
            }
            self.agent.auto_follow =
                self.agent.timeline_scroll >= max_scroll - 2.0
                    && self.agent.timeline_scroll_target.is_none();
        }

        if let Some(target) = self.agent.thread_list_scroll_target {
            let max_scroll = self.agent.thread_list_max_scroll.max(0.0);
            let clamped = target.clamp(0.0, max_scroll);
            let next = lerp_snap(self.agent.thread_list_scroll, clamped, alpha);
            if (next - clamped).abs() < 0.35 {
                self.agent.thread_list_scroll = clamped;
                self.agent.thread_list_scroll_target = None;
            } else {
                self.agent.thread_list_scroll = next;
            }
        }
    }

    /// 检测坐标 `(x, y)` 是否命中 Agent 时间线右侧滚动条轨道，命中时返回 `(Scrollbar, grab)`。
    pub(in crate::app) fn agent_scrollbar_at(
        &self,
        x: f32,
        y: f32,
        hit_margin: f32,
    ) -> Option<(winc_layout::Scrollbar, f32)> {
        if !self.agent.open {
            return None;
        }
        let track = self.hits.agent.scrollbar_track;
        let hit_left = (track.right() - hit_margin.max(12.0)).min(track.x - 4.0);
        let (cur_scroll, max_scroll) = if let Some(page) = &self.agent.workspace_ui.usage {
            (page.scroll, page.max_scroll)
        } else if let Some(cv) = &self.agent.child_view {
            (cv.scroll, cv.max_scroll)
        } else {
            (self.agent.timeline_scroll, self.agent.timeline_max_scroll)
        };
        if track.w <= 0.0
            || track.h <= 0.0
            || x < hit_left
            || x > track.right() + 4.0
            || y < track.y
            || y > track.bottom()
            || max_scroll <= 0.0
        {
            return None;
        }
        let content = max_scroll + track.h;
        let thumb = winc_layout::scrollbar_thumb(track, cur_scroll, content)?;
        let grab = if (thumb.y..=thumb.bottom()).contains(&y) {
            y - thumb.y
        } else {
            thumb.h / 2.0
        };
        Some((winc_layout::Scrollbar::AgentTimeline, grab))
    }

    /// 根据鼠标拖拽纵坐标 `y` 更新主对话或子 Agent 时间线滚动条位置。
    pub(in crate::app) fn drag_agent_timeline_scrollbar(&mut self, y: f32, grab: f32) {
        let track = self.hits.agent.scrollbar_track;
        let thumb = self.hits.agent.scrollbar_thumb;
        if track.h <= 0.0 || thumb.h <= 0.0 {
            return;
        }
        let travel = (track.h - thumb.h).max(1.0);
        let frac = ((y - grab - track.y) / travel).clamp(0.0, 1.0);
        if let Some(page) = &mut self.agent.workspace_ui.usage {
            page.scroll = frac * page.max_scroll;
            self.request_redraw();
            return;
        }
        if let Some(cv) = &mut self.agent.child_view {
            if cv.max_scroll > 0.0 {
                cv.scroll = (frac * cv.max_scroll).clamp(0.0, cv.max_scroll);
                cv.auto_follow = cv.scroll >= cv.max_scroll - 2.0;
                self.request_redraw();
            }
            return;
        }
        if self.agent.timeline_max_scroll > 0.0 {
            self.agent.timeline_scroll_target = None;
            self.agent.timeline_scroll =
                (frac * self.agent.timeline_max_scroll).clamp(0.0, self.agent.timeline_max_scroll);
            self.agent.auto_follow =
                self.agent.timeline_scroll >= self.agent.timeline_max_scroll - 2.0;
            self.request_redraw();
        }
    }

    /// 判断坐标 `(x, y)` 是否命中当前打开的 Agent 浮层滚动条轨道（支持点击跳转与拖拽）。
    pub(in crate::app) fn agent_modal_scrollbar_at(
        &self,
        x: f32,
        y: f32,
        hit_margin: f32,
    ) -> Option<(winc_layout::Scrollbar, f32)> {
        self.agent.modal.as_ref()?;
        let track = self.hits.agent.modal_scrollbar_track;
        let thumb = self.hits.agent.modal_scrollbar_thumb;
        if track.w <= 0.0 || track.h <= 0.0 || thumb.h <= 0.0 {
            return None;
        }
        let hit_left = (track.right() - hit_margin.max(12.0)).min(track.x - 4.0);
        let hit_right = track.right() + 4.0;
        if x < hit_left || x > hit_right || y < track.y || y > track.bottom() {
            return None;
        }
        let grab = if (thumb.y..=thumb.bottom()).contains(&y) {
            y - thumb.y
        } else {
            thumb.h / 2.0
        };
        Some((winc_layout::Scrollbar::AgentModal, grab))
    }

    /// 判断坐标 `(x, y)` 是否命中左侧 Agent 对话树滚动条轨道（支持点击跳转与拖拽）。
    pub(in crate::app) fn agent_sidebar_scrollbar_at(
        &self,
        x: f32,
        y: f32,
        hit_margin: f32,
    ) -> Option<(winc_layout::Scrollbar, f32)> {
        let track = self.hits.agent.sidebar_scrollbar_track;
        let thumb = self.hits.agent.sidebar_scrollbar_thumb;
        if track.w <= 0.0
            || track.h <= 0.0
            || thumb.h <= 0.0
            || self.agent.thread_list_max_scroll <= 0.0
        {
            return None;
        }
        let hit_left = (track.right() - hit_margin.max(10.0)).min(track.x - 4.0);
        let hit_right = track.right() + 4.0;
        if x < hit_left || x > hit_right || y < track.y || y > track.bottom() {
            return None;
        }
        let grab = if (thumb.y..=thumb.bottom()).contains(&y) {
            y - thumb.y
        } else {
            thumb.h / 2.0
        };
        Some((winc_layout::Scrollbar::AgentSidebar, grab))
    }

    /// 根据鼠标拖拽/点击纵坐标 `y` 更新当前 Agent 浮层的滚动位置（覆盖 Tree / Inspector / Picker / Connect）。
    pub(in crate::app) fn drag_agent_modal_scrollbar(&mut self, y: f32, grab: f32) {
        let track = self.hits.agent.modal_scrollbar_track;
        let thumb = self.hits.agent.modal_scrollbar_thumb;
        let content = self.hits.agent.modal_scroll_content;
        let viewport = self.hits.agent.modal_scroll_viewport;
        let row_h = self.hits.agent.modal_scroll_row_h;
        let max_px = (content - viewport).max(0.0);
        if track.h <= 0.0 || thumb.h <= 0.0 || max_px <= 0.0 {
            return;
        }
        let travel = (track.h - thumb.h).max(1.0);
        let frac = ((y - grab - track.y) / travel).clamp(0.0, 1.0);
        let target_px = frac * max_px;

        let Some(modal) = &mut self.agent.modal else {
            return;
        };
        match modal {
            AgentModal::Inspector(ins) => {
                ins.scroll = target_px;
            }
            AgentModal::Context(ctx) => {
                if let Some(detail) = &mut ctx.detail {
                    detail.scroll = target_px;
                } else {
                    ctx.scroll = target_px;
                }
            }
            AgentModal::Skills(st) => {
                st.scroll = target_px;
            }
            AgentModal::Memory(st) => {
                if let Some(ed) = &mut st.editor {
                    ed.body.view.scroll = target_px;
                } else if self.hits.agent.modal_scrollbar_track.x <= st.list_area.right() + 2.0 {
                    st.list_scroll = target_px;
                } else {
                    st.preview_scroll = target_px;
                }
            }
            AgentModal::Jev(st) => {
                st.scroll = target_px;
            }
            AgentModal::AcpConfig(st) => {
                st.scroll = target_px;
            }
            AgentModal::PromptConfig(st) => {
                st.base_prompt.view.scroll = target_px;
            }
            AgentModal::WorkerDetail(st) => {
                st.scroll = target_px;
            }
            AgentModal::PersonalHub(st) => {
                st.scroll = target_px;
            }
            AgentModal::Btw(st) => {
                st.scroll = target_px;
                st.auto_follow = target_px >= max_px - 2.0;
            }
            AgentModal::Tree(tree) => {
                let total = tree.display_rows().len();
                let cap = if row_h > 0.0 {
                    (viewport / row_h).floor().max(1.0) as usize
                } else {
                    1
                };
                let max_start = total.saturating_sub(cap);
                tree.scroll = ((frac * max_start as f32).round() as usize).min(max_start);
            }
            AgentModal::ModelPicker(picker) => {
                picker.set_scroll_from_scrollbar(target_px);
            }
            AgentModal::Picker(picker) => {
                picker.scroll = target_px;
                picker.reveal_selected = false;
            }
            AgentModal::Connect(st) => {
                *st.active_scroll_mut() = target_px;
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// 根据鼠标拖拽/点击纵坐标 `y` 更新左侧 Agent 对话树滚动偏移。
    pub(in crate::app) fn drag_agent_sidebar_scrollbar(&mut self, y: f32, grab: f32) {
        let track = self.hits.agent.sidebar_scrollbar_track;
        let thumb = self.hits.agent.sidebar_scrollbar_thumb;
        let max_scroll = self.agent.thread_list_max_scroll.max(0.0);
        if track.h <= 0.0 || thumb.h <= 0.0 || max_scroll <= 0.0 {
            return;
        }
        let travel = (track.h - thumb.h).max(1.0);
        let frac = ((y - grab - track.y) / travel).clamp(0.0, 1.0);
        self.agent.thread_list_scroll_target = None;
        self.agent.thread_list_scroll = (frac * max_scroll).clamp(0.0, max_scroll);
        self.request_redraw();
    }

    /// 检测坐标 `(x, y)` 是否命中底部多行输入台或历史消息编辑卡片的竖直滚动条轨道。
    ///
    /// 参数:
    /// - `x`: 窗口逻辑横坐标
    /// - `y`: 窗口逻辑纵坐标
    /// - `hit_margin`: 滚动条水平命中宽容度
    ///
    /// 返回:
    /// - 命中时返回 `(Scrollbar, 相对滑块顶部的抓取偏移)`
    pub(in crate::app) fn agent_input_scrollbar_at(
        &self,
        x: f32,
        y: f32,
        hit_margin: f32,
    ) -> Option<(winc_layout::Scrollbar, f32)> {
        if !self.agent.open {
            return None;
        }
        let check = |track: cpui_render::Rect,
                     thumb: cpui_render::Rect,
                     max_scroll: f32,
                     bar: winc_layout::Scrollbar| {
            if track.w <= 0.0 || track.h <= 0.0 || thumb.h <= 0.0 || max_scroll <= 0.0 {
                return None;
            }
            let hit_left = (track.right() - hit_margin.max(10.0)).min(track.x - 4.0);
            let hit_right = track.right() + 4.0;
            if x < hit_left || x > hit_right || y < track.y || y > track.bottom() {
                return None;
            }
            let grab = if (thumb.y..=thumb.bottom()).contains(&y) {
                y - thumb.y
            } else {
                thumb.h / 2.0
            };
            Some((bar, grab))
        };
        check(
            self.hits.agent.composer_scrollbar_track,
            self.hits.agent.composer_scrollbar_thumb,
            self.hits.agent.composer_scroll_max,
            winc_layout::Scrollbar::AgentComposer,
        )
        .or_else(|| {
            check(
                self.hits.agent.history_edit_scrollbar_track,
                self.hits.agent.history_edit_scrollbar_thumb,
                self.hits.agent.history_edit_scroll_max,
                winc_layout::Scrollbar::AgentHistoryEdit,
            )
        })
    }

    /// 根据鼠标拖拽纵坐标 `y` 更新底部多行输入台滚动偏移。
    pub(in crate::app) fn drag_agent_composer_scrollbar(&mut self, y: f32, grab: f32) {
        let track = self.hits.agent.composer_scrollbar_track;
        let thumb = self.hits.agent.composer_scrollbar_thumb;
        let max_scroll = self.hits.agent.composer_scroll_max;
        if track.h <= 0.0 || thumb.h <= 0.0 || max_scroll <= 0.0 {
            return;
        }
        let travel = (track.h - thumb.h).max(1.0);
        let frac = ((y - grab - track.y) / travel).clamp(0.0, 1.0);
        self.agent.composer.view.scroll = (frac * max_scroll).clamp(0.0, max_scroll);
        self.request_redraw();
    }

    /// 根据鼠标拖拽纵坐标 `y` 更新历史用户消息就地编辑卡片滚动偏移。
    pub(in crate::app) fn drag_agent_history_edit_scrollbar(&mut self, y: f32, grab: f32) {
        let track = self.hits.agent.history_edit_scrollbar_track;
        let thumb = self.hits.agent.history_edit_scrollbar_thumb;
        let max_scroll = self.hits.agent.history_edit_scroll_max;
        if track.h <= 0.0 || thumb.h <= 0.0 || max_scroll <= 0.0 {
            return;
        }
        let travel = (track.h - thumb.h).max(1.0);
        let frac = ((y - grab - track.y) / travel).clamp(0.0, 1.0);
        if let Some(edit) = &mut self.agent.history_edit {
            edit.field.view.scroll = (frac * max_scroll).clamp(0.0, max_scroll);
            self.request_redraw();
        }
    }

    /// 判断 Agent 面板当前是否存在需要持续逐帧驱动的滚动缓动或流光/忙碌动效。
    ///
    /// 返回:
    /// - 存在可见区域内的活跃滚动缓动、流光推理或运行中子任务时返回 `true`
    pub(in crate::app) fn agent_animating(&self) -> bool {
        let sidebar_agent = self.panels.sidebar.visible
            && self.panels.sidebar.view == winc_layout::SidebarView::Agent;
        if !self.agent.open && !sidebar_agent {
            return false;
        }
        let sidebar_visible = sidebar_agent || (self.agent.open && self.agent.maximized);
        if (self.agent.open && self.agent.timeline_scroll_target.is_some())
            || (sidebar_visible && self.agent.thread_list_scroll_target.is_some())
        {
            return true;
        }
        if !self.animations_on() {
            return false;
        }
        // 1. 仅左侧 Agent 边栏可见时，只在存在运行中会话行时驱动流光
        if !self.agent.open {
            return self.agent.busy
                || self.agent.connecting
                || self.agent.parallel_sessions.values().any(|s| s.busy);
        }
        // 2. 面板主体可见时，等待人工权限/问答确认期间不空转高帧率流光
        let waiting_user = self.agent.permission.is_some() || self.agent.elicitation.is_some();
        if (!waiting_user && (self.agent.busy || self.agent.async_turn_last_event.is_some()))
            || self.agent.connecting
            || matches!(self.agent.modal, Some(AgentModal::Btw(ref st)) if st.running)
            || self.agent.managed_workers.iter().any(|w| w.busy && w.pending_permission.is_none())
        {
            return true;
        }
        if self
            .agent
            .subagents
            .agents
            .iter()
            .any(|a| !a.phase.finished())
            || !self.agent.background.running_tasks().is_empty()
            || self.agent.parallel_sessions.values().any(|s| s.busy)
        {
            return true;
        }
        // 3. 仅检查当前回合内的运行态工具，避免 O(N) 扫描全历史并零字符串堆分配
        for entry in self.agent.transcript.entries.iter().rev() {
            if let EntryKind::Tool { status, .. } = &entry.kind {
                let s = status.trim();
                if s.eq_ignore_ascii_case("in_progress")
                    || s.eq_ignore_ascii_case("running")
                    || s.eq_ignore_ascii_case("pending")
                {
                    return true;
                }
            }
            if entry.kind.is_turn_start() {
                break;
            }
        }
        false
    }
}

/// 线性插值一步并在极近目标时直接吸附。
fn lerp_snap(cur: f32, target: f32, alpha: f32) -> f32 {
    let next = cur + (target - cur) * alpha;
    if (next - target).abs() < 0.35 {
        target
    } else {
        next
    }
}
