//! 【Winc Agent】【探索卡片渐进折叠操作条】承接 `explore` 展开态底部的 TUI 风格多按钮操作条：
//! 支持「展开 +40 行」「全部展开」「少量展开（前 16 行）」「查看完整文件」与「收起」，
//! 与源码预览主体拆分保持单文件职责清晰。

use cpui_render::{Font, Frame, Rect};
use winc_agent::transcript::ToolLabelStyle;

use crate::app::agent::AgentHit;
use crate::app::agent::fold_state::{INITIAL_READ_PREVIEW_LINES, READ_REVEAL_STEP};
use crate::app::App;
use crate::theme::Palette;
use crate::view::ui_text_small;

/// 绘制借鉴 `agy-tui/src/ui/rows/fold.rs` 的多按钮行内操作条：
/// 支持「展开 +40 行」「全部展开」「少量展开（前 16 行）」「查看完整文件」与「收起」。
///
/// 参数:
/// - `app`: 应用状态
/// - `frame`: 当前渲染帧
/// - `p`: 当前主题调色板
/// - `entry_id`: 所属工具条目 ID
/// - `shown`: 当前已展示行数
/// - `total`: 总行数
/// - `can_view_full`: 局部读取时是否允许切换为查看本地完整文件
/// - `is_full_file`: 当前是否已处于完整文件模式
/// - `well`: 预览井外框矩形
/// - `cy`: 操作条顶边纵坐标
/// - `hover`: 当前鼠标悬停控件
/// - `clip`: 裁剪区域
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tui_fold_bar(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    entry_id: u64,
    shown: usize,
    total: usize,
    can_view_full: bool,
    is_full_file: bool,
    well: Rect,
    cy: f32,
    hover: Option<AgentHit>,
    clip: Rect,
) {
    let bar = Rect::new(well.x + 6.0, cy + 2.0, (well.w - 12.0).max(24.0), 20.0);
    if bar.bottom() < clip.y || bar.y > clip.bottom() {
        return;
    }
    let style = app.agent.prefs.tool_labels;
    let is_en = style == ToolLabelStyle::Semantic;
    let font = Font::ui(app.fonts.ui_small);
    let mut cx = bar.x + 2.0;
    let mut has_prev = false;

    // 1. 若仍有省略行：先展示静谧省略计数 + 「展开 +40 行」与「全部展开」
    let omitted = total.saturating_sub(shown);
    if omitted > 0 {
        let prefix = if is_en {
            format!("{omitted} more lines")
        } else {
            format!("已省略 {omitted} 行")
        };
        let pw = frame.measure(font, &prefix);
        if cx + pw <= bar.right() {
            ui_text_small(frame, app, cx, bar, &prefix, p.text_dim, clip);
            cx += pw;
            has_prev = true;
        }
        if omitted > READ_REVEAL_STEP {
            let step_lbl = if is_en {
                format!("Show +{READ_REVEAL_STEP}")
            } else {
                format!("展开 +{READ_REVEAL_STEP} 行")
            };
            cx = draw_fold_action_link(
                app,
                frame,
                p,
                bar,
                cx,
                has_prev,
                &step_lbl,
                AgentHit::ToolOutputStep(entry_id),
                hover,
                clip,
            );
            has_prev = true;
        }
        let all_lbl = if is_en {
            format!("Show all ({total})")
        } else {
            format!("全部展开（共 {total} 行）")
        };
        cx = draw_fold_action_link(
            app,
            frame,
            p,
            bar,
            cx,
            has_prev,
            &all_lbl,
            AgentHit::ToolOutputExpand(entry_id),
            hover,
            clip,
        );
        has_prev = true;
    } else if total > INITIAL_READ_PREVIEW_LINES || is_full_file {
        // 2. 已展开较多或全文时，提供一键退回「少量展开（前 16 行）」
        let compact_lbl = if is_en {
            format!("Compact ({INITIAL_READ_PREVIEW_LINES} lines)")
        } else {
            format!("少量展开（前 {INITIAL_READ_PREVIEW_LINES} 行）")
        };
        cx = draw_fold_action_link(
            app,
            frame,
            p,
            bar,
            cx,
            has_prev,
            &compact_lbl,
            AgentHit::ToolOutputPreview(entry_id),
            hover,
            clip,
        );
        has_prev = true;
    }

    // 3. 局部读取且本地完整文件存在更多行时，提供「查看完整文件」
    if can_view_full {
        let full_lbl = if is_en { "Full file" } else { "查看完整文件" };
        cx = draw_fold_action_link(
            app,
            frame,
            p,
            bar,
            cx,
            has_prev,
            full_lbl,
            AgentHit::ToolReadFullFile(entry_id),
            hover,
            clip,
        );
        has_prev = true;
    }

    // 4. 末尾固定提供「收起」按钮
    let collapse_lbl = if is_en { "Collapse" } else { "收起" };
    let _ = draw_fold_action_link(
        app,
        frame,
        p,
        bar,
        cx,
        has_prev,
        collapse_lbl,
        AgentHit::ToolCollapse(entry_id),
        hover,
        clip,
    );
}

/// 在操作条内绘制单个可点击行内文字按钮及前导 ` · ` 分隔符，返回新的右边界横坐标。
#[allow(clippy::too_many_arguments)]
fn draw_fold_action_link(
    app: &mut App,
    frame: &mut Frame<'_>,
    p: &Palette,
    bar: Rect,
    mut cx: f32,
    leading_sep: bool,
    label: &str,
    hit: AgentHit,
    hover: Option<AgentHit>,
    clip: Rect,
) -> f32 {
    let font = Font::ui(app.fonts.ui_small);
    let sep = if leading_sep { " · " } else { "" };
    let sep_w = if leading_sep {
        frame.measure(font, sep)
    } else {
        0.0
    };
    let lw = frame.measure(font, label);
    if cx + sep_w + lw > bar.right() + 2.0 {
        return cx;
    }
    if leading_sep {
        ui_text_small(frame, app, cx, bar, sep, p.text_dim.alpha(0.65), clip);
        cx += sep_w;
    }
    let btn_r = Rect::new(cx - 2.0, bar.y, lw + 4.0, bar.h);
    let hovered = hover == Some(hit);
    if hovered {
        frame.rect_clipped(btn_r, 4.0, p.hover, clip);
    }
    let ink = if hovered { p.accent } else { p.text_muted };
    ui_text_small(frame, app, cx, bar, label, ink, clip);
    app.hits.agent.push(btn_r.intersect(clip), hit);
    cx + lw
}
