//! 【Winc Agent】【`/skills` 技能暴露策略配置面板】提供四态分布统计条、内置/外部默认档切换、
//! 来源筛选与搜索、单技能 4 态暴露档分段控制（索引 / 仅名 / Jev / 隐藏）及一键重置与热重载。

use cpui_render::{Color, Font, Frame, Rect};
use winc_agent::completion::SkillSource;
use winc_agent::kernel::tools::skill_policy::SkillExposure;

use super::{draw_modal_header, draw_modal_scrollbar};
use crate::app::agent::skills_panel::{SKILL_EXPOSURE_OPTIONS, SkillsSourceFilter};
use crate::app::agent::{AgentHit, AgentModal};
use crate::app::{App, Focus, Hover};
use crate::theme::{Palette, SCROLLBAR_THUMB};
use crate::view::agent::ui;
use crate::view::{
    ButtonRole, draw_action_button, draw_bar_field, draw_button, field_box, truncate_end, ui_text,
    ui_text_small,
};

/// 技能列表单行高度（逻辑像素）。
const SKILL_ROW_H: f32 = 46.0;
/// 四态分段控制器总宽与单格宽度（逻辑像素）。
const SEG_TOTAL_W: f32 = 166.0;

/// 返回四种技能暴露档位在当前深浅主题下的柔和语义强调色。
fn exposure_accent(p: &Palette, exp: SkillExposure) -> Color {
    match exp {
        SkillExposure::Index => p.accent,
        SkillExposure::NameOnly => {
            if p.dark {
                Color::hex(0x94A3B8)
            } else {
                Color::hex(0x475569)
            }
        }
        SkillExposure::JevRoute => {
            if p.dark {
                Color::hex(0xA78BFA)
            } else {
                Color::hex(0x7C3AED)
            }
        }
        SkillExposure::Hidden => p.error,
    }
}

/// 绘制紧凑四态分段控制器（`索引 | 仅名 | Jev | 隐藏`），供来源默认档与单技能行共用。
#[allow(clippy::too_many_arguments)]
fn draw_exposure_segment(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    rect: Rect,
    active: SkillExposure,
    hover: Option<AgentHit>,
    hit_for_slot: impl Fn(u8) -> AgentHit,
    clip: Rect,
) {
    ui::draw_bordered_card(
        frame,
        rect,
        6.0,
        ui::soft_divider(p),
        ui::soft_surface(p),
        clip,
    );
    let inner_w = (rect.w - 4.0).max(24.0);
    let seg_w = inner_w / 4.0;
    let font = Font::ui(10.5);
    let m = frame.metrics(font);

    for (slot_idx, exp) in SKILL_EXPOSURE_OPTIONS.iter().enumerate() {
        let slot = slot_idx as u8;
        let r = Rect::new(
            rect.x + 2.0 + slot_idx as f32 * seg_w,
            rect.y + 2.0,
            seg_w,
            rect.h - 4.0,
        );
        let hit = hit_for_slot(slot);
        let is_active = active == *exp;
        let is_hov = hover == Some(hit);
        let accent = exposure_accent(p, *exp);

        if is_active {
            let bg = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.24 } else { 0.14 });
            let bd = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.55 } else { 0.42 });
            ui::draw_bordered_card(frame, r, 4.5, bd, bg, clip);
        } else if is_hov {
            frame.rect_clipped(r, 4.5, p.hover, clip);
        }

        let lbl = truncate_end(frame, exp.label_zh(), 10.5, (r.w - 4.0).max(12.0));
        let lw = frame.measure(font, &lbl);
        let tx = (r.x + (r.w - lw) / 2.0).max(r.x + 2.0);
        let ty = r.y + (r.h - m.ascent - m.descent) / 2.0 + m.ascent;
        let col = if is_active {
            if p.dark { accent } else { p.text }
        } else if is_hov {
            p.text
        } else {
            p.text_dim
        };
        frame.text(font, (tx, ty), &lbl, col, r.intersect(clip));
        app.hits.agent.push(r.intersect(clip), hit);
    }
}

/// 绘制 `/skills` 技能暴露策略交互配置浮层。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 居中或锚定的浮卡外框矩形
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let top_y = draw_modal_header(app, frame, card, "技能暴露策略配置 (/skills)");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let body = Rect::new(
        card.x + 18.0,
        top_y,
        (card.w - 36.0).max(160.0),
        (card.bottom() - top_y - 14.0).max(120.0),
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };

    if let AgentModal::Skills(st) = &mut modal {
        let counts = st.counts();

        // 1. 顶部四态分布统计条 + 实时持久化提示
        let stat_r = Rect::new(body.x, body.y, body.w, 22.0);
        let mut sx = stat_r.x;
        let scy = stat_r.y + stat_r.h / 2.0;
        for (exp, cnt) in [
            (SkillExposure::Index, counts.index),
            (SkillExposure::NameOnly, counts.name_only),
            (SkillExposure::JevRoute, counts.jev_route),
            (SkillExposure::Hidden, counts.hidden),
        ] {
            let lbl = format!("{} {cnt}", exp.label_zh());
            let accent = exposure_accent(p, exp);
            let bg = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.18 } else { 0.10 });
            let bd = ui::tinted_surface(p.popup_bg, accent, if p.dark { 0.36 } else { 0.25 });
            let right = ui::draw_pill_badge(app, frame, sx, scy, &lbl, bg, Some(bd), accent, body);
            sx = right + 6.0;
        }
        let hint_w = (stat_r.right() - sx - 8.0).max(0.0);
        if hint_w > 90.0 {
            let hint = truncate_end(frame, "修改即时写入 models.json 并热重载", app.fonts.ui_small, hint_w);
            let hw = frame.measure(Font::ui(app.fonts.ui_small), &hint);
            ui_text_small(
                frame,
                app,
                stat_r.right() - hw,
                stat_r,
                &hint,
                p.text_dim,
                body,
            );
        }

        // 2. 来源默认暴露策略双行卡片（内置技能默认档 / 外部技能默认档）
        let defaults_card = Rect::new(body.x, stat_r.bottom() + 8.0, body.w, 70.0);
        ui::draw_bordered_card(
            frame,
            defaults_card,
            8.0,
            ui::soft_divider(p),
            ui::soft_surface(p),
            body,
        );
        let builtin_eff = st.policy.builtin_default.unwrap_or(SkillExposure::Index);
        let external_eff = st.policy.external_default.unwrap_or(SkillExposure::Index);

        for (row_i, (title, sub, is_builtin, eff)) in [
            ("内置技能默认档", "sai 内嵌技能", true, builtin_eff),
            ("外部技能默认档", "工作区与用户目录", false, external_eff),
        ]
        .into_iter()
        .enumerate()
        {
            let ry = defaults_card.y + 4.0 + row_i as f32 * 32.0;
            if row_i > 0 {
                frame.rect_clipped(
                    Rect::new(defaults_card.x + 10.0, ry - 1.0, defaults_card.w - 20.0, 1.0),
                    0.0,
                    ui::soft_divider(p),
                    defaults_card,
                );
            }
            let row_r = Rect::new(defaults_card.x + 10.0, ry, defaults_card.w - 20.0, 30.0);
            let seg_w = SEG_TOTAL_W.min(row_r.w * 0.52);
            let seg_r = Rect::new(row_r.right() - seg_w, row_r.y + 3.0, seg_w, 24.0);
            let lbl_w = (seg_r.x - row_r.x - 8.0).max(40.0);
            ui_text_small(
                frame,
                app,
                row_r.x,
                row_r,
                title,
                p.text,
                Rect::new(row_r.x, row_r.y, lbl_w, row_r.h),
            );
            let tw = frame.measure(Font::ui(app.fonts.ui_small), title);
            if lbl_w > tw + 36.0 {
                let shown_sub = truncate_end(frame, sub, app.fonts.ui_small, lbl_w - tw - 10.0);
                ui_text_small(
                    frame,
                    app,
                    row_r.x + tw + 8.0,
                    row_r,
                    &shown_sub,
                    p.text_dim,
                    Rect::new(row_r.x, row_r.y, lbl_w, row_r.h),
                );
            }
            draw_exposure_segment(
                app,
                frame,
                p,
                seg_r,
                eff,
                hover,
                |slot| AgentHit::SkillsDefaultExposure(is_builtin, slot),
                body,
            );
        }

        // 3. 搜索框 + 来源筛选分段胶囊（全部 / 内置 / 外部）
        let filter_y = defaults_card.bottom() + 10.0;
        let filter_h = 28.0;
        let tabs_w = 148.0_f32.min(body.w * 0.42);
        let search_w = (body.w - tabs_w - 8.0).max(80.0);
        let search_r = Rect::new(body.x, filter_y, search_w, filter_h);
        let is_focus = app.focus == Focus::Agent(crate::app::AgentFocus::Modal);
        field_box(app, frame, search_r, p.popup_bg, is_focus, false);
        let caret = draw_bar_field(
            app,
            frame,
            search_r.inset(8.0, 0.0),
            &mut st.filter,
            "搜索技能名称或描述...",
            is_focus,
        );
        if is_focus {
            app.ime.cursor = caret;
        }
        app.hits.agent.push(search_r, AgentHit::SkillsSearchField);

        let tabs_r = Rect::new(search_r.right() + 8.0, filter_y, tabs_w, filter_h);
        ui::draw_bordered_card(frame, tabs_r, 6.0, ui::soft_divider(p), ui::soft_surface(p), body);
        let tw_each = (tabs_r.w - 4.0) / 3.0;
        let cur_slot = st.source_filter.slot();
        let tab_font = Font::ui(11.0);
        let tm = frame.metrics(tab_font);
        for (slot, lbl) in [(0u8, "全部"), (1u8, "内置"), (2u8, "外部")] {
            let tr = Rect::new(
                tabs_r.x + 2.0 + slot as f32 * tw_each,
                tabs_r.y + 2.0,
                tw_each,
                tabs_r.h - 4.0,
            );
            let hit = AgentHit::SkillsSourceFilter(slot);
            let active = cur_slot == slot;
            let hov = hover == Some(hit);
            if active {
                ui::draw_bordered_card(frame, tr, 4.5, ui::soft_divider(p), p.popup_bg, body);
            } else if hov {
                frame.rect_clipped(tr, 4.5, p.hover, body);
            }
            let lw = frame.measure(tab_font, lbl);
            frame.text(
                tab_font,
                (
                    tr.x + (tr.w - lw) / 2.0,
                    tr.y + (tr.h - tm.ascent - tm.descent) / 2.0 + tm.ascent,
                ),
                lbl,
                if active { p.text } else { p.text_dim },
                body,
            );
            app.hits.agent.push(tr, hit);
        }

        // 4. 底部操作栏锚定，中间区域分配给可滚动技能列表
        let footer_h = 34.0;
        let footer_y = body.bottom() - footer_h;
        let list_top = search_r.bottom() + 8.0;
        let list_r = Rect::new(body.x, list_top, body.w, (footer_y - 8.0 - list_top).max(44.0));
        let list_clip = list_r.intersect(body);

        let filtered = st.filtered_indices();
        let content_h = (filtered.len() as f32 * SKILL_ROW_H).max(1.0);
        let max_scroll = (content_h - list_r.h).max(0.0);
        st.scroll = st.scroll.clamp(0.0, max_scroll);
        let has_sb = max_scroll > 0.5;
        let row_w = if has_sb {
            list_r.w - SCROLLBAR_THUMB - 8.0
        } else {
            list_r.w
        };

        if filtered.is_empty() {
            let msg = match st.source_filter {
                SkillsSourceFilter::All => "未找到匹配的技能（可点击「重新扫描」刷新目录）",
                SkillsSourceFilter::Builtin => "未找到匹配的内置技能",
                SkillsSourceFilter::External => "当前工作区或用户目录未发现匹配的外部技能",
            };
            ui_text_small(
                frame,
                app,
                list_r.x + 6.0,
                Rect::new(list_r.x, list_r.y + 10.0, list_r.w, 20.0),
                msg,
                p.text_dim,
                list_clip,
            );
        } else {
            let mut y = list_r.y - st.scroll;
            for idx in filtered {
                let rr = Rect::new(list_r.x, y, row_w, SKILL_ROW_H - 4.0);
                y += SKILL_ROW_H;
                if rr.bottom() < list_clip.y || rr.y > list_clip.bottom() {
                    continue;
                }
                let entry = &st.skills[idx];
                let eff = st.policy.resolve_for_entry(entry, st.jev_routing_enabled);
                let overridden = st.policy.has_explicit_override(&entry.name);

                ui::draw_bordered_card(
                    frame,
                    rr,
                    7.0,
                    if overridden {
                        ui::tinted_surface(p.popup_bg, p.accent, if p.dark { 0.36 } else { 0.28 })
                    } else {
                        ui::soft_divider(p)
                    },
                    ui::soft_surface(p),
                    list_clip,
                );

                // 右侧：可选单项重置按钮 + 四态分段控制器
                let reset_w = if overridden { 38.0 } else { 0.0 };
                let seg_w = SEG_TOTAL_W.min(rr.w * 0.44);
                let seg_x = rr.right() - 8.0 - reset_w - if overridden { 6.0 } else { 0.0 } - seg_w;
                let seg_r = Rect::new(seg_x, rr.y + (rr.h - 24.0) / 2.0, seg_w, 24.0);
                draw_exposure_segment(
                    app,
                    frame,
                    p,
                    seg_r,
                    eff,
                    hover,
                    |slot| AgentHit::SkillsItemExposure(idx, slot),
                    list_clip,
                );

                if overridden {
                    let reset_r = Rect::new(seg_r.right() + 6.0, seg_r.y, reset_w, 24.0);
                    let rhit = AgentHit::SkillsItemReset(idx);
                    draw_button(frame, p, reset_r, list_clip, hover == Some(rhit), false);
                    let r_lbl = "重置";
                    let rw = frame.measure(Font::ui(10.5), r_lbl);
                    let rm = frame.metrics(Font::ui(10.5));
                    frame.text(
                        Font::ui(10.5),
                        (
                            reset_r.x + (reset_r.w - rw) / 2.0,
                            reset_r.y + (reset_r.h - rm.ascent - rm.descent) / 2.0 + rm.ascent,
                        ),
                        r_lbl,
                        p.text_muted,
                        list_clip,
                    );
                    app.hits.agent.push(reset_r.intersect(list_clip), rhit);
                }

                // 左侧：技能名 + 来源徽标 + 简介摘要
                let left_max = (seg_r.x - rr.x - 18.0).max(40.0);
                let src_lbl = match entry.source {
                    SkillSource::SaiBuiltin => "内置",
                    SkillSource::Workspace => "项目",
                    SkillSource::User => "用户",
                    SkillSource::AgyBuiltin => "AGY",
                };
                let badge_w = ui::measure_pill_w(app, frame, src_lbl);
                let name_budget = (left_max - badge_w - 8.0).max(36.0);
                let shown_name = truncate_end(frame, &entry.name, app.fonts.ui_small, name_budget);
                let name_r = Rect::new(rr.x + 10.0, rr.y + 4.0, name_budget, 18.0);
                ui_text(frame, app, name_r.x, name_r, &shown_name, p.text, list_clip);
                let nw = frame.measure(Font::ui(app.fonts.ui), &shown_name);
                let src_col = if entry.is_sai_builtin() {
                    p.accent
                } else {
                    p.text_dim
                };
                let _ = ui::draw_pill_badge(
                    app,
                    frame,
                    (rr.x + 10.0 + nw + 6.0).min(seg_r.x - badge_w - 8.0),
                    rr.y + 13.0,
                    src_lbl,
                    p.popup_bg,
                    Some(ui::soft_divider(p)),
                    src_col,
                    list_clip,
                );

                let desc_text = if entry.description.trim().is_empty() {
                    entry.location_display()
                } else {
                    entry.description.clone()
                };
                let shown_desc = truncate_end(frame, &desc_text, app.fonts.ui_small, left_max);
                let desc_r = Rect::new(rr.x + 10.0, rr.y + 22.0, left_max, 17.0);
                ui_text_small(frame, app, desc_r.x, desc_r, &shown_desc, p.text_dim, list_clip);
            }
        }

        if has_sb {
            let track = Rect::new(
                list_r.right() - SCROLLBAR_THUMB,
                list_r.y,
                SCROLLBAR_THUMB,
                list_r.h,
            );
            draw_modal_scrollbar(
                app,
                frame,
                track,
                st.scroll,
                content_h,
                list_r.h,
                SKILL_ROW_H,
                body,
            );
        }

        // 5. 底部状态反馈与快捷动作按钮
        frame.rect_clipped(
            Rect::new(body.x, footer_y - 4.0, body.w, 1.0),
            0.0,
            ui::soft_divider(p),
            body,
        );
        let reset_all_w = ui::action_button_w(app, frame, "恢复全部默认", 104.0);
        let reload_w = ui::action_button_w(app, frame, "重新扫描", 78.0);
        let reset_all_r = Rect::new(body.right() - reset_all_w, footer_y + 2.0, reset_all_w, 28.0);
        let reload_r = Rect::new(reset_all_r.x - 8.0 - reload_w, footer_y + 2.0, reload_w, 28.0);
        draw_action_button(
            app,
            frame,
            reload_r,
            "重新扫描",
            ButtonRole::Normal,
            true,
            hover == Some(AgentHit::SkillsReload),
        );
        app.hits.agent.push(reload_r, AgentHit::SkillsReload);
        draw_action_button(
            app,
            frame,
            reset_all_r,
            "恢复全部默认",
            ButtonRole::Normal,
            true,
            hover == Some(AgentHit::SkillsResetAll),
        );
        app.hits.agent.push(reset_all_r, AgentHit::SkillsResetAll);

        if let Some((note, is_err)) = &st.status_note {
            let note_w = (reload_r.x - body.x - 10.0).max(40.0);
            let shown = truncate_end(frame, note, app.fonts.ui_small, note_w);
            let col = if *is_err { p.error } else { p.text_muted };
            ui_text_small(
                frame,
                app,
                body.x,
                Rect::new(body.x, footer_y + 2.0, note_w, 28.0),
                &shown,
                col,
                body,
            );
        }
    }

    app.agent.modal = Some(modal);
}
