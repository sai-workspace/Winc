//! 【Winc Agent】【系统提示词与工具暴露审查工作台】(`/system-prompt`)：
//! - 元信息参数胶囊自动多行换行，长模型名下仍完整展示「固定前缀 N toks」；
//! - 顶部采用 Synara 分段标签切换（「系统提示词」|「暴露工具 Schema (N)」）+ 右对齐「复制全文」；
//! - 独立统计摘要行与等宽代码查看区（标题行高亮 + 自动滚动上限钳位 + 极细滚动条）。

use cpui_render::{Font, Frame, Rect};

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::{RADIUS_ROW, SCROLLBAR_THUMB};
use crate::view::agent::markdown::wrap_font_lines;
use crate::view::agent::ui;
use crate::view::{draw_button, truncate_end, ui_text_small};

/// 绘制 `/system-prompt` 双标签审查模态工作台。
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
            card.x + 20.0,
            top_y,
            (card.w - 40.0).max(160.0),
            (card.bottom() - top_y - 16.0).max(100.0),
        );
        let snap = &ins.snapshot;

        // 1. 自动换行的元信息参数胶囊条（确保长模型名不会把「固定前缀 toks」挤掉）
        let frozen_lbl = if snap.frozen { "KV 已冻结" } else { "首轮预览" };
        let pills = [
            (snap.model_label.clone(), p.text_muted),
            (snap.api_protocol.clone(), p.text_muted),
            (snap.execution_mode.clone(), p.text_muted),
            (snap.tool_mode.clone(), p.text_muted),
            (
                frozen_lbl.to_owned(),
                if snap.frozen { p.git_added } else { p.text_muted },
            ),
            (format!("固定前缀 {} toks", snap.total_prefix_tokens()), p.accent),
        ];
        let mut cx = body.x;
        let mut row_y = body.y;
        for (txt, col) in &pills {
            let pw = ui::measure_pill_w(app, frame, txt);
            if cx > body.x && cx + pw > body.right() {
                cx = body.x;
                row_y += 24.0;
            }
            cx = ui::draw_pill_badge(
                app,
                frame,
                cx,
                row_y + 10.0,
                txt,
                ui::soft_surface(p),
                Some(ui::soft_divider(p)),
                *col,
                body,
            ) + 6.0;
        }
        let mut y = row_y + 28.0;

        // 2. 分段标签切换条（「系统提示词」|「暴露工具 Schema」）+ 右侧一键复制按钮
        let bar_h = 30.0;
        let tab_font = Font::ui(app.fonts.ui_small);
        let t0_lbl = "系统提示词";
        let t1_lbl = format!(
            "暴露工具 Schema ({}/{})",
            snap.direct_tools.len(),
            snap.direct_tools.len() + snap.deferred_tools.len()
        );
        let t0_w = frame.measure(tab_font, t0_lbl) + 22.0;
        let t1_w = frame.measure(tab_font, &t1_lbl) + 22.0;
        let seg_w = (t0_w + t1_w + 6.0).min((body.w - 88.0).max(140.0));
        let seg_r = Rect::new(body.x, y, seg_w, bar_h);
        ui::draw_bordered_card(
            frame,
            seg_r,
            RADIUS_ROW + 3.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            body,
        );

        let r0 = Rect::new(seg_r.x + 3.0, seg_r.y + 3.0, t0_w.min(seg_w * 0.45), bar_h - 6.0);
        let r1 = Rect::new(
            r0.right() + 2.0,
            seg_r.y + 3.0,
            (seg_r.right() - 3.0 - (r0.right() + 2.0)).max(40.0),
            bar_h - 6.0,
        );
        let tab_specs = [
            (r0, t0_lbl, !ins.show_tools, AgentHit::InspectorTab(false)),
            (r1, t1_lbl.as_str(), ins.show_tools, AgentHit::InspectorTab(true)),
        ];
        for (tr, lbl, active, hit) in tab_specs {
            let hov = hover == Some(hit);
            if active {
                ui::draw_bordered_card(
                    frame,
                    tr,
                    RADIUS_ROW + 1.0,
                    ui::soft_divider(p),
                    ui::elevated_surface(p),
                    seg_r,
                );
            } else if hov {
                frame.rect_clipped(tr, RADIUS_ROW + 1.0, p.hover, seg_r);
            }
            let text_w = frame.measure(tab_font, lbl);
            let tx = (tr.x + (tr.w - text_w) / 2.0).max(tr.x + 6.0);
            let shown = truncate_end(frame, lbl, app.fonts.ui_small, (tr.w - 10.0).max(16.0));
            ui_text_small(
                frame,
                app,
                tx,
                tr,
                &shown,
                if active { p.text } else { p.text_muted },
                tr,
            );
            app.hits.agent.push(tr, hit);
        }

        // 右侧静谧「复制全文」按钮
        let copy_w = 78.0;
        let copy_r = Rect::new(body.right() - copy_w, y + 2.0, copy_w, 26.0);
        let copy_hov = hover == Some(AgentHit::InspectorCopy);
        draw_button(frame, p, copy_r, body, copy_hov, false);
        icons::copy(
            frame,
            (copy_r.x + 12.0, copy_r.y + 13.0),
            if copy_hov { p.text } else { p.text_dim },
            copy_r,
        );
        ui_text_small(
            frame,
            app,
            copy_r.x + 22.0,
            copy_r,
            "复制全文",
            if copy_hov { p.text } else { p.text_muted },
            copy_r,
        );
        app.hits.agent.push(copy_r, AgentHit::InspectorCopy);
        y += bar_h + 6.0;

        // 3. 独立单行统计摘要（不与按钮挤占同一行）
        let skills_part = if snap.skills_summary.contains("技能") {
            snap.skills_summary.clone()
        } else {
            format!("技能 {}", snap.skills_summary)
        };
        let stat_raw = format!(
            "直连工具 {} 个（{} toks）· 延迟发现 {} 个 · {}",
            snap.direct_tools.len(),
            snap.direct_tools_tokens,
            snap.deferred_tools.len(),
            skills_part
        );
        let stat_row = Rect::new(body.x + 2.0, y, body.w - 4.0, 18.0);
        let stat_txt = truncate_end(frame, &stat_raw, app.fonts.ui_small, stat_row.w);
        ui_text_small(frame, app, stat_row.x, stat_row, &stat_txt, p.text_dim, body);
        y += 24.0;

        // 4. 宽敞等宽只读审查视口（含节标题着色、滚动钳位与极细原生滚动条）
        let box_rect = Rect::new(body.x, y, body.w, (body.bottom() - y).max(60.0));
        ui::draw_bordered_card(
            frame,
            box_rect,
            ui::RADIUS_SURFACE,
            ui::hairline(p),
            ui::soft_surface(p),
            body,
        );
        let viewport = box_rect.inset(14.0, 12.0);
        let content = build_inspector_content(snap, ins.show_tools);
        let mono = Font::mono(app.fonts.ui_small);
        let lines = wrap_font_lines(frame, &content, mono, (viewport.w - 10.0).max(80.0));
        let line_h = 18.0;
        let total_h = lines.len() as f32 * line_h;
        let max_scroll = (total_h - viewport.h).max(0.0);
        ins.scroll = ins.scroll.clamp(0.0, max_scroll);

        let mut bar_info = None;
        frame.within(viewport, |frame| {
            let mut ly = viewport.y - ins.scroll;
            for line in lines.iter() {
                if ly + line_h >= viewport.y && ly <= viewport.bottom() {
                    let trimmed = line.trim_start();
                    let col = if trimmed.starts_with("===") || trimmed.starts_with("##") {
                        p.accent
                    } else if trimmed.starts_with("- ") {
                        p.text
                    } else if trimmed.starts_with("Guidelines:") || trimmed.starts_with("Available tools:") {
                        p.syntax_keyword
                    } else {
                        p.text_muted
                    };
                    let base = ly + (line_h + app.fonts.ui_small * 0.72) / 2.0;
                    frame.text(mono, (viewport.x, base), line, col, viewport);
                }
                ly += line_h;
            }
            if max_scroll > 1.0 && viewport.h > 24.0 {
                let track = Rect::new(
                    viewport.right() - SCROLLBAR_THUMB,
                    viewport.y,
                    SCROLLBAR_THUMB,
                    viewport.h,
                );
                bar_info = Some((track, ins.scroll, total_h, viewport.h));
            }
        });
        if let Some((track, sc, tot, vp)) = bar_info {
            draw_modal_scrollbar(app, frame, track, sc, tot, vp, 0.0, viewport);
        }
    }
    app.agent.modal = Some(modal);
}

/// 构造审查正文或暴露工具列表的文本快照。
fn build_inspector_content(
    snap: &winc_agent::acp::SystemPromptSnapshot,
    show_tools: bool,
) -> String {
    if !show_tools {
        return snap.system_prompt.clone();
    }
    let mut out = String::from("=== 直连工具（每轮固定下发） ===\n");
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
}
