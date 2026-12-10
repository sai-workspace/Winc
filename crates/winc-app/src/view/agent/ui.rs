//! 【Winc Agent】【共享视觉基元】提供参考 Synara 审美的桌面表面层级、居中阅读列、
//! Diff 行数统计与分支导引线绘制能力，适配 Winc 原生全部深浅色主题。
//!
//! 设计约束：
//! - 使用柔和色调层次与极细 1px 描边界定浮起容器（输入台、改动卡片、抽屉与浮窗）；
//! - 宽屏下时间线、抽屉与输入台统一对齐同一居中阅读列，保持克制留白；
//! - 严禁 Emoji 与左侧异色尖角描边。

use std::time::{SystemTime, UNIX_EPOCH};

use cpui_render::{Color, Font, Frame, Rect, Stroke};
use unicode_segmentation::UnicodeSegmentation;
use winc_agent::acp::ToolDiff;

use crate::app::App;
use crate::theme::{Palette, RADIUS_ROW};
use crate::view::workspace::panel::over;
use crate::view::{truncate_end, ui_text_small};

/// 宽屏工作区居中阅读列最大逻辑宽度（时间线、改动卡片、抽屉与悬浮输入台共享同一轴线）。
pub(super) const COLUMN_MAX_W: f32 = 740.0;
/// 悬浮输入台与用户气泡圆角半径（与 Winc 全局 `RADIUS_CARD = 12` 保持一致）。
pub(super) const RADIUS_COMPOSER: f32 = crate::theme::RADIUS_CARD;
/// 浮层、抽屉与补全卡片圆角半径（逻辑像素）。
pub(super) const RADIUS_PANEL: f32 = crate::theme::RADIUS_CARD;
/// 改动文件汇总卡与代码块卡片圆角半径（逻辑像素）。
pub(super) const RADIUS_SURFACE: f32 = crate::theme::RADIUS_CARD;

/// 计算主工作区中居中对齐的内容列水平范围 `(left_x, content_w)`。
///
/// 参数:
/// - `area`: 面板可用区域
/// - `min_pad`: 窄停靠模式下的最小左右留白
///
/// 返回:
/// - `(列左边界, 列宽)`
pub(super) fn column_span(area: Rect, min_pad: f32) -> (f32, f32) {
    let max_avail = (area.w - min_pad * 2.0).max(80.0);
    let col_w = max_avail.min(COLUMN_MAX_W);
    let left_x = (area.x + (area.w - col_w) / 2.0).round();
    (left_x, col_w)
}

/// 绘制 1px 极细描边圆角表面（先画外框再向内缩进 1 逻辑像素填底，边缘锐利不虚化）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `rect`: 目标矩形
/// - `radius`: 圆角半径
/// - `border`: 描边颜色
/// - `fill`: 填充颜色
/// - `clip`: 裁剪区域
pub(super) fn draw_bordered_card(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: f32,
    border: Color,
    fill: Color,
    clip: Rect,
) {
    if rect.w <= 2.0 || rect.h <= 2.0 {
        return;
    }
    frame.rect_clipped(rect, radius, border, clip);
    frame.rect_clipped(rect.inset(1.0, 1.0), (radius - 1.0).max(0.0), fill, clip);
}

/// 绘制带克制分散投影与 1px 细描边的浮起卡片（用于输入台、改动卡片、浮层与 Toast）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `rect`: 卡片外框
/// - `radius`: 圆角半径
/// - `border`: 描边颜色
/// - `fill`: 底色
/// - `shadow`: 投影基准色
/// - `clip`: 裁剪区域
pub(super) fn draw_elevated_card(
    frame: &mut Frame<'_>,
    rect: Rect,
    radius: f32,
    border: Color,
    fill: Color,
    shadow: Color,
    clip: Rect,
) {
    if rect.w <= 4.0 || rect.h <= 4.0 {
        return;
    }
    let covered = frame.covered(rect, radius);
    frame.within(clip, |frame| {
        frame.shadow(rect, radius, 12.0, 3.0, shadow, Some(covered));
    });
    draw_bordered_card(frame, rect, radius, border, fill, clip);
}

/// 【Winc Agent】【一体化输入台壳体】绘制与 Winc 卡片语言统一的单层圆角输入卡：
/// 1. 浅色采用极克制贴面微影（`blur=6, dy=1.5`），深色几乎无黑影，消除“漂浮灰晕”；
/// 2. 统一采用中性 1px 细描边 `hairline(p)`，聚焦时不额外绘制蓝色聚焦线框。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `rect`: 输入台单层卡片外框
/// - `p`: 当前主题调色板
/// - `clip`: 外部裁剪区域
pub(super) fn draw_composer_card(
    frame: &mut Frame<'_>,
    rect: Rect,
    p: &Palette,
    clip: Rect,
) {
    if rect.w <= 4.0 || rect.h <= 4.0 {
        return;
    }
    let radius = RADIUS_COMPOSER;
    let fill = composer_surface(p);
    let covered = frame.covered(rect, radius);
    let shadow_col = if p.dark {
        p.shadow.alpha(0.16)
    } else {
        p.shadow.alpha(0.30)
    };
    frame.within(clip, |frame| {
        frame.shadow(rect, radius, 6.0, 1.5, shadow_col, Some(covered));
    });
    draw_bordered_card(frame, rect, radius, hairline(p), fill, clip);
}

/// 在一体化输入卡内部顶部绘制无缝衔接顶角的环境上下文微区分区与 1px 底部分割线。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `card`: 输入台单层卡片外框
/// - `header_h`: 顶部环境分区高度
/// - `p`: 当前主题调色板
pub(super) fn draw_composer_header_surface(
    frame: &mut Frame<'_>,
    card: Rect,
    header_h: f32,
    p: &Palette,
) {
    let inner = card.inset(1.0, 1.0);
    if inner.w <= 2.0 || header_h <= 2.0 {
        return;
    }
    let strip_clip = Rect::new(inner.x, inner.y, inner.w, header_h.min(inner.h));
    let tint = if p.dark {
        over(composer_surface(p), p.frame_bg.alpha(0.36))
    } else {
        over(composer_surface(p), p.frame_bg.alpha(0.45))
    };
    frame.rect_clipped(inner, (RADIUS_COMPOSER - 1.0).max(0.0), tint, strip_clip);
    let sep_y = (inner.y + header_h - 1.0).round();
    frame.rect_clipped(
        Rect::new(inner.x, sep_y, inner.w, 1.0),
        0.0,
        soft_divider(p),
        inner,
    );
}

/// 生成左侧并行线程栏表面底色（浅色微冷灰、深色微沉炭灰，与主画布形成安静层次）。
///
/// 参数:
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 侧栏底色
pub(super) fn sidebar_surface(p: &Palette) -> Color {
    if p.dark {
        over(p.editor_bg, p.frame_bg.alpha(0.62))
    } else {
        over(p.editor_bg, p.frame_bg.alpha(0.55))
    }
}

/// 生成左侧栏及选择器内的克制中性选中态填充色（避免高饱和蓝块打破静谧感）。
///
/// 参数:
/// - `p`: 当前主题调色板
/// - `base`: 所在容器背景色
///
/// 返回:
/// - 柔和中性选中底色
pub(super) fn neutral_selected(p: &Palette, base: Color) -> Color {
    let alpha = if p.dark { 0.095 } else { 0.075 };
    over(base, p.text.alpha(alpha))
}

/// 生成悬浮输入台底色（浅色保持纯净亮白浮于画布之上，深色略高于主画布）。
///
/// 参数:
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 输入台底色
pub(super) fn composer_surface(p: &Palette) -> Color {
    if p.dark {
        over(p.editor_bg, p.popup_bg.alpha(0.84))
    } else {
        p.popup_bg
    }
}

/// 生成柔和浮起层底色（改动文件卡片、代码块、回到底部圆钮与抽屉共用）。
///
/// 参数:
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 浮起表面色
pub(super) fn elevated_surface(p: &Palette) -> Color {
    if p.dark {
        over(p.editor_bg, p.popup_bg.alpha(0.76))
    } else {
        p.popup_bg
    }
}

/// 生成次级柔色表面（轻灰芯片与辅助容器底色）。
///
/// 参数:
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 柔色填充色
pub(super) fn soft_surface(p: &Palette) -> Color {
    over(p.editor_bg, p.group_bg)
}

/// 生成右对齐用户消息气泡底色（浅色温润浅灰、深色微提亮炭灰）。
///
/// 参数:
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 用户气泡填充色
pub(super) fn user_bubble_surface(p: &Palette) -> Color {
    if p.dark {
        over(p.editor_bg, p.popup_bg.alpha(0.95))
    } else {
        over(p.editor_bg, p.frame_bg.alpha(0.62))
    }
}

/// 生成卡片外框细描边色（复用主题原校准 `separator`）。
///
/// 参数:
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 细描边颜色
pub(super) fn hairline(p: &Palette) -> Color {
    p.separator
}

/// 生成内部超淡分隔线色（用于顶栏底线、改动卡片内部行分隔，比卡片外框更轻盈）。
///
/// 参数:
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 柔化后的内部分隔线色
pub(super) fn soft_divider(p: &Palette) -> Color {
    let base = p.separator;
    base.alpha(base.a * 0.65)
}

/// 生成带微弱强调色或状态色染色的表面填充色。
///
/// 参数:
/// - `base`: 基准背景色
/// - `tint`: 染色目标色
/// - `strength`: 染色透明度权重
///
/// 返回:
/// - 混合后的表面色
pub(super) fn tinted_surface(base: Color, tint: Color, strength: f32) -> Color {
    over(base, tint.alpha(strength))
}

/// 将半透明悬停洗色 `p.hover` 叠加到不透明基色 `base` 上，防止传入 `draw_bordered_card` 时透出下层边框色。
///
/// 参数:
/// - `base`: 容器原本的不透明底色
/// - `p`: 当前主题调色板
///
/// 返回:
/// - 合成后的不透明悬停底色
pub(super) fn hover_over(base: Color, p: &Palette) -> Color {
    over(base, p.hover)
}

/// 按后端规范标识返回克制的微徽标底色与文字色（供侧栏与顶栏多内核标签共享）。
///
/// 参数:
/// - `p`: 当前主题调色板
/// - `surface`: 所在容器背景色
/// - `backend`: 规范后端标识（`builtin` / `agy` / `codex` / `claude` 等）
///
/// 返回:
/// - `(徽标填充底色, 徽标前景文字色)`
pub(super) fn backend_badge_colors(
    p: &Palette,
    surface: Color,
    backend: &str,
) -> (Color, Color) {
    match backend {
        "daemon" => (tinted_surface(surface, p.git_added, 0.14), p.git_added),
        "agy" => (tinted_surface(surface, p.accent, 0.12), p.accent),
        "codex" => (tinted_surface(surface, p.git_added, 0.13), p.git_added),
        "claude" => (tinted_surface(surface, p.warning, 0.14), p.warning),
        _ => (p.group_bg, p.text_dim),
    }
}

/// 绘制展开只读探索组中的树形主干与圆润横支连线（参考 Synara `.work-row-branches`）。
///
/// 参数:
/// - `frame`: 当前渲染帧
/// - `trunk_x`: 竖直主干横坐标
/// - `top_y`: 主干起点纵坐标
/// - `row_centers`: 每个子行的垂直中心纵坐标切片
/// - `branch_end_x`: 横向支线终点横坐标
/// - `color`: 连线颜色
/// - `clip`: 裁剪区域
pub(super) fn draw_work_branches(
    frame: &mut Frame<'_>,
    trunk_x: f32,
    top_y: f32,
    row_centers: &[f32],
    branch_end_x: f32,
    color: Color,
    clip: Rect,
) {
    let Some(&last_cy) = row_centers.last() else {
        return;
    };
    let curve_r = 4.0_f32.min((branch_end_x - trunk_x).max(0.0));
    let mut strokes = Vec::with_capacity(row_centers.len() * 2 + 1);
    // 1. 绘制从折叠标题下方延伸至最后一行拐点前的连续竖直主干
    let trunk_end = (last_cy - curve_r).max(top_y);
    strokes.push(Stroke::Line(trunk_x, top_y, trunk_x, trunk_end));
    // 2. 为每个子行绘制向右侧内容延伸的轻巧分支拐角线
    for &cy in row_centers {
        let elbow_y = (cy - curve_r).max(top_y);
        strokes.push(Stroke::Line(trunk_x, elbow_y, trunk_x + curve_r * 0.5, cy));
        strokes.push(Stroke::Line(trunk_x + curve_r * 0.5, cy, branch_end_x, cy));
    }
    frame.stroke(&strokes, 1.0, color, clip);
}

/// 统计单份 `ToolDiff` 的增删行数 `(added, removed)`（基于轻量行集合差值估算）。
///
/// 参数:
/// - `diff`: 文件前后文本差异结构
///
/// 返回:
/// - `(新增行数, 删除行数)`
pub(super) fn diff_line_stats(diff: &ToolDiff) -> (usize, usize) {
    let old_lines: Vec<&str> = diff.old_text.lines().collect();
    let new_lines: Vec<&str> = diff.new_text.lines().collect();
    // 1. 计算首尾公共前缀与后缀行数，聚焦中间变更区间
    let prefix = old_lines
        .iter()
        .zip(new_lines.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let old_rem = &old_lines[prefix..];
    let new_rem = &new_lines[prefix..];
    let suffix = old_rem
        .iter()
        .rev()
        .zip(new_rem.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let removed = old_rem.len().saturating_sub(suffix);
    let added = new_rem.len().saturating_sub(suffix);
    (added, removed)
}

/// 汇总多份 `ToolDiff` 的总增删行数 `(total_added, total_removed)`。
///
/// 参数:
/// - `diffs`: 差异切片
///
/// 返回:
/// - `(累计新增行数, 累计删除行数)`
pub(super) fn sum_diff_stats(diffs: &[ToolDiff]) -> (usize, usize) {
    diffs.iter().fold((0, 0), |(a, r), d| {
        let (da, dr) = diff_line_stats(d);
        (a + da, r + dr)
    })
}

/// 在指定位置绘制 `+N -M` 绿/红行差统计并返回左侧或右侧边界坐标。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `right_edge`: 右对齐基准横坐标
/// - `row`: 所在行矩形
/// - `added`: 新增行数
/// - `removed`: 删除行数
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 统计文本左边界横坐标（用于给左侧标题留白）
pub(super) fn draw_diff_counts_right(
    app: &App,
    frame: &mut Frame<'_>,
    right_edge: f32,
    row: Rect,
    added: usize,
    removed: usize,
    clip: Rect,
) -> f32 {
    let p = &*app.palette;
    let rem_str = format!("-{removed}");
    let add_str = format!("+{added}");
    let rem_w = frame.measure(Font::ui(app.fonts.ui_small), &rem_str);
    let add_w = frame.measure(Font::ui(app.fonts.ui_small), &add_str);
    let rem_x = right_edge - rem_w;
    let add_x = rem_x - 6.0 - add_w;
    let rem_col = if removed > 0 { p.error } else { p.text_dim };
    let add_col = if added > 0 { p.git_added } else { p.text_dim };
    ui_text_small(frame, app, add_x, row, &add_str, add_col, clip);
    ui_text_small(frame, app, rem_x, row, &rem_str, rem_col, clip);
    add_x
}

/// 【Winc Agent】【路径收敛】将绝对文件路径收敛为适合卡片阅读的简短相对显示路径（优先剥离工作区前缀，兼容跨平台分隔符与 Windows 前缀）。
///
/// 参数:
/// - `app`: 应用状态
/// - `raw`: 原始文件路径
///
/// 返回:
/// - 缩短后的路径字符串
pub(super) fn display_rel_path(app: &App, raw: &str) -> String {
    let Some(root) = app.editor.root() else {
        return raw.to_owned();
    };
    strip_workspace_prefix(&root.to_string_lossy(), raw).unwrap_or_else(|| raw.to_owned())
}

/// 尝试从目标路径中剥离工作区根目录前缀（容忍 `/` 与 `\` 混用、Windows `\\?\` 前缀及盘符大小写差异）。
///
/// 参数:
/// - `root`: 工作区根目录字符串
/// - `raw`: 原始文件路径
///
/// 返回:
/// - 剥离前缀后的非空相对路径；不匹配时返回 `None`
fn strip_workspace_prefix(root: &str, raw: &str) -> Option<String> {
    let clean_root = root
        .strip_prefix(r"\\?\")
        .unwrap_or(root)
        .trim_end_matches(['/', '\\']);
    if clean_root.is_empty() {
        return None;
    }
    let clean_raw = raw.strip_prefix(r"\\?\").unwrap_or(raw);

    // 1. 快速路径：原始前缀直接匹配
    if let Some(rest) = clean_raw.strip_prefix(clean_root)
        && let Some(rel) = rest.strip_prefix(['/', '\\'])
        && !rel.is_empty()
    {
        return Some(rel.to_owned());
    }

    // 2. 跨平台兜底：统一分隔符并在 Windows 盘符路径下忽略大小写
    let norm_root = clean_root.replace('\\', "/");
    let norm_raw = clean_raw.replace('\\', "/");
    let is_windows_drive = norm_root.as_bytes().get(1) == Some(&b':')
        && norm_raw.as_bytes().get(1) == Some(&b':');
    if (cfg!(windows) || is_windows_drive)
        && norm_root.len() < norm_raw.len()
        && norm_raw.is_char_boundary(norm_root.len())
        && norm_raw[..norm_root.len()].eq_ignore_ascii_case(&norm_root)
        && norm_raw.as_bytes().get(norm_root.len()) == Some(&b'/')
    {
        let rel = &norm_raw[norm_root.len() + 1..];
        if !rel.is_empty() {
            return Some(rel.to_owned());
        }
    }
    if let Some(rest) = norm_raw.strip_prefix(&norm_root)
        && let Some(rel) = rest.strip_prefix('/')
        && !rel.is_empty()
    {
        return Some(rel.to_owned());
    }
    None
}

/// 绘制紧凑圆角微胶囊（返回右边缘横坐标），默认无边框，仅在显式传入时绘制细边。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pill_badge(
    app: &App,
    frame: &mut Frame<'_>,
    x: f32,
    cy: f32,
    text: &str,
    bg: Color,
    border: Option<Color>,
    ink: Color,
    clip: Rect,
) -> f32 {
    let w = (frame.measure(Font::ui(app.fonts.ui_small), text) + 12.0).max(20.0);
    let h = 18.0;
    let r = Rect::new(x, (cy - h / 2.0).round(), w, h);
    if let Some(edge) = border {
        draw_bordered_card(frame, r, h / 2.0, edge, bg, clip);
    } else {
        frame.rect_clipped(r, h / 2.0, bg, clip);
    }
    ui_text_small(frame, app, r.x + 6.0, r, text, ink, clip);
    r.right()
}

/// 按 `draw_action_button` 实际字号与左右留白计算紧凑自适应按钮宽度，防止大字号或长中文文案被硬裁切。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `label`: 按钮文案
/// - `min_w`: 最小保底宽度（逻辑像素）
///
/// 返回:
/// - 向上取整后的目标按钮宽度（逻辑像素）
pub(in crate::view) fn action_button_w(
    app: &App,
    frame: &mut Frame<'_>,
    label: &str,
    min_w: f32,
) -> f32 {
    (frame.measure(Font::ui(app.fonts.ui), label) + 22.0)
        .ceil()
        .max(min_w)
}

/// 按各按钮自然宽度分配单行内联按钮组宽度，避免窄栏下越界重叠或丢失尾部按钮。
///
/// 参数:
/// - `natural`: 各按钮按实际文案测得的自然宽度列表
/// - `avail_w`: 当前行可用总宽度（逻辑像素）
/// - `gap`: 相邻按钮间距（逻辑像素）
/// - `stretch`: 总宽未超限时是否将剩余空间均摊填满 `avail_w`
///
/// 返回:
/// - 与 `natural` 等长的最终按钮宽度列表
pub(super) fn fit_inline_button_widths(
    natural: &[f32],
    avail_w: f32,
    gap: f32,
    stretch: bool,
) -> Vec<f32> {
    if natural.is_empty() {
        return Vec::new();
    }
    let total_gap = gap * (natural.len().saturating_sub(1) as f32);
    let usable = (avail_w - total_gap).max(natural.len() as f32 * 28.0);
    let sum: f32 = natural.iter().sum();

    if sum <= usable {
        if !stretch {
            return natural.to_vec();
        }
        // 将剩余宽度均摊给每个按钮，末项吸收取整余量以右端齐平
        let extra = (usable - sum) / natural.len() as f32;
        let mut out: Vec<f32> = natural.iter().map(|&w| (w + extra).floor()).collect();
        let used: f32 = out.iter().sum();
        if let Some(last) = out.last_mut() {
            *last = (*last + (usable - used)).max(28.0);
        }
        return out;
    }

    // 超出可用总宽时按自然宽度等比例压缩，确保每个按钮都不被静默丢弃
    let ratio = (usable / sum.max(1.0)).clamp(0.25, 1.0);
    natural
        .iter()
        .map(|&w| (w * ratio).floor().max(28.0))
        .collect()
}

/// 测量微胶囊宽度（逻辑像素）。
pub(super) fn measure_pill_w(app: &App, frame: &mut Frame<'_>, text: &str) -> f32 {
    (frame.measure(Font::ui(app.fonts.ui_small), text) + 12.0).max(20.0)
}

/// 绘制极细圆角进度条（用于 Goal 预算消耗等辅助场景）。
pub(super) fn draw_progress_bar(
    frame: &mut Frame<'_>,
    rect: Rect,
    fraction: f32,
    track: Color,
    fill: Color,
    clip: Rect,
) {
    let radius = rect.h / 2.0;
    frame.rect_clipped(rect, radius, track, clip);
    let f = fraction.clamp(0.0, 1.0);
    if f > 0.0 {
        let fw = (rect.w * f).max(rect.h.min(rect.w));
        let bar = Rect::new(rect.x, rect.y, fw, rect.h);
        frame.rect_clipped(bar, radius, fill, clip);
    }
}

/// 绘制柔和节段小标题（用于线程列表分组与弹窗表单分组）。
pub(super) fn draw_section_label(
    app: &App,
    frame: &mut Frame<'_>,
    rect: Rect,
    title: &str,
    clip: Rect,
) {
    let p = &*app.palette;
    let label = truncate_end(frame, title, app.fonts.ui_small, rect.w);
    ui_text_small(frame, app, rect.x, rect, &label, p.text_dim, clip);
}

/// 绘制迷你快捷键键帽提示（右对齐于 `right_edge`，采用无重描边柔色底）。
pub(super) fn draw_keycap_pill(
    app: &App,
    frame: &mut Frame<'_>,
    right_edge: f32,
    cy: f32,
    key_text: &str,
    clip: Rect,
) -> f32 {
    let p = &*app.palette;
    let w = frame.measure(Font::ui(app.fonts.ui_small), key_text) + 10.0;
    let h = 17.0;
    let r = Rect::new(right_edge - w, (cy - h / 2.0).round(), w, h);
    frame.rect_clipped(r, RADIUS_ROW - 2.0, p.group_bg, clip);
    ui_text_small(frame, app, r.x + 5.0, r, key_text, p.text_dim, clip);
    r.x
}

/// 返回流光扫光周期相位 `0.0..1.0`（2.0 秒周期，与 TUI 余弦扫光节拍一致）。
pub(super) fn shimmer_phase() -> f32 {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() % 2000);
    ms as f32 / 2000.0
}

/// 按比例 `t` 在两个颜色间线性混合（含 Alpha 通道）。
pub(super) fn blend_color(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a + (b.a - a.a) * k,
    }
}

/// 绘制逐字素扫光流光文字（推理中 / 思考中 / 运行中子代理标题专用，零阴影模糊开销）。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `x`: 起始横坐标
/// - `row`: 文本行矩形
/// - `text`: 绘制文本
/// - `base`: 常态低饱和文字色
/// - `glow`: 流光峰值高亮色
/// - `clip`: 裁剪区域
///
/// 返回:
/// - 末尾横坐标
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_shimmer_text(
    app: &App,
    frame: &mut Frame<'_>,
    x: f32,
    row: Rect,
    text: &str,
    base: Color,
    glow: Color,
    clip: Rect,
) -> f32 {
    if text.is_empty() {
        return x;
    }
    let font = Font::ui(app.fonts.ui_small);
    let baseline = row.y + (row.h + app.fonts.ui_small * 0.72) / 2.0;
    // 1. 单次批量 `frame.advances` 计算全部字符步进，避免逐字素重复整形测量
    let chars: Vec<char> = text.chars().collect();
    let advances = frame.advances(font, &chars);
    let total_w: f32 = advances.iter().copied().sum::<f32>().max(1.0);
    // 2. 相位映射至 -0.35..1.35，使光带从左侧自然滑入并自右侧柔和淡出
    let wave = shimmer_phase() * 1.70 - 0.35;
    let band = 0.34_f32;
    let mut cx = x;
    let mut char_idx = 0usize;
    for g in text.graphemes(true) {
        let n = g.chars().count();
        let gw: f32 = advances
            .get(char_idx..char_idx + n)
            .map_or(0.0, |s| s.iter().copied().sum());
        char_idx += n;
        let frac = ((cx - x) + gw * 0.5) / total_w;
        let dist = ((frac - wave).abs() / band).min(1.0);
        let intensity = 0.5 * (1.0 + (std::f32::consts::PI * dist).cos());
        let col = blend_color(base, glow, intensity);
        frame.text(font, (cx, baseline), g, col, clip);
        cx += gw;
    }
    cx
}

#[cfg(test)]
mod tests {
    use super::strip_workspace_prefix;

    #[test]
    fn strip_workspace_prefix_handles_posix_and_windows_variants() {
        assert_eq!(
            strip_workspace_prefix("/private/var/folders/ab/T/ws", "/private/var/folders/ab/T/ws/src/rows.rs").as_deref(),
            Some("src/rows.rs")
        );
        assert_eq!(
            strip_workspace_prefix(r"C:\Users\runner\Temp\ws", r"C:\Users\runner\Temp\ws\src/rows.rs").as_deref(),
            Some("src/rows.rs")
        );
        assert_eq!(
            strip_workspace_prefix(r"C:\Users\runner\Temp\ws", "c:/Users/runner/Temp/ws/src/rows.rs").as_deref(),
            Some("src/rows.rs")
        );
        assert_eq!(
            strip_workspace_prefix(r"\\?\C:\Users\runner\Temp\ws", r"C:\Users\runner\Temp\ws\src\rows.rs").as_deref(),
            Some(r"src\rows.rs")
        );
        assert_eq!(
            strip_workspace_prefix("/tmp/ws-a", "/tmp/ws-b/src/rows.rs"),
            None
        );
    }
}
