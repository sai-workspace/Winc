//! 【模型请求】【桌面布局】两级配置共用紧凑的折叠行、请求字段与可见区域计算。

use cpui_render::{Frame, Rect};
use winc_agent::kernel::ai::RequestField;

use super::editor_fields::draw_stacked_field;
use crate::app::agent::connect::request::RequestFields;
use crate::app::agent::{AgentHit, ConnectFormField, ConnectHit};
use crate::app::{App, Hover};
use crate::icons;
use crate::view::{ButtonRole, draw_action_button, truncate_end, ui_text, ui_text_small};

const HEADING: f32 = 28.0;
const ROW: f32 = 52.0;

/// 【模型请求】【布局高度】根据 expanded 返回请求区总高度，数值字段共用最后一行。
pub(super) fn height(expanded: bool) -> f32 {
    HEADING + if expanded { 3.0 * ROW + 4.0 } else { 0.0 }
}

/// 【模型请求】【焦点区域】根据字段 id 返回相对请求区起点的行范围，用于父子页滚动。
pub(super) fn focus_row(id: RequestField) -> (f32, f32) {
    let index = (id as usize).min(2);
    (HEADING + index as f32 * ROW, ROW)
}

/// 【模型请求】【绘制输入区】在 frame 的 rect 中按 model 和 fields 绘制本级配置，使用 clip 裁剪并向 app 注册可见热区。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    rect: Rect,
    clip: Rect,
    fields: &mut RequestFields,
    focused: ConnectFormField,
    model: bool,
) {
    // 1. 【模型请求】【折叠入口】收起时只展示配置状态，不展示任何值
    let palette = app.palette.clone();
    let p = &*palette;
    let head = Rect::new(rect.x, rect.y, rect.w, HEADING - 2.0);
    let visible = head.intersect(clip);
    if visible.h > 0.0 {
        let hit = AgentHit::Connect(ConnectHit::ToggleRequest(model));
        let hovered = app.pointer.hover == Hover::Agent(hit);
        if hovered {
            frame.rect_clipped(head, 6.0, p.hover, clip);
        }
        let direction = if fields.expanded {
            icons::Direction::Down
        } else {
            icons::Direction::Right
        };
        icons::chevron(
            frame,
            (head.x + 8.0, head.y + head.h / 2.0),
            7.0,
            direction,
            p.text_muted,
            visible,
        );
        let end = ui_text(frame, app, head.x + 20.0, head, "请求设置", p.text, visible);
        let changed = fields
            .inputs
            .iter()
            .any(|field| !field.text().trim().is_empty());
        let hint = match (fields.expanded, changed, model) {
            (true, _, true) => "留空继承供应商设置",
            (true, _, false) => "留空使用默认值",
            (false, true, true) => "已单独配置",
            (false, true, false) => "已配置",
            (false, false, true) => "继承供应商设置",
            (false, false, false) => "请求头、请求体、超时和重试",
        };
        let hint = truncate_end(
            frame,
            hint,
            app.fonts.ui_small,
            (head.right() - end - 12.0).max(0.0),
        );
        ui_text_small(frame, app, end + 8.0, head, &hint, p.text_dim, visible);
        app.hits.agent.push(visible, hit);
    }
    if !fields.expanded {
        return;
    }
    // 2. 【模型请求】【表单区域】JSON 独占整行，隐藏和滚出视口的输入框不保留旧命中区域
    let split = (rect.w - 12.0) / 2.0;
    let toggle = if fields.reveal { "隐藏" } else { "显示" };
    let eye_w = 50.0;
    for id in RequestFields::ORDER {
        let (top, _) = focus_row(id);
        let (x, w, label, example) = match id {
            RequestField::Headers => (
                rect.x,
                rect.w - eye_w - 6.0,
                "请求头 · JSON",
                r#"{"X-Key":"$TOKEN"}"#,
            ),
            RequestField::Body => (
                rect.x,
                rect.w,
                "请求体参数 · JSON",
                r#"{"temperature":0.7,"top_p":0.9}"#,
            ),
            RequestField::Timeout => (rect.x, split, "超时（秒）", "正整数"),
            RequestField::Retries => (rect.x + split + 12.0, split, "重试次数", "0 表示不重试"),
        };
        let row = Rect::new(x, rect.y + top, w, 46.0);
        let text = &mut fields.inputs[id as usize];
        text.view.area = Rect::default();
        frame.within(clip, |frame| {
            draw_stacked_field(
                app,
                frame,
                row,
                label,
                example,
                text,
                ConnectFormField::Request(id),
                focused,
                clip,
            );
        });
        text.view.area = text.view.area.intersect(clip);
        if id == RequestField::Headers {
            let eye = Rect::new(rect.right() - eye_w, row.y + 18.0, eye_w, 28.0);
            let visible = eye.intersect(clip);
            if visible.h > 0.0 {
                let hit = AgentHit::Connect(ConnectHit::RevealRequestHeaders(model));
                frame.within(clip, |frame| {
                    draw_action_button(
                        app,
                        frame,
                        eye,
                        toggle,
                        ButtonRole::Normal,
                        true,
                        app.pointer.hover == Hover::Agent(hit),
                    )
                });
                app.hits.agent.push(visible, hit);
            }
        }
    }
}
