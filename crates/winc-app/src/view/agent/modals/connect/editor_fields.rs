//! 【Winc Agent】【供应商编辑器表单控件与底栏】封装单页编辑器的返回胶囊、
//! 线协议分段控件、单行输入框、宽窄屏标签排布与固定底部操作按钮栏。

use cpui_render::{Font, Frame, Rect};
use winc_agent::kernel::discovery::ProtocolChoice;

use crate::app::agent::connect::ProviderEditorState;
use crate::app::agent::connect::presets::{ProviderKind, find_preset_by_id, protocol_short_label};
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Focus};
use crate::field::TextField;
use crate::icons;
use crate::view::agent::ui;
use crate::view::workspace::panel::over;
use crate::view::{
    ButtonRole, controls, draw_action_button, draw_bar_field, truncate_end, ui_text_small,
};

/// 【供应商编辑器】【绘制固定底部操作栏】左侧「删除 / 测试连接」，右侧「取消 / 仅保存 / 保存并切换」。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 编辑器绘制区域
/// - `footer_y`: 底栏顶部纵坐标
/// - `ed`: 编辑器草稿状态
/// - `hover`: 当前悬停命中的 Agent 控件
/// - `mouse`: 当前鼠标坐标
pub(super) fn draw_editor_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    footer_y: f32,
    ed: &ProviderEditorState,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
) {
    let p = std::sync::Arc::clone(&app.palette);
    frame.rect(
        Rect::new(area.x, footer_y - 4.0, area.w, 1.0),
        ui::soft_divider(&p),
    );

    let has_del = ed.original_id.is_some();
    let test_lbl = if ed.testing {
        "测试中…"
    } else {
        "测试连接"
    };
    if area.w < 430.0 {
        // 1. 【Winc Agent】【供应商编辑器布局】窄窗口将操作拆成两行，保持按钮各自可点
        let gap = 6.0;
        let row_h = 24.0;
        let first_y = footer_y + 2.0;
        let second_y = first_y + row_h + 5.0;
        if has_del {
            let width = ((area.w - gap) / 2.0).max(0.0);
            let delete_rect = Rect::new(area.x, first_y, width, row_h);
            let test_rect = Rect::new(delete_rect.right() + gap, first_y, width, row_h);
            let delete_hit = AgentHit::Connect(ConnectHit::DeleteProvider);
            draw_action_button(
                app,
                frame,
                delete_rect,
                "删除",
                ButtonRole::Destructive,
                true,
                hover == Some(delete_hit) && delete_rect.contains(mouse.0, mouse.1),
            );
            app.hits.agent.push(delete_rect, delete_hit);
            let test_hit = AgentHit::Connect(ConnectHit::TestConnection);
            draw_action_button(
                app,
                frame,
                test_rect,
                test_lbl,
                ButtonRole::Normal,
                !ed.testing,
                !ed.testing && hover == Some(test_hit) && test_rect.contains(mouse.0, mouse.1),
            );
            if !ed.testing {
                app.hits.agent.push(test_rect, test_hit);
            }
        } else {
            let test_w = ui::action_button_w(app, frame, test_lbl, 82.0).min(area.w);
            let test_rect = Rect::new(area.x, first_y, test_w, row_h);
            let test_hit = AgentHit::Connect(ConnectHit::TestConnection);
            draw_action_button(
                app,
                frame,
                test_rect,
                test_lbl,
                ButtonRole::Normal,
                !ed.testing,
                !ed.testing && hover == Some(test_hit) && test_rect.contains(mouse.0, mouse.1),
            );
            if !ed.testing {
                app.hits.agent.push(test_rect, test_hit);
            }
        }

        // 2. 底行保留取消、仅保存与保存并切换三个操作
        let action_w = ((area.w - gap * 2.0) / 3.0).max(0.0);
        let cancel_rect = Rect::new(area.x, second_y, action_w, row_h);
        let save_rect = Rect::new(cancel_rect.right() + gap, second_y, action_w, row_h);
        let activate_rect = Rect::new(save_rect.right() + gap, second_y, action_w, row_h);
        for (rect, hit, label, role) in [
            (
                cancel_rect,
                AgentHit::Connect(ConnectHit::BackToList),
                "取消",
                ButtonRole::Normal,
            ),
            (
                save_rect,
                AgentHit::Connect(ConnectHit::SaveOnly),
                "仅保存",
                ButtonRole::Normal,
            ),
            (
                activate_rect,
                AgentHit::Connect(ConnectHit::SaveAndActivate),
                "保存并切换",
                ButtonRole::Primary,
            ),
        ] {
            draw_action_button(
                app,
                frame,
                rect,
                label,
                role,
                true,
                hover == Some(hit) && rect.contains(mouse.0, mouse.1),
            );
            if rect.w > 0.0 {
                app.hits.agent.push(rect, hit);
            }
        }
        return;
    }

    let btn_y = footer_y + 2.0;
    let btn_h = 28.0;
    let gap = 8.0;

    // 1. 统一测量全部底栏按钮自然宽度并按可用宽度等比收敛
    let mut foot_nat = Vec::with_capacity(5);
    if has_del {
        foot_nat.push(ui::action_button_w(app, frame, "删除", 56.0));
    }
    foot_nat.push(ui::action_button_w(app, frame, test_lbl, 82.0));
    foot_nat.push(ui::action_button_w(app, frame, "取消", 56.0));
    foot_nat.push(ui::action_button_w(app, frame, "仅保存", 68.0));
    foot_nat.push(ui::action_button_w(app, frame, "保存并切换", 96.0));
    let foot_ws = ui::fit_inline_button_widths(&foot_nat, area.w, gap, false);
    let mut fi = 0usize;

    // 2. 绘制左侧破坏性删除与连通性测试按钮
    let mut left_x = area.x;
    if has_del {
        let del_w = foot_ws[fi];
        fi += 1;
        let del_r = Rect::new(left_x, btn_y, del_w, btn_h);
        let del_hit = AgentHit::Connect(ConnectHit::DeleteProvider);
        draw_action_button(
            app,
            frame,
            del_r,
            "删除",
            ButtonRole::Destructive,
            true,
            hover == Some(del_hit) && del_r.contains(mouse.0, mouse.1),
        );
        app.hits.agent.push(del_r, del_hit);
        left_x = del_r.right() + gap;
    }

    let test_w = foot_ws[fi];
    fi += 1;
    let test_r = Rect::new(left_x, btn_y, test_w, btn_h);
    let test_hit = AgentHit::Connect(ConnectHit::TestConnection);
    draw_action_button(
        app,
        frame,
        test_r,
        test_lbl,
        ButtonRole::Normal,
        !ed.testing,
        !ed.testing && hover == Some(test_hit) && test_r.contains(mouse.0, mouse.1),
    );
    if !ed.testing {
        app.hits.agent.push(test_r, test_hit);
    }

    // 3. 绘制右侧取消、仅保存与主操作「保存并切换」按钮
    let cancel_w = foot_ws[fi];
    let save_w = foot_ws[fi + 1];
    let act_w = foot_ws[fi + 2];
    let act_r = Rect::new(area.right() - act_w, btn_y, act_w, btn_h);
    let save_r = Rect::new(act_r.x - gap - save_w, btn_y, save_w, btn_h);
    let cancel_r = Rect::new(save_r.x - gap - cancel_w, btn_y, cancel_w, btn_h);

    let cancel_hit = AgentHit::Connect(ConnectHit::BackToList);
    draw_action_button(
        app,
        frame,
        cancel_r,
        "取消",
        ButtonRole::Normal,
        true,
        hover == Some(cancel_hit) && cancel_r.contains(mouse.0, mouse.1),
    );
    app.hits.agent.push(cancel_r, cancel_hit);

    let save_hit = AgentHit::Connect(ConnectHit::SaveOnly);
    draw_action_button(
        app,
        frame,
        save_r,
        "仅保存",
        ButtonRole::Normal,
        true,
        hover == Some(save_hit) && save_r.contains(mouse.0, mouse.1),
    );
    app.hits.agent.push(save_r, save_hit);

    let act_hit = AgentHit::Connect(ConnectHit::SaveAndActivate);
    draw_action_button(
        app,
        frame,
        act_r,
        "保存并切换",
        ButtonRole::Primary,
        true,
        hover == Some(act_hit) && act_r.contains(mouse.0, mouse.1),
    );
    app.hits.agent.push(act_r, act_hit);
}

/// 绘制编辑器头部左侧返回胶囊按钮并返回其占位矩形。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `x`: 按钮左边界
/// - `y`: 按钮顶边界
/// - `label`: 返回目标文案（`"已添加"` 或 `"预设"`）
/// - `hover`: 当前悬停命中的 Agent 控件
/// - `mouse`: 当前鼠标坐标
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 按钮矩形
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_editor_back_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    label: &str,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
    clip: Rect,
) -> Rect {
    let p = std::sync::Arc::clone(&app.palette);
    let font_sm = Font::ui(app.fonts.ui_small);
    let w = (frame.measure(font_sm, label) + 26.0).max(56.0);
    let rect = Rect::new(x, y, w, 26.0);
    let hit = AgentHit::Connect(ConnectHit::BackToList);
    let hov = hover == Some(hit) && rect.contains(mouse.0, mouse.1);

    let base = ui::composer_surface(&p);
    let bg = if hov { over(base, p.hover) } else { base };
    let bd = if hov {
        over(base, p.text_muted.alpha(0.50))
    } else {
        ui::hairline(&p)
    };
    ui::draw_bordered_card(frame, rect, 7.0, bd, bg, clip);
    icons::chevron(
        frame,
        (rect.x + 10.0, rect.y + rect.h / 2.0),
        6.5,
        icons::Direction::Left,
        if hov { p.text } else { p.text_muted },
        rect,
    );
    ui_text_small(
        frame,
        app,
        rect.x + 18.0,
        rect,
        label,
        if hov { p.text } else { p.text_muted },
        rect,
    );
    app.hits.agent.push(rect, hit);
    rect
}

/// 使用原生 `controls::segment_track` 与按文本比例分配宽度绘制线协议分段选择器。
pub(super) fn draw_protocol_segments(
    app: &mut App,
    frame: &mut Frame<'_>,
    track: Rect,
    current: ProtocolChoice,
    hover: Option<AgentHit>,
    mouse: (f32, f32),
    clip: Rect,
) {
    if track.bottom() < clip.y || track.y > clip.bottom() {
        return;
    }
    let p = std::sync::Arc::clone(&app.palette);
    let all = ProtocolChoice::all();
    let font_sm = Font::ui(app.fonts.ui_small);
    let weights: Vec<f32> = all
        .iter()
        .map(|&proto| frame.measure(font_sm, protocol_short_label(proto)) + 12.0)
        .collect();
    let sum_w: f32 = weights.iter().sum::<f32>().max(1.0);
    let inner_w = (track.w - 4.0).max(40.0);

    let mut seg_rects = Vec::with_capacity(all.len());
    let mut sx = track.x + 2.0;
    for (idx, &w) in weights.iter().enumerate() {
        let sw = if idx + 1 == weights.len() {
            (track.right() - 2.0 - sx).max(16.0)
        } else {
            (inner_w * (w / sum_w)).max(16.0)
        };
        seg_rects.push(Rect::new(sx, track.y + 2.0, sw, track.h - 4.0));
        sx += sw;
    }

    let active_slot = all
        .iter()
        .enumerate()
        .find(|(_, proto)| **proto == current)
        .map(|(i, _)| seg_rects[i]);
    controls::segment_track(frame, &p, track, p.popup_bg, active_slot, clip);

    for (idx, &proto) in all.iter().enumerate() {
        let sr = seg_rects[idx];
        let active = proto == current;
        let hit = AgentHit::Connect(ConnectHit::SelectProtocol(proto));
        let hov = hover == Some(hit) && sr.contains(mouse.0, mouse.1);
        if !active && hov {
            frame.rect_clipped(sr, 5.0, p.hover, clip);
        }
        let lbl = protocol_short_label(proto);
        let shown = truncate_end(frame, lbl, app.fonts.ui_small, (sr.w - 4.0).max(14.0));
        let tw = frame.measure(font_sm, &shown);
        ui_text_small(
            frame,
            app,
            sr.x + (sr.w - tw) / 2.0,
            sr,
            &shown,
            if active || hov { p.text } else { p.text_dim },
            sr.intersect(clip),
        );
        app.hits.agent.push(sr.intersect(clip), hit);
    }
}

/// 在宽屏表单左侧绘制右对齐字段标签。
pub(super) fn draw_row_label(
    app: &App,
    frame: &mut Frame<'_>,
    x: f32,
    y: f32,
    width: f32,
    label: &str,
    clip: Rect,
) {
    let rect = Rect::new(x, y, width, 28.0);
    if rect.bottom() < clip.y || rect.y > clip.bottom() {
        return;
    }
    let tw = frame.measure(Font::ui(app.fonts.ui_small), label);
    let tx = (rect.right() - tw).max(rect.x);
    ui_text_small(frame, app, tx, rect, label, app.palette.text_muted, clip);
}

/// 绘制单行圆角文本输入框并注册点击命中区。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_text_box(
    app: &mut App,
    frame: &mut Frame<'_>,
    box_r: Rect,
    placeholder: &str,
    tf: &mut TextField,
    field: ConnectFormField,
    focused: ConnectFormField,
    clip: Rect,
) {
    if box_r.bottom() < clip.y || box_r.y > clip.bottom() {
        return;
    }
    let p = std::sync::Arc::clone(&app.palette);
    let is_focus = app.focus == Focus::Agent(crate::app::AgentFocus::Modal) && focused == field;
    let bd = if is_focus {
        p.accent.alpha(0.75)
    } else {
        ui::hairline(&p)
    };
    ui::draw_bordered_card(frame, box_r, 7.0, bd, ui::composer_surface(&p), clip);
    let caret = draw_bar_field(app, frame, box_r.inset(8.0, 0.0), tf, placeholder, is_focus);
    if is_focus {
        app.ime.cursor = caret;
    }
    app.hits.agent.push(
        box_r.intersect(clip),
        AgentHit::Connect(ConnectHit::EditorField(field)),
    );
}

/// 窄屏下绘制上下堆叠的带标签输入框。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_stacked_field(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    label: &str,
    placeholder: &str,
    tf: &mut TextField,
    field: ConnectFormField,
    focused: ConnectFormField,
    clip: Rect,
) {
    let lbl_r = Rect::new(rect.x, rect.y, rect.w, 16.0);
    if lbl_r.bottom() >= clip.y && lbl_r.y <= clip.bottom() {
        ui_text_small(
            frame,
            app,
            lbl_r.x,
            lbl_r,
            label,
            app.palette.text_muted,
            clip,
        );
    }
    draw_text_box(
        app,
        frame,
        Rect::new(rect.x, rect.y + 18.0, rect.w, 28.0),
        placeholder,
        tf,
        field,
        focused,
        clip,
    );
}

/// 推断编辑器当前草稿的供应商来源分类，用于头部几何图标回退绘制。
pub(super) fn infer_editor_provider_kind(provider_id: &str, is_local_server: bool) -> ProviderKind {
    if let Some(preset) = find_preset_by_id(provider_id) {
        return preset.kind;
    }
    if is_local_server {
        ProviderKind::Local
    } else {
        ProviderKind::Custom
    }
}
