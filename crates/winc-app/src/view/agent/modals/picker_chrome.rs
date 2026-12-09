//! 【Winc Agent】【锚定下拉浮层头尾栏组件】承接选择器浮层的定制头部与底部控件绘制：
//! - 工作区切换浮层顶栏（标题计数 + 常驻「+ 加入工作区」入口）；
//! - 模型浮层顶部「本地供应商 | 动态 ACP 后端」路由标签栏与接入中心 `+` 入口；
//! - 模型浮层底部推理思考强度进度滑块。

use cpui_render::{Font, Frame, Rect};

use crate::app::agent::AgentHit;
use crate::app::App;
use crate::icons;
use crate::view::agent::ui;
use crate::view::{center, truncate_end, ui_text_small};

/// 在工作区切换浮层顶部绘制标题与常驻「+ 加入工作区」按钮，避免新增入口藏在长列表底部。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮层外框矩形
/// - `total_count`: 当前筛选后工作区总数
/// - `visible_rows`: 列表可视槽行数
/// - `hover`: 当前悬停控件
///
/// 返回:
/// - 顶栏下方起始纵坐标
pub(super) fn draw_workspace_header(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    total_count: usize,
    visible_rows: usize,
    hover: Option<AgentHit>,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let head = Rect::new(card.x + 12.0, card.y + 5.0, (card.w - 24.0).max(60.0), 22.0);
    let font = Font::ui(app.fonts.ui_small);

    // 1. 右侧固定绘制「+ 加入工作区」紧凑按钮，随时可见且不受列表滚动与筛选影响
    let btn_lbl = "加入工作区";
    let btn_w = (frame.measure(font, btn_lbl) + 25.0).min((head.w * 0.54).max(64.0));
    let btn_r = Rect::new(head.right() - btn_w, head.y, btn_w, head.h);
    let hov = hover == Some(AgentHit::PickerAddWorkspace);
    let bg_alpha = if hov {
        if p.dark { 0.24 } else { 0.16 }
    } else if p.dark {
        0.14
    } else {
        0.08
    };
    let bd_alpha = if hov {
        if p.dark { 0.56 } else { 0.44 }
    } else if p.dark {
        0.34
    } else {
        0.24
    };
    ui::draw_bordered_card(
        frame,
        btn_r,
        6.0,
        ui::tinted_surface(p.popup_bg, p.accent, bd_alpha),
        ui::tinted_surface(p.popup_bg, p.accent, bg_alpha),
        card,
    );
    icons::plus(
        frame,
        (btn_r.x + 10.5, btn_r.y + btn_r.h / 2.0),
        7.5,
        p.accent,
        btn_r,
    );
    let shown_btn = truncate_end(
        frame,
        btn_lbl,
        app.fonts.ui_small,
        (btn_r.w - 22.0).max(18.0),
    );
    ui_text_small(frame, app, btn_r.x + 18.0, btn_r, &shown_btn, p.accent, btn_r);
    app.hits.agent.push(btn_r, AgentHit::PickerAddWorkspace);

    // 2. 左侧展示工作区标题与当前条目总数
    let title_lbl = if total_count > visible_rows {
        format!("工作区 · {total_count} 项")
    } else {
        "工作区 · 新建对话".to_owned()
    };
    let title_shown = truncate_end(
        frame,
        &title_lbl,
        app.fonts.ui_small,
        (btn_r.x - head.x - 8.0).max(24.0),
    );
    ui_text_small(frame, app, head.x, head, &title_shown, p.text_dim, card);

    card.y + 32.0
}

/// 在模型浮层顶部绘制「本地供应商 | 动态 ACP 后端」运行时路由标签栏与接入中心入口。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 浮层外框矩形
/// - `tabs`: 可切换路由标签列表
/// - `hover`: 当前悬停控件
///
/// 返回:
/// - 顶栏下方起始纵坐标
pub(super) fn draw_route_tab_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    tabs: &[crate::app::agent::sessions::AgentRouteTab],
    hover: Option<AgentHit>,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let bar = Rect::new(card.x + 8.0, card.y + 4.0, (card.w - 16.0).max(80.0), 28.0);
    let font = Font::ui(app.fonts.ui_small);

    // 1. 右端 `+` 按钮打开统一「本地供应商 / ACP 路由」面板
    let add_r = Rect::new(bar.right() - 24.0, bar.y + 2.0, 24.0, 24.0);
    let add_hov = hover == Some(AgentHit::PickerAddProvider);
    if add_hov {
        frame.rect_clipped(add_r, 6.0, p.hover, bar);
    }
    icons::plus(
        frame,
        center(add_r),
        8.5,
        if add_hov { p.text } else { p.text_muted },
        add_r,
    );
    app.hits.agent.push(add_r, AgentHit::PickerAddProvider);

    // 2. 依次绘制首项「本地供应商」与动态 ACP 后端标签，在两者之间渲染极细竖线分隔
    let max_right = add_r.x - 6.0;
    let mut cx = bar.x;
    for (idx, tab) in tabs.iter().enumerate() {
        if idx == 1 && !tab.is_local_provider {
            let sep_x = cx + 2.0;
            if sep_x + 28.0 <= max_right {
                frame.rect_clipped(
                    Rect::new(sep_x, bar.y + 7.0, 1.0, 14.0),
                    0.0,
                    ui::soft_divider(p),
                    bar,
                );
                cx += 7.0;
            }
        }
        let tw = frame.measure(font, &tab.label) + 14.0;
        if cx + tw > max_right {
            break;
        }
        let tr = Rect::new(cx, bar.y + 2.0, tw, 24.0);
        let hit = AgentHit::PickerBackendTab(idx);
        let hov = hover == Some(hit);
        if hov && !tab.active {
            frame.rect_clipped(tr, 6.0, p.hover, bar);
        }
        let col = if tab.active {
            p.text
        } else if hov {
            p.text_muted
        } else if tab.available {
            p.text_dim
        } else {
            p.text_dim.alpha(0.65)
        };
        ui_text_small(frame, app, tr.x + 7.0, tr, &tab.label, col, tr);
        if tab.active {
            let ul_col = if tab.is_local_provider {
                p.git_added
            } else {
                p.accent
            };
            let ul = Rect::new(tr.x + 6.0, bar.bottom() - 1.0, (tr.w - 12.0).max(8.0), 2.0);
            frame.rect_clipped(ul, 1.0, ul_col, card);
        }
        app.hits.agent.push(tr, hit);
        cx += tw + 2.0;
    }

    frame.rect_clipped(
        Rect::new(card.x + 1.0, bar.bottom() + 1.0, card.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(p),
        card,
    );
    bar.bottom() + 7.0
}

/// 在模型浮层底部绘制 Synara 风格推理强度进度滑块（点击任意档位立即切换）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `foot`: 底栏分配区域
/// - `choices`: 思考强度档位列表 `(value, label, active)`
/// - `hover`: 当前悬停控件
pub(super) fn draw_effort_slider_footer(
    app: &mut App,
    frame: &mut Frame<'_>,
    foot: Rect,
    choices: &[(String, String, bool)],
    hover: Option<AgentHit>,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    frame.rect_clipped(
        Rect::new(foot.x + 1.0, foot.y, foot.w - 2.0, 1.0),
        0.0,
        ui::soft_divider(p),
        foot,
    );

    // 1. 绘制顶部居中标题文案
    let active_idx = choices.iter().position(|c| c.2).unwrap_or(0);
    let active_lbl = choices
        .get(active_idx)
        .map(|c| c.1.as_str())
        .unwrap_or("Default");
    let header_txt = format!("思考强度 · {active_lbl}");
    let tw = frame.measure(Font::ui(app.fonts.ui_small), &header_txt);
    let lbl_row = Rect::new(foot.x + 12.0, foot.y + 5.0, foot.w - 24.0, 18.0);
    ui_text_small(
        frame,
        app,
        (foot.x + (foot.w - tw) / 2.0).max(lbl_row.x),
        lbl_row,
        &header_txt,
        p.accent,
        foot,
    );

    // 2. 绘制轨道、已激活段填充与各档位点击热区
    let track = Rect::new(foot.x + 14.0, foot.y + 26.0, (foot.w - 28.0).max(60.0), 20.0);
    frame.rect_clipped(track, track.h / 2.0, ui::soft_surface(p), foot);

    let count = choices.len().max(1);
    let seg_w = track.w / count as f32;
    let fill_w = ((active_idx + 1) as f32 * seg_w).clamp(track.h.min(track.w), track.w);
    frame.rect_clipped(
        Rect::new(track.x, track.y, fill_w, track.h),
        track.h / 2.0,
        p.accent.alpha(if p.dark { 0.85 } else { 0.90 }),
        foot,
    );

    for idx in 0..count {
        let seg = Rect::new(track.x + idx as f32 * seg_w, track.y, seg_w, track.h);
        let hit = AgentHit::PickerEffortOption(idx);
        if hover == Some(hit) && idx != active_idx {
            frame.rect_clipped(seg, track.h / 2.0, p.hover, track);
        }
        if idx != active_idx {
            let dot_col = if idx < active_idx {
                p.text_on_accent.alpha(0.55)
            } else {
                p.text_dim.alpha(0.45)
            };
            let dot = Rect::new(seg.x + seg.w / 2.0 - 1.5, track.y + track.h / 2.0 - 1.5, 3.0, 3.0);
            frame.rect_clipped(dot, 1.5, dot_col, track);
        }
        app.hits.agent.push(seg, hit);
    }

    // 3. 绘制末端圆形滑块旋钮
    let knob_d = track.h - 4.0;
    let knob_min = track.x + 2.0;
    let knob_max = (track.right() - knob_d - 2.0).max(knob_min);
    let knob_x = (track.x + fill_w - knob_d - 2.0).clamp(knob_min, knob_max);
    let knob = Rect::new(knob_x, track.y + 2.0, knob_d, knob_d);
    frame.rect_clipped(knob, knob_d / 2.0, ui::elevated_surface(p), foot);
}
