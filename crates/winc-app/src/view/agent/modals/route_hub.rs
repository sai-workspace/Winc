//! 【Winc Agent】【本地供应商 ↔ ACP 双路由顶栏】为统一的「接入与路由」面板绘制共享头部：
//! - 左侧：Magpie 风格分段切换条（`本地供应商` | `ACP 后端`），附带实时激活圆点与数量徽标；
//! - 右侧：当前生效路由摘要、默认启动路由标识，以及在浏览非当前路由时的一键切回本地内核按钮。

use cpui_render::{Font, Frame, Rect};

use super::draw_modal_header;
use crate::app::agent::{AgentHit, ConnectHit, RouteHubTab};
use crate::app::{App, Hover};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::ui;
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text_small};

/// 绘制统一接入中心的标题栏与「本地供应商 | ACP 后端」路由切换顶条，返回下方内容区域 `Rect`。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 模态浮卡外框
/// - `active_tab`: 当前打开的路由页签
/// - `local_provider_count`: 已配置本地供应商数量
/// - `acp_backend_count`: 可用/已配置的外部 ACP 后端总数
/// - `default_backend`: `models.json` 持久化的默认启动后端（`"builtin"` 或具体 ACP ID）
///
/// 返回:
/// - 路由顶条下方可供各页签主体绘制的内容 `Rect`
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_route_hub_chrome(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    active_tab: RouteHubTab,
    local_provider_count: usize,
    acp_backend_count: usize,
    default_backend: &str,
) -> Rect {
    let top_y = draw_modal_header(app, frame, card, "接入与路由 · 本地供应商 / ACP");
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };

    let active_backend = app.active_agent_backend_id();
    let on_local_route = active_backend == "builtin";

    // 1. 路由栏容器：左侧分段切换器，右侧当前路由状态与快捷切回按钮
    let bar = Rect::new(card.x + 18.0, top_y - 2.0, (card.w - 36.0).max(200.0), 30.0);
    let font = Font::ui(app.fonts.ui_small);

    let local_lbl = if local_provider_count > 0 {
        format!("本地供应商 · {local_provider_count}")
    } else {
        "本地供应商".to_owned()
    };
    let acp_lbl = format!("ACP 后端 · {acp_backend_count}");
    let tab1_w = (frame.measure(font, &local_lbl) + 28.0).clamp(88.0, 152.0);
    let tab2_w = (frame.measure(font, &acp_lbl) + 28.0).clamp(88.0, 148.0);
    let seg_w = (tab1_w + tab2_w + 6.0).min(bar.w);
    let seg_r = Rect::new(bar.x, bar.y, seg_w, 28.0);
    ui::draw_bordered_card(frame, seg_r, 8.0, ui::soft_divider(p), ui::soft_surface(p), bar);

    let tabs = [
        (
            RouteHubTab::Providers,
            Rect::new(seg_r.x + 3.0, seg_r.y + 3.0, tab1_w, 22.0),
            local_lbl,
            on_local_route,
        ),
        (
            RouteHubTab::Acp,
            Rect::new(seg_r.x + 3.0 + tab1_w, seg_r.y + 3.0, tab2_w, 22.0),
            acp_lbl,
            !on_local_route,
        ),
    ];

    let (mx, my) = app.mouse_position();
    for (tab_kind, tr, label, route_live) in tabs {
        if tr.right() > seg_r.right() - 1.0 {
            continue;
        }
        let selected = active_tab == tab_kind;
        let hit = AgentHit::Connect(ConnectHit::SwitchRouteTab(tab_kind));
        let hov = hover == Some(hit) && tr.contains(mx, my);
        if selected {
            ui::draw_bordered_card(
                frame,
                tr,
                6.0,
                ui::hairline(p),
                ui::elevated_surface(p),
                seg_r,
            );
        } else if hov {
            frame.rect_clipped(tr, 6.0, p.hover, seg_r);
        }
        let dot_col = if route_live {
            if tab_kind == RouteHubTab::Providers {
                p.git_added
            } else {
                p.accent
            }
        } else {
            p.text_dim.alpha(0.35)
        };
        agent_icons::status_dot(frame, (tr.x + 10.0, tr.y + tr.h / 2.0), 2.8, dot_col, tr);
        let fg = if selected || hov { p.text } else { p.text_muted };
        let shown = truncate_end(frame, &label, app.fonts.ui_small, (tr.w - 22.0).max(20.0));
        ui_text_small(frame, app, tr.x + 18.0, tr, &shown, fg, tr);
        app.hits.agent.push(tr, hit);
    }

    // 2. 右侧实时生效路由状态与快捷动作
    let mut right_edge = bar.right();
    if active_tab == RouteHubTab::Providers && !on_local_route {
        let btn_lbl = "切回本地供应商";
        let btn_w = ui::action_button_w(app, frame, btn_lbl, 104.0);
        if right_edge - btn_w > seg_r.right() + 10.0 {
            let btn = Rect::new(right_edge - btn_w, bar.y + 2.0, btn_w, 24.0);
            let hit = AgentHit::Connect(ConnectHit::RouteToLocalKernel);
            draw_action_button(
                app,
                frame,
                btn,
                btn_lbl,
                ButtonRole::Primary,
                true,
                hover == Some(hit),
            );
            app.hits.agent.push(btn, hit);
            right_edge = btn.x - 8.0;
        }
    }

    let status_x = seg_r.right() + 10.0;
    let status_w = (right_edge - status_x).max(0.0);
    if status_w >= 80.0 {
        let route_desc = if on_local_route {
            format!("当前：本地 · {}", app.current_agent_model_label())
        } else {
            format!("当前：ACP · {}", winc_agent::backend_display_badge(&active_backend))
        };
        let def_short = if default_backend == "builtin" {
            "默认启动：本地".to_owned()
        } else {
            format!("默认启动：ACP/{default_backend}")
        };
        let combined = format!("{route_desc}  |  {def_short}");
        let shown = truncate_end(frame, &combined, app.fonts.ui_small, status_w);
        let tw = frame.measure(font, &shown);
        let tx = (right_edge - tw).max(status_x);
        ui_text_small(frame, app, tx, bar, &shown, p.text_dim, bar);
    }

    let div_y = bar.bottom() + 8.0;
    let div_rect = if app.is_agent_modal_embedded_in_settings() {
        Rect::new(bar.x, div_y, bar.w, 1.0)
    } else {
        Rect::new(card.x + 1.0, div_y, card.w - 2.0, 1.0)
    };
    frame.rect(div_rect, ui::soft_divider(p));
    let body_top = div_y + 10.0;
    Rect::new(
        card.x + 18.0,
        body_top,
        (card.w - 36.0).max(180.0),
        (card.bottom() - body_top - 14.0).max(120.0),
    )
}
