//! `/system-prompt` 系统提示词、上下文前缀估算与工具 Schema 审查弹窗。

use cpui_render::{Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Hover};
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text_small};
use crate::view::agent::markdown::wrap_text_lines;

pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "系统提示词与工具暴露审查 (/system-prompt)");
    let p = &*app.palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let Some(AgentModal::Inspector(ins)) = app.agent.modal.as_ref() else {
        return;
    };

    let body = Rect::new(
        card.x + 16.0,
        top_y,
        (card.w - 32.0).max(120.0),
        (card.bottom() - top_y - 14.0).max(80.0),
    );
    let snap = &ins.snapshot;

    // 1. 顶部元信息摘要
    let meta1 = format!(
        "模型: {} ({}) · 模式: {} · 工具策略: {} · {}",
        snap.model_label,
        snap.api_protocol,
        snap.execution_mode,
        snap.tool_mode,
        if snap.frozen { "KV 前缀已锁定" } else { "实时预览" }
    );
    let m1 = truncate_end(frame, &meta1, app.fonts.ui_small, body.w);
    ui_text_small(frame, app, body.x, Rect::new(body.x, body.y, body.w, 18.0), &m1, p.accent, body);

    let meta2 = format!(
        "静态提示词 {} toks + 直连工具({}) {} toks = 固定前缀 {} toks · 延迟发现 {} 个 · {}",
        snap.system_prompt_tokens,
        snap.direct_tools.len(),
        snap.direct_tools_tokens,
        snap.total_prefix_tokens(),
        snap.deferred_tools.len(),
        snap.skills_summary
    );
    let m2 = truncate_end(frame, &meta2, app.fonts.ui_small, body.w);
    ui_text_small(frame, app, body.x, Rect::new(body.x, body.y + 19.0, body.w, 18.0), &m2, p.text_muted, body);

    // 2. 切换正文 / 工具列表视图按钮
    let toggle_r = Rect::new(body.x, body.y + 42.0, 170.0, 26.0);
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

    // 3. 可滚动正文区域
    let viewport = Rect::new(
        body.x,
        toggle_r.bottom() + 10.0,
        body.w,
        (body.bottom() - (toggle_r.bottom() + 10.0)).max(40.0),
    );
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
    let lines = wrap_text_lines(frame, &content, app.fonts.ui_small, (viewport.w - 8.0).max(60.0));
    frame.within(viewport, |frame| {
        let mut y = viewport.y - ins.scroll;
        for line in &lines {
            if y + 17.0 >= viewport.y && y <= viewport.bottom() {
                ui_text_small(
                    frame,
                    app,
                    viewport.x,
                    Rect::new(viewport.x, y, viewport.w, 17.0),
                    line,
                    p.text,
                    viewport,
                );
            }
            y += 17.0;
        }
    });
}
