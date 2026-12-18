//! 【Winc Agent】【输入台内联高亮与附加上下文胶囊渲染】
//! 专职负责主输入台与历史消息编辑框的 `@file` / `#skill` / `[图片 #N]` 内联语义高亮，
//! 以及输入台上方带文件/诊断图标的手动附加上下文胶囊条。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use cpui_render::{Color, Font, Frame, Rect};
use winc_preview::image::Pixels;

use super::ui;
use super::user_rich::skill_tint_color;
use super::user_rich_parse::{
    compact_file_display_name, find_composer_highlight_spans, split_path_and_line_range,
};
use crate::app::agent::AgentHit;
use crate::app::agent::composer_atoms::ComposerAtomKind;
use crate::app::agent::ide_bridge::AttachedContextKind;
use crate::app::{App, Hover};
use crate::icons;
use crate::theme::Palette;
use crate::view::{FieldHighlight, draw_file_icon, truncate_end, ui_text_small};

/// 为主对话输入框或历史消息编辑框构建 `@file`、`#skill`、`[图片 #N]` 与 `[已粘贴 #N · M行]` 的内联高亮列表。
///
/// 参数:
/// - `p`: 当前主题调色板
/// - `surface`: 输入框背景色
/// - `text`: 输入框正文
/// - `image_labels`: 当前附加图片占位标签列表
/// - `pasted_labels`: 当前大段粘贴折叠占位标签列表
/// - `committed_tokens`: 已提交的原子令牌列表
///
/// 返回:
/// - 供 [`crate::view::draw_area_field_highlighted`] 使用的高亮切片
pub(super) fn build_composer_field_highlights(
    p: &Palette,
    surface: Color,
    text: &str,
    image_labels: &[String],
    pasted_labels: &[String],
    committed_tokens: &[String],
) -> Vec<FieldHighlight> {
    let spans = find_composer_highlight_spans(text, image_labels, pasted_labels, committed_tokens);
    let skill_col = skill_tint_color(p);
    spans
        .into_iter()
        .map(|sp| match sp.kind {
            ComposerAtomKind::File => FieldHighlight {
                start: sp.start,
                end: sp.end,
                bg: ui::tinted_surface(surface, p.accent, if p.dark { 0.18 } else { 0.10 }),
                border: Some(ui::tinted_surface(
                    surface,
                    p.accent,
                    if p.dark { 0.34 } else { 0.24 },
                )),
                fg: p.accent,
            },
            ComposerAtomKind::Skill => FieldHighlight {
                start: sp.start,
                end: sp.end,
                bg: ui::tinted_surface(surface, skill_col, if p.dark { 0.20 } else { 0.11 }),
                border: Some(ui::tinted_surface(
                    surface,
                    skill_col,
                    if p.dark { 0.38 } else { 0.26 },
                )),
                fg: skill_col,
            },
            ComposerAtomKind::Image => FieldHighlight {
                start: sp.start,
                end: sp.end,
                bg: ui::soft_surface(p),
                border: Some(ui::hairline(p)),
                fg: p.text_muted,
            },
            ComposerAtomKind::PastedText => FieldHighlight {
                start: sp.start,
                end: sp.end,
                bg: ui::tinted_surface(surface, p.warning, if p.dark { 0.16 } else { 0.10 }),
                border: Some(ui::tinted_surface(
                    surface,
                    p.warning,
                    if p.dark { 0.32 } else { 0.24 },
                )),
                fg: p.warning,
            },
        })
        .collect()
}

/// 在输入台卡片上方绘制当前焦点文件胶囊与手动附加的文件、选区与诊断上下文胶囊条。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 输入台内卡片矩形
/// - `outer_clip`: 外部裁剪矩形
/// - `y`: 胶囊条起点纵坐标
///
/// 返回:
/// - 胶囊条绘制后的下一行纵坐标
pub(super) fn draw_attached_context_chips(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    outer_clip: Rect,
    y: f32,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let surface = ui::composer_surface(p);
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let font = Font::ui(app.fonts.ui_small);
    let mut cx = card.x + 12.0;

    // 1. 当前焦点编辑器文件自动附带胶囊（点击切换是否随消息自动附带）
    if app.agent.child_view.is_none()
        && let Some((badge, diag_count)) = app.active_editor_context_badge()
    {
        let avail = card.right() - cx - 12.0;
        if avail >= 64.0 {
            let on = app.agent.auto_attach_active;
            let hov = hover == Some(AgentHit::ComposerToggleAutoAttach);
            let (clean_path, _, line_suffix) = split_path_and_line_range(&badge);
            let icon_name = if clean_path.is_empty() {
                badge.split(':').next().unwrap_or(&badge)
            } else {
                &clean_path
            };
            let base_name = compact_file_display_name(icon_name);
            let diag_suffix = (diag_count > 0).then(|| format!(" · {diag_count}"));
            let line_w = line_suffix.as_deref().map_or(0.0, |s| frame.measure(font, s));
            let diag_w = diag_suffix.as_deref().map_or(0.0, |s| frame.measure(font, s));
            let lbl = truncate_end(
                frame,
                &base_name,
                app.fonts.ui_small,
                (avail - 44.0 - line_w - diag_w).clamp(18.0, 168.0),
            );
            let w = (24.0 + frame.measure(font, &lbl) + line_w + diag_w + 20.0).min(avail);
            let cr = Rect::new(cx, y, w, 22.0);
            let tint = if diag_count > 0 { p.warning } else { p.accent };
            let (bg, bd) = if on {
                let bg = ui::tinted_surface(
                    surface,
                    tint,
                    if hov {
                        if p.dark { 0.22 } else { 0.14 }
                    } else if p.dark {
                        0.14
                    } else {
                        0.08
                    },
                );
                let bd = if hov {
                    tint
                } else {
                    ui::tinted_surface(surface, tint, if p.dark { 0.34 } else { 0.24 })
                };
                (bg, bd)
            } else {
                let bg = if hov { p.hover } else { ui::soft_surface(p) };
                let bd = if hov { p.text_dim } else { ui::hairline(p) };
                (bg, bd)
            };
            ui::draw_bordered_card(frame, cr, 6.0, bd, bg, card);

            let cy = cr.y + cr.h / 2.0;
            let tx = draw_file_icon(frame, p, (cr.x + 6.0, cy), icon_name, card) + 4.0;
            let text_ink = if hov || on {
                p.text
            } else if diag_count > 0 {
                p.warning
            } else {
                p.text_dim
            };
            let mut next_x = ui_text_small(frame, app, tx, cr, &lbl, text_ink, card);
            if let Some(suf) = line_suffix.as_deref() {
                let suf_ink = if on { p.accent } else { p.text_dim };
                next_x = ui_text_small(frame, app, next_x, cr, suf, suf_ink, card);
            }
            if let Some(diag) = diag_suffix.as_deref() {
                ui_text_small(frame, app, next_x, cr, diag, p.warning, card);
            }
            icons::checkbox(
                frame,
                (cr.right() - 10.0, cy),
                on.then_some(true),
                p.accent_fill,
                p.text_dim.alpha(0.58),
                p.text_on_accent,
                card,
            );
            app.hits.agent.push(cr.intersect(outer_clip), AgentHit::ComposerToggleAutoAttach);
            cx = cr.right() + 6.0;
        }
    }

    for (idx, ctx) in app.agent.attached_contexts.iter().enumerate() {
        let avail = card.right() - cx - 12.0;
        if avail < 58.0 {
            break;
        }
        let hit = AgentHit::ComposerRemoveContext(idx);
        let hov = hover == Some(hit);
        let is_diag = ctx.kind == AttachedContextKind::Diagnostics;
        let (clean_path, _, line_suffix) = if is_diag {
            (String::new(), None, None)
        } else {
            split_path_and_line_range(&ctx.label)
        };
        let shown_base = if is_diag {
            ctx.label.clone()
        } else {
            compact_file_display_name(&clean_path)
        };
        let suf_w = line_suffix.as_deref().map_or(0.0, |s| frame.measure(font, s));
        let lbl = truncate_end(
            frame,
            &shown_base,
            app.fonts.ui_small,
            (avail - 40.0 - suf_w).clamp(18.0, 148.0),
        );
        let w = (24.0 + frame.measure(font, &lbl) + suf_w + 18.0).min(avail);
        let cr = Rect::new(cx, y, w, 22.0);
        let tint = if is_diag { p.warning } else { p.accent };
        let bg = ui::tinted_surface(
            surface,
            tint,
            if hov {
                if p.dark { 0.22 } else { 0.14 }
            } else if p.dark {
                0.14
            } else {
                0.08
            },
        );
        let bd = if hov {
            tint
        } else {
            ui::tinted_surface(surface, tint, if p.dark { 0.34 } else { 0.24 })
        };
        ui::draw_bordered_card(frame, cr, 6.0, bd, bg, card);

        let cy = cr.y + cr.h / 2.0;
        let tx = if is_diag {
            icons::warning(frame, (cr.x + 11.0, cy), p.warning, card);
            cr.x + 20.0
        } else {
            draw_file_icon(frame, p, (cr.x + 6.0, cy), &clean_path, card) + 4.0
        };
        let after = ui_text_small(
            frame,
            app,
            tx,
            cr,
            &lbl,
            if is_diag { p.warning } else { p.text },
            card,
        );
        if let Some(suf) = line_suffix.as_deref() {
            ui_text_small(frame, app, after, cr, suf, p.accent, card);
        }
        icons::close(
            frame,
            (cr.right() - 9.5, cy),
            5.2,
            if hov { p.text } else { p.text_dim },
            card,
        );
        app.hits.agent.push(cr.intersect(outer_clip), hit);
        cx = cr.right() + 6.0;
    }
    y + 27.0
}

/// 在输入台卡片上方绘制大段粘贴折叠胶囊条（点击胶囊主体还原为可编辑正文，点击右侧 `×` 连同占位移除）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `card`: 输入台内卡片矩形
/// - `outer_clip`: 外部裁剪矩形
/// - `y`: 胶囊条起点纵坐标
///
/// 返回:
/// - 胶囊条绘制后的下一行纵坐标
pub(super) fn draw_pasted_block_chips(
    app: &mut App,
    frame: &mut Frame<'_>,
    card: Rect,
    outer_clip: Rect,
    y: f32,
) -> f32 {
    let palette = std::sync::Arc::clone(&app.palette);
    let p = &*palette;
    let surface = ui::composer_surface(p);
    let hover = match app.pointer.hover {
        Hover::Agent(h) => Some(h),
        _ => None,
    };
    let font = Font::ui(app.fonts.ui_small);
    let mut cx = card.x + 12.0;

    for (idx, blk) in app.agent.pasted_blocks.iter().enumerate() {
        let avail = card.right() - cx - 12.0;
        if avail < 64.0 {
            break;
        }
        let expand_hit = AgentHit::ComposerExpandPaste(idx);
        let remove_hit = AgentHit::ComposerRemovePaste(idx);
        let expand_hov = hover == Some(expand_hit);
        let remove_hov = hover == Some(remove_hit);
        let raw_lbl = format!("已粘贴 #{} · {}行", blk.seq, blk.line_count);
        let lbl = truncate_end(frame, &raw_lbl, app.fonts.ui_small, (avail - 32.0).max(20.0));
        let w = (10.0 + frame.measure(font, &lbl) + 22.0).min(avail);
        let cr = Rect::new(cx, y, w, 22.0);
        let tint = p.warning;
        let bg = ui::tinted_surface(
            surface,
            tint,
            if expand_hov || remove_hov {
                if p.dark { 0.22 } else { 0.14 }
            } else if p.dark {
                0.14
            } else {
                0.08
            },
        );
        let bd = if expand_hov || remove_hov {
            tint
        } else {
            ui::tinted_surface(surface, tint, if p.dark { 0.34 } else { 0.24 })
        };
        ui::draw_bordered_card(frame, cr, 6.0, bd, bg, card);

        let cy = cr.y + cr.h / 2.0;
        ui_text_small(
            frame,
            app,
            cr.x + 8.0,
            cr,
            &lbl,
            if expand_hov { p.text } else { p.warning },
            card,
        );
        let close_r = Rect::new(cr.right() - 19.0, cr.y, 19.0, cr.h);
        icons::close(
            frame,
            (cr.right() - 9.5, cy),
            5.0,
            if remove_hov { p.text } else { p.text_dim },
            card,
        );
        let body_r = Rect::new(cr.x, cr.y, (cr.w - 19.0).max(12.0), cr.h);
        app.hits.agent.push(body_r.intersect(outer_clip), expand_hit);
        app.hits.agent.push(close_r.intersect(outer_clip), remove_hit);
        cx = cr.right() + 6.0;
    }
    y + 27.0
}

/// 粘贴图片缩略图缩放缓存最大槽位数（按最近使用序号真 LRU 淘汰）。
const MAX_SCALED_THUMB_CACHE: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct ScaledThumbKey {
    src_w: u32,
    src_h: u32,
    src_len: usize,
    sample_hash: u64,
    dst_w: u32,
    dst_h: u32,
}

struct ScaledThumbEntry {
    last_used: u64,
    pixels: Arc<Pixels>,
}

#[derive(Default)]
struct ScaledThumbCache {
    tick: u64,
    entries: HashMap<ScaledThumbKey, ScaledThumbEntry>,
}

thread_local! {
    static SCALED_THUMB_CACHE: RefCell<ScaledThumbCache> =
        RefCell::new(ScaledThumbCache::default());
}

/// 对 RGBA 像素缓冲执行 O(1) 有界采样哈希（首/中/尾各最多 256 字节）。
fn hash_pixels_sample(rgba: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (rgba.len() as u64);
    let mix = |h: &mut u64, slice: &[u8]| {
        for &b in slice {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    if rgba.len() <= 768 {
        mix(&mut h, rgba);
    } else {
        let mid = (rgba.len() / 2).saturating_sub(128);
        mix(&mut h, &rgba[..256]);
        mix(&mut h, &rgba[mid..mid + 256]);
        mix(&mut h, &rgba[rgba.len() - 256..]);
    }
    h
}

/// 【Winc Agent】【输入台缩略图缓存】缓存双线性缩放后的输入台图片缩略图，消除每帧 CPU 重采样与 RGBA 拷贝。
///
/// 参数:
/// - `px`: 原始图片像素缓冲
/// - `tw`: 目标物理宽度
/// - `th`: 目标物理高度
///
/// 返回:
/// - 共享所有权的缩放后 `Arc<Pixels>`
pub(super) fn cached_scaled_thumb(px: &Pixels, tw: u32, th: u32) -> Arc<Pixels> {
    let key = ScaledThumbKey {
        src_w: px.width,
        src_h: px.height,
        src_len: px.rgba.len(),
        sample_hash: hash_pixels_sample(&px.rgba),
        dst_w: tw,
        dst_h: th,
    };

    // 1. 优先命中线程局部真 LRU 缓存
    let hit = SCALED_THUMB_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if let Some(entry) = store.entries.get_mut(&key) {
            entry.last_used = now;
            return Some(Arc::clone(&entry.pixels));
        }
        None
    });
    if let Some(cached) = hit {
        return cached;
    }

    // 2. 未命中时执行一次双线性缩放并写入有界 LRU 缓存
    let scaled = Arc::new(px.bilinear_region((tw, th), [0, 0, tw, th]));
    SCALED_THUMB_CACHE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.tick = store.tick.wrapping_add(1);
        let now = store.tick;
        if store.entries.len() >= MAX_SCALED_THUMB_CACHE
            && let Some(evict) = store
                .entries
                .iter()
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| *k)
        {
            store.entries.remove(&evict);
        }
        store.entries.insert(
            key,
            ScaledThumbEntry {
                last_used: now,
                pixels: Arc::clone(&scaled),
            },
        );
    });
    scaled
}
