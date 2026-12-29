//! 【Winc Agent】【来源图标】按会话后端选择产品图标，不根据会话当前模型推断厂商。

use crate::app::agent::model_logos::ModelLogoCache;
use crate::view::agent::icons;
use cpui_render::{Color, Frame, Rect};
use winc_theme::Palette;

pub(super) const GAP: f32 = 4.0;

/// 【Winc Agent】【图标尺寸】按侧栏小字号 font 返回筛选项和会话行共用的逻辑边长。
pub(super) fn size(font: f32) -> f32 {
    (font + 2.0).clamp(14.0, 18.0)
}

/// 产品图标使用应用内置的单色路径，自定义后端使用连接标识，本地会话沿用状态点。
#[derive(Clone, Copy)]
pub(super) enum SourceIcon {
    Product(&'static str, &'static str, Color),
    Custom(Color),
    Dot(Color),
}

impl SourceIcon {
    /// 【Winc Agent】【识别来源】按规范后端标识 id 和主题 p 返回图形及其前景色。
    pub(super) fn for_backend(id: &str, p: &Palette) -> Self {
        match id {
            "agy" => Self::Product(
                "agy",
                include_str!("../../../../assets/acp-icons/antigravity.svg"),
                p.accent,
            ),
            "codex" => Self::Product(
                "codex",
                include_str!("../../../../assets/acp-icons/codex.svg"),
                p.git_added,
            ),
            "claude" => Self::Product(
                "claude",
                include_str!("../../../../assets/acp-icons/claude.svg"),
                Color::hex(if p.dark { 0xF19875 } else { 0xC05632 }),
            ),
            "gemini" => Self::Product(
                "gemini",
                include_str!("../../../../assets/acp-icons/gemini.svg"),
                Color::hex(if p.dark { 0xAE9BFF } else { 0x7052CA }),
            ),
            "opencode" => Self::Product(
                "opencode",
                include_str!("../../../../assets/acp-icons/opencode.svg"),
                p.text,
            ),
            "" | "builtin" => Self::Dot(p.text_dim),
            "daemon" => Self::Dot(p.git_added),
            _ => Self::Custom(p.text_muted),
        }
    }

    /// 【Winc Agent】【绘制来源】使用 cache 在 frame 的 at 处居中绘制边长为 side 的图标，限制在 clip 内，无返回值。
    pub(super) fn draw(
        self,
        cache: &mut ModelLogoCache,
        frame: &mut Frame<'_>,
        at: (f32, f32),
        side: f32,
        clip: Rect,
    ) {
        match self {
            Self::Product(id, svg, ink) => {
                let scale = frame.scale();
                let px = (side * scale).round().clamp(1.0, 64.0) as u32;
                let Some(image) = cache.raster_for_embedded(id, svg, px, ink) else {
                    return icons::plug_connect(frame, at, ink, clip);
                };
                let half = px as f32 / (2.0 * scale);
                frame.pixels((at.0 - half, at.1 - half), px, px, &image.rgba, clip);
            }
            Self::Custom(ink) => icons::plug_connect(frame, at, ink, clip),
            Self::Dot(ink) => {
                let dot = Rect::new(at.0 - 2.5, at.1 - 2.5, 5.0, 5.0);
                frame.rect_clipped(dot, 2.5, ink, clip);
            }
        }
    }
}
