//! 【Winc Agent】【左侧栏独立 Bots 分区】在 Winc 左侧对话导航顶部紧凑展示已配置的常驻 Personal Bots：
//! 展示在线状态圆点、名称与活跃 Worker 数，单击直达对应常驻 `bot_<id>` 会话（零 Emoji、紧凑克制尺寸）。

use cpui_render::{Color, Font, Frame, Rect};

use super::ui;
use crate::app::agent::AgentHit;
use crate::app::App;
use crate::theme::RADIUS_ROW;
use crate::view::{truncate_end, ui_text_small};

/// 侧栏 Bots 单行高度（逻辑像素）。
const BOT_ROW_H: f32 = 26.0;
/// 侧栏最多直接展示的 Bot 条数（超出时引导点击顶部 `/bots` 管理全部）。
const MAX_SIDEBAR_BOTS: usize = 5;

/// 在侧栏顶部绘制紧凑「Bots」独立分区，并返回下方工作区/对话树的新起始纵坐标。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `area`: 侧栏可用总矩形
/// - `top_y`: 本分区起始纵坐标
/// - `surface`: 当前侧栏底色
/// - `hover`: 当前悬停命中控件
///
/// 返回:
/// - 下方内容（工作区/历史对话树）的新起始纵坐标
pub(super) fn draw_sidebar_bots_section(
    app: &mut App,
    frame: &mut Frame<'_>,
    area: Rect,
    top_y: f32,
    surface: Color,
    hover: Option<AgentHit>,
) -> f32 {
    if app.agent.sidebar_bots.is_empty() || area.bottom() - top_y < 52.0 {
        return top_y;
    }

    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let total_bots = app.agent.sidebar_bots.len();
    let online_cnt = app.agent.sidebar_bots.iter().filter(|b| b.online).count();
    let active_bot_id = app.agent.active_bot.as_ref().map(|(id, _)| id.clone());
    let shown_count = total_bots.min(MAX_SIDEBAR_BOTS);

    // 1. 分区标题行（左 `Bots`，右侧轻量在线计数与 `/bots` 管理入口）
    let head = Rect::new(area.x + 12.0, top_y, (area.w - 24.0).max(20.0), 20.0);
    let head_title = if online_cnt > 0 {
        format!("Bots · {online_cnt}在线")
    } else {
        format!("Bots ({total_bots})")
    };
    ui_text_small(frame, app, head.x, head, &head_title, p.text_dim, head);

    let manage_lbl = "管理";
    let manage_w = frame.measure(Font::ui(app.fonts.ui_small), manage_lbl) + 8.0;
    let manage_r = Rect::new(head.right() - manage_w, head.y + 1.0, manage_w, 18.0);
    let manage_hit = AgentHit::HeaderPersonalHub;
    let manage_hov = hover == Some(manage_hit);
    if manage_hov {
        frame.rect_clipped(manage_r, RADIUS_ROW, p.hover, area);
    }
    ui_text_small(
        frame,
        app,
        manage_r.x + 4.0,
        manage_r,
        manage_lbl,
        if manage_hov { p.accent } else { p.text_dim },
        manage_r,
    );
    app.hits.agent.push(manage_r, manage_hit);

    // 2. 逐行绘制常驻 Bot 条目（状态圆点 + 名称 + 右侧状态/Worker 轻量标签）
    let mut y = head.bottom() + 2.0;
    for idx in 0..shown_count {
        if y + BOT_ROW_H > area.bottom() - 28.0 {
            break;
        }
        let bot = app.agent.sidebar_bots[idx].clone();
        let row_r = Rect::new(area.x + 8.0, y, (area.w - 16.0).max(20.0), BOT_ROW_H);
        let hit = AgentHit::SidebarBot(idx);
        let is_active = active_bot_id.as_deref() == Some(bot.bot_id.as_str());
        let is_hover = hover == Some(hit);

        if is_active {
            frame.rect_clipped(row_r, RADIUS_ROW, ui::neutral_selected(p, surface), area);
        } else if is_hover {
            frame.rect_clipped(row_r, RADIUS_ROW, p.hover, area);
        }

        let cy = row_r.y + row_r.h / 2.0;
        let dot_col = if is_active {
            p.accent
        } else if bot.online {
            p.git_added
        } else {
            p.text_dim
        };
        let dot_r = Rect::new(row_r.x + 9.0, cy - 3.0, 6.0, 6.0);
        frame.rect_clipped(dot_r, 3.0, dot_col, row_r);

        let tag = if bot.active_workers > 0 {
            format!("W:{}", bot.active_workers)
        } else if bot.online {
            "在线".to_owned()
        } else {
            "离线".to_owned()
        };
        let tag_w = frame.measure(Font::ui(app.fonts.ui_small), &tag);
        let right_edge = row_r.right() - 8.0;
        let tag_x = right_edge - tag_w;
        let tag_col = if bot.online || is_active {
            p.git_added
        } else {
            p.text_dim
        };
        if tag_x > row_r.x + 56.0 {
            ui_text_small(frame, app, tag_x, row_r, &tag, tag_col, row_r);
        }

        let name_x = row_r.x + 21.0;
        let name_max_w = ((tag_x - 6.0) - name_x).max(20.0);
        let label = if bot.name.trim().is_empty() {
            bot.bot_id.as_str()
        } else {
            bot.name.as_str()
        };
        let shown = truncate_end(frame, label, app.fonts.ui_small, name_max_w);
        let name_col = if is_active || is_hover {
            p.text
        } else if bot.online {
            p.text_muted
        } else {
            p.text_dim
        };
        ui_text_small(frame, app, name_x, row_r, &shown, name_col, row_r);
        app.hits.agent.push(row_r, hit);
        y += BOT_ROW_H + 1.0;
    }

    // 3. 底部分隔发丝线，将常驻 Bots 与普通项目对话树清晰分层
    let div_y = y + 4.0;
    frame.rect(
        Rect::new(area.x + 12.0, div_y, (area.w - 24.0).max(12.0), 1.0),
        ui::soft_divider(p),
    );
    div_y + 7.0
}
