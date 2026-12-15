//! 【Winc Agent】【用户气泡】在消息右下方显示本地发送时间与当前可用操作。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::Entry;

use super::icons as agent_icons;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons;
use crate::view::{center, ui_text_small};

pub(super) const ROW_HEIGHT: f32 = 24.0;

/// 【Winc Agent】【消息操作】按 app 悬停状态和 `can_edit` 权限，在 frame 的 bubble 下方绘制 entry 操作并按 clip 裁剪，无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    entry: &Entry,
    bubble: Rect,
    can_edit: bool,
    clip: Rect,
) {
    let id = entry.id;
    let Hover::Agent(hover) = app.pointer.hover else {
        return;
    };
    let (x, y) = app.mouse_position();
    let show = match hover {
        AgentHit::UserBubble(key)
        | AgentHit::UserEdit(key)
        | AgentHit::UserBubbleCopy(key)
        | AgentHit::UserBubbleToggle(key)
        | AgentHit::UserImageOpen(key, _) => key == id,
        AgentHit::ToolOpenFile(_) => bubble.contains(x, y),
        _ => false,
    };
    if !show {
        return;
    }

    // 1. 在按钮和时间之间保持连续热区，移出本行后不再登记隐藏控件
    let palette = app.palette.clone();
    let p = &*palette;
    let time = app.agent.transcript.user_time_label(id);
    let time_w = time.as_ref().map_or(0.0, |label| {
        frame.measure(Font::ui(app.fonts.ui_small), label) + 6.0
    });
    let copy = !entry.text.is_empty();
    let buttons = usize::from(can_edit) + usize::from(copy);
    let width = buttons as f32 * 28.0 + time_w + 4.0;
    let row = Rect::new(bubble.right() - width, bubble.bottom(), width, ROW_HEIGHT);
    let visible = row.intersect(clip);
    if visible.w <= 0.0 || visible.h <= 0.0 {
        return;
    }
    app.hits.agent.push(visible, AgentHit::UserBubble(id));

    // 2. 从右向左布局，隐藏不可用的编辑操作时复制按钮自动靠右
    let mut right = row.right() - 4.0;
    for (enabled, hit) in [
        (can_edit, AgentHit::UserEdit(id)),
        (copy, AgentHit::UserBubbleCopy(id)),
    ] {
        if !enabled {
            continue;
        }
        let button = Rect::new(right - 26.0, row.y, 24.0, ROW_HEIGHT);
        let hovered = hit == hover;
        if hovered {
            frame.rect_clipped(button, 6.0, p.hover, clip);
        }
        let ink = if hovered { p.text } else { p.text_dim };
        if matches!(hit, AgentHit::UserEdit(_)) {
            agent_icons::pencil_edit(frame, center(button), ink, visible);
        } else {
            icons::copy(frame, center(button), ink, visible);
        }
        app.hits.agent.push(button.intersect(visible), hit);
        right -= 28.0;
    }
    if let Some(label) = time {
        ui_text_small(frame, app, row.x, row, &label, p.text_dim, visible);
    }
}
