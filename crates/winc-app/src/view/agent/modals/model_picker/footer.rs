//! 【Winc Agent】【模型选择器显隐控制底栏视图】对应 Magpie `.am-foot`：
//! - 常规模式（全部 / 已显示）：左侧原生开关「只显示我勾选的模型」，右侧「全部隐藏 · 全部显示」
//!   （支持首次点击变红提示数量、4 秒内再次点击执行的二段防误触确认）；
//! - 排序模式：左侧快捷键提示，右侧「默认排序」还原按钮。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::model_picker::{BulkArmKind, ModelPickerHit, ModelPickerState};
use crate::app::agent::AgentHit;
use crate::app::App;
use crate::view::agent::ui;
use crate::view::{controls, truncate_end, ui_text_small};

/// 【模型选择器】【绘制显隐底栏】在 `foot` 内渲染白名单开关与批量操作链接。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `foot`: 底栏区域矩形
/// - `picker`: 模型选择器状态
/// - `hover`: 当前悬停控件
pub(super) fn draw_visibility_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    foot: Rect,
    picker: &ModelPickerState,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let cy = foot.y + foot.h / 2.0;
    let font = Font::ui(app.fonts.ui_small);

    // 1. 顶部 1px 柔和分割线
    frame.rect_clipped(
        Rect::new(foot.x + 12.0, foot.y, (foot.w - 24.0).max(0.0), 1.0),
        0.0,
        ui::soft_divider(&p),
        foot,
    );

    let left_x = foot.x + 14.0;
    let right_x = foot.right() - 14.0;

    // 2. 排序模式底栏：左提示语 + 右「默认排序」按钮
    if picker.is_ordering() {
        let reset_lbl = "默认排序";
        let reset_w = (frame.measure(font, reset_lbl) + 12.0).ceil();
        let reset_r = Rect::new(right_x - reset_w, cy - 11.0, reset_w, 22.0);
        let reset_hit = AgentHit::ModelPicker(ModelPickerHit::ResetOrder);
        let enabled = picker.has_custom_order;
        let hov = enabled && hover == Some(reset_hit);
        if hov {
            frame.rect_clipped(reset_r, 5.0, p.hover, foot);
        }
        let col = if !enabled {
            p.text_dim.alpha(0.50)
        } else if hov {
            p.accent
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, reset_r.x + 6.0, reset_r, reset_lbl, col, foot);
        if enabled {
            app.hits.agent.push(reset_r, reset_hit);
        }

        let note_w = (reset_r.x - left_x - 10.0).max(40.0);
        let note = truncate_end(
            frame,
            "拖拽行或按 Alt+↑/↓ 调整显示顺序",
            app.fonts.ui_small,
            note_w,
        );
        ui_text_small(frame, app, left_x, foot, &note, p.text_dim, foot);
        return;
    }

    // 3. 常规模式右侧：「全部隐藏 · 全部显示」（带二段确认红色警示态）
    let (hidden_count, hideable_count) = picker.bulk_counts();
    let armed = picker.armed_bulk_active();

    let show_lbl = if armed == Some(BulkArmKind::ShowAll) {
        format!("显示全部 {hidden_count} 个已隐藏？再点确认")
    } else {
        "全部显示".to_owned()
    };
    let hide_lbl = if armed == Some(BulkArmKind::HideAll) {
        format!("隐藏全部 {hideable_count} 个？再点确认")
    } else {
        "全部隐藏".to_owned()
    };

    let show_w = (frame.measure(font, &show_lbl) + 10.0).ceil();
    let hide_w = (frame.measure(font, &hide_lbl) + 10.0).ceil();
    let dot_w = 12.0;

    let show_r = Rect::new(right_x - show_w, cy - 11.0, show_w, 22.0);
    let dot_r = Rect::new(show_r.x - dot_w, cy - 11.0, dot_w, 22.0);
    let hide_r = Rect::new(dot_r.x - hide_w, cy - 11.0, hide_w, 22.0);

    draw_bulk_action_button(
        app,
        frame,
        hide_r,
        foot,
        &hide_lbl,
        hideable_count > 0,
        armed == Some(BulkArmKind::HideAll),
        AgentHit::ModelPicker(ModelPickerHit::HideAll),
        hover,
    );

    let dot_tw = frame.measure(font, "·");
    ui_text_small(
        frame,
        app,
        dot_r.x + (dot_r.w - dot_tw) / 2.0,
        dot_r,
        "·",
        p.text_dim,
        foot,
    );

    draw_bulk_action_button(
        app,
        frame,
        show_r,
        foot,
        &show_lbl,
        hidden_count > 0,
        armed == Some(BulkArmKind::ShowAll),
        AgentHit::ModelPicker(ModelPickerHit::ShowAll),
        hover,
    );

    // 4. 左侧「只显示我勾选的模型」原生开关（进入二次确认且空间紧张时暂隐，防止文案互相挤压）
    let avail_left = hide_r.x - left_x - 10.0;
    if armed.is_none() || avail_left >= 140.0 {
        let sw_track = Rect::new(left_x, cy - 8.0, 28.0, 16.0);
        let t = if picker.only_picked { 1.0 } else { 0.0 };
        controls::switch(frame, &p, sw_track, t, foot);

        let lbl_x = sw_track.right() + 7.0;
        let lbl_w = (hide_r.x - lbl_x - 10.0).max(20.0);
        let lbl = truncate_end(frame, "只显示我勾选的模型", app.fonts.ui_small, lbl_w);
        let toggle_hit = AgentHit::ModelPicker(ModelPickerHit::ToggleOnlyPicked);
        let lbl_col = if hover == Some(toggle_hit) || picker.only_picked {
            p.text
        } else {
            p.text_muted
        };
        ui_text_small(frame, app, lbl_x, foot, &lbl, lbl_col, foot);

        let hit_w = (sw_track.w + 7.0 + frame.measure(font, &lbl).ceil()).min(avail_left.max(28.0));
        let hit_r = Rect::new(left_x, cy - 12.0, hit_w, 24.0);
        app.hits.agent.push(hit_r, toggle_hit);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_bulk_action_button(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    label: &str,
    enabled: bool,
    armed: bool,
    hit: AgentHit,
    hover: Option<AgentHit>,
) {
    let p = std::sync::Arc::clone(&app.palette);
    let hov = enabled && hover == Some(hit);
    if armed {
        frame.rect_clipped(
            rect,
            5.0,
            ui::tinted_surface(p.popup_bg, p.error, if p.dark { 0.22 } else { 0.12 }),
            clip,
        );
    } else if hov {
        frame.rect_clipped(rect, 5.0, p.hover, clip);
    }
    let col = if armed {
        p.error
    } else if !enabled {
        p.text_dim.alpha(0.45)
    } else if hov {
        p.accent
    } else {
        p.text_muted
    };
    ui_text_small(frame, app, rect.x + 5.0, rect, label, col, clip);
    if enabled {
        app.hits.agent.push(rect, hit);
    }
}
