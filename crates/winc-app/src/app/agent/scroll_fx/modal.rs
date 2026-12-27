//! 【Winc Agent】【面板滚动】分发面板和正文内的滚轮操作。

use super::{AgentModal, App};

/// 离散列表（选择器 / 分支树）每步进一行所需的累计像素阈值。
const DISCRETE_ROW_STEP_PX: f32 = 34.0;

impl App {
    /// 处理当前打开的 `AgentModal` 内部滚轮事件（供独立浮层与设置内嵌子页复用）。
    ///
    /// 参数:
    /// - `origin`: 鼠标窗口坐标 `(x, y)`
    /// - `dy`: 纵向滚动像素增量（正值向上，负值向下）
    /// - `smooth_glide`: 是否对离散列表启用平滑步进累积
    ///
    /// 返回:
    /// - 命中当前 `modal_card` 并消费滚动事件时返回 `true`
    pub(in crate::app) fn wheel_agent_modal_core(
        &mut self,
        origin: (f32, f32),
        dy: f32,
        smooth_glide: bool,
    ) -> bool {
        let (x, y) = origin;
        if matches!(self.agent.modal, Some(AgentModal::ImageViewer(_)))
            && self.hits.agent.modal_card.is_some_and(|r| r.contains(x, y))
        {
            self.wheel_agent_image_viewer(origin, dy);
            return true;
        }
        let Some(modal) = &mut self.agent.modal else {
            return false;
        };
        if !self.hits.agent.modal_card.is_some_and(|r| r.contains(x, y)) {
            return false;
        }
        match modal {
            AgentModal::Inspector(ins) => {
                ins.scroll = (ins.scroll - dy).max(0.0);
                self.request_redraw();
            }
            AgentModal::Usage(st) => {
                st.scroll = (st.scroll - dy).clamp(0.0, st.max_scroll);
                self.request_redraw();
            }
            AgentModal::Context(ctx) => {
                if let Some(detail) = &mut ctx.detail {
                    detail.scroll = (detail.scroll - dy).max(0.0);
                } else {
                    ctx.scroll = (ctx.scroll - dy).max(0.0);
                }
                self.request_redraw();
            }
            AgentModal::Skills(st) => {
                st.scroll = (st.scroll - dy).max(0.0);
                self.request_redraw();
            }
            AgentModal::Memory(st) => {
                if st.list_area.contains(x, y) {
                    st.list_scroll = (st.list_scroll - dy).max(0.0);
                } else if let Some(ed) = &mut st.editor {
                    ed.body.view.scroll = (ed.body.view.scroll - dy).max(0.0);
                } else {
                    st.preview_scroll = (st.preview_scroll - dy).max(0.0);
                }
                self.request_redraw();
            }
            AgentModal::Jev(st) => {
                st.scroll = (st.scroll - dy).max(0.0);
                self.request_redraw();
            }
            AgentModal::AcpConfig(st) => {
                if st.can_edit_form() && st.env_field.view.area.contains(x, y) {
                    st.env_field.view.scroll = (st.env_field.view.scroll - dy).max(0.0);
                } else {
                    st.scroll = (st.scroll - dy).max(0.0);
                }
                self.request_redraw();
            }
            AgentModal::PromptConfig(st) => {
                st.base_prompt.view.scroll = (st.base_prompt.view.scroll - dy).max(0.0);
                self.request_redraw();
            }
            AgentModal::WorkerDetail(st) => {
                st.scroll = (st.scroll - dy).max(0.0);
                self.request_redraw();
            }
            AgentModal::PersonalHub(st) => {
                let page = &mut st.profile;
                if page.multiline() && page.first.view.area.contains(x, y) {
                    let field = &mut page.first;
                    let next = (field.view.scroll - dy).clamp(0.0, page.max_scroll);
                    if (next - field.view.scroll).abs() > 0.01 {
                        field.wheel_scroll(next - field.view.scroll);
                        self.request_redraw();
                        return true;
                    }
                }
                let max = (self.hits.agent.modal_scroll_content
                    - self.hits.agent.modal_scroll_viewport)
                    .max(0.0);
                st.scroll = (st.scroll - dy).clamp(0.0, max);
                self.request_redraw();
            }
            AgentModal::Btw(st) => {
                let max = st.max_scroll.max(
                    (self.hits.agent.modal_scroll_content - self.hits.agent.modal_scroll_viewport)
                        .max(0.0),
                );
                st.scroll = (st.scroll - dy).clamp(0.0, max);
                st.auto_follow = st.scroll >= max - 2.0;
                self.request_redraw();
            }
            AgentModal::Tree(tree) => {
                let total = tree.display_rows().len();
                let steps =
                    take_discrete_steps(&mut self.agent.modal_wheel_accum, dy, smooth_glide);
                if total > 1 && steps != 0 {
                    let next =
                        (tree.scroll as isize + steps).clamp(0, (total - 1) as isize) as usize;
                    tree.scroll = next;
                    self.request_redraw();
                }
            }
            AgentModal::ModelPicker(picker) => {
                let fallback_max = (self.hits.agent.modal_scroll_content
                    - self.hits.agent.modal_scroll_viewport)
                    .max(0.0);
                if picker.scroll_at(x, y, dy, fallback_max) {
                    self.request_redraw();
                }
            }
            AgentModal::Picker(picker) => {
                let fallback_max = (self.hits.agent.modal_scroll_content
                    - self.hits.agent.modal_scroll_viewport)
                    .max(0.0);
                if picker.scroll_by(dy, fallback_max) {
                    self.request_redraw();
                }
            }
            AgentModal::Connect(st) => {
                let scroll = st.active_scroll_mut();
                *scroll = (*scroll - dy).max(0.0);
                self.request_redraw();
            }
            _ => {}
        }
        true
    }
}

/// 将累计滚动像素转换为离散列表步进格数（鼠标每格立即响应，触控板按行阈值平滑步进）。
fn take_discrete_steps(accum: &mut f32, dy: f32, smooth_glide: bool) -> isize {
    if smooth_glide {
        *accum = 0.0;
        return if dy < 0.0 { 1 } else { -1 };
    }
    *accum -= dy;
    let steps = (*accum / DISCRETE_ROW_STEP_PX).trunc() as isize;
    if steps != 0 {
        *accum -= steps as f32 * DISCRETE_ROW_STEP_PX;
    }
    steps
}
