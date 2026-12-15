//! 【Jev】【预选卡片】折叠时展示路由摘要，展开后按内核分组展示候选概率。

use cpui_render::{Font, Frame, Rect};

use super::jev_parse::{Report, parse};
use super::{ToolViewArgs, draw_status_mark, is_tool_open, status_reserve};
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::view::agent::tool_card::{draw_console_output, measure_console_output_height};
use crate::view::agent::{icons as agent_icons, ui};
use crate::view::{truncate_end, ui_text_small};

const HEAD: f32 = 32.0;
const ROW: f32 = 24.0;

/// 【Jev】【路由识别】根据 args 中的名称或类别判断是否为无附件的预选记录。
pub(super) fn is_route(args: &ToolViewArgs<'_>) -> bool {
    args.images.is_empty()
        && [args.kind, args.name]
            .iter()
            .any(|v| v.trim().eq_ignore_ascii_case("jev_route"))
}

/// 【Jev】【卡片高度】根据 app 展开状态和 args 明细返回高度，非标准输出复用 frame 与 width 测量原文。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    width: f32,
) -> f32 {
    if !is_tool_open(app, args) || args.output.trim().is_empty() {
        return 26.0;
    }
    let Some(report) = parse(args.output) else {
        return HEAD
            + 6.0
            + measure_console_output_height(app, frame, args.entry_id, args.output, true, width);
    };
    let groups = 1 + usize::from(report.items.len() > report.hits);
    HEAD + ROW * (1 + groups + report.items.len()) as f32 + 8.0
}

/// 【Jev】【路由展示】将 args 的标题和展开报告绘制到 frame 的 rect 内，在 app 登记 clip 内的点击区域，无返回值。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    rect: Rect,
    clip: Rect,
) {
    let open = is_tool_open(app, args) && !args.output.trim().is_empty();
    let report = open.then(|| parse(args.output)).flatten();
    let p = &*app.palette;
    let hit = AgentHit::ToolToggle(args.entry_id);
    let hovered = matches!(app.pointer.hover, Hover::Agent(h) if h == hit);
    let tone = match args.status {
        "degraded" => p.warning,
        "error" | "failed" => p.error,
        _ => p.accent,
    };
    let font = Font::ui(app.fonts.ui_small);
    let label = "Jev 路由";
    let label_w = frame.measure(font, label);
    let title = args.title.trim();
    let title = report
        .as_ref()
        .and_then(|r| title.strip_suffix(&format!(" ({})", r.elapsed)))
        .unwrap_or(title);
    let base = ui::elevated_surface(p);
    // 1. 折叠行宽度贴合正文，展开时覆盖整张卡片
    let head = if open {
        ui::draw_bordered_card(frame, rect, ui::RADIUS_SURFACE, ui::hairline(p), base, clip);
        Rect { h: HEAD, ..rect }
    } else {
        let natural = label_w + frame.measure(font, title) + 65.0 + status_reserve(args.status);
        Rect {
            w: natural.min(rect.w),
            h: 26.0,
            ..rect
        }
    };
    let cy = head.y + head.h / 2.0;
    let inner = clip.intersect(head);
    if hovered {
        frame.rect_clipped(head.inset(2.0, 2.0), 7.0, p.hover, inner);
    }
    // 2. 固定路由标识和折叠箭头，候选摘要在二者之间截断
    let badge = Rect::new(head.x + 4.0, cy - 10.0, label_w + 28.0, 20.0);
    frame.rect_clipped(
        badge,
        7.0,
        ui::tinted_surface(base, tone, if p.dark { 0.16 } else { 0.08 }),
        inner,
    );
    agent_icons::subagent_nodes(frame, (badge.x + 11.0, cy), tone, inner);
    ui_text_small(frame, app, badge.x + 21.0, badge, label, tone, inner);
    let right = draw_status_mark(frame, p, args.status, head.right() - 21.0, cy, inner);
    icons::chevron(
        frame,
        (head.right() - 11.0, cy),
        4.6,
        if open {
            Direction::Down
        } else {
            Direction::Right
        },
        p.text_muted,
        inner,
    );
    let x = badge.right() + 8.0;
    if right > x + 12.0 {
        let shown = truncate_end(frame, title, app.fonts.ui_small, right - x);
        ui_text_small(
            frame,
            app,
            x,
            head,
            &shown,
            if open || hovered {
                p.text
            } else {
                p.text_muted
            },
            inner,
        );
    }
    // 3. 复用折叠动作与右键菜单，保留工具原始输出供复制
    if let Some(report) = report {
        let body = Rect::new(
            rect.x + 12.0,
            head.bottom(),
            (rect.w - 24.0).max(0.0),
            rect.h - HEAD,
        );
        draw_report(app, frame, report, body, clip.intersect(body));
    } else if open {
        draw_console_output(
            app,
            frame,
            args.entry_id,
            args.output,
            true,
            rect,
            head.bottom() + 4.0,
            clip,
        );
    }
    app.hits.agent.push(inner, hit);
}

/// 【Jev】【概率列表】根据 app 主题在 frame 的 body 中绘制 report，仅绘制 clip 内可见行，无返回值。
fn draw_report(app: &App, frame: &mut Frame<'_>, report: Report<'_>, body: Rect, clip: Rect) {
    let p = &*app.palette;
    let font = Font::ui(app.fonts.ui_small);
    let mut row = Rect { h: ROW, ..body };
    // 1. 窄列先保留阈值与候选总数，隐藏分类明细
    let counts = if body.w >= 380.0 {
        report.counts
    } else {
        report.counts.split('（').next().unwrap_or_default()
    };
    let meta = format!(
        "候选 {counts}    阈值 {}    耗时 {}",
        report.threshold, report.elapsed
    );
    let shown = truncate_end(frame, &meta, app.fonts.ui_small, body.w);
    ui_text_small(frame, app, row.x, row, &shown, p.text_muted, clip);
    row.y += ROW;
    // 2. 每组保留明确标题，分数和概率条右对齐
    let (hits, misses) = report.items.split_at(report.hits);
    for (matched, items) in [(true, hits), (false, misses)] {
        if !matched && items.is_empty() {
            break;
        }
        let tone = if matched { p.accent } else { p.text_muted };
        let label = if items.is_empty() {
            "无达标候选".to_owned()
        } else if matched {
            format!("命中 {} 项", items.len())
        } else {
            format!("未达标参考 {} 项", items.len())
        };
        ui_text_small(frame, app, row.x, row, &label, tone, clip);
        let x = row.x + frame.measure(font, &label) + 10.0;
        frame.rect_clipped(
            Rect::new(x, row.y + ROW / 2.0, (row.right() - x).max(0.0), 1.0),
            0.0,
            ui::soft_divider(p),
            clip,
        );
        row.y += ROW;
        for item in items {
            if row.y >= clip.bottom() {
                return;
            }
            if row.bottom() > clip.y {
                let cy = row.y + ROW / 2.0;
                let score = format!("{:.0}%", item.probability * 100.0);
                let sx = row.right() - frame.measure(font, &score);
                ui_text_small(frame, app, sx, row, &score, tone, clip);
                let mut right = row.right() - frame.measure(font, "100%") - 8.0;
                if body.w >= 280.0 {
                    let track = Rect::new(right - 72.0, cy - 2.0, 72.0, 4.0);
                    frame.rect_clipped(track, 2.0, p.text_dim.alpha(0.14), clip);
                    frame.rect_clipped(
                        Rect {
                            w: track.w * item.probability,
                            ..track
                        },
                        2.0,
                        tone,
                        clip,
                    );
                    right = track.x - 10.0;
                }
                let mut x = row.x;
                if body.w >= 155.0 {
                    x = ui::draw_pill_badge(
                        app,
                        frame,
                        x,
                        cy,
                        item.kind,
                        ui::soft_surface(p),
                        None,
                        p.text_muted,
                        clip,
                    ) + 8.0;
                }
                let name = truncate_end(frame, item.name, app.fonts.ui_small, (right - x).max(0.0));
                ui_text_small(
                    frame,
                    app,
                    x,
                    row,
                    &name,
                    if matched { p.text } else { p.text_muted },
                    clip,
                );
            }
            row.y += ROW;
        }
    }
}
