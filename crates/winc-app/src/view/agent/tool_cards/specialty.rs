//! 【Winc Agent】【专属语义工具卡片】统一适配子代理、MCP、网络抓取/检索、文件删除/移动、技能、模式切换、
//! Jev 路由/审计以及单条读取探索：
//! - 每类工具具备清晰独立的线性矢量图标与克制语义徽标（例如 `子代理`、`MCP · server`、域名胶囊、`删除`、`技能`、`Jev 路由`）；
//! - 折叠态保持 Synara 极简去盒化单行节奏，展开输出或附带图片时平滑升级为 12px 细描边圆角卡。

use cpui_render::{Color, Font, Frame, Rect};

use super::{ToolCardKind, ToolViewArgs, draw_status_mark, is_tool_open, status_reserve};
use crate::app::agent::subagent_view::ChildViewHit;
use crate::app::agent::AgentHit;
use crate::app::{App, Hover};
use crate::icons::{self, Direction};
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::agent::icons as agent_icons;
use crate::view::agent::tool_card::{
    draw_console_output, draw_tool_images, measure_console_output_height,
    measure_tool_images_height, shorten_workspace_in_text,
};
use crate::view::agent::ui;
use crate::view::{truncate_end, ui_text_small};

/// 为顶部吸顶折叠标题栏提供专属语义工具标题与语义胶囊。
pub(super) fn sticky_summary(
    app: &App,
    args: &ToolViewArgs<'_>,
    kind: ToolCardKind,
) -> (String, Option<String>) {
    (
        format_semantic_title(app, args, kind),
        extract_semantic_badge(args, kind),
    )
}

/// 估算专属语义工具卡片的逻辑高度。
pub(super) fn measure_height(
    app: &App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    _kind: ToolCardKind,
    content_w: f32,
) -> f32 {
    let is_open = is_tool_open(app, args);
    let out_h =
        measure_console_output_height(app, frame, args.entry_id, args.output, is_open, content_w);
    let img_h = measure_tool_images_height(app, args.entry_id, args.images, args.image_collapsed);
    if out_h > 0.0 || img_h > 0.0 {
        30.0 + out_h + img_h + 6.0
    } else {
        26.0
    }
}

/// 绘制专属语义工具行或展开圆角卡片。
pub(super) fn draw(
    app: &mut App,
    frame: &mut Frame<'_>,
    args: &ToolViewArgs<'_>,
    card_kind: ToolCardKind,
    rect: Rect,
    clip: Rect,
) {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let hit = AgentHit::ToolToggle(args.entry_id);
    let is_open = is_tool_open(app, args);
    let has_body = (is_open && !args.output.trim().is_empty())
        || (!args.images.is_empty() && !args.image_collapsed);

    let s_low = args.status.trim().to_ascii_lowercase();
    let is_failed = matches!(s_low.as_str(), "failed" | "error");
    let is_running = matches!(s_low.as_str(), "in_progress" | "running" | "pending");

    // 1. 有展开正文或内联图时使用 12px 细描边圆角卡；纯折叠行按文案宽度贴合融入时间线
    if has_body {
        let border = if is_failed {
            p.error.alpha(0.32)
        } else {
            ui::hairline(p)
        };
        ui::draw_bordered_card(
            frame,
            rect,
            ui::RADIUS_SURFACE,
            border,
            ui::elevated_surface(p),
            clip,
        );
    }

    let badge = extract_semantic_badge(args, card_kind);
    let title_text = format_semantic_title(app, args, card_kind);
    let can_open_view = card_kind == ToolCardKind::Subagent
        && app.can_open_subagent_view_for_tool(args.entry_id, args.raw_input, args.output);
    let view_pill_w = if can_open_view {
        ui::measure_pill_w(app, frame, "工作视图") + 8.0
    } else {
        0.0
    };
    let badge_w = badge
        .as_deref()
        .map(|b| ui::measure_pill_w(app, frame, b) + 8.0)
        .unwrap_or(0.0);

    let text_w = frame.measure(Font::ui(app.fonts.ui_small), &title_text);
    let head_h = if has_body { 30.0 } else { 26.0 };
    let head_w = if has_body {
        rect.w
    } else {
        (text_w + 48.0 + badge_w + view_pill_w + status_reserve(args.status)).min(rect.w)
    };
    let head = Rect::new(rect.x, rect.y, head_w, head_h);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(
            if has_body { head.inset(2.0, 2.0) } else { head },
            RADIUS_ROW,
            p.hover,
            clip,
        );
    }
    let cy = head.y + head.h / 2.0;

    // 2. 绘制各工具类别专属线性矢量图标
    let ix = if has_body { head.x + 13.0 } else { head.x + 10.0 };
    let icon_col = semantic_icon_color(p, card_kind, is_failed, is_running, hovered || has_body);
    draw_semantic_icon(frame, card_kind, (ix, cy), icon_col, clip);

    // 3. 右侧折叠箭头 + 运行中/失败态标 + 轻量语义胶囊
    let chevron_x = head.right() - 10.0;
    let mut right_edge = draw_status_mark(frame, p, args.status, chevron_x - 10.0, cy, clip);
    icons::chevron(
        frame,
        (chevron_x, cy),
        5.0,
        if is_open {
            Direction::Down
        } else {
            Direction::Right
        },
        if hovered { p.text } else { p.text_dim },
        clip,
    );

    let mut subagent_view_hit_rect: Option<(Rect, AgentHit)> = None;
    if can_open_view {
        let vw = ui::measure_pill_w(app, frame, "工作视图");
        if right_edge - vw > ix + 48.0 {
            let vhit = AgentHit::ChildView(ChildViewHit::OpenSubagent(args.entry_id));
            let vhov = hover == Some(vhit);
            let vr = Rect::new(right_edge - vw, cy - 9.0, vw, 18.0);
            let base = ui::elevated_surface(p);
            let (vbg, vbd, vfg) = if vhov {
                (
                    ui::tinted_surface(base, p.accent, 0.22),
                    Some(p.accent.alpha(0.55)),
                    p.accent,
                )
            } else {
                (
                    ui::tinted_surface(base, p.accent, 0.10),
                    Some(p.accent.alpha(0.30)),
                    p.accent,
                )
            };
            let _ = ui::draw_pill_badge(app, frame, vr.x, cy, "工作视图", vbg, vbd, vfg, clip);
            subagent_view_hit_rect = Some((vr, vhit));
            right_edge = right_edge - vw - 6.0;
        }
    }

    if let Some(b) = badge.as_deref() {
        let bw = ui::measure_pill_w(app, frame, b);
        if right_edge - bw > ix + 52.0 {
            let (bg, fg) = semantic_badge_colors(p, card_kind, is_failed, is_running);
            ui::draw_pill_badge(app, frame, right_edge - bw, cy, b, bg, None, fg, clip);
            right_edge = right_edge - bw - 8.0;
        }
    }

    let text_x = ix + 13.0;
    let max_title_w = (right_edge - text_x).max(20.0);
    let txt = truncate_end(frame, &title_text, app.fonts.ui_small, max_title_w);
    let title_col = if has_body || hovered {
        p.text
    } else {
        p.text_muted
    };
    if is_running {
        ui::draw_shimmer_text(app, frame, text_x, head, &txt, p.text_dim, p.text, clip);
    } else {
        ui_text_small(frame, app, text_x, head, &txt, title_col, clip);
    }
    app.hits.agent.push(head.intersect(clip), hit);
    if let Some((vr, vhit)) = subagent_view_hit_rect {
        app.hits.agent.push(vr.intersect(clip), vhit);
    }

    // 4. 展开输出框与内联图像预览
    let mut y = head.bottom() + 4.0;
    y = draw_console_output(app, frame, args.entry_id, args.output, is_open, rect, y, clip);
    let _ = draw_tool_images(
        app,
        frame,
        args.entry_id,
        args.images,
        args.image_collapsed,
        rect,
        y,
        clip,
    );
}

/// 按语义类别绘制对应极简矢量图标。
fn draw_semantic_icon(
    frame: &mut Frame<'_>,
    kind: ToolCardKind,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    match kind {
        ToolCardKind::Delete => agent_icons::trash(frame, center, color, clip),
        ToolCardKind::Move => agent_icons::move_arrow(frame, center, color, clip),
        ToolCardKind::Subagent => agent_icons::subagent_nodes(frame, center, color, clip),
        ToolCardKind::Mcp => agent_icons::plug_connect(frame, center, color, clip),
        ToolCardKind::Web => agent_icons::globe(frame, center, color, clip),
        ToolCardKind::Skill => agent_icons::book_skill(frame, center, color, clip),
        ToolCardKind::SwitchMode => agent_icons::shield_mode(frame, center, false, color, clip),
        ToolCardKind::Jev => agent_icons::shield_audit(frame, center, color, clip),
        ToolCardKind::ReadSearch => icons::search(frame, center, 0.78, color, clip),
        _ => icons::sparkle(frame, center, color, clip),
    }
}

/// 根据工具语义与状态确定图标着色（默认极简中性，仅报错/删除/运行态微弱点染）。
fn semantic_icon_color(
    p: &Palette,
    kind: ToolCardKind,
    is_failed: bool,
    is_running: bool,
    emphasized: bool,
) -> Color {
    if is_failed || kind == ToolCardKind::Delete {
        return p.error;
    }
    if is_running && matches!(kind, ToolCardKind::Subagent | ToolCardKind::Web | ToolCardKind::Mcp)
    {
        return p.accent;
    }
    if emphasized { p.text_muted } else { p.text_dim }
}

/// 根据工具类别返回徽标胶囊的底色与文字色。
fn semantic_badge_colors(
    p: &Palette,
    kind: ToolCardKind,
    is_failed: bool,
    is_running: bool,
) -> (Color, Color) {
    let base = ui::elevated_surface(p);
    if is_failed || kind == ToolCardKind::Delete {
        return (ui::tinted_surface(base, p.error, 0.12), p.error);
    }
    if is_running && kind == ToolCardKind::Subagent {
        return (ui::tinted_surface(base, p.accent, 0.12), p.accent);
    }
    (ui::soft_surface(p), p.text_dim)
}

/// 为专属工具提取短小克制的语义徽标（例如子代理角色、MCP 服务名、网页域名或能力标签）。
fn extract_semantic_badge(args: &ToolViewArgs<'_>, kind: ToolCardKind) -> Option<String> {
    match kind {
        ToolCardKind::Subagent => {
            if let Some(role) = first_str_key(args.raw_input, &["Role", "role", "TypeName", "type"])
            {
                return Some(format!("子代理 · {role}"));
            }
            Some("子代理".to_owned())
        }
        ToolCardKind::Mcp => {
            if let Some(srv) = first_str_key(args.raw_input, &["ServerName", "serverName", "server"])
            {
                return Some(format!("MCP · {srv}"));
            }
            if let Some(rest) = args.name.strip_prefix("mcp__")
                && let Some((srv, _)) = rest.split_once("__")
                && !srv.is_empty()
            {
                return Some(format!("MCP · {srv}"));
            }
            Some("MCP".to_owned())
        }
        ToolCardKind::Web => {
            if let Some(url) = first_str_key(args.raw_input, &["url", "Url", "domain"])
                && let Some(host) = extract_url_host(url)
            {
                return Some(host);
            }
            if args.name.to_ascii_lowercase().contains("search") {
                Some("网络检索".to_owned())
            } else {
                Some("网络".to_owned())
            }
        }
        ToolCardKind::Delete => Some("删除".to_owned()),
        ToolCardKind::Move => Some("移动".to_owned()),
        ToolCardKind::Skill => Some("技能".to_owned()),
        ToolCardKind::SwitchMode => Some("模式".to_owned()),
        ToolCardKind::Jev => {
            let low = args.kind.to_ascii_lowercase();
            if low == "jev_audit" || args.name.eq_ignore_ascii_case("jev_audit") {
                Some("Jev 审计".to_owned())
            } else if args.name.eq_ignore_ascii_case("request_capability") {
                Some("Jev 能力".to_owned())
            } else {
                Some("Jev 路由".to_owned())
            }
        }
        _ => None,
    }
}

/// 生成精简后的语义标题，自动缩短工作区路径前缀。
fn format_semantic_title(app: &App, args: &ToolViewArgs<'_>, kind: ToolCardKind) -> String {
    let raw = if !args.title.trim().is_empty() {
        args.title.trim().to_owned()
    } else if kind == ToolCardKind::Mcp
        && let Some(tool) = first_str_key(args.raw_input, &["ToolName", "toolName", "tool"])
    {
        tool.to_owned()
    } else if kind == ToolCardKind::Mcp
        && let Some(rest) = args.name.strip_prefix("mcp__")
        && let Some((_, tool)) = rest.split_once("__")
    {
        tool.to_owned()
    } else {
        args.name.to_owned()
    };
    if matches!(
        kind,
        ToolCardKind::ReadSearch | ToolCardKind::Delete | ToolCardKind::Move
    ) {
        shorten_workspace_in_text(app, &raw)
    } else {
        raw
    }
}

/// 从 JSON 对象中按候选键名读取首个非空字符串字段。
fn first_str_key<'a>(input: Option<&'a serde_json::Value>, keys: &[&str]) -> Option<&'a str> {
    let inp = input?;
    for key in keys {
        if let Some(s) = inp.get(*key).and_then(serde_json::Value::as_str) {
            let t = s.trim();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

/// 从 URL 中提取精简主机名（如 `https://github.com/org/repo` -> `github.com`）。
fn extract_url_host(raw: &str) -> Option<String> {
    let no_scheme = raw
        .trim()
        .strip_prefix("https://")
        .or_else(|| raw.trim().strip_prefix("http://"))
        .unwrap_or(raw.trim());
    let host = no_scheme.split(['/', '?', '#']).next()?.trim();
    if host.is_empty() || host.len() > 36 {
        return None;
    }
    Some(host.to_owned())
}
