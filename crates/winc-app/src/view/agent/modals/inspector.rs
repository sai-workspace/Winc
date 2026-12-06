//! `/system-prompt` 系统提示词、上下文前缀估算与工具 Schema 审查弹窗。

use cpui_render::{Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::layout::scrollbar_thumb;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::markdown::wrap_text_lines;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, ui_text_small};

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "系统提示词与工具暴露审查 (/system-prompt)");
    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Inspector(ins) = &mut modal {
        let palette = std::sync::Arc::clone(&app.palette);
        let p = &*palette;
        let hover = match app.pointer.hover {
            Hover::Agent(h) => Some(h),
            _ => None,
        };

        let body = Rect::new(
            card.x + 18.0,
            top_y,
            (card.w - 36.0).max(120.0),
            (card.bottom() - top_y - 16.0).max(80.0),
        );
        let snap = &ins.snapshot;

        // 1. 顶部元信息参数胶囊条
        let mut cx = body.x;
        let cy = body.y + 10.0;
        let frozen_lbl = if snap.frozen { "KV 已冻结" } else { "首轮预览" };
        let pills = [
            snap.model_label.clone(),
            snap.api_protocol.clone(),
            snap.execution_mode.clone(),
            snap.tool_mode.clone(),
            frozen_lbl.to_string(),
            format!("固定前缀 {} toks", snap.total_prefix_tokens()),
        ];
        for (idx, txt) in pills.iter().enumerate() {
            let pw = ui::measure_pill_w(app, frame, txt);
            if cx + pw > body.right() {
                break;
            }
            let col = if idx == 4 && snap.frozen {
                p.git_added
            } else if idx == 5 {
                p.accent
            } else {
                p.text_muted
            };
            cx = ui::draw_pill_badge(
                app,
                frame,
                cx,
                cy,
                txt,
                ui::soft_surface(p),
                Some(ui::soft_divider(p)),
                col,
                body,
            ) + 6.0;
        }

        // 2. 切换正文 / 工具视图按钮与直连统计
        let toggle_r = Rect::new(body.x, body.y + 28.0, 178.0, 28.0);
        let toggle_lbl = if ins.show_tools {
            "查看系统提示词原文"
        } else {
            "查看暴露工具 Schema 列表"
        };
        draw_action_button(
            app,
            frame,
            toggle_r,
            toggle_lbl,
            ButtonRole::Normal,
            true,
            hover == Some(AgentHit::InspectorToggleTools),
        );
        app.hits.agent.push(toggle_r, AgentHit::InspectorToggleTools);

        let skills_part = if snap.skills_summary.contains("技能") {
            snap.skills_summary.clone()
        } else {
            format!("技能 {}", snap.skills_summary)
        };
        let stat_raw = format!(
            "直连工具 {} 个 ({} toks) · 延迟发现 {} 个 · {}",
            snap.direct_tools.len(),
            snap.direct_tools_tokens,
            snap.deferred_tools.len(),
            skills_part
        );
        let stat_x = toggle_r.right() + 12.0;
        let stat_txt = crate::view::truncate_end(
            frame,
            &stat_raw,
            app.fonts.ui_small,
            (body.right() - stat_x).max(40.0),
        );
        ui_text_small(frame, app, stat_x, toggle_r, &stat_txt, p.text_dim, body);

        // 3. 带 1px 描边的内凹代码查看区（自动钳位滚轮越界并绘制极细滚动条）
        let box_rect = Rect::new(
            body.x,
            toggle_r.bottom() + 10.0,
            body.w,
            (body.bottom() - (toggle_r.bottom() + 10.0)).max(40.0),
        );
        ui::draw_bordered_card(
            frame,
            box_rect,
            ui::RADIUS_SURFACE - 2.0,
            ui::hairline(p),
            ui::soft_surface(p),
            body,
        );
        let viewport = box_rect.inset(12.0, 10.0);

        let content = if ins.show_tools {
            let mut out = String::from("=== 直连工具（每轮自动下发） ===\n");
            for t in &snap.direct_tools {
                out.push_str(&format!(
                    "- {} [{} · ~{} toks]\n  {}\n",
                    t.name, t.namespace, t.estimated_tokens, t.description
                ));
            }
            out.push_str("\n=== 延迟按需发现工具 ===\n");
            for t in &snap.deferred_tools {
                let state = if t.unlocked { "已解锁" } else { "延迟" };
                out.push_str(&format!("- {} [{} · {}]\n", t.name, t.namespace, state));
            }
            out
        } else {
            snap.system_prompt.clone()
        };
        let lines =
            wrap_text_lines(frame, &content, app.fonts.ui_small, (viewport.w - 8.0).max(60.0));
        let total_h = lines.len() as f32 * 17.0;
        let max_scroll = (total_h - viewport.h).max(0.0);
        ins.scroll = ins.scroll.clamp(0.0, max_scroll);
        frame.within(viewport, |frame| {
            let mut y = viewport.y - ins.scroll;
            for line in &lines {
                if y + 17.0 >= viewport.y && y <= viewport.bottom() {
                    ui_text_small(
                        frame,
                        app,
                        viewport.x,
                        Rect::new(viewport.x, y, (viewport.w - 6.0).max(40.0), 17.0),
                        line,
                        p.text,
                        viewport,
                    );
                }
                y += 17.0;
            }
            if max_scroll > 1.0 && viewport.h > 24.0 {
                let track = Rect::new(
                    viewport.right() - SCROLLBAR_THUMB,
                    viewport.y,
                    SCROLLBAR_THUMB,
                    viewport.h,
                );
                if let Some(thumb) = scrollbar_thumb(track, ins.scroll, total_h) {
                    frame.rect_clipped(thumb, SCROLLBAR_THUMB / 2.0, p.scrollbar, viewport);
                }
            }
        });
    }
    app.agent.modal = Some(modal);
}
