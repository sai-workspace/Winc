//! 【Winc Agent】【统一模型与供应商图标绘制】为输入台当前模型按钮、模型/后端选择浮层列表项
//! 以及供应商接入/预设面板提供统一的 `models.dev` 单色矢量图标绘制能力；按主题色与物理缩放
//! 光栅化，未命中、加载中或离线时优雅回退至模型图标或双字母徽标。

use cpui_render::{Color, Frame, Rect, Stroke};
use winc_agent::model_logos::{
    load_cached_logo_for_model, load_cached_logo_for_provider, model_logo_query_key,
    provider_logo_query_key, resolve_logo_candidates, resolve_provider_logo_candidates,
};

use crate::app::App;
use crate::app::agent::AgentPickerKind;
use crate::app::agent::connect::presets::ProviderKind;
use crate::icons;

/// 输入台与选择浮层模型图标逻辑边长（`models.dev` 40×40 视口自带约 10% 光学留白，15px 视觉重量与 13px 线性图标一致）。
pub(super) const MODEL_LOGO_SIZE: f32 = 15.0;

/// 【模型图标】【输入台模型按钮绘制】绘制当前模型的 `models.dev` 矢量图标，未就绪时静默回退芯片图标。
///
/// 参数:
/// - `app`: 应用状态（读取当前模型并维护图标缓存）
/// - `frame`: 当前渲染帧
/// - `center`: 图标逻辑中心坐标
/// - `color`: 目标主题前景色（适配浅色/深色与悬停态）
/// - `clip`: 裁剪区域
pub(super) fn draw_composer_model_logo(
    app: &mut App,
    frame: &mut Frame<'_>,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    let raw_id = app.current_agent_model_raw_id();
    let display = app.current_agent_model_label();
    let backend = app.active_agent_backend_id();
    draw_model_logo(app, frame, &raw_id, &display, &backend, center, MODEL_LOGO_SIZE, color, clip);
}

/// 【模型图标】【选择浮层行图标绘制】在模型或后端选择浮层行左侧绘制对应矢量图标，未就绪时回退芯片图标。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `kind`: 浮层类别（仅 `Model` 与 `Backend` 展示模型/品牌图标）
/// - `item_id`: 候选项原始 ID
/// - `item_label`: 候选项展示名
/// - `center`: 图标逻辑中心坐标
/// - `color`: 目标主题前景色
/// - `clip`: 裁剪区域
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_picker_item_logo(
    app: &mut App,
    frame: &mut Frame<'_>,
    kind: AgentPickerKind,
    item_id: &str,
    item_label: &str,
    center: (f32, f32),
    color: Color,
    clip: Rect,
) {
    if kind == AgentPickerKind::Backend {
        let canonical = winc_agent::canonical_backend_id(item_id);
        if canonical == "builtin" {
            icons::stroke(frame, icons::Icon::Cpu, center, color, clip);
            return;
        }
        draw_model_logo(
            app,
            frame,
            "",
            item_label,
            &canonical,
            center,
            MODEL_LOGO_SIZE,
            color,
            clip,
        );
    }
}

/// 【模型图标】【统一供应商图标绘制】优先绘制 `models.dev` 厂商矢量图标；
/// 未收录或离线时按来源分类绘制克制的几何线框图标（立方体 / 本机终端 / 聚合网关），避免双字母缩写与名称重复。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `provider_id`: 供应商配置 ID
/// - `display_name`: 供应商展示名称
/// - `base_url`: 接口基础地址
/// - `kind`: 供应商来源分类（决定回退几何图标样式）
/// - `box_rect`: 外层图标方块矩形
/// - `logo_size`: SVG 逻辑边长
/// - `color`: 图标前景色
/// - `clip`: 裁剪区域
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_provider_icon(
    app: &mut App,
    frame: &mut Frame<'_>,
    provider_id: &str,
    display_name: &str,
    base_url: &str,
    kind: ProviderKind,
    box_rect: Rect,
    logo_size: f32,
    color: Color,
    clip: Rect,
) {
    if draw_provider_logo_if_ready(
        app,
        frame,
        provider_id,
        display_name,
        base_url,
        box_rect,
        logo_size,
        color,
        clip,
    ) {
        return;
    }
    let center = (
        box_rect.x + box_rect.w / 2.0,
        box_rect.y + box_rect.h / 2.0,
    );
    match kind {
        ProviderKind::Local => draw_provider_local_glyph(frame, center, color, clip),
        ProviderKind::Relay => draw_provider_relay_glyph(frame, center, color, clip),
        ProviderKind::Vendor | ProviderKind::Custom => {
            draw_provider_cube_glyph(frame, center, color, clip);
        }
    }
}

/// 绘制 Magpie 同款通用供应商六边形线框立方体图标（替代冗余字母缩写）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `center`: 图标逻辑中心坐标
/// - `color`: 线条前景色
/// - `clip`: 裁剪区域
pub(super) fn draw_provider_cube_glyph(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    color: Color,
    clip: Rect,
) {
    let rx = 5.2_f32;
    let ry = 2.7_f32;
    let h = 5.5_f32;
    let top = (cx, cy - h);
    let tr = (cx + rx, cy - ry);
    let br = (cx + rx, cy + ry);
    let bot = (cx, cy + h);
    let bl = (cx - rx, cy + ry);
    let tl = (cx - rx, cy - ry);
    let mid = (cx, cy + 0.2);
    let strokes = [
        Stroke::Line(top.0, top.1, tr.0, tr.1),
        Stroke::Line(tr.0, tr.1, br.0, br.1),
        Stroke::Line(br.0, br.1, bot.0, bot.1),
        Stroke::Line(bot.0, bot.1, bl.0, bl.1),
        Stroke::Line(bl.0, bl.1, tl.0, tl.1),
        Stroke::Line(tl.0, tl.1, top.0, top.1),
        Stroke::Line(tl.0, tl.1, mid.0, mid.1),
        Stroke::Line(tr.0, tr.1, mid.0, mid.1),
        Stroke::Line(mid.0, mid.1, bot.0, bot.1),
    ];
    frame.stroke(&strokes, 1.15, color, clip);
}

/// 绘制本机推理服务的极简终端主机几何线框图标。
fn draw_provider_local_glyph(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    color: Color,
    clip: Rect,
) {
    let x0 = cx - 5.5;
    let x1 = cx + 5.5;
    let y0 = cy - 4.5;
    let y1 = cy + 2.5;
    let strokes = [
        // 屏幕矩形框
        Stroke::Line(x0, y0, x1, y0),
        Stroke::Line(x1, y0, x1, y1),
        Stroke::Line(x1, y1, x0, y1),
        Stroke::Line(x0, y1, x0, y0),
        // 底座连杆与底托
        Stroke::Line(cx, y1, cx, cy + 5.0),
        Stroke::Line(cx - 3.2, cy + 5.0, cx + 3.2, cy + 5.0),
    ];
    frame.stroke(&strokes, 1.15, color, clip);
}

/// 绘制聚合中转网关的极简三节点路由线框图标。
fn draw_provider_relay_glyph(
    frame: &mut Frame<'_>,
    (cx, cy): (f32, f32),
    color: Color,
    clip: Rect,
) {
    let top = (cx, cy - 4.2);
    let bl = (cx - 4.4, cy + 3.4);
    let br = (cx + 4.4, cy + 3.4);
    let strokes = [
        Stroke::Line(top.0, top.1, bl.0, bl.1),
        Stroke::Line(top.0, top.1, br.0, br.1),
        Stroke::Line(bl.0, bl.1, br.0, br.1),
    ];
    frame.stroke(&strokes, 1.15, color, clip);
    for (px, py) in [top, bl, br] {
        frame.rect_clipped(Rect::new(px - 1.5, py - 1.5, 3.0, 3.0), 1.5, color, clip);
    }
}

/// 【模型图标】【尝试绘制供应商矢量图标】命中 `models.dev` 缓存时居中绘制并返回 `true`；
/// 未收录或加载中时返回 `false`，交由调用方绘制统一几何线框图标（避免字母缩写与名称重复）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `provider_id`: 供应商配置 ID
/// - `display_name`: 供应商展示名称
/// - `base_url`: 接口基础地址
/// - `box_rect`: 目标图标方块矩形
/// - `logo_size`: SVG 逻辑边长
/// - `color`: 图标前景色
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 已绘制出就绪 SVG 图标时返回 `true`，否则返回 `false`
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_provider_logo_if_ready(
    app: &mut App,
    frame: &mut Frame<'_>,
    provider_id: &str,
    display_name: &str,
    base_url: &str,
    box_rect: Rect,
    logo_size: f32,
    color: Color,
    clip: Rect,
) -> bool {
    let candidates = resolve_provider_logo_candidates(provider_id, display_name, base_url);
    let query_key = provider_logo_query_key(provider_id, base_url);

    if !app.agent.model_logos.contains_query(&query_key)
        && app
            .agent
            .model_logos
            .bind_from_shared_pool(&query_key, &candidates)
            .is_none()
        && app.agent.host.is_some()
        && !candidates.is_empty()
    {
        if let Some(cached) = load_cached_logo_for_provider(provider_id, display_name, base_url) {
            app.agent.model_logos.insert_ready(query_key.clone(), cached);
        } else {
            let primary = candidates.first().cloned();
            let already_fetching = primary
                .as_deref()
                .is_some_and(|cid| app.agent.model_logos.is_candidate_in_flight(cid));
            if !already_fetching {
                app.agent
                    .model_logos
                    .mark_fetching(query_key.clone(), primary);
                if let Some(host) = &app.agent.host
                    && host
                        .fetch_provider_logo(
                            query_key.clone(),
                            provider_id.to_owned(),
                            display_name.to_owned(),
                            base_url.to_owned(),
                        )
                        .is_err()
                {
                    app.agent.model_logos.mark_unavailable(query_key.clone());
                }
            } else {
                app.agent
                    .model_logos
                    .mark_waiting_in_flight(query_key.clone(), primary);
            }
        }
    }

    let center = (
        box_rect.x + box_rect.w / 2.0,
        box_rect.y + box_rect.h / 2.0,
    );
    draw_ready_svg(
        app,
        frame,
        &query_key,
        &candidates,
        center,
        logo_size,
        color,
        clip,
    )
}

/// 【模型图标】【模型行原厂图标绘制】仅在模型具备已知原厂键 `maker_key` 时绘制对应的 `models.dev` 矢量图标；
/// 未知原厂（如 `Hy4`）留空以保持列表文字纵列齐整（对齐 Magpie 模型列表视觉规范）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `maker_key`: 规范模型原厂键（空串表示无原厂图标）
/// - `raw_id`: 原始模型 ID
/// - `display`: 模型展示名
/// - `center`: 图标逻辑中心坐标
/// - `logo_size`: SVG 逻辑边长
/// - `color`: 图标前景色
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 已绘制出就绪 SVG 图标时返回 `true`，留空或加载中返回 `false`
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_model_maker_logo(
    app: &mut App,
    frame: &mut Frame<'_>,
    maker_key: &str,
    raw_id: &str,
    display: &str,
    center: (f32, f32),
    logo_size: f32,
    color: Color,
    clip: Rect,
) -> bool {
    if maker_key.trim().is_empty() {
        return false;
    }
    let query_key = provider_logo_query_key(maker_key, "");
    let candidates = vec![maker_key.to_owned()];

    // 1. 优先命中内存共享池与磁盘缓存，否则发起异步下载
    if !app.agent.model_logos.contains_query(&query_key)
        && app
            .agent
            .model_logos
            .bind_from_shared_pool(&query_key, &candidates)
            .is_none()
        && app.agent.host.is_some()
    {
        if let Some(cached) = load_cached_logo_for_provider(maker_key, display, "")
            .or_else(|| load_cached_logo_for_model(raw_id, display, "builtin"))
        {
            app.agent.model_logos.insert_ready(query_key.clone(), cached);
        } else {
            let primary = Some(maker_key.to_owned());
            let already_fetching = app.agent.model_logos.is_candidate_in_flight(maker_key);
            if !already_fetching {
                app.agent
                    .model_logos
                    .mark_fetching(query_key.clone(), primary);
                if let Some(host) = &app.agent.host
                    && host
                        .fetch_provider_logo(
                            query_key.clone(),
                            maker_key.to_owned(),
                            display.to_owned(),
                            String::new(),
                        )
                        .is_err()
                {
                    app.agent.model_logos.mark_unavailable(query_key.clone());
                }
            } else {
                app.agent
                    .model_logos
                    .mark_waiting_in_flight(query_key.clone(), primary);
            }
        }
    }

    draw_ready_svg(
        app,
        frame,
        &query_key,
        &candidates,
        center,
        logo_size,
        color,
        clip,
    )
}

/// 内部通用模型图标解析、按需拉取与芯片图标回退绘制。
#[allow(clippy::too_many_arguments)]
fn draw_model_logo(
    app: &mut App,
    frame: &mut Frame<'_>,
    raw_id: &str,
    display: &str,
    backend: &str,
    center: (f32, f32),
    logo_size: f32,
    color: Color,
    clip: Rect,
) {
    if raw_id.trim().is_empty() && display == "未选择模型" && backend == "builtin" {
        icons::stroke(frame, icons::Icon::Cpu, center, color, clip);
        return;
    }

    let query_key = model_logo_query_key(raw_id, display, backend);
    let candidates = resolve_logo_candidates(raw_id, display, backend);

    // 1. 首次遇到该查询键时，先探测共享池 -> 再查本地磁盘缓存 -> 最后合并去重派发后台异步下载
    if !app.agent.model_logos.contains_query(&query_key)
        && app
            .agent
            .model_logos
            .bind_from_shared_pool(&query_key, &candidates)
            .is_none()
        && app.agent.host.is_some()
    {
        if let Some(cached) = load_cached_logo_for_model(raw_id, display, backend) {
            app.agent.model_logos.insert_ready(query_key.clone(), cached);
        } else {
            let primary = candidates.first().cloned();
            let already_fetching = primary
                .as_deref()
                .is_some_and(|cid| app.agent.model_logos.is_candidate_in_flight(cid));
            if !already_fetching {
                app.agent
                    .model_logos
                    .mark_fetching(query_key.clone(), primary);
                if let Some(host) = &app.agent.host
                    && host
                        .fetch_model_logo(
                            query_key.clone(),
                            raw_id.to_owned(),
                            display.to_owned(),
                            backend.to_owned(),
                        )
                        .is_err()
                {
                    app.agent.model_logos.mark_unavailable(query_key.clone());
                }
            } else {
                app.agent
                    .model_logos
                    .mark_waiting_in_flight(query_key.clone(), primary);
            }
        }
    }

    // 2. 命中共享缓存则绘制光栅化 SVG，否则静默回退默认芯片图标
    if !draw_ready_svg(
        app,
        frame,
        &query_key,
        &candidates,
        center,
        logo_size,
        color,
        clip,
    ) {
        icons::stroke(frame, icons::Icon::Cpu, center, color, clip);
    }
}

/// 若缓存中已有就绪 SVG，则按当前帧缩放与主题色光栅化并像素对齐绘制，成功返回 `true`。
#[allow(clippy::too_many_arguments)]
fn draw_ready_svg(
    app: &mut App,
    frame: &mut Frame<'_>,
    query_key: &str,
    candidates: &[String],
    center: (f32, f32),
    logo_size: f32,
    color: Color,
    clip: Rect,
) -> bool {
    let scale = frame.scale().max(1.0);
    let px_size = (logo_size * scale).round().clamp(12.0, 64.0) as u32;
    let Some(pixels) = app
        .agent
        .model_logos
        .raster_for_query(query_key, candidates, px_size, color)
    else {
        return false;
    };
    let draw_w = pixels.width as f32 / scale;
    let draw_h = pixels.height as f32 / scale;
    let ox = (center.0 - draw_w / 2.0).round();
    let oy = (center.1 - draw_h / 2.0).round();
    frame.pixels((ox, oy), pixels.width, pixels.height, &pixels.rgba, clip);
    true
}
