//! 【Winc Agent】【`/acp config` 共享 ACP 入口与启动命令 GUI 配置卡片】
//! 提供紧凑克制的原生桌面端配置界面：
//! - 顶栏：默认启动后端状态胶囊 + 共享文件提示 +「+ 新增自定义」按钮
//! - 后端列表：横向流式胶囊切换内置内核、5 个内置 ACP 预设与自定义 ACP 后端
//! - 表单区：后端 ID、显示名称、ACP 入口命令、ACP 启动命令与实时执行命令预览（含可执行探测状态）
//! - 底栏：设为默认、恢复默认/删除、保存配置、保存并切换

use cpui_render::{Color, Font, Frame, Rect};

use super::draw_modal_scrollbar;
use super::route_hub::draw_route_hub_chrome;
use crate::app::agent::acp_panel::{AcpConfigHit, AcpFormField, AcpPanelRow};
use crate::app::agent::{AgentHit, AgentModal, ConnectHit, RouteHubTab};
use crate::app::{App, Focus, Hover};
use crate::field::TextField;
use crate::theme::SCROLLBAR_THUMB;
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::{
    AREA_LINE, ButtonRole, draw_action_button, draw_area_field, draw_bar_field, truncate_end,
    ui_text_small, wrap_area_field,
};
use winc_agent::acp::is_builtin_preset_id;

/// 后端切换胶囊流式布局元数据。
struct BackendPillLayout {
    idx: usize,
    title: String,
    selected: bool,
    available: bool,
    rx: f32,
    ry: f32,
    bw: f32,
}

/// 绘制表单内单列输入框（标签 + 28px 原生输入盒 + 点击聚焦热区）。
#[allow(clippy::too_many_arguments)]
fn draw_acp_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    placeholder: &str,
    tf: &mut TextField,
    field: AcpFormField,
    focused: AcpFormField,
    readonly: bool,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let lbl_r = Rect::new(rect.x, rect.y, rect.w, 16.0);
    let shown_lbl = truncate_end(frame, label, app.fonts.ui_small, rect.w);
    ui_text_small(frame, app, lbl_r.x, lbl_r, &shown_lbl, p.text_muted, clip);

    let box_r = Rect::new(rect.x, rect.y + 18.0, rect.w, 28.0);
    let is_focus = !readonly
        && app.focus == Focus::Agent(crate::app::AgentFocus::Modal)
        && focused == field;
    if box_r.bottom() >= clip.y && box_r.y <= clip.bottom() {
        let input_bg = if readonly {
            ui::tinted_surface(p.popup_bg, p.text_dim, if p.dark { 0.08 } else { 0.05 })
        } else {
            ui::composer_surface(&p)
        };
        let border = if is_focus { p.accent } else { ui::hairline(&p) };
        ui::draw_bordered_card(frame, box_r, 6.0, border, input_bg, clip);
        if readonly {
            let shown = truncate_end(frame, tf.text(), app.fonts.ui_small, (box_r.w - 16.0).max(20.0));
            ui_text_small(
                frame,
                app,
                box_r.x + 8.0,
                box_r,
                &shown,
                p.text_dim,
                box_r.intersect(clip),
            );
        } else {
            let caret = draw_bar_field(app, frame, box_r.inset(8.0, 0.0), tf, placeholder, is_focus);
            if is_focus {
                app.ime.cursor = caret;
            }
            app.hits.agent.push(
                box_r.intersect(clip),
                AgentHit::AcpConfig(AcpConfigHit::Field(field.slot())),
            );
        }
    }
}

/// 绘制表单内多行环境变量输入域（标签 + 64px 原生多行输入盒 + 点击聚焦热区）。
#[allow(clippy::too_many_arguments)]
fn draw_acp_env_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    placeholder: &str,
    tf: &mut TextField,
    focused: AcpFormField,
    clip: Rect,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let lbl_r = Rect::new(rect.x, rect.y, rect.w, 16.0);
    let shown_lbl = truncate_end(frame, label, app.fonts.ui_small, rect.w);
    ui_text_small(frame, app, lbl_r.x, lbl_r, &shown_lbl, p.text_muted, clip);

    let box_r = Rect::new(rect.x, rect.y + 18.0, rect.w, (rect.h - 18.0).max(52.0));
    let is_focus =
        app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && focused == AcpFormField::Env;
    if box_r.bottom() >= clip.y && box_r.y <= clip.bottom() {
        let border = if is_focus { p.accent } else { ui::hairline(&p) };
        ui::draw_bordered_card(frame, box_r, 6.0, border, ui::composer_surface(&p), clip);
        let text_area = Rect::new(
            box_r.x + 8.0,
            box_r.y + 5.0,
            (box_r.w - 16.0).max(40.0),
            (box_r.h - 10.0).max(AREA_LINE),
        );
        let wrap = wrap_area_field(app, frame, text_area.w, tf, is_focus);
        let caret = draw_area_field(
            app,
            frame,
            text_area.intersect(clip),
            tf,
            wrap,
            placeholder,
            is_focus,
        );
        if is_focus {
            app.ime.cursor = caret;
        }
        app.hits.agent.push(
            box_r.intersect(clip),
            AgentHit::AcpConfig(AcpConfigHit::Field(AcpFormField::Env.slot())),
        );
    }
}

/// 绘制 `/acp config` 共享 ACP 入口与启动命令配置浮层。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let (local_count, acp_count, def_backend) = match app.agent.modal.as_ref() {
        Some(AgentModal::AcpConfig(st)) => {
            let local_n = st.local_provider_count;
            let acp_n = st
                .rows
                .iter()
                .filter(|r| matches!(r, AcpPanelRow::External(_)))
                .count();
            (
                local_n,
                acp_n,
                st.config.effective_default_backend().to_owned(),
            )
        }
        _ => return,
    };

    let body = draw_route_hub_chrome(
        app,
        frame,
        card,
        RouteHubTab::Acp,
        local_count,
        acp_count,
        &def_backend,
    );
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let (mx, my) = app.mouse_position();

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::AcpConfig(st) = &mut modal {
        let def_backend = st.config.effective_default_backend().to_owned();

        // 1. 顶部操作条：默认启动路由胶囊 + 共享文件提示 +「+ 新增自定义 ACP」按钮
        let top_bar = Rect::new(body.x, body.y, body.w, 26.0);
        let cy = top_bar.y + top_bar.h / 2.0;
        let def_pill = format!("默认启动：{def_backend}");
        let pill_bg = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.18 } else { 0.11 });
        let pill_bd = ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.36 } else { 0.28 });
        let after_pill = ui::draw_pill_badge(
            app,
            frame,
            top_bar.x,
            cy,
            &def_pill,
            pill_bg,
            Some(pill_bd),
            p.accent,
            body,
        );

        let add_lbl = "+ 新增自定义 ACP";
        let add_btn_w = ui::action_button_w(app, frame, add_lbl, 112.0).min((top_bar.w * 0.52).max(112.0));
        let add_btn = Rect::new(top_bar.right() - add_btn_w, top_bar.y + 1.0, add_btn_w, 24.0);
        let add_hit = AgentHit::AcpConfig(AcpConfigHit::AddCustom);
        draw_action_button(
            app,
            frame,
            add_btn,
            add_lbl,
            ButtonRole::Normal,
            true,
            hover == Some(add_hit),
        );
        app.hits.agent.push(add_btn, add_hit);

        let hint_x = after_pill + 8.0;
        let hint_w = (add_btn.x - hint_x - 8.0).max(20.0);
        if hint_w >= 48.0 {
            let shown_hint = truncate_end(
                frame,
                "共享保存至 models.json -> acp（支持自定义命令）",
                app.fonts.ui_small,
                hint_w,
            );
            ui_text_small(frame, app, hint_x, top_bar, &shown_hint, p.text_dim, body);
        }

        // 2. 底部操作栏与状态提示条布局，中间为可滚动配置内容视口
        let footer_h = 32.0;
        let note_h = if st.status_note.is_some() { 22.0 } else { 0.0 };
        let footer_y = body.bottom() - footer_h;
        let view_top = top_bar.bottom() + 10.0;
        let view_h = (footer_y - note_h - 8.0 - view_top).max(100.0);
        let view_r = Rect::new(body.x, view_top, body.w, view_h);
        let sb_w = 8.0;
        let content_w = (view_r.w - sb_w - 6.0).max(160.0);

        // 先计算流式后端选择器胶囊所需高度
        let pill_h = 26.0;
        let pill_gap_x = 6.0;
        let pill_gap_y = 6.0;
        let mut pill_layouts: Vec<BackendPillLayout> = Vec::new();
        let mut px = 0.0_f32;
        let mut py = 0.0_f32;
        for (idx, row) in st.rows.iter().enumerate() {
            let (id, is_default, available) = match row {
                AcpPanelRow::Builtin => (
                    "本地供应商内核".to_owned(),
                    def_backend == "builtin",
                    true,
                ),
                AcpPanelRow::External(e) => (
                    if e.is_customized {
                        format!("{}*", e.id)
                    } else {
                        e.id.clone()
                    },
                    def_backend == e.id,
                    e.available,
                ),
            };
            let title = if is_default {
                format!("{id} · 默认")
            } else {
                id
            };
            let tw = frame.measure(Font::ui(app.fonts.ui_small), &title);
            let bw = (tw + 28.0).clamp(72.0, content_w);
            if px > 0.0 && px + bw > content_w {
                px = 0.0;
                py += pill_h + pill_gap_y;
            }
            let selected = !st.adding_custom && st.selected_idx == idx;
            pill_layouts.push(BackendPillLayout {
                idx,
                title,
                selected,
                available,
                rx: px,
                ry: py,
                bw,
            });
            px += bw + pill_gap_x;
        }
        let selector_h = if pill_layouts.is_empty() {
            0.0
        } else {
            py + pill_h
        };
        let form_card_h = if st.can_edit_form() { 364.0 } else { 112.0 };
        let total_content_h = 20.0 + selector_h + 12.0 + form_card_h + 6.0;
        let max_scroll = (total_content_h - view_r.h).max(0.0);
        st.scroll = st.scroll.clamp(0.0, max_scroll);

        let mut y = view_r.y - st.scroll;

        // 3. 后端切换胶囊组
        let sec_r = Rect::new(view_r.x, y, content_w, 16.0);
        if sec_r.bottom() >= view_r.y && sec_r.y <= view_r.bottom() {
            ui_text_small(
                frame,
                app,
                sec_r.x,
                sec_r,
                "选择要配置的后端（* 表示已自定义覆盖）",
                p.text_muted,
                view_r,
            );
        }
        y += 20.0;

        for pill in &pill_layouts {
            let r = Rect::new(view_r.x + pill.rx, y + pill.ry, pill.bw, pill_h);
            if r.bottom() >= view_r.y && r.y <= view_r.bottom() {
                let hit = AgentHit::AcpConfig(AcpConfigHit::SelectBackend(pill.idx));
                let hov = hover == Some(hit);
                let bg = if pill.selected {
                    ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.24 } else { 0.14 })
                } else if hov {
                    ui::hover_over(ui::composer_surface(p), p)
                } else {
                    ui::composer_surface(p)
                };
                let bd = if pill.selected {
                    p.accent
                } else if hov {
                    p.accent.alpha(0.55)
                } else {
                    ui::hairline(p)
                };
                let fg = if pill.selected { p.accent } else { p.text };
                ui::draw_bordered_card(frame, r, 6.0, bd, bg, view_r);
                let dot_col = if pill.available {
                    p.git_added
                } else {
                    p.text_dim.alpha(0.45)
                };
                agent_icons::status_dot(
                    frame,
                    (r.x + 9.0, r.y + r.h / 2.0),
                    2.6,
                    dot_col,
                    r.intersect(view_r),
                );
                let shown = truncate_end(frame, &pill.title, app.fonts.ui_small, (r.w - 22.0).max(20.0));
                ui_text_small(frame, app, r.x + 17.0, r, &shown, fg, r.intersect(view_r));
                app.hits.agent.push(r.intersect(view_r), hit);
            }
        }
        y += selector_h + 12.0;

        // 4. 当前选中项表单卡片
        let form_r = Rect::new(view_r.x, y, content_w, form_card_h);
        if form_r.bottom() >= view_r.y && form_r.y <= view_r.bottom() {
            let card_bg = ui::tinted_surface(p.popup_bg, p.text_dim, if p.dark { 0.06 } else { 0.03 });
            ui::draw_bordered_card(frame, form_r, 8.0, ui::hairline(p), card_bg, view_r);
        }

        let fx = form_r.x + 12.0;
        let fw = (form_r.w - 24.0).max(120.0);
        let mut fy = form_r.y + 10.0;

        if !st.can_edit_form() {
            let t_r = Rect::new(fx, fy, fw, 18.0);
            if t_r.bottom() >= view_r.y && t_r.y <= view_r.bottom() {
                ui_text_small(
                    frame,
                    app,
                    fx,
                    t_r,
                    "本地供应商内核 (builtin · sai-kernel)",
                    p.text,
                    view_r,
                );
            }
            fy += 24.0;
            let d_r = Rect::new(fx, fy, fw, 22.0);
            if d_r.bottom() >= view_r.y && d_r.y <= view_r.bottom() {
                let msg = truncate_end(
                    frame,
                    "进程内原生多协议内核，直连已配置的本地/云端供应商；点击下方可设默认或切换至本地供应商页签。",
                    app.fonts.ui_small,
                    fw,
                );
                ui_text_small(frame, app, fx, d_r, &msg, p.text_dim, view_r);
            }
            fy += 28.0;
            let go_lbl = "前往配置本地供应商 →";
            let go_w = ui::action_button_w(app, frame, go_lbl, 152.0).min(fw);
            let go_r = Rect::new(fx, fy, go_w, 26.0);
            if go_r.bottom() >= view_r.y && go_r.y <= view_r.bottom() {
                let go_hit = AgentHit::Connect(ConnectHit::SwitchRouteTab(RouteHubTab::Providers));
                draw_action_button(
                    app,
                    frame,
                    go_r,
                    go_lbl,
                    ButtonRole::Normal,
                    true,
                    hover == Some(go_hit) && go_r.contains(mx, my),
                );
                app.hits.agent.push(go_r.intersect(view_r), go_hit);
            }
        } else {
            let half_gap = 10.0;
            let half_w = ((fw - half_gap) / 2.0).max(70.0);
            let focused = st.focused;
            let adding = st.adding_custom;

            // 第一行并列：后端 ID + 显示名称
            draw_acp_field(
                app,
                frame,
                Rect::new(fx, fy, half_w, 48.0),
                if adding { "后端 ID（必填，如 kimi / my-acp）" } else { "后端 ID（预设只读）" },
                "输入小写英文短标识",
                &mut st.id_field,
                AcpFormField::Id,
                focused,
                !adding,
                view_r,
            );
            draw_acp_field(
                app,
                frame,
                Rect::new(fx + half_w + half_gap, fy, fw - half_w - half_gap, 48.0),
                "显示名称（可选）",
                "留空使用默认名称",
                &mut st.label_field,
                AcpFormField::Label,
                focused,
                false,
                view_r,
            );
            fy += 58.0;

            // 第二行：ACP 入口命令
            draw_acp_field(
                app,
                frame,
                Rect::new(fx, fy, fw, 48.0),
                "ACP 入口命令（可执行程序名或完整路径）",
                "例如 agy / npx / /usr/local/bin/codex-acp / C:\\Tools\\agy.exe",
                &mut st.entry_field,
                AcpFormField::EntryCommand,
                focused,
                false,
                view_r,
            );
            fy += 58.0;

            // 第三行：ACP 启动命令
            draw_acp_field(
                app,
                frame,
                Rect::new(fx, fy, fw, 48.0),
                "ACP 启动命令（子命令与参数；入口留空时按完整命令行解析）",
                "例如 acp / -y @agentclientprotocol/codex-acp / --acp --stdio",
                &mut st.launch_field,
                AcpFormField::LaunchCommand,
                focused,
                false,
                view_r,
            );
            fy += 58.0;

            // 第四行：环境变量 Env（多行 KEY=VALUE，亦支持分号分隔）
            draw_acp_env_field(
                app,
                frame,
                Rect::new(fx, fy, fw, 80.0),
                "环境变量 Env（可选，每行一条 KEY=VALUE 或用 ; 分隔）",
                "例如 HTTP_PROXY=http://127.0.0.1:7890\nOPENAI_BASE_URL=https://api.example.com/v1",
                &mut st.env_field,
                focused,
                view_r,
            );
            fy += 88.0;

            // 第五行：实时实际执行命令预览 + 可用性状态胶囊
            let prev_r = Rect::new(fx, fy, fw, 38.0);
            if prev_r.bottom() >= view_r.y && prev_r.y <= view_r.bottom() {
                let (preview_cmd, available) = st.live_command_preview();
                let (st_lbl, st_col) = if preview_cmd.is_empty() {
                    ("未配置", p.text_dim)
                } else if available {
                    (
                        "入口可用",
                        if p.dark {
                            Color::hex(0x4ADE80)
                        } else {
                            Color::hex(0x16A34A)
                        },
                    )
                } else {
                    ("未找到入口", p.warning)
                };
                let p_bg = ui::tinted_surface(p.popup_bg, st_col, if p.dark { 0.16 } else { 0.10 });
                let p_bd = ui::tinted_surface(p.popup_bg, st_col, if p.dark { 0.34 } else { 0.24 });
                let prev_cy = prev_r.y + 10.0;
                ui_text_small(
                    frame,
                    app,
                    prev_r.x,
                    Rect::new(prev_r.x, prev_r.y, 92.0, 18.0),
                    "实际执行命令",
                    p.text_muted,
                    view_r,
                );
                let _ = ui::draw_pill_badge(
                    app,
                    frame,
                    prev_r.x + 86.0,
                    prev_cy,
                    st_lbl,
                    p_bg,
                    Some(p_bd),
                    st_col,
                    view_r,
                );
                let cmd_line_r = Rect::new(prev_r.x, prev_r.y + 20.0, prev_r.w, 18.0);
                let shown_cmd = if preview_cmd.is_empty() {
                    "(请填写入口命令或启动命令)".to_owned()
                } else {
                    truncate_end(frame, &preview_cmd, app.fonts.ui_small, prev_r.w).into_owned()
                };
                ui_text_small(
                    frame,
                    app,
                    cmd_line_r.x,
                    cmd_line_r,
                    &shown_cmd,
                    if preview_cmd.is_empty() { p.text_dim } else { p.text },
                    view_r,
                );
            }
        }

        // 5. 右侧原生滚动条
        let sb_track = Rect::new(view_r.right() - sb_w, view_r.y, sb_w, view_r.h);
        if max_scroll > 0.5 {
            draw_modal_scrollbar(
                app,
                frame,
                sb_track,
                st.scroll,
                total_content_h,
                view_r.h,
                48.0,
                view_r,
            );
            let _ = SCROLLBAR_THUMB;
        }

        // 6. 状态反馈行（校验错误或保存成功提示）
        if let Some((note, is_err)) = &st.status_note {
            let note_r = Rect::new(body.x, footer_y - note_h - 4.0, body.w, note_h);
            let col = if *is_err { p.error } else { p.accent };
            let shown = truncate_end(frame, note, app.fonts.ui_small, note_r.w);
            ui_text_small(frame, app, note_r.x, note_r, &shown, col, body);
        }

        // 7. 固定底部按钮栏
        let def_hit = AgentHit::AcpConfig(AcpConfigHit::SetDefault);
        let rst_hit = AgentHit::AcpConfig(AcpConfigHit::ResetOrDelete);
        let save_hit = AgentHit::AcpConfig(AcpConfigHit::Save);
        let sw_hit = AgentHit::AcpConfig(AcpConfigHit::SaveAndSwitch);

        let rst_label = if st.adding_custom {
            "取消新增"
        } else if st.can_edit_form() && !is_builtin_preset_id(&st.current_backend_id()) {
            "删除后端"
        } else {
            "恢复默认"
        };

        let foot_gap = 8.0;
        let foot_nat = [
            ui::action_button_w(app, frame, "设为默认", 78.0),
            ui::action_button_w(app, frame, rst_label, 78.0),
            ui::action_button_w(app, frame, "保存配置", 78.0),
            ui::action_button_w(app, frame, "保存并切换", 96.0),
        ];
        let foot_ws = ui::fit_inline_button_widths(&foot_nat, body.w, foot_gap, false);

        let def_r = Rect::new(body.x, footer_y, foot_ws[0], footer_h);
        let rst_r = Rect::new(def_r.right() + foot_gap, footer_y, foot_ws[1], footer_h);
        draw_action_button(
            app,
            frame,
            def_r,
            "设为默认",
            ButtonRole::Normal,
            true,
            hover == Some(def_hit),
        );
        app.hits.agent.push(def_r, def_hit);
        draw_action_button(
            app,
            frame,
            rst_r,
            rst_label,
            ButtonRole::Normal,
            true,
            hover == Some(rst_hit),
        );
        app.hits.agent.push(rst_r, rst_hit);

        let sw_r = Rect::new(body.right() - foot_ws[3], footer_y, foot_ws[3], footer_h);
        let save_r = Rect::new(sw_r.x - foot_gap - foot_ws[2], footer_y, foot_ws[2], footer_h);
        draw_action_button(
            app,
            frame,
            save_r,
            "保存配置",
            ButtonRole::Normal,
            true,
            hover == Some(save_hit),
        );
        app.hits.agent.push(save_r, save_hit);
        draw_action_button(
            app,
            frame,
            sw_r,
            "保存并切换",
            ButtonRole::Primary,
            true,
            hover == Some(sw_hit),
        );
        app.hits.agent.push(sw_r, sw_hit);
    }

    app.agent.modal = Some(modal);
}
