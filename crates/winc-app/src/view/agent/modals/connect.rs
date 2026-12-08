//! 【Winc Agent】【本地供应商管理浮层入口】渲染统一路由顶条与 Magpie 风格本地供应商三态视图
//!（已配置总览列表 / 分类预设网格 / 单页编辑器）及底部状态提示。

use cpui_render::{Frame, Rect};
use winc_agent::kernel::config_store::load_acp_config;

use super::{connect_editor, connect_providers};
use super::route_hub::draw_route_hub_chrome;
use crate::app::agent::connect::ProvidersView;
use crate::app::agent::connect::store_path::display_models_path;
use crate::app::agent::{AgentModal, RouteHubTab};
use crate::app::App;
use crate::view::{truncate_end, ui_text_small};

/// 绘制统一接入中心的「本地供应商」路由页签。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 模态浮卡外框
pub(super) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let (local_count, acp_count, default_backend) = match app.agent.modal.as_ref() {
        Some(AgentModal::Connect(st)) => {
            let acp_n = load_acp_config(Some(&st.models_path)).effective_backends().len();
            (
                st.snapshot.providers.len(),
                acp_n,
                st.snapshot.default_backend.clone(),
            )
        }
        _ => return,
    };

    let body = draw_route_hub_chrome(
        app,
        frame,
        card,
        RouteHubTab::Providers,
        local_count,
        acp_count,
        &default_backend,
    );

    let Some(mut modal) = app.agent.modal.take() else {
        return;
    };
    if let AgentModal::Connect(st) = &mut modal {
        let note_h = 30.0;
        let content_rect = Rect::new(
            body.x,
            body.y,
            body.w,
            (body.h - note_h).max(100.0),
        );

        match st.view {
            ProvidersView::List => {
                connect_providers::draw_list(app, frame, content_rect, st);
            }
            ProvidersView::AddPreset => {
                connect_providers::draw_add_preset(app, frame, content_rect, st);
            }
            ProvidersView::Editor => {
                connect_editor::draw_editor(app, frame, content_rect, st);
            }
        }

        let p = &*app.palette;
        // 滚动内容区与底部配置/状态栏之间绘制 1px 柔和分隔线，防止滚动视口末行与底栏粘连裁切
        let div_y = content_rect.bottom() + 4.0;
        frame.rect(
            Rect::new(body.x, div_y, body.w, 1.0),
            crate::view::agent::ui::soft_divider(p),
        );
        let note_r = Rect::new(body.x, div_y + 6.0, body.w, 18.0);
        if let Some((msg, is_err)) = st.status_note.as_ref() {
            let shown = truncate_end(frame, msg, app.fonts.ui_small, note_r.w);
            let col = if *is_err { p.error } else { p.git_added };
            ui_text_small(frame, app, note_r.x, note_r, &shown, col, body);
        } else {
            let path_tip = format!("配置文件：{}", display_models_path(&st.models_path));
            let shown = truncate_end(frame, &path_tip, app.fonts.ui_small, note_r.w);
            ui_text_small(frame, app, note_r.x, note_r, &shown, p.text_dim, body);
        }
    }
    app.agent.modal = Some(modal);
}
