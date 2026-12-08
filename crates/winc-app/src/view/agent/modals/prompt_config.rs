//! 【Winc Agent】【`/prompt-config` 内置提示词配置 GUI 浮层】
//! 提供紧凑克制的双卡配置视图（与 `sai-tui` 共享 `models.json`）：
//! 1. 顶部状态条：展示「已自定义 / 内核默认」状态胶囊与 KV 缓存无损热重载说明；
//! 2. 卡片 1（外部指令文件路径）：单行输入 + `AGENTS.md` / `CLAUDE.md` / `清空` 快捷按钮 + 实时磁盘存在性与字符数预览；
//! 3. 卡片 2（开头内置系统提示词）：多行可滚动编辑器（`draw_area_field` + 原生滚动条）+ 字符数统计；
//! 4. 固定底栏：「恢复默认」「取消」与主操作「保存并热重载 (Ctrl/Cmd+S)」。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::kernel::agent::prompt::MAX_BASE_PROMPT_CHARS;

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::prompt_config_panel::{PromptConfigField, PromptConfigHit};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::ui;
use crate::view::{
    AREA_LINE, ButtonRole, draw_action_button, draw_area_field, draw_bar_field, truncate_end,
    ui_text_small, wrap_area_field,
};

/// 绘制 `/prompt-config`（`/prompt`）内置提示词配置模态窗口。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "内置提示词配置 (/prompt-config)");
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

    if let AgentModal::PromptConfig(st) = &mut modal {
        let preview = st.inspect_instruction_file();
        let is_custom = st.is_base_customized();
        let char_count = st.base_char_count();
        let modal_focused = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);

        // 1. 顶部状态胶囊与共享热重载摘要
        let status_r = Rect::new(body.x, body.y, body.w, 22.0);
        let cy = status_r.y + status_r.h / 2.0;
        let (pill_lbl, pill_col) = if is_custom {
            ("开头已自定义", p.accent)
        } else {
            (
                "内核默认",
                if p.dark {
                    Color::hex(0x4ADE80)
                } else {
                    Color::hex(0x16A34A)
                },
            )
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
            "与 sai-tui 共享 models.json · 保存原地热重载，不击穿 KV 缓存",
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

        // 2. 卡片 1：外部指令文件路径（单行输入框 + 快捷预设按钮 + 实时磁盘解析预览）
        let file_card = Rect::new(body.x, status_r.bottom() + 8.0, body.w, 94.0);
        ui::draw_bordered_card(
            frame,
            file_card,
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            body,
        );
        let fi = file_card.inset(12.0, 9.0);

        // 2.1 标签与右侧快捷预设按钮（AGENTS.md / CLAUDE.md / 清空）
        let chip_font = Font::ui(app.fonts.ui_small);
        let presets: [(&str, PromptConfigHit); 3] = [
            ("AGENTS.md", PromptConfigHit::PresetAgentsMd),
            ("CLAUDE.md", PromptConfigHit::PresetClaudeMd),
            ("清空", PromptConfigHit::ClearFile),
        ];
        let mut chip_widths = [0.0_f32; 3];
        let mut total_chips_w = 0.0_f32;
        for (idx, (lbl, _)) in presets.iter().enumerate() {
            let w = (frame.measure(chip_font, lbl) + 14.0).round();
            chip_widths[idx] = w;
            total_chips_w += w + if idx > 0 { 6.0 } else { 0.0 };
        }
        let lbl_w = (fi.w - total_chips_w - 8.0).max(60.0);
        let lbl_r = Rect::new(fi.x, fi.y, lbl_w, 20.0);
        let shown_file_lbl = truncate_end(
            frame,
            "外部指令文件路径 (instructionFile · 相对工作区或 ~/ 绝对路径)",
            app.fonts.ui_small,
            lbl_w,
        );
        ui_text_small(
            frame,
            app,
            lbl_r.x,
            lbl_r,
            &shown_file_lbl,
            if st.focused == PromptConfigField::InstructionFile {
                p.text
            } else {
                p.text_muted
            },
            body,
        );
        let mut cx = fi.right() - total_chips_w;
        for (idx, (lbl, action)) in presets.iter().enumerate() {
            let cw = chip_widths[idx];
            let cr = Rect::new(cx, fi.y, cw, 20.0);
            let hit = AgentHit::PromptConfig(*action);
            let hov = hover == Some(hit);
            ui::draw_bordered_card(
                frame,
                cr,
                5.0,
                if hov {
                    p.accent.alpha(0.75)
                } else {
                    ui::soft_divider(p)
                },
                if hov {
                    ui::hover_over(ui::elevated_surface(p), p)
                } else {
                    ui::elevated_surface(p)
                },
                body,
            );
            ui_text_small(
                frame,
                app,
                cr.x + 7.0,
                cr,
                lbl,
                if hov { p.text } else { p.text_muted },
                cr,
            );
            app.hits.agent.push(cr, hit);
            cx += cw + 6.0;
        }

        // 2.2 外部指令文件路径 28px 单行输入框
        let file_box = Rect::new(fi.x, fi.y + 24.0, fi.w, 28.0);
        let file_focus = modal_focused && st.focused == PromptConfigField::InstructionFile;
        ui::draw_bordered_card(
            frame,
            file_box,
            6.0,
            if file_focus { p.accent } else { ui::hairline(p) },
            ui::composer_surface(p),
            body,
        );
        let file_caret = draw_bar_field(
            app,
            frame,
            file_box.inset(8.0, 0.0),
            &mut st.instruction_file,
            "例如 AGENTS.md、CLAUDE.md 或 ~/.config/rules.md（留空禁用）",
            file_focus,
        );
        if file_focus {
            app.ime.cursor = file_caret;
        }
        app.hits.agent.push(
            file_box,
            AgentHit::PromptConfig(PromptConfigHit::Field(
                PromptConfigField::InstructionFile.slot(),
            )),
        );

        // 2.3 实时磁盘存在性与字符数状态行
        let prev_r = Rect::new(fi.x, file_box.bottom() + 6.0, fi.w, 16.0);
        let configured_path = st.instruction_file.text().trim();
        let (prev_text, prev_col) = if configured_path.is_empty() {
            (
                "未配置外部指令文件（留空则不自动注入项目规范文件）".to_owned(),
                p.text_dim,
            )
        } else if preview.exists {
            let resolved = preview
                .resolved_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            (
                format!("已就绪 · {} 字符 · {resolved}", preview.char_count),
                if p.dark {
                    Color::hex(0x4ADE80)
                } else {
                    Color::hex(0x16A34A)
                },
            )
        } else {
            let resolved = preview
                .resolved_path
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| configured_path.to_owned());
            (
                format!("未找到文件（仍可保存，创建后生效）：{resolved}"),
                p.warning,
            )
        };
        let shown_prev = truncate_end(frame, &prev_text, app.fonts.ui_small, prev_r.w);
        ui_text_small(frame, app, prev_r.x, prev_r, &shown_prev, prev_col, body);

        // 3. 固定底部按钮栏与状态反馈行位置测算
        let footer_h = 34.0;
        let note_h = if st.status_note.is_some() { 22.0 } else { 0.0 };
        let footer_y = body.bottom() - footer_h;

        // 4. 卡片 2：开头内置系统提示词多行编辑区（占据中间全部剩余空间）
        let base_top = file_card.bottom() + 10.0;
        let base_card_h = (footer_y - note_h - 8.0 - base_top).max(110.0);
        let base_card = Rect::new(body.x, base_top, body.w, base_card_h);
        ui::draw_bordered_card(
            frame,
            base_card,
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            body,
        );
        let bi = base_card.inset(12.0, 9.0);

        let count_lbl = format!(
            "{char_count}/{MAX_BASE_PROMPT_CHARS} 字符 · {}",
            if is_custom { "已自定义" } else { "默认" }
        );
        let count_w = frame.measure(chip_font, &count_lbl);
        let base_lbl_w = (bi.w - count_w - 10.0).max(80.0);
        let base_lbl_r = Rect::new(bi.x, bi.y, base_lbl_w, 18.0);
        let shown_base_lbl = truncate_end(
            frame,
            "开头内置系统提示词 (basePrompt · 工具/环境/技能由内核自动组装)",
            app.fonts.ui_small,
            base_lbl_w,
        );
        ui_text_small(
            frame,
            app,
            base_lbl_r.x,
            base_lbl_r,
            &shown_base_lbl,
            if st.focused == PromptConfigField::BasePrompt {
                p.text
            } else {
                p.text_muted
            },
            body,
        );
        let count_col = if char_count > MAX_BASE_PROMPT_CHARS {
            p.error
        } else if is_custom {
            p.accent
        } else {
            p.text_dim
        };
        ui_text_small(
            frame,
            app,
            bi.right() - count_w,
            Rect::new(bi.right() - count_w, bi.y, count_w, 18.0),
            &count_lbl,
            count_col,
            body,
        );

        // 4.1 多行输入框外框、折行测算与原生滚动条
        let editor_box = Rect::new(
            bi.x,
            bi.y + 22.0,
            bi.w,
            (bi.bottom() - (bi.y + 22.0)).max(56.0),
        );
        let base_focus = modal_focused && st.focused == PromptConfigField::BasePrompt;
        ui::draw_bordered_card(
            frame,
            editor_box,
            6.0,
            if base_focus { p.accent } else { ui::hairline(p) },
            ui::composer_surface(p),
            body,
        );
        let sb_reserve = SCROLLBAR_THUMB + 6.0;
        let text_area = Rect::new(
            editor_box.x + 8.0,
            editor_box.y + 6.0,
            (editor_box.w - 16.0 - sb_reserve).max(80.0),
            (editor_box.h - 12.0).max(AREA_LINE),
        );
        let wrap = wrap_area_field(app, frame, text_area.w, &mut st.base_prompt, base_focus);
        let content_px = wrap.lines().max(1) as f32 * AREA_LINE;
        let base_caret = draw_area_field(
            app,
            frame,
            text_area,
            &mut st.base_prompt,
            wrap,
            "留空将自动恢复内核默认开头系统提示词…",
            base_focus,
        );
        if base_focus {
            app.ime.cursor = base_caret;
        }
        let sb_track = Rect::new(
            editor_box.right() - SCROLLBAR_THUMB - 4.0,
            editor_box.y + 5.0,
            SCROLLBAR_THUMB,
            (editor_box.h - 10.0).max(20.0),
        );
        draw_modal_scrollbar(
            app,
            frame,
            sb_track,
            st.base_prompt.view.scroll,
            content_px,
            text_area.h,
            AREA_LINE,
            editor_box,
        );
        app.hits.agent.push(
            Rect::new(
                editor_box.x,
                editor_box.y,
                (editor_box.w - sb_reserve).max(40.0),
                editor_box.h,
            ),
            AgentHit::PromptConfig(PromptConfigHit::Field(
                PromptConfigField::BasePrompt.slot(),
            )),
        );

        // 5. 校验/保存状态反馈行
        if let Some((note, is_err)) = &st.status_note {
            let nr = Rect::new(body.x, footer_y - note_h - 2.0, body.w, 20.0);
            let shown = truncate_end(frame, note, app.fonts.ui_small, nr.w);
            let col = if *is_err { p.error } else { p.text_muted };
            ui_text_small(frame, app, nr.x, nr, &shown, col, body);
        }

        // 6. 固定底栏操作区（左：恢复默认；右：取消 + 保存并热重载）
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
        let reset_hit = AgentHit::PromptConfig(PromptConfigHit::ResetBase);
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
        let save_hit = AgentHit::PromptConfig(PromptConfigHit::Save);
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
        let cancel_hit = AgentHit::PromptConfig(PromptConfigHit::Cancel);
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
