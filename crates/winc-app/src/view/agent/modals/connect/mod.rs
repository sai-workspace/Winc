//! 【Winc Agent】【本地供应商管理浮层入口】统一渲染双路由顶条、已配置供应商列表、
//! Magpie 风格三分类预设网格、单页供应商编辑器以及底部状态与快捷键栏。

mod editor;
mod editor_fields;
mod editor_models;
mod list;
mod model_settings;
mod presets_grid;

use cpui_render::{Frame, Rect};

use super::route_hub::draw_route_hub_chrome;
use crate::app::App;
use crate::app::agent::connect::ProvidersView;
use crate::app::agent::connect::store_path::display_models_path;
use crate::app::agent::{AgentModal, RouteHubTab};
use crate::app::Hover;
use crate::view::{truncate_end, ui_text_small};

/// 【本地供应商】【浮层入口绘制】渲染统一接入中心的「本地供应商」路由页签。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 模态浮卡外框（独立弹窗或设置内嵌正文区域）
pub(in crate::view::agent::modals) fn draw(app: &mut App, frame: &mut Frame<'_>, card: Rect) {
    let (local_count, acp_count, default_backend) = match app.agent.modal.as_ref() {
        Some(AgentModal::Connect(st)) => (
            st.snapshot.providers.len(),
            st.acp_backend_count,
            st.snapshot.default_backend.clone(),
        ),
        _ => return,
    };

    // 1. 绘制顶部双路由切换条（本地供应商 | ACP 后端）与实时生效路由摘要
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
        let note_h = 28.0;
        let content_rect = Rect::new(body.x, body.y, body.w, (body.h - note_h).max(100.0));

        // 2. 按当前子视图分发至列表卡片、三分类预设网格或单页编辑器
        match st.view {
            ProvidersView::Editor => editor::draw_editor(app, frame, content_rect, st),
            ProvidersView::List if st.shows_table() => {
                list::draw_providers_list(app, frame, content_rect, st);
            }
            ProvidersView::List | ProvidersView::AddPreset => {
                presets_grid::draw_presets_sheet(app, frame, content_rect, st);
            }
        }
        // 3. 绘制底部细分隔线与实时状态反馈或精简快捷键/路径提示
        let p = &*app.palette;
        let div_y = content_rect.bottom() + 4.0;
        frame.rect(
            Rect::new(body.x, div_y, body.w, 1.0),
            crate::view::agent::ui::soft_divider(p),
        );
        let note_r = Rect::new(body.x, div_y + 5.0, body.w, 18.0);
        if let Some((msg, is_err)) = st.status_note.as_ref() {
            let shown = truncate_end(frame, msg, app.fonts.ui_small, note_r.w);
            let col = if *is_err { p.error } else { p.git_added };
            ui_text_small(frame, app, note_r.x, note_r, &shown, col, body);
        } else {
            let keys = if st.editor.is_some() {
                if cfg!(target_os = "macos") {
                    "Tab 切字段 · ↑↓ 选模型 · Enter 勾选 · Cmd+S 保存 · Cmd+Enter 保存并切换"
                } else {
                    "Tab 切字段 · ↑↓ 选模型 · Enter 勾选 · Ctrl+S 保存 · Ctrl+Enter 保存并切换"
                }
            } else {
                "↑↓ 选择 · Enter 打开 · Esc 清空或返回"
            };
            let path_tip = format!("{keys}     {}", display_models_path(&st.models_path));
            let shown = truncate_end(frame, &path_tip, app.fonts.ui_small, note_r.w);
            ui_text_small(frame, app, note_r.x, note_r, &shown, p.text_dim, body);
        }

        // 4. 高级设置覆盖底部提示栏并使用完整路由面板高度，避免操作按钮与选项重叠
        if let Some(ed) = st.editor.as_mut()
            && ed.model_settings.is_some()
        {
            model_settings::draw(app, frame, body, ed);
        }
    }
    app.agent.modal = Some(modal);
    draw_connect_hover_tip(app, frame);
}

/// 【Winc Agent】【供应商浮层】在浮层绘制完成后绘制延迟悬停提示卡片。
fn draw_connect_hover_tip(app: &App, frame: &mut cpui_render::Frame<'_>) {
    let Hover::Agent(hit) = app.pointer.hover else {
        return;
    };
    if !matches!(hit, crate::app::agent::AgentHit::Connect(_)) {
        return;
    }
    if !app
        .overlays
        .tooltip
        .since
        .is_some_and(|since| since.elapsed() >= app.tooltip_delay())
    {
        return;
    }
    if let Some((anchor, label)) = crate::view::agent::tooltip::agent_tip(app) {
        frame.with_opacity(app.tooltip_opacity(), |frame| {
            crate::view::tooltip::draw_instant_tip(app, frame, anchor, &label);
        });
        app.overlays.tooltip.last.replace(Some((
            anchor,
            label,
            crate::app::animation::TipPlace::Below,
            None,
        )));
    }
}
