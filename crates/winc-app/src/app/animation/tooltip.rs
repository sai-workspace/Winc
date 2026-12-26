//! 【窗口】【悬停提示】管理延迟显示和淡出动画。

use super::*;

/// 悬停提示相对它对着的范围放在哪里。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TipPlace {
    /// 按钮下方居中（下方放不下时在上方）。
    Below,
    /// 按钮左侧、与按钮同高：概览标尺紧靠窗口右边缘。
    Beside,
    /// 列表的一行：文字从鼠标的横坐标开始，放在这一行下方（放不下时在上方）。
    Pointer,
}

/// 悬停提示第一行文字之前的图标及其颜色。
pub(crate) type TipIcon = (
    crate::app::plugins::sidebar_pages::PageTabSymbol,
    cpui_render::Color,
);

/// 画出的提示：对着的范围、文字、位置和图标。
pub(crate) type DrawnTip = (Rect, String, TipPlace, Option<TipIcon>);

/// 工具栏按钮悬停提示的计时状态。
#[derive(Default)]
pub struct Tooltip {
    /// 鼠标开始悬停在工具栏按钮上的时刻；悬停足够久后才显示提示。
    pub(crate) since: Option<Instant>,
    /// 提示是否已绘制出来；已绘制时无需再为提示唤醒事件循环。
    pub(crate) shown: bool,
    /// 开始悬停时鼠标的横坐标：对着列表一行的提示从这里开始（见 [`TipPlace::Pointer`]）。
    pub(crate) pointer_x: f32,
    /// 最近一次画出的提示：对着的范围、文字、位置（见 `view::draw_tip`）和图标。
    pub(crate) last: std::cell::RefCell<Option<DrawnTip>>,
    /// 鼠标离开后正在淡出的提示、淡出的时钟和提示的图标。
    pub(crate) leaving: Option<(Rect, String, TipPlace, Clock, Option<TipIcon>)>,
    /// 输入后暂停诊断提示，直到鼠标再次移动。
    pub(in crate::app) lsp_dismissed: bool,
    /// 行尾追溯刚进入或刚被关闭时的鼠标位置：过滤点击/切行后的微小抖动，位移达阈值才开始计时。
    pub(in crate::app) blame_anchor: Option<(f32, f32)>,
}

/// 悬停提示淡入、淡出的时长，取 [`DETAILS_FADE`]：只为缓和出现和消失，比卡片的动画短。
pub(crate) const TOOLTIP_FADE: Duration = DETAILS_FADE;

impl App {
    /// 行尾 Git Blame 悬浮卡片的显示延迟（毫秒，默认 900 ms，可在配置中调整）。
    pub(crate) fn inline_blame_hover_delay(&self) -> Duration {
        Duration::from_millis(
            self.config
                .git_inline_blame_hover_delay
                .unwrap_or(winc_config::Config::GIT_INLINE_BLAME_HOVER_DELAY),
        )
    }

    /// 当前悬停目标对应的提示延迟：行尾 Git Blame 卡片使用 [`Self::inline_blame_hover_delay`]，
    /// 普通提示用 [`TOOLTIP_DELAY`]。
    pub(crate) fn tooltip_delay(&self) -> Duration {
        if matches!(self.pointer.hover, Hover::InlineBlame(_)) {
            self.inline_blame_hover_delay()
        } else {
            winc_theme::TOOLTIP_DELAY
        }
    }

    /// 悬停提示此刻的不透明度：停留满 [`Self::tooltip_delay`] 之后在 [`TOOLTIP_FADE`] 内淡入；关闭了
    /// 动画效果时直接显示。
    pub(crate) fn tooltip_opacity(&self) -> f32 {
        let Some(since) = self.overlays.tooltip.since.filter(|_| self.animations_on()) else {
            return 1.0;
        };
        let shown = since.elapsed().saturating_sub(self.tooltip_delay());
        (shown.as_secs_f32() / TOOLTIP_FADE.as_secs_f32()).min(1.0)
    }

    /// 悬停提示是否正在淡入。
    pub(super) fn tooltip_fading_in(&self) -> bool {
        self.overlays.tooltip.shown && self.tooltip_opacity() < 1.0
    }

    /// 立即关闭诊断卡片和行尾追溯卡片：按键、点击、跳转或滚动后不在鼠标下继续显示。
    pub(in crate::app) fn dismiss_hover_card(&mut self) {
        let diagnostic = matches!(self.pointer.hover, Hover::LspDiagnostic(_));
        let blame = matches!(self.pointer.hover, Hover::InlineBlame(_));
        let mouse = self.mouse();
        let tip = &mut self.overlays.tooltip;
        if blame {
            tip.blame_anchor = Some(mouse);
        }
        if (diagnostic || blame) && tip.since.take().is_some() {
            tip.last.take();
            tip.leaving = None;
            tip.shown = false;
            tip.lsp_dismissed |= diagnostic;
            self.request_redraw();
        }
    }

    /// 悬停的目标变了：正显示着的提示开始淡出。
    pub(in crate::app) fn leave_tooltip(&mut self) {
        let last = self.overlays.tooltip.last.take();
        // 诊断卡片和追溯卡片带着按钮与代码，直接消失，不按普通提示淡出。
        if matches!(
            self.pointer.hover,
            Hover::LspDiagnostic(_) | Hover::InlineBlame(_)
        ) {
            return;
        }
        if let (true, Some((rect, label, place, icon))) = (self.overlays.tooltip.shown, last) {
            let clock = self.clock(TOOLTIP_FADE);
            self.overlays.tooltip.leaving = clock.map(|c| (rect, label, place, c, icon));
        }
    }
}
