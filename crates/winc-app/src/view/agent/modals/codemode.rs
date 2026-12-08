//! 【Winc Agent】【`/codemode` 持久 JS 沙箱配置 GUI 浮层】
//! 提供紧凑克制的双卡配置视图（与 `sai-tui` 共享 `models.json -> tools`）：
//! 1. 顶部状态条：当前生效模式胶囊与共享热重载说明；
//! 2. 卡片 1（运行模式）：`Direct` / `CodeMode` / `CodeModeOnly` 三态单选卡片；
//! 3. 卡片 2（暴露与沙箱参数）：`deferNonCore` 延迟开关与 `defaultExecYieldTimeMs` 数值输入框（附 `5s`/`10s`/`30s`/`60s` 快捷预设）；
//! 4. 固定底栏：「恢复默认」「取消」与主操作「保存并热重载 (Ctrl/Cmd+S)」。

use cpui_render::{Color, Font, Frame, Rect, Stroke};
use winc_agent::kernel::tools::exposure::ToolMode;

use super::draw_modal_header;
use crate::app::agent::codemode_panel::{CodeModeHit, tool_mode_label_zh};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::icons;
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, truncate_end, ui_text_small,
};

/// 三态工具模式选项元数据（标题、JSON 枚举名、简明说明、对应槽位）。
const MODE_OPTIONS: [(ToolMode, &str, &str, &str, u8); 3] = [
    (
        ToolMode::Direct,
        "关闭 (Direct)",
        "direct",
        "常规直连工具暴露，不注入 QuickJS 沙箱（切回时自动关闭活跃 Cell）",
        0,
    ),
    (
        ToolMode::CodeMode,
        "混合并存 (CodeMode)",
        "code_mode",
        "同时暴露 exec / wait 持久 JS 沙箱与直连业务工具，灵活兼顾单步与编排",
        1,
    ),
    (
        ToolMode::CodeModeOnly,
        "纯沙箱编排 (CodeModeOnly)",
        "code_mode_only",
        "顶层仅保留 exec / wait 与交互发现工具，其余业务工具在 JS Cell 内并发编排",
        2,
    ),
];

/// Yield 毫秒快捷预设芯片定义。
const YIELD_PRESETS: [(&str, u64); 4] = [
    ("5s", 5_000),
    ("10s", 10_000),
    ("30s", 30_000),
    ("60s", 60_000),
];

/// 绘制 `/codemode` 持久 JS 沙箱配置模态窗口。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "Code Mode 持久沙箱配置 (/codemode)");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(180.0),
        (card.bottom() - top_y - 14.0).max(160.0),
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::CodeMode(st) = &mut modal {
        let modal_focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
        let green = if p.dark {
            Color::hex(0x4ADE80)
        } else {
            Color::hex(0x16A34A)
        };

        // 1. 顶部状态胶囊与共享热重载摘要
        let status_r = Rect::new(body.x, body.y, body.w, 22.0);
        let cy = status_r.y + status_r.h / 2.0;
        let pill_lbl = tool_mode_label_zh(st.mode);
        let pill_col = match st.mode {
            ToolMode::Direct => p.text_muted,
            ToolMode::CodeMode => green,
            ToolMode::CodeModeOnly => p.accent,
        };
        let pill_bg = ui::tinted_surface(p.popup_bg, pill_col, if p.dark { 0.18 } else { 0.11 });
        let pill_bd = ui::tinted_surface(p.popup_bg, pill_col, if p.dark { 0.36 } else { 0.28 });
        let after_pill = ui::draw_pill_badge(
            app,
            frame,
            status_r.x,
            cy,
            pill_lbl,
            pill_bg,
            Some(pill_bd),
            pill_col,
            body,
        );
        let summary_w = (status_r.right() - after_pill - 10.0).max(40.0);
        let summary = truncate_end(
            frame,
            "与 sai-tui 共享 models.json -> tools · 仅对内置内核生效，保存立即热重载",
            app.fonts.ui_small,
            summary_w,
        );
        ui_text_small(
            frame,
            app,
            after_pill + 8.0,
            status_r,
            &summary,
            p.text_dim,
            body,
        );

        // 2. 卡片 1：三态工具暴露模式单选卡片
        let mode_card = Rect::new(body.x, status_r.bottom() + 8.0, body.w, 180.0);
        ui::draw_bordered_card(
            frame,
            mode_card,
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            body,
        );
        let mi = mode_card.inset(12.0, 9.0);
        let sec_lbl = Rect::new(mi.x, mi.y, mi.w, 18.0);
        ui_text_small(
            frame,
            app,
            sec_lbl.x,
            sec_lbl,
            "工具暴露模式 (tools.mode)",
            p.text_muted,
            body,
        );

        let mono_font = Font::mono(app.fonts.ui_small);
        let mut opt_y = mi.y + 22.0;
        for (mode, title, tag, desc, slot) in MODE_OPTIONS {
            let row_r = Rect::new(mi.x, opt_y, mi.w, 42.0);
            let selected = st.mode == mode;
            let hit = AgentHit::CodeMode(CodeModeHit::SelectMode(slot));
            let hov = hover == Some(hit);
            let bg = if selected {
                ui::tinted_surface(ui::elevated_surface(p), p.accent, if p.dark { 0.14 } else { 0.08 })
            } else if hov {
                p.hover
            } else {
                ui::elevated_surface(p)
            };
            let bd = if selected {
                p.accent.alpha(if p.dark { 0.65 } else { 0.55 })
            } else if hov {
                ui::hairline(p)
            } else {
                ui::soft_divider(p)
            };
            ui::draw_bordered_card(frame, row_r, 6.0, bd, bg, body);

            // 单选圆环指示器
            let rcx = row_r.x + 14.0;
            let rcy = row_r.y + row_r.h / 2.0;
            let ring_col = if selected { p.accent } else { p.text_dim.alpha(0.6) };
            frame.stroke(
                &[Stroke::Arc(rcx, rcy, 5.2, -std::f32::consts::PI, std::f32::consts::PI)],
                1.25,
                ring_col,
                row_r,
            );
            if selected {
                frame.rect_clipped(
                    Rect::new(rcx - 2.6, rcy - 2.6, 5.2, 5.2),
                    2.6,
                    p.accent,
                    row_r,
                );
            }

            let text_x = row_r.x + 28.0;
            let tag_w = frame.measure(mono_font, tag) + 8.0;
            let title_r = Rect::new(text_x, row_r.y + 4.0, (row_r.w - 36.0 - tag_w).max(60.0), 17.0);
            let shown_title = truncate_end(frame, title, app.fonts.ui_small, title_r.w);
            ui_text_small(
                frame,
                app,
                title_r.x,
                title_r,
                &shown_title,
                if selected { p.text } else { p.text_muted },
                row_r,
            );
            let tag_x = row_r.right() - tag_w - 4.0;
            let tag_base = title_r.y + (title_r.h + app.fonts.ui_small * 0.72) / 2.0;
            frame.text(
                mono_font,
                (tag_x, tag_base),
                tag,
                if selected { p.accent } else { p.text_dim },
                row_r,
            );

            let desc_r = Rect::new(text_x, row_r.y + 21.0, (row_r.w - 36.0).max(60.0), 16.0);
            let shown_desc = truncate_end(frame, desc, app.fonts.ui_small, desc_r.w);
            ui_text_small(frame, app, desc_r.x, desc_r, &shown_desc, p.text_dim, row_r);

            app.hits.agent.push(row_r, hit);
            opt_y += 48.0;
        }

        // 3. 卡片 2：非核心工具延迟暴露开关与默认 exec yield 等待时长
        let param_card = Rect::new(body.x, mode_card.bottom() + 10.0, body.w, 128.0);
        ui::draw_bordered_card(
            frame,
            param_card,
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            body,
        );
        let pi = param_card.inset(12.0, 9.0);

        // 3.1 deferNonCore 复选开关行
        let defer_r = Rect::new(pi.x, pi.y, pi.w, 36.0);
        let defer_hit = AgentHit::CodeMode(CodeModeHit::ToggleDeferNonCore);
        let defer_hov = hover == Some(defer_hit);
        draw_button(frame, p, defer_r, body, defer_hov, false);
        icons::checkbox(
            frame,
            (defer_r.x + 10.0, defer_r.y + 11.0),
            st.defer_non_core.then_some(true),
            p.accent_fill,
            p.text_dim.alpha(0.65),
            p.text_on_accent,
            defer_r,
        );
        let defer_title_r = Rect::new(defer_r.x + 24.0, defer_r.y + 1.0, (defer_r.w - 28.0).max(60.0), 18.0);
        let shown_defer = truncate_end(
            frame,
            "延迟暴露非核心工具 (tools.deferNonCore)",
            app.fonts.ui_small,
            defer_title_r.w,
        );
        ui_text_small(frame, app, defer_title_r.x, defer_title_r, &shown_defer, p.text, defer_r);
        let defer_sub_r = Rect::new(defer_r.x + 24.0, defer_r.y + 18.0, (defer_r.w - 28.0).max(60.0), 16.0);
        let shown_defer_sub = truncate_end(
            frame,
            "压缩首轮系统提示词前缀 Token，按需通过 tool_search 或沙箱按名调用",
            app.fonts.ui_small,
            defer_sub_r.w,
        );
        ui_text_small(
            frame,
            app,
            defer_sub_r.x,
            defer_sub_r,
            &shown_defer_sub,
            p.text_dim,
            defer_r,
        );
        app.hits.agent.push(defer_r, defer_hit);

        // 3.2 分隔线 + defaultExecYieldTimeMs 数值输入与快捷预设芯片
        let div_y = defer_r.bottom() + 6.0;
        frame.rect_clipped(
            Rect::new(pi.x, div_y, pi.w, 1.0),
            0.0,
            ui::soft_divider(p),
            body,
        );

        let yield_head_y = div_y + 7.0;
        let chip_font = Font::ui(app.fonts.ui_small);
        let mut chip_ws = [0.0_f32; 4];
        let mut total_chips_w = 0.0_f32;
        for (i, (lbl, _)) in YIELD_PRESETS.iter().enumerate() {
            let w = (frame.measure(chip_font, lbl) + 14.0).round();
            chip_ws[i] = w;
            total_chips_w += w + if i > 0 { 6.0 } else { 0.0 };
        }
        let yield_lbl_w = (pi.w - total_chips_w - 8.0).max(60.0);
        let yield_lbl_r = Rect::new(pi.x, yield_head_y, yield_lbl_w, 20.0);
        let shown_yield_lbl = truncate_end(
            frame,
            "默认 Exec Yield 等待时长 (ms · 500..=300000)",
            app.fonts.ui_small,
            yield_lbl_w,
        );
        ui_text_small(
            frame,
            app,
            yield_lbl_r.x,
            yield_lbl_r,
            &shown_yield_lbl,
            if st.yield_focused { p.text } else { p.text_muted },
            body,
        );

        let cur_ms = st.yield_ms.text().trim().parse::<u64>().ok();
        let mut cx = pi.right() - total_chips_w;
        for (i, (lbl, ms)) in YIELD_PRESETS.iter().enumerate() {
            let cw = chip_ws[i];
            let cr = Rect::new(cx, yield_head_y, cw, 20.0);
            let hit = AgentHit::CodeMode(CodeModeHit::PresetYield(*ms));
            let hov = hover == Some(hit);
            let active = cur_ms == Some(*ms);
            let chip_bd = if active {
                p.accent
            } else if hov {
                p.accent.alpha(0.70)
            } else {
                ui::soft_divider(p)
            };
            let chip_bg = if active {
                let alpha = if hov {
                    if p.dark { 0.24 } else { 0.16 }
                } else if p.dark {
                    0.16
                } else {
                    0.10
                };
                ui::tinted_surface(ui::elevated_surface(p), p.accent, alpha)
            } else if hov {
                ui::hover_over(ui::elevated_surface(p), p)
            } else {
                ui::elevated_surface(p)
            };
            ui::draw_bordered_card(frame, cr, 5.0, chip_bd, chip_bg, body);
            ui_text_small(
                frame,
                app,
                cr.x + 7.0,
                cr,
                lbl,
                if active { p.accent } else if hov { p.text } else { p.text_muted },
                cr,
            );
            app.hits.agent.push(cr, hit);
            cx += cw + 6.0;
        }

        let field_box = Rect::new(pi.x, yield_head_y + 24.0, pi.w, 28.0);
        let field_focus = modal_focused && st.yield_focused;
        ui::draw_bordered_card(
            frame,
            field_box,
            6.0,
            if field_focus { p.accent } else { ui::hairline(p) },
            ui::composer_surface(p),
            body,
        );
        let caret = draw_bar_field(
            app,
            frame,
            field_box.inset(8.0, 0.0),
            &mut st.yield_ms,
            "默认 10000（留空恢复默认）",
            field_focus,
        );
        if field_focus {
            app.ime.cursor = caret;
        }
        app.hits
            .agent
            .push(field_box, AgentHit::CodeMode(CodeModeHit::YieldField));

        // 4. 固定底部按钮栏与可选状态反馈行
        let footer_h = 34.0;
        let note_h = if st.status_note.is_some() { 22.0 } else { 0.0 };
        let footer_y = body.bottom() - footer_h;

        if let Some((note, is_err)) = &st.status_note {
            let nr = Rect::new(body.x, footer_y - note_h - 2.0, body.w, 20.0);
            let shown = truncate_end(frame, note, app.fonts.ui_small, nr.w);
            let col = if *is_err { p.error } else { p.text_muted };
            ui_text_small(frame, app, nr.x, nr, &shown, col, body);
        }

        frame.rect_clipped(
            Rect::new(body.x, footer_y - 4.0, body.w, 1.0),
            0.0,
            ui::soft_divider(p),
            body,
        );
        let foot_ws = ui::fit_inline_button_widths(
            &[
                ui::action_button_w(app, frame, "恢复默认", 88.0),
                ui::action_button_w(app, frame, "取消", 64.0),
                ui::action_button_w(app, frame, "保存并热重载", 120.0),
            ],
            body.w,
            8.0,
            false,
        );
        let reset_r = Rect::new(body.x, footer_y + 2.0, foot_ws[0], 28.0);
        let reset_hit = AgentHit::CodeMode(CodeModeHit::ResetDefaults);
        draw_action_button(
            app,
            frame,
            reset_r,
            "恢复默认",
            ButtonRole::Normal,
            true,
            hover == Some(reset_hit),
        );
        app.hits.agent.push(reset_r, reset_hit);

        let save_w = foot_ws[2];
        let save_r = Rect::new(body.right() - save_w, footer_y + 2.0, save_w, 28.0);
        let save_hit = AgentHit::CodeMode(CodeModeHit::Save);
        draw_action_button(
            app,
            frame,
            save_r,
            "保存并热重载",
            ButtonRole::Primary,
            true,
            hover == Some(save_hit),
        );
        app.hits.agent.push(save_r, save_hit);

        let cancel_w = foot_ws[1];
        let cancel_r = Rect::new(save_r.x - cancel_w - 8.0, footer_y + 2.0, cancel_w, 28.0);
        let cancel_hit = AgentHit::CodeMode(CodeModeHit::Cancel);
        draw_action_button(
            app,
            frame,
            cancel_r,
            "取消",
            ButtonRole::Normal,
            true,
            hover == Some(cancel_hit),
        );
        app.hits.agent.push(cancel_r, cancel_hit);
    }

    app.agent.modal = Some(modal);
}
